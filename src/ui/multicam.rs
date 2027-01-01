//! Several cameras in the window: putting files in step, all cameras at once in the player, choosing one by hand or by who speaks.
use crate::audio::{Lost, Shows, Voices, clearness, sync_all};
use crate::model::*;
use crate::render::Renderer;
use crate::ui::inspector::{Sel, row};
use crate::ui::widgets::{self, big, choice, dropdown, elide, icons, main, ring, tip, toggle, window};
use crate::ui::{Action, Editor, Msg, library, theme};
use eframe::egui::{self, Align2, Color32, CornerRadius, Painter, Rangef, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use eframe::{egui_wgpu, wgpu};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

#[derive(Default)]
pub struct State {
    make: Option<Make>,
    pub picked: BTreeSet<Id>,
    single: bool,
    wall: Wall,
    auto: Option<Auto>,
}

impl State {
    /// another project is open
    pub fn forget(&mut self) {
        (self.make, self.auto, self.wall.made, self.wall.shown) = (None, None, None, None);
        self.picked.clear();
    }
}

#[derive(Clone, Copy, PartialEq, Default)]
enum How {
    #[default]
    Sound,
    Timecode,
    Marker,
    Stacked,
}

type Why = &'static str;

struct Make {
    files: Vec<(Id, bool, Option<Result<f64, Why>>)>,
    clips: BTreeSet<Id>,
    how: How,
    busy: Option<Arc<AtomicUsize>>,
    done: Option<(Id, Arc<Project>)>,
}

type Found = Result<(f64, f64, f32), Why>;

impl Editor {
    pub(super) fn multicam_act(&mut self, a: Action) {
        match a {
            Action::MakeMulticam => self.choose_cameras(),
            Action::FollowVoices => self.follow_voices(),
            Action::ShowCameras if there(self) => self.multicam.single = !self.multicam.single,
            Action::ShowCameras => {}
            _ => {
                let n = Action::CAMERAS.iter().position(|c| *c == a).unwrap_or(0);
                self.camera(n);
            }
        }
    }

    /// the multicam clip one sees at a frame
    pub fn cameras_at(&self, frame: i64) -> Option<Id> {
        let video = self.p.tracks.iter().rev().filter(|t| t.kind == TrackKind::Video && !t.hide);
        let here = video.filter_map(|t| Some(&t.clips[t.at(frame)?]));
        here.filter(|c| !c.off).find(|c| self.p.camera_of(c).is_some()).map(|c| c.id)
    }

    /// Show camera `n` of the multicam clip at the playhead, counted from 0: from here on while it plays, else in all of the piece.
    /// Without such a clip nothing happens.
    pub fn camera(&mut self, n: usize) {
        let head = self.head();
        let Some(id) = self.cameras_at(head) else { return };
        let cut = self.rate != 0.0 && !self.held;
        self.show_camera(&[id].into(), n, Some(head), cut);
    }

    /// The same for these clips, each where it is at the playhead or where that camera runs the longest.
    fn show_camera(&mut self, ids: &BTreeSet<Id>, n: usize, head: Option<i64>, cut: bool) {
        for id in ids {
            let p = self.edit();
            let Some(all) = p.clip(*id).and_then(|c| p.media_of(c)).map(|m| p.cameras(m)) else { continue };
            let Some(on) = all.get(n) else {
                let n = all.len();
                return self.say(if n == 1 { t!("There is only 1 camera here").into() } else { tf!("There are only {n} cameras here") });
            };
            let at = head.filter(|h| p.clip(*id).is_some_and(|c| (c.start..c.end()).contains(h)));
            match p.choose_camera(*id, on.track, at, cut) {
                Ok(new) => {
                    if self.sel.remove(id) {
                        self.sel.insert(new);
                    }
                }
                Err(e) => self.say(e),
            }
        }
    }

    /// Ask which files filmed the same moment: the selected ones, or all there are.
    fn choose_cameras(&mut self) {
        let p = self.p.clone();
        let fits = |m: &&Media| !m.is_line() && !m.still && (m.video || m.audio);
        let sel = self.selected();
        let clips: BTreeSet<Id> = sel.into_iter().filter(|id| p.clip(*id).and_then(|c| p.media_of(c)).filter(fits).is_some()).collect();
        let mut on: BTreeSet<Id> = clips.iter().filter_map(|id| p.clip(*id)?.media()).collect();
        if on.len() < 2 {
            on = self.multicam.picked.clone();
        }
        let files = || p.media.iter().filter(fits);
        if files().count() < 2 {
            return self.say("Import the videos of all cameras first, and the sound if it was recorded separately");
        }
        let some = files().filter(|m| on.contains(&m.id)).count() > 1;
        let ticked = |m: &Media| if some { on.contains(&m.id) } else { m.credit.is_none() };
        let files = files().map(|m| (m.id, ticked(m), None)).collect();
        let clips = if some && clips.len() > 1 { clips } else { BTreeSet::new() };
        self.multicam.make = Some(Make { files, clips, how: How::Sound, busy: None, done: None });
    }

    /// Find out where the chosen files belong, in the background.
    fn put_in_step(&mut self) {
        let p = self.p.clone();
        let Some(make) = self.multicam.make.as_mut().filter(|m| m.busy.is_none()) else { return };
        make.files.iter_mut().for_each(|f| f.2 = None);
        let on: BTreeSet<Id> = make.files.iter().filter(|f| f.1).map(|f| f.0).collect();
        if make.how == How::Stacked {
            let ids =
                make.clips.iter().filter(|id| p.clip(**id).and_then(|c| c.media()).is_some_and(|m| on.contains(&m))).copied().collect();
            let mut p = (*p).clone();
            return match p.stack_to_multicam(&ids) {
                Ok(id) => {
                    let media = p.clip(id).and_then(|c| c.media()).unwrap_or(0);
                    p.fill_with_cameras(id);
                    self.multicam_made(p, media, id);
                }
                Err(e) => self.say(e),
            };
        }
        let (how, count) = (make.how, Arc::new(AtomicUsize::new(0)));
        make.busy = Some(count.clone());
        let files: Vec<Media> = on.iter().filter_map(|id| p.media(*id)).cloned().collect();
        let marks: Vec<Option<f64>> = files.iter().map(|m| first_mark(&p, m.id)).collect();
        let bank = self.bank.clone();
        self.spawn_here(move || {
            let found: Vec<Found> = match how {
                How::Sound => {
                    let sounds: Vec<_> = files
                        .iter()
                        .map(|m| {
                            let s = m.audio.then(|| bank.sound(&p, m, &Clip::new(0, Kind::Media(m.id), 0, 1), true)).flatten();
                            count.fetch_add(1, Ordering::Relaxed);
                            s
                        })
                        .collect();
                    let all: Vec<_> = sounds.iter().map(|s| s.as_ref().map_or(&[][..], |s| s.samples())).collect();
                    let longest = (0..all.len()).max_by_key(|i| all[*i].len()).unwrap_or(0);
                    let step = sync_all(&all, longest);
                    let found = step.into_iter().zip(&all).zip(&files).map(|((r, s), m)| match r {
                        _ if !m.audio => Err(t!("It has no sound")),
                        Ok(r) => Ok((r.offset, r.drift, clearness(s) * if m.video { 1.0 } else { 1.5 })),
                        Err(Lost::Twice) => Err(t!("Its sound fits in several places, so there is no telling where it belongs")),
                        Err(Lost::Nowhere) => Err(t!("Its sound can't be matched to another one for certain")),
                    });
                    found.collect()
                }
                How::Timecode => {
                    let at: Vec<_> = files.iter().map(|m| crate::media::timecode(&m.path)).collect();
                    together(&files, &at, t!("It has no timecode"))
                }
                _ => together(&files, &marks.iter().map(|m| m.map(|s| 1e5 - s)).collect::<Vec<_>>(), t!("No clip of it has a marker")),
            };
            Msg::Do(Box::new(move |ed| ed.multicam_found(&count, files.iter().map(|m| m.id).zip(found).collect())))
        });
    }

    fn multicam_found(&mut self, job: &Arc<AtomicUsize>, found: Vec<(Id, Found)>) {
        let own = |m: &mut Make| m.busy.as_ref().is_some_and(|b| Arc::ptr_eq(b, job));
        let Some(mut make) = self.multicam.make.take_if(own) else { return };
        make.busy = None;
        let mut p = (*self.p).clone();
        let mut clips: BTreeSet<Id> = make.clips.iter().copied().filter(|id| p.clip(*id).is_some()).collect();
        if clips.is_empty() {
            clips = p.untouched(&found.iter().filter(|f| f.1.is_ok()).map(|f| f.0).collect());
        }
        let mut shots = vec![];
        for (id, f) in &found {
            let row = make.files.iter_mut().find(|r| r.0 == *id);
            match f {
                Ok((at, drift, good)) if p.media(*id).is_some() => {
                    let plain = |c: &&Clip| c.media() == Some(*id) && c.speed == 1.0 && !c.bent() && !c.reverse && !c.freeze;
                    let own = clips.iter().filter_map(|c| p.clip(*c)).find(plain).cloned();
                    let Some(clip) = own.or_else(|| Some(p.clip_from(*id, 0)?.1)) else { continue };
                    shots.push(Shot { clip, at: *at, drift: *drift, good: *good });
                    row.into_iter().for_each(|r| r.2 = Some(Ok(drift.abs() * 3.6)));
                }
                Ok(_) => {}
                Err(why) => row.into_iter().for_each(|r| r.2 = Some(Err(why))),
            }
        }
        let film = shots.iter().any(|s| p.media_of(&s.clip).is_some_and(|m| m.video));
        self.multicam.make = Some(make);
        if shots.len() < 2 || !film {
            return;
        }
        let Some(media) = p.make_multicam(&shots) else { return };
        if clips.is_empty() {
            self.p = Arc::new(p);
            library::media::add(self, media);
            let Some(id) = self.sel.first().copied() else { return };
            let mut p = (*self.p).clone();
            p.fill_with_cameras(id);
            self.multicam_made(p, media, id);
        } else if let Some(id) = p.multicam_instead(media, &clips) {
            p.fill_with_cameras(id);
            self.multicam_made(p, media, id);
        }
    }

    fn multicam_made(&mut self, p: Project, media: Id, clip: Id) {
        self.p = Arc::new(p);
        self.commit();
        let start = self.p.clip(clip).map_or(0, |c| c.start);
        (self.multicam.single, self.zoom_fit) = (false, true);
        self.multicam.picked.clear();
        self.sel.clear();
        self.play(0.0);
        self.seek(start);
        let done = Some((media, self.p.clone()));
        self.multicam.make.iter_mut().for_each(|m| m.done = done.clone());
    }

    /// The picture of a file at `secs` as large as fits. False when there is none yet.
    fn paint_file(&self, paint: &Painter, rect: Rect, m: &Media, secs: f64) -> bool {
        let Some(((tex, uv), s)) = self.picture_of(m, secs, 0.0, rect.width()).zip(self.strip_of(m)) else { return false };
        let h = (rect.width() / s.aspect).min(rect.height());
        paint.image(tex, Rect::from_center_size(rect.center(), vec2(h * s.aspect, h)), uv, Color32::WHITE);
        true
    }

    /// The file that a camera has at frame `k` of a multicam clip, and which second of it.
    fn camera_file(&self, c: &Clip, m: &Media, camera: usize, k: i64) -> Option<(&Media, f64)> {
        let line = &m.line.as_ref()?.0;
        let on = self.p.cameras(m).get(camera)?.track;
        let t = line.tracks.iter().find(|t| t.id == on)?;
        let f = self.p.frame_inside(c, m, k)?;
        let c = &t.clips[t.at(f)?];
        Some((self.p.media_of(c)?, c.source_at((f - c.start) as f64, line.fps)))
    }
}

/// second of the first marker that somebody has put on a clip of this file
fn first_mark(p: &Project, media: Id) -> Option<f64> {
    let clips = p.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.media() == Some(media));
    clips.flat_map(|c| c.marks.iter().filter(|m| (0..c.len).contains(&m.t)).map(|m| c.moment(m.t as f64, p.fps))).reduce(f64::min)
}

