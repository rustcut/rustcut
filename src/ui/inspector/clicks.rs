//! What a screen recording can get for a tutorial: a zoom on the clicks, a spot around the mouse, the keys as texts.
use super::Sel;
use super::row::{self, group, line, take};
use crate::model::*;
use crate::ui::widgets::{icons, ticked, toggle};
use crate::ui::{Editor, theme};
use eframe::egui::{Rect, Ui, UiBuilder};

/// how it is called, its sign, and what it does
fn about(aid: Aid) -> (&'static str, &'static str, &'static str) {
    match aid {
        Aid::Zoom => ("Zoom", icons::MAGNIFYING_GLASS_PLUS, t!("Zooms in when you click, follows the mouse and zooms out again")),
        Aid::Mouse => ("Mouse", icons::CURSOR_CLICK, t!("A bright spot around the mouse and a ring on every click")),
        Aid::Keys => ("Keys", icons::KEYBOARD, t!("The keys you press, as texts on a track of their own")),
    }
}

const NOT_NOTED: &str = "This wasn't switched on while recording";

/// Three switches beside each other, the one that was clicked.
pub fn buttons(ui: &mut Ui, mut rect: Rect, on: [bool; 3], can: [bool; 3]) -> Option<Aid> {
    let wide = (rect.width() - 2.0 * row::GAP) / 3.0;
    let mut hit = None;
    for (i, aid) in Aid::ALL.into_iter().enumerate() {
        let (name, sign, hint) = about(aid);
        let area = take(&mut rect, wide);
        let mut ui = ui.new_child(UiBuilder::new().max_rect(area).id_salt(i));
        if !can[i] {
            ui.disable();
        }
        if toggle(&ui, area, sign, name, on[i]).on_hover_text(hint).on_disabled_hover_text(t!(NOT_NOTED)).clicked() {
            hit = Some(aid);
        }
    }
    hit
}

fn fits(sel: &Sel) -> Option<Sel> {
    sel.only(|t, c, _| t.kind == TrackKind::Video && Aid::ALL.iter().any(|a| sel.p.can_aid(c, *a)))
}

fn set(ed: &mut Editor, sel: &Sel, aid: Aid, on: bool, zoom: f32) {
    let p = ed.edit();
    sel.ids.iter().for_each(|id| p.aid(*id, aid, on, zoom));
}

pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = fits(sel) else { return };
    let has = |aid: Aid| sel.clips().any(|c| sel.p.has_aid(c, aid));
    let on = Aid::ALL.map(has);
    let can = Aid::ALL.map(|a| sel.clips().any(|c| sel.p.can_aid(c, a)));
    let usual = ed.settings.record.zoom;
    if group(ui, "Screen recording", on.contains(&true)) {
        Aid::ALL.iter().for_each(|a| set(ed, &sel, *a, false, usual));
        return;
    }
    let rect = line(ui, theme::BAR);
    if let Some(aid) = buttons(ui, rect, on, can) {
        set(ed, &sel, aid, !has(aid), usual);
    }
    if on[0] && can[0] {
        let most = |c: &Clip| c.params.get(&Param::Scale).map_or(1.0, |a| a.keys.iter().map(|k| k.v).fold(0.0, f32::max) / a.v);
        let (now, mixed) = sel.same(|c| (most(c) as f64 * 100.0).round() / 100.0);
        if let Some(v) = row::plain(ui, "Closer", (now, mixed), &times(), Aid::USUAL as f64) {
            set(ed, &sel, Aid::Zoom, true, v as f32);
            ed.settings.record.zoom = v as f32;
        }
    }
}

/// how many times as large
fn times() -> row::Num {
    let (min, max) = (*ZOOMS.start() as f64, *ZOOMS.end() as f64);
    row::Num { min, max, slide: (min, max), log: false, step: 0.01, decimals: 1, unit: "x" }
}

/// the part of the right click menu
pub fn menu(ed: &mut Editor, ui: &mut Ui) {
    let all = Sel::new(&ed.p, &ed.selected(), |_, _, _| true);
    let Some(sel) = fits(&all) else { return };
    ui.menu_button(t!("Screen recording"), |ui| {
        ui.set_min_width(230.0);
        for (aid, name) in Aid::ALL.into_iter().zip([t!("Zoom in on clicks"), t!("Highlight the mouse"), t!("Show pressed keys")]) {
            let (on, can) = (sel.clips().any(|c| sel.p.has_aid(c, aid)), sel.clips().any(|c| sel.p.can_aid(c, aid)));
            ui.add_enabled_ui(can, |ui| {
                let r = ticked(ui, on, name).on_hover_text(about(aid).2);
                if r.on_disabled_hover_text(t!(NOT_NOTED)).clicked() {
                    let zoom = ed.settings.record.zoom;
                    set(ed, &sel, aid, !on, zoom);
                    ui.close();
                }
            });
        }
        ui.separator();
        let hint = t!("Deletes what was recorded of the mouse and keys from the project. What's on the timeline stays");
        if ui.button(t!("Delete mouse and keys")).on_hover_text(hint).clicked() {
            let of: Vec<Id> = sel.clips().filter_map(|c| c.media()).collect();
            ed.edit().media.iter_mut().filter(|m| of.contains(&m.id)).for_each(|m| m.hands = None);
            ui.close();
        }
    });
}
