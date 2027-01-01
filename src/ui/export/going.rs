//! An export that runs, with the picture that is being made, and one that is finished, with what one does next.
use super::picture::{into, whole};
use super::{State, big, clock, copy_file, main, open_with_system, queue, share, show_in_folder, size_name};
use crate::export::{self, Settings, encoder_name};
use crate::model::Project;
use crate::ui::widgets::{self, fold, icons};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Color32, ColorImage, CursorIcon, Id, Label, Rect, RichText, Sense, Ui, vec2};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// When an export will be done. It may be wrong, but what it says may not jump about.
#[derive(Default)]
pub(super) struct Left {
    /// when the first pictures were done, which takes longer than all others, and how many
    first: Option<(Instant, i64)>,
    end: Option<(Instant, f64)>,
}

/// how long it is measured before anything is said
const LISTEN: f64 = 2.0;

impl Left {
    pub(super) fn next(&mut self, now: Instant, done: i64, total: i64) {
        // it was begun anew, by another encoder for example
        if done == 0 || self.first.is_some_and(|f| done < f.1) {
            *self = Left { first: (done > 0).then_some((now, done)), end: None };
            return;
        }
        let (since, from) = *self.first.get_or_insert((now, done));
        let on = (now - since).as_secs_f64();
        if on < LISTEN || done <= from {
            return;
        }
        let guess = on + (total - done) as f64 * on / (done - from) as f64;
        self.end = Some(match self.end {
            None => (now, guess),
            Some((then, end)) => {
                let step = (now - then).as_secs_f64();
                (now, end + (guess - end) * (1.0 - (-step / 6.0).exp()))
            }
        });
    }
    /// pictures in a second, from the first one on
    fn speed(&self, now: Instant, done: i64) -> Option<f64> {
        let (since, from) = self.first.filter(|_| self.end.is_some())?;
        Some((done - from) as f64 / (now - since).as_secs_f64())
    }
    /// seconds from now on, None while nobody can know
    pub(super) fn secs(&self, now: Instant) -> Option<f64> {
        Some((self.end?.1 - (now - self.first?.0).as_secs_f64()).max(0.0))
    }
}

/// A stretch of time as one says it, rounded more the longer it is.
pub(super) fn roughly(secs: f64) -> String {
    let ten = (secs / 10.0).ceil() as i64 * 10;
    let min = (secs / 60.0).round() as i64;
    match secs {
        ..55.0 => tf!("{n} seconds", n = ten.clamp(5, 50)),
        ..90.0 => t!("a minute").into(),
        ..3570.0 => tf!("{n} minutes", n = min),
        _ => tf!("{h} h {m} min", h = min / 60, m = min % 60 / 10 * 10),
    }
}

/// The picture at the left, and beside it what there is to say, as in the settings before.
pub(super) fn beside(
    ed: &mut Editor,
    ui: &mut Ui,
    high: f32,
    picture: impl FnOnce(&Editor, &mut Ui, Rect),
    add: impl FnOnce(&mut Editor, &mut Ui),
) {
    ui.add_space(4.0);
    ui.horizontal_top(|ui| {
        if let Some(wide) = super::left_side(ui) {
            let (rect, _) = ui.allocate_exact_size(vec2(wide, high), Sense::hover());
            picture(ed, ui, rect);
            ui.add_space(12.0);
        }
        ui.vertical(|ui| add(ed, ui));
    });
}

