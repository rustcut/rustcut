//! The export window: where the video goes, the picture of it, and then how far it is and what came out.
//! Somebody who just wants a video presses Export twice. Everything that can be said about a file is in `details`.
mod choice;
mod details;
mod goal;
mod going;
mod list;
mod original;
mod picture;
mod queue;
mod replace;
mod share;
mod system;

pub use choice::Choice;
pub use system::*;

use crate::audio::stems;
use crate::export::{self, Format, Progress, estimate, sound_size};
use crate::lock::Mutex;
use crate::media::free_space;
use crate::model::{Fps, Id, Project, credit_text};
use crate::ui::files::{Pick, clock, name_trouble, videos};
use crate::ui::widgets::{self, big, dropdown, fold, main};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Align, Label, Layout, RichText, TextEdit, TextureHandle, Ui, vec2};
use going::{Left, beside, finished, go_to, places, roughly, running};
use picture::Shot;
use queue::{Job, begin, follow};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// Encoders that work, by format. None while they are being tried out.
type Found = Arc<Mutex<HashMap<Format, Option<Vec<&'static str>>>>>;

struct Run {
    prog: Arc<Progress>,
    start: Instant,
    left: Left,
    /// the picture that was made last, and when it was taken
    seen: Option<TextureHandle>,
    taken: Option<Instant>,
}

/// how an export ended
struct Done {
    result: Result<PathBuf, String>,
    took: Duration,
    bytes: u64,
    notes: Vec<String>,
    finds: Vec<export::Flaw>,
    left: bool,
}

#[derive(Default)]
pub struct State {
    was_open: bool,
    name: String,
    /// the project the name was made up for
    named: Option<PathBuf>,
    folder: String,
    found: Found,
    run: Option<Run>,
    /// Finished ones, the one that runs, then those that wait. Forgotten when the window closes after the last one.
    jobs: Vec<Job>,
    /// one more is being set up while others are on their way
    more: bool,
    then_close: bool,
    pick: Pick,
    /// whether there is a file with this name, a folder for it and how many bytes are free there, looked up now and then
    exists: Option<(PathBuf, Instant, bool, bool, Option<u64>)>,
    /// waits for an answer about the file it would replace
    ask: Option<Vec<export::Settings>>,
    preset: String,
    presets: usize,
    shot: Shot,
    /// whether the pictures can be taken over as they are
    original: Option<original::Look>,
    /// captions that become a track to switch on and off instead of a part of the picture
    apart: BTreeSet<String>,
    /// what the goals say, worked out for one project
    lines: Option<list::Lines>,
    /// the timeline that is exported, 0 in a project that has only one
    line: Id,
    /// how the project looks from there when another one is open, and where the playhead was: for which project and timeline
    seen: Option<(Arc<Project>, Id, Arc<Project>, i64)>,
    /// that standing upright, whole or not
    turned: Option<(Arc<Project>, bool, Arc<Project>)>,
}

impl State {
    /// another project is opened, what is being written goes on
    pub fn forget(&mut self) {
        self.name.clear();
        self.ask = None;
    }
    /// a file was written over, the small picture has to be drawn again
    pub fn forget_picture(&mut self) {
        self.shot = Shot::default();
    }
    pub fn running(&self) -> bool {
        self.run.is_some()
    }
    /// 0 to 1 while an export runs
    pub fn progress(&self) -> Option<f32> {
        let p = &self.run.as_ref()?.prog;
        Some(p.done.load(Ordering::Relaxed) as f32 / p.total.load(Ordering::Relaxed).max(1) as f32)
    }
}

