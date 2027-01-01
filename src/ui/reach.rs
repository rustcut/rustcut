//! The window without a mouse. Tab goes to the next thing, arrows move among what belongs together, a key goes to the next part of the
//! window, Enter does it and Escape goes back. A line shows what has the keyboard, but only to people who go through the window with it.
use crate::ui::widgets::{icons, readout};
use crate::ui::{Editor, keys, theme};
use eframe::egui::accesskit::{Action as Ask, ActionRequest, TreeId};
use eframe::egui::{
    Context, Event, FocusDirection, Id, Key, LayerId, Modifiers, Order, Plugin, PointerButton, Pos2, RawInput, Rect, Response, Stroke,
    StrokeKind, Ui, Vec2, ViewportId, WidgetRect, pos2, vec2,
};

/// things that are one stop for Tab, or one part of the window
#[derive(Clone, Default, Debug)]
struct Lot {
    ids: Vec<Id>,
    /// where one gets to first, None: where one was last
    first: Option<Id>,
}

#[derive(Clone, Copy)]
struct Spot {
    id: Id,
    rect: Rect,
    layer: LayerId,
    /// it was a field that takes letters
    typing: bool,
}

/// what something does with the arrows while it has the keyboard, and whether those with Shift are for it too
#[derive(Clone, Copy)]
struct Own {
    id: Id,
    sideways: bool,
    up: bool,
    shift: bool,
}

#[derive(Default)]
pub struct Reach {
    /// somebody goes through the window with keys
    on: bool,
    last: Option<Spot>,
    /// what had the keyboard before, the newest at the end
    been: Vec<Id>,
    /// where the mouse was pressed after that, Tab goes on from there
    pressed: Option<Pos2>,
    /// of the picture that is being drawn
    sets: Vec<Lot>,
    parts: Vec<Lot>,
    /// of the one before
    sets_seen: Vec<Lot>,
    parts_seen: Vec<Lot>,
    /// what takes arrows itself, in the picture that is being drawn and in the one before
    own: Option<Own>,
    own_seen: Option<Own>,
    /// something that uses Tab for itself was drawn in this pass
    tab: Option<u64>,
    /// the name of what has the keyboard and shows only a sign
    name: Option<(Id, String)>,
    /// names of rows, for what stands in them
    called: Vec<(LayerId, Rect, String)>,
    /// something was pulled with arrows, when: that is one step for undo, like a drag
    pulled: Option<f64>,
    /// has to come into view
    bring: Option<Id>,
    /// a list is being scrolled to what lies in this direction: from where, and how often nothing has moved
    further: Option<(Dir, Rect, u8)>,
    /// windows, menus and dialogs of the last picture, None as long as nobody goes through the window
    open: Option<Vec<LayerId>>,
    /// what the mouse or a screen reader would do, one for each picture
    clicks: Vec<Event>,
}

impl Plugin for Reach {
    fn debug_name(&self) -> &'static str {
        "reach"
    }
    fn input_hook(&mut self, ctx: &Context, raw: &mut RawInput) {
        if raw.viewport_id == ViewportId::ROOT && !self.clicks.is_empty() {
            raw.events.push(self.clicks.remove(0));
            ctx.request_repaint();
        }
    }
}

fn with<R>(ctx: &Context, f: impl FnOnce(&mut Reach) -> R) -> R {
    f(&mut ctx.plugin_or_default::<Reach>().lock())
}

/// Where the things begin that are drawn from now on, for `together` and `part`.
pub fn from(ui: &Ui) -> usize {
    let layer = ui.layer_id();
    ui.ctx().viewport(|v| v.this_pass.widgets.layers().find(|l| *l.0 == layer).map_or(0, |l| l.1.len()))
}

fn since(ui: &Ui, from: usize) -> Vec<Id> {
    let layer = ui.layer_id();
    ui.ctx().viewport(|v| {
        let all = v.this_pass.widgets.layers().find(|l| *l.0 == layer).map_or(&[][..], |l| l.1);
        all.get(from..).unwrap_or_default().iter().filter(|w| w.sense.is_focusable()).map(|w| w.id).collect()
    })
}

/// All that was drawn since `from` is one stop for Tab, and arrows move inside. `first` is where one arrives, the open tab for example.
pub fn together(ui: &Ui, from: usize, first: Option<Id>) {
    if ui.ctx().viewport_id() == ViewportId::ROOT {
        let ids = since(ui, from);
        with(ui.ctx(), |r| r.sets.push(Lot { ids, first }));
    }
}

