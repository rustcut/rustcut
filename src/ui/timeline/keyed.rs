//! The clips for people without a mouse and for screen readers: one of them has the keyboard, arrows go from clip to clip and from
//! track to track, and each says what it is.
use super::{Lanes, Row, View, clips};
use crate::model::*;
use crate::ui::widgets::{clock, length};
use crate::ui::{Editor, reach, theme};
use eframe::egui::{self, Event, Key, Rect, Role, Sense, WidgetInfo, pos2};

fn spot(id: Id) -> egui::Id {
    egui::Id::unique(("clip for the keyboard", id))
}

pub(super) fn show(ed: &mut Editor, v: &mut View, l: &Lanes, ui: &mut egui::Ui) {
    let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(l.rect));
    ui.set_clip_rect(l.rect);
    let (from, rows) = (reach::from(ui), l.rows(&ed.p));
    let focused = ui.memory(|m| m.focused());
    let p = ed.p.clone();
    let all = || rows.iter().flat_map(|r| p.tracks[r.t].clips.iter().map(move |c| (r, c)));
    let has = all().find(|(_, c)| focused == Some(spot(c.id)));
    let head = ed.head();
    let near = |c: &Clip| (c.start - head).max(head - c.end()).max(0);
    let chosen = all().filter(|(_, c)| ed.sel.contains(&c.id)).min_by_key(|(_, c)| near(c));
    let main = p.of_kind(TrackKind::Video).first().copied();
    // whoever comes here arrives at what is selected, or at what the player shows
    let Some(at) = has.or(chosen).or_else(|| all().min_by_key(|(r, c)| (near(c), Some(r.t) != main))) else { return };
    let mut now = at;
    let r = put(ed, l, ui, at);
    if r.has_focus() {
        let d = reach::arrows_only(ui, &r);
        let step = |n: f32| n.signum() as i64;
        if d.y != 0.0 {
            now = other_track(&p, &rows, at, step(d.y)).unwrap_or(at);
        } else if d.x != 0.0 {
            let clips = &p.tracks[at.0.t].clips;
            let i = clips.iter().position(|c| c.id == at.1.id).unwrap_or(0) as i64 + d.x as i64;
            now = (at.0, &clips[i.clamp(0, clips.len() as i64 - 1) as usize]);
        }
        let moved = now.1.id != at.1.id;
        if moved {
            put(ed, l, ui, now);
            ui.memory_mut(|m| m.request_focus(spot(now.1.id)));
        }
        if moved || r.gained_focus() {
            in_view(ed, l, now.1);
            super::bring(ui.ctx(), now.1.id);
        }
        let pressed = |e: &Event| match e {
            Event::Key { key: Key::Enter, pressed: true, modifiers, .. } => Some(modifiers.shift),
            _ => None,
        };
        let enter = ui.input(|i| i.events.iter().find_map(pressed));
        let (enter, more) = (enter.is_some(), enter == Some(true));
        if enter && more {
            v.picking = true;
            let ids = p.with_groups(&[now.1.id].into());
            if ed.sel.contains(&now.1.id) { ed.sel.retain(|id| !ids.contains(id)) } else { ed.sel.extend(ids) }
        } else if enter || moved && !v.picking {
            choose(ed, v, now.1);
            if enter {
                ed.seek(now.1.start);
            }
        }
    } else {
        v.picking = false;
    }
    if reach::read_out(ui.ctx()) {
        for c in all().filter(|c| c.1.id != at.1.id && c.1.id != now.1.id && place(l, *c).intersects(l.rect)) {
            put(ed, l, ui, c);
        }
    }
    let asked = |c: &Clip| ui.input(|i| i.has_accesskit_action_request(spot(c.id), egui::accesskit::Action::Click));
    if let Some((_, c)) = all().find(|(_, c)| asked(c)) {
        choose(ed, v, c);
    }
    let first = Some(spot(now.1.id));
    reach::together(ui, from, first);
    first.into_iter().for_each(|id| reach::heart(ui.ctx(), id));
}