/// The export window, open while `ed.show_export` is set.
pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    let mut st = std::mem::take(&mut ed.export);
    follow(ed, &mut st, ctx);
    let mut open = ed.show_export;
    if open {
        if !st.was_open {
            opened(ed, &mut st);
        }
        let on = st.run.is_some() && !st.more;
        let high = (widgets::room(ctx) - 158.0).clamp(200.0, 400.0);
        widgets::window(ctx, &if on { st.heading() } else { t!("Export").into() }, "export", &mut open, WINDOW, None, |ui| {
            // from the settings to the finished file the window and its picture stay where they are
            ui.set_min_height(high + 110.0);
            let picture = high - theme::ROW - 6.0;
            if on {
                if running(ed, &mut st, picture, ui) {
                    st.cancel();
                }
                queue::below(ed, &mut st, ui);
            } else if st.jobs.is_empty() || st.more {
                choose(ed, &mut st, high, ui);
            } else if st.jobs.len() > 1 {
                queue::finished(ed, &mut st, picture, ui);
            } else {
                finished(ed, &mut st, picture, ui);
            }
        });
        replace::show(ed, &mut st, ctx);
        ed.show_export &= open;
        // presets at once, the rest when the window closes
        let presets = ed.settings.export_presets.len();
        if st.presets != presets || !open {
            ed.save_settings();
        }
        st.presets = presets;
    }
    if let Some(r) = &st.run {
        r.prog.watched.store(ed.show_export && !st.more, Ordering::Relaxed);
    }
    if st.was_open && !ed.show_export {
        // its decoders and textures
        st.forget_picture();
        (st.seen, st.turned, st.lines) = (None, None, None);
        st.original = None;
        if st.run.is_none() {
            st.jobs.clear();
        }
    }
    st.was_open = ed.show_export;
    ed.export = st;
}

fn opened(ed: &mut Editor, st: &mut State) {
    if st.name.is_empty() || st.named != ed.path {
        st.name = ed.path.as_ref().and_then(|p| p.file_stem()).map_or(t!("My video").into(), |s| s.to_string_lossy().into_owned());
        st.named = ed.path.clone();
        st.apart.clear();
    }
    let presets = &ed.settings.export_presets;
    let c = &mut ed.settings.export;
    c.recall(presets);
    if !c.folder.is_dir() {
        c.folder = videos();
    }
    st.folder = c.folder.to_string_lossy().into_owned();
    st.exists = None;
    st.more = false;
    st.presets = ed.settings.export_presets.len();
    // whoever is inside of a compound clip still means the video, a timeline that lies nowhere is one of its own
    st.line = ed.way().first().copied().filter(|_| ed.p.uses(ed.p.open) > 0).unwrap_or(ed.p.open);
}

/// The timelines one can export: the open one, and all that lie in no other. With their names and sizes.
fn timelines(p: &Project) -> Vec<(Id, String, (u32, u32))> {
    let all = p.media.iter().filter(|m| m.is_line() && (m.id == p.open || p.uses(m.id) == 0));
    all.map(|m| (m.id, m.shown().into_owned(), if m.id == p.open { (p.w, p.h) } else { (m.w, m.h) })).collect()
}

/// The project from the timeline that is exported, where the playhead is in it, and the same standing upright when it has to.
fn project(ed: &Editor, st: &mut State, c: &Choice) -> (Arc<Project>, i64, Option<Arc<Project>>) {
    let (mut p, mut head) = (ed.p.clone(), ed.head());
    if st.line != p.open && p.media(st.line).is_some_and(|m| m.is_line()) {
        let (now, line, q, at) = st.seen.take().filter(|s| Arc::ptr_eq(&s.0, &p) && s.1 == st.line).unwrap_or_else(|| {
            let (q, at) = ed.seen_from(st.line);
            (p.clone(), st.line, Arc::new(q), at)
        });
        st.seen = Some((now, line, q.clone(), at));
        (p, head) = (q, at);
    } else {
        st.line = p.open;
    }
    let old = st.turned.take().filter(|t| Arc::ptr_eq(&t.0, &p) && t.1 == c.whole && c.tall);
    st.turned = old.or_else(|| Some((p.clone(), c.whole, Arc::new(c.turned(&p)?))));
    let turned = st.turned.as_ref().map(|t| t.2.clone());
    (p, head, turned)
}

