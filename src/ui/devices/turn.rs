//! What knobs, faders and sticks move, and how: all of it as a place from 0 to 1, as a slider has it.
use super::{Key, PAUSE, Shown, State, Turn};
use crate::model::*;
use crate::ui::devices::bind::{Bind, Value};
use crate::ui::inspector::{self, Sel, row};
use crate::ui::transport::timecode;
use crate::ui::{Action, Editor, mixer};
use std::time::Instant;

/// how far the timeline can be zoomed, see `Editor::zoom`
const ZOOM: (f32, f32) = (0.002, 60.0);
/// A fader takes hold of a value it is as close to.
const CLOSE: f32 = 0.02;
/// half a step of a MIDI knob, or it could not stand on 0 dB
const NOTCH: f32 = 0.004;

/// A value as it is now.
pub struct Grip {
    /// says which one it is, another one is another step to undo
    what: String,
    name: String,
    pub at: f32,
    text: String,
    /// what one click of an endless knob goes
    step: f32,
    /// where it holds on a little
    home: Option<f32>,
}

enum Target {
    Playhead,
    Zoom,
    Master,
    Strip(usize),
    Slot(Sel, Slot),
}

fn target(ed: &Editor, v: Value) -> Result<Target, &'static str> {
    Ok(match v {
        Value::Playhead | Value::Speed => Target::Playhead,
        Value::Zoom => Target::Zoom,
        Value::Master => Target::Master,
        Value::Track(n) => {
            let faders = mixer::faders(&ed.p);
            Target::Strip(*faders.get(n.max(1) as usize - 1).ok_or(t!("The mixer has no such track yet"))?)
        }
        Value::Chosen => {
            let none = t!("Click a value in the details first");
            let (slot, of) = ed.devices.chosen.ok_or(none)?;
            let sel = inspector::chosen(ed);
            let (first, from) = (sel.clips().next().ok_or(none)?, ed.p.clip(of).ok_or(none)?);
            let slot = first.like(from, slot).filter(|s| first.clone().anim_mut(*s).is_some()).ok_or(none)?;
            Target::Slot(sel, slot)
        }
    })
}

/// the place of a number on the slider of its row, and back
fn place(n: &inspector::Num, v: f64) -> f32 {
    let part = ((v - n.slide.0) / (n.slide.1 - n.slide.0)).clamp(0.0, 1.0);
    (if n.log { part.cbrt() } else { part }) as f32
}
fn number(n: &inspector::Num, at: f32) -> f64 {
    let at = at.clamp(0.0, 1.0) as f64;
    n.slide.0 + (n.slide.1 - n.slide.0) * if n.log { at.powi(3) } else { at }
}

pub fn grip(ed: &Editor, v: Value) -> Result<Grip, &'static str> {
    let level = |v: f32| if v <= 0.0 { t!("silent").into() } else { tf!("{:.1} dB", to_db(v)) };
    let fader = |what: String, name: String, v: f32| Grip {
        what,
        name,
        at: fader_place(to_db(v)),
        text: level(v),
        step: 0.01,
        home: Some(fader_place(0.0)),
    };
    Ok(match target(ed, v)? {
        Target::Playhead => {
            let (head, all) = (ed.head(), ed.p.duration().max(1));
            let at = (head as f32 / all as f32).min(1.0);
            Grip { what: "playhead".into(), name: v.name(), at, text: timecode(ed.p.fps, head), step: 1.0 / all as f32, home: None }
        }
        Target::Zoom => {
            let at = (ed.scale / ZOOM.0).ln() / (ZOOM.1 / ZOOM.0).ln();
            Grip { what: "zoom".into(), name: v.name(), at, text: String::new(), step: 0.01, home: None }
        }
        Target::Master => fader("master".into(), v.name(), ed.p.master.volume),
        Target::Strip(i) => {
            let t = ed.p.strip(i).ok_or("")?;
            fader(format!("strip {} {i}", t.id), crate::lang::given(&t.name).into(), ed.strip_value(i, Lane::Volume))
        }
        Target::Slot(sel, s @ Slot::Clip(Param::Volume)) => {
            let now = row::now(ed, &sel, s).0 / s.info().show as f64;
            fader(format!("{s:?} {:?}", sel.ids), s.name().into(), now as f32)
        }
        Target::Slot(sel, s) => {
            let (n, now) = (row::num(s), row::now(ed, &sel, s).0);
            let wide = (n.slide.1 - n.slide.0) as f32;
            let text = match s.kind() {
                ValueKind::Switch => if now >= 0.5 { t!("On") } else { t!("Off") }.into(),
                ValueKind::Choice(of) => crate::lang::text_in(s.info().name, of[(now.round() as usize).min(of.len() - 1)]).into(),
                _ if s == Slot::Clip(Param::Pan) => crate::ui::widgets::side_name(now),
                _ => tf!("{}{}", format!("{now:.*}", n.decimals), t!(n.unit)),
            };
            let step = if let Slot::Effect(_, v, _) = s { v.step * v.show / wide } else { 0.0 };
            let step = if s.steps() { 1.0 / wide.max(1.0) } else { step.max(0.01) };
            let usual = sel.clips().next().map_or(s.info().default, |c| c.default(s));
            let home = place(&n, usual as f64 * s.info().show as f64);
            let what = format!("{s:?} {:?}", sel.ids);
            Grip { what, name: s.name().into(), at: place(&n, now), text, step, home: (!s.steps()).then_some(home) }
        }
    })
}