/// All that was drawn since `from` is a part of the window one gets to with a key. True when it has the keyboard.
pub fn part(ui: &Ui, from: usize) -> bool {
    if ui.ctx().viewport_id() != ViewportId::ROOT {
        return false;
    }
    let ids = since(ui, from);
    with(ui.ctx(), |r| {
        let has = r.on && r.last.is_some_and(|l| ids.contains(&l.id));
        r.parts.push(Lot { ids, first: None });
        has
    })
}

/// Who comes to this part of the window, or to a window that opens, arrives at this.
pub fn heart(ctx: &Context, id: Id) {
    with(ctx, |r| r.parts.push(Lot { ids: vec![], first: Some(id) }));
}
/// the same for the first thing that was drawn since `from`
pub fn heart_since(ui: &Ui, from: usize) {
    since(ui, from).first().into_iter().for_each(|id| heart(ui.ctx(), *id));
}

/// Does somebody go through the window with the keyboard?
pub fn on(ctx: &Context) -> bool {
    with(ctx, |r| r.on)
}

/// Is somebody there who has things read out? Then what nobody looks at needs a name too.
pub fn read_out(ctx: &Context) -> bool {
    ctx.viewport(|v| v.this_pass.accesskit_state.is_some())
}

/// What stands in `place` belongs to this name and has none of its own: the slider, number or switch in a row.
pub fn called(ui: &Ui, place: Rect, name: &str) {
    if read_out(ui.ctx()) {
        let at = (ui.layer_id(), place, name.to_string());
        with(ui.ctx(), |r| r.called.push(at));
    }
}

/// The name of this, where the words that come up under the mouse are none.
pub fn named(r: &Response, name: &str) {
    r.ctx.accesskit_node_builder(r.id, |n| n.set_label(name));
}

/// A screen reader says this by itself when it comes up, at once when it is bad news.
pub fn spoken(r: &Response, bad: bool) {
    use eframe::egui::accesskit::Live;
    r.ctx.accesskit_node_builder(r.id, |n| n.set_live(if bad { Live::Assertive } else { Live::Polite }));
}

/// It shows only a sign, so its name stands beside it while the keyboard is on it.
pub fn says(r: &Response, name: &str) {
    if r.has_focus() {
        with(&r.ctx, |k| k.name = Some((r.id, name.into())));
    }
}

/// This is drawn now and has its own use for Tab.
pub fn keep_tab(ctx: &Context) {
    let now = ctx.cumulative_pass_nr();
    with(ctx, |r| r.tab = Some(now));
}

/// The arrows mean something to this while it has the keyboard, and do not lead away from it.
pub fn keep_arrows(r: &Response, sideways: bool, up: bool, shift: bool) {
    if r.has_focus() {
        with(&r.ctx, |k| k.own = Some(Own { id: r.id, sideways, up, shift }));
    }
}

/// How often the arrows were pressed for something one pulls with the mouse: to the right and down, ten for one with Shift.
/// A screen reader can ask for more and less, that counts as right and left.
pub fn arrows(ui: &Ui, r: &Response, sideways: bool, up: bool) -> Vec2 {
    let asked = |a| ui.input(|i| i.num_accesskit_action_requests(r.id, a)) as f32;
    let more = asked(Ask::Increment) - asked(Ask::Decrement);
    ui.ctx().accesskit_node_builder(r.id, |n| [Ask::Increment, Ask::Decrement].map(|a| n.add_action(a)));
    let asked = if sideways { vec2(more, 0.0) } else { vec2(0.0, -more) };
    if !r.has_focus() {
        return asked;
    }
    keep_arrows(r, sideways, up, true);
    let out = asked + take_arrows(ui, sideways, up, true);
    if out != Vec2::ZERO {
        let now = ui.input(|i| i.time);
        with(ui.ctx(), |k| k.pulled = Some(now));
    }
    out
}

/// Is something being pulled with arrows? Ends by itself a moment after the last stroke.
pub fn pulling(ctx: &Context) -> bool {
    const PAUSE: f64 = 0.9;
    let now = ctx.input(|i| i.time);
    let left = with(ctx, |r| r.pulled.map(|t| t + PAUSE - now)).filter(|l| *l > 0.0);
    match left {
        Some(l) => ctx.request_repaint_after_secs(l as f32),
        None => with(ctx, |r| r.pulled = None),
    }
    left.is_some()
}
/// Another command comes, so what was pulled is done. True when something was.
pub fn let_go(ctx: &Context) -> bool {
    with(ctx, |r| r.pulled.take()).is_some()
}

/// the same when those with Shift stay shortcuts
pub fn arrows_only(ui: &Ui, r: &Response) -> Vec2 {
    keep_arrows(r, true, true, false);
    take_arrows(ui, true, true, false)
}