/// Those that began at these seconds, as far as they have to do with each other: a camera whose clock was never set is years away.
fn together(files: &[Media], at: &[Option<f64>], none: Why) -> Vec<Found> {
    const FAR: f64 = 1800.0;
    let mut order: Vec<usize> = (0..files.len()).filter(|i| at[*i].is_some()).collect();
    order.sort_by(|a, b| at[*a].unwrap().total_cmp(&at[*b].unwrap()));
    let mut groups: Vec<(Vec<usize>, f64)> = vec![];
    for i in order {
        let (from, to) = (at[i].unwrap(), at[i].unwrap() + files[i].dur);
        match groups.last_mut().filter(|g| from < g.1 + FAR) {
            Some(g) => (g.0.push(i), g.1 = g.1.max(to)).0,
            None => groups.push((vec![i], to)),
        }
    }
    let most = groups.into_iter().max_by_key(|g| g.0.len()).map(|g| g.0).unwrap_or_default();
    let sound = |m: &Media| if !m.audio { 0.0 } else { 0.5 + !m.video as u8 as f32 };
    let one = |i: usize| match at[i] {
        None => Err(none),
        Some(t) if most.contains(&i) => Ok((t, 0.0, sound(&files[i]))),
        Some(_) => Err(t!("Its time is far away from the others")),
    };
    (0..files.len()).map(one).collect()
}

