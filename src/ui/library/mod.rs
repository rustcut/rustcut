use crate::model::{EffectKind, Media};
use crate::ui::widgets::{self, choice, icons, ring};
use crate::ui::{Drop, Editor, packs, theme, tutorial};
use eframe::egui::{self, ColorImage, Sense, TextureHandle, Ui, vec2};
use std::collections::HashMap;

pub mod edits;
pub mod effects;
mod elements;
pub mod emoji;
pub mod folders;
pub mod freesound;
mod layouts;
pub mod looks;
pub mod luts;
pub mod materials;
pub mod media;
pub mod shapes;
mod sound;
pub mod space;
pub mod text;
pub mod titles;
pub mod transitions;
pub mod visuals;
pub mod yours;

pub use text::{pictures, styles, text_texture};

type Show = fn(&mut Editor, &mut Ui);

/// Something dragged to the timeline that is fetched once it is let go: what it will be, and what puts it there.
pub struct Far {
    pub soon: Media,
    pub add: Box<dyn Fn(&mut Editor, Drop) + Send + Sync>,
}

/// everything that can be added to the timeline, one line per tab
const TABS: [(&str, &str, Show); 8] = [
    ("Media", icons::FILM_STRIP, media::show),
    ("Text", icons::TEXT_T, text::show),
    ("Elements", icons::SHAPES, elements::show),
    ("Edits", icons::LIGHTNING, edits::show),
    ("Effects", icons::SPARKLE, effects::show),
    ("Looks", icons::PALETTE, looks::show),
    ("Transitions", icons::FLIP_HORIZONTAL, transitions::show),
    ("Sound", icons::MUSIC_NOTES, sound::show),
];

/// how large the small pictures on cards are made
const CARD: (u32, u32) = (320, 180);

/// Is there time to make one more picture now? Otherwise the card stays empty until the next one of the window.
fn time_for(ui: &Ui, left: &mut u32) -> bool {
    if *left == 0 {
        ui.ctx().request_repaint();
        return false;
    }
    *left -= 1;
    true
}

/// The picture of a card that moves under the mouse. `make` gets how many seconds the mouse has been there, None for the picture at
/// rest, which is made once in every language, and again when `of` is another.
fn moving(
    ui: &Ui,
    id: egui::Id,
    of: usize,
    name: &'static str,
    over: bool,
    make: impl FnOnce(Option<f64>) -> Option<ColorImage>,
) -> Option<TextureHandle> {
    let of = (of, crate::lang::now().code);
    let (was, mut all): ((usize, &'static str), HashMap<&'static str, TextureHandle>) = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    if was != of {
        all.clear();
    }
    let (rest, since, now) = (all.get(name).cloned(), id.with(name), ui.input(|i| i.time));
    if !over {
        ui.data_mut(|d| d.remove_temp::<f64>(since));
        if rest.is_some() {
            return rest;
        }
    }
    let secs = rest.is_some().then(|| now - ui.data_mut(|d| *d.get_temp_mut_or(since, now)));
    let image = make(secs)?;
    // the mouse is on one card only, so all share the one that moves
    let key = if secs.is_some() { "" } else { name };
    let tex = match all.get(key).cloned() {
        Some(mut t) => {
            t.set(image, Default::default());
            t
        }
        None => ui.ctx().load_texture("card", image, Default::default()),
    };
    all.insert(key, tex.clone());
    ui.data_mut(|d| d.insert_temp(id, (of, all)));
    if secs.is_some() {
        ui.ctx().request_repaint();
    }
    Some(tex)
}

/// Can a card with these effects be drawn at once? Otherwise it stays empty for a moment and the window goes on.
fn ready(ed: &mut Editor, ui: &Ui, kinds: impl Iterator<Item = &'static EffectKind>) -> bool {
    let ready = ed.renderer.warm(kinds);
    if !ready {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
    }
    ready
}

/// The parts of a tab in rows: names where there is room, signs otherwise. Returns the open one and whether it was just chosen.
fn choose(ui: &mut Ui, id: &str, parts: &[(&str, &str, &str)]) -> (usize, bool) {
    let id = egui::Id::unique(id);
    let open: usize = ui.data(|d| d.get_temp(id)).unwrap_or(0);
    let wide = ui.available_width() - 4.0;
    let one = wide >= 60.0 * parts.len() as f32;
    let per = if one { parts.len() } else { parts.len().div_ceil(2) };
    let words = wide >= 60.0 * per as f32;
    let items: Vec<_> = parts.iter().enumerate().map(|(i, p)| (if words { p.0 } else { p.1 }, p.2, i == open)).collect();
    let mut new = None;
    for (n, part) in items.chunks(per).enumerate() {
        let row = ui.allocate_exact_size(vec2(wide, theme::ROW), Sense::hover()).0;
        new = new.or(choice(ui, row, part).map(|i| n * per + i));
        for (p, (sign, hint, _)) in parts[n * per..].iter().zip(part) {
            let at = ui.ctx().read_response(ui.scope_id().with(if icons::is(sign) { hint } else { sign }));
            at.into_iter().for_each(|a| tutorial::spot(ui, ("part", p.0), a.rect));
        }
    }
    ui.data_mut(|d| d.insert_temp(id, new.unwrap_or(open)));
    ui.add_space(4.0);
    (new.unwrap_or(open), new.is_some())
}

/// The part that is open until somebody has chosen one.
fn begin(ui: &Ui, parts: &str, part: usize) {
    ui.data_mut(|d| _ = d.get_temp_mut_or(egui::Id::unique(parts), part));
}

/// open this part of a tab the next time, by its number
fn go_to(ctx: &egui::Context, tab_name: &str, parts: &str, part: usize) {
    show_tab(ctx, tab_name);
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(parts), part));
}

