//! Typing on the text in the player. A field that nobody sees takes the keys, and the cursor is drawn where the letters are.
use super::handles::{View, corners};
use crate::model::{Clip, EMOJI, Flow, Id, Kind, MotionKind, Project, TextStyle};
use crate::render::{Caret, roll_of};
use crate::ui::{Editor, inspector, picked, theme};
use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::text_edit::TextEditState;
use eframe::egui::{
    self, CursorIcon, Event, Key, Mesh, Painter, PointerButton, Pos2, Rect, Response, Shape, Stroke, TextEdit, Ui, UiBuilder, Vec2, vec2,
};
use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Arc;

pub struct Typing {
    clip: Id,
    /// in letters: where the selection was begun, and where the cursor is
    cursor: Option<(usize, usize)>,
    places: Vec<Caret>,
    of: Option<TextStyle>,
    changed: f64,
}

/// The project to show. While somebody writes on a text it stands there whole, with all that is grouped with it, or one would type
/// into a picture where the letters are still on their way.
pub fn written(ed: &mut Editor) -> Arc<Project> {
    let field = ed.writing.as_ref().filter(|w| ed.ctx.memory(|m| m.has_focus(w.0))).map(|w| w.1.clone());
    let chosen = if inspector::at(&ed.ctx) == inspector::text::TAB { picked::now(ed) } else { None };
    let ids = ed
        .typing
        .as_ref()
        .map(|t| [t.clip].into())
        .or(field)
        .or(chosen.map(|n| [n.0].into()))
        .filter(|_| ed.rate == 0.0 && ed.skim.is_none());
    let Some(ids) = ids else {
        ed.at_rest = None;
        return ed.p.clone();
    };
    if let Some(r) = ed.at_rest.as_ref().filter(|r| Arc::ptr_eq(&r.0, &ed.p) && r.1 == ids) {
        return r.2.clone();
    }
    let mut p = (*ed.p).clone();
    p.with_groups(&ids).into_iter().for_each(|id| p.clip_mut(id).into_iter().for_each(Clip::at_rest));
    let p = Arc::new(p);
    ed.at_rest = Some((ed.p.clone(), ids, p.clone()));
    p
}

/// Text that was pasted for credits is a list of who did what: it is set like credits, and they last long enough to be read.
pub fn pasted(ed: &mut Editor, ui: &Ui, ids: &BTreeSet<Id>) {
    if !ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))) {
        return;
    }
    for id in ids {
        let p = ed.edit();
        let Some(c) = p.clip_mut(*id).filter(|c| c.rolls()) else { continue };
        if let Kind::Text(s) = &mut c.kind {
            s.set_as_credits();
        }
        let p = ed.p.clone();
        let Some(c) = p.clip(*id) else { continue };
        let Some(m) = c.anim_loop.iter().find(|m| m.kind == MotionKind::Credits) else { continue };
        let natural = ed.renderer.natural(&p, c);
        let (far, _) = roll_of(&p, c, m, 0.0, natural);
        let len = (far / crate::ui::library::titles::calm(&p)).ceil() as i64;
        if len > c.len {
            ed.edit().trim_end(*id, c.start + len, false);
        }
    }
}

/// Can one type into this clip? An emoji is a picture.
pub fn can(c: &Clip) -> bool {
    matches!(&c.kind, Kind::Text(s) if s.font != EMOJI)
}

/// The picture of a clip on the screen, however it is turned.
struct Sheet {
    from: Pos2,
    x: Vec2,
    y: Vec2,
}

impl Sheet {
    fn new([a, b, _, d]: [Pos2; 4]) -> Sheet {
        Sheet { from: a, x: b - a, y: d - a }
    }
    fn at(&self, [x, y]: [f32; 2]) -> Pos2 {
        self.from + self.x * x + self.y * y
    }
    fn find(&self, p: Pos2) -> Vec2 {
        let (d, cross) = (p - self.from, |a: Vec2, b: Vec2| a.x * b.y - a.y * b.x);
        let all = cross(self.x, self.y);
        if all.abs() < 1e-3 { Vec2::ZERO } else { vec2(cross(d, self.y), cross(self.x, d)) / all }
    }
}

