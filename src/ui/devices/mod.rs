//! Gamepads, MIDI controllers and jog wheels at the window: what their buttons, knobs and sticks do. `crate::devices` hears them,
//! bind.rs says what does what, turn.rs moves values, page.rs is the page in the settings.
pub mod bind;
mod page;
#[cfg(test)]
mod tests;
mod turn;

pub use bind::Bind;
pub use page::{SWITCH, page};

use crate::devices::{Device, Devices, Move, News};
use crate::model::{Id, Slot, ValueKind};
use crate::ui::inspector::Sel;
use crate::ui::settings::Section;
use crate::ui::{Action, Editor, keys, theme, widgets};
use bind::{Does, How, Learning, Value};
use eframe::egui::{self, Align2, Context, Rect, RichText, Sense, Stroke, Ui, vec2};
use std::collections::BTreeMap;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// a device and one of its controls
type Key = (u64, String);

/// So long after the last move a turn is over, and one step to undo.
const PAUSE: Duration = Duration::from_millis(700);
/// a button that is held, as the keyboard does it
const FIRST: Duration = Duration::from_millis(400);
const AGAIN: Duration = Duration::from_millis(60);
/// Steam gives a second gamepad to each one it knows, which says the same a moment later.
const TWIN: Duration = Duration::from_millis(40);

/// one that is connected
struct Seen {
    device: Device,
    /// what was moved on it last
    last: Option<(String, Move, Instant)>,
}

struct Stick {
    at: f32,
    /// It was in its middle since it came. One that is pushed already, or is worn, moves nothing.
    armed: bool,
    bind: Bind,
}

struct Turn {
    what: String,
    /// it changes the project, which waits with the step to undo until it is over
    edits: bool,
    until: Instant,
    shown: Option<Shown>,
}

/// what stands at the lower edge while something is turned
struct Shown {
    name: String,
    text: String,
    at: Option<f32>,
    /// where the fader stands that has not taken hold yet
    hand: Option<f32>,
}

#[derive(Default)]
pub struct State {
    source: Option<Devices>,
    /// what tests say that devices did
    #[cfg(test)]
    said: Vec<News>,
    front: bool,
    there: Vec<Seen>,
    /// buttons that are down and do it again, with when
    held: BTreeMap<Key, (Action, Instant)>,
    pressed: Option<(Key, Instant)>,
    sticks: BTreeMap<Key, Stick>,
    /// the place on the seven of a ring that it plays with now
    going: i32,
    /// parts of a frame the playhead still has to go
    part: f32,
    /// where each knob stood last
    stood: BTreeMap<Key, f32>,
    /// the value each knob holds, and where it has put it
    grips: BTreeMap<Key, (String, f32)>,
    turn: Option<Turn>,
    learning: Option<(Learning, u64)>,
    /// the value of the details for `Value::Chosen`, with the clip it was chosen on
    chosen: Option<(Slot, Id)>,
}

impl State {
    /// Somebody turns something in the project, and the step to undo is not finished.
    pub fn turning(&self) -> bool {
        self.turn.as_ref().is_some_and(|t| t.edits)
    }
    /// True when there is a change that has to become a step before anything else happens.
    pub fn end_turn(&mut self) -> bool {
        self.turn.take_if(|t| t.edits).is_some()
    }
    /// A project goes and another one comes.
    pub fn forget(&mut self) {
        (self.turn, self.chosen) = (None, None);
        self.grips.clear();
    }
    pub fn learns(&self) -> bool {
        self.learning.is_some()
    }
    /// The value of the details a knob turns from now on.
    pub fn choose(&mut self, sel: &Sel, s: Slot) {
        if !matches!(s.kind(), ValueKind::Number | ValueKind::Angle | ValueKind::Point | ValueKind::Switch | ValueKind::Choice(_)) {
            return;
        }
        if let Some(c) = sel.clips().next() {
            self.chosen = Some((s, c.id));
        }
    }
    /// Nothing is held or pushed any more.
    fn let_go(&mut self) {
        self.held.clear();
        self.sticks.clear();
        self.stood.clear();
        self.grips.clear();
        self.part = 0.0;
    }
}