/// says whether they want to cancel it
pub(super) fn running(ed: &mut Editor, st: &mut State, high: f32, ui: &mut Ui) -> bool {
    let Some(r) = &mut st.run else { return false };
    let now = Instant::now();
    if r.taken.is_none_or(|t| now - t > Duration::from_millis(250))
        && let Some(s) = r.prog.seen.lock().unwrap().take()
    {
        r.seen = Some(ui.ctx().load_texture("export running", ColorImage::from_rgb(s.size, &s.rgb), Default::default()));
        r.taken = Some(now);
    }
    let seen = r.seen.clone();
    let prog = r.prog.clone();
    let left = r.left.secs(now);
    let speed = r.left.speed(now, prog.done.load(Ordering::Relaxed));
    let part = st.progress().unwrap_or(0.0);
    let job = st.jobs.iter().find(|j| j.done.is_none()).map(|j| (j.project.clone(), j.set.clone()));
    let mut cancel = false;
    let shot = &mut st.shot;
    let picture = |ed: &Editor, ui: &mut Ui, rect: Rect| match (seen, job) {
        (Some(t), _) => {
            ui.painter().rect_filled(rect, theme::ROUND, theme::BACK);
            let [w, h] = t.resolution();
            ui.painter().image(t.id(), into((w as u32, h as u32), rect), whole(), Color32::WHITE);
        }
        (None, Some((p, set))) => still(ed, shot, &p, &set, ui, rect),
        _ => {}
    };
    beside(ed, ui, high, picture, |_, ui| {
        ui.label(RichText::new(format!("{:.0}%", (part * 100.0).floor())).font(theme::strong(theme::BIG)));
        ui.add_space(4.0);
        ui.add(egui::ProgressBar::new(part).desired_height(8.0).corner_radius(theme::ROUND).fill(theme::accent()));
        ui.add_space(4.0);
        let stage = *prog.stage.lock().unwrap();
        let text = if prog.stop.load(Ordering::Relaxed) {
            t!("Stopping").to_string()
        } else if !stage.is_empty() {
            t!(stage).to_string()
        } else if let Some(left) = left {
            tf!("About {time} left", time = roughly(left))
        } else {
            t!("Starting").to_string()
        };
        ui.label(text);
        ui.add_space(10.0);
        ui.add(Label::new(RichText::new(t!("You can close this window and keep editing.")).weak()).wrap());
        let enc = prog.encoder.lock().unwrap().clone();
        if !enc.is_empty() {
            let speed = speed.map_or(String::new(), |speed| tf!(", {speed:.0} frames per second"));
            ui.add(Label::new(RichText::new(tf!("Encoder: {}", t!(encoder_name(&enc))) + &speed).weak()).wrap());
        }
        for n in prog.notes.lock().unwrap().iter() {
            ui.add(Label::new(n).wrap());
        }
        ui.add_space(14.0);
        cancel = ui.add(big("Cancel").min_size(vec2(120.0, theme::BAR))).clicked();
    });
    cancel
}

/// A frame out of the part that is exported.
pub(super) fn still(ed: &Editor, shot: &mut super::picture::Shot, p: &Arc<Project>, set: &Settings, ui: &Ui, rect: Rect) {
    let (from, to) = p.part(set.range);
    let frame = shot.frame(p, from, false).clamp(from, (to - 1).max(from));
    shot.show(ed, (p, set), None, frame, ui, rect);
}

/// What the export came across, each a button. Gives the second of the one that was clicked.
pub(super) fn places(ui: &mut Ui, finds: &[export::Flaw]) -> Option<f64> {
    use export::What;
    const MOST: usize = 6;
    if finds.is_empty() {
        return None;
    }
    let mut go = None;
    ui.add_space(6.0);
    ui.label(RichText::new(t!("Worth another look before you send it")).color(theme::KEY));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for f in finds.iter().take(MOST) {
            let (name, hint) = match f.what {
                What::Black => (t!("black"), t!("Nothing but black, and no fade around it. Often a gap between two clips")),
                What::Silence => (t!("silence"), t!("No sound at all for more than three seconds")),
                What::Loud => {
                    (t!("too loud"), t!("The sound is cut off at the top here and may crackle. The limiter in the mixer prevents that"))
                }
            };
            let long = if f.len >= 1.0 { tf!(", {:.0} s", f.len) } else { String::new() };
            if ui.button(format!("{} {name}{long}", clock(f.at.floor()))).on_hover_text(hint).clicked() {
                go = Some(f.at);
            }
        }
        if finds.len() > MOST {
            ui.weak(tf!("and {} more", finds.len() - MOST));
        }
    });
    go
}

