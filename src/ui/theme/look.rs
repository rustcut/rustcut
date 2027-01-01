//! The looks beside the dark one, and colours for eyes that take red for green. Nobody but this file knows them: panels paint with the colours of theme.rs, and what they have painted
//! is recoloured on its way to the screen. So nothing can be forgotten, and what can be read in one look can be read in all of them.
use super::{BACK, HOVER, LINE, ON, PANEL, RAISED, rgb};
use crate::lock::Mutex;
use eframe::egui::epaint::ClippedShape;
use eframe::egui::epaint::shape_transform::adjust_colors;
use eframe::egui::{Color32, Context, FullOutput, Plugin, Rect, Shape, Stroke, StrokeKind, TextureId};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub enum Look {
    #[default]
    Dark,
    Darker,
    Light,
    /// black ground, white letters, and a line around everything one can press
    Contrast,
}

impl Look {
    pub const ALL: [(Look, &'static str); 4] =
        [(Look::Dark, "Dark theme"), (Look::Darker, "Darker theme"), (Look::Light, "Light theme"), (Look::Contrast, "High contrast theme")];
}

/// The ground of cards that show white letters or shapes as they would be in a video. As dark as `LINE`, and in every look.
pub const STAGE: Color32 = Color32::from_rgb(50, 50, 51);

/// The look and whether the signal colours are others, each test has its own.
#[cfg(not(test))]
static NOW: [AtomicU8; 2] = [const { AtomicU8::new(0) }; 2];
#[cfg(test)]
thread_local!(static NOW: [AtomicU8; 2] = const { [const { AtomicU8::new(0) }; 2] });

fn held<T>(f: impl FnOnce(&[AtomicU8; 2]) -> T) -> T {
    #[cfg(not(test))]
    return f(&NOW);
    #[cfg(test)]
    NOW.with(f)
}

/// colours of a project or a setting that somebody has to see as they are, and where, until the end of the picture
static KEPT: Mutex<Vec<(Color32, Rect)>> = Mutex::new(vec![]);
/// where everything stays as it is painted
static DARK: Mutex<Vec<Rect>> = Mutex::new(vec![]);

pub fn set_look(look: Look) {
    held(|n| n[0].store(look as u8, Relaxed));
}
fn look() -> Look {
    Look::ALL[held(|n| n[0].load(Relaxed)) as usize].0
}
/// What is good, and the three colours and directions, get colours that nobody takes for each other.
pub fn set_apart(on: bool) {
    held(|n| n[1].store(on as u8, Relaxed));
}
pub fn apart() -> bool {
    held(|n| n[1].load(Relaxed)) != 0
}

/// Red and green are one colour for one man in twelve, blue and green for a few people more. What these are instead.
const APART: [(Color32, Color32); 4] = [
    (super::GOOD, rgb([86, 180, 233])),
    (super::AXES[0], rgb([230, 90, 30])),
    (super::AXES[1], rgb([250, 235, 130])),
    (super::AXES[2], rgb([70, 140, 240])),
];

/// how much contrast a clip with a colour of its own needs under its name
pub(super) fn on_clips() -> f32 {
    if look() == Look::Contrast { 7.5 } else { 4.5 }
}

/// A field at `place`, and what opens from it, shows this colour as it is in every look. To be called for every picture, before or after
/// painting.
pub fn keep(c: Color32, place: Rect) {
    if look() != Look::Dark {
        KEPT.lock().unwrap().push((c, place.expand(320.0)));
    }
}

/// For pictures that are light on dark, such as the scopes: this place looks the same in every look, with all that is painted by a painter
/// clipped to it.
pub fn dark(place: Rect) {
    if look() != Look::Dark {
        DARK.lock().unwrap().push(place.expand(0.5));
    }
}

/// For what nobody recolours: the corners of a `Mesh`, and what is there before anything is painted.
pub fn shown(c: Color32) -> Color32 {
    recoloured(look(), signal(c), false)
}

fn signal(c: Color32) -> Color32 {
    APART.iter().find(|a| a.0 == c && apart()).map_or(c, |a| a.1)
}

/// a grey of ours, and which one it is in another look
type Greys = [(f32, f32); 8];
const DARKER: Greys = [(16.0, 5.0), (27.0, 14.0), (41.0, 29.0), (50.0, 37.0), (57.0, 45.0), (74.0, 62.0), (166.0, 166.0), (232.0, 232.0)];
/// Its letters are neither `BACK` nor `PANEL`: a mesh of their colour would be taken for a shade below a list, and recoloured twice.
const LIGHT: Greys =
    [(16.0, 224.0), (27.0, 245.0), (41.0, 229.0), (50.0, 208.0), (57.0, 217.0), (74.0, 197.0), (166.0, 82.0), (232.0, 21.0)];

const CONTRAST: Greys =
    [(16.0, 0.0), (27.0, 10.0), (41.0, 26.0), (50.0, 150.0), (57.0, 44.0), (74.0, 62.0), (166.0, 214.0), (232.0, 250.0)];
/// As bright as letters with a colour have to be there, as a grey. That is 7 to 1 on `HOVER`.
const LETTERS: f32 = 186.0;

/// Around a line that lies on a picture, dark on dark ground and light on light.
pub fn edge(width: f32) -> Stroke {
    let c = if look() == Look::Light { Color32::WHITE } else { Color32::BLACK };
    Stroke::new(width + 2.0, c.gamma_multiply(0.55))
}

/// The brightness of a strong colour that lies on light ground and has light letters on it, as a grey.
const STRONG: f32 = 109.0;

fn grey(of: &Greys, v: f32) -> f32 {
    let i = of.iter().position(|g| g.0 > v).unwrap_or(of.len() - 1).max(1);
    let ((a, x), (b, y)) = (of[i - 1], of[i]);
    x + (y - x) * ((v - a) / (b - a)).clamp(0.0, 1.0)
}

fn linear(v: f32) -> f32 {
    let v = v / 255.0;
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}
fn back(v: f32) -> f32 {
    255.0 * if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

/// `letters`: dark ones only stand on strong colours, and those get light ones in the light look.
fn recoloured(look: Look, c: Color32, letters: bool) -> Color32 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    let (low, high) = (r.min(g).min(b), r.max(g).max(b));
    // black and white are the edges of things that lie on pictures, and nothing at all is a sign of egui
    if look == Look::Dark || a == 0 || high == 0 || low == 255 || [Color32::PLACEHOLDER, STAGE].contains(&c) {
        return c;
    }
    let neutral = high - low < 6;
    let rgb = [r, g, b].map(|v| linear(v as f32));
    let light = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let was = back(light(rgb));
    if let Some(greys) = [(Look::Darker, &DARKER), (Look::Contrast, &CONTRAST)].iter().find(|l| l.0 == look).map(|l| l.1) {
        let v = grey(greys, high as f32) as u8;
        // dark letters lie on strong colours and stay dark
        let pale = look == Look::Contrast && letters && (60.0..LETTERS).contains(&was);
        return match neutral {
            true => Color32::from_rgba_unmultiplied(v, v, v, a),
            false if pale => {
                let k = (linear(LETTERS) - light(rgb)) / (1.0 - light(rgb));
                let [r, g, b] = rgb.map(|v| back(v + (1.0 - v) * k).round() as u8);
                Color32::from_rgba_unmultiplied(r, g, b, a)
            }
            false => c,
        };
    }
    if letters && neutral && was <= 30.0 {
        return Color32::from_rgba_unmultiplied(255, 255, 255, a);
    }
    let mut to = grey(&LIGHT, was);
    if was > 100.0 {
        let much = (high - low) as f32 / high as f32;
        to += (STRONG - to) * (much * 1.6).min(1.0);
    }
    // the same colour as strong as it gets, then darker or paler until it is as bright as wanted
    let top = rgb.iter().fold(0.0, |a: f32, v| a.max(*v));
    let mut full = rgb.map(|v| v / top);
    // Orange that only gets darker is brown. And large areas are quiet, so the video stays the most colourful thing.
    full = full.map(|v| if was > 100.0 { v.powf(1.3) } else { v + (1.0 - v) * 0.35 });
    let (want, has) = (linear(to), light(full));
    let new = if want <= has { full.map(|v| v * want / has) } else { full.map(|v| v + (1.0 - v) * (want - has) / (1.0 - has).max(1e-4)) };
    let [r, g, b] = new.map(|v| back(v).round().clamp(0.0, 255.0) as u8);
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

thread_local! {
    /// a window has a few dozen colours, and every letter has four corners
    static KNOWN: RefCell<HashMap<(Look, Color32, bool), Color32>> = RefCell::default();
}
fn quick(c: Color32, letters: bool) -> Color32 {
    let c = signal(c);
    let key = (look(), c, letters);
    KNOWN.with_borrow_mut(|k| {
        if k.len() > 4096 {
            k.clear();
        }
        *k.entry(key).or_insert_with(|| recoloured(key.0, c, letters))
    })
}

fn recolour(s: &mut Shape, kept: &[(Color32, Rect)]) {
    let is_kept = |c: Color32, at| kept.iter().any(|k| k.0 == c && k.1.contains(at));
    match s {
        Shape::Vec(all) => all.iter_mut().for_each(|s| recolour(s, kept)),
        Shape::Text(_) => adjust_colors(s, |c| *c = quick(*c, true)),
        // Pictures, and colours somebody chooses from. But the shade at the end of a list is one too, and that is a colour of ours.
        Shape::Mesh(m) => {
            let most = m.vertices.iter().map(|v| v.color).max_by_key(|c| c.a()).unwrap_or_default();
            let [r, g, b, a] = most.to_srgba_unmultiplied();
            // what is rounded comes out a little beside the colour
            let ours = r == g && g == b && a > 0 && [BACK, PANEL].iter().any(|c| c.r().abs_diff(r) < 3);
            if ours && m.texture_id == TextureId::default() {
                let new = quick(rgb([r, g, b]), false);
                Arc::make_mut(m).vertices.iter_mut().for_each(|v| v.color = new.gamma_multiply(v.color.a() as f32 / 255.0));
            }
        }
        Shape::Rect(r) if r.fill_texture_id() != TextureId::default() || is_kept(r.fill, r.rect.center()) => {
            r.stroke.color = quick(r.stroke.color, false)
        }
        Shape::Circle(r) if is_kept(r.fill, r.center) => r.stroke.color = quick(r.stroke.color, false),
        Shape::Rect(r) if look() == Look::Contrast && r.stroke.is_empty() && is_control(r.fill, r.rect) => {
            r.stroke = Stroke::new(1.0, quick(LINE, false));
            r.stroke_kind = StrokeKind::Inside;
            r.fill = quick(r.fill, false);
        }
        _ => adjust_colors(s, |c| *c = quick(*c, false)),
    }
}

/// a button, a field or a switch, by its ground and its size
fn is_control(fill: Color32, rect: Rect) -> bool {
    let (w, h) = (rect.width(), rect.height());
    [RAISED, HOVER, ON, BACK].contains(&fill) && (14.0..90.0).contains(&h) && (14.0..700.0).contains(&w)
}

pub struct Recolour;
impl Plugin for Recolour {
    fn debug_name(&self) -> &'static str {
        "look"
    }
    fn output_hook(&mut self, _: &Context, out: &mut FullOutput) {
        if look() != Look::Dark || apart() {
            let kept = std::mem::take(&mut *KEPT.lock().unwrap());
            let dark = std::mem::take(&mut *DARK.lock().unwrap());
            let light = |s: &&mut ClippedShape| !dark.iter().any(|d| d.contains_rect(s.clip_rect));
            out.shapes.iter_mut().filter(light).for_each(|s| recolour(&mut s.shape, &kept));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::{Look, recoloured};

    #[test]
    fn everything_can_be_read_in_every_look() {
        let clips = [VIDEO_CLIP, AUDIO_CLIP, TEXT_CLIP, ADJUST_CLIP, MATERIAL_CLIP];
        for (look, name) in Look::ALL {
            let ground = |c| recoloured(look, c, false);
            let letters = |c| recoloured(look, c, true);
            for on in [BACK, PANEL, RAISED, HOVER, ON, MUTED].into_iter().chain(clips).chain(clips.map(body)) {
                assert!(contrast(letters(TEXT), ground(on)) >= 7.0, "{name}: text on {on:?}");
            }
            for on in [BACK, PANEL, RAISED, HOVER] {
                assert!(contrast(letters(DIM), ground(on)) >= 4.5, "{name}: dim text on {on:?}");
            }
            for text in [BAD, KEY, GOOD].into_iter().chain(super::APART.map(|a| a.1)) {
                let least = if look == Look::Contrast { 7.0 } else { 4.5 };
                assert!(contrast(letters(text), ground(PANEL)) >= least, "{name}: {text:?} {}", contrast(letters(text), ground(PANEL)));
            }
            if look == Look::Contrast {
                for on in [BACK, PANEL, RAISED, HOVER, ON] {
                    assert!(contrast(letters(DIM), ground(on)) >= 7.0 && contrast(letters(BAD), ground(on)) >= 5.0, "on {on:?}");
                    assert!(contrast(ground(LINE), ground(on)) >= 3.0, "a line on {on:?}");
                }
            }
            for (c, accent) in ACCENTS {
                assert!(contrast(letters(BACK), ground(rgb(c))) >= 4.5, "{name}: letters on {accent}");
                assert!(contrast(ground(PANEL), ground(rgb(c))) >= 3.0, "{name}: {accent} on a panel");
            }
            // one sees where one thing ends and the next begins
            for (a, b) in [(BACK, PANEL), (PANEL, RAISED), (RAISED, HOVER), (HOVER, ON), (PANEL, LINE)] {
                let far = ground(a).r().abs_diff(ground(b).r());
                assert!(far >= 8, "{name}: {a:?} and {b:?} are {far} apart");
            }
            let greys = [BACK, PANEL, RAISED, LINE, HOVER, ON, DIM, TEXT].map(ground);
            assert!(greys.iter().all(|c| c.r() == c.g() && c.g() == c.b()), "{name}: {greys:?}");
            for c in [Color32::WHITE, Color32::BLACK, Color32::TRANSPARENT, Color32::PLACEHOLDER, Color32::from_black_alpha(100)] {
                assert_eq!(ground(c), c);
            }
        }
    }

    /// How far apart two colours are (CIE Lab) for people with the three kinds of colour blindness, after Machado, Oliveira and
    /// Fernandes 2009, "A Physiologically-based Model for Simulation of Color Vision Deficiency".
    fn seen_apart(a: Color32, b: Color32) -> [f32; 3] {
        const KINDS: [[[f32; 3]; 3]; 3] = [
            [[0.152286, 1.052583, -0.204868], [0.114503, 0.786281, 0.099216], [-0.003882, -0.048116, 1.051998]],
            [[0.367322, 0.860646, -0.227968], [0.280085, 0.672501, 0.047413], [-0.011820, 0.042940, 0.968881]],
            [[1.255528, -0.076749, -0.178779], [-0.078411, 0.930809, 0.147602], [0.004733, 0.691367, 0.303900]],
        ];
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let lab = |c: Color32, kind: [[f32; 3]; 3]| {
            let light = [c.r(), c.g(), c.b()].map(|v| super::linear(v as f32));
            let seen = kind.map(|row| dot(row, light).clamp(0.0, 1.0));
            let f = |t: f32| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
            let x = f(dot([0.4124, 0.3576, 0.1805], seen) / 0.9505);
            let (y, z) = (f(dot([0.2126, 0.7152, 0.0722], seen)), f(dot([0.0193, 0.1192, 0.9505], seen) / 1.089));
            [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
        };
        KINDS.map(|k| {
            let (a, b) = (lab(a, k), lab(b, k));
            (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
        })
    }

    #[test]
    fn signals_can_be_told_apart_without_red_and_green() {
        let least = |all: &[Color32]| {
            let pairs = all.iter().enumerate().flat_map(|(i, a)| all[i + 1..].iter().flat_map(|b| seen_apart(*a, *b)));
            pairs.fold(f32::MAX, f32::min)
        };
        assert!(least(&[GOOD, BAD]) < 12.0, "then nobody needs the switch: {}", least(&[GOOD, BAD]));
        super::set_apart(true);
        let [good, bad, x, y, z] = [GOOD, BAD, AXES[0], AXES[1], AXES[2]].map(super::shown);
        super::set_apart(false);
        assert!(least(&[good, KEY, bad]) >= 30.0, "{}", least(&[good, KEY, bad]));
        assert!(least(&[x, y, z]) >= 30.0, "{}", least(&[x, y, z]));
        // a green marker stays green, its colour is part of the project
        super::set_apart(true);
        assert!(MARKERS.iter().all(|m| super::shown(rgb(*m)) == rgb(*m)));
        super::set_apart(false);
    }

    #[test]
    fn clips_keep_their_colours() {
        for c in [VIDEO_CLIP, AUDIO_CLIP, TEXT_CLIP, MUTED, KEY, GOOD, BAD, rgb(ACCENTS[0].0)] {
            let new = recoloured(Look::Light, c, false);
            let first = |c: Color32| (0..3).max_by_key(|i| c[*i]).unwrap();
            assert_eq!(first(c), first(new), "{c:?} becomes {new:?}");
        }
        let half = recoloured(Look::Light, TEXT.gamma_multiply(0.5), false);
        assert!((120..136).contains(&half.a()), "{half:?}");
    }
}