/// the window that makes a multicam clip and says what came of it
pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    auto(ed, ctx);
    let Some(mut make) = ed.multicam.make.take() else { return };
    let (mut open, mut over, mut run, mut back) = (true, false, false, false);
    let mine = make.done.as_ref().is_some_and(|d| Arc::ptr_eq(&d.1, &ed.p) || *d.1 == *ed.p);
    window(ctx, "Multicam", "multicam", &mut open, 420.0, None, |ui| {
        if let Some((media, _)) = make.done {
            result(ed, ui, &make, media);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                over = ui.add(main("Close")).clicked();
                back = ui.add_enabled(mine, big("Try again")).on_hover_text(t!("Undoes it and lets you choose again")).clicked();
            });
            return;
        }
        ui.weak(t!("Choose all files that filmed or recorded the same moment. They are synced, and then you choose what is shown."));
        ui.add_space(6.0);
        let busy = make.busy.is_some();
        widgets::scrolls(ui, "multicam_files", 320.0, |ui| {
            for (id, on, came) in &mut make.files {
                let Some(m) = ed.p.media(*id).cloned() else { continue };
                file(ed, ui, &m, on, came.as_ref(), busy);
            }
        });
        ui.add_space(6.0);
        ui.label(t!("Sync them by"));
        let rect = row::line(ui, theme::BAR);
        let ways = [
            (t!("Sound"), t!("Compares what all of their microphones heard, accurate to a fraction of a frame"), make.how == How::Sound),
            (
                t!("Timecode"),
                t!("The time of day that professional cameras and recorders write into their files"),
                make.how == How::Timecode,
            ),
            (
                t!("Markers"),
                t!("The first marker of each clip on the timeline is the same moment, a clap for example"),
                make.how == How::Marker,
            ),
            (t!("Timeline"), t!("They are already stacked in the right place, every video track is a camera"), make.how == How::Stacked),
        ];
        let ways = &ways[..if make.clips.is_empty() { 3 } else { 4 }];
        if let Some(i) = choice(ui, rect, ways).filter(|_| !busy) {
            make.how = [How::Sound, How::Timecode, How::Marker, How::Stacked][i];
        }
        ui.add_space(8.0);
        let count = make.files.iter().filter(|f| f.1).count();
        ui.horizontal(|ui| match &make.busy {
            Some(n) => {
                ui.spinner();
                let (n, all) = ((n.load(Ordering::Relaxed) + 1).min(count), count);
                ui.weak(if make.how == How::Sound { tf!("Listening to {n} of {all}") } else { t!("Looking at the files").into() });
                ui.ctx().request_repaint_after(Duration::from_millis(200));
            }
            None => {
                run = ui.add_enabled(count > 1, main("Sync")).clicked();
                if make.files.iter().any(|f| matches!(f.2, Some(Err(_)))) {
                    let words = t!("That was not enough to sync them. Try another way, nothing was changed.");
                    ui.label(RichText::new(words).color(theme::KEY));
                }
            }
        });
    });
    if back {
        ed.undo();
        make.done = None;
        make.clips.retain(|id| ed.p.clip(*id).is_some());
    }
    if open && !over {
        ed.multicam.make = Some(make);
    }
    if run {
        ed.put_in_step();
    }
}

