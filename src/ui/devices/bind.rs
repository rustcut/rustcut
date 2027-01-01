//! What belongs to what: a control of a device and what it does, those set from the start, and how a new one is learnt.
use crate::devices::{Device, Kind, Move};
use crate::ui::Action;
use serde::{Deserialize, Deserializer, Serialize};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Does {
    Act(Action),
    Turn(Value),
}

/// what a knob, a fader or a stick can move
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Value {
    Playhead,
    /// plays forwards and backwards, the further it is pushed the faster
    Speed,
    Zoom,
    /// the one that was clicked or changed last in the details
    Chosen,
    Master,
    /// the how manieth fader of the mixer, from 1 on
    Track(u8),
}

impl Value {
    pub fn all() -> impl Iterator<Item = Value> {
        use Value::*;
        [Playhead, Speed, Zoom, Chosen, Master].into_iter().chain((1..=8).map(Track))
    }
    pub fn name(self) -> String {
        match self {
            Value::Playhead => t!("Playhead").into(),
            Value::Speed => t!("Playing speed").into(),
            Value::Zoom => t!("Zoom of the timeline").into(),
            Value::Chosen => t!("Value chosen in the details").into(),
            Value::Master => t!("Master volume").into(),
            Value::Track(n) => tf!("Volume of mixer track {n}"),
        }
    }
    pub fn about(self) -> &'static str {
        match self {
            Value::Playhead => t!("An endless knob goes frame by frame, a stick runs through the video, a fader is the whole video"),
            Value::Speed => t!("For a stick or the ring of a jog wheel: the further, the faster, in both directions"),
            Value::Zoom => "",
            Value::Chosen => t!("Click a value in the details, and the knob turns that one"),
            Value::Master => "",
            Value::Track(_) => "",
        }
    }
}

/// How to read what a control says. MIDI sends the same numbers for all of them.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum How {
    #[default]
    Button,
    /// with ends, or a fader
    Knob,
    /// 1 is a step to the right, 127 or 65 one to the left
    Endless,
    /// 65 is a step to the right, 63 one to the left
    Endless64,
    /// springs back into its middle
    Stick,
}

