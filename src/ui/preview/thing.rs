//! Clicking on things in the player: what belongs to a mask is covered with a colour, and every click says yes or no.
use super::mask::{Place, say};
use crate::media::{thing_at, things_ready};
use crate::model::*;
use crate::ui::{Editor, theme};
use eframe::egui::{
    self, Color32, CursorIcon, Key as Press, Mesh, Painter, PointerButton, Pos2, Rect, Response, Shape, Stroke, Ui, pos2, vec2,
};
use std::sync::Arc;

/// a click is under the mouse up to here
const NEAR: f32 = 9.0;
/// rows of the colour over a thing, in points
const ROW: f32 = 1.5;

/// The project to show while somebody clicks: the clip whole again, or there would be nothing left to click on.
pub fn whole(ed: &mut Editor) -> Arc<Project> {
    let on = ed.masking.on.filter(|on| on.1.0 == 0 && ed.rate == 0.0 && ed.skim.is_none());
    let on = on.filter(|(id, at)| ed.p.clip(*id).and_then(|c| c.mask(*at)).is_some_and(|m| m.shape == Form::Thing));
    let Some((id, at)) = on else {
        ed.masking.whole = None;
        return super::typing::written(ed);
    };
    if let Some((_, p)) = ed.masking.whole.as_ref().filter(|w| Arc::ptr_eq(&w.0, &ed.p)) {
        return p.clone();
    }
    let mut p = (*ed.p).clone();
    p.clip_mut(id).and_then(|c| c.mask_mut(at)).into_iter().for_each(|m| m.off = true);
    ed.masking.whole = Some((ed.p.clone(), Arc::new(p)));
    ed.masking.whole.as_ref().unwrap().1.clone()
}

struct Spot<'a> {
    place: &'a Place,
    c: &'a Clip,
    m: &'a Media,
    /// the moment of the file, and how long one of its pictures is up
    secs: f64,
    frame: f64,
}

