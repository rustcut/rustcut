//! The window "Timeline for another editor": which program, what it does not get, and the files it is given.
use crate::exchange::{Preview, Program, Progress, Wish, preview, renderer, send};
use crate::export::CANCELLED;
use crate::model::*;
use crate::ui::export::{show_in_folder, size_name};
use crate::ui::files::{Pick, name_trouble, videos};
use crate::ui::widgets::{big, main, seen, window};
use crate::ui::{Action, Editor, Msg, theme};
use eframe::egui::{self, Align, Layout, RichText, ScrollArea, TextEdit, Ui, vec2};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

const WIDE: f32 = 430.0;

/// what somebody chose last time
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    to: Program,
    collect: bool,
    bake: bool,
    titles: bool,
}

impl Default for Choice {
    fn default() -> Choice {
        Choice { to: Program::Premiere, collect: false, bake: false, titles: false }
    }
}

#[derive(Default)]
pub struct State {
    open: bool,
    name: String,
    folder: String,
    pick: Pick,
    /// what was looked at, and what was found in it
    asked: Option<(Arc<Project>, Wish)>,
    looks: bool,
    looked: Option<Preview>,
    job: Option<Arc<Progress>>,
    done: Option<Result<PathBuf, String>>,
}

impl State {
    /// another project is opened, what is being written goes on
    pub fn forget(&mut self) {
        if self.job.is_none() {
            *self = State::default();
        }
    }
    pub fn running(&self) -> bool {
        self.job.is_some()
    }
}

impl Editor {
    pub fn send_timeline(&mut self) {
        self.show_export = false;
        let st = &mut self.exchange;
        st.open = true;
        if st.job.is_some() {
            return;
        }
        (st.done, st.asked) = (None, None);
        if st.name.is_empty() {
            st.name = self.path.as_ref().and_then(|p| p.file_stem()).map_or(t!("My video").into(), |s| s.to_string_lossy().into_owned());
            let folder = &self.settings.export.folder;
            st.folder = if folder.is_dir() { folder.clone() } else { videos() }.to_string_lossy().into_owned();
        }
    }

    /// The whole video, also for somebody who is inside of a compound clip.
    fn whole(&self) -> Arc<Project> {
        let main = self.way().first().copied().filter(|m| *m != self.p.open && self.p.uses(self.p.open) > 0);
        main.map_or(self.p.clone(), |m| Arc::new(self.seen_from(m).0))
    }
}

/// the row in the export window that leads here
pub fn offer(ed: &mut Editor, ui: &mut Ui) {
    ui.weak(t!("Or"));
    let hint = t!("To go on in Premiere Pro, DaVinci Resolve, Final Cut Pro or another program. It gets your cuts, not a finished video");
    if ui.button(t!("Timeline for another editor")).on_hover_text(hint).clicked() {
        ed.act(Action::SendTimeline);
    }
    ui.end_row();
}

pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    let mut st = std::mem::take(&mut ed.exchange);
    if let Some(p) = st.pick.poll() {
        st.folder = p.to_string_lossy().into_owned();
    }
    let mut open = st.open;
    let (job, ready) = (st.job.clone(), matches!(st.done, Some(Ok(_))));
    window(ctx, "Timeline for another editor", "exchange", &mut open, WIDE + 90.0, None, |ui| match job {
        Some(on) => running(&on, ui),
        None if ready => finished(ed, &mut st, ui),
        None => choose(ed, &mut st, ui),
    });
    st.open &= open;
    ed.exchange = st;
}

fn running(on: &Progress, ui: &mut Ui) {
    let (baked, bakes) = (on.baked.load(Relaxed), on.bakes.load(Relaxed));
    let (copied, bytes) = (on.copy.done.load(Relaxed), on.bytes.load(Relaxed) as u64);
    let part = |n: f32, of: f32| if of > 0.0 { n / of } else { 0.0 };
    let bar = if bakes > 0 {
        ui.label(tf!("Making files of clips: {} of {}", baked + 1, bakes));
        let one = part(on.bake.done.load(Relaxed) as f32, on.bake.total.load(Relaxed) as f32);
        (baked as f32 + one.min(1.0)) / bakes as f32
    } else if bytes > 0 {
        ui.label(tf!("{} of {} copied", size_name(copied), size_name(bytes)));
        part(copied as f32, bytes as f32)
    } else {
        ui.label(t!("Looking at the files..."));
        0.0
    };
    ui.add_space(4.0);
    ui.add(egui::ProgressBar::new(bar).desired_height(8.0).corner_radius(theme::ROUND).fill(theme::accent()));
    ui.add_space(8.0);
    ui.weak(t!("You can go on working. What you change now is not in it."));
    ui.add_space(8.0);
    if ui.add(big("Stop")).clicked() {
        on.stop();
    }
    ui.ctx().request_repaint_after(Duration::from_millis(100));
}