fn take_arrows(ui: &Ui, sideways: bool, up: bool, shift: bool) -> Vec2 {
    let mut out = Vec2::ZERO;
    ui.input_mut(|i| {
        i.events.retain(|e| {
            let Event::Key { key, pressed: true, modifiers: m, .. } = e else { return true };
            let own = !m.command && !m.ctrl && !m.alt && (shift || !m.shift);
            let Some(dir) = Dir::of(*key).filter(|d| own && if d.sideways() { sideways } else { up }) else { return true };
            out += dir.way() * if m.shift { 10.0 } else { 1.0 };
            false
        })
    });
    out
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Dir {
    Left,
    Right,
    Up,
    Down,
}

impl Dir {
    fn of(key: Key) -> Option<Dir> {
        Some(match key {
            Key::ArrowLeft => Dir::Left,
            Key::ArrowRight => Dir::Right,
            Key::ArrowUp => Dir::Up,
            Key::ArrowDown => Dir::Down,
            _ => return None,
        })
    }
    fn sideways(self) -> bool {
        matches!(self, Dir::Left | Dir::Right)
    }
    fn way(self) -> Vec2 {
        match self {
            Dir::Left => vec2(-1.0, 0.0),
            Dir::Right => vec2(1.0, 0.0),
            Dir::Up => vec2(0.0, -1.0),
            Dir::Down => vec2(0.0, 1.0),
        }
    }
}

/// The closest of `all` in this direction. Sideways only what stands in the same row.
fn beside(all: &[Rect], of: Rect, dir: Dir) -> Option<usize> {
    let way = dir.way();
    let far = |r: &Rect| {
        let d = r.center() - of.center();
        let along = d.dot(way);
        let (a, b) = if dir.sideways() { (r.y_range(), of.y_range()) } else { (r.x_range(), of.x_range()) };
        let apart = (a.min - b.max).max(b.min - a.max);
        // what it only touches stands in another row
        if along < 1.0 || dir.sideways() && apart > -2.0 {
            return None;
        }
        let size = if dir.sideways() { r.width() + of.width() } else { r.height() + of.height() };
        let gap = (along - size / 2.0).max(0.0);
        // beside each other counts a little too, or a wide row would have no order
        let side = if dir.sideways() { 0.0 } else { (a.center() - b.center()).abs() };
        Some(gap + apart.max(0.0) * 2.0 + side * 0.05 + along * 0.01)
    };
    let all = all.iter().enumerate().filter_map(|(i, r)| Some((i, far(r)?)));
    all.min_by(|a, b| a.1.total_cmp(&b.1)).map(|a| a.0)
}

/// Lines between panels, bars for scrolling and the ground tabs lie on: egui lets the keyboard go there, people have no use for it.
pub fn only_frame(w: &WidgetRect, all: &[WidgetRect]) -> bool {
    let others = || all.iter().filter(|o| o.id != w.id && o.sense.is_focusable());
    let holds = |o: &WidgetRect| w.rect.contains_rect(o.rect);
    let thin = w.rect.width().min(w.rect.height()) < 11.0;
    // the ground of a menu or a dialog, and what lies behind that
    let over = w.layer_id.order != Order::Background && w.rect.height() > 32.0;
    let ground =
        w.id == w.layer_id.id || over && (others().filter(|o| holds(o)).count() > 2 || others().count() > 0 && others().all(holds));
    // all of a list, to scroll it by dragging
    let list = w.sense.senses_drag() && !w.sense.senses_click() && others().any(holds);
    thin || ground || list || w.rect.height() < 32.0 && w.rect.width() > 60.0 && others().any(holds)
}

/// Where a row is laid out from its right end, Tab still goes from left to right.
fn in_reading_order(all: &mut [WidgetRect]) {
    let goes_left = |w: &[WidgetRect]| {
        let (a, b) = (w[0].rect, w[1].rect);
        b.right() <= a.left() + 1.0 && a.y_range().contains(b.center().y)
    };
    let mut i = 0;
    while i < all.len() {
        let more = all[i..].windows(2).take_while(|w| goes_left(w)).count();
        all[i..=i + more].reverse();
        i += more + 1;
    }
}

/// what can have the keyboard in one layer, in the order it is read
fn stops(ctx: &Context, layer: LayerId) -> Vec<WidgetRect> {
    ctx.viewport(|v| {
        let all = v.prev_pass.widgets.layers().find(|l| *l.0 == layer).map_or(&[][..], |l| l.1);
        let can = |w: &&WidgetRect| w.enabled && w.sense.is_focusable() && w.rect.is_positive() && !only_frame(w, all);
        let mut out: Vec<WidgetRect> = all.iter().filter(can).copied().collect();
        in_reading_order(&mut out);
        out
    })
}

/// windows, menus and dialogs with something in them, the one on top at the end
fn open(ctx: &Context) -> Vec<LayerId> {
    let shown = |l: &LayerId| matches!(l.order, Order::Middle | Order::Foreground);
    let all: Vec<LayerId> = ctx.memory(|m| m.layer_ids().filter(|l| shown(l) && m.areas().visible_last_frame(l)).collect());
    all.into_iter().filter(|l| !stops(ctx, *l).is_empty()).collect()
}

impl Reach {
    /// where Tab gets to: one for each thing, and one for all that belong together
    fn stations(&self, all: &[WidgetRect]) -> Vec<Id> {
        let mut out: Vec<Id> = vec![];
        for w in all {
            let id = self.set(w.id).map_or(Some(w.id), |s| self.arrive(s, all)).unwrap_or(w.id);
            if !out.contains(&id) {
                out.push(id);
            }
        }
        out
    }
    fn set(&self, id: Id) -> Option<&Lot> {
        self.sets_seen.iter().find(|s| s.ids.contains(&id))
    }
    fn arrive(&self, lot: &Lot, all: &[WidgetRect]) -> Option<Id> {
        let there = |id: &Id| all.iter().any(|w| w.id == *id);
        let been = || self.been.iter().rev().find(|id| lot.ids.contains(id) && there(id)).copied();
        lot.first.filter(there).or_else(been).or_else(|| lot.ids.iter().copied().find(there))
    }
    fn hearts(&self, all: &[WidgetRect]) -> Option<Id> {
        let hearts = self.parts_seen.iter().filter(|p| p.ids.is_empty()).filter_map(|p| p.first);
        let id = hearts.into_iter().find(|id| all.iter().any(|w| w.id == *id))?;
        self.set(id).and_then(|s| self.arrive(s, all)).or(Some(id))
    }
    /// the stop after this one, or before it
    fn next(&self, all: &[WidgetRect], from: Id, back: bool) -> Option<Id> {
        let stops = self.stations(all);
        let same = |id: &Id| *id == from || self.set(from).is_some_and(|s| s.ids.contains(id));
        let Some(i) = stops.iter().position(same) else { return stops.first().copied() };
        Some(stops[if back { i + stops.len() - 1 } else { i + 1 } % stops.len()])
    }
    fn toward(&self, all: &[WidgetRect], from: &WidgetRect, dir: Dir) -> Option<Id> {
        let pick = |lot: &Lot| {
            let some: Vec<&WidgetRect> = all.iter().filter(|w| lot.ids.contains(&w.id) && w.id != from.id).collect();
            beside(&some.iter().map(|w| w.rect).collect::<Vec<_>>(), from.rect, dir).map(|i| some[i].id)
        };
        let set = self.set(from.id);
        set.and_then(pick).or_else(|| {
            // at the end of a row it goes on in the next one
            let ids: Vec<Id> = all.iter().map(|w| w.id).filter(|id| set.is_some_and(|s| s.ids.contains(id))).collect();
            let i = ids.iter().position(|id| *id == from.id)?;
            match dir {
                Dir::Right => ids.get(i + 1).copied(),
                Dir::Left => Some(ids[i.checked_sub(1)?]),
                _ => None,
            }
        })
    }
    /// out of what belongs together, but not out of the panel
    fn out(&self, all: &[WidgetRect], from: &WidgetRect, dir: Dir) -> Option<Id> {
        let lot = self.parts_seen.iter().find(|p| p.ids.contains(&from.id));
        let own = self.set(from.id);
        let can =
            |w: &&WidgetRect| w.id != from.id && lot.is_none_or(|l| l.ids.contains(&w.id)) && own.is_none_or(|s| !s.ids.contains(&w.id));
        let some: Vec<&WidgetRect> = all.iter().filter(can).collect();
        beside(&some.iter().map(|w| w.rect).collect::<Vec<_>>(), from.rect, dir).map(|i| some[i].id)
    }
}

fn go(ctx: &Context, r: &mut Reach, to: Option<Id>) {
    let Some(id) = to else { return };
    (r.on, r.pressed) = (true, None);
    r.bring = Some(id);
    r.further = None;
    ctx.memory_mut(|m| m.request_focus(id));
    ctx.request_repaint();
}

/// Tells of a key whether it is no shortcut now, because it means what has the keyboard, or the menu that is open.
pub fn holds(ctx: &Context) -> impl Fn(&str) -> bool + use<> {
    let menu = eframe::egui::Popup::is_any_open(ctx);
    let focused = ctx.memory(|m| m.focused()).filter(|_| on(ctx));
    // over the main window a button is pressed with the space bar as everywhere else, there it plays
    let above = |f| ctx.viewport(|v| v.prev_pass.widgets.order(f)).is_some_and(|o| o.0.order != Order::Background);
    let above = focused.is_some_and(above);
    let shift = focused.is_some_and(|f| with(ctx, |r| r.own_seen.is_some_and(|o| o.id == f && o.shift)));
    move |name| match name {
        "Left" | "Right" | "Up" | "Down" | "Enter" => menu || focused.is_some(),
        "Shift+Left" | "Shift+Right" | "Shift+Up" | "Shift+Down" => shift,
        "Space" => above,
        _ => false,
    }
}

/// At the start of every picture, before the shortcuts.
pub fn keys(ed: &Editor, ctx: &Context) {
    with(ctx, |r| {
        (r.sets_seen, r.parts_seen) = (std::mem::take(&mut r.sets), std::mem::take(&mut r.parts));
        r.name = None;
    });
    let plain = |e: &Event, key: Key| matches!(e, Event::Key { key: k, pressed: true, modifiers, .. } if *k == key && !modifiers.any());
    let (pressed, asked, escape, down, tab) = ctx.input(|i| {
        let asked = |e: &Event| matches!(e, Event::AccessKitActionRequest(a) if a.action == Ask::Focus);
        let pressed = i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten();
        (pressed, i.events.iter().any(asked), i.events.iter().any(|e| plain(e, Key::Escape)), i.pointer.any_down(), i.key_pressed(Key::Tab))
    });
    with(ctx, |r| r.own_seen = r.own.take());
    if keys::RECORDING.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let typing = ctx.text_edit_focused();
    let focused = ctx.memory(|m| m.focused());
    let handle = ctx.plugin_or_default::<Reach>();
    let r = &mut *handle.lock();
    if pressed.is_some() && r.clicks.is_empty() {
        (r.on, r.pressed, r.further) = (false, pressed, None);
    }
    r.on |= asked;
    if !r.on && !tab {
        r.open = None;
        return;
    }
    let open = open(ctx);
    let front = open.last().copied();
    let new = front.filter(|f| r.open.as_ref().is_some_and(|o| !o.contains(f)));
    r.open = Some(open);
    // what Tab, arrows and F6 move in: the window that is used, and always the menu or dialog on top
    let ground = LayerId::background();
    let used = focused.and_then(|f| ctx.viewport(|v| v.prev_pass.widgets.order(f))).map(|o| o.0);
    let modal = front.filter(|f| f.order == Order::Foreground);
    let gone = r.last.is_some_and(|l| stops(ctx, l.layer).is_empty());
    let last = r.last.filter(|_| r.on && !gone).map(|l| l.layer);
    let under = r.pressed.and_then(|p| ctx.layer_id_at(p)).filter(|l| !stops(ctx, *l).is_empty());
    let layer = modal.or(used).or(last).or(under).or(front).unwrap_or(ground);
    let all = stops(ctx, layer);

    if r.on && focused.is_none() && escape && !down {
        let open = front.is_some() || ed.strokes.is_some();
        if !open && r.last.is_some_and(|l| !l.typing) {
            // the first Escape only leaves the thing, what is selected stays so
            ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        }
        r.on = open;
    } else if r.on && focused.is_none() {
        let typed = r.last.is_some_and(|l| l.typing) && !gone;
        let there = |id: &Id| all.iter().any(|w| w.id == *id);
        let near = |l: Spot| all.iter().min_by(|a, b| far(a.rect, l.rect).total_cmp(&far(b.rect, l.rect))).map(|w| w.id);
        let to = r.last.filter(|l| l.layer == layer && there(&l.id)).map(|l| l.id);
        let to = to.or_else(|| r.been.iter().rev().find(|id| there(id)).copied()).or_else(|| r.last.and_then(near));
        if typed { r.on = false } else { go(ctx, r, to) }
    } else if let Some(f) = new.filter(|f| r.on && used.is_none_or(|u| u != *f && u.order != Order::Foreground)) {
        // a menu inside of a menu is entered with the arrow to the right, egui does that
        let all = stops(ctx, f);
        let to = r.hearts(&all).or_else(|| r.stations(&all).first().copied());
        go(ctx, r, to);
    }

    let bind = |name: &str| !keys::meant(&ed.settings, &ed.in_use(), name).0.is_empty();
    let held = r.tab.is_some_and(|t| t + 1 >= ctx.cumulative_pass_nr());
    if !held && !bind("Tab") {
        let (back, on) = ctx.input_mut(|i| {
            // the one with Shift first, or the other takes both
            (i.count_and_consume_key(Modifiers::SHIFT, Key::Tab), i.count_and_consume_key(Modifiers::NONE, Key::Tab))
        });
        if back + on > 0 {
            ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
            let there = |id: &Id| all.iter().any(|w| w.id == *id);
            let last = r.last.filter(|l| r.pressed.is_none() && there(&l.id));
            let to = match (focused.filter(there), last, r.pressed.take()) {
                (Some(f), ..) => r.next(&all, f, back > 0),
                (_, Some(l), _) if l.typing => r.next(&all, l.id, back > 0),
                (_, Some(l), _) => Some(l.id),
                (_, _, Some(p)) => {
                    let near = |w: &&WidgetRect| w.interact_rect.is_positive();
                    let to = all.iter().filter(near).min_by(|a, b| {
                        let d = |w: &WidgetRect| w.interact_rect.distance_sq_to_pos(p);
                        d(a).total_cmp(&d(b))
                    });
                    to.map(|w| w.id)
                }
                _ => r.stations(&all).first().copied(),
            };
            go(ctx, r, to);
        }
    }

    let Some(now) = focused.filter(|_| r.on && !typing).and_then(|f| all.iter().find(|w| w.id == f).copied()) else { return };
    let menu = eframe::egui::Popup::is_any_open(ctx);
    let (sideways, up) = r.own_seen.filter(|o| o.id == now.id).map_or((false, false), |o| (o.sideways, o.up));
    if !menu {
        ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
        let mut dirs = vec![];
        ctx.input_mut(|i| {
            i.events.retain(|e| {
                let Event::Key { key, pressed: true, modifiers, .. } = e else { return true };
                let dir = Dir::of(*key).filter(|d| !modifiers.any() && if d.sideways() { !sideways } else { !up });
                dirs.extend(dir);
                dir.is_none()
            })
        });
        for dir in dirs {
            match r.toward(&all, &now, dir) {
                Some(to) => go(ctx, r, Some(to)),
                // a long list only has what is in view
                None => r.further = Some((dir, now.rect, 0)),
            }
        }
        further(ctx, r, &all, &now);
    }
    let menu_key = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Menu) || i.consume_key(Modifiers::SHIFT, Key::F10));
    if menu_key && now.interact_rect.is_positive() {
        r.click(now.interact_rect.center(), PointerButton::Secondary);
        ctx.request_repaint();
    }
}