/// Make these files out of what is in the window.
fn start(ed: &mut Editor, st: &mut State, all: Vec<export::Settings>) {
    crate::ui::plugins::catch_up(ed);
    let c = ed.settings.export.clone();
    let (p, _, turned) = project(ed, st, &c);
    begin(ed, st, &turned.unwrap_or(p), all);
}

/// How wide the picture is, None when the window is too small for one.
fn left_side(ui: &Ui) -> Option<f32> {
    Some(ui.available_width() * 0.48).filter(|w| *w > 330.0)
}

fn encoders(st: &State, ctx: &egui::Context, format: Format) -> Option<Vec<&'static str>> {
    let mut found = st.found.lock().unwrap();
    if let Some(e) = found.get(&format) {
        return e.clone();
    }
    found.insert(format, None);
    let (all, ctx) = (st.found.clone(), ctx.clone());
    std::thread::spawn(move || {
        let e = export::working(format);
        all.lock().unwrap().insert(format, Some(e));
        ctx.request_repaint();
    });
    None
}

/// how wide it is, where there is room
const WINDOW: f32 = 940.0;

fn target(st: &State, c: &Choice, p: &Project) -> PathBuf {
    c.target(p, Path::new(st.folder.trim()), st.name.trim())
}

fn fps_name(f: Fps) -> String {
    let s = tf!("{:.3}", f.f64());
    s.trim_end_matches('0').trim_end_matches(['.', ',']).to_string()
}

/// the kind of file in words
fn what(p: &Project, set: &export::Settings) -> String {
    if set.format == Format::Frames {
        return t!("PNG pictures in a new folder").into();
    }
    if let Some(q) = set.format.profile(&set.profile) {
        return tf!("MOV video, {} {}", if set.format == Format::ProRes { t!("ProRes") } else { t!("DNxHR") }, q.name);
    }
    if set.folder() {
        return tf!("{} {} files in a new folder", files(p, set), set.format.ext().to_uppercase());
    }
    let mkv = set.path.extension().is_some_and(|e| e == "mkv");
    match set.format {
        Format::H264 if mkv => t!("MKV video"),
        Format::Hevc if mkv => t!("MKV video, HEVC"),
        Format::Av1 if mkv => t!("MKV video, AV1"),
        Format::H264 => t!("MP4 video"),
        Format::Hevc => t!("MP4 video, HEVC"),
        Format::Av1 => t!("MP4 video, AV1"),
        Format::Gif => "GIF",
        Format::Wav => t!("WAV sound"),
        Format::Mp3 => t!("MP3 sound"),
        Format::Flac => t!("FLAC sound"),
        Format::Png => t!("Picture of this frame"),
        Format::Frames | Format::ProRes | Format::Dnxhr => "",
    }
    .into()
}

/// how many files it makes
fn files(p: &Project, set: &export::Settings) -> usize {
    let by = set.stems.filter(|_| set.folder() && set.format.sound_only());
    by.map_or(1, |by| stems(p.ended().as_ref().unwrap_or(p), by).len())
}

/// one export in a few words, to tell those in the list apart
fn summary(p: &Project, set: &export::Settings) -> String {
    let size = if set.format.sound_only() { String::new() } else { tf!(", {} x {}", set.w, set.h) };
    let (from, to) = p.part(set.range);
    let long = if set.format == Format::Png { String::new() } else { tf!(", {} long", clock(p.fps.secs(to - from))) };
    format!("{}{size}{long}", what(p, set))
}

/// does the file get the mark of rustcut?
fn marked(ed: &Editor, format: Format) -> bool {
    ed.settings.mark && (format.video() || format == Format::Gif)
}