/// A Mac starts its server for MIDI when it is asked for the first time. The window comes first.
const LATER: f64 = 1.0;

/// MIDI devices are only taken when something is set on one, or somebody is about to: other programs want them too.
fn wants_midi(ed: &Editor) -> bool {
    let open = ed.show_settings && ed.settings_view.shows(Section::Devices);
    ed.settings.devices && (open || ed.settings.controls.iter().any(|b| b.does.is_some() && b.is_midi()))
}

/// Once per picture, before the keys: what has come from the devices, and what goes on because something is held.
pub fn tick(ed: &mut Editor) {
    let early = ed.ctx.input(|i| i.time) < LATER;
    if early && ed.settings.devices {
        ed.ctx.request_repaint_after(Duration::from_secs_f64(LATER));
    }
    let on = ed.settings.devices && !early && !cfg!(test);
    if on != ed.devices.source.is_some() {
        stop(ed);
        ed.devices = State { chosen: ed.devices.chosen, ..Default::default() };
        let ctx = ed.ctx.clone();
        ed.devices.source = on.then(|| Devices::open(move || ctx.request_repaint()));
    }
    // a panel in a window of its own counts too
    let front = ed.ctx.input(|i| i.focused || i.raw.viewports.values().any(|v| v.focused == Some(true)));
    if std::mem::replace(&mut ed.devices.front, front) != front {
        if !front {
            stop(ed);
            ed.devices.let_go();
        }
    }
    let music = wants_midi(ed);
    ed.devices.source.iter_mut().for_each(|s| s.listen(front, music));
    if ed.ctx.input(|i| i.pointer.any_pressed()) {
        ed.devices.turn = None; // `Editor::tick` has made a step of it
    }
    #[cfg(not(test))]
    let news = ed.devices.source.as_ref().map_or(vec![], |s| s.take());
    #[cfg(test)]
    let news = std::mem::take(&mut ed.devices.said);
    for n in news {
        hear(ed, n);
    }
    learn(ed, None);
    push(ed);
    repeat(ed);
    let now = Instant::now();
    if ed.devices.turn.take_if(|t| t.until <= now).is_some_and(|t| t.edits) {
        ed.commit(); // also while somebody writes, when `settle` waits
    }
    if let Some(t) = &ed.devices.turn {
        ed.ctx.request_repaint_after(t.until - now);
    }
}

/// One of each kind is connected, one of them can not be read, and a knob is learnt.
#[cfg(test)]
pub fn pretend(ed: &mut Editor) {
    use crate::devices::{Kind, Trouble};
    let all =
        [(Kind::Pad, "Xbox", None), (Kind::Midi, "Xbox", None), (Kind::Wheel, "Xbox", None), (Kind::Midi, "Xbox", Some(Trouble::Taken))];
    for (i, (kind, name, trouble)) in all.into_iter().enumerate() {
        ed.devices.said.push(News::Came(Device { id: i as u64, kind, name: name.into(), trouble }));
        ed.devices.said.push(News::Did(i as u64, "cc 2 7".into(), Move::At(0.5)));
    }
    let locked = Device { id: 9, kind: Kind::Wheel, name: "Xbox".into(), trouble: Some(Trouble::Locked) };
    ed.devices.said.push(News::Came(locked));
}

fn hear(ed: &mut Editor, n: News) {
    let s = &mut ed.devices;
    match n {
        News::Came(d) => match s.there.iter_mut().find(|t| t.device.id == d.id) {
            Some(t) => t.device = d,
            None => s.there.push(Seen { device: d, last: None }),
        },
        News::Gone(id) => {
            s.there.retain(|t| t.device.id != id);
            let mine = |k: &Key| k.0 == id;
            s.held.retain(|k, _| !mine(k));
            s.stood.retain(|k, _| !mine(k));
            s.grips.retain(|k, _| !mine(k));
            let pulled = s.sticks.iter().any(|(k, t)| mine(k) && t.bind.does == Some(Does::Turn(Value::Speed)));
            s.sticks.retain(|k, _| !mine(k));
            if pulled {
                stop(ed);
            }
        }
        News::Lost => {
            stop(ed);
            ed.devices.let_go();
        }
        News::Did(id, control, what) => did(ed, (id, control), what),
    }
}