/// Shows that moment in the editor, with the window out of the way.
pub(super) fn go_to(ed: &mut Editor, p: &Project, at: f64) {
    if ed.p.open != p.open {
        return ed.say("This video was made from another timeline, open that one first");
    }
    // the first frame of it and not the last one before
    let frame = (at * ed.p.fps.f64() - 1e-6).ceil() as i64;
    ed.seek(frame);
    ed.show_export = false;
}

pub(super) fn take_along(ed: &mut Editor, path: &std::path::Path) {
    match copy_file(path) {
        Ok(()) => ed.say("Copied. Paste it into a chat, a mail or a folder"),
        Err(e) => ed.complain(tf!("The file could not be copied: {e}")),
    }
}

pub(super) fn finished(ed: &mut Editor, st: &mut State, high: f32, ui: &mut Ui) {
    let Some(job) = st.jobs.first() else { return };
    let Some(d) = job.done.as_ref() else { return };
    let (mut back, open) = (false, std::cell::Cell::new(false));
    let shot = &mut st.shot;
    match &d.result {
        Ok(path) => {
            let folder = path.is_dir();
            let picture = |ed: &Editor, ui: &mut Ui, rect: Rect| {
                if job.set.format.sound_only() {
                    ui.painter().rect_filled(rect, theme::ROUND, theme::BACK);
                    icons::paint(ui.painter(), rect.center(), icons::WAVEFORM, 48.0, theme::DIM, false);
                } else {
                    still(ed, shot, &job.project, &job.set, ui, rect);
                }
                let r = ui.interact(rect, Id::unique("play the export"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("Play")));
                if !folder && job.set.format.video() {
                    let c = rect.center();
                    ui.painter().circle_filled(c, 30.0, if r.hovered() { theme::SHADE.gamma_multiply(1.3) } else { theme::SHADE });
                    icons::paint(ui.painter(), c + vec2(1.0, 0.0), icons::PLAY, 28.0, theme::TEXT, true);
                }
                open.set(r.on_hover_text(t!("Opens it with the player of your system")).clicked());
            };
            beside(ed, ui, high, picture, |ed, ui| {
                let what = if folder { t!("Your files are ready") } else { t!("Your export is ready") };
                ui.label(RichText::new(what).font(theme::strong(theme::BIG)));
                ui.add(Label::new(widgets::seen(&queue::name(path))).truncate()).on_hover_text(path.display().to_string());
                ui.weak(tf!("{}, finished in {}", size_name(d.bytes), clock(d.took.as_secs_f64())));
                for n in &d.notes {
                    ui.add(Label::new(n).wrap());
                }
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    let first = if folder { t!("Open folder") } else { t!("Show in folder") };
                    if ui.add(main(first)).clicked() {
                        if folder { open_with_system(path) } else { show_in_folder(path) }
                    }
                    if !folder {
                        let play = ui.add(big("Play")).on_hover_text(t!("Opens it with the player of your system"));
                        open.set(open.get() || play.clicked());
                        let hint = t!("Then paste it into a chat, a mail or a folder");
                        if ui.add(big("Copy the file")).on_hover_text(hint).clicked() {
                            take_along(ed, path);
                        }
                    }
                    crate::ui::drag_out::handle(ui, path);
                });
                if job.set.format.video() && !folder {
                    ui.add_space(8.0);
                    share::row(ed, ui, &job.project, &job.set, path);
                }
                if let Some(at) = places(ui, &d.finds) {
                    go_to(ed, &job.project, at);
                }
                ui.add_space(14.0);
                back = ui.add(big("Export again")).on_hover_text(t!("Back to the settings, they are as you left them")).clicked();
            });
            if open.get() {
                open_with_system(path);
            }
        }
        Err(e) => {
            let (plain, details) = e.split_once("\n\n").unwrap_or((e, ""));
            let picture = |ed: &Editor, ui: &mut Ui, rect: Rect| still(ed, shot, &job.project, &job.set, ui, rect);
            beside(ed, ui, high, picture, |ed, ui| {
                ui.label(RichText::new(t!("The export did not work")).font(theme::strong(theme::BIG)));
                ui.add_space(4.0);
                ui.add(Label::new(RichText::new(plain).color(theme::BAD)).wrap());
                if !d.left {
                    let text = t!("Nothing was left behind, and an older file with this name is untouched.");
                    ui.add(Label::new(RichText::new(text).weak()).wrap());
                }
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    back = ui.add(main("Back to the settings")).clicked();
                    if ui.add(big("Copy the message")).clicked() {
                        ui.ctx().copy_text(e.clone());
                        ed.say("Copied");
                    }
                });
                if !details.is_empty() {
                    ui.add_space(8.0);
                    fold(ui, "Details for a bug report", "bug", |ui| {
                        egui::ScrollArea::both().max_height(140.0).show(ui, |ui| ui.label(details));
                    });
                }
            });
        }
    }
    if back {
        st.jobs.clear();
        st.exists = None;
    }
}

