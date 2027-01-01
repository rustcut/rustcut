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

/// Closer to its middle than the first a stick rests, and it has left only beyond the second. None ever stands quite still.
const REST: (f32, f32) = (0.1, 0.12);
/// more than one step of a stick with 8 bits, which trembles by that
const STEP: f32 = 0.01;

/// Where a stick is when it was told to be at `was`.
fn settled(was: Option<f32>, at: f32) -> f32 {
    match was {
        _ if at.abs() < if was == Some(0.0) { REST.1 } else { REST.0 } => 0.0,
        Some(was) if was != 0.0 && (was - at).abs() < STEP => was,
        _ => at.clamp(-1.0, 1.0),
    }
}

impl Look {
    /// Tell what is different from `told`, which is this one afterwards. Without one only where the sticks are: a button that is held
    /// since before means nothing here. True when there was something to tell.
    pub(super) fn tell(&self, told: &mut Option<Look>, feed: &Feed, id: u64) -> bool {
        let (was, mut now, mut any) = (told.take(), self.clone(), false);
        for (i, &on) in self.buttons.iter().enumerate() {
            if was.as_ref().and_then(|w| w.buttons.get(i)).is_some_and(|b| *b != on) {
                feed.did(id, button(i), if on { Move::Down } else { Move::Up });
                any = true;
            }
        }
        for (i, at) in now.sticks.iter_mut().enumerate() {
            let before = was.as_ref().and_then(|w| w.sticks.get(i)).copied();
            *at = settled(before, if at.is_finite() { *at } else { 0.0 });
            if before != Some(*at) {
                feed.did(id, stick(i), Move::Push(*at));
                any = true;
            }
        }
        *told = Some(now);
        any
    }
}

/// One that Windows only knows as so many buttons and axes from 0 to 1. Those of Sony are all alike, the others have to be learnt.
/// `cross` counts clockwise from 1 for up, 0 is its middle. None when it says nothing.
pub fn by_number(sony: bool, on: &[bool], cross: i32, axes: &[f64]) -> Option<Look> {
    // so it is without the keyboard, and would be full left and up
    if !axes.is_empty() && axes.iter().all(|a| *a == 0.0) {
        return None;
    }
    let (mut buttons, mut sticks) = (vec![false; BUTTONS.len()], vec![0.0; STICKS.len()]);
    let way = |a: f64| (a * 2.0 - 1.0) as f32;
    if sony && on.len() >= 12 && axes.len() >= 6 {
        for (i, to) in [2, 0, 1, 3, 4, 5, 6, 7, 8, 9, 10, 11].into_iter().enumerate() {
            buttons[to] = on[i];
        }
        sticks = vec![way(axes[0]), -way(axes[1]), way(axes[2]), -way(axes[5])];
    } else {
        buttons.extend(on);
        sticks.extend(axes.iter().copied().map(way));
    }
    for (i, near) in [[8, 1, 2], [4, 5, 6], [6, 7, 8], [2, 3, 4]].iter().enumerate() {
        buttons[12 + i] = near.contains(&cross);
    }
    Some(Look { buttons, sticks })
}
