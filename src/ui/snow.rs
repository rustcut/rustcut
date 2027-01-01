//! Snow around New Year. It falls over the panels, under windows and menus, never over the video, and stops when nobody is there.
use super::preview::Screen;
use super::{Editor, paste, theme};
use eframe::egui::{Id, Pos2, Rect, Stroke, Ui, Vec2, vec2};
use std::f32::consts::TAU;
use std::sync::LazyLock;
use std::time::Duration;

/// after so many seconds without a hand on mouse or keys
const AWAY: f64 = 60.0;

pub fn fall(ed: &Editor, screen: &Screen, ui: &Ui) {
    static NOW: LazyLock<bool> = LazyLock::new(|| season(&paste::moment()));
    if !ed.settings.snows() || !*NOW {
        return;
    }
    let (ctx, id) = (ui.ctx(), Id::unique("snow"));
    let (now, here) = ctx.input(|i| (i.time, i.focused && !i.events.is_empty()));
    let last = ctx.data_mut(|d| {
        let last = d.get_temp_mut_or(id, now);
        if here {
            *last = now;
        }
        *last
    });
    let on = ctx.input(|i| i.focused) && now - last < AWAY && ed.rate == 0.0 && ed.export.progress().is_none();
    let much = ctx.animate_bool_with_time(id, on, 1.5);
    if much == 0.0 {
        return;
    }
    let all = ctx.content_rect();
    let paint = ui.painter().with_clip_rect(all);
    for f in flakes(all, now).filter(|f| !screen.place.expand(f.size).contains(f.at)) {
        let c = theme::TEXT.gamma_multiply(much * f.size / 12.0);
        if f.size < 3.0 {
            paint.circle_filled(f.at, f.size * 0.6, c);
            continue;
        }
        let line = Stroke::new(1.0, c);
        for arm in 0..6 {
            let way = Vec2::angled(f.turn + arm as f32 * TAU / 6.0) * f.size;
            paint.line_segment([f.at, f.at + way], line);
            for side in [-1.0, 1.0] {
                let twig = Vec2::angled(f.turn + (arm as f32 + side) * TAU / 6.0) * f.size * 0.4;
                paint.line_segment([f.at + way * 0.5, f.at + way * 0.5 + twig], line);
            }
        }
    }
    ctx.request_repaint_after(Duration::from_millis(33));
}

/// `day` begins like 2026-12-31
fn season(day: &str) -> bool {
    day.get(5..10).is_some_and(|d| !("01-15".."12-20").contains(&d))
}

struct Flake {
    at: Pos2,
    /// from its middle to the end of an arm
    size: f32,
    turn: f32,
}

/// all of them after so many seconds
fn flakes(all: Rect, secs: f64) -> impl Iterator<Item = Flake> {
    let many = (all.area() / 11_000.0).min(250.0) as u32;
    (0..many).map(move |i| {
        let any = |n: u32| ((i as f64 * 12.9898 + n as f64 * 78.233).sin() * 43_758.545).rem_euclid(1.0);
        // most are far away
        let size = 1.2 + 6.0 * any(0).powi(3);
        let down = (any(1) + secs * (12.0 + 5.0 * size) / all.height().max(1.0) as f64).fract();
        let side = (secs * (0.3 + 0.5 * any(2)) + 99.0 * any(3)).sin() * 16.0;
        let edge = 8.0;
        let at = vec2((any(4) * all.width() as f64 + side) as f32, down as f32 * (all.height() + 2.0 * edge) - edge);
        Flake { at: all.min + at, size: size as f32, turn: ((any(5) - 0.5) * secs + 6.0 * any(6)) as f32 }
    })
}

#[test]
fn it_snows_around_new_year_and_falls_down() {
    for (day, snow) in [("2026-12-19", false), ("2026-12-20", true), ("2027-01-01", true), ("2027-01-14", true), ("2027-01-15", false)] {
        assert_eq!(season(day), snow, "{day}");
    }
    assert!(!season("2027-07-01 12.00.00") && !season(""));
    let all = Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0));
    let (a, b): (Vec<_>, Vec<_>) = (flakes(all, 50.0).collect(), flakes(all, 50.1).collect());
    assert!(a.len() > 50 && a.iter().all(|f| all.expand(20.0).contains(f.at)));
    let fell = a.iter().zip(&b).filter(|(a, b)| b.at.y > a.at.y).count();
    assert!(fell > a.len() * 9 / 10, "{fell} of {}", a.len());
}