/// one file with a tick, and why it could not be used the last time
fn file(ed: &Editor, ui: &mut Ui, m: &Media, on: &mut bool, came: Option<&Result<f64, Why>>, busy: bool) {
    let why = came.and_then(|c| c.as_ref().err());
    let rect = row::line(ui, 40.0);
    let r = ui.interact(rect, ui.scope_id().with(("file", m.id)), if busy { Sense::hover() } else { Sense::click() });
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *on, m.shown()));
    if r.hovered() {
        ui.painter().rect_filled(rect, theme::ROUND, theme::RAISED);
    }
    if r.clicked() {
        *on = !*on;
    }
    let mut tick = *on;
    let spot = Rect::from_center_size(rect.left_center() + vec2(14.0, -2.0), Vec2::splat(18.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(spot), |ui| ui.add_enabled(false, egui::Checkbox::without_text(&mut tick)));
    let pic = Rect::from_min_size(rect.min + vec2(30.0, 3.0), vec2(60.0, 34.0));
    library::media::picture(ed, &ui.painter().with_clip_rect(pic.intersect(ui.clip_rect())), pic, m, None);
    let left = pic.right() + 8.0;
    let time =
        ui.painter().text(rect.right_center() - vec2(6.0, 0.0), Align2::RIGHT_CENTER, widgets::length(m.dur), theme::SMALL, theme::DIM);
    let color = if *on { theme::TEXT } else { theme::DIM };
    let y = if why.is_some() { rect.top() + 12.0 } else { rect.center().y };
    elide(ui.painter(), pos2(left, y), time.left() - left - 8.0, &m.shown(), theme::BODY, color);
    if let Some(why) = why {
        elide(ui.painter(), pos2(left, rect.top() + 28.0), time.left() - left - 8.0, why, theme::SMALL, theme::KEY);
        r.on_hover_text(*why);
    }
}

/// what came of it: who is which camera, what is heard, and who is missing
fn result(ed: &mut Editor, ui: &mut Ui, make: &Make, media: Id) {
    let p = ed.p.clone();
    let Some(m) = p.media(media) else { return };
    let n = p.cameras(m).len();
    ui.label(if n == 1 { t!("1 camera is synced").into() } else { tf!("{n} cameras are synced") });
    ui.weak(t!(
        "Press play and choose by clicking a picture or with the keys 1 to 9. When it is stopped, that changes the piece at the playhead."
    ));
    ui.add_space(6.0);
    for (i, a) in p.cameras(m).iter().enumerate() {
        let rect = row::line(ui, 20.0);
        badge(ui.painter(), rect.left_center() + vec2(9.0, 0.0), i, false);
        elide(ui.painter(), rect.left_center() + vec2(26.0, 0.0), rect.width() - 26.0, &a.name, theme::BODY, theme::TEXT);
    }
    ui.add_space(4.0);
    sound_row(ed, ui, m);
    for (id, off) in make.files.iter().filter_map(|f| Some((f.0, f.2?.ok()?))).filter(|f| f.1 >= 1.0) {
        let name = p.media(id).map_or("".into(), |m| m.shown());
        ui.weak(tf!("{name}: its clock was off by {off:.0} ms per hour, that is corrected"));
    }
    let lost: Vec<_> = make.files.iter().filter_map(|f| Some((f.0, f.2?.err()?))).collect();
    if lost.is_empty() {
        return;
    }
    ui.add_space(6.0);
    ui.label(RichText::new(t!("Left out, because it is not certain where they belong:")).color(theme::KEY));
    for (id, why) in lost {
        ui.label(p.media(id).map_or("".into(), |m| m.shown()));
        ui.weak(why);
    }
    ui.weak(t!("Double click the multicam clip to open it and put them on a video track of their own by hand, each one is a camera then."));
}

/// Which microphone is heard, for all pieces of the clip.
fn sound_row(ed: &mut Editor, ui: &mut Ui, m: &Media) {
    let all = ed.p.cam_sounds(m);
    if all.is_empty() {
        return;
    }
    let r = row::Row::new(ui, "Sound from");
    let on: Vec<&str> = all.iter().filter(|a| a.on).map(|a| a.name.as_str()).collect();
    let shown = match on[..] {
        [one] => one.to_string(),
        [] => t!("Nobody").into(),
        _ => t!("Several").into(),
    };
    let rect = r.control.union(r.value);
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    dropdown("camera sound", rect.width(), widgets::seen(&shown).to_string()).show_ui(&mut ui, |ui| {
        for a in &all {
            if ui.selectable_label(a.on, widgets::seen(&a.name)).clicked() && !(a.on && on.len() == 1) {
                ed.edit().hear_camera(m.id, a.track);
            }
        }
    });
}

/// the number of a camera, as on its key
fn badge(paint: &Painter, at: egui::Pos2, n: usize, on: bool) {
    let r = Rect::from_center_size(at, Vec2::splat(18.0));
    paint.rect_filled(r, theme::ROUND, if on { theme::accent() } else { theme::ON });
    paint.text(
        r.center(),
        Align2::CENTER_CENTER,
        format!("{}", n + 1),
        theme::strong(theme::BODY.size),
        if on { theme::BACK } else { theme::TEXT },
    );
}

#[derive(Default)]
struct Wall {
    renderer: Option<Renderer>,
    making: Option<JoinHandle<Renderer>>,
    tex: Option<(egui::TextureId, (u32, u32))>,
    made: Option<(Arc<Project>, Id, (u32, u32), Arc<Project>, Vec<Rect>)>,
    shown: Option<(Arc<Project>, i64)>,
}

const GAP: f32 = 4.0;

/// `n` fields of the same shape, as large as possible, the last row in the middle
fn fields(n: usize, room: Vec2, aspect: f32) -> Vec<Rect> {
    let wide = |columns: usize| {
        let rows = n.div_ceil(columns);
        let w = (room.x - GAP * (columns - 1) as f32) / columns as f32;
        let h = (room.y - GAP * (rows - 1) as f32) / rows as f32;
        w.min(h * aspect).max(1.0)
    };
    let columns = (1..=n.max(1)).max_by(|a, b| wide(*a).total_cmp(&wide(*b)).then(b.cmp(a))).unwrap_or(1);
    let size = vec2(wide(columns), wide(columns) / aspect);
    let rows = n.div_ceil(columns);
    let top = (room.y - rows as f32 * size.y - GAP * rows.saturating_sub(1) as f32) / 2.0;
    let field = |i: usize| {
        let (x, y) = (i % columns, i / columns);
        let here = if y + 1 == rows { n - y * columns } else { columns };
        let left = (room.x - here as f32 * size.x - GAP * (here - 1) as f32) / 2.0;
        Rect::from_min_size(pos2(left + x as f32 * (size.x + GAP), top + y as f32 * (size.y + GAP)), size)
    };
    (0..n).map(field).collect()
}