/// What a stick or ring has set going ends.
fn stop(ed: &mut Editor) {
    if std::mem::take(&mut ed.devices.going) != 0 {
        ed.act(Action::Stop);
    }
}

fn did(ed: &mut Editor, key: Key, what: Move) {
    let now = Instant::now();
    let Some(seen) = ed.devices.there.iter_mut().find(|t| t.device.id == key.0) else { return };
    // sticks that rest still say so now and then
    if !matches!(what, Move::Push(at) if at.abs() < DEAD) {
        seen.last = Some((key.1.clone(), what, now));
    }
    let device = seen.device.clone();
    if ed.devices.learning.is_some() {
        return learn(ed, Some((key, what, now)));
    }
    let Some(b) = bind::find(&ed.settings.controls, &device, &key.1) else { return };
    let Some(does) = b.does else { return };
    match (does, what) {
        (Does::Act(a), Move::Down) => press(ed, key, a, now),
        (Does::Act(_), Move::Up) => _ = ed.devices.held.remove(&key),
        (Does::Act(a), Move::At(at)) => {
            let was = ed.devices.stood.insert(key.clone(), at).unwrap_or(0.0);
            match (was >= 0.5, at >= 0.5) {
                (false, true) => press(ed, key, a, now),
                (true, false) => _ = ed.devices.held.remove(&key),
                _ => {}
            }
        }
        (Does::Turn(v), Move::At(at)) => match b.how {
            How::Stick => pushed(ed, key, (at - 0.5) * 2.0, b, true),
            _ if !may(ed, does) => _ = ed.devices.stood.insert(key, at),
            How::Endless | How::Endless64 => turn::by(ed, &key, &b, v, b.how.steps(at)),
            _ => turn::to(ed, &key, &b, v, at),
        },
        (Does::Turn(v), Move::Turn(n)) if may(ed, does) => turn::by(ed, &key, &b, v, n),
        (Does::Turn(_), Move::Push(at)) => {
            let sure = !key.1.starts_with("pad");
            pushed(ed, key, at, b, sure)
        }
        _ => {}
    }
}

fn press(ed: &mut Editor, key: Key, a: Action, now: Instant) {
    let twin = ed.devices.pressed.replace((key.clone(), now));
    if twin.is_some_and(|(k, at)| k.1 == key.1 && k.0 != key.0 && now.saturating_duration_since(at) < TWIN) {
        return;
    }
    if !may(ed, Does::Act(a)) {
        return;
    }
    if keys::repeats(a) {
        ed.devices.held.insert(key, (a, now + FIRST));
    }
    ed.act(a);
}

fn repeat(ed: &mut Editor) {
    if ed.devices.held.is_empty() {
        return;
    }
    let now = Instant::now();
    let due: Vec<(Key, Action)> = ed.devices.held.iter().filter(|h| h.1.1 <= now).map(|h| (h.0.clone(), h.1.0)).collect();
    for (key, a) in due {
        if may(ed, Does::Act(a)) {
            ed.act(a);
            ed.devices.held.entry(key).and_modify(|h| h.1 = now + AGAIN);
        } else {
            ed.devices.held.remove(&key);
        }
    }
    if let Some(next) = ed.devices.held.values().map(|h| h.1).min() {
        ed.ctx.request_repaint_after(next.saturating_duration_since(now));
    }
}

/// a stick closer to its middle than this rests, many never come back quite
const DEAD: f32 = 0.2;

fn pushed(ed: &mut Editor, key: Key, at: f32, bind: Bind, sure: bool) {
    let at = if bind.back { -at } else { at };
    let s = ed.devices.sticks.entry(key).or_insert(Stick { at, armed: sure, bind: bind.clone() });
    s.armed |= at.abs() < DEAD;
    // whatever it did before may have been changed in the settings
    (s.at, s.bind) = (at, bind);
}

