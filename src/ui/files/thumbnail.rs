//! A thumbnail is an ordinary project with one picture. Make both files before leaving the original.
use super::{Editor, Naming, Then, big, claim, config_dir, modal};
use crate::export::Progress;
use crate::model::{MATERIAL_PRESETS, Media, Project};
use crate::ui::{Msg, transport};
use eframe::egui::{self, Ui};
use std::path::PathBuf;
use std::sync::{Arc, atomic::Ordering};

type Size = (u32, u32);

/// Whichever would leave the least empty space around the picture comes first.
fn sizes((w, h): Size) -> [Size; 3] {
    let mut all = [(1280, 720), (1080, 1080), (1080, 1920)];
    let distance = |&(a, b): &Size| ((w * b) as f64 / (h * a) as f64).ln().abs();
    all.sort_by(|a, b| distance(a).total_cmp(&distance(b)));
    all
}

pub(super) struct Choice {
    size: Size,
    picture: bool,
}

impl Choice {
    pub(super) fn show(&mut self, ed: &Editor, ui: &mut Ui) {
        ui.heading(t!("New thumbnail"));
        let on = ed.p.ends().0 > 0;
        self.picture &= on;
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(on, |ui| ui.radio_value(&mut self.picture, true, t!("Picture at the playhead")));
            ui.radio_value(&mut self.picture, false, t!("Blank background"));
        });
        ui.horizontal_wrapped(|ui| {
            for (w, h) in sizes((ed.p.w, ed.p.h)) {
                ui.selectable_value(&mut self.size, (w, h), format!("{w} × {h}"));
            }
        });
        ui.weak(if self.picture {
            t!("A copy of the frame goes next to the new project as a PNG.")
        } else {
            t!("The new project starts with a black background you can change.")
        });
    }

    pub(super) fn create(self, ed: &Editor, path: PathBuf) -> Then {
        let frame = (self.picture && ed.p.ends().0 > 0).then(|| ed.head().min(ed.p.duration() - 1));
        Then::Thumbnail(path, self.size, frame)
    }
}

impl Editor {
    pub fn new_thumbnail(&mut self) {
        if self.recording() || self.filming() || self.importing > 0 || self.choosing_file() {
            return self.say("Finish recording or choosing files before making a thumbnail");
        }
        self.play(0.0);
        let choice = Choice { size: sizes((self.p.w, self.p.h))[0], picture: self.p.ends().0 > 0 };
        self.files.naming = Some(Naming { thumbnail: Some(choice), ..self.name_for(t!("Thumbnail").into()) });
    }

    /// The save question has been answered. Keep the project open until the picture is ready.
    pub(super) fn start_thumbnail(&mut self, target: PathBuf, size: Size, frame: Option<i64>) {
        let Some(frame) = frame else { return self.thumbnail_project(target, size, None) };
        let progress = Arc::new(Progress::default());
        self.files.picture = Some(progress.clone());
        let (source, path) = (self.p.clone(), self.path.clone());
        let save = transport::save_picture(self, frame, Some(&target));
        self.spawn_here(move || {
            let result = crate::lock::caught(|| save(&progress).and_then(|file| crate::media::probe(&file)))
                .unwrap_or_else(|| Err(t!("the picture was not saved").into()));
            Msg::Do(Box::new(move |ed| {
                // The answer may have waited for the mouse, even across a cancel and a second try.
                if !ed.files.picture.as_ref().is_some_and(|now| Arc::ptr_eq(now, &progress)) {
                    return;
                }
                ed.files.picture = None;
                if ed.files.leaving || ed.files.stopping || ed.files.naming.is_some() || ed.files.clash {
                    return;
                }
                if !Arc::ptr_eq(&ed.p, &source) || ed.path != path || ed.importing > 0 {
                    return ed.say("The project changed. Please make the thumbnail again.");
                }
                match result {
                    Ok(m) => ed.thumbnail_project(target, size, Some(m)),
                    Err(e) => ed.complain(e),
                }
            }))
        });
    }

    fn thumbnail_project(&mut self, path: PathBuf, size: Size, picture: Option<Media>) {
        let mut p = Project::default();
        p.set_canvas(size);
        let clip = if let Some(mut m) = picture {
            m.id = p.id();
            let id = m.id;
            p.media.push(m);
            p.clip_from(id, 0).unwrap().1
        } else {
            let black = MATERIAL_PRESETS.iter().find(|p| p.name == "Black").unwrap();
            let mut c = black.clip(p.fps, 0);
            c.id = p.id();
            c
        };
        let id = clip.id;
        p.place_ground(clip);
        // The name may have been taken while the frame was being saved, even by the original project.
        let Some(lock) = claim(&config_dir().join("autosave"), &path) else {
            return self.complain("A project with this name is open in another rustcut window");
        };
        if path.symlink_metadata().is_ok() {
            return self.complain("There is already a project with this name in this folder.");
        }
        if let Err(e) = p.save(&path) {
            return self.complain(e);
        }
        self.go_with_lock(Then::Open(path.clone()), Some(lock));
        if self.path == Some(path) {
            self.sel = [id].into();
            self.say("Add text or shapes, then choose Save this frame as a picture under View in the player.");
        }
    }
}

