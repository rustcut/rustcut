//! The goals in the export window: one line for each, with what it makes and how large that gets.
use super::choice::Choice;
use super::goal::{Goal, LIMITS};
use super::{State, fps_name, original, size_name, what};
use crate::export::{self, Format, estimate};
use crate::model::{Id, Project};
use crate::ui::transport::shaped;
use crate::ui::widgets::{self, under};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Label, RichText, Sense, Ui, pos2, vec2};
use std::path::PathBuf;
use std::sync::Arc;

pub(super) struct Line {
    goal: Option<Goal>,
    about: String,
    size: String,
}

/// What was worked out, and for which project and settings.
pub(super) type Lines = (Arc<Project>, Choice, usize, bool, Vec<Line>);

/// How large the picture is and how fast.
fn shape(s: &export::Settings) -> String {
    tf!("{w} x {h} at {fps} fps", w = s.w, h = s.h, fps = fps_name(s.fps))
}

fn line(ed: &Editor, c: &Choice, p: &Project, goal: Option<Goal>) -> Line {
    let presets = &ed.settings.export_presets;
    let c = match &goal {
        Some(g) if c.goal != goal || !c.changed => Choice { keys: false, ..g.set(c, p, presets) },
        _ => c.clone(),
    };
    let secs = c.secs(p);
    // as it is turned, only its shape counts here
    let (w, h) = c.size_of(if turns(&c, p) { shaped(p, 9, 16) } else { (p.w, p.h) });
    let mut set = export::Settings { w, h, ..c.settings(p, 0, PathBuf::from("a").with_extension(c.ext())) };
    set.mark = super::marked(ed, c.format);
    let copied = goal == Some(Goal::Best) && secs > 0.0 && export::copy::why_not(p, &set).is_none();
    let shape = shape(&set);
    let about = match &goal {
        Some(Goal::YouTube) => tf!("Full detail, {shape}"),
        Some(Goal::Phone) => tf!("Upright, {shape}"),
        Some(Goal::Chat) => tf!("Never more than {limit}, {shape}", limit = tf!("{} MB", c.mb)),
        Some(Goal::Best) if copied => t!("Copies your clips as they are, without loss and fast").into(),
        Some(Goal::Best) => tf!("Hard to tell from the original, {shape}"),
        _ if c.format.sound_only() => what(p, &set),
        _ => format!("{}, {shape}", what(p, &set)),
    };
    let frames = if c.format == Format::Png { 1 } else { (secs * set.fps.f64()).round() as i64 };
    let size = if copied || frames == 0 { String::new() } else { size_name(estimate(&set, frames)) };
    Line { goal, about, size }
}

/// One goal. It is as high as its words need in the language of the window.
fn row(ui: &mut Ui, name: &str, l: &Line, on: bool) -> egui::Response {
    let wide = ui.available_width();
    let paint = ui.painter().clone();
    let size = paint.layout_no_wrap(l.size.clone(), theme::BODY, theme::DIM);
    let room = wide - 20.0;
    let name = widgets::elided(&paint, room - size.size().x - 12.0, name, theme::strong(theme::BODY.size), theme::TEXT);
    let about = paint.layout(l.about.clone(), theme::BODY, theme::DIM, room);
    let (rect, r) = ui.allocate_exact_size(vec2(wide, name.size().y + about.size().y + 14.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name.text()));
    under(ui.painter(), rect, &r, on, theme::RAISED);
    let at = rect.min + vec2(10.0, 6.0);
    let below = at + vec2(0.0, name.size().y + 2.0);
    // DIM can not be read on the ground of the chosen one
    let second = if on { theme::TEXT } else { theme::DIM };
    paint.galley_with_override_text_color(pos2(rect.right() - 10.0 - size.size().x, at.y), size, second);
    paint.galley(at, name, theme::TEXT);
    paint.galley_with_override_text_color(below, about, second);
    r
}

/// `all`: every goal, or only the one that is chosen, to leave room for its settings.
pub(super) fn show(ed: &mut Editor, st: &mut State, c: &mut Choice, p: &Arc<Project>, all: bool, ui: &mut Ui) {
    let (many, mark) = (ed.settings.export_presets.len(), ed.settings.mark);
    if st.lines.as_ref().is_none_or(|l| !Arc::ptr_eq(&l.0, p) || l.1 != *c || (l.2, l.3) != (many, mark)) {
        let own = c.goal.is_none().then_some(None);
        let mine = ed.settings.export_presets.keys().cloned().map(Goal::Mine);
        let all = own.into_iter().chain(Goal::ALL.into_iter().chain(mine).map(Some));
        st.lines = Some((p.clone(), c.clone(), many, mark, all.map(|g| line(ed, c, p, g)).collect()));
    }
    let Some(lines) = st.lines.take() else { return };
    ui.spacing_mut().item_spacing.y = 4.0;
    let was = c.goal.clone();
    for l in lines.4.iter().filter(|l| all || l.goal == was) {
        let on = l.goal == c.goal;
        let name = l.goal.as_ref().map_or(t!("Your own settings"), |g| g.name());
        let name = if on && c.changed { tf!("{name}, changed") } else { name.to_string() };
        if row(ui, &name, l, on).clicked()
            && let Some(goal) = &l.goal
        {
            c.choose(goal.clone(), p, &ed.settings.export_presets);
        }
        if on && says(c, p) {
            egui::Frame::NONE.inner_margin(egui::Margin { left: 10, right: 10, top: 4, bottom: 8 }).show(ui, |ui| more(ed, st, c, p, ui));
        }
    }
    st.lines = Some(lines);
}