/// What sticks and rings do for the time since the last picture.
fn push(ed: &mut Editor) {
    let secs = ed.ctx.input(|i| i.stable_dt).min(0.1);
    let mut most = BTreeMap::<String, (Key, f32, Bind, Value)>::new();
    for (key, s) in ed.devices.sticks.iter().filter(|s| s.1.armed) {
        let Some(Does::Turn(v)) = s.bind.does else { continue };
        // a ring has steps and no play
        let part = if key.1 == "wheel ring" { s.at } else { s.at.signum() * ((s.at.abs() - DEAD) / (1.0 - DEAD)).max(0.0) };
        // two that move the same, see `TWIN`, are one
        let old = most.get(&format!("{v:?}")).map_or(-1.0, |m| m.1.abs());
        if part.abs() > old {
            most.insert(format!("{v:?}"), (key.clone(), part, s.bind.clone(), v));
        }
    }
    let mut speed = 0.0;
    for (key, part, b, v) in most.into_values() {
        if part == 0.0 || !may(ed, Does::Turn(v)) {
            continue;
        }
        ed.ctx.request_repaint();
        match v {
            Value::Speed => speed = part,
            // slow enough for single frames when it is hardly pushed, and across the window in a good second when it is pushed to its end
            Value::Playhead => {
                let frames = 4.0 + part.abs().powi(3) * 1000.0 / ed.scale;
                turn::run(ed, part.signum() * frames * b.speed * secs);
            }
            Value::Zoom => ed.zoom((part * part.abs() * b.speed * secs * 3.0).exp()),
            _ => turn::by(ed, &key, &b, v, part * part.abs() * secs * 50.0),
        }
    }
    if speed != 0.0 || ed.devices.going != 0 {
        turn::speed(ed, speed, secs);
    }
}

/// True for what only looks and listens.
fn looks(does: Does) -> bool {
    use Action::*;
    match does {
        Does::Act(a) => matches!(
            a,
            Play | PlayBack
                | Stop
                | PlayForward
                | StepBack
                | StepForward
                | JumpBack
                | JumpForward
                | Start
                | End
                | PrevCut
                | NextCut
                | PrevMarker
                | NextMarker
                | ZoomIn
                | ZoomOut
                | ZoomFit
                | Fullscreen
        ),
        Does::Turn(v) => matches!(v, Value::Playhead | Value::Speed | Value::Zoom),
    }
}

/// Whether a device may do this now. Nothing behind a question, in the settings, or while the mouse holds something. What changes the
/// project also not while a window or a menu is open, and no button cuts while somebody writes. One that plays may: pedals are
/// made for that.
fn may(ed: &Editor, does: Does) -> bool {
    let ctx = &ed.ctx;
    let asks = ctx.memory(|m| m.top_modal_layer().is_some()) || keys::RECORDING.load(Ordering::Relaxed);
    if !ed.devices.front || asks || ed.show_settings || ed.files.start.open || ctx.input(|i| i.pointer.any_down()) {
        return false;
    }
    let writes = matches!(does, Does::Act(_)) && ctx.text_edit_focused();
    looks(does) || !writes && !egui::Popup::is_any_open(ctx) && !widgets::window_open(ctx)
}

/// Ends with a new assignment once it is clear what was moved.
fn learn(ed: &mut Editor, heard: Option<(Key, Move, Instant)>) {
    let now = Instant::now();
    let Some((l, drawn)) = &mut ed.devices.learning else { return };
    // the page it was asked for on is not there any more
    if *drawn + 4 < ed.ctx.cumulative_pass_nr() {
        ed.devices.learning = None;
        return;
    }
    let found = match heard {
        Some((key, what, at)) => l.hear(key.0, &key.1, what, at),
        None => l.rest(now),
    };
    if let Some(next) = l.next() {
        ed.ctx.request_repaint_after(next);
    }
    let Some((id, control, how)) = found else { return };
    let does = l.does;
    ed.devices.learning = None;
    let Some(device) = ed.devices.there.iter().find(|t| t.device.id == id).map(|t| t.device.clone()) else { return };
    // the middle of a knob is where nothing plays
    let how = if does == Does::Turn(Value::Speed) && how == How::Knob { How::Stick } else { how };
    let new = Bind::new(&device, &control, Some(does), how);
    let before = bind::set(&mut ed.settings.controls, &device, new);
    if let Some(before) = before.filter(|b| *b != does) {
        let (control, before) = (bind::control_name(&control, how, &device.name), does_name(before));
        ed.say(tf!("{control} did this before: {before}"));
    }
}