fn choose(ed: &mut Editor, st: &mut State, high: f32, ui: &mut Ui) {
    if let Some(path) = st.pick.poll() {
        let folder = path.is_dir();
        if let Some(d) = if folder { Some(&*path) } else { path.parent() } {
            st.folder = d.to_string_lossy().into_owned();
        }
        if !folder {
            st.name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        }
    }
    let mut c = ed.settings.export.clone();
    let (flat, head, turned) = project(ed, st, &c);
    c.follow(&flat, &ed.settings.export_presets);
    let p = turned.clone().unwrap_or(flat.clone());
    queue::above(st, ui);
    let known = c.format.video().then(|| encoders(st, ui.ctx(), c.format)).flatten();
    let exact = c.format == Format::Png || c.also.contains(&Format::Png);
    let frame = st.shot.frame(&p, head, exact);

    ui.add_space(4.0);
    ui.horizontal_top(|ui| {
        if let Some(wide) = left_side(ui) {
            ui.allocate_ui(vec2(wide, high), |ui| {
                ui.set_width(wide);
                ui.vertical(|ui| left(ed, st, &mut c, (&p, turned.is_some().then_some(&flat)), frame, high, ui));
            });
            ui.add_space(12.0);
        }
        ui.vertical(|ui| {
            // the bar has a place of its own
            ui.spacing_mut().scroll.floating_allocated_width = 8.0;
            let area = egui::ScrollArea::vertical().id_salt("goals").auto_shrink(false).max_height(high).min_scrolled_height(high);
            area.show(ui, |ui| {
                let open = ui.data(|d| d.get_temp(egui::Id::unique(("fold", "export")))).unwrap_or(false);
                list::show(ed, st, &mut c, &flat, !open, ui);
                fold(ui, "All settings", "export", |ui| {
                    // the goal at the top tells at once when it is not what it says any more
                    details::show(ed, st, &mut c, &p, known.as_deref(), ui);
                });
            });
        });
    });
    c.compare(&flat, &ed.settings.export_presets);
    ed.settings.export = c.clone();
    ui.add_space(8.0);
    place(ed, st, &p, ui);
    ui.add_space(4.0);
    ui.separator();
    if let Some(all) = footer(ed, st, &c, (&p, frame, known.as_deref()), ui) {
        if all.iter().any(|s| s.path.exists()) {
            st.ask = Some(all);
        } else {
            start(ed, st, all);
        }
    }
}

/// The picture, the line to look through it, and which part of all there is gets exported.
fn left(
    ed: &mut Editor,
    st: &mut State,
    c: &mut Choice,
    (p, wide): (&Arc<Project>, Option<&Arc<Project>>),
    frame: i64,
    high: f32,
    ui: &mut Ui,
) {
    let lines = timelines(&ed.p);
    let (range, lines) = (p.range.filter(|_| c.format != Format::Png), Some(lines).filter(|l| l.len() > 1));
    let ending = ends(c, p);
    let rows = range.is_some() as usize + lines.is_some() as usize + ending as usize;
    ui.spacing_mut().item_spacing.y = 6.0;
    let rest = (theme::ROW + 6.0) * (1 + rows) as f32;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), high - rest), egui::Sense::hover());
    let mut set = c.settings(p, frame, PathBuf::new());
    (set.mark, set.captions) = (marked(ed, c.format), apart(st, p));
    st.shot.show(ed, (p, &set), wide.filter(|_| !c.whole), frame, ui, rect);
    st.shot.line(p, c, frame, ui);
    let pick = |ui: &mut Ui, all: &[(&str, &str, bool)]| {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), theme::ROW), egui::Sense::hover());
        widgets::choice(ui, rect, all)
    };
    if let Some((a, b)) = range {
        let long = |f: i64| clock(p.fps.secs(f));
        let all = tf!("Everything, {}", long(p.duration()));
        let part = tf!("Marked range, {} to {}", long(a), long(b.min(p.length())));
        if let Some(i) = pick(ui, &[(&all, "", !c.marked), (&part, "", c.marked)]) {
            (c.marked, st.shot.at) = (i == 1, Some(if i == 1 { a } else { frame }));
        }
    }
    if ending {
        ui.horizontal(|ui| {
            ui.weak(t!("Ends with"));
            let all = [
                (t!("The last picture"), t!("Music that is longer fades out in the last second"), !p.sound_end),
                (t!("The last sound"), t!("All of the music, the picture stays black until it ends"), p.sound_end),
            ];
            if let Some(i) = pick(ui, &all) {
                ed.edit().sound_end = i == 1;
            }
        });
    }
    if let Some(lines) = lines {
        ui.horizontal(|ui| {
            ui.weak(t!("Timeline"));
            let name = |l: &(Id, String, (u32, u32))| tf!("{name}, {w} x {h}", name = widgets::seen(&l.1), w = l.2.0, h = l.2.1);
            let now = lines.iter().find(|l| l.0 == st.line).map_or(String::new(), name);
            dropdown("timeline", ui.available_width(), now).show_ui(ui, |ui| {
                for l in &lines {
                    if ui.selectable_label(l.0 == st.line, name(l)).clicked() {
                        (st.line, st.shot.at) = (l.0, None);
                    }
                }
            });
        });
    }
}

