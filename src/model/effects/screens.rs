//! The picture as other devices show it.
use super::{by, full, half};
use crate::model::*;

const GROUP: &str = "Screens";

pub static ALL: &[EffectKind] = &[
    EffectKind {
        key: "camcorder",
        name: "Camcorder",
        group: GROUP,
        search: "rec recording camera screen overlay viewfinder security cctv surveillance phone home video 90s vlog timecode",
        values: &[
            Value::choice("kind", "Kind", &["Camcorder", "Security camera", "Viewfinder"]),
            Value::share("old", "Wear", 0.7),
            Value { min: 0.3, ..Value::share("size", "Size", 1.0).upto(2.0) },
            Value::share("writing", "Writing", 1.0),
        ],
        passes: &[full("shown")],
        room: Room::No,
        shader: include_str!("../../render/effects/camcorder.wgsl"),
    },
    EffectKind {
        key: "night_vision",
        name: "Night vision",
        group: GROUP,
        search: "green goggles nvg dark military army hunter horror ghost infrared gameplay",
        values: &[
            Value::share("light", "Brightness", 0.5),
            Value::share("noise", "Noise", 0.5),
            Value::choice("view", "View", &["Whole picture", "One tube", "Two tubes"]),
            Value::colour("colour", "Colour", [0.24, 1.0, 0.32, 1.0]),
        ],
        passes: &[half("lamps"), full("tube")],
        room: Room::No,
        shader: include_str!("../../render/effects/night_vision.wgsl"),
    },
    EffectKind {
        key: "thermal",
        name: "Thermal",
        group: GROUP,
        search: "camera heat infrared predator warm cold temperature rainbow flir vision",
        values: &[
            Value::choice("kind", "Colours", &["Iron", "Rainbow", "White is hot"]),
            Value::length("soft", "Softness", 0.05, 0.012),
            Value::share("edges", "Edges", 0.5),
            Value::share("noise", "Noise", 0.5),
        ],
        passes: &[half("soft"), full("heat")],
        room: Room::No,
        shader: include_str!("../../render/effects/thermal.wgsl"),
    },
    EffectKind {
        key: "old_computer",
        name: "Old computer",
        group: GROUP,
        search: "dither pixel 8 bit 16 bit retro game console palette handheld dos 80s 90s arcade lofi",
        values: &[
            Value::choice("kind", "Colours", &["Green handheld", "Sixteen", "Pink and cyan", "Black and white", "Amber"]),
            Value::length("size", "Pixels", 0.05, 0.0075),
            Value::share("dots", "Dots", 0.8),
        ],
        passes: &[by("small", "size"), full("screen")],
        room: Room::No,
        shader: include_str!("../../render/effects/old_computer.wgsl"),
    },
    EffectKind {
        key: "ascii",
        name: "ASCII",
        group: GROUP,
        search: "letters text art characters code matrix hacker terminal numbers digits",
        values: &[
            Value::length("size", "Size", 0.1, 0.03),
            Value::choice("kind", "Made of", &["Letters", "0 and 1"]),
            Value::choice("own", "Colours", &["Of the picture", "One colour"]),
            Value::share("life", "Movement", 0.6),
            Value::share("back", "Picture", 0.15),
            Value::colour("colour", "Colour", [0.35, 1.0, 0.5, 1.0]),
        ],
        passes: &[full("cells")],
        room: Room::No,
        shader: include_str!("../../render/effects/ascii.wgsl"),
    },
];