/// The letter before which a click at this place of the screen means, counted in letters of the text.
fn nearest(places: &[Caret], text: &str, sheet: &Sheet, at: Pos2) -> usize {
    let way = |p: &Caret| sheet.at(p.foot) - sheet.at(p.head);
    let first = places.first().map_or(Vec2::DOWN, way).normalized();
    let straight = places.iter().all(|p| way(p).normalized().dot(first) > 0.999);
    // how far it is above or below the cursor there, and how far beside it
    let far = |p: &Caret| {
        let (d, way) = (at - sheet.at(p.head), way(p));
        let (long, one) = (way.length(), way.normalized());
        let off = (-d.dot(one)).max(d.dot(one) - long).max(0.0);
        let beside = d.dot(one.rot90()).abs();
        // the line counts first, however far away its end is. On a circle all lines are everywhere
        if straight { (off.round(), beside) } else { (off.hypot(beside), 0.0) }
    };
    let best = places.iter().map(|p| (far(p), p.byte)).min_by(|(a, _), (b, _)| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    best.map_or(0, |p| letters(text, p.1))
}
/// The cursor on its way from one place to the next, on a circle when they are turned against each other.
fn between(a: [Pos2; 2], b: [Pos2; 2], x: f32) -> [Pos2; 2] {
    let ((u, v), cross) = ((a[1] - a[0], b[1] - b[0]), |a: Vec2, b: Vec2| a.x * b.y - a.y * b.x);
    let turn = cross(u, v).atan2(u.dot(v));
    if turn.abs() < 0.01 {
        return [0, 1].map(|i| a[i].lerp(b[i], x));
    }
    let middle = a[0] + u * (cross(b[0] - a[0], v) / cross(u, v));
    a.map(|p| middle + egui::emath::Rot2::from_angle(turn * x) * (p - middle))
}
/// In a text that goes down the arrows go where they point to.
fn turn_arrows(ui: &Ui, places: &[Caret]) {
    let x = |p: Option<&Caret>| p.map_or(0.0, |p| p.head[0]);
    let rightwards = x(places.first()) < x(places.last());
    ui.input_mut(|i| {
        for e in &mut i.events {
            let Event::Key { key, .. } = e else { continue };
            *key = match *key {
                Key::ArrowDown => Key::ArrowRight,
                Key::ArrowUp => Key::ArrowLeft,
                Key::ArrowLeft if rightwards => Key::ArrowUp,
                Key::ArrowRight if rightwards => Key::ArrowDown,
                Key::ArrowLeft => Key::ArrowDown,
                Key::ArrowRight => Key::ArrowUp,
                other => other,
            };
        }
    });
}
fn letters(text: &str, byte: usize) -> usize {
    text.char_indices().take_while(|(i, _)| *i < byte).count()
}
fn byte(text: &str, letter: usize) -> usize {
    text.char_indices().nth(letter).map_or(text.len(), |(i, _)| i)
}

/// The word around a letter, from and to.
fn word(text: &str, letter: usize) -> (usize, usize) {
    let all: Vec<char> = text.chars().collect();
    let part = |i: usize| all.get(i).is_some_and(|c| c.is_alphanumeric() || *c == '_');
    let (mut a, mut b) = (letter, letter);
    while a > 0 && part(a - 1) {
        a -= 1;
    }
    while part(b) {
        b += 1;
    }
    (a, b)
}

impl Editor {
    /// Puts the cursor into a text in the player where the mouse is, or selects the word there.
    pub(super) fn type_at(&mut self, clip: Id, quad: [Pos2; 4], at: Pos2, whole_word: bool) {
        let p = self.p.clone();
        let Some(c) = p.clip(clip).filter(|c| can(c)) else { return };
        let mut c = c.clone();
        c.at_rest();
        let (text, places) = (c.words().unwrap_or(""), self.renderer.places(&p, &c));
        let n = nearest(&places, text, &Sheet::new(quad), at);
        let cursor = if whole_word { word(text, n) } else { (n, n) };
        self.typing = Some(Typing { clip, cursor: Some(cursor), places, of: None, changed: self.ctx.input(|i| i.time) });
    }
}

/// Takes the keys and the mouse for the text that is typed into. True while the mouse belongs to it and not to its frame.
pub fn edit(ed: &mut Editor, r: &Response, v: View, ui: &mut Ui) -> bool {
    let Some(mut t) = ed.typing.take() else { return false };
    let p = ed.p.clone();
    let Some(c) = p.clip(t.clip).filter(|c| can(c) && ed.rate == 0.0 && ed.sel.len() == 1 && ed.sel.contains(&c.id)) else { return false };
    let Some(sheet) = corners(ed, v, t.clip).map(Sheet::new) else { return false };
    let id = egui::Id::unique(("typing", t.clip));
    let mut text = c.words().unwrap_or("").to_string();
    let time = ui.input(|i| i.time);

    let mouse = ui.input(|i| i.pointer.latest_pos()).filter(|at| r.rect.contains(*at));
    let edge = vec2(6.0 / sheet.x.length().max(1.0), 6.0 / sheet.y.length().max(1.0));
    let inside = |at: Pos2| Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)).shrink2(edge).contains(sheet.find(at).to_pos2());
    let state = TextEditState::load(ui.ctx(), id);
    let now = state.as_ref().and_then(|s| s.cursor.char_range()).map_or((0, 0), |c| (c.secondary.index.0, c.primary.index.0));
    let held = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let over = held || r.contains_pointer() && mouse.is_some_and(inside);
    let mut keep = t.of.is_none();
    if let Some(at) = mouse.filter(|_| over) {
        ui.ctx().set_cursor_icon(CursorIcon::Text);
        let n = nearest(&t.places, &text, &sheet, at);
        let (pressed, down, shift) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.modifiers.shift));
        if r.double_clicked_by(PointerButton::Primary) {
            t.cursor = Some(word(&text, n));
        } else if pressed {
            t.cursor = Some((if shift { now.0 } else { n }, n));
        } else if held && down && n != now.1 {
            t.cursor = Some((now.0, n));
        }
        ui.data_mut(|d| d.insert_temp(id, down && (held || pressed)));
        keep |= pressed || down || r.clicked();
    }
    if !keep && !ui.memory(|m| m.has_focus(id)) {
        ui.data_mut(|d| d.remove::<bool>(id));
        return false;
    }
    let cursor = t.cursor.take();
    let select = |ui: &Ui| {
        let Some((from, to)) = cursor else { return };
        let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
        state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(from), CCursor::new(to))));
        state.store(ui.ctx(), id);
    };
    select(ui);
    if cursor.is_some() {
        t.changed = time;
    }
    if keep {
        ui.memory_mut(|m| m.request_focus(id));
    }

    if c.style(0.0).is_some_and(|s| s.flow != Flow::Across) {
        turn_arrows(ui, &t.places);
    }
    let mut hidden = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(r.rect.min, vec2(1e4, 10.0))).id_salt("typing"));
    hidden.set_clip_rect(Rect::NOTHING);
    let out = TextEdit::multiline(&mut text).id(id).desired_width(f32::INFINITY).show(&mut hidden);
    if keep {
        ui.memory_mut(|m| m.request_focus(id));
        // a press outside of the hidden field has taken the keys from it, and then it forgets what is selected
        select(ui);
    }
    if out.response.changed() {
        picked::typed(ed, ui.ctx(), id, t.clip, text.clone());
        pasted(ed, ui, &[t.clip].into());
        crate::ui::library::space::keep_edges(ed, &p, &[t.clip].into());
        t.changed = time;
    }
    picked::see(ed, ui.ctx(), id, t.clip, &text);
    let p = ed.p.clone();
    if let Some(mut c) = p.clip(t.clip).cloned() {
        c.at_rest();
        let c = &c;
        let style = if let Kind::Text(s) = &c.kind { Some(s.clone()) } else { None };
        if t.of != style {
            t.places = ed.renderer.places(&p, c);
            t.of = style;
        }
    }
    ed.typing = Some(t);
    over
}