fn does_name(does: Does) -> String {
    match does {
        Does::Act(a) => a.name().into(),
        Does::Turn(v) => v.name(),
    }
}

/// On the place of a value in the details: a click chooses it for the knob, and the chosen one has a line. Nothing without such a knob.
pub fn mark(ed: &mut Editor, ui: &Ui, rect: Rect, sel: &Sel, s: Slot) {
    if !ed.settings.devices || !ed.settings.controls.iter().any(|b| b.does == Some(Does::Turn(Value::Chosen))) {
        return;
    }
    if ui.rect_contains_pointer(rect) && ui.input(|i| i.pointer.primary_clicked()) {
        ed.devices.choose(sel, s);
    }
    let here = |c: &(Slot, Id)| sel.clips().next()?.like(ed.p.clip(c.1)?, c.0);
    if ed.devices.chosen.as_ref().and_then(here) == Some(s) {
        ui.painter().vline(rect.left() - 3.0, rect.y_range().shrink(2.0), Stroke::new(2.0, theme::accent()));
    }
}

fn id() -> egui::Id {
    egui::Id::unique("what is turned")
}

/// how much room `show` takes at the lower edge of the window
pub fn high(ed: &Editor, ctx: &Context) -> f32 {
    let there = ed.devices.turn.as_ref().is_some_and(|t| t.shown.is_some());
    ctx.memory(|m| m.area_rect(id())).filter(|_| there).map_or(0.0, |r| r.height() + 4.0)
}

/// What is turned right now and where it stands, as the eyes are on the player and not on the slider.
pub fn show(ed: &Editor, ctx: &Context) {
    const WIDE: f32 = 220.0;
    let Some(s) = ed.devices.turn.as_ref().and_then(|t| t.shown.as_ref()) else { return };
    let area = egui::Area::new(id()).order(egui::Order::Tooltip).interactable(false);
    area.anchor(Align2::CENTER_BOTTOM, vec2(0.0, -14.0)).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).inner_margin(egui::Margin::symmetric(14, 9)).show(ui, |ui| {
            ui.set_width(WIDE);
            let Some(at) = s.at else {
                ui.label(RichText::new(widgets::seen(&s.name)).color(theme::DIM));
                ui.add(egui::Label::new(widgets::seen(&s.text)).wrap());
                return;
            };
            let line = ui.allocate_exact_size(vec2(WIDE, 18.0), Sense::hover()).0;
            let text = widgets::elided(ui.painter(), 90.0, &s.text, theme::strong(theme::BODY.size), theme::TEXT);
            widgets::elide(ui.painter(), line.left_center(), WIDE - text.size().x - 10.0, &s.name, theme::BODY, theme::DIM);
            ui.painter().galley(line.right_center() - vec2(text.size().x, text.size().y / 2.0), text, theme::TEXT);
            let bar = ui.allocate_exact_size(vec2(WIDE, 12.0), Sense::hover()).0;
            let x = |at: f32| bar.left() + bar.width() * at.clamp(0.0, 1.0);
            let groove = Rect::from_center_size(bar.center(), vec2(WIDE, 4.0));
            ui.painter().rect_filled(groove, 0.0, theme::RAISED);
            ui.painter().rect_filled(groove.with_max_x(x(at)), 0.0, theme::DIM);
            let mark = |at: f32, color| {
                let r = Rect::from_center_size(egui::pos2(x(at), bar.center().y), vec2(4.0, 12.0));
                ui.painter().rect_filled(r, 0.0, color);
            };
            mark(at, theme::TEXT);
            if let Some(hand) = s.hand {
                mark(hand, theme::KEY);
                ui.add(egui::Label::new(RichText::new(t!("Move it to the white mark, there it takes hold")).color(theme::KEY)).wrap());
            }
        });
    });
}