fn far(a: Rect, b: Rect) -> f32 {
    a.center().distance_sq(b.center())
}

/// Nothing lies there yet. Scrolls until something does, and when the list has come to its end, goes on beside it.
fn further(ctx: &Context, r: &mut Reach, all: &[WidgetRect], now: &WidgetRect) {
    let Some((dir, was, still)) = r.further.take() else { return };
    if let Some(to) = r.toward(all, now, dir) {
        return go(ctx, r, Some(to));
    }
    let moved = was.min.distance(now.rect.min) > 0.5;
    if still > 3 || dir.sideways() {
        let to = r.out(all, now, dir);
        return go(ctx, r, to);
    }
    if still == 0 || moved {
        ask(ctx, now.id, if dir == Dir::Down { Ask::ScrollDown } else { Ask::ScrollUp });
    }
    r.further = Some((dir, now.rect, if moved { 1 } else { still + 1 }));
    ctx.request_repaint();
}

fn ask(ctx: &Context, id: Id, action: Ask) {
    ctx.input_mut(|i| i.events.push(asking(id, action)));
}
fn asking(id: Id, action: Ask) -> Event {
    Event::AccessKitActionRequest(ActionRequest { action, target_tree: TreeId::ROOT, target_node: id.accesskit_id(), data: None })
}