/// Where these bytes stand on the screen: for each line the cursor on its way from the first to the last.
fn marked(places: &[Caret], at: Range<usize>, sheet: &Sheet) -> Vec<Vec<[Pos2; 2]>> {
    let piece = |line: &[Caret]| {
        let mut mine: Vec<&Caret> = line.iter().filter(|p| (at.start..=at.end).contains(&p.byte)).collect();
        mine.sort_by(|a, b| a.along.total_cmp(&b.along));
        let ends: Vec<[Pos2; 2]> = mine.into_iter().map(|p| [sheet.at(p.head), sheet.at(p.foot)]).collect();
        let ways = ends.windows(2).flat_map(|w| (0..8).map(|i| between(w[0], w[1], i as f32 / 8.0)));
        (!at.is_empty() && ends.len() > 1).then(|| ways.chain(ends.last().copied()).collect())
    };
    places.chunk_by(|a, b| a.line == b.line).filter_map(piece).collect()
}

/// A frame around the words that are chosen while the keys belong to something else. Their colour has to be seen.
fn chosen(ed: &mut Editor, v: View, painter: &Painter) {
    let writing = inspector::at(&ed.ctx) == inspector::text::TAB;
    let Some((clip, at)) = picked::now(ed).filter(|_| writing) else { return };
    let Some(sheet) = corners(ed, v, clip).map(Sheet::new) else { return };
    for strip in marked(&picked::places(ed, clip), at, &sheet) {
        let line: Vec<Pos2> = strip.iter().map(|p| p[0]).chain(strip.iter().rev().map(|p| p[1])).collect();
        painter.add(Shape::closed_line(line.clone(), theme::edge(1.5)));
        painter.add(Shape::closed_line(line, Stroke::new(1.5, theme::accent())));
    }
}

