//! Effects that look back at earlier pictures of the clip: echo and time slices.
use super::full;
use crate::model::*;

const GROUP: &str = "Time";

/// These also get earlier pictures of the clip, see `EffectNow::earlier`.
pub static ALL: &[EffectKind] = &[
    EffectKind {
        key: "echo",
        name: "Echo",
        group: GROUP,
        search: "trails ghost after image motion light painting long exposure",
        values: &[
            Value::number("copies", "Copies", 1.0, 24.0, 6.0),
            Value::number("gap", "Spacing", 0.01, 0.5, 0.08).unit(" s"),
            Value::share("stay", "Stays", 0.8),
            Value::choice("kind", "Shows", &["Everything", "What is bright", "What is dark"]),
        ],
        passes: &[full("older"), full("done")],
        room: Room::No,
        shader: include_str!("../../render/effects/echo.wgsl"),
    },
    EffectKind {
        key: "slit_scan",
        name: "Time slices",
        group: GROUP,
        search: "slit scan displacement delay rolling shutter warp",
        values: &[
            Value::number("delay", "Delay", 0.05, 2.0, 0.8).unit(" s"),
            Value::choice("kind", "Newest at", &["Top", "Bottom", "Left", "Right", "Middle", "Clouds"]),
        ],
        passes: &[full("older"), full("done")],
        room: Room::No,
        shader: include_str!("../../render/effects/slit_scan.wgsl"),
    },
    EffectKind {
        key: "colour_trails",
        name: "Colour trails",
        group: GROUP,
        search: "motion trails ghost dance neon rainbow after image movement light painting echo edit amv",
        values: &[
            Value::share("amount", "Strength", 0.75),
            Value::number("copies", "Copies", 1.0, 24.0, 7.0),
            Value::number("gap", "Spacing", 0.01, 0.5, 0.07).unit(" s"),
            Value::share("stay", "Stays", 0.88),
            Value::choice("kind", "Colours", &["Changing", "Two colours", "Of the picture"]),
            Value::colour("colour", "Colour", [0.1, 0.9, 1.0, 1.0]),
            Value::colour("second", "Colour 2", [1.0, 0.1, 0.6, 1.0]),
        ],
        passes: &[full("older"), full("done")],
        room: Room::No,
        shader: include_str!("../../render/effects/colour_trails.wgsl"),
    },
];

/// more would not fit into the memory of a small graphics card
const MOST: i64 = 32;

impl EffectKind {
    pub fn looks_back(&self) -> bool {
        self.group == GROUP
    }
}

impl EffectNow {
    /// Which earlier pictures of the clip it needs, in frames before now, the oldest first. Empty for almost every effect.
    pub fn earlier(&self, fps: Fps) -> Vec<i64> {
        let frames = |key| (self.get(key) as f64 * fps.f64()).round().max(1.0) as i64;
        let (many, gap) = match self.kind.key {
            "echo" | "colour_trails" => (self.get("copies").round().max(1.0) as i64, frames("gap")),
            "slit_scan" => (frames("delay").min(MOST), (frames("delay") + MOST - 1) / MOST),
            _ => return vec![],
        };
        (1..=many).rev().map(|i| i * gap).collect()
    }
}
