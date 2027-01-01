//! Measures how well every text in the window can be read, in every look: its colour against what was painted under it.
use super::*;
use crate::ui::theme::{Look, set_apart, set_look};
use eframe::egui::{Color32, TextureId};

/// What was painted, from the back to the front. Without a colour: a picture, nobody knows what lies there.
struct Ground(Rect, Option<Color32>);

fn light(c: Color32) -> f32 {
    let l = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * l(c.r()) + 0.7152 * l(c.g()) + 0.0722 * l(c.b()) + 0.05
}

/// the colour there, None when a picture shows through
fn at(all: &[Ground], p: Pos2) -> Option<Color32> {
    all.iter().filter(|g| g.0.contains(p)).fold(None, |under, g| match (under, g.1) {
        (_, None) => None,
        (_, Some(c)) if c.a() == 255 => Some(c),
        (Some(u), Some(c)) => Some(u.blend(c)),
        (None, Some(_)) => None,
    })
}

/// Each text with its contrast. What is switched off is paler on purpose, WCAG leaves it out too.
fn measured(shapes: &[egui::epaint::ClippedShape]) -> Vec<(f32, String)> {
    fn picture(over: Rect, all: &mut Vec<Ground>, out: &mut Vec<(Pos2, f32, String)>) {
        out.retain(|t| !over.contains(t.0));
        all.push(Ground(over, None));
    }
    fn one(s: &Shape, clip: Rect, all: &mut Vec<Ground>, out: &mut Vec<(Pos2, f32, String)>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| one(s, clip, all, out)),
            Shape::Rect(r) if r.fill_texture_id() != TextureId::default() => picture(r.rect.intersect(clip), all, out),
            Shape::Rect(r) if r.fill.a() > 0 => {
                let over = r.rect.intersect(clip);
                // nobody reads what lies under a window
                out.retain(|t| r.fill.a() < 255 || !over.contains(t.0));
                all.push(Ground(over, Some(r.fill)));
            }
            Shape::Circle(c) if c.fill.a() > 0 => {
                all.push(Ground(Rect::from_center_size(c.center, egui::Vec2::splat(c.radius * 1.4)), Some(c.fill)))
            }
            Shape::Mesh(m) => picture(m.calc_bounds().intersect(clip), all, out),
            Shape::Path(p) if p.fill.a() > 0 => all.push(Ground(Rect::from_points(&p.points).intersect(clip), None)),
            Shape::Text(t) if t.opacity_factor == 1.0 => {
                for row in &t.galley.rows {
                    let middle = t.pos + row.rect().center().to_vec2();
                    let text = row.text();
                    if !clip.contains(middle) || !text.contains(|c: char| c.is_alphanumeric()) {
                        continue;
                    }
                    let Some(ground) = at(all, middle) else { continue };
                    let mut inks: Vec<Color32> = row.visuals.mesh.vertices.iter().map(|v| v.color).collect();
                    inks.dedup();
                    let own = |c| if c == Color32::PLACEHOLDER { t.fallback_color } else { c };
                    let inks = inks.into_iter().map(|c| t.override_text_color.unwrap_or(own(c)));
                    for ink in inks.filter(|c| c.a() == 255) {
                        let (a, b) = (light(ink), light(ground));
                        out.push((middle, a.max(b) / a.min(b), format!("{text:?} {ink:?} on {ground:?}")));
                    }
                }
            }
            _ => {}
        }
    }
    let (mut all, mut out) = (vec![], vec![]);
    shapes.iter().for_each(|s| one(&s.shape, s.clip_rect, &mut all, &mut out));
    out.into_iter().map(|t| (t.1, t.2)).collect()
}

#[test]
fn every_text_can_be_read_in_every_look() {
    let d = dir("walk-contrast");
    let p = film(&d);
    let mut poor = BTreeMap::new();
    let mut count = 0;
    for (look, name) in Look::ALL {
        let mut w = Walk::new(p.clone(), vec2(1600.0, 900.0));
        // the settings put it in force again when they are open
        (w.app.ed.settings.look, w.app.ed.settings.apart) = (look, look == Look::Contrast);
        set_look(look);
        set_apart(look == Look::Contrast);
        let least = if look == Look::Contrast { 7.0 } else { 4.5 };
        let mut check = |w: &mut Walk, place: &str| {
            // a window that opens shines through for a moment
            (0..2).for_each(|_| w.look(place));
            for (v, text) in measured(&w.shapes) {
                count += 1;
                if v < least - 0.05 {
                    poor.insert(text, format!("{v:.1} in {name}, {place}"));
                }
            }
        };
        check(&mut w, "start");
        for tab in ["Text", "Elements", "Effects", "Looks", "Transitions", "Sound", "Media"] {
            w.click(t!(tab));
            check(&mut w, tab);
        }
        for c in p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect::<Vec<_>>() {
            w.app.ed.sel = [c].into();
            check(&mut w, "details");
        }
        for (panel, name) in Panel::ALL {
            w.app.ed.show_panel = Some(panel);
            check(&mut w, name);
        }
        w.app.space = Workspace::default();
        w.look("bar");
        w.click(t!("File"));
        check(&mut w, "menu");
        w.key(Key::Escape);
        // the field for the accent keeps its colour around itself too
        w.app.ed.sel.clear();
        w.app.ed.act(Action::Settings);
        for section in ["General", "Look", "Easier to use", "Playback", "Storage", "Shortcuts"] {
            w.look("settings");
            let at = w.now.iter().rfind(|n| n.0 == t!(section)).unwrap().1.center();
            w.click_at(at, PointerButton::Primary);
            check(&mut w, section);
        }
        w.key(Key::Escape);
        w.app.ed.act(Action::Export);
        check(&mut w, "export");
    }
    (set_look(Look::Dark), set_apart(false));
    clear(&d);
    assert!(count > 2000, "{count}");
    assert!(poor.is_empty(), "{} of {count}: {poor:#?}", poor.len());
}