fn finished(ed: &mut Editor, st: &mut State, ui: &mut Ui) {
    let Some(Ok(file)) = &st.done else { return };
    ui.label(t!("The timeline is ready."));
    ui.add_space(2.0);
    ui.add(egui::Label::new(RichText::new(file.display().to_string()).weak()).wrap());
    ui.add_space(8.0);
    ui.add(egui::Label::new(t!(ed.settings.exchange.to.how())).wrap());
    ui.add_space(10.0);
    let (mut back, mut close) = (false, false);
    ui.horizontal(|ui| {
        if ui.add(main("Show in folder")).clicked() {
            show_in_folder(file);
        }
        back = ui.add(big("Back")).clicked();
        close = ui.add(big("Close")).clicked();
    });
    if back || close {
        (st.done, st.asked, st.open) = (None, None, !close);
    }
}

fn choose(ed: &mut Editor, st: &mut State, ui: &mut Ui) {
    let p = ed.whole();
    let c = &mut ed.settings.exchange;
    let before = c.clone();
    ui.add(
        egui::Label::new(
            RichText::new(t!("Another program goes on with your cuts, tracks, sounds and keyframes. Your files stay as they are.")).weak(),
        )
        .wrap(),
    );
    ui.add_space(8.0);
    egui::Grid::new("exchange").num_columns(2).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
        ui.weak(t!("For"));
        ui.horizontal(|ui| {
            for (to, name) in Program::ALL {
                ui.selectable_value(&mut c.to, to, t!(name));
            }
        });
        ui.end_row();
        ui.weak(t!("Name"));
        ui.add(TextEdit::singleline(&mut st.name).desired_width(WIDE));
        ui.end_row();
        ui.weak(t!("Folder"));
        ui.allocate_ui_with_layout(vec2(WIDE, theme::ROW), Layout::right_to_left(Align::Center), |ui| {
            if ui.button(t!("Change")).clicked() {
                let at = st.folder.clone();
                st.pick.start(ui.ctx(), move |d| d.set_directory(at).pick_folder());
            }
            ui.add(TextEdit::singleline(&mut st.folder).desired_width(f32::INFINITY));
        });
        ui.end_row();
    });
    ui.add_space(4.0);
    ui.checkbox(&mut c.collect, t!("Copy the media too, into one folder with the timeline"))
        .on_hover_text(t!("To take all of it to another computer. Without this the timeline points to your files where they are now"));
    let clips = t!("Make video files of clips that would look different");
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut c.bake, clips)
            .on_hover_text(t!("They look and sound as they do here, but their effects can't be changed there any more"));
        if let Some(l) = st.looked.as_ref().filter(|l| l.bakes > 0) {
            let size = size_name(l.bytes);
            ui.weak(if l.bakes == 1 { tf!("1 clip, about {size}") } else { tf!("{n} clips, about {size}", n = l.bakes) });
        }
    });
    let (bake, some) = (c.bake, st.looked.as_ref().is_some_and(|l| l.titles > 0));
    if some || c.titles {
        ui.add_enabled_ui(bake, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(20.0);
                ui.checkbox(&mut c.titles, t!("Titles too"))
                    .on_hover_text(t!("Without this they are text you can still edit, in a plainer look"));
            });
        });
    }
    let c = c.clone();
    if c != before {
        ed.save_settings();
    }

    let order = Wish {
        to: c.to,
        name: st.name.trim().into(),
        folder: PathBuf::from(st.folder.trim()),
        collect: c.collect,
        bake: c.bake,
        titles: c.titles && c.bake,
    };
    // the name and the folder change nothing in it
    let plain = Wish { name: String::new(), folder: PathBuf::new(), collect: false, ..order.clone() };
    let same = st.asked.as_ref().is_some_and(|(q, o)| Arc::ptr_eq(q, &ed.p) && *o == plain);
    if !same && !st.looks {
        (st.asked, st.looks) = (Some((ed.p.clone(), plain.clone())), true);
        let (q, gpu, bank) = (p.clone(), ed.renderer.gpu.clone(), ed.bank.fork());
        ed.spawn_here(move || {
            let found = preview(&q, &plain, &mut renderer(gpu, &bank));
            Msg::Do(Box::new(move |ed| (ed.exchange.looked, ed.exchange.looks) = (Some(found), false)))
        });
    }
    ui.add_space(8.0);
    let fresh = same && !st.looks;
    ui.vertical(|ui| {
        // another program loses something else, the buttons below stay where they are
        ui.set_min_height(room(ui));
        match &st.looked {
            None => _ = ui.weak(t!("Looking at the timeline...")),
            Some(l) => ui.add_enabled_ui(fresh, |ui| lost(l, ui)).inner,
        }
    });
    if let Some(Err(e)) = &st.done {
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(e).color(theme::BAD)).wrap());
    }
    ui.add_space(8.0);
    let trouble = match () {
        _ if p.length() == 0 => Some(t!("The timeline is empty, there is nothing to export yet.")),
        _ if order.name.is_empty() => Some(t!("Give it a name.")),
        _ if name_trouble(&order.name).is_some() => name_trouble(&order.name),
        _ if !order.folder.is_dir() => Some(t!("There is no folder with this name. Click Change to choose one.")),
        _ => None,
    };
    ui.horizontal(|ui| {
        let go = ui.add_enabled(trouble.is_none() && fresh, main("Save timeline")).clicked();
        if ui.add(big("Cancel")).clicked() {
            st.open = false;
        }
        if let Some(why) = trouble {
            ui.label(RichText::new(why).color(theme::BAD));
        }
        if go {
            let on = Arc::new(Progress::default());
            (st.job, st.done) = (Some(on.clone()), None);
            crate::ui::plugins::catch_up(ed);
            let (gpu, bank) = (ed.renderer.gpu.clone(), ed.bank.fork());
            ed.spawn(move || {
                let done = send(&p, &order, gpu, &bank, &on);
                Msg::Do(Box::new(move |ed| ended(ed, done)))
            });
        }
    });
}