/// The captions that get a track of their own.
fn apart(st: &State, p: &Project) -> Vec<String> {
    p.caption_names().into_iter().map(|n| n.0).filter(|n| st.apart.contains(n)).collect()
}

/// What it is called and where it goes, in one line.
fn place(ed: &mut Editor, st: &mut State, p: &Project, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.weak(t!("Name"));
        let name = TextEdit::singleline(&mut st.name).desired_width(ui.available_width() * 0.34);
        ui.add(name);
        ui.add_space(8.0);
        ui.weak(t!("Folder"));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button(t!("Change")).clicked() {
                let ext = ed.settings.export.ext();
                let at = target(st, &ed.settings.export, p);
                st.pick.start(ui.ctx(), move |d| {
                    let d = d.set_directory(at.parent().unwrap_or(&at));
                    if at.extension().is_none_or(|e| e != ext) {
                        return d.pick_folder();
                    }
                    let d = d.add_filter(ext, &[ext]);
                    d.set_file_name(at.file_name().unwrap_or_default().to_string_lossy()).save_file()
                });
            }
            ui.add(TextEdit::singleline(&mut st.folder).desired_width(f32::INFINITY));
        });
    });
}

/// What it will be, what is in the way, and the button. Gives the files to make once it was pressed.
fn footer(
    ed: &mut Editor,
    st: &mut State,
    c: &Choice,
    (p, frame, known): (&Arc<Project>, i64, Option<&[&'static str]>),
    ui: &mut Ui,
) -> Option<Vec<export::Settings>> {
    let path = target(st, c, p);
    let mut set = c.settings(p, frame, path.clone());
    set.mark = marked(ed, c.format);
    set.captions = apart(st, p);
    st.look(p, &set, ui.ctx());
    let (from, to) = p.part(set.range);
    let others: Vec<export::Settings> = c
        .others((p.w, p.h))
        .iter()
        .map(|o| export::Settings { mark: marked(ed, o.format), captions: set.captions.clone(), ..o.settings(p, frame, target(st, o, p)) })
        .collect();
    let secs = p.fps.secs(if c.format == Format::Png { 1 } else { to - from }).max(0.0);
    let frames = (secs * set.fps.f64()).round() as i64;
    if st.exists.as_ref().is_none_or(|e| e.0 != path || e.1.elapsed() > Duration::from_secs(2)) {
        st.exists = Some((
            path.clone(),
            Instant::now(),
            path.exists(),
            path.parent().is_some_and(|d| d.is_dir()),
            path.parent().and_then(free_space),
        ));
    }
    let (exists, folder, free) = st.exists.as_ref().map_or((false, true, None), |e| (e.2, e.3, e.4));
    let none = c.format.video() && known.is_some_and(|k| k.is_empty());
    let gone;
    let trouble = if p.duration() == 0 {
        Some(t!("The timeline is empty, there is nothing to export yet."))
    } else if let Some(m) = p.needs().into_iter().find(|m| ed.is_gone(m)) {
        gone = tf!("{} is missing. File > Find missing files helps you find it again", m.name);
        Some(&*gone)
    } else if st.name.trim().is_empty() {
        Some(t!("Give the video a name."))
    } else if let Some(e) = name_trouble(st.name.trim()) {
        Some(e)
    } else if !folder {
        Some(t!("There is no folder with this name. Click Change to choose one."))
    } else if c.format == Format::Dnxhr && (set.w < 256 || set.h < 120) {
        Some(t!("DNxHR has to be at least 256 x 120. ProRes can be smaller."))
    } else if none {
        Some(t!("This computer can't write this format. Choose another one under All settings."))
    } else if secs <= 0.0 {
        Some(t!("The marked range is empty."))
    } else if set.most.is_some() && set.bitrate.is_some_and(|b| b < choice::LEAST) {
        Some(t!("The video is too long for such a small file. Mark a part of it, or allow a larger file."))
    } else {
        None
    };
    let mut go = None;
    ui.horizontal(|ui| {
        ui.set_min_height(40.0);
        ui.vertical(|ui| {
            ui.set_width(ui.available_width() - 180.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            let copied = st.copied_as();
            let what = what(p, &export::Settings { format: copied.unwrap_or(set.format), ..set.clone() });
            let long = if c.format == Format::Png { String::new() } else { tf!(", {} long", clock(secs)) };
            let part = if c.marked && set.range.is_some() { t!(", marked range only") } else { "" };
            let deep = set.sound_bits().map_or(String::new(), |bits| tf!(", {bits} bit"));
            let names: Vec<_> = others.iter().map(|s| s.format.ext().to_uppercase()).collect();
            let also = if names.is_empty() { String::new() } else { tf!(", also as {}", names.join(", ")) };
            let what = format!("{what}{deep}{long}{part}{also}");
            let frames_of = |s: &export::Settings| if s.format == Format::Png { 1 } else { (secs * s.fps.f64()).round() as i64 };
            let more: u64 = others.iter().map(|s| estimate(s, frames_of(s))).sum();
            let size = st.copied_size().map(|b| b + sound_size(&set, secs));
            let size = size.unwrap_or_else(|| estimate(&set, frames) * files(p, &set) as u64);
            let pixels = frames as f64 * set.w as f64 * set.h as f64;
            let takes = (c.speed > 0.0 && c.format.video() && copied.is_none() && secs > 0.0).then(|| roughly(pixels / c.speed));
            let takes = takes.map_or(String::new(), |time| tf!(", takes about {time}"));
            let text = tf!("{what}, about {}", size_name(size + more)) + &takes;
            if p.duration() > 0 {
                ui.add(Label::new(text).wrap());
            }
            let note = if let Some(t) = trouble {
                RichText::new(t).color(theme::BAD)
            } else if let Some(free) = (st.waits_for(&path) || exists && set.folder()).then(|| st.free(&set)).flatten() {
                RichText::new(tf!("This name is taken, so this export becomes {}.", queue::name(&free))).color(theme::KEY)
            } else if let Some(free) = free.filter(|free| size + more > *free) {
                RichText::new(tf!("Only {} are free in this folder, that may not be enough.", size_name(free))).color(theme::KEY)
            } else if exists {
                RichText::new(tf!(
                    "{} is already there. You will be asked what to do with it.",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ))
                .color(theme::KEY)
            } else if (c.format == Format::Gif || others.iter().any(|s| s.format == Format::Gif)) && secs > 30.0 {
                RichText::new(t!("Long GIFs get huge and need a lot of memory. It is better to mark a short range.")).color(theme::KEY)
            } else if set.folder() {
                RichText::new(tf!("The folder will be called {}.", queue::name(&path))).color(theme::DIM)
            } else {
                let text = if set.most.is_some() {
                    t!("It never gets larger than you allow.")
                } else if st.copied_size().is_some() {
                    t!("Copied pictures are as large as in their files.")
                } else {
                    t!("The actual size depends on what is in the video.")
                };
                RichText::new(text).color(theme::DIM)
            };
            ui.add(Label::new(note).wrap());
            if trouble.is_none() && set.range.is_none() {
                open_slots(p, ui);
                rest_of_the_sound(ed, p, ui);
            }
            if !matches!(c.format, Format::Gif | Format::Frames | Format::Png) {
                credits(ed, p, ui);
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let b = widgets::export("Export").min_size(vec2(160.0, 38.0));
            let r = ui.add_enabled(trouble.is_none(), b);
            crate::ui::tutorial::spot(ui, "export_now", r.rect);
            if r.clicked() {
                // look again, the file may be there since a moment ago
                let mut all: Vec<_> = [set].into_iter().chain(others).collect();
                for s in &mut all {
                    if st.waits_for(&s.path) || s.folder() && s.path.exists() {
                        s.path = st.free(s).unwrap_or(std::mem::take(&mut s.path));
                    }
                }
                go = Some(all);
            }
        });
    });
    go
}

/// How much longer the sound is than the pictures, when there is a difference that one would notice.
fn sound_left(p: &Project) -> Option<i64> {
    let (picture, sound) = p.ends();
    (picture > 0 && p.fps.secs(sound - picture) > 0.1).then_some(sound - picture)
}

/// Is it a question where the video ends? Not when the music is no longer than that, or when an end is marked.
fn ends(c: &Choice, p: &Project) -> bool {
    !(c.format == Format::Png || c.marked && p.range.is_some()) && sound_left(p).is_some() && !p.lies_inside()
}

fn rest_of_the_sound(ed: &mut Editor, p: &Project, ui: &mut Ui) {
    let (format, Some(left)) = (ed.settings.export.format, sound_left(p)) else { return };
    let long = widgets::length(p.fps.secs(left));
    if p.duration() == p.ends().0 {
        if !matches!(format, Format::Gif | Format::Frames) {
            ui.weak(tf!("The sound is {long} longer than the video and fades out with the last picture."));
        }
        return;
    }
    let black = if format.sound_only() {
        t!("The sound goes on for {} after the last picture.")
    } else {
        t!("The last {} are black, until the sound ends.")
    };
    ui.label(RichText::new(black.replace("{}", &long)).color(theme::KEY));
    // A compound clip is as long as all that is in it. From inside of one the timeline around it is not the one that is open.
    if p.lies_inside()
        && p.open == ed.p.open
        && ui.button(t!("End the music with the video")).on_hover_text(t!("It fades out in the last second")).clicked()
    {
        ed.edit().end_sound(p.ends().0);
    }
}

/// one line when a template still has slots without a picture of one's own
fn open_slots(p: &Project, ui: &mut Ui) {
    let text = match p.openings().iter().filter(|c| c.is_open()).count() {
        0 => return,
        1 => t!("1 slot of the template is still empty, its number would show in the video.").into(),
        n => tf!("{n} slots of the template are still empty, their numbers would show in the video."),
    };
    ui.label(RichText::new(text).color(theme::KEY));
}

/// one line when somebody has to be named for a file, or did not allow to earn money with it
fn credits(ed: &mut Editor, p: &Project, ui: &mut Ui) {
    let all = p.credits(p.open);
    if all.is_empty() {
        return;
    }
    let free = all.iter().filter(|c| !c.licence.sells()).count();
    let mut text = if all.len() == 1 { t!("1 file needs credit").into() } else { tf!("{n} files need credit", n = all.len()) };
    if free == 1 {
        text += t!(", 1 not for videos that earn money");
    } else if free > 1 {
        text += &tf!(", {} not for videos that earn money", free);
    }
    text.push('.');
    let copy = credit_text(&all);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(text).color(if free > 0 { theme::KEY } else { theme::DIM }));
        if ui.button(t!("Copy credits")).clicked() {
            ui.ctx().copy_text(copy);
            ed.say("Copied, paste it into the description of your video");
        }
    });
}
