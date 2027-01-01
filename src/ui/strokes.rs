//! Which panel the keys are meant for, and what is shown after the first stroke of a sequence.
use crate::ui::workspace::Panel;
use crate::ui::{Action, Editor, keys, theme};
use eframe::egui::{self, Align2, Context, Id, RichText, ViewportId, vec2};

impl Editor {
    /// The panels whose keys count now, the first of them most. Those that take commands for themselves come first.
    pub fn in_use(&self) -> Vec<Panel> {
        if self.keys.in_use(&self.ctx) {
            return vec![Panel::Keyframes];
        }
        let clicked = self.panel_used.filter(|c| c.1 + 1 >= drawn(&self.ctx)).map(|c| c.0);
        // something was opened in the source since the click
        let clicked = clicked.filter(|p| !self.source_focus || !matches!(p, Panel::Timeline | Panel::Player));
        let source = (self.source_focus && clicked != Some(Panel::Source)).then_some(Panel::Source);
        clicked.into_iter().chain(source).collect()
    }
    /// A panel is drawn, and was clicked or not.
    pub fn use_panel(&mut self, ctx: &Context, panel: Panel, clicked: bool) {
        if clicked || self.panel_used.is_some_and(|c| c.0 == panel) {
            self.panel_used = Some((panel, drawn(ctx)));
        }
    }
    /// the key that does it now, as it stands on the keyboard
    pub fn key(&self, a: Action) -> String {
        keys::pretty(keys::key_of(&self.settings, a, &self.in_use()))
    }
}

/// what people call a button of the mouse that is a key
pub fn button(name: &str) -> Option<&'static str> {
    Some(match name {
        "Middle" => t!("Middle click"),
        "Extra1" => t!("Mouse back"),
        "Extra2" => t!("Mouse forward"),
        _ => return None,
    })
}

/// counts for all windows alike
fn drawn(ctx: &Context) -> u64 {
    ctx.cumulative_pass_nr_for(ViewportId::ROOT)
}

fn id() -> Id {
    Id::unique("what may follow")
}

/// how much room it takes at the lower edge of the window
pub fn high(ed: &Editor, ctx: &Context) -> f32 {
    ed.strokes.as_ref().and_then(|_| ctx.memory(|m| m.area_rect(id()))).map_or(0.0, |r| r.height() + 4.0)
}

/// `nothing` was pressed and leads nowhere.
pub fn hint(ed: &mut Editor, ctx: &Context, nothing: Option<String>) {
    if let Some(keys) = nothing {
        let key = keys::pretty(&keys);
        ed.say(tf!("{key} does nothing"));
    }
    let Some(w) = ed.strokes.as_ref().filter(|_| ctx.input(|i| i.focused)) else { return };
    let (_, next) = keys::meant(&ed.settings, &w.at, &w.first);
    let area = egui::Area::new(id()).order(egui::Order::Tooltip).interactable(false);
    area.anchor(Align2::CENTER_BOTTOM, vec2(0.0, -14.0)).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).inner_margin(egui::Margin::symmetric(14, 9)).show(ui, |ui| {
            let key = keys::pretty(&w.first);
            ui.label(RichText::new(tf!("{key}, then")).color(theme::DIM));
            egui::Grid::new("strokes").spacing(vec2(16.0, 4.0)).min_col_width(20.0).show(ui, |ui| {
                for (second, a) in next.iter().take(ROWS) {
                    ui.label(RichText::new(keys::pretty(second)).font(theme::strong(theme::BODY.size)));
                    ui.label(a.name());
                    ui.end_row();
                }
                for a in &w.own {
                    ui.label(RichText::new(t!("nothing")).color(theme::DIM));
                    ui.label(a.name());
                    ui.end_row();
                }
            });
            if let Some(n) = next.len().checked_sub(ROWS + 1) {
                ui.label(RichText::new(tf!("and {} more", n + 1)).color(theme::DIM));
            }
        });
    });
}

const ROWS: usize = 12;
