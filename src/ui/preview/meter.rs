//! The level meter at the right edge of the player, with its loudest moment held for a while.
use crate::ui::{Editor, theme};
use eframe::egui::{self, Rect, Sense, Stroke, Ui, pos2, vec2};

#[derive(Clone, Copy)]
pub struct Level {
    /// dB on screen, falling slowly
    db: f32,
    peak: f32,
    /// when the peak was reached, and when it last clipped
    since: f64,
    clipped: Option<f64>,
    /// when it was fed last
    fed: f64,
}

impl Default for Level {
    fn default() -> Level {
        Level { db: QUIET, peak: QUIET, since: 0.0, clipped: None, fed: 0.0 }
    }
}

/// what the meter takes from the picture
pub const WIDTH: f32 = 22.0;
const QUIET: f32 = -60.0;

impl Level {
    fn feed(&mut self, level: f32, now: f64) {
        // not `stable_dt` of egui, that is a sixtieth after every pause and lets it fall in slow motion
        let dt = (now - std::mem::replace(&mut self.fed, now)).clamp(0.0, 0.5) as f32;
        let db = (20.0 * level.max(1e-6).log10()).max(QUIET);
        self.db = db.max(self.db - 40.0 * dt).clamp(QUIET, 0.0);
        if db >= self.peak {
            (self.peak, self.since) = (db, now);
        } else if now - self.since > 1.5 {
            self.peak = (self.peak - 40.0 * dt).max(QUIET);
        }
        if level > 1.0 {
            self.clipped = Some(now);
        }
        self.clipped = self.clipped.filter(|t| now - t < 2.0);
    }
}

/// Left and right at the right edge of the player, with the loudest moment held for a while. Too loud
/// is red, and that shows even with the meter switched off.
pub fn show(ed: &Editor, both: &mut [Level; 2], ui: &mut Ui, area: Rect) {
    let now = ui.input(|i| i.time);
    both.iter_mut().zip(ed.player.level()).for_each(|(l, level)| l.feed(level, now));
    let clipped = both.iter().any(|l| l.clipped.is_some());
    let hidden = !ed.overlay.meter || ed.fullscreen;
    if both.iter().any(|l| l.peak > QUIET) && !hidden {
        ui.ctx().request_repaint_after_secs(0.03);
    } else if clipped {
        ui.ctx().request_repaint_after_secs(0.25);
    }
    let all = Rect::from_min_max(pos2(area.max.x - 18.0, area.min.y + 8.0), area.max - vec2(5.0, 8.0));
    let peak = both[0].peak.max(both[1].peak);
    let tip = match (clipped, peak > QUIET) {
        (true, _) => t!("Too loud: the sound is cut off at the top. Turn a clip down.").to_string(),
        (_, true) => tf!("Sound level, peak {peak:.1} dB"),
        _ => t!("Sound level").into(),
    };
    if hidden {
        if clipped {
            let spot = Rect::from_min_max(pos2(area.max.x - 76.0, area.min.y + 8.0), pos2(area.max.x - 8.0, area.min.y + 28.0));
            ui.painter().rect_filled(spot, theme::ROUND, theme::BACK);
            ui.put(spot, egui::Label::new(egui::RichText::new(t!("too loud")).color(theme::BAD)).sense(Sense::hover())).on_hover_text(tip);
        }
        return;
    }
    let y = |db: f32| egui::remap_clamp(db, QUIET..=0.0, all.max.y..=all.min.y);
    let p = ui.painter();
    p.rect_filled(all.expand(2.0), 0.0, theme::BACK);
    for (l, x) in both.iter().zip([all.min.x, all.max.x - 6.0]) {
        let bar = |from: f32| Rect::from_min_max(pos2(x, from), pos2(x + 6.0, all.max.y));
        let color = if l.clipped.is_some() { theme::BAD } else { theme::GOOD };
        p.rect_filled(bar(all.min.y), 0.0, theme::RAISED);
        p.rect_filled(bar(y(l.db)), 0.0, color);
        for db in [-48.0, -36.0, -24.0, -12.0] {
            p.hline(x..=x + 6.0, y(db), Stroke::new(1.0, theme::BACK));
        }
        if l.peak > QUIET {
            p.hline(x..=x + 6.0, y(l.peak) + 1.0, Stroke::new(2.0, if l.clipped.is_some() { color } else { theme::TEXT }));
        }
    }
    ui.allocate_rect(all, Sense::hover()).on_hover_text(tip);
}

#[test]
fn level_holds_its_peak_and_shows_clipping() {
    let mut l = Level::default();
    l.feed(1.2, 10.0);
    assert!(l.db == 0.0 && l.clipped.is_some());
    l.feed(0.0, 10.1);
    assert!(l.peak > 0.0 && (l.db + 4.0).abs() < 0.01);
    (1..40).for_each(|i| l.feed(0.0, 10.0 + i as f64 * 0.1));
    assert!(l.peak == QUIET && l.clipped.is_none());
    // as quick on a window that is drawn five times a second
    l.feed(1.0, 20.0);
    (1..8).for_each(|i| l.feed(0.0, 20.0 + i as f64 * 0.2));
    assert!((l.db + 56.0).abs() < 0.01, "{}", l.db);
}