/// All cameras of clip `c` next to each other, at the time and speed of that clip and with nothing else of it.
fn wall_of(p: &Project, c: &Clip, m: &Media, size: (u32, u32)) -> (Project, Vec<Rect>) {
    let room = vec2(size.0 as f32, size.1 as f32);
    let all = p.cameras(m);
    let fields = fields(all.len(), room, m.w as f32 / m.h.max(1) as f32);
    let mut q = Project {
        w: size.0,
        h: size.1,
        fps: p.fps,
        magnetic: false,
        media: p.media.clone(),
        tracks: vec![],
        open: p.open,
        ..Default::default()
    };
    q.tracks.clear();
    let natural = crate::render::fit(m.w as f32, m.h as f32, (room.x, room.y)).0;
    for (i, (a, field)) in all.iter().zip(&fields).enumerate() {
        // the same number for the same camera in every piece, so its decoder goes on over a cut
        let mut one = Clip {
            src_in: c.src_in,
            speed: c.speed,
            reverse: c.reverse,
            freeze: c.freeze,
            ramp: c.ramp.clone(),
            params: c.params.iter().filter(|x| *x.0 == Param::Time).map(|(k, v)| (*k, v.clone())).collect(),
            camera: Some(a.track),
            muted: true,
            ..Clip::new(i as Id + 1, c.kind.clone(), c.start, c.len)
        };
        one.anim(Param::Scale).v = field.width() / natural;
        one.anim(Param::X).v = field.center().x / room.x - 0.5;
        one.anim(Param::Y).v = field.center().y / room.y - 0.5;
        let mut t = Track::new(TrackKind::Video, String::new());
        t.clips.push(one);
        q.tracks.push(t);
    }
    (q, fields)
}

impl Wall {
    fn draw(
        &mut self,
        ed: &Editor,
        state: &egui_wgpu::RenderState,
        clip: &Clip,
        frame: i64,
        size: (u32, u32),
    ) -> Option<(egui::TextureId, Vec<Rect>)> {
        if self.renderer.is_none() {
            let gpu = ed.renderer.gpu.clone();
            let job = self.making.get_or_insert_with(|| std::thread::spawn(move || Renderer::new(gpu)));
            if !job.is_finished() {
                ed.ctx.request_repaint_after(Duration::from_millis(15));
                return None;
            }
            let mut r = self.making.take()?.join().ok()?;
            r.pool.keep = crate::media::kept_pictures() / 4;
            let ctx = ed.ctx.clone();
            r.pool.news = Some(Arc::new(move || ctx.request_repaint()));
            (r.pool.many, r.quick) = (true, true);
            self.renderer = Some(r);
        }
        if !self.made.as_ref().is_some_and(|m| Arc::ptr_eq(&m.0, &ed.p) && (m.1, m.2) == (clip.id, size)) {
            let (q, fields) = wall_of(&ed.p, clip, ed.p.media_of(clip)?, size);
            let old = self.made.take().map(|m| m.3).filter(|old| **old == q);
            self.made = Some((ed.p.clone(), clip.id, size, old.unwrap_or_else(|| Arc::new(q)), fields));
        }
        let (_, _, _, q, fields) = self.made.as_ref()?;
        let r = self.renderer.as_mut()?;
        r.pool.step = ed.renderer.pool.step;
        r.pool.use_proxies(&ed.proxies, true);
        r.pool.close_unused(Duration::from_secs(3));
        if !self.shown.as_ref().is_some_and(|s| Arc::ptr_eq(&s.0, q) && s.1 == frame) {
            let ready = r.draw(q, frame, size, false);
            self.shown = ready.then(|| (q.clone(), frame));
            if !ready {
                ed.ctx.request_repaint_after(crate::light::soon());
            }
        }
        if self.tex.is_none_or(|t| t.1 != size) {
            let view = r.target.create_view(&Default::default());
            let mut out = state.renderer.write();
            if let Some((old, _)) = self.tex.take() {
                out.free_texture(&old);
            }
            self.tex = Some((out.register_native_texture(&state.device, &view, wgpu::FilterMode::Linear), size));
        }
        Some((self.tex?.0, fields.clone()))
    }
}

struct Auto {
    media: Id,
    clips: BTreeSet<Id>,
    before: Arc<Project>,
    after: Option<Arc<Project>>,
    voices: Option<Arc<Voices>>,
    parts: Vec<Shows>,
    shortest: f64,
    shots: usize,
}

impl Editor {
    /// Choose the cameras by who speaks, in the selected pieces or in all of the clip at the playhead.
    fn follow_voices(&mut self) {
        let cams = |id: &Id| self.p.clip(*id).filter(|c| self.p.camera_of(c).is_some())?.media();
        let sel = self.selected();
        let Some(media) = sel.iter().find_map(cams).or(self.cameras_at(self.head()).and_then(|id| cams(&id))) else {
            return self.say("Put the playhead on a multicam clip first");
        };
        let own = |c: &&Clip| c.media() == Some(media);
        let mut clips: BTreeSet<Id> = self.p.tracks.iter().flat_map(|t| &t.clips).filter(own).map(|c| c.id).collect();
        if sel.len() > 1 {
            clips.retain(|id| sel.contains(id));
        }
        self.play(0.0);
        self.commit();
        let (before, bank) = (self.p.clone(), self.bank.clone());
        self.multicam.auto =
            Some(Auto { media, clips, before: before.clone(), after: None, voices: None, parts: vec![], shortest: 2.5, shots: 0 });
        self.spawn_here(move || {
            let voices = before.media(media).and_then(|m| Voices::hear(&bank, &before, m)).map(Arc::new);
            Msg::Do(Box::new(move |ed| {
                let Some(a) = ed.multicam.auto.as_mut().filter(|a| Arc::ptr_eq(&a.before, &before)) else { return };
                a.parts = voices.as_ref().and_then(|v| v.parts()).unwrap_or_default();
                a.voices = voices;
                if a.voices.is_none() {
                    ed.multicam.auto = None;
                }
                ed.follow_again();
            }))
        });
    }

