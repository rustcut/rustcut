//! The button that fetches a file for a tool, and the bar while it comes. Nothing is fetched without a click.
use crate::fetch::{self, Item, State};
use crate::ui::export::size_name;
use crate::ui::widgets::{big, clock, main};
use crate::ui::{Editor, theme};
use eframe::egui::{self, RichText, Ui, vec2};
use std::time::{Duration, Instant};

/// How far it is from 0 to 1, and in words. `since` is how many bytes were here some seconds ago.
fn progress(got: u64, all: u64, since: Option<(f64, u64)>) -> (f32, String) {
    let (here, whole) = (size_name(got), size_name(all));
    let text = match since.filter(|s| s.0 > 2.0 && got > s.1) {
        Some((secs, before)) => tf!("{here} of {whole}, {} left", clock((all - got) as f64 * secs / (got - before) as f64)),
        None => tf!("{here} of {whole}"),
    };
    (got as f32 / all.max(1) as f32, text)
}

/// Draws nothing once the file is here. True in the moment somebody clicks to fetch it.
pub fn show(ed: &mut Editor, ui: &mut Ui, item: &'static Item) -> bool {
    show_all(ed, ui, &[item])
}
/// The same for files that only work together: one button and one bar.
pub fn show_all(ed: &mut Editor, ui: &mut Ui, items: &[&'static Item]) -> bool {
    let id = ui.scope_id().with(items[0].file);
    let size: u64 = items.iter().map(|i| i.size).sum();
    let (now, all) = (ui.input(|i| i.time), size_name(size));
    let wide = vec2(ui.available_width().min(260.0), theme::BAR);
    let mut go = false;
    match fetch::together(items) {
        State::Here => return false,
        State::Loading(got) => {
            let began = ui.data_mut(|d| *d.get_temp_mut_or_insert_with(id, || (now, got)));
            let (part, text) = progress(got, size, Some((now - began.0, began.1)));
            bar(ui, part, wide.x);
            ui.label(text);
            if ui.add(big("Stop").min_size(wide)).on_hover_text(t!("What is downloaded stays, you can continue later")).clicked() {
                items.iter().for_each(|i| i.stop());
            }
            ui.ctx().request_repaint_after(Duration::from_millis(200));
            return false;
        }
        State::Checking => {
            bar(ui, 1.0, wide.x);
            ui.label(t!("Checking it"));
            ui.ctx().request_repaint_after(Duration::from_millis(200));
            return false;
        }
        State::Absent => {
            go = ui.add(main(&tf!("Download {all}")).min_size(wide)).clicked();
        }
        State::Part(got) => {
            go |= ui.add(main(&tf!("Download the other {}", size_name(size - got))).min_size(wide)).clicked();
        }
        State::Failed(e) => {
            ui.label(RichText::new(e).color(theme::KEY));
            go |= ui.add(main("Try again").min_size(wide)).clicked();
        }
    }
    ui.weak(tf!("From {}, only once. After that it works without the internet", items[0].host()));
    if go {
        ui.data_mut(|d| d.remove::<(f64, u64)>(id));
        for i in items.iter().filter(|i| i.state() != State::Here) {
            let ctx = ed.ctx.clone();
            i.fetch(move |_| ctx.request_repaint());
        }
    }
    go
}

/// A job that somebody waits for in a window: how far it is, what it does now and what else to know. True when Cancel is pressed.
pub fn waiting(ui: &mut Ui, part: f32, now: String, hints: &[&str]) -> bool {
    ui.label(RichText::new(format!("{:.0}%", (part * 100.0).floor())).font(theme::strong(theme::BIG)));
    bar(ui, part, ui.available_width());
    ui.label(now);
    hints.iter().for_each(|h| _ = ui.weak(*h));
    ui.ctx().request_repaint_after(Duration::from_millis(250));
    ui.add(big("Cancel")).clicked()
}

/// How long it still takes, `or` while nobody can say.
pub fn time_left(secs: Option<f64>, or: &str) -> String {
    secs.map_or(or.into(), |s| tf!("{} left", clock(s.max(1.0))))
}

/// Seconds left of a job that began at `since`, None at the beginning, which says little about the rest.
pub fn guess(part: f32, since: Instant) -> Option<f64> {
    let gone = since.elapsed().as_secs_f64();
    (part > 0.02 && gone > 3.0).then(|| gone / part as f64 * (1.0 - part as f64))
}

pub fn bar(ui: &mut Ui, part: f32, width: f32) {
    ui.add(egui::ProgressBar::new(part).desired_width(width).desired_height(6.0).corner_radius(theme::ROUND).fill(theme::TEXT));
}

/// What there is in Settings > Storage: how much of it is here, and a way to be rid of it.
pub fn manage(ed: &mut Editor, ui: &mut Ui, item: &'static Item) {
    match item.state() {
        State::Loading(got) => {
            if ui.button(t!("Stop")).clicked() {
                item.stop();
            }
            let (part, text) = progress(got, item.size, None);
            bar(ui, part, 80.0);
            ui.label(text);
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }
        State::Checking => _ = ui.label(t!("Checking it")),
        state => {
            if ui.button(t!("Delete")).clicked() {
                if item == fetch::FOOTAGE {
                    crate::media::footage_let_go();
                }
                item.remove().unwrap_or_else(|e| ed.complain(e));
            }
            ui.label(match state {
                State::Part(got) => tf!("{} of {}", size_name(got), size_name(item.size)),
                State::Failed(e) => e,
                _ => size_name(item.size),
            });
        }
    }
}

#[test]
fn progress_in_words() {
    let all = 600_000_000;
    assert_eq!(progress(150_000_000, all, None), (0.25, "150 MB of 600 MB".into()));
    assert_eq!(progress(200_000_000, all, Some((10.0, 100_000_000))).1, "200 MB of 600 MB, 0:40 left");
    assert_eq!(progress(200_000_000, all, Some((10.0, 200_000_000))).1, "200 MB of 600 MB", "standing still, nobody knows");
}
