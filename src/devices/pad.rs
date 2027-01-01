//! A gamepad as a list of what is pressed and where the sticks are, and what is different from the last look.
use super::{Feed, Move};

/// By their places, as makers do not agree on letters. Triggers are buttons here.
pub const BUTTONS: [&str; 16] = [
    "pad south",
    "pad east",
    "pad west",
    "pad north",
    "pad l1",
    "pad r1",
    "pad l2",
    "pad r2",
    "pad select",
    "pad start",
    "pad l3",
    "pad r3",
    "pad up",
    "pad down",
    "pad left",
    "pad right",
];
/// up and right are more than 0
pub const STICKS: [&str; 4] = ["pad lx", "pad ly", "pad rx", "pad ry"];

/// a trigger counts as pressed from here on
const TRIGGER: (f32, f32) = (0.5, 0.35);

pub fn trigger(was: bool, at: f32) -> bool {
    at >= if was { TRIGGER.1 } else { TRIGGER.0 }
}

/// What a pad without a known order has goes by numbers after these.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub buttons: Vec<bool>,
    pub sticks: Vec<f32>,
}

pub fn button(i: usize) -> String {
    BUTTONS.get(i).map_or_else(|| format!("pad button {}", i - BUTTONS.len() + 1), |b| (*b).into())
}
pub fn stick(i: usize) -> String {
    STICKS.get(i).map_or_else(|| format!("pad axis {}", i - STICKS.len() + 1), |b| (*b).into())
}

impl Look {
    /// Tell what is different from `was`. Without one only where the sticks are: a button that is held since before means nothing here.
    pub(super) fn tell(&self, was: Option<&Look>, feed: &Feed, id: u64) {
        for (i, &on) in self.buttons.iter().enumerate() {
            if was.is_some_and(|w| w.buttons.get(i).is_some_and(|b| *b != on)) {
                feed.did(id, button(i), if on { Move::Down } else { Move::Up });
            }
        }
        for (i, &at) in self.sticks.iter().enumerate() {
            let same = was.and_then(|w| w.sticks.get(i)).is_some_and(|w| (w - at).abs() < 0.004);
            if !same && at.is_finite() {
                feed.did(id, stick(i), Move::Push(at.clamp(-1.0, 1.0)));
            }
        }
    }
}