    /// do it anew from how it was before, with what is set now
    fn follow_again(&mut self) {
        let Some(a) = &mut self.multicam.auto else { return };
        let Some(v) = a.voices.as_ref().filter(|_| a.parts.contains(&Shows::Person)) else { return };
        let mut p = (*a.before).clone();
        a.shots = p.show_cameras(&a.clips, &v.choose(&a.parts, a.shortest));
        p.settle_lines();
        let p = Arc::new(p);
        a.after = Some(p.clone());
        self.p = p;
    }
}

/// a guess that can be put right, and how short a shot may be
fn auto(ed: &mut Editor, ctx: &egui::Context) {
    let Some(mut a) = ed.multicam.auto.take() else { return };
    let now = a.after.as_ref().unwrap_or(&a.before);
    if !Arc::ptr_eq(now, &ed.p) && **now != *ed.p {
        return;
    }
    let (mut open, mut over, mut back) = (true, false, false);
    let (parts, shortest) = (a.parts.clone(), a.shortest);
    window(ctx, "Whoever is speaking", "voice_cameras", &mut open, 400.0, None, |ui| {
        if a.voices.is_none() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.weak(t!("Listening to the cameras"));
            });
            return;
        }
        if a.parts.is_empty() {
            ui.label(t!("The microphones of these cameras all hear the same, so there is no telling who is speaking."));
            ui.weak(t!("It works when every camera stands close to a different person. Here, choose with the keys 1 to 9 while it plays."));
            ui.add_space(8.0);
            over = ui.add(main("Close")).clicked();
            return;
        }
        ui.weak(t!("Each camera is shown while the voice in front of it is the loudest. Say what the cameras show if the guess is wrong."));
        ui.add_space(6.0);
        let cams = ed.p.media(a.media).map(|m| ed.p.cameras(m)).unwrap_or_default();
        for (i, (cam, part)) in cams.iter().zip(&mut a.parts).enumerate() {
            let mut rect = row::line(ui, theme::BAR);
            let ways = [
                (t!("One person"), t!("Shown while the voice in front of it is the loudest"), *part == Shows::Person),
                (t!("Everyone"), t!("Shown when several people speak at once"), *part == Shows::Everyone),
                (t!("Never"), "", *part == Shows::Nobody),
            ];
            let choose = rect.with_min_x(rect.right() - 220.0);
            rect.max.x = choose.left() - 8.0;
            badge(ui.painter(), rect.left_center() + vec2(9.0, 0.0), i, false);
            elide(ui.painter(), rect.left_center() + vec2(26.0, 0.0), rect.width() - 26.0, &cam.name, theme::BODY, theme::TEXT);
            ui.push_id(i, |ui| {
                if let Some(n) = choice(ui, choose, &ways) {
                    *part = [Shows::Person, Shows::Everyone, Shows::Nobody][n];
                }
            });
        }
        ui.add_space(4.0);
        let num = row::Num { min: 0.5, max: 30.0, slide: (0.5, 10.0), log: false, step: 0.1, decimals: 1, unit: " s" };
        if let Some(v) = row::plain(ui, "Shortest shot", (a.shortest, false), &num, 2.5) {
            a.shortest = v;
        }
        ui.add_space(6.0);
        if a.parts.contains(&Shows::Person) {
            let len: i64 = ed.p.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.media() == Some(a.media)).map(|c| c.len).sum();
            let each = crate::lang::point((ed.p.fps.secs(len) / a.shots.max(1) as f64 * 10.0).round() / 10.0);
            ui.label(if a.shots == 1 { t!("1 shot").into() } else { tf!("{n} shots, {each} s each on average", n = a.shots) });
        } else {
            ui.label(RichText::new(t!("At least one camera has to show one person")).color(theme::KEY));
        }
        ui.weak(t!("These are normal cuts. Play it, and choose another camera or drag a cut where it is wrong."));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            over = ui.add(main("Close")).clicked();
            back = ui.add(big("Take it back")).clicked();
        });
    });
    if back {
        ed.p = a.before.clone();
        return;
    }
    let anew = (&a.parts, a.shortest) != (&parts, shortest);
    if open && !over {
        ed.multicam.auto = Some(a);
        if anew {
            ed.follow_again();
        }
    }
}

/// Is there something to choose from at the playhead?
pub fn there(ed: &Editor) -> bool {
    ed.cameras_at(ed.head()).is_some()
}

/// The button in the bar under the player.
pub fn button(ed: &mut Editor, ui: &mut Ui) {
    let on = !ed.multicam.single;
    let r = widgets::icon_button(ui, icons::SQUARES_FOUR, Some(on), "All cameras in the player");
    if r.on_hover_text(tip(ed, Action::ShowCameras)).clicked() {
        ed.act(Action::ShowCameras);
    }
}

