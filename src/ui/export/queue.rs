//! More than one export: they are written one after the other, each from the project as it was when its button was pressed.
use super::{Done, Run, State, clock, size_name, summary};
use crate::export::{self, Progress, Settings, free_beside};
use crate::model::Project;
use crate::ui::widgets::{big, icon_button, icons, seen};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Align, Label, Layout, RichText, Ui, vec2};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime};

pub(super) struct Job {
    pub project: Arc<Project>,
    pub set: Settings,
    /// the file it may replace, as it was when somebody said yes to that
    old: Option<SystemTime>,
    pub done: Option<Done>,
}

fn changed(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn size(path: &Path) -> u64 {
    let len = |m: std::io::Result<std::fs::Metadata>| m.map_or(0, |m| m.len());
    std::fs::read_dir(path).map_or_else(|_| len(path.metadata()), |all| all.flatten().map(|e| len(e.metadata())).sum())
}

pub(super) fn name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

impl State {
    fn now(&self) -> usize {
        self.jobs.iter().position(|j| j.done.is_none()).unwrap_or(self.jobs.len())
    }
    pub fn waiting(&self) -> usize {
        self.jobs.iter().filter(|j| j.done.is_none()).count() - self.run.is_some() as usize
    }
    /// will an export that is on its way write this file
    pub(super) fn waits_for(&self, path: &Path) -> bool {
        self.jobs.iter().any(|j| j.done.is_none() && j.set.path == path)
    }
    pub(super) fn free(&self, set: &Settings) -> Option<PathBuf> {
        free_beside(&set.path, set.folder(), |p| self.waits_for(p))
    }
    /// End the one that runs, the next one follows.
    pub(super) fn cancel(&mut self) {
        self.then_close = false; // or the window would be gone right after
        if let Some(r) = &self.run {
            r.prog.stop.store(true, Ordering::Relaxed);
        }
    }
    pub fn stop(&mut self) {
        let last = self.now() + self.run.is_some() as usize;
        self.jobs.truncate(last);
        self.cancel();
    }
    pub fn close_after(&mut self) {
        self.then_close = true;
    }
    /// Once all are done, for those who wanted to leave: true to close, false when something went wrong.
    pub fn closes(&mut self) -> Option<bool> {
        let now = !self.running() && std::mem::take(&mut self.then_close);
        now.then(|| self.bad() == 0)
    }
    fn bad(&self) -> usize {
        self.jobs.iter().filter(|j| j.done.as_ref().is_some_and(|d| d.result.is_err())).count()
    }
    pub fn title(&self) -> String {
        let Some(part) = self.progress() else { return t!("Export").into() };
        let more = if self.waiting() > 0 { tf!(", {} more", self.waiting()) } else { String::new() };
        tf!("Exporting {:.0}%{more}", (part * 100.0).floor())
    }
    /// of the window while something runs, with a name only when there are several
    pub(super) fn heading(&self) -> String {
        let j = self.jobs.get(self.now()).filter(|_| self.jobs.len() > 1);
        j.map_or(t!("Exporting").into(), |j| tf!("Exporting {}", seen(&name(&j.set.path))))
    }
    /// Move the `i`th to another place among those that wait.
    fn shift(&mut self, i: usize, by: isize) {
        let first = self.now() + self.run.is_some() as usize;
        if let Some(to) = i.checked_add_signed(by).filter(|to| *to >= first && *to < self.jobs.len()) {
            self.jobs.swap(i, to);
        }
    }
}

/// The plain way to start exports: these files out of this project, one after the other and after those that are on their way.
pub fn begin(ed: &mut Editor, st: &mut State, p: &Arc<Project>, all: Vec<Settings>) {
    ed.settings.export.folder = PathBuf::from(st.folder.trim());
    ed.save_settings();
    all.into_iter().for_each(|set| add(ed, st, p, set));
}

fn add(ed: &Editor, st: &mut State, p: &Arc<Project>, set: Settings) {
    st.jobs.push(Job { project: p.clone(), old: changed(&set.path), set, done: None });
    (st.more, st.exists) = (false, None);
    next(ed, st);
}

/// Start the first that waits, when nothing runs.
fn next(ed: &Editor, st: &mut State) {
    if st.run.is_some() {
        return;
    }
    let Some(j) = st.jobs.iter_mut().find(|j| j.done.is_none()) else { return };
    // a yes to replacing a file is only good for the file that was there
    j.set.replace &= changed(&j.set.path) == j.old;
    let prog = Arc::new(Progress::default());
    st.run = Some(Run { prog: prog.clone(), start: Instant::now(), left: Default::default(), seen: None, taken: None });
    let (p, set, gpu, bank) = (j.project.clone(), j.set.clone(), ed.renderer.gpu.clone(), ed.bank.fork());
    std::thread::spawn(move || export::run(&p, &set, gpu, &bank, &prog));
}

/// notice the end of an export, also with the window closed
pub(super) fn follow(ed: &mut Editor, st: &mut State, ctx: &egui::Context) {
    let Some(r) = &mut st.run else { return };
    ctx.request_repaint_after(Duration::from_millis(150));
    let done = r.prog.done.load(Ordering::Relaxed);
    if r.prog.stage.lock().unwrap().is_empty() {
        r.left.next(Instant::now(), done, r.prog.total.load(Ordering::Relaxed));
    }
    let Some(result) = r.prog.end.lock().unwrap().take() else { return };
    let took = r.start.elapsed();
    let (notes, left) = (std::mem::take(&mut *r.prog.notes.lock().unwrap()), r.prog.left.load(Ordering::Relaxed));
    let mut finds = std::mem::take(&mut *r.prog.finds.lock().unwrap());
    finds.sort_by(|a, b| a.at.total_cmp(&b.at));
    let i = st.now();
    let (set, copied) = (&st.jobs[i].set, notes.is_empty() && st.jobs[i].set.copy != export::Copy::No);
    if result.is_ok() && set.format.video() && !copied && done > 60 {
        ed.settings.export.speed = done as f64 * set.w as f64 * set.h as f64 / took.as_secs_f64().max(0.1);
    }
    st.run = None;
    st.exists = None;
    match &result {
        Err(e) if e == export::CANCELLED => ed.say("Export cancelled, nothing was left behind"),
        Err(_) if !ed.show_export => ed.complain(tf!("The export of {} did not work. Open Export to see why", name(&st.jobs[i].set.path))),
        Ok(p) if !ed.show_export => {
            ed.say(tf!("Exported {}", name(p)));
            notes.iter().for_each(|n| ed.say(n));
            if !finds.is_empty() {
                ed.say(tf!("{} places in it are worth another look, see Export", finds.len()));
            }
        }
        _ => {}
    }
    if result.as_ref().is_err_and(|e| e == export::CANCELLED) {
        st.jobs.remove(i);
    } else {
        let bytes = result.as_ref().ok().map_or(0, |p| size(p));
        let result = result.map_err(|e| e.chars().take(1).flat_map(char::to_uppercase).chain(e.chars().skip(1)).collect::<String>());
        // the sound of the same video in another format has the same silence
        let p = &st.jobs[i].project;
        let told = st.jobs[..i].iter().filter(|j| Arc::ptr_eq(&j.project, p)).filter_map(|j| j.done.as_ref());
        let told: Vec<_> = told.flat_map(|d| d.finds.clone()).collect();
        finds.retain(|f| !told.contains(f));
        st.jobs[i].done = Some(Done { result, took, bytes, notes, finds, left });
    }
    next(ed, st);
}

/// Over the settings of one more export: what is on its way already.
pub(super) fn above(st: &mut State, ui: &mut Ui) {
    if !st.more {
        return;
    }
    ui.horizontal(|ui| {
        if ui.add(big("Back")).clicked() {
            st.more = false;
        }
        let text = match (&st.run, st.jobs.get(st.now())) {
            (Some(_), Some(j)) => tf!("{} is being exported. This one starts after it.", seen(&name(&j.set.path))),
            _ => t!("The others are done.").into(),
        };
        ui.add(Label::new(RichText::new(text).weak()).truncate());
    });
    ui.add_space(6.0);
}

/// Under the export that runs: one more, and all the others.
pub(super) fn below(ed: &mut Editor, st: &mut State, ui: &mut Ui) {
    if st.run.is_none() || st.more {
        return; // it ended or was asked for in this very frame
    }
    ui.add_space(4.0);
    ui.separator();
    ui.horizontal(|ui| {
        ui.set_min_height(theme::BAR);
        if ui
            .add(big("Export another"))
            .on_hover_text(t!("Another size, a part or another project. It waits until this one is done"))
            .clicked()
        {
            st.more = true;
        }
        if st.waiting() > 0 || st.then_close {
            ui.add_space(8.0);
            ui.checkbox(&mut st.then_close, t!("Close rustcut when all are done"));
        }
    });
    if st.jobs.len() > 1 {
        list(ed, st, ui);
    }
}

pub(super) fn finished(ed: &mut Editor, st: &mut State, high: f32, ui: &mut Ui) {
    let (bad, all) = (st.bad(), st.jobs.len());
    let text = if bad == 0 && all == 2 {
        t!("Both exports are ready").into()
    } else if bad == 0 {
        tf!("All {all} exports are ready")
    } else {
        tf!("{bad} of {all} exports did not work")
    };
    let mut shot = std::mem::take(&mut st.shot);
    let seen = st.jobs.iter().find(|j| !j.set.format.sound_only()).map(|j| (j.project.clone(), j.set.clone()));
    let picture = |ed: &Editor, ui: &mut Ui, rect| {
        if let Some((p, set)) = seen {
            super::going::still(ed, &mut shot, &p, &set, ui, rect);
        }
    };
    super::beside(ed, ui, high, picture, |ed, ui| {
        ui.label(RichText::new(text).font(theme::strong(theme::BIG)));
        list(ed, st, ui);
        let film = st.jobs.iter().find_map(|j| Some((j, j.done.as_ref()?.result.as_ref().ok()?)).filter(|j| j.0.set.format.video()));
        if let Some((j, path)) = film {
            ui.add_space(8.0);
            super::share::row(ed, ui, &j.project, &j.set, path);
        }
        ui.add_space(14.0);
        if st.run.is_none() && ui.add(big("Export again")).clicked() {
            st.jobs.clear();
            st.exists = None;
        }
    });
    st.shot = shot;
}

enum Do {
    Up,
    Down,
    Remove,
    Again,
    /// to this second of its timeline
    Look(f64),
}

fn list(ed: &mut Editor, st: &mut State, ui: &mut Ui) {
    let (now, running) = (st.now(), st.run.is_some());
    let first = now + running as usize;
    let mut act = None;
    let room = (ui.ctx().content_rect().height() - 330.0).max(110.0);
    egui::ScrollArea::vertical().id_salt("exports").max_height(room).show(ui, |ui| {
        for (i, j) in st.jobs.iter().enumerate().filter(|(i, _)| !running || *i != now) {
            if i == 0 && now > 0 && running || i == first {
                ui.add_space(6.0);
                ui.weak(if i < now { t!("Done") } else { t!("Next") });
            }
            ui.push_id(i, |ui| row(ed, j, (i > first, i + 1 < st.jobs.len()), ui, |a| act = Some((i, a))));
        }
    });
    let Some((i, act)) = act else { return };
    match act {
        Do::Up => st.shift(i, -1),
        Do::Down => st.shift(i, 1),
        Do::Remove => _ = st.jobs.remove(i),
        Do::Look(at) => {
            let p = st.jobs[i].project.clone();
            super::go_to(ed, &p, at);
        }
        Do::Again => {
            let j = st.jobs.remove(i);
            st.jobs.push(Job { done: None, ..j });
            next(ed, st);
        }
    }
}

/// One export with its name, what it is or became, and what can be done with it. `can` says whether it can go up and down.
fn row(ed: &mut Editor, j: &Job, can: (bool, bool), ui: &mut Ui, mut act: impl FnMut(Do)) {
    let path = j.done.as_ref().and_then(|d| d.result.as_ref().ok()).unwrap_or(&j.set.path);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), theme::BAR), Layout::right_to_left(Align::Center), |ui| {
        let about = match &j.done {
            None => {
                if icon_button(ui, icons::X, None, "Remove").on_hover_text(t!("Remove it from the list")).clicked() {
                    act(Do::Remove);
                }
                for (on, icon, word, a) in
                    [(can.1, icons::ARROW_DOWN, t!("Later"), Do::Down), (can.0, icons::ARROW_UP, t!("Earlier"), Do::Up)]
                {
                    if ui.add_enabled_ui(on, |ui| icon_button(ui, icon, None, word)).inner.on_hover_text(word).clicked() {
                        act(a);
                    }
                }
                RichText::new(summary(&j.project, &j.set)).weak()
            }
            Some(Done { result: Ok(path), took, bytes, .. }) => {
                let folder = path.is_dir();
                if !folder && icon_button(ui, icons::PLAY, None, "Open file").on_hover_text(t!("Open file")).clicked() {
                    super::open_with_system(path);
                }
                if !folder && icon_button(ui, icons::COPY, None, "Copy the file").on_hover_text(t!("Copy the file")).clicked() {
                    super::going::take_along(ed, path);
                }
                let word = if folder { t!("Open folder") } else { t!("Show in folder") };
                if icon_button(ui, icons::FOLDER_OPEN, None, word).on_hover_text(word).clicked() {
                    if folder { super::open_with_system(path) } else { super::show_in_folder(path) }
                }
                RichText::new(tf!("{}, finished in {}", size_name(*bytes), clock(took.as_secs_f64()))).weak()
            }
            Some(Done { result: Err(e), .. }) => {
                if icon_button(ui, icons::COPY, None, "Copy the message").on_hover_text(t!("Copy the message")).clicked() {
                    ui.ctx().copy_text(e.clone());
                }
                if icon_button(ui, icons::ARROW_CLOCKWISE, None, "Try again")
                    .on_hover_text(t!("Try again, with the same project"))
                    .clicked()
                {
                    act(Do::Again);
                }
                RichText::new(t!("Did not work")).color(theme::BAD)
            }
        };
        ui.label(about);
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.add(Label::new(seen(&name(path))).truncate()).on_hover_text(path.display().to_string());
        });
    });
    match &j.done {
        Some(Done { result: Err(e), .. }) => {
            ui.label(e.split("\n\n").next().unwrap_or(e)).on_hover_text(e);
        }
        Some(d) => {
            d.notes.iter().for_each(|n| _ = ui.weak(n));
            super::places(ui, &d.finds).into_iter().for_each(|at| act(Do::Look(at)));
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::{CANCELLED, Format};
    use crate::media::probe;
    use crate::media::tests::{clear, dir};
    use crate::model::{Clip, Fps, Kind, MATERIAL_PRESETS, TextStyle};
    use crate::render::{Gpu, Renderer};

    fn editor(frames: i64) -> Editor {
        let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
        let mut p = Project { w: 160, h: 90, ..Default::default() };
        let id = p.id();
        p.insert(0, Clip::new(id, Kind::Text(TextStyle::default()), 0, frames));
        ed.replace_project(p, None);
        ed
    }
    fn set(p: &Project, path: PathBuf) -> Settings {
        Settings { encoder: "libx264".into(), ..Settings::new(p, path, Format::H264) }
    }
    fn go_on(ed: &mut Editor, st: &mut State, end: impl Fn(&State) -> bool) {
        let (start, ctx) = (Instant::now(), ed.ctx.clone());
        while !end(st) {
            assert!(start.elapsed() < Duration::from_secs(90), "an export never ends");
            follow(ed, st, &ctx);
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    fn results(st: &State) -> Vec<Option<String>> {
        st.jobs.iter().map(|j| Some(name(j.done.as_ref()?.result.as_ref().ok()?))).collect()
    }

    #[test]
    fn each_waits_its_turn_and_keeps_its_project() {
        let d = dir("queue");
        let (mut ed, mut st) = (editor(6), State::default());
        let add = |ed: &Editor, st: &mut State, name: &str| super::add(ed, st, &ed.p.clone(), set(&ed.p, d.join(name)));
        add(&ed, &mut st, "wide.mp4");
        assert!(st.running() && st.waiting() == 0 && st.title().starts_with("Exporting 0%"), "{}", st.title());
        (ed.edit().w, ed.edit().h) = (90, 160);
        add(&ed, &mut st, "tall.mp4");
        ed.edit().tracks[0].clips[0].len = 20;
        for n in ["long.mp4", "gone.mp4"] {
            add(&ed, &mut st, n);
        }
        assert!(st.waiting() == 3 && st.title().ends_with("%, 3 more"), "{}", st.title());
        ed.edit().tracks[0].clips.clear();
        st.shift(1, -1);
        st.shift(3, 1);
        st.shift(2, -1);
        assert_eq!(st.jobs.iter().map(|j| name(&j.set.path)).collect::<Vec<_>>(), ["wide.mp4", "long.mp4", "tall.mp4", "gone.mp4"]);
        st.jobs.remove(3);
        go_on(&mut ed, &mut st, |st| st.now() == 1);
        assert!(st.running() && !d.join("tall.mp4").exists());
        go_on(&mut ed, &mut st, |st| !st.running());
        for (n, w, h, frames) in [("wide.mp4", 160, 90, 6), ("tall.mp4", 90, 160, 6), ("long.mp4", 90, 160, 20)] {
            let m = probe(&d.join(n)).unwrap();
            assert_eq!((m.w, m.h, (m.dur * 30.0).round()), (w, h, frames as f64), "{n}");
        }
        let when = |n: &str| changed(&d.join(n)).unwrap();
        assert!(when("wide.mp4") <= when("long.mp4") && when("long.mp4") <= when("tall.mp4"));
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 3, "nothing else is left");
        clear(&d);
    }

    #[test]
    fn a_hole_in_the_video_is_told_once() {
        let d = dir("queue-hole");
        let (mut ed, mut st) = (editor(20), State::default());
        let p = ed.edit();
        let id = p.id();
        let full = |id, start| {
            let mut c = Clip::new(id, Kind::Adjust, start, 20);
            c.kind = MATERIAL_PRESETS.iter().find(|m| m.name == "Colour bars").unwrap().clip(Fps { num: 30, den: 1 }, 20).kind;
            c
        };
        p.tracks[0].clips = vec![full(id, 0), full(id + 1, 23)];
        (p.magnetic, p.next_id) = (false, id + 2);
        let all = ["a.mp4", "b.mkv"].map(|n| set(&ed.p, d.join(n)));
        all.into_iter().for_each(|s| add(&ed, &mut st, &ed.p.clone(), s));
        go_on(&mut ed, &mut st, |st| !st.running());
        let finds = |i: usize| st.jobs[i].done.as_ref().unwrap().finds.clone();
        let hole = crate::export::Flaw { what: crate::export::What::Black, at: ed.p.fps.secs(20), len: ed.p.fps.secs(3) };
        assert_eq!((finds(0), finds(1)), (vec![hole], vec![]));
        super::super::go_to(&mut ed, &st.jobs[0].project.clone(), hole.at);
        assert_eq!(ed.head(), 20);
        clear(&d);
    }

    #[test]
    fn a_failure_stops_nobody_and_old_files_stay() {
        let d = dir("queue_bad");
        let (mut ed, mut st) = (editor(4), State::default());
        let mine = d.join("mine.mp4");
        std::fs::write(&mine, "precious").unwrap();
        let p = ed.p.clone();
        add(&ed, &mut st, &p, set(&p, d.join("a.mp4")));
        add(&ed, &mut st, &p, set(&p, d.join("nowhere/b.mp4")));
        add(&ed, &mut st, &p, Settings { replace: true, ..set(&p, mine.clone()) });
        assert!(st.waits_for(&mine) && st.free(&set(&p, mine.clone())) == Some(d.join("mine 2.mp4")));
        let new = SystemTime::now() + Duration::from_secs(5);
        std::fs::File::options().append(true).open(&mine).unwrap().set_modified(new).unwrap();
        add(&ed, &mut st, &p, set(&p, d.join("a.mp4")));
        st.close_after();
        assert_eq!(st.closes(), None);
        go_on(&mut ed, &mut st, |st| !st.running());
        let some = |s: &str| Some(s.to_string());
        assert_eq!(results(&st), [some("a.mp4"), None, some("mine 2.mp4"), some("a 2.mp4")]);
        assert_eq!(std::fs::read(&mine).unwrap(), b"precious");
        assert_eq!((st.closes(), st.closes()), (Some(false), None), "it stays open to show what went wrong");
        std::fs::create_dir(d.join("nowhere")).unwrap();
        let j = st.jobs.remove(1);
        st.jobs.push(Job { done: None, ..j });
        next(&ed, &mut st);
        go_on(&mut ed, &mut st, |st| !st.running());
        assert_eq!(results(&st)[3], some("b.mp4"));
        clear(&d);
    }

    #[test]
    fn cancelling_one_or_all() {
        let d = dir("queue_cancel");
        let (mut ed, mut st) = (editor(100_000), State::default());
        let long = ed.p.clone();
        ed.edit().tracks[0].clips[0].len = 4;
        let short = ed.p.clone();
        add(&ed, &mut st, &long, set(&long, d.join("long.mp4")));
        add(&ed, &mut st, &short, set(&short, d.join("short.mp4")));
        add(&ed, &mut st, &long, set(&long, d.join("other.mp4")));
        add(&ed, &mut st, &short, set(&short, d.join("last.mp4")));
        st.close_after();
        st.cancel();
        go_on(&mut ed, &mut st, |st| st.now() == 1);
        assert_eq!(results(&st), [Some("short.mp4".to_string()), None, None], "the next one took its place");
        st.close_after();
        st.stop();
        assert_eq!((st.jobs.len(), st.waiting(), st.running()), (2, 0, true), "it runs until ffmpeg is gone");
        go_on(&mut ed, &mut st, |st| !st.running());
        assert_eq!((results(&st), st.closes()), (vec![Some("short.mp4".to_string())], None));
        assert!(ed.toasts.iter().any(|t| t.0.contains("cancelled")) && CANCELLED == "cancelled");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "no part of the others is left");
        add(&ed, &mut st, &short, set(&short, d.join("one.mp4")));
        st.close_after();
        go_on(&mut ed, &mut st, |st| !st.running());
        assert_eq!(st.closes(), Some(true));
        clear(&d);
    }
}