impl Reach {
    fn click(&mut self, pos: Pos2, button: PointerButton) {
        let press = |pressed| Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE };
        self.clicks = vec![Event::PointerMoved(pos), press(true), press(false)];
    }
}

/// What the right mouse button does there, its menu for example.
pub fn right_click(ctx: &Context, pos: Pos2) {
    with(ctx, |r| r.click(pos, PointerButton::Secondary));
    ctx.request_repaint();
}

/// The next part of the window gets the keyboard: the bar, a panel, or a window over them.
pub fn go_to_part(ctx: &Context, back: bool) {
    let focused = ctx.memory(|m| m.focused());
    let handle = ctx.plugin_or_default::<Reach>();
    let r = &mut *handle.lock();
    let ground = stops(ctx, LayerId::background());
    let mut all: Vec<(Lot, Vec<WidgetRect>)> =
        r.parts_seen.iter().filter(|p| !p.ids.is_empty()).map(|p| (p.clone(), ground.clone())).collect();
    if let Some(f) = open(ctx).pop() {
        let inside = stops(ctx, f);
        all.push((Lot { ids: inside.iter().map(|w| w.id).collect(), first: None }, inside));
    }
    let place = |id: Id| all.iter().position(|p| p.0.ids.contains(&id));
    let pressed = r.pressed.and_then(|p| {
        let on = ground.iter().filter(|w| w.interact_rect.is_positive());
        on.min_by(|a, b| a.interact_rect.distance_sq_to_pos(p).total_cmp(&b.interact_rect.distance_sq_to_pos(p))).map(|w| w.id)
    });
    let at = focused.or(pressed).or(r.last.map(|l| l.id)).and_then(place);
    let count = all.len();
    for n in 1..=count {
        let i = match at {
            Some(a) if back => (a + count * 2 - n) % count,
            Some(a) => (a + n) % count,
            None if back => count - n,
            None => n - 1,
        };
        let (lot, stops) = &all[i];
        let there = |id: &&Id| stops.iter().any(|w| w.id == **id);
        let been = r.been.iter().rev().filter(there).find(|id| lot.ids.contains(id));
        let inside: Vec<WidgetRect> = stops.iter().filter(|w| lot.ids.contains(&w.id)).copied().collect();
        let first = || r.stations(stops).into_iter().find(|id| lot.ids.contains(id));
        if let Some(to) = been.copied().or_else(|| r.hearts(&inside)).or_else(first) {
            return go(ctx, r, Some(to));
        }
    }
}