#[test]
fn the_time_that_is_left_does_not_jump() {
    let start = Instant::now();
    let at = |secs: f64| start + Duration::from_secs_f64(secs);
    let (mut left, mut done, mut last) = (Left::default(), 0.0, None::<f64>);
    let mut told = vec![];
    for i in 1..2000 {
        let t = i as f64 * 0.15;
        // 30 pictures in a second, for some seconds a third of that, and every picture at its own speed
        let speed = if (40.0..48.0).contains(&t) { 10.0 } else { 30.0 } * (0.3 + 1.4 * ((i * 7919) % 100) as f64 / 100.0);
        done += speed * 0.15;
        if done >= 3000.0 {
            break;
        }
        left.next(at(t), done as i64, 3000);
        if let Some(now) = left.secs(at(t)) {
            if let Some(was) = last {
                assert!((now - was).abs() < 1.5, "{was} became {now} after {t} s");
            }
            last = Some(now);
            told.push((t, now));
        }
    }
    assert!(told[0].0 >= LISTEN && last.unwrap() < 5.0, "{:?} {last:?}", told[0]);
    let half = told.iter().find(|x| x.0 > 60.0).unwrap();
    assert!((half.1 - 46.0).abs() < 12.0, "{half:?}");
    let speed = left.speed(at(100.0), 2800).unwrap();
    assert!((27.0..29.0).contains(&speed), "{speed}");
    // another encoder begins at zero
    left.next(at(300.0), 0, 3000);
    assert_eq!(left.secs(at(300.0)), None);
}

#[test]
fn rough_times() {
    let all = [0.0, 3.0, 31.0, 54.0, 70.0, 100.0, 1500.0, 3590.0, 5400.0].map(roughly);
    let words = ["5 seconds", "10 seconds", "40 seconds", "50 seconds", "a minute", "2 minutes", "25 minutes", "1 h 0 min", "1 h 30 min"];
    assert_eq!(all, words);
}

/// egui stops the program when a widget is infinitely wide, and every export showed one.
#[test]
fn a_running_export_can_be_looked_at() {
    use crate::render::{Gpu, Renderer};
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    let prog = Arc::new(export::Progress::default());
    prog.done.store(30, Ordering::Relaxed);
    prog.total.store(120, Ordering::Relaxed);
    let run = super::Run { prog, start: Instant::now(), left: Left::default(), seen: None, taken: None };
    let mut st = State { run: Some(run), ..Default::default() };
    let mut open = true;
    let mut out = ctx.run_ui(Default::default(), |ui| {
        widgets::window(ui.ctx(), "Export", "export", &mut open, 700.0, None, |ui| {
            running(&mut ed, &mut st, 300.0, ui);
            assert!(ui.min_rect().width().is_finite() && ui.min_rect().width() < 720.0, "{:?}", ui.min_rect());
        });
    });
    out.textures_delta.clear();
}