/// The playhead as something that has the keyboard: arrows move it, and Enter opens the marker it stands on.
pub(super) fn playhead(ed: &mut Editor, v: &mut View, l: &Lanes, ui: &egui::Ui, ruler: Rect) {
    let head = ed.head();
    let r = ui.interact(super::tag(ruler, l.x(head)), egui::Id::unique("playhead"), Sense::focusable_noninteractive());
    r.widget_info(|| WidgetInfo::slider(true, ed.p.fps.secs(head), t!("Playhead")));
    let by = reach::arrows(ui, &r, true, false).x as i64;
    if by != 0 {
        ed.seek(head + by);
    }
    let marker = ed.p.markers.iter().position(|m| m.t == head);
    if let Some(i) = marker.filter(|_| r.has_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
        v.marker = Some((Mark::Line(i), pos2(l.x(head), ruler.bottom()), true));
    }
}

fn choose(ed: &mut Editor, v: &mut View, c: &Clip) {
    v.picking = false;
    ed.sel = ed.p.with_groups(&[c.id].into());
    ed.clicked = true;
}

/// the clip that lies closest in time on the next track with any, `way` is down the screen
fn other_track<'a>(p: &'a Project, rows: &'a [Row], (row, c): (&Row, &Clip), way: i64) -> Option<(&'a Row, &'a Clip)> {
    let mut i = rows.iter().position(|r| r.t == row.t)? as i64;
    loop {
        i += way;
        let r = rows.get(usize::try_from(i).ok()?)?;
        let far = |o: &&Clip| ((o.start - c.start).max(c.start + 1 - o.end()).max(0), (o.start - c.start).abs());
        if let Some(o) = p.tracks[r.t].clips.iter().min_by_key(far) {
            return Some((r, o));
        }
    }
}

fn place(l: &Lanes, (r, c): (&Row, &Clip)) -> Rect {
    let (a, b) = (l.x(c.start), l.x(c.end()));
    // zoomed far out a clip is thinner than a line
    Rect::from_x_y_ranges(a..=b.max(a + 12.0), r.top..=r.bottom - 1.0)
}

fn put(ed: &Editor, l: &Lanes, ui: &egui::Ui, at: (&Row, &Clip)) -> egui::Response {
    let (rect, c, fps) = (place(l, at), at.1, ed.p.fps);
    let r = ui.interact(rect, spot(c.id), Sense::focusable_noninteractive());
    r.widget_info(|| {
        let track = crate::lang::given(&ed.p.tracks[at.0.t].name);
        let (name, kind) = (clips::label(ed, c, false), crate::ui::inspector::kind(&ed.p, c).2);
        let (from, long) = (clock(fps.secs(c.start)), length(fps.secs(c.len)));
        let text = tf!("{name}, {kind}, {track}, starts at {from}, {long} long");
        WidgetInfo::selected(Role::ListBoxOption, true, ed.sel.contains(&c.id), text)
    });
    ui.ctx().accesskit_node_builder(r.id, |n| n.add_action(egui::accesskit::Action::Click));
    r
}

/// Scrolls sideways when the clip begins or ends out of sight.
fn in_view(ed: &mut Editor, l: &Lanes, c: &Clip) {
    let wide = (l.rect.width() / l.scale) as f64;
    let (a, b) = (c.start as f64, c.end() as f64);
    if a < ed.scroll || b > ed.scroll + wide && a > ed.scroll + wide * 0.1 {
        ed.scroll = (a - wide * 0.1).max(0.0);
    }
}

/// What the head of a track says, and its menu with Enter.
pub(super) fn head(p: &Project, t: usize, r: &egui::Response) {
    r.widget_info(|| {
        let (track, n) = (&p.tracks[t], p.tracks[t].clips.len());
        let name = crate::lang::given(&track.name);
        WidgetInfo::labeled(Role::Button, true, if n == 1 { tf!("{name}, 1 clip") } else { tf!("{name}, {n} clips") })
    });
    if crate::ui::widgets::by_key(r) {
        reach::right_click(&r.ctx, pos2(r.rect.left() + 8.0, r.rect.center().y.clamp(r.interact_rect.top(), r.interact_rect.bottom())));
    }
    if r.has_focus() {
        r.ctx.layer_painter(r.layer_id).hline(r.rect.x_range(), r.rect.bottom() - 1.0, egui::Stroke::new(1.0, theme::DIM));
    }
}