/// At the end of every picture: the line around what has the keyboard.
pub fn show(ctx: &Context) {
    let typing = ctx.text_edit_focused();
    let focused = ctx.memory(|m| m.focused());
    let now = focused.and_then(|f| ctx.viewport(|v| v.this_pass.widgets.get(f).copied()));
    let handle = ctx.plugin_or_default::<Reach>();
    let r = &mut *handle.lock();
    for_readers(ctx, std::mem::take(&mut r.called));
    let Some(w) = now else { return };
    if r.last.is_none_or(|l| l.id != w.id) {
        r.been.retain(|id| *id != w.id);
        r.been.push(w.id);
        if r.been.len() > 64 {
            r.been.remove(0);
        }
    }
    r.last = Some(Spot { id: w.id, rect: w.rect, layer: w.layer_id, typing });
    if !r.on || !ctx.input(|i| i.focused) {
        return;
    }
    let all_of_it = w.interact_rect.height() > w.rect.height() - 1.0 && w.interact_rect.width() > w.rect.width().min(60.0) - 1.0;
    if r.bring.take_if(|id| *id == w.id).is_some() && !all_of_it {
        r.clicks.push(asking(w.id, Ask::ScrollIntoView));
        ctx.request_repaint();
    }
    if !w.interact_rect.is_positive() {
        return;
    }
    let paint = ctx.layer_painter(w.layer_id);
    let line = if all_of_it { w.rect.expand(1.0) } else { w.interact_rect };
    for stroke in [theme::edge(2.0), Stroke::new(2.0, theme::accent())] {
        paint.rect_stroke(line, theme::ROUND, stroke, StrokeKind::Middle);
    }
    if let Some((_, name)) = r.name.take_if(|n| n.0 == w.id && !icons::is(&n.1)) {
        let over = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("name of what has the keyboard")));
        readout(&over, pos2(line.left() - 14.0, line.bottom() + 34.0), ctx.content_rect().shrink(4.0), name);
    }
}

