//! "Original" in the export window: whether the pictures of the files can be taken over as they are, and what that means, or why not.
use super::choice::Choice;
use super::{State, go_to};
use crate::export::{self, Copy, Format, copy};
use crate::lock::Mutex;
use crate::model::Project;
use crate::ui::{Editor, theme};
use eframe::egui::{self, Label, RichText, Ui};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// What the files say, about one project and one way of exporting it.
pub(super) struct Look {
    project: Arc<Project>,
    set: export::Settings,
    /// what the project alone says, which is known at once
    why: Option<copy::Why>,
    files: Arc<Mutex<Option<Result<Found, copy::Why>>>>,
    asked: bool,
    stop: Arc<AtomicBool>,
}

#[derive(Clone)]
struct Found {
    pictures: usize,
    anew: usize,
    bytes: u64,
    codec: String,
    hdr: bool,
    /// seconds that clips begin or end beside their cut
    off: f64,
}

impl Drop for Look {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn look(p: &Project, set: &export::Settings, stop: &AtomicBool) -> Result<Found, copy::Why> {
    let moved = (set.copy == Copy::Keys).then(|| copy::on_keys(p, set, stop)).flatten();
    let (p, off) = moved.as_ref().map_or((p, 0.0), |m| (&m.0, m.1));
    let plan = copy::plan(p, &export::Settings { range: if off > 0.0 { p.range } else { set.range }, ..set.clone() }, stop)?;
    Ok(Found { pictures: plan.pictures, anew: plan.anew, bytes: plan.bytes, codec: plan.codec, hdr: plan.hdr, off })
}

impl State {
    /// Finds out about `set`, in the background when files have to be read.
    pub(super) fn look(&mut self, p: &Arc<Project>, set: &export::Settings, ctx: &egui::Context) {
        // neither its name nor how well it is encoded matters
        let set = export::Settings {
            path: std::path::PathBuf::from("a").with_extension(set.path.extension().unwrap_or_default()),
            quality: 0,
            bitrate: None,
            encoder: String::new(),
            sound_bitrate: 0,
            chapters: false,
            ..set.clone()
        };
        let same = |l: &Look| Arc::ptr_eq(&l.project, p) && export::Settings { copy: set.copy, ..l.set.clone() } == set;
        if self.original.as_ref().is_none_or(|l| !same(l) || l.asked && l.set.copy != set.copy) {
            let why = copy::why_not(p, &set);
            let (files, stop) = (Arc::default(), Arc::default());
            self.original = Some(Look { project: p.clone(), set: set.clone(), why, files, asked: false, stop });
        }
        let Some(l) = self.original.as_mut().filter(|l| set.copy != Copy::No && l.why.is_none() && !l.asked) else { return };
        (l.asked, l.set.copy) = (true, set.copy);
        let (p, files, stop, ctx) = (p.clone(), l.files.clone(), l.stop.clone(), ctx.clone());
        std::thread::spawn(move || {
            let bug = || copy::Why { text: t!("rustcut hit a bug while exporting").into(), at: None, off: None };
            let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| look(&p, &set, &stop)));
            *files.lock().unwrap() = Some(found.unwrap_or_else(|_| Err(bug())));
            ctx.request_repaint();
        });
    }

    fn found(&self) -> Option<Found> {
        self.original.as_ref().filter(|l| l.set.copy != Copy::No)?.files.lock().unwrap().clone()?.ok()
    }
    /// What the video will be in, when its pictures are taken over.
    pub(super) fn copied_as(&self) -> Option<Format> {
        let codec = self.found()?.codec;
        [("h264", Format::H264), ("hevc", Format::Hevc), ("av1", Format::Av1)].into_iter().find(|f| f.0 == codec).map(|f| f.1)
    }
    /// How large that is, without the sound.
    pub(super) fn copied_size(&self) -> Option<u64> {
        self.found().map(|f| f.bytes)
    }
}

/// The line under the quality.
pub(super) fn row(ed: &mut Editor, st: &State, c: &mut Choice, p: &Project, ui: &mut Ui) {
    let Some(l) = &st.original else { return };
    let line = |ui: &mut Ui, text: RichText| {
        ui.set_max_width(super::WIDE);
        ui.add(Label::new(text).wrap());
    };
    if !c.original {
        if l.why.is_none() {
            ui.label("");
            ui.vertical(|ui| {
                line(ui, RichText::new(t!("Your clips are only cut. \"Original\" copies them, without loss and much faster.")).weak())
            });
            ui.end_row();
        }
        return;
    }
    let files = l.files.lock().unwrap().clone();
    let why = match (&l.why, files) {
        (Some(why), _) => why.clone(),
        (None, Some(Err(why))) => why,
        (None, None) => {
            ui.label("");
            ui.horizontal(|ui| {
                ui.spinner();
                ui.weak(t!("Looking at the files"));
            });
            return ui.end_row();
        }
        (None, Some(Ok(f))) => {
            ui.label("");
            ui.vertical(|ui| {
                let (anew, all) = (f.anew, f.pictures);
                let mut text = if anew == 0 {
                    t!("No loss and much faster. Every picture is copied.").to_string()
                } else if anew * 10 < all {
                    tf!("No loss and much faster. Only {anew} of {all} pictures, right at the cuts, are encoded.")
                } else {
                    tf!("No loss and faster. {anew} of {all} pictures, right at the cuts, are encoded.")
                };
                if !f.codec.eq_ignore_ascii_case(&format!("{:?}", c.format)) {
                    text += " ";
                    text += &tf!("The video stays {codec}.", codec = f.codec.to_uppercase());
                }
                if f.hdr {
                    text += " ";
                    text += t!("The video stays HDR.");
                }
                line(ui, RichText::new(text).weak());
                if c.keys {
                    ui.checkbox(&mut c.keys, t!("Clips may begin a little earlier"));
                    if f.off > 0.0 {
                        line(ui, RichText::new(tf!("Up to {:.1} s, where a key frame is.", f.off)).weak());
                    }
                }
            });
            return ui.end_row();
        }
    };
    ui.label("");
    ui.vertical(|ui| {
        line(ui, RichText::new(&why.text).color(theme::KEY));
        line(ui, RichText::new(t!("So it is encoded in the best quality instead.")).weak());
        if let Some(off) = why.off {
            ui.checkbox(&mut c.keys, tf!("Copy it and let clips begin up to {off:.1} s earlier"))
                .on_hover_text(t!("What comes after them makes room, so nothing is lost. Music under them stays where it is"));
        }
        if let Some(at) = why.at
            && ui.button(t!("Show the place")).clicked()
        {
            go_to(ed, p, p.fps.secs(at));
        }
    });
    ui.end_row();
}