/// for what is lost, so that the buttons below stay on the screen
fn room(ui: &Ui) -> f32 {
    (ui.ctx().content_rect().height() - 460.0).clamp(125.0, 230.0)
}

/// What the other program does not get, each with the names of its clips.
fn lost(l: &Preview, ui: &mut Ui) {
    let gone: Vec<_> = l.lost.iter().filter(|(l, _)| !l.fine()).collect();
    let fine = l.lost.iter().filter(|(l, _)| l.fine());
    if gone.is_empty() {
        ui.label(t!("Everything on the timeline goes along."));
    } else {
        ui.label(RichText::new(t!("Not everything goes along:")).color(theme::KEY));
        ui.add_space(2.0);
        let room = room(ui) - 45.0;
        ScrollArea::vertical().max_height(room).auto_shrink([false, true]).show(ui, |ui| {
            for (what, names) in &gone {
                ui.add(egui::Label::new(t!(what.text())).wrap());
                ui.indent(what.text(), |ui| ui.add(egui::Label::new(RichText::new(some(names)).weak()).wrap()));
            }
        });
    }
    ui.add_space(4.0);
    for (what, _) in fine {
        ui.weak(t!(what.text()));
    }
}

/// the first names, each once and with how often it comes
fn some(names: &[String]) -> String {
    let mut all: Vec<(&str, usize)> = vec![];
    for n in names {
        match all.iter_mut().find(|a| a.0 == n) {
            Some(a) => a.1 += 1,
            None => all.push((n, 1)),
        }
    }
    let show = |(name, n): &(&str, usize)| {
        let name = seen(&crate::lang::given(name)).to_string();
        if *n == 1 { name } else { format!("{name} ({n})") }
    };
    let first = all.iter().take(6).map(show).collect::<Vec<_>>().join(", ");
    let more = all.len().saturating_sub(6);
    if more == 0 { first } else { tf!("{first} and {more} more") }
}

fn ended(ed: &mut Editor, done: Result<PathBuf, String>) {
    ed.exchange.job = None;
    ed.exchange.asked = None;
    match done {
        Err(e) if e == CANCELLED => ed.say("Stopped, nothing was left behind"),
        done => {
            ed.exchange.open = true;
            ed.exchange.done = Some(done);
        }
    }
}