impl<'a> Spot<'a> {
    fn new(p: &'a Project, c: &'a Clip, place: &'a Place) -> Option<Spot<'a>> {
        let m = p.film_of(c)?;
        let now = c.source_at(place.t as f64, p.fps);
        let secs = if m.still {
            0.0
        } else if m.loops && m.dur > 0.0 {
            now.rem_euclid(m.dur)
        } else {
            now
        };
        Some(Spot { place, c, m, secs, frame: 1.0 / m.fps.max(1.0) })
    }
    /// from the middle of the file's picture to the screen
    fn show(&self, p: [f32; 2]) -> Pos2 {
        let flip = [self.c.flip_h, self.c.flip_v].map(|f| if f { -1.0 } else { 1.0 });
        self.place.show([0, 1].map(|i| p[i] * flip[i] * self.place.size[i]))
    }
    /// a place in the picture of the file, None beside it
    fn find(&self, p: Pos2) -> Option<[f32; 2]> {
        let at = self.place.find(p)?;
        let at = [0, 1].map(|i| at[i] / self.place.size[i] * if [self.c.flip_h, self.c.flip_v][i] { -1.0 } else { 1.0 } + 0.5);
        at.iter().all(|v| (0.0..=1.0).contains(v)).then_some(at)
    }
    fn here(&self, c: &Click) -> bool {
        (c.secs - self.secs).abs() < self.frame / 2.0
    }
    fn rings(&self, m: &Mask) -> Option<Arc<Rings>> {
        thing_at(self.m, &m.clicks, self.secs)
    }
    /// the click of this picture under the mouse
    fn under(&self, m: &Mask, p: Pos2) -> Option<usize> {
        m.clicks.iter().position(|c| self.here(c) && self.show(c.at.map(|v| v - 0.5)).distance(p) < NEAR)
    }
}

/// True when the mouse was for it.
pub fn edit(ed: &mut Editor, r: &Response, ui: &Ui, place: &Place, (c, at): (&Clip, MaskAt)) -> bool {
    let p = ed.p.clone();
    let (Some(spot), Some(m)) = (Spot::new(&p, c, place), c.mask(at)) else { return false };
    if ed.rate != 0.0 {
        return false;
    }
    if ui.input(|i| i.key_pressed(Press::Enter)) && !ui.ctx().text_edit_focused() {
        ed.masking.close();
        return true;
    }
    let mouse = r.hover_pos();
    if r.clicked_by(PointerButton::Primary)
        && let Some(p) = r.interact_pointer_pos()
    {
        let under = spot.under(m, p);
        let Some(place) = spot.find(p) else {
            ed.masking.close();
            return false;
        };
        let (rings, alt) = (spot.rings(m), ui.input(|i| i.modifiers.alt));
        let click = Click { secs: spot.secs, at: place, yes: !alt };
        let Some(m) = ed.edit().clip_mut(c.id).and_then(|c| c.mask_mut(at)) else { return true };
        match under {
            // a second click on it takes it back
            Some(i) => _ = m.clicks.remove(i),
            None => m.click(click, spot.frame, rings.as_deref()),
        }
        if !things_ready() {
            ed.say("Finding objects needs a download first, its button is in the details of the clip");
        }
        return true;
    }
    if let Some(p) = mouse.filter(|p| spot.find(*p).is_some()) {
        ui.ctx().set_cursor_icon(if spot.under(m, p).is_some() { CursorIcon::PointingHand } else { CursorIcon::Crosshair });
        return true;
    }
    false
}

pub fn paint(ed: &mut Editor, area: Rect, painter: &Painter, place: &Place, (c, at): (&Clip, MaskAt)) {
    let p = ed.p.clone();
    let (Some(spot), Some(m)) = (Spot::new(&p, c, place), c.mask(at)) else { return };
    if ed.rate != 0.0 {
        return;
    }
    let rings = spot.rings(m);
    for ring in rings.iter().flat_map(|r| r.iter()) {
        let line: Vec<Pos2> = ring.iter().map(|p| spot.show(*p)).collect();
        for s in [theme::edge(1.5), Stroke::new(1.5, theme::accent())] {
            painter.add(Shape::closed_line(line.clone(), s));
        }
    }
    // on an effect one sees what it does, there the line is enough
    if let Some(rings) = rings.as_ref().filter(|_| at.0 == 0) {
        painter.add(filled(
            &rings.iter().map(|r| r.iter().map(|p| spot.show(*p)).collect()).collect::<Vec<_>>(),
            area,
            theme::accent().gamma_multiply(0.4),
        ));
    }
    for click in m.clicks.iter().filter(|c| spot.here(c)) {
        let at = spot.show(click.at.map(|v| v - 0.5));
        painter.circle(at, 7.0, if click.yes { theme::TEXT } else { theme::BACK }, Stroke::new(1.5, theme::BACK));
        let ink = Stroke::new(2.0, if click.yes { theme::BACK } else { theme::TEXT });
        painter.line_segment([at - vec2(3.5, 0.0), at + vec2(3.5, 0.0)], ink);
        if click.yes {
            painter.line_segment([at - vec2(0.0, 3.5), at + vec2(0.0, 3.5)], ink);
        }
    }
    let looking = !m.clicks.is_empty() && rings.is_none() && things_ready();
    if looking {
        ed.ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    let alt = crate::ui::keys::ALT;
    let hint = match () {
        _ if looking => t!("Looking for it").to_string(),
        _ if m.clicks.is_empty() => t!("Click on an object").into(),
        _ => tf!("Click adds, {alt}+click takes away, Enter shows the result"),
    };
    say(&hint, area, painter);
}

/// A surface out of rows, so that holes stay open and any shape will do.
fn filled(rings: &[Vec<Pos2>], area: Rect, color: Color32) -> Shape {
    let mut mesh = Mesh::default();
    let ends = rings.iter().flatten().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.y), b.max(p.y)));
    let (top, bottom) = (ends.0.max(area.top()), ends.1.min(area.bottom()));
    let rows = ((bottom - top) / ROW).ceil().max(0.0) as usize;
    for y in (0..rows).map(|i| top + i as f32 * ROW) {
        let mid = y + ROW / 2.0;
        let mut at: Vec<f32> = rings
            .iter()
            .flat_map(|r| r.iter().zip(r.iter().cycle().skip(1)))
            .filter(|(a, b)| (a.y > mid) != (b.y > mid))
            .map(|(a, b)| a.x + (mid - a.y) / (b.y - a.y) * (b.x - a.x))
            .collect();
        at.sort_by(f32::total_cmp);
        for x in at.as_chunks::<2>().0 {
            let row = Rect::from_min_max(pos2(x[0].max(area.left()), y), pos2(x[1].min(area.right()), (y + ROW).min(bottom)));
            if row.is_positive() {
                mesh.add_colored_rect(row, color);
            }
        }
    }
    egui::Shape::mesh(mesh)
}
