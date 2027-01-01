//! Several clips in one place: put together, looked through with a key, and taken apart again.
use crate::model::*;
use crate::ui::widgets::{clock, item};
use crate::ui::{Action, Editor};
use eframe::egui;
use std::collections::BTreeSet;

impl Editor {
    /// the selected clips that have takes, otherwise those at the playhead
    fn with_takes(&self) -> BTreeSet<Id> {
        let has = |id: &Id| self.p.clip(*id).is_some_and(|c| c.takes.len() > 1);
        let mut all = self.selected();
        all.retain(has);
        if all.is_empty() && self.sel.is_empty() {
            all = self.under_head(self.head()).into_iter().collect();
            all.retain(has);
        }
        all
    }

    pub(super) fn can_take(&self, a: Action) -> bool {
        if a == Action::PutTakes { self.selected().len() > 1 } else { !self.with_takes().is_empty() }
    }

    pub(super) fn take_act(&mut self, a: Action) {
        let ids = self.with_takes();
        let mut p = (*self.p).clone();
        let done = match a {
            Action::PutTakes => p.put_takes(&self.selected()).map(|left| self.sel = left),
            Action::SpreadTakes if !ids.is_empty() => Ok(self.sel = p.spread_takes(&ids)),
            _ => p.next_take(&ids, if a == Action::PrevTake { -1 } else { 1 }),
        };
        match done {
            Ok(()) => *self.edit() = p,
            Err(e) => self.say(e),
        }
    }
}

/// the part of the right click menu about takes
pub fn menu(ed: &mut Editor, ui: &mut egui::Ui, c: &Clip) {
    if c.takes.len() < 2 {
        if ed.selected().len() > 1 {
            item(ed, ui, Action::PutTakes, true);
        }
        return;
    }
    ui.menu_button(t!("Takes"), |ui| {
        ui.set_min_width(290.0);
        let now = c.take();
        egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            for n in 0..c.takes.len() {
                let Some(with) = c.with_take(&ed.p, n, i64::MAX) else { continue };
                let name = ed.p.media_of(&with).map_or(String::new(), |m| m.shown().to_string());
                if ui.selectable_label(now == Some(n), format!("{}   {name}   {}", n + 1, clock(with.src_in))).clicked() {
                    if let Err(e) = ed.edit().choose_take(c.id, n) {
                        ed.say(e);
                    }
                    ui.close();
                }
            }
        });
        ui.separator();
        for a in [Action::PrevTake, Action::NextTake] {
            item(ed, ui, a, true);
        }
        ui.separator();
        item(ed, ui, Action::PutTakes, ed.selected().len() > 1);
        item(ed, ui, Action::SpreadTakes, true);
    });
}