impl How {
    /// how many steps an endless knob was turned
    pub fn steps(self, at: f32) -> f32 {
        let n = (at * 127.0).round();
        match self {
            How::Endless64 => n - 64.0,
            _ if n <= 64.0 => n % 64.0,
            _ if n <= 96.0 => 64.0 - n,
            _ => n - 128.0,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Bind {
    /// the name of a MIDI device. Gamepads and jog wheels have none here, each of them does the same
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub device: String,
    /// as `crate::devices` calls it
    pub control: String,
    /// None: nothing, although it does something from the start
    pub does: Option<Does>,
    #[serde(default)]
    pub how: How,
    /// the other way round
    #[serde(default)]
    pub back: bool,
    #[serde(default = "once")]
    pub speed: f32,
}

fn once() -> f32 {
    1.0
}

pub const SPEEDS: std::ops::RangeInclusive<f32> = 0.1..=10.0;
const MOST: usize = 500;

impl Bind {
    pub fn new(device: &Device, control: &str, does: Option<Does>, how: How) -> Bind {
        let device = if device.kind == Kind::Midi { device.name.clone() } else { String::new() };
        Bind { device, control: control.into(), does, how, back: false, speed: 1.0 }
    }
    fn sane(mut self) -> Option<Bind> {
        self.speed = if self.speed.is_finite() { self.speed.clamp(*SPEEDS.start(), *SPEEDS.end()) } else { 1.0 };
        let named = |s: &str, most| s.chars().count() <= most && !s.chars().any(char::is_control);
        (!self.control.is_empty() && named(&self.control, 40) && named(&self.device, 80)).then_some(self)
    }
    pub fn of(&self, device: &Device, control: &str) -> bool {
        self.control == control && self.on(device)
    }
    pub fn is_midi(&self) -> bool {
        kind(&self.control) == Kind::Midi
    }
    /// Systems add something to a name, "nanoKONTROL2" here is "nanoKONTROL2 SLIDER/KNOB" there.
    pub fn on(&self, device: &Device) -> bool {
        match kind(&self.control) {
            Kind::Midi => {
                let (a, b) = (&self.device, &device.name);
                device.kind == Kind::Midi && !a.is_empty() && (a.starts_with(&**b) || b.starts_with(&**a))
            }
            k => k == device.kind,
        }
    }
    fn same_control(&self, other: &Bind) -> bool {
        (&self.control, &self.device) == (&other.control, &other.device)
    }
}

fn kind(control: &str) -> Kind {
    match control.split(' ').next() {
        Some("pad") => Kind::Pad,
        Some("wheel") => Kind::Wheel,
        _ => Kind::Midi,
    }
}

/// one that this version does not know must not cost the others
pub fn known<'d, D: Deserializer<'d>>(d: D) -> Result<Vec<Bind>, D::Error> {
    let all = Vec::<serde_json::Value>::deserialize(d)?;
    Ok(all.into_iter().filter_map(|v| serde_json::from_value::<Bind>(v).ok()?.sane()).take(MOST).collect())
}

/// What gamepads and jog wheels do from the start. Nothing that only works on a selection, as none of them can select.
// stays English
pub const FROM_THE_START: [(&str, Does, How); 23] = {
    use Action::*;
    use Does::*;
    use How::{Button, Endless, Stick};
    [
        ("pad south", Act(Play), Button),
        ("pad east", Act(Undo), Button),
        ("pad west", Act(Split), Button),
        ("pad north", Act(Marker), Button),
        ("pad l1", Act(TrimStart), Button),
        ("pad r1", Act(TrimEnd), Button),
        ("pad l2", Act(PrevCut), Button),
        ("pad r2", Act(NextCut), Button),
        ("pad left", Act(StepBack), Button),
        ("pad right", Act(StepForward), Button),
        ("pad down", Act(JumpBack), Button),
        ("pad up", Act(JumpForward), Button),
        ("pad select", Act(Redo), Button),
        ("pad start", Act(Fullscreen), Button),
        ("pad lx", Turn(Value::Playhead), Stick),
        ("pad ry", Turn(Value::Zoom), Stick),
        ("wheel jog", Turn(Value::Playhead), Endless),
        ("wheel ring", Turn(Value::Speed), Stick),
        // the five that all of them have
        ("wheel button 5", Act(PrevCut), Button),
        ("wheel button 6", Act(Split), Button),
        ("wheel button 7", Act(Play), Button),
        ("wheel button 8", Act(Undo), Button),
        ("wheel button 9", Act(NextCut), Button),
    ]
};

fn from_the_start() -> impl Iterator<Item = Bind> {
    FROM_THE_START.iter().map(|d| Bind { device: String::new(), control: d.0.into(), does: Some(d.1), how: d.2, back: false, speed: 1.0 })
}

/// What this control does. Somebody's own goes before what it does from the start.
pub fn find(own: &[Bind], device: &Device, control: &str) -> Option<Bind> {
    own.iter().find(|b| b.of(device, control)).cloned().or_else(|| from_the_start().find(|b| b.of(device, control)))
}

/// Everything that is set, for the devices that are there, and what somebody has set for others.
pub fn all(own: &[Bind], there: &[&Device]) -> Vec<Bind> {
    let first = from_the_start().filter(|b| there.iter().any(|d| b.on(d)) && !own.iter().any(|o| o.same_control(b)));
    first.chain(own.iter().cloned()).filter(|b| b.does.is_some()).collect()
}

/// This control does that from now on, and nothing else. What it did before.
pub fn set(own: &mut Vec<Bind>, device: &Device, new: Bind) -> Option<Does> {
    let before = find(own, device, &new.control).and_then(|b| b.does);
    own.retain(|b| !b.of(device, &new.control));
    own.push(new);
    before
}

pub fn remove(own: &mut Vec<Bind>, b: &Bind) {
    own.retain(|o| !o.same_control(b));
    if from_the_start().any(|d| d.same_control(b)) {
        own.push(Bind { does: None, ..b.clone() });
    }
}

/// so long nothing moves before rustcut decides what it was
const QUIET: Duration = Duration::from_millis(300);

/// somebody has pressed Learn
#[derive(Clone, Debug)]
pub struct Learning {
    pub does: Does,
    /// what went wrong so far
    pub hint: Option<&'static str>,
    /// by device and control: the numbers it sent, and when the last one came
    heard: Vec<(u64, String, Vec<f32>, Instant)>,
}

const WANTS_BUTTON: &str = "That turns. A command wants a button, a key or a pedal";
const WANTS_KNOB: &str = "That is a button. This wants a knob, a fader or a stick";

impl Learning {
    pub fn new(does: Does) -> Learning {
        Learning { does, hint: None, heard: vec![] }
    }

    /// Something moved. Some when that says enough: device, control and what it is.
    pub fn hear(&mut self, id: u64, control: &str, what: Move, now: Instant) -> Option<(u64, String, How)> {
        let turns = matches!(self.does, Does::Turn(_));
        let found = |how| Some((id, control.to_string(), how));
        match what {
            Move::Down if turns => self.hint = Some(WANTS_KNOB),
            Move::Down => return found(How::Button),
            Move::Up => {}
            // a worn stick is never quite in its middle
            Move::Push(at) if at.abs() > 0.6 && turns => return found(How::Stick),
            Move::Push(at) if at.abs() > 0.6 => self.hint = Some(WANTS_BUTTON),
            Move::Push(_) => {}
            Move::Turn(_) if turns => return found(How::Endless),
            Move::Turn(_) => self.hint = Some(WANTS_BUTTON),
            Move::At(at) => match self.heard.iter_mut().find(|h| h.0 == id && h.1 == control) {
                Some(h) => {
                    h.2.push(at);
                    h.3 = now;
                }
                None => self.heard.push((id, control.into(), vec![at], now)),
            },
        }
        None
    }

    /// Nothing moves any more: what was it that did? None as long as there is too little to say.
    pub fn rest(&mut self, now: Instant) -> Option<(u64, String, How)> {
        if self.heard.is_empty() || self.heard.iter().any(|h| now.saturating_duration_since(h.3) < QUIET) {
            return None;
        }
        // a hand can touch the one beside it, the one that moved most is meant
        let (id, control, values, _) = self.heard.iter().max_by_key(|h| h.2.len())?.clone();
        let how = classify(&control, &values)?;
        self.heard.clear();
        let button = how == How::Button;
        if button == matches!(self.does, Does::Act(_)) {
            return Some((id, control, how));
        }
        self.hint = Some(if button { WANTS_KNOB } else { WANTS_BUTTON });
        None
    }

    /// when to look again
    pub fn next(&self) -> Option<Duration> {
        (!self.heard.is_empty()).then_some(QUIET)
    }
}

/// What sends these numbers, when it was turned to the right. None: a little more of them, please.
pub(super) fn classify(control: &str, values: &[f32]) -> Option<How> {
    if control.starts_with("bend") {
        let far = values.iter().any(|v| (v - 0.5).abs() > 0.05);
        let back = values.last().is_some_and(|v| (v - 0.5).abs() < 0.002);
        return far.then_some(if back { How::Stick } else { How::Knob });
    }
    let n: Vec<u8> = values.iter().map(|v| (v * 127.0).round() as u8).collect();
    if n.iter().all(|n| matches!(n, 0 | 127)) && n.contains(&127) && n.len() < 3 {
        return Some(How::Button);
    }
    if n.len() < 3 {
        return None;
    }
    // one with ends says only what is new, so it never says the same twice
    let again = n.windows(2).any(|w| w[0] == w[1]);
    let both = n.iter().any(|n| *n < 20) && n.iter().any(|n| *n > 108);
    let (low, high) = (1..=12, 116..=127);
    Some(match () {
        _ if n.iter().all(|n| matches!(n, 0 | 127)) && !again => How::Button,
        _ if again && n.iter().all(|n| (52..=76).contains(n)) => How::Endless64,
        _ if (again || both) && n.iter().all(|n| low.contains(n) || high.contains(n) || (65..=76).contains(n)) => How::Endless,
        _ => How::Knob,
    })
}

/// What stands on a control, as far as anybody can know. `of` is the name of its device.
pub fn control_name(control: &str, how: How, of: &str) -> String {
    let w: Vec<&str> = control.split(' ').collect();
    let of = of.to_lowercase();
    let is = |names: &[&str]| names.iter().any(|n| of.contains(n));
    let sony = is(&["playstation", "dualsense", "dualshock", "sony"]) || of == "wireless controller";
    // stays English
    let nintendo = is(&["nintendo", "pro controller", "joy-con"]);
    // stays English
    let sign = |xbox: &str, sony_has: &str, nintendo_has: &str| -> String {
        (if sony {
            sony_has
        } else if nintendo {
            nintendo_has
        } else {
            xbox
        })
        .into()
    };
    let channel = |text: String, c: &str| if c == "1" { text } else { tf!("{text}, channel {c}") };
    match w[..] {
        ["cc", c, n] => channel(if how == How::Button { tf!("Button {n}") } else { tf!("Knob {n}") }, c),
        ["note", c, n] => channel(tf!("Note {n}"), c),
        ["program", c, n] => channel(tf!("Program {n}"), c),
        ["bend", c] if how == How::Stick => channel(t!("Pitch wheel").into(), c),
        ["bend", c] => tf!("Fader {c}"),
        ["wheel", "jog"] => t!("Jog wheel").into(),
        ["wheel", "ring"] => t!("Shuttle ring").into(),
        ["pad", "south"] => sign("A", t!("Cross"), "B"),
        ["pad", "east"] => sign("B", t!("Circle"), "A"),
        ["pad", "west"] => sign("X", t!("Square"), "Y"),
        ["pad", "north"] => sign("Y", t!("Triangle"), "X"),
        ["pad", "l1"] => sign("LB", "L1", "L"),
        ["pad", "r1"] => sign("RB", "R1", "R"),
        ["pad", "l2"] => sign("LT", "L2", "ZL"),
        ["pad", "r2"] => sign("RT", "R2", "ZR"),
        ["pad", "l3"] => t!("Left stick pressed").into(),
        ["pad", "r3"] => t!("Right stick pressed").into(),
        ["pad", "select"] => sign(t!("View button"), "Share", "-"),
        ["pad", "start"] => sign(t!("Menu button"), "Options", "+"),
        ["pad", "up"] => t!("D-pad up").into(),
        ["pad", "down"] => t!("D-pad down").into(),
        ["pad", "left"] => t!("D-pad left").into(),
        ["pad", "right"] => t!("D-pad right").into(),
        ["pad", "lx"] => t!("Left stick sideways").into(),
        ["pad", "ly"] => t!("Left stick up and down").into(),
        ["pad", "rx"] => t!("Right stick sideways").into(),
        ["pad", "ry"] => t!("Right stick up and down").into(),
        ["pad", "axis", n] => tf!("Stick {n}"),
        [_, "button", n] => tf!("Button {n}"),
        _ => control.into(),
    }
}