/// A project that is wider than high, on its way to a phone.
fn turns(c: &Choice, p: &Project) -> bool {
    c.tall && !p.globe && p.w >= p.h
}

/// does `more` have anything
fn says(c: &Choice, p: &Project) -> bool {
    c.changed
        || match c.goal {
            Some(Goal::Phone) => turns(c, p),
            Some(Goal::Chat) => c.by_size,
            Some(Goal::Best) => c.original,
            Some(Goal::Mine(_)) => true,
            _ => false,
        }
}

/// What there is to say or to choose about the goal that is chosen. Often nothing.
fn more(ed: &mut Editor, st: &mut State, c: &mut Choice, p: &Arc<Project>, ui: &mut Ui) {
    let pick = |ui: &mut Ui, all: &[(&str, &str, bool)]| {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), theme::ROW), Sense::hover());
        widgets::choice(ui, rect, all)
    };
    if c.changed {
        ui.horizontal(|ui| {
            if ui.button(t!("Reset")).clicked()
                && let Some(goal) = c.goal.clone()
            {
                c.choose(goal, p, &ed.settings.export_presets);
            }
            ui.add(Label::new(RichText::new(t!("Changed under All settings.")).weak()).truncate());
        });
    }
    match &c.goal {
        Some(Goal::Phone) if turns(c, p) => phone(ed, st, c, p, ui),
        Some(Goal::Chat) if c.by_size => {
            // stays English
            let paid = ["", " Nitro Basic", " Nitro"];
            let hint = t!("What Discord takes from you. For another limit type it under All settings");
            let own = Some(c.mb).filter(|mb| !LIMITS.contains(mb));
            let all: Vec<_> = LIMITS.into_iter().chain(own).map(|mb| (mb, tf!("{} MB", mb))).collect();
            let all: Vec<_> = all.into_iter().enumerate().map(|(i, a)| (a.0, a.1 + paid.get(i).unwrap_or(&""))).collect();
            let all: Vec<_> = all.iter().map(|a| (&*a.1, hint, a.0 == c.mb)).collect();
            if let Some(i) = pick(ui, &all) {
                c.mb = *LIMITS.get(i).unwrap_or(&c.mb);
            }
            let set = c.settings(p, 0, PathBuf::from("a.mp4"));
            let blurred = set.bitrate.is_some_and(|b| (b as f64) < set.w as f64 * set.h as f64 * set.fps.f64() * 0.03 / 1000.0);
            if blurred {
                let text = t!("This video is long for so few bytes, so it will look blurred. A marked part of it looks better.");
                ui.label(RichText::new(text).color(theme::KEY));
            }
        }
        Some(Goal::Best) if c.original => original::row(ed, st, c, p, ui),
        Some(Goal::Mine(name)) => {
            let name = name.clone();
            if ui.button(t!("Delete")).on_hover_text(t!("Takes this line away. The settings stay as they are now")).clicked() {
                ed.settings.export_presets.remove(&name);
                (c.goal, c.changed) = (None, false);
            }
        }
        _ => {}
    }
}

/// A wide project on a phone.
fn phone(ed: &mut Editor, st: &mut State, c: &mut Choice, p: &Arc<Project>, ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), theme::ROW), Sense::hover());
    let all = [
        (t!("Fill the screen"), t!("What reaches past the sides is cut off, the picture shows it dark"), !c.whole),
        (t!("Show all of it"), t!("The whole picture in the middle, blurred above and below"), c.whole),
    ];
    if let Some(i) = widgets::choice(ui, rect, &all) {
        c.whole = i == 1;
    }
    let tall: Vec<(Id, String)> = super::timelines(p).into_iter().filter(|l| l.2.1 > l.2.0).map(|l| (l.0, l.1)).collect();
    ui.horizontal_wrapped(|ui| {
        if !tall.is_empty() {
            ui.weak(t!("Upright already:"));
        }
        for (id, name) in tall.iter().take(3) {
            if ui.button(widgets::seen(name)).on_hover_text(t!("Export this timeline instead")).clicked() {
                (st.line, st.shot.at) = (*id, None);
            }
        }
        let hint = t!("Makes an upright timeline out of this one and opens it, so you can move what is not in the picture");
        if ui.button(t!("Adjust it by hand")).on_hover_text(hint).clicked() {
            let whole = c.whole;
            if let Some(id) = ed.edit().upright_copy(st.line, shaped(p, 9, 16), whole) {
                ed.open_line(id);
                ed.show_export = false;
                ed.say("This is an upright timeline of its own. Move what isn't in the picture, then press Export");
            }
        }
    });
}