impl super::State {
    pub(super) fn cancel_picture(&mut self) {
        if let Some(progress) = self.picture.take() {
            progress.stop.store(true, Ordering::Relaxed);
        }
    }
}

pub(super) fn saving(ed: &mut Editor, ctx: &egui::Context) {
    let mut cancel = false;
    let r = modal(ctx, "thumbnail picture", 340.0, |ui| {
        ui.heading(t!("Saving the picture…"));
        cancel = ui.add(big("Cancel")).clicked();
    });
    if cancel || r.should_close() {
        ed.files.cancel_picture();
    }
}

#[test]
fn thumbnail_sizes_follow_the_video() {
    for (video, first) in
        [((1920, 1080), (1280, 720)), ((720, 1280), (1080, 1920)), ((720, 720), (1080, 1080)), ((1080, 1350), (1080, 1080))]
    {
        assert_eq!(sizes(video)[0], first);
    }
}

#[test]
fn a_thumbnail_keeps_the_original_and_has_its_own_picture() {
    use crate::media::tests::{clear, dir};
    use crate::render::{Gpu, Renderer};
    use std::fs;
    let d = dir("thumbnail");
    let (source, folder) = (d.join("film.rustcut"), d.join("pictures"));
    fs::create_dir_all(&folder).unwrap();
    let target = folder.join("cover.rustcut");
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    ed.edit().set_canvas((96, 54));
    for preset in &MATERIAL_PRESETS[..2] {
        let mut c = preset.clip(ed.p.fps, 0);
        (c.id, c.start, c.len) = (ed.edit().id(), ed.p.duration(), 1);
        ed.edit().place_ground(c);
    }
    ed.settle();
    let choice = || Choice { picture: true, size: (1080, 1080) };
    ed.leave_for(choice().create(&ed, target.clone()));
    assert!(ed.files.naming.take().is_some() && !target.exists(), "save the source first");
    ed.save_to(&source);
    let before = fs::read(&source).unwrap();
    ed.seek(2);
    let wait = |ed: &mut Editor| {
        let start = std::time::Instant::now();
        while ed.files.picture.is_some() {
            assert!(start.elapsed().as_secs() < 60);
            std::thread::sleep(std::time::Duration::from_millis(10));
            ed.tick();
        }
    };
    // A late answer must never put away work done in the meantime.
    let late = folder.join("late.rustcut");
    ed.leave_for(choice().create(&ed, late.clone()));
    ed.edit().script = "more".into();
    wait(&mut ed);
    assert!(ed.path.as_ref() == Some(&source) && !late.exists() && ed.p.script == "more");
    ed.edit().script.clear();
    ed.settle();
    let failed = folder.join("missing").join("failed.rustcut");
    ed.leave_for(choice().create(&ed, failed.clone()));
    wait(&mut ed);
    assert!(ed.path.as_ref() == Some(&source) && !failed.exists() && ed.toasts.last().unwrap().1);
    ed.leave_for(Then::Thumbnail(source.clone(), (1080, 1920), None));
    assert_eq!(ed.path.as_ref(), Some(&source));
    let taken = folder.join("cover 00-00-00-01.png");
    fs::write(&taken, b"keep").unwrap();
    ed.leave_for(choice().create(&ed, target.clone()));
    wait(&mut ed);
    assert_eq!(ed.path, Some(target.clone()), "{:?}", ed.toasts);
    let p = Project::load(&target).unwrap();
    assert_eq!((p.w, p.h, ed.head(), p.media.len()), (1080, 1080, 0, 1));
    let m = p.media_of(&p.tracks[0].clips[0]).unwrap();
    assert!(m.still && m.path.parent() == Some(&folder));
    let image = eframe::icon_data::from_png_bytes(&fs::read(&m.path).unwrap()).unwrap();
    assert_eq!((image.width, image.height), (96, 54));
    assert!(image.rgba[0] < 5, "at the end, use the last frame (black), not the first (white)");
    assert_eq!(fs::read(&taken).unwrap(), b"keep");
    assert_eq!(fs::read(&source).unwrap(), before);
    ed.act(crate::ui::Action::AddText);
    ed.settle();
    assert!(ed.unsaved());
    ed.undo();
    assert_eq!(*ed.p, p);
    ed.leave_for(Then::Thumbnail(folder.join("blank.rustcut"), (1280, 720), None));
    assert!(ed.p.media.is_empty() && ed.p.tracks[0].clips[0].material().is_some());
    assert_eq!((ed.p.w, ed.p.h), (1280, 720));
    drop(ed);
    clear(&d);
}