/// The selection and the cursor, on the picture.
pub fn paint(ed: &mut Editor, v: View, ui: &Ui, painter: &Painter) {
    let Some(t) = &ed.typing else { return chosen(ed, v, painter) };
    let (clip, places, changed) = (t.clip, t.places.clone(), t.changed);
    let Some(sheet) = corners(ed, v, clip).map(Sheet::new) else { return };
    let id = egui::Id::unique(("typing", clip));
    let range = TextEditState::load(ui.ctx(), id).and_then(|s| s.cursor.char_range());
    let Some(range) = range else { return };
    let words = ed.p.clip(clip).and_then(|c| c.words()).unwrap_or("").to_string();
    let (from, to) = (byte(&words, range.secondary.index.0), byte(&words, range.primary.index.0));
    let (a, b) = (from.min(to), from.max(to));
    let mark = theme::accent().gamma_multiply(0.45);
    for strip in marked(&places, a..b, &sheet) {
        let mut mesh = Mesh::default();
        for (i, ends) in strip.into_iter().enumerate() {
            let i = i as u32 * 2;
            ends.into_iter().for_each(|at| mesh.colored_vertex(at, theme::shown(mark)));
            if i > 0 {
                mesh.add_triangle(i - 2, i - 1, i);
                mesh.add_triangle(i - 1, i, i + 1);
            }
        }
        painter.add(mesh);
    }
    let place = places.iter().rfind(|p| p.byte == to).copied();
    let (mut head, mut foot) = place.map_or((sheet.at([0.5, 0.0]), sheet.at([0.5, 1.0])), |p| (sheet.at(p.head), sheet.at(p.foot)));
    if place.is_none() {
        // nothing is written, so the picture has no size
        (head, foot) = (head - vec2(0.0, 14.0), head + vec2(0.0, 14.0));
    }
    ui.output_mut(|o| {
        let cursor_rect = Rect::from_two_pos(head, foot);
        o.ime = Some(egui::output::IMEOutput {
            purpose: egui::IMEPurpose::Normal,
            rect: cursor_rect,
            cursor_rect,
            should_interrupt_composition: false,
        })
    });
    let since = ui.input(|i| i.time) - changed;
    let blinks = ui.visuals().text_cursor.blink;
    if !blinks || since % 1.0 < 0.5 {
        painter.line_segment([head, foot], theme::edge(2.0));
        painter.line_segment([head, foot], Stroke::new(2.0, theme::TEXT));
    }
    if blinks {
        ui.ctx().request_repaint_after_secs((0.5 - since % 0.5) as f32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    #[test]
    fn a_turned_sheet_finds_its_places() {
        let s = Sheet::new([pos2(100.0, 50.0), pos2(100.0, 250.0), pos2(20.0, 250.0), pos2(20.0, 50.0)]);
        let at = s.at([0.25, 0.75]);
        assert!((s.find(at) - vec2(0.25, 0.75)).length() < 1e-4 && (at - pos2(40.0, 100.0)).length() < 1e-3, "{at:?}");
    }

    #[test]
    fn a_selection_goes_around_the_circle() {
        let on = |angle: f32| [100.0, 60.0].map(|r| pos2(300.0, 300.0) + Vec2::angled(angle) * r);
        for (angle, x) in [(1.0, 0.25), (0.7, 0.5)] {
            let at = between(on(0.4), on(0.4 + angle), x);
            assert!((0..2).all(|i| at[i].distance(on(0.4 + angle * x)[i]) < 0.01), "{at:?}");
        }
        let flat = between([pos2(0.0, 0.0), pos2(0.0, 9.0)], [pos2(8.0, 0.0), pos2(8.0, 9.0)], 0.5);
        assert_eq!(flat, [pos2(4.0, 0.0), pos2(4.0, 9.0)]);
    }

    #[test]
    fn letters_and_words() {
        let text = "Мой фильм, two";
        assert_eq!((letters(text, byte(text, 5)), byte(text, 99)), (5, text.len()));
        assert_eq!([word(text, 6), word(text, 0), word(text, 9), word(text, 14)], [(4, 9), (0, 3), (4, 9), (11, 14)]);
    }
}
