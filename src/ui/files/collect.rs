//! The window that copies a project with all of its files into one folder. The copying goes on when it is closed.
use super::named;
use crate::collect::{Plan, Progress, collect, only_used, plan};
use crate::export::CANCELLED;
use crate::media::free_space;
use crate::model::*;
use crate::ui::export::{show_in_folder, size_name};
use crate::ui::widgets::{big, main, seen, window};
use crate::ui::{Editor, Msg, theme};
use eframe::egui::{self, RichText, TextEdit, vec2};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

pub struct Collecting {
    open: bool,
    name: String,
    folder: String,
    all: bool,
    /// what was looked at: with or without unused files, and where they go
    asked: Option<(bool, String)>,
    looked: Option<Arc<Looked>>,
    job: Option<(Arc<Progress>, u64)>,
    done: Option<Result<PathBuf, String>>,
}

struct Looked {
    p: Project,
    plan: Plan,
    free: Option<u64>,
}

impl Editor {
    pub fn collect_files(&mut self) {
        if self.files.copying() {
            self.files.collecting.iter_mut().for_each(|c| c.open = true);
            return;
        }
        crate::ui::plugins::catch_up(self);
        let name = self.path.as_ref().and_then(|p| p.file_stem()).map_or(t!("My project").into(), |s| s.to_string_lossy().into_owned());
        let folder = self.projects().to_string_lossy().into_owned();
        self.files.collecting = Some(Collecting { open: true, name, folder, all: true, asked: None, looked: None, job: None, done: None });
    }
}

impl super::State {
    pub fn copying(&self) -> bool {
        self.collecting.as_ref().is_some_and(|c| c.job.is_some())
    }
}

/// what does not come along, whose licences are not ours to decide on
fn left_out(ed: &Editor) -> Vec<String> {
    let fonts = ed.p.kept_tracks().flat_map(|t| &t.clips).filter_map(|c| if let Kind::Text(s) = &c.kind { Some(&s.font) } else { None });
    let fonts = fonts.filter(|f| !f.is_empty() && *f != EMOJI).cloned();
    let plugins = ed.p.sound_effects().filter_map(|e| e.plugin()).map(|p| p.of.name.to_string());
    fonts.chain(plugins).collect::<BTreeSet<_>>().into_iter().collect()
}

pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    let Some(mut c) = ed.files.collecting.take() else { return };
    if let Some(p) = ed.files.pick.poll() {
        c.folder = p.to_string_lossy().into_owned();
    }
    let asks = (c.all, c.folder.clone());
    if c.job.is_none() && c.done.is_none() && c.asked.as_ref() != Some(&asks) && (c.asked.is_none() || c.looked.is_some()) {
        c.asked = Some(asks.clone());
        c.looked = None;
        let p = ed.p.clone();
        ed.spawn_here(move || {
            let p = if asks.0 { (*p).clone() } else { only_used(&p) };
            let looked = Arc::new(Looked { plan: plan(&p), p, free: free_space(Path::new(asks.1.trim())) });
            Msg::Do(Box::new(move |ed| ed.files.collecting.iter_mut().for_each(|c| c.looked = Some(looked.clone()))))
        });
    }
    let mut open = c.open;
    let mut close = false;
    window(ctx, "Collect files", "collecting", &mut open, 460.0, None, |ui| match (&c.job, &c.done) {
        (Some((on, all)), _) => {
            let done = on.done.load(Relaxed);
            ui.label(tf!("{} of {} copied", size_name(done), size_name(*all)));
            ui.add_space(4.0);
            let part = done as f32 / (*all).max(1) as f32;
            ui.add(egui::ProgressBar::new(part).desired_height(8.0).corner_radius(theme::ROUND).fill(theme::accent()));
            ui.add_space(8.0);
            ui.weak(t!("You can go on working. What you change now is not in the copy."));
            ui.add_space(8.0);
            if ui.add_enabled(!on.stop.load(Relaxed), big("Stop")).clicked() {
                on.stop.store(true, Relaxed);
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        (None, Some(Ok(file))) => {
            ui.label(t!("The project and its files are in this folder. You go on in the one you had open."));
            ui.add_space(2.0);
            ui.add(egui::Label::new(RichText::new(file.parent().unwrap_or(file).display().to_string()).weak()).wrap());
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.add(main("Show in folder")).clicked() {
                    show_in_folder(file);
                }
                close = ui.add(big("Close")).clicked();
            });
        }
        (None, done) => {
            ui.weak(t!("Copies this project and its videos, sounds and pictures into one new folder, to keep it or take it to another computer. Your files stay where they are."));
            ui.add_space(8.0);
            egui::Grid::new("collect").num_columns(2).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
                ui.weak(t!("Name"));
                ui.add(TextEdit::singleline(&mut c.name).desired_width(330.0));
                ui.end_row();
                ui.weak(t!("Folder"));
                ui.horizontal(|ui| {
                    ui.add(TextEdit::singleline(&mut c.folder).desired_width(250.0));
                    if ui.button(t!("Change")).clicked() {
                        let at = c.folder.clone();
                        ed.files.pick.start(&ed.ctx, move |d| d.set_directory(at).pick_folder());
                    }
                });
                ui.end_row();
            });
            ui.checkbox(&mut c.all, t!("Also files that are not on a timeline"));
            ui.add_space(8.0);
            let mut fits = true;
            match &c.looked {
                None => _ = ui.weak(t!("Looking at the files...")),
                Some(l) => {
                    let n = l.plan.files.len();
                    let size = size_name(l.plan.bytes);
                    ui.label(if n == 1 { tf!("1 file, {size}") } else { tf!("{n} files, {size}") });
                    if let Some(free) = l.free {
                        fits = free > l.plan.bytes;
                        let words = tf!("{} free there", size_name(free));
                        if fits {
                            ui.weak(words)
                        } else {
                            ui.label(RichText::new(words).color(theme::BAD))
                        };
                    }
                    if !l.plan.missing.is_empty() {
                        ui.label(RichText::new(tf!("Missing, so not in the copy: {}", some(&l.plan.missing))).color(theme::BAD));
                    }
                }
            }
            let out = left_out(ed);
            if !out.is_empty() {
                ui.weak(tf!("Fonts and plugins are not copied, the other computer needs: {}", some(&out)));
            }
            if let Some(Err(e)) = done {
                ui.label(RichText::new(e).color(theme::BAD));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let go = ui.add_enabled(c.looked.is_some() && fits, main("Collect")).clicked();
                close = ui.add(big("Cancel")).clicked();
                if go && let Some(l) = c.looked.clone() {
                    match named(Path::new(c.folder.trim()), &c.name) {
                        Err(e) => c.done = Some(Err(e)),
                        Ok(file) => {
                            let on = Arc::new(Progress::default());
                            (c.job, c.done) = (Some((on.clone(), l.plan.bytes)), None);
                            ed.spawn(move || {
                                let name = file.file_stem().unwrap_or_default().to_string_lossy();
                                let done = collect(&l.p, &l.plan, &name, file.parent().unwrap_or(&file), &on);
                                Msg::Do(Box::new(move |ed| finished(ed, done)))
                            });
                        }
                    }
                }
            });
        }
    });
    c.open = open && !close;
    if c.open || c.job.is_some() {
        ed.files.collecting = Some(c);
    }
}

fn some(names: &[String]) -> String {
    let first: Vec<_> = names.iter().take(5).map(|n| seen(n)).collect();
    let more = names.len() - first.len();
    let first = first.join(", ");
    if more == 0 { first } else { tf!("{first} and {more} more") }
}

fn finished(ed: &mut Editor, done: Result<PathBuf, String>) {
    let Some(c) = &mut ed.files.collecting else { return };
    c.job = None;
    // the disk has another amount of room now
    c.asked = None;
    match done {
        Err(e) if e == CANCELLED => ed.say("Stopped, nothing was left behind"),
        done => {
            c.open = true;
            c.done = Some(done);
        }
    }
}