/// Bring it to this place.
fn put(ed: &mut Editor, v: Value, at: f32, home: Option<f32>) {
    let at = home.filter(|h| (h - at).abs() < NOTCH).unwrap_or(at).clamp(0.0, 1.0);
    let gain = || fader_gain(fader_level(at));
    match target(ed, v) {
        Ok(Target::Playhead) => {
            let to = ((ed.p.duration() - 1).max(0) as f64 * at as f64).round() as i64;
            go(ed, to);
        }
        Ok(Target::Zoom) => {
            let scale = ZOOM.0 * (ZOOM.1 / ZOOM.0).powf(at);
            ed.zoom(scale / ed.scale);
        }
        Ok(Target::Master) => ed.edit().master.volume = gain(),
        Ok(Target::Strip(i)) => ed.set_strip(i, Lane::Volume, gain()),
        Ok(Target::Slot(sel, s @ Slot::Clip(Param::Volume))) => row::set(ed, &sel, s, gain().min(s.info().max)),
        Ok(Target::Slot(sel, s)) => {
            let (n, show) = (row::num(s), s.info().show as f64);
            let (v, step) = (number(&n, at), if let Slot::Effect(_, v, _) = s { v.step as f64 * show } else { 0.0 });
            let v = match () {
                _ if s.steps() => v.round(),
                _ if step > 0.0 => (v / step).round() * step,
                _ => v,
            };
            row::set(ed, &sel, s, (v.clamp(n.min, n.max) / show) as f32);
        }
        Err(_) => {}
    }
}

/// does turning it change the project
fn edits(v: Value) -> bool {
    !matches!(v, Value::Playhead | Value::Speed | Value::Zoom)
}

/// Shows the value and keeps the turn open. One of something else ends first, so each is a step of its own.
fn hold(ed: &mut Editor, key: &Key, v: Value, g: &Grip, hand: Option<f32>, change: impl FnOnce(&mut Editor)) {
    if edits(v) && ed.devices.turn.as_ref().is_none_or(|t| !t.edits || t.what != g.what) {
        ed.commit(); // what was typed meanwhile, or turned with another knob
    }
    if v == Value::Chosen && ed.ctx.text_edit_focused() {
        ed.ctx.memory_mut(|m| m.stop_text_input()); // the number that was clicked on shows what is being typed
    }
    change(ed);
    let now = grip(ed, v);
    let now = now.as_ref().unwrap_or(g);
    ed.devices.grips.insert(key.clone(), (g.what.clone(), now.at));
    let seen = edits(v) || hand.is_some();
    let shown = seen.then(|| Shown { name: now.name.clone(), text: now.text.clone(), at: Some(now.at), hand });
    ed.devices.turn = Some(Turn { what: g.what.clone(), edits: edits(v) && hand.is_none(), until: Instant::now() + PAUSE, shown });
}

fn nothing(ed: &mut Editor, v: Value, why: &str) {
    if ed.devices.turning() {
        ed.commit();
    }
    let shown = Some(Shown { name: v.name(), text: why.into(), at: None, hand: None });
    ed.devices.turn = Some(Turn { what: String::new(), edits: false, until: Instant::now() + PAUSE * 3, shown });
}

