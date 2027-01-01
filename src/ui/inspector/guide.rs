//! What "Displacement" goes by, and a word about what "Datamosh" needs.
use super::Sel;
use super::effects::each;
use super::row::{self, Row};
use crate::model::*;
use crate::ui::Editor;
use crate::ui::widgets::{choice, dropdown};
use eframe::egui::{self, RichText, Ui};

/// The ready ones, to go from one to the other.
pub fn ready(ed: &mut Editor, ui: &mut Ui, sel: &Sel, first: &Clip, e: &VisualEffect) {
    let same = |r: &&Ready| {
        r.kind == e.kind
            && r.values.iter().all(|(key, v)| {
                let now = e.values.get(*key).and_then(|a| a.first()).filter(|a| a.keys.is_empty()).map(|a| a.v);
                now == Some(*v)
            })
    };
    let now = READY.iter().find(same).map(|r| r.name);
    let mut row = Row::new(ui, "Ready-made");
    let area = row.wide();
    let mut pick = None;
    row.ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
        dropdown("ready", area.width() - 8.0, now.map_or(t!("Own"), |n| t!(n))).show_ui(ui, |ui| {
            for r in READY.iter().filter(|r| r.kind == e.kind) {
                if ui.selectable_label(now == Some(r.name), t!(r.name)).clicked() {
                    pick = Some(r);
                }
            }
        });
    });
    if let Some(r) = pick {
        each(ed, sel, first, e.id, |c, i| r.set(c, c.effects[i].id));
    }
}

/// Another track, a file of the project, or a pattern of its own.
pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel, first: &Clip, e: &VisualEffect) {
    let p = ed.p.clone();
    let mine: Vec<usize> = sel.ids.iter().filter_map(|id| p.find(*id)).map(|(t, _)| t).collect();
    let top = mine.iter().copied().max().unwrap_or(0);
    // those above come first, the closest one before all
    let mut others: Vec<usize> = p.of_kind(TrackKind::Video).into_iter().filter(|t| !mine.contains(t)).collect();
    others.sort_by_key(|t| (*t < top, t.abs_diff(top)));
    let middle = first.start + row::inside(first, ed.head());
    let name = |t: usize| {
        let track = &p.tracks[t];
        // what lies there now says more than the name of a track, or what comes first over this clip
        let over = track.clips.iter().position(|c| c.start < first.end() && c.end() > first.start);
        let clip = track.at(middle).or(over).map(|i| p.shown(&track.clips[i]).lines().next().unwrap_or("").to_string());
        let track = crate::lang::given(&track.name);
        clip.map_or(track.to_string(), |c| format!("{track}: {c}"))
    };
    let files: Vec<&Media> = p.media.iter().filter(|m| m.video && !m.is_line()).collect();
    let track = match e.guide {
        Some(Guide::Track { track, .. }) => p.tracks.iter().position(|t| track != 0 && t.id == track),
        _ => None,
    };
    let shown = match e.guide {
        None => t!("A pattern").to_string(),
        Some(Guide::Track { .. }) => track.map_or(t!("It is gone").to_string(), name),
        Some(Guide::File(m)) => files.iter().find(|f| f.id == m).map_or(t!("It is gone").to_string(), |m| m.name.clone()),
    };
    let mut row = Row::new(ui, "Bent by");
    let area = row.wide();
    let mut pick = None;
    row.ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
        let list = dropdown("bent by", area.width() - 8.0, shown).show_ui(ui, |ui| {
            if ui.selectable_label(e.guide.is_none(), t!("A pattern")).clicked() {
                pick = Some(None);
            }
            if !others.is_empty() {
                ui.weak(t!("Another track"));
            }
            for &t in &others {
                if ui.selectable_label(track == Some(t), name(t)).clicked() {
                    pick = Some(Some(Err(t)));
                }
            }
            if !files.is_empty() {
                ui.weak(t!("A file of the project"));
            }
            for m in &files {
                let on = e.guide == Some(Guide::File(m.id));
                if ui.selectable_label(on, &m.name).clicked() {
                    pick = Some(Some(Ok(m.id)));
                }
            }
        });
        list.response.on_hover_text(t!("Bright and dark of this picture push the clip aside. Grey leaves it where it is"));
    });
    if let Some(to) = pick {
        let seen = matches!(e.guide, Some(Guide::Track { seen: true, .. }));
        let guide = to.map(|to| match to {
            Ok(file) => Guide::File(file),
            Err(t) => Guide::Track { track: ed.edit().track_id(t), seen },
        });
        each(ed, sel, first, e.id, |c, i| c.effects[i].guide = guide);
        return;
    }
    let Some(Guide::Track { seen, .. }) = e.guide.filter(|_| track.is_some()) else { return };
    let row = Row::new(ui, "Show it too");
    let rect = row.wide().with_max_x(row.control.left() + 72.0);
    if let Some(i) = choice(&row.ui, rect, &[("Off", "", !seen), ("On", "", seen)]) {
        each(ed, sel, first, e.id, |c, n| {
            if let Some(Guide::Track { seen, .. }) = &mut c.effects[n].guide {
                *seen = i == 1;
            }
        });
    }
}

/// Datamosh needs pictures that move, and a moment to find out how.
pub fn films(ui: &mut Ui, moves: bool) {
    if !moves {
        let text =
            t!("Nothing moves in this clip by itself, so there is nothing to drag along. Of several clips, make a compound clip first.");
        ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
    } else if crate::render::finding_moves() {
        ui.weak(t!("Finding out how everything moves. What is ready already shows."));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    }
}