/// bring a tab to the front
pub fn show_tab(ctx: &egui::Context, name: &str) {
    let at = TABS.iter().position(|t| t.0 == name).unwrap_or(0);
    ctx.data_mut(|d| d.insert_temp(tab(), at));
}

fn tab() -> egui::Id {
    egui::Id::unique("library tab")
}

pub fn at(ctx: &egui::Context) -> &'static str {
    TABS[ctx.data(|d| d.get_temp(tab())).unwrap_or(0)].0
}
pub fn names() -> impl Iterator<Item = &'static str> {
    TABS.into_iter().map(|t| t.0)
}
/// which part is open in the row of this name
pub fn part(ctx: &egui::Context, parts: &str) -> usize {
    ctx.data(|d| d.get_temp(egui::Id::unique(parts))).unwrap_or(0)
}
/// this tab, with the parts of all as they are at the start, for the tutorial
pub fn open_first(ctx: &egui::Context, name: &str) {
    [("texts", 0), ("sound", 1), ("elements", 1)].into_iter().for_each(|(parts, part)| go_to(ctx, name, parts, part));
}
pub fn open_part(ctx: &egui::Context, name: &str, parts: &str, part: usize) {
    go_to(ctx, name, parts, part);
}

/// Whoever goes to the page Colour wants the tools for it, which come first among the effects, and not the files.
pub fn for_colour(ui: &Ui) {
    let at = |name: &str| TABS.iter().position(|t| t.0 == name);
    let open: Option<usize> = ui.data(|d| d.get_temp(tab()));
    // stays English, these are looked up
    let (effects, looks) = (at("Effects"), at("Looks"));
    if open.is_none() || ![effects, looks].contains(&open) {
        ui.data_mut(|d| d.insert_temp(tab(), effects.unwrap_or(0)));
    }
}

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let all = ui.max_rect();
    let id = tab();
    let mut open: usize = ui.data(|d| d.get_temp(id)).unwrap_or(0);
    if let Some(i) = widgets::tabs(ui, &TABS.map(|(name, icon, _)| (name, Some(icon))), open) {
        open = i;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    for (name, ..) in TABS {
        let at = ui.ctx().read_response(ui.scope_id().with(("tab", name)));
        at.into_iter().for_each(|a| tutorial::spot(ui, ("tab", name), a.rect));
    }
    ui.add_space(6.0);
    ui.push_id(open, |ui| packs::over(ed, ui, TABS[open].0, TABS[open].2));
    // let go over the library they only go in there, anywhere else one is also put on a clip
    if ui.rect_contains_pointer(all) && ed.dropped.iter().any(|f| luts::is_lut(f)) {
        let new = ed.dropped.extract_if(.., |f| luts::is_lut(f)).collect();
        luts::add(ed, new, None);
    }
    // these belong to no clip, wherever they are dropped
    let new: Vec<_> = ed.dropped.extract_if(.., |f| crate::ui::effect_files::is_effect(f)).collect();
    if !new.is_empty() {
        crate::ui::effect_files::add(ed, new);
    }
    if ui.rect_contains_pointer(all) && !ed.dropped.is_empty() {
        yours::dropped(ed, TABS[open].0);
    }
    if !ed.over_tracks && ui.input(|i| !i.raw.hovered_files.is_empty()) {
        ring(ui.painter(), all, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;
    use eframe::egui::text::Fonts;

    #[test]
    fn the_page_for_colours_leaves_looks_open() {
        for lang in &crate::lang::ALL {
            crate::lang::speak(lang.code);
            let named = |name: &str| TABS.iter().position(|t| t.0 == name).unwrap();
            for (before, after) in [("Looks", "Looks"), ("Effects", "Effects"), ("Media", "Effects")] {
                let ctx = egui::Context::default();
                ctx.data_mut(|d| d.insert_temp(tab(), named(before)));
                ctx.run_ui(Default::default(), |ui| for_colour(ui)).textures_delta.clear();
                assert_eq!(ctx.data(|d| d.get_temp(tab())), Some(named(after)), "{}: {before}", lang.code);
            }
        }
        crate::lang::speak("en");
    }

    #[test]
    fn names_fit_under_their_cards() {
        // all at once, whoever translates wants the whole list
        let mut bad = vec![];
        for lang in &crate::lang::ALL {
            crate::lang::speak(lang.code);
            let mut fonts = Fonts::new(Default::default(), theme::fonts());
            let small = if lang.code == "en" { theme::BODY } else { theme::SMALL };
            let mut wide =
                |name: &str| fonts.with_pixels_per_point(1.0).layout_no_wrap(t!(name).into(), small.clone(), theme::TEXT).size().x;
            let layouts = crate::ui::layouts::LAYOUTS.iter().map(|l| l.name);
            let effects =
                EffectKind::all().map(|k| k.name).chain(READY.iter().map(|r| r.name)).chain(TransKind::all().map(|k| k.look.name));
            let visuals = visuals::styles().into_iter().map(|v| v.0);
            let materials = MATERIAL_PRESETS.iter().map(|m| m.name).chain(Look::ALL.iter().map(|l| l.name));
            let space = SPACE_PRESETS.iter().map(|s| s.name).chain(SOLID_PRESETS.iter().map(|s| s.name));
            let all = layouts
                .chain(effects)
                .chain(visuals)
                .chain(materials)
                .chain(space)
                .chain(titles::TITLES.iter().map(|t| t.name))
                .chain(Edit::ALL.iter().map(|e| e.name))
                .map(|n| (n, 104.0));
            let cards = all.chain(SHAPE_PRESETS.iter().map(|s| (s.name, 88.0)));
            let kinds = EffectKind::all().chain(TransKind::all().map(|k| &k.look)).chain(&SHAPES);
            let label = crate::ui::inspector::row::label(300.0);
            for (name, most) in cards.chain(kinds.flat_map(|k| k.values).map(|v| (v.name, label))) {
                let is = wide(name);
                if is > most {
                    bad.push(format!("{} {name}: {} is {is:.0} of {most:.0} wide", lang.code, t!(name)));
                }
            }
        }
        (bad.sort(), bad.dedup());
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