/// A knob or fader with ends stands at `x` now. When the value is elsewhere it waits until the knob comes past it.
pub fn to(ed: &mut Editor, key: &Key, b: &Bind, v: Value, x: f32) {
    let x = if b.back { 1.0 - x } else { x };
    let last = ed.devices.stood.insert(key.clone(), x);
    let g = match grip(ed, v) {
        Ok(g) => g,
        Err(why) => return nothing(ed, v, why),
    };
    let held = ed.devices.grips.get(key).is_some_and(|h| h.0 == g.what && (h.1 - g.at).abs() < 0.003);
    // worn ones say a neighbour now and then, without any hand on them
    let turning = ed.devices.turn.as_ref().is_some_and(|t| t.what == g.what);
    if held && !turning && last.is_some_and(|l| (l - x).abs() < 1.5 / 127.0) {
        ed.devices.stood.extend(last.map(|l| (key.clone(), l)));
        return;
    }
    let past = last.is_some_and(|l| (l - g.at) * (x - g.at) <= 0.0);
    if held || past || (x - g.at).abs() <= CLOSE {
        hold(ed, key, v, &g, None, |ed| put(ed, v, x, g.home));
    } else {
        hold(ed, key, v, &g, Some(x), |_| ());
        ed.devices.grips.remove(key);
    }
}

/// An endless knob was turned by so many clicks, or a stick pushes a value along.
pub fn by(ed: &mut Editor, key: &Key, b: &Bind, v: Value, steps: f32) {
    let steps = steps * b.speed * if b.back { -1.0 } else { 1.0 };
    match v {
        Value::Playhead => return run(ed, steps),
        Value::Speed => {
            let a = if steps > 0.0 { Action::PlayForward } else { Action::PlayBack };
            return ed.act(a);
        }
        _ => {}
    }
    let g = match grip(ed, v) {
        Ok(g) => g,
        Err(why) => return nothing(ed, v, why),
    };
    // from 0 dB it has to get away again
    let to = g.at + steps * g.step;
    let home = g.home.filter(|h| (h - g.at).abs() > NOTCH);
    hold(ed, key, v, &g, None, |ed| put(ed, v, to, home));
}

/// Moves the playhead by so many frames, parts of one are kept for the next time.
pub fn run(ed: &mut Editor, frames: f32) {
    ed.devices.part += frames;
    let n = ed.devices.part.trunc();
    ed.devices.part -= n;
    let n = n as i64;
    if n == 0 {
        return;
    }
    if ed.source_focus && ed.viewer.media().is_some() {
        let a = if n > 0 { Action::StepForward } else { Action::StepBack };
        return (0..n.abs().min(50)).for_each(|_| ed.act(a));
    }
    let head = ed.head();
    // behind the last clip there is only what was there already
    go(ed, (head + n).min(ed.p.length().max(head)));
}

fn go(ed: &mut Editor, to: i64) {
    if ed.rate != 0.0 {
        ed.play(0.0);
    }
    if to != ed.head() {
        ed.scrub(to.max(0));
    }
}

/// for each of the seven places of a ring. Below 1 it goes picture by picture
const RATES: [f32; 8] = [0.0, 0.1, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0];

/// Plays as fast as the stick or ring is pushed, `at` from -1 to 1, for the time of one picture.
pub fn speed(ed: &mut Editor, at: f32, secs: f32) {
    let s: &mut State = &mut ed.devices;
    let (now, was) = (at * 7.0, s.going);
    // a hand that shakes between two places must not start it anew all the time
    let place = if (now - was as f32).abs() < 0.7 && now.abs() > 0.3 { was } else { now.round() as i32 };
    s.going = place;
    let (rate, way) = (RATES[place.unsigned_abs().min(7) as usize], place.signum());
    if rate < 1.0 {
        if place == 0 || RATES[was.unsigned_abs().min(7) as usize] >= 1.0 {
            ed.act(Action::Stop);
        }
        let fps = ed.p.fps.f64() as f32;
        return run(ed, rate * way as f32 * fps * secs);
    }
    if place == was {
        return;
    }
    if ed.source_focus && ed.viewer.media().is_some() {
        ed.act(Action::Stop);
        let a = if way > 0 { Action::PlayForward } else { Action::PlayBack };
        return (0..=rate.log2() as i32).for_each(|_| ed.act(a));
    }
    ed.play((rate * way as f32) as f64);
}