/// All cameras in the player, instead of the picture. False when there is nothing to choose from, or somebody works on the picture.
pub fn wall(ed: &mut Editor, state: &egui_wgpu::RenderState, ui: &mut Ui, area: Rect, frame: i64) -> bool {
    let works =
        ed.cropping || ed.capture || ed.draw.tool.is_some() || ed.masking.on.is_some() || ed.pipette.is_some() || ed.tracing.pick.is_some();
    let Some(id) = ed.cameras_at(frame).filter(|_| !ed.multicam.single && !works) else { return false };
    let p = ed.p.clone();
    let Some((c, m)) = p.clip(id).and_then(|c| Some((c, p.media_of(c)?))) else { return false };
    let room = area.shrink(if ed.fullscreen { 0.0 } else { 6.0 });
    let k = ui.ctx().pixels_per_point();
    let even = |x: f32| ((x * k) as u32 / 2 * 2).clamp(16, 4096);
    let size = (even(room.width()), even(room.height()));
    let mut wall = std::mem::take(&mut ed.multicam.wall);
    let drawn = wall.draw(ed, state, c, frame, size);
    ed.multicam.wall = wall;
    let Some((tex, fields)) = drawn else { return true };
    let paint = ui.painter().with_clip_rect(area);
    let whole = vec2(size.0 as f32, size.1 as f32);
    let on = p.camera_of(c);
    let mut hit = None;
    for (i, (field, a)) in fields.iter().zip(p.cameras(m)).enumerate() {
        let uv = Rect::from_min_max((field.min.to_vec2() / whole).to_pos2(), (field.max.to_vec2() / whole).to_pos2());
        let at = Rect::from_min_size(room.min + field.min.to_vec2() / k, field.size() / k);
        paint.image(tex, at, uv, Color32::WHITE);
        let r = ui.interact(at, ui.scope_id().with(("camera", i)), Sense::click());
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on == Some(i), &a.name));
        let runs = p.filmed_at(c, a.track, frame - c.start);
        if !runs {
            paint.text(at.center(), Align2::CENTER_CENTER, t!("No picture here"), theme::BODY, theme::DIM);
        }
        name_tag(&paint, at, i, &a, on == Some(i));
        if on == Some(i) {
            paint.rect_stroke(at.shrink(1.5), 0.0, theme::edge(5.0), StrokeKind::Middle);
            paint.rect_stroke(at.shrink(1.5), 0.0, Stroke::new(3.0, theme::accent()), StrokeKind::Middle);
        } else if r.hovered() && runs {
            ring(&paint, at, false);
        }
        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            hit = Some(i);
        }
    }
    if let Some(i) = hit {
        ed.camera(i);
    }
    true
}

/// number and name in the corner, and a sign for the one that is heard
fn name_tag(paint: &Painter, at: Rect, i: usize, a: &Angle, on: bool) {
    let most = (at.width() - 46.0 - if a.on { 20.0 } else { 0.0 }).max(0.0);
    let text = widgets::elided(paint, most, &a.name, theme::BODY, theme::TEXT);
    let wide = 26.0 + if most > 20.0 { text.size().x + 6.0 } else { 0.0 } + if a.on { 20.0 } else { 0.0 };
    let tag = Rect::from_min_size(pos2(at.left() + 6.0, at.bottom() - 30.0), vec2(wide, 24.0));
    paint.rect_filled(tag, CornerRadius::from(theme::ROUND), theme::BACK.gamma_multiply(0.75));
    badge(paint, tag.left_center() + vec2(12.0, 0.0), i, on);
    if most > 20.0 {
        paint.galley(pos2(tag.left() + 26.0, tag.center().y - text.size().y / 2.0), text, theme::TEXT);
    }
    if a.on {
        icons::paint(paint, tag.right_center() - vec2(12.0, 0.0), icons::SPEAKER_HIGH, 14.0, theme::TEXT, false);
    }
}

/// The pictures of a piece: those of the camera it shows, so one sees at once where which one is.
pub fn thumbs(ed: &Editor, paint: &Painter, c: &Clip, m: &Media, rect: Rect, seen: Rangef, scale: f32) {
    let Some(on) = ed.p.camera_of(c) else { return };
    let end = rect.right().min(seen.max);
    let files = m.line.iter().flat_map(|l| &l.0.tracks).flat_map(|t| &t.clips).filter_map(|c| ed.p.media_of(c));
    let usual = files.filter(|m| m.video).find_map(|m| ed.strip_of(m)).map_or(1.8, |s| s.aspect) * rect.height();
    if usual < 1.0 {
        return;
    }
    let mut x = rect.left() + ((seen.min - rect.left()) / usual).floor().max(0.0) * usual;
    while x < end {
        let k = ((x - rect.left()) / scale) as i64;
        let file = ed.camera_file(c, m, on, k).and_then(|(m, secs)| Some((m, secs, ed.strip_of(m)?.aspect * rect.height())));
        let Some((file, secs, wide)) = file.filter(|f| f.2 >= 1.0) else {
            x += usual;
            continue;
        };
        let to = (x + wide).min(rect.right());
        let span = (wide / scale) as f64 / ed.p.fps.f64() * c.speed / 4.0;
        if let Some((tex, mut uv)) = ed.picture_of(file, secs, span, to.min(seen.max) - x.max(seen.min)) {
            uv.max.x = uv.min.x + uv.width() * (to - x) / wide;
            paint.image(tex, Rect::from_min_max(pos2(x, rect.top()), pos2(to, rect.bottom())), uv, Color32::WHITE);
        }
        x += wide;
    }
}

/// The first picture of a piece, that of its camera. False when it is no multicam clip or that is not made yet.
pub fn picture(ed: &Editor, paint: &Painter, rect: Rect, c: &Clip) -> bool {
    let file = ed.p.media_of(c).zip(ed.p.camera_of(c)).and_then(|(m, on)| ed.camera_file(c, m, on, 0));
    file.is_some_and(|(m, secs)| ed.paint_file(paint, rect, m, secs))
}