/// A screen reader does not stop at lines between panels, and hears the name of a row where the thing in it has none: what
/// `called` has said, or else the words that stand left of it.
fn for_readers(ctx: &Context, called: Vec<(LayerId, Rect, String)>) {
    if !read_out(ctx) {
        return;
    }
    let (mut frames, mut things, mut words) = (vec![], vec![], vec![]);
    ctx.viewport(|v| {
        for (_, all) in v.this_pass.widgets.layers() {
            for w in all.iter().filter(|w| w.visible) {
                match w.sense.is_focusable() {
                    true if only_frame(w, all) => frames.push(w.id),
                    true => things.push(*w),
                    false => words.push(*w),
                }
            }
        }
    });
    let says = |text: Option<&str>| text.is_some_and(|t| t.contains(|c: char| c.is_alphanumeric()));
    let node = |id: Id| ctx.has_accesskit_node(id);
    frames.into_iter().filter(|id| node(*id)).for_each(|id| _ = ctx.accesskit_node_builder(id, |n| n.set_hidden()));
    things.retain(|w| node(w.id) && ctx.accesskit_node_builder(w.id, |n| !says(n.label()) && n.labelled_by().is_empty()) == Some(true));
    if things.is_empty() {
        return;
    }
    let text = |w: &WidgetRect| {
        let text = node(w.id).then(|| ctx.accesskit_node_builder(w.id, |n| n.value().map(String::from))).flatten().flatten();
        text.filter(|t| says(Some(t)))
    };
    let words: Vec<(WidgetRect, String)> = words.into_iter().filter_map(|w| Some((w, text(&w)?))).collect();
    for w in things {
        let of = |c: &&(LayerId, Rect, String)| c.0 == w.layer_id && c.1.contains(w.rect.center());
        let beside = |l: &&(WidgetRect, String)| {
            let (at, of) = (w.rect.center().y, l.0.rect.y_range().expand(6.0));
            l.0.layer_id == w.layer_id && of.contains(at) && l.0.rect.center().x < w.rect.left()
        };
        let beside = || words.iter().filter(beside).max_by(|a, b| a.0.rect.right().total_cmp(&b.0.rect.right())).map(|l| &l.1);
        let name = called.iter().rev().find(of).map(|c| &c.2).or_else(beside);
        ctx.accesskit_node_builder(w.id, |n| {
            // what a field asks for, and in the end what it shows
            let own = [n.placeholder(), name.map(|n| n.as_str()), n.value()].into_iter().flatten().find(|t| says(Some(t)));
            if let Some(name) = own.map(String::from) {
                n.set_label(name);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_go_to_what_lies_there() {
        let card = |x: f32, y: f32| Rect::from_min_size(pos2(x * 110.0, y * 90.0), vec2(100.0, 80.0));
        // two rows of three, and a wide button below
        let mut all: Vec<Rect> = (0..6).map(|i| card((i % 3) as f32, (i / 3) as f32)).collect();
        all.push(Rect::from_min_size(pos2(0.0, 200.0), vec2(320.0, 24.0)));
        let go = |from: usize, dir| beside(&all, all[from], dir);
        assert_eq!([0, 1, 2, 3].map(|i| go(i, Dir::Right)), [Some(1), Some(2), None, Some(4)]);
        assert_eq!([0, 1, 2, 5].map(|i| go(i, Dir::Left)), [None, Some(0), Some(1), Some(4)]);
        assert_eq!([0, 2, 4, 6].map(|i| go(i, Dir::Down)), [Some(3), Some(5), Some(6), None]);
        assert_eq!([0, 5, 6].map(|i| go(i, Dir::Up)), [None, Some(2), Some(4)]);
    }

    #[test]
    fn a_row_that_is_laid_out_from_its_end_is_read_from_its_beginning() {
        let w = |x: f32, y: f32| {
            let rect = Rect::from_min_size(pos2(x, y), vec2(20.0, 20.0));
            let (layer_id, id) = (LayerId::background(), Id::unique((x as i32, y as i32)));
            let sense = eframe::egui::Sense::click();
            WidgetRect { id, parent_id: layer_id.id, layer_id, rect, interact_rect: rect, sense, enabled: true, visible: true }
        };
        // three buttons, two from the right end, and the next row
        let mut all = [w(0.0, 0.0), w(30.0, 0.0), w(60.0, 0.0), w(200.0, 0.0), w(170.0, 0.0), w(0.0, 30.0), w(30.0, 30.0)];
        in_reading_order(&mut all);
        assert_eq!(all.map(|w| w.rect.left()), [0.0, 30.0, 60.0, 170.0, 200.0, 0.0, 30.0]);
    }

    #[test]
    fn a_list_of_narrow_things_is_followed_line_by_line() {
        // a label with a switch far to the right, and the next line with a field on the left
        let rect = |x: f32, y: f32, w: f32| Rect::from_min_size(pos2(x, y), vec2(w, 24.0));
        let all = [rect(300.0, 0.0, 30.0), rect(10.0, 30.0, 60.0), rect(300.0, 60.0, 30.0)];
        assert_eq!(beside(&all, all[1], Dir::Up), Some(0));
        assert_eq!(beside(&all, all[1], Dir::Down), Some(2));
        assert_eq!(beside(&all, all[1], Dir::Right), None);
    }
}