/// The colour of a clip at its frame `k` for the overview, None while its pictures are made.
pub fn colour(ed: &Editor, c: &Clip, k: f64) -> Option<Color32> {
    let m = ed.p.media_of(c)?;
    let (file, secs) = ed.camera_file(c, m, ed.p.camera_of(c)?, k as i64)?;
    Some(ed.strip_of(file)?.color(secs))
}

/// what a piece is called on the timeline: the camera it shows, with its number
pub fn label(p: &Project, c: &Clip) -> Option<String> {
    let n = p.camera_of(c)?;
    let name = p.cameras(p.media_of(c)?).swap_remove(n).name;
    Some(format!("{}  {}", n + 1, if c.name.is_empty() { &name } else { &c.name }))
}

/// the lines of the menu of a clip
pub fn menu(ed: &mut Editor, ui: &mut Ui, c: &Clip) {
    let Some(on) = ed.p.camera_of(c) else { return };
    let all = ed.p.media_of(c).map(|m| ed.p.cameras(m)).unwrap_or_default();
    ui.menu_button(t!("Camera"), |ui| {
        ui.set_min_width(200.0);
        for (i, a) in all.iter().enumerate() {
            if ui.selectable_label(on == i, format!("{}  {}", i + 1, widgets::seen(&a.name))).clicked() {
                let ids = ed.selected();
                ed.show_camera(&ids, i, None, false);
                ui.close();
            }
        }
    });
}

pub fn fits(_: &Track, _: &Clip, m: Option<&Media>) -> bool {
    m.is_some_and(|m| m.cams)
}

/// the tab "Cameras"
pub fn tab(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = sel.only(fits) else { return };
    let p = ed.p.clone();
    let Some((c, m)) = sel.clips().next().and_then(|c| Some((c, p.media_of(c)?))) else { return };
    let (on, mixed) = sel.same(|c| p.camera_of(c));
    let all = p.cameras(m);
    ui.weak(t!("The keys 1 to 9 choose a camera too. During playback each press makes a cut."));
    ui.add_space(4.0);
    let head = ed.head();
    let k = if (c.start..c.end()).contains(&head) { head - c.start } else { c.len / 2 };
    let columns = ((ui.available_width() + 6.0) / 130.0).floor().clamp(1.0, 3.0) as usize;
    let wide = (ui.available_width() - 6.0 * (columns - 1) as f32) / columns as f32;
    let high = (wide / (m.w as f32 / m.h.max(1) as f32)).min(120.0);
    let mut hit = None;
    for (row, some) in all.chunks(columns).enumerate() {
        let line = row::line(ui, high);
        for (i, a) in some.iter().enumerate() {
            let n = row * columns + i;
            let at = Rect::from_min_size(line.min + vec2(i as f32 * (wide + 6.0), 0.0), vec2(wide, high));
            let paint = ui.painter().with_clip_rect(at.intersect(ui.clip_rect()));
            paint.rect_filled(at, theme::ROUND, theme::BACK);
            if let Some((file, secs)) = ed.camera_file(c, m, n, k) {
                ed.paint_file(&paint, at, file, secs);
            } else if !p.filmed_at(c, a.track, k) {
                paint.text(at.center() - vec2(0.0, 8.0), Align2::CENTER_CENTER, t!("No picture here"), theme::SMALL, theme::DIM);
            }
            let chosen = !mixed && on == Some(n);
            name_tag(&paint, at, n, a, chosen);
            let r = ui.interact(at, ui.scope_id().with(("camera", n)), Sense::click());
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, &a.name));
            if chosen || r.hovered() {
                ring(ui.painter(), at, chosen);
            }
            if r.on_hover_text(&a.name).clicked() {
                hit = Some(n);
            }
        }
        ui.add_space(2.0);
    }
    if let Some(n) = hit {
        let at = Some(head).filter(|_| sel.ids.len() == 1);
        ed.show_camera(&sel.ids, n, at, false);
    }
    ui.add_space(10.0);
    sound_row(ed, ui, m);
    ui.weak(t!("It is the same for all pieces and carries on across every cut."));
    ui.add_space(12.0);
    if all.len() > 1 && ui.add(big("Switch to whoever is speaking")).on_hover_text(tip(ed, Action::FollowVoices)).clicked() {
        ed.act(Action::FollowVoices);
    }
    let mut line = row::line(ui, theme::BAR);
    let word = t!("All cameras in the player");
    let wide = widgets::toggle_room(ui, word, 120.0).min(line.width());
    if toggle(ui, row::take(&mut line, wide), icons::SQUARES_FOUR, word, !ed.multicam.single).clicked() {
        ed.multicam.single = !ed.multicam.single;
    }
    ui.add_space(4.0);
    let hint = t!("Every camera has a track there. Move one that is out of sync, colour one, or add another one on a new video track");
    if ui.add(big("Open to correct the cameras")).on_hover_text(hint).clicked() {
        ed.enter(c.id);
    }
}

#[test]
fn the_fields_fill_the_player() {
    for (n, room, columns) in [
        (1, [800.0, 450.0], 1),
        (2, [800.0, 300.0], 2),
        (2, [400.0, 700.0], 1),
        (4, [800.0, 450.0], 2),
        (5, [800.0, 450.0], 3),
        (9, [800.0, 450.0], 3),
    ] {
        let room = Vec2::from(room);
        let all = fields(n, room, 16.0 / 9.0);
        let first = all.iter().filter(|r| (r.top() - all[0].top()).abs() < 1.0).count();
        assert_eq!((all.len(), first), (n, columns), "{n} in {room}");
        let inside = Rect::from_min_size(egui::Pos2::ZERO, room).expand(0.01);
        assert!(all.iter().all(|r| inside.contains_rect(*r) && (r.aspect_ratio() - 16.0 / 9.0).abs() < 1e-3));
        assert!(all.iter().enumerate().all(|(i, a)| all[i + 1..].iter().all(|b| !a.shrink(0.1).intersects(b.shrink(0.1)))));
    }
}
