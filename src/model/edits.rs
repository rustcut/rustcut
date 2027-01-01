//! Edits: what one click gives a clip to go with the music. Each is a few ordinary effects, animations, keys, values that
//! follow the beat, and a speed curve. They remember that they came with an edit, so it can be taken off or changed again.
use super::time::FAR;
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// what it goes by, and with that whether "every so many beats" means something
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Goes {
    /// a pulse on every beat, also when the music moves later
    Beat,
    /// something happens once or a few times, on a beat in the clip or in its middle
    Moment,
    /// where the clip begins and ends
    Ends,
    Whole,
}

/// one entry of the table
pub struct Edit {
    /// saved in projects, never changes
    pub key: &'static str,
    pub name: &'static str,
    pub hint: &'static str,
    pub search: &'static str,
    pub goes: Goes,
    /// beats from one to the next
    pub every: u8,
    /// where in two seconds of it its card stands still
    pub shown: f32,
    make: fn(&mut Make),
}

/// the edit a clip has on
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Worn {
    /// `Edit::key`
    pub key: String,
    /// 1 is the usual look, 0 to 2
    pub strength: f32,
    pub every: u8,
    /// its place among the clips that got it at once: some go the other way every second time
    #[serde(default)]
    pub nth: u32,
    /// how the clip was played, when the edit has changed that
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Played>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Played {
    src_in: f64,
    speed: f64,
    #[serde(default)]
    ramp: Option<Ramp>,
    #[serde(default)]
    between: Between,
    /// the length and the cut frames it had, to see what was trimmed since
    len: i64,
    done: i64,
    /// second of the source where the curve of the edit begins, to see whether it was slipped
    first: f64,
    #[serde(default)]
    marks: Vec<Marker>,
}

impl Played {
    fn tidy(&mut self) {
        let fix = |v: &mut f64, lo: f64, hi: f64, or: f64| *v = if v.is_finite() { v.clamp(lo, hi) } else { or };
        fix(&mut self.src_in, 0.0, 1e7, 0.0);
        fix(&mut self.first, 0.0, 1e7, 0.0);
        fix(&mut self.speed, SLOWEST, FASTEST, 1.0);
        self.ramp.iter_mut().for_each(|r| r.tidy());
        (self.len, self.done) = (self.len.clamp(1, FAR), self.done.clamp(-FAR, FAR));
        self.marks.truncate(MARKS_MOST.most);
    }
}

impl Worn {
    /// of a sound that only goes along with the speed
    fn bare() -> Worn {
        Worn { key: String::new(), strength: 1.0, every: 1, nth: 0, before: None }
    }
    pub fn edit(&self) -> Option<&'static Edit> {
        Edit::find(&self.key)
    }
    pub(super) fn tidy(&mut self) {
        self.strength = if self.strength.is_finite() { self.strength.clamp(0.0, 2.0) } else { 1.0 };
        self.every = self.every.clamp(1, 64);
        self.key.truncate(if self.key.is_ascii() { 40 } else { 0 });
        self.before.iter_mut().for_each(Played::tidy);
    }
    /// The clip gets `r` times as long with all that is in it. `done`: as many frames were cut off it before.
    pub(super) fn stretch(&mut self, r: f64, done: i64) {
        if let Some(b) = &mut self.before {
            let far = |t: i64| (t as f64 * r).round() as i64;
            let (low, high) = b.ramp.as_ref().map_or((1.0, 1.0), |r| r.around());
            b.speed = (b.speed / r).clamp(SLOWEST / low, (FASTEST / high).max(SLOWEST / low));
            (b.len, b.done) = (far(b.len).max(1), done - far(done - b.done));
            b.marks.iter_mut().for_each(|m| (m.t, m.len) = (far(m.t), far(m.len)));
        }
    }
    /// another frame rate
    pub(super) fn scale(&mut self, f: &dyn Fn(i64) -> i64) {
        if let Some(b) = &mut self.before {
            (b.len, b.done) = (f(b.len).max(1), f(b.done));
            b.marks.iter_mut().for_each(|m| (m.t, m.len) = (f(m.t), f(m.len)));
        }
    }
}

/// An edit in the making. Lengths and amounts are those at a strength of 1.
struct Make<'a> {
    c: &'a mut Clip,
    fps: Fps,
    s: f32,
    every: u8,
    /// seconds from one pulse to the next, for how long one may take
    gap: f64,
    /// frames of the clip where something happens, never empty
    hits: Vec<i64>,
    /// something is heard that it can go by
    loud: bool,
    nth: u32,
    /// where its next effect goes
    at: usize,
    id: Id,
    /// second of the clip, and the speed there: so many times the quick one, and so many times the usual one
    speed: Vec<(f64, f64, f64)>,
}

const LIN: Ease = Ease::Linear;
const HOLD: Ease = Ease::Hold;
const QUICK: Ease = Ease::Curve(Curve::Expo, Dir::Out);
const SOFT: Ease = Ease::Curve(Curve::Sine, Dir::InOut);
const FALLS: Ease = Ease::Curve(Curve::Quad, Dir::Out);
const GROWS: Ease = Ease::Curve(Curve::Cubic, Dir::In);

impl Make<'_> {
    fn secs(&self) -> f64 {
        self.fps.secs(self.c.len)
    }
    fn effect(&mut self, kind: &str, values: &[(&str, f32)]) -> Id {
        let id = self.id;
        let Some(kind) = EffectKind::find(kind) else { return id };
        self.id += 1;
        self.c.effects.insert(self.at, VisualEffect { edit: true, ..VisualEffect::new(id, kind) });
        self.at += 1;
        values.iter().for_each(|(key, v)| self.set(id, key, 0, *v));
        id
    }
    fn set(&mut self, id: Id, key: &str, part: u8, v: f32) {
        if let Some(slot) = self.c.effect(id).and_then(|e| e.slot(key, part)) {
            self.c.anim_mut(slot).into_iter().for_each(|a| a.v = slot.limit(v));
        }
    }
    fn colour(&mut self, id: Id, key: &str, rgb: [f32; 3]) {
        (0..3).for_each(|i| self.set(id, key, i, rgb[i as usize]));
    }
    /// `much` more on every beat, which falls back in so many seconds
    fn beat(&mut self, id: Id, key: &str, much: f32, fall: f64) {
        let fall = fall.min(self.gap * 0.85) as f32;
        self.drive(id, key, much, Source::Beat { hear: Hear::Mix, every: self.every as u32, fall });
    }
    /// `much` more when the bass is as loud as it gets, or on every beat where there is no sound
    fn bass(&mut self, id: Id, key: &str, much: f32) {
        if self.loud {
            self.drive(id, key, much, Source::Sound { hear: Hear::Mix, tones: Tones::Low, smooth: 0.1 });
        } else {
            self.beat(id, key, much, 0.4);
        }
    }
    fn drive(&mut self, id: Id, key: &str, much: f32, by: Source) {
        let Some(slot) = self.c.effect(id).and_then(|e| e.slot(key, 0)) else { return };
        let Some(what) = slot.address() else { return };
        self.c.set_drive(slot, Some(Drive { what, by, factor: much * slot.info().show, offset: 0.0, replace: false }));
    }
    /// keys at frames of the clip
    fn keys(&mut self, id: Id, key: &str, part: u8, all: &[(f64, f32, Ease)]) {
        let Some(slot) = self.c.effect(id).and_then(|e| e.slot(key, part)) else { return };
        let len = self.c.len;
        let Some(a) = self.c.anim_mut(slot) else { return };
        for &(t, v, ease) in all {
            let t = (t.round() as i64).clamp(0, len);
            // what comes later goes first
            a.keys.retain(|k| k.t < t);
            a.keys.push(Key { t, v: slot.limit(v), ease });
        }
    }
    /// the same around every moment, in seconds from there
    fn at_hits(&mut self, id: Id, key: &str, shape: &[(f64, f32, Ease)]) {
        let fps = self.fps.f64();
        let all: Vec<_> = self.hits.iter().flat_map(|h| shape.iter().map(move |k| (*h as f64 + k.0 * fps, k.1, k.2))).collect();
        self.keys(id, key, 0, &all);
    }
    /// Where a clip comes in and where it goes: `from` to 0 in the first `secs`, and 0 to `to` in the last ones.
    fn ends(&mut self, id: Id, key: &str, part: u8, secs: f64, from: f32, to: f32) {
        let len = self.c.len as f64;
        let far = (secs * self.fps.f64()).min(len * 0.4);
        self.keys(
            id,
            key,
            part,
            &[(0.0, from, QUICK), (far, 0.0, LIN), (len - far, 0.0, Ease::Curve(Curve::Quart, Dir::In)), (len, to, LIN)],
        );
    }
    fn motion(&mut self, when: When, kind: MotionKind, strength: f32) -> Option<&mut Motion> {
        if self.c.kind == Kind::Adjust {
            return None; // it has no picture that could go anywhere
        }
        let m = Motion { strength: (strength * self.s).clamp(0.0, 2.0), edit: true, ..Motion::new(kind, self.fps) };
        self.c.add_motion(when, m);
        self.c.moves_mut(when).last_mut()
    }
    /// Another speed from `t` seconds on: `quick` times the one that makes up for what is slow, and `slow` times the usual one.
    fn pace(&mut self, t: f64, quick: f64, slow: f64) {
        self.speed.retain(|p| p.0 < t - 1e-3);
        self.speed.push((t, quick, slow));
    }
    /// how slow slow is at this strength
    fn slow(&self, usual: f64) -> f64 {
        usual.powf((self.s as f64).max(0.05))
    }
    fn hits_in_secs(&self) -> Vec<f64> {
        self.hits.iter().map(|h| self.fps.secs(*h)).collect()
    }
}

impl Edit {
    /// in the order the library shows them
    pub const ALL: &'static [Edit] = &[
        Edit {
            key: "beat_zoom",
            name: "Beat zoom",
            hint: "Punches in on the beat, with a little shake",
            search: "punch pulse bounce kick amv phonk montage",
            goes: Goes::Beat,
            every: 1,
            shown: 0.03,
            make: |m| {
                let cam = m.effect("move", &[("zoom", 0.0), ("shake", 0.0), ("speed", 12.0)]);
                m.beat(cam, "zoom", 0.2 * m.s, 0.4);
                m.beat(cam, "shake", 0.018 * m.s, 0.3);
                m.beat(cam, "rush", 0.18 * m.s, 0.18);
                let split = m.effect("rgb_split", &[("distance", 0.0), ("lens", 0.6)]);
                m.beat(split, "distance", 0.018 * m.s, 0.3);
            },
        },
        Edit {
            key: "velocity",
            name: "Velocity",
            hint: "Fast, slow on the beat, and fast again",
            search: "speed ramp slow motion smooth twixtor amv montage edit",
            goes: Goes::Moment,
            every: 4,
            shown: 0.5,
            make: |m| {
                let slow = m.slow(0.28);
                let hold = (m.gap * 0.4).clamp(0.25, 0.8);
                m.pace(0.0, 1.0, 0.0);
                for h in m.hits_in_secs() {
                    m.pace(h - 0.14, 1.0, 0.0);
                    m.pace(h, 0.0, slow);
                    m.pace(h + hold, 0.0, slow);
                    m.pace(h + hold + 0.3, 1.0, 0.0);
                }
                let cam = m.effect("move", &[("zoom", 0.0), ("shake", 0.0)]);
                let s = m.s;
                m.at_hits(cam, "zoom", &[(-0.14, 0.0, QUICK), (0.1, 0.1 * s, SOFT), (hold, 0.14 * s, SOFT), (hold + 0.3, 0.0, LIN)]);
                m.at_hits(cam, "rush", &[(-0.3, 0.0, GROWS), (-0.04, 0.35 * s, FALLS), (0.12, 0.0, LIN)]);
            },
        },
        Edit {
            key: "heavy_hit",
            name: "Heavy hit",
            hint: "Almost stands still, then slams in with a flash",
            search: "impact slam freeze flash shake drop anime amv",
            goes: Goes::Moment,
            every: 4,
            shown: 0.52,
            make: |m| {
                let slow = m.slow(0.12);
                m.pace(0.0, 1.0, 0.0);
                for h in m.hits_in_secs() {
                    m.pace(h - 0.55, 1.0, 0.0);
                    m.pace(h - 0.4, 0.0, slow);
                    m.pace(h - 0.02, 0.0, slow);
                    m.pace(h, 1.3, 0.0);
                    m.pace(h + 0.3, 1.0, 0.0);
                }
                let s = m.s;
                let cam = m.effect("move", &[("zoom", 0.0), ("shake", 0.0), ("speed", 16.0)]);
                m.at_hits(cam, "zoom", &[(-0.5, 0.0, SOFT), (-0.04, 0.1 * s, LIN), (0.0, 0.5 * s, QUICK), (0.45, 0.0, LIN)]);
                m.at_hits(cam, "shake", &[(-0.04, 0.0, HOLD), (0.0, 0.05 * s, FALLS), (0.55, 0.0, LIN)]);
                m.at_hits(cam, "rush", &[(-0.04, 0.0, HOLD), (0.0, 0.6 * s, FALLS), (0.2, 0.0, LIN)]);
                let split = m.effect("rgb_split", &[("distance", 0.0), ("lens", 0.5)]);
                m.at_hits(split, "distance", &[(-0.04, 0.0, HOLD), (0.0, 0.03 * s, FALLS), (0.4, 0.0, LIN)]);
                let light = m.effect("colour", &[]);
                m.at_hits(light, "exposure", &[(-0.5, 0.0, SOFT), (-0.04, -0.5 * s, HOLD), (0.0, 3.2 * s, FALLS), (0.25, 0.0, LIN)]);
            },
        },
        Edit {
            key: "phonk",
            name: "Phonk",
            hint: "Dark and grainy, glows and shakes with the kick",
            search: "drift car bass kick contrast night gym edit",
            goes: Goes::Beat,
            every: 1,
            shown: 0.03,
            make: |m| {
                let s = m.s;
                let cam = m.effect("move", &[("zoom", 0.04), ("shake", 0.0), ("speed", 14.0)]);
                m.bass(cam, "shake", 0.022 * s);
                m.beat(cam, "zoom", 0.13 * s, 0.35);
                let split = m.effect("rgb_split", &[("distance", 0.003 * s), ("lens", 0.5)]);
                m.beat(split, "distance", 0.012 * s, 0.3);
                let look = m.effect(
                    "colour",
                    &[
                        ("exposure", -0.45 * s),
                        ("contrast", 0.65 * s),
                        ("saturation", -0.45 * s),
                        ("blacks", -0.25 * s),
                        ("tone_dark", 0.3 * s),
                        ("tone_light", 0.15 * s),
                    ],
                );
                m.colour(look, "dark", [0.05, 0.04, 0.16]);
                m.colour(look, "light", [1.0, 0.86, 0.9]);
                let glow = m.effect("glow", &[("amount", 0.1 * s), ("above", 0.72), ("radius", 0.09)]);
                m.beat(glow, "amount", 1.1 * s, 0.4);
                m.effect("vignette", &[("amount", 0.65 * s), ("size", 0.45)]);
                m.effect("grain", &[("amount", 0.4 * s), ("size", 1.4), ("colour", 0.1)]);
            },
        },
        Edit {
            key: "flashes",
            name: "Flashes",
            hint: "A flash of light on the beat. Fast ones are hard on some eyes",
            search: "strobe white light blink club rave party",
            goes: Goes::Beat,
            every: 1,
            shown: 0.06,
            make: |m| {
                let cam = m.effect("move", &[("zoom", 0.0), ("shake", 0.0)]);
                m.beat(cam, "zoom", 0.08 * m.s, 0.3);
                let light = m.effect("colour", &[]);
                m.beat(light, "exposure", 2.2 * m.s, 0.3);
                let glow = m.effect("glow", &[("amount", 0.0), ("radius", 0.18), ("above", 0.4)]);
                m.beat(glow, "amount", 1.2 * m.s, 0.4);
            },
        },
        Edit {
            key: "bass_shake",
            name: "Bass shake",
            hint: "Shakes as strong as the bass is loud",
            search: "sub 808 speaker low rumble dubstep drum",
            goes: Goes::Beat,
            every: 1,
            shown: 0.03,
            make: |m| {
                let cam = m.effect("move", &[("zoom", 0.03), ("shake", 0.0), ("speed", 15.0)]);
                m.bass(cam, "shake", 0.045 * m.s);
                m.bass(cam, "zoom", 0.1 * m.s);
                let split = m.effect("rgb_split", &[("distance", 0.0)]);
                m.bass(split, "distance", 0.015 * m.s);
            },
        },
        Edit {
            key: "glitch",
            name: "Glitch drop",
            hint: "The picture breaks on the beat and comes back",
            search: "digital broken datamosh error cyber rgb",
            goes: Goes::Beat,
            every: 2,
            shown: 0.06,
            make: |m| {
                let broken = m.effect("digital", &[("amount", 0.9), ("often", 1.0), ("size", 0.4), ("colours", 0.8), ("mix", 0.0)]);
                // longer all of it and then quickly gone
                m.beat(broken, "mix", 2.5 * m.s, 0.5);
                let cam = m.effect("move", &[("zoom", 0.0), ("shake", 0.0), ("speed", 20.0), ("blur", 0.2)]);
                m.beat(cam, "zoom", 0.18 * m.s, 0.35);
                m.beat(cam, "shake", 0.03 * m.s, 0.35);
                let split = m.effect("rgb_split", &[("distance", 0.0)]);
                m.beat(split, "distance", 0.035 * m.s, 0.4);
            },
        },
        Edit {
            key: "neon",
            name: "Neon pulse",
            hint: "Glowing outlines light up on the beat",
            search: "outline edges glow cyber trace light lines",
            goes: Goes::Beat,
            every: 1,
            shown: 0.06,
            make: |m| {
                let edges = m.effect("edges", &[("amount", 0.9), ("width", 0.002), ("kind", 2.0), ("mix", 0.0)]);
                m.beat(edges, "mix", 1.6 * m.s, 0.5);
                let glow = m.effect("glow", &[("amount", 0.0), ("radius", 0.06), ("above", 0.35)]);
                m.beat(glow, "amount", 1.6 * m.s, 0.5);
                let cam = m.effect("move", &[("zoom", 0.0), ("shake", 0.0)]);
                m.beat(cam, "zoom", 0.1 * m.s, 0.4);
            },
        },
        Edit {
            key: "comic",
            name: "Comic hit",
            hint: "Turns into a printed comic for a moment",
            search: "manga anime impact frame halftone cartoon pop art",
            goes: Goes::Moment,
            every: 4,
            shown: 0.62,
            make: |m| {
                let s = m.s;
                let hold = (0.4 + 0.15 * s as f64).min(m.gap * 0.5).max(0.2);
                // a few frames of ink first, before one sees what it is
                const INK: f64 = 0.1;
                let ink = m.effect("impact", &[("amount", 0.0), ("hits", 0.0)]);
                m.at_hits(ink, "amount", &[(-INK, 0.0, HOLD), (0.0, 1.0, HOLD), (INK, 0.0, HOLD)]);
                for (kind, much, values) in [
                    ("cartoon", 1.0, &[("lines", 1.0), ("steps", 4.0), ("vivid", 0.8), ("mix", 0.0)]),
                    ("halftone", 0.45, &[("size", 0.009), ("soft", 0.15), ("angle", 45.0), ("mix", 0.0)]),
                ] {
                    let id = m.effect(kind, values);
                    m.at_hits(id, "mix", &[(0.0, 0.0, HOLD), (INK, much, HOLD), (hold, 0.0, HOLD)]);
                }
                let cam = m.effect("move", &[("zoom", 0.0), ("shake", 0.0), ("speed", 18.0)]);
                m.at_hits(
                    cam,
                    "zoom",
                    &[
                        (-0.1, 0.0, HOLD),
                        (0.0, 0.55 * s, QUICK),
                        (hold * 0.6, 0.3 * s, HOLD),
                        (hold, 0.1 * s, QUICK),
                        (hold + 0.3, 0.0, LIN),
                    ],
                );
                m.at_hits(cam, "shake", &[(-0.1, 0.0, HOLD), (0.0, 0.03 * s, FALLS), (hold, 0.0, LIN)]);
                let lines = m.effect("speed_lines", &[("amount", 0.0), ("clear", 0.55)]);
                m.at_hits(lines, "amount", &[(0.0, 0.0, HOLD), (INK, 0.8 * s, HOLD), (hold, 0.0, HOLD)]);
            },
        },
        Edit {
            key: "highlight",
            name: "Highlight",
            hint: "Slows down, closes in and sends out a ring",
            search: "kill gaming headshot clutch moment sport goal slow motion",
            goes: Goes::Moment,
            every: 8,
            shown: 0.56,
            make: |m| {
                let (s, slow) = (m.s, m.slow(0.25));
                let hold = (m.gap * 0.45).clamp(0.3, 1.1);
                m.pace(0.0, 1.0, 0.0);
                for h in m.hits_in_secs() {
                    m.pace(h - 0.06, 1.0, 0.0);
                    m.pace(h + 0.04, 0.0, slow);
                    m.pace(h + hold, 0.0, slow);
                    m.pace(h + hold + 0.35, 1.0, 0.0);
                }
                let ring = m.effect("ripple", &[("height", 0.0), ("length", 0.35), ("fade", 0.3), ("light", 0.9), ("speed", 2.0)]);
                m.at_hits(ring, "height", &[(-0.05, 0.0, HOLD), (0.0, 0.05 * s, FALLS), (0.6, 0.0, LIN)]);
                let cam = m.effect("move", &[("zoom", 0.0), ("shake", 0.0)]);
                m.at_hits(cam, "zoom", &[(-0.05, 0.0, QUICK), (0.25, 0.3 * s, SOFT), (hold, 0.38 * s, SOFT), (hold + 0.35, 0.0, LIN)]);
                m.at_hits(cam, "shake", &[(-0.05, 0.0, HOLD), (0.0, 0.025 * s, FALLS), (0.35, 0.0, LIN)]);
                let light = m.effect("colour", &[]);
                m.at_hits(light, "exposure", &[(-0.05, 0.0, HOLD), (0.0, 2.0 * s, FALLS), (0.2, 0.0, LIN)]);
                m.at_hits(
                    light,
                    "saturation",
                    &[(0.0, 0.0, SOFT), (0.25, -0.55 * s, SOFT), (hold, -0.55 * s, SOFT), (hold + 0.35, 0.0, LIN)],
                );
                let dark = m.effect("vignette", &[("amount", 0.0), ("size", 0.4)]);
                m.at_hits(dark, "amount", &[(0.0, 0.0, SOFT), (0.25, 0.6 * s, SOFT), (hold, 0.6 * s, SOFT), (hold + 0.35, 0.0, LIN)]);
            },
        },
        Edit {
            key: "build_up",
            name: "Build-up",
            hint: "Closes in more and more until the beat lets go",
            search: "riser tension drop suspense trap",
            goes: Goes::Moment,
            every: 8,
            shown: 0.46,
            make: |m| {
                let s = m.s;
                let long = (m.gap * 0.8).min(2.5).min(m.hits.first().map_or(1.0, |h| m.fps.secs(*h)).max(0.1));
                let cam = m.effect("move", &[("zoom", 0.0), ("shake", 0.0), ("speed", 14.0)]);
                m.at_hits(cam, "zoom", &[(-long, 0.0, GROWS), (-0.04, 0.6 * s, HOLD), (0.0, 0.0, LIN)]);
                m.at_hits(cam, "shake", &[(-long, 0.0, GROWS), (-0.04, 0.03 * s, HOLD), (0.0, 0.0, LIN)]);
                m.at_hits(cam, "turn", &[(-long, 0.0, GROWS), (-0.04, -7.0 * s, HOLD), (0.0, 0.0, LIN)]);
                let light = m.effect("colour", &[]);
                m.at_hits(light, "saturation", &[(-long, 0.0, GROWS), (-0.04, -0.7 * s, HOLD), (0.0, 0.25 * s, SOFT), (0.8, 0.0, LIN)]);
                m.at_hits(light, "exposure", &[(-long, 0.0, GROWS), (-0.04, -0.7 * s, HOLD), (0.0, 3.0 * s, FALLS), (0.4, 0.0, LIN)]);
            },
        },
        Edit {
            key: "smooth_zoom",
            name: "Smooth zoom",
            hint: "Flies from one clip into the next. Put it on several at once",
            search: "transition seamless travel cut flow in out",
            goes: Goes::Ends,
            every: 1,
            shown: 0.92,
            make: |m| {
                let way = if m.nth % 2 == 0 { 1.0 } else { -1.0 };
                let (near, far) = (1.1 * m.s, -0.5 * m.s.min(1.15));
                // it comes in the way the one before it went
                let (from, to) = if way > 0.0 { (near, near) } else { (far, far) };
                let cam = m.effect("move", &[("zoom", 0.0), ("shake", 0.0)]);
                m.ends(cam, "zoom", 0, 0.5, from, to);
                m.ends(cam, "rush", 0, 0.35, 0.7 * m.s, 0.7 * m.s);
            },
        },
        Edit {
            key: "smooth_slide",
            name: "Smooth slide",
            hint: "Whips from one clip to the next. Put it on several at once",
            search: "whip pan transition swipe seamless travel cut",
            goes: Goes::Ends,
            every: 1,
            shown: 0.95,
            make: |m| {
                let cam = m.effect("move", &[("zoom", 0.0), ("shake", 0.0)]);
                let way = m.s.min(1.5);
                m.ends(cam, "place", 0, 0.45, 0.8 * way, -0.8 * way);
                let smear = m.effect("motion_blur", &[("length", 0.0)]);
                m.ends(smear, "length", 0, 0.38, 0.5 * m.s, 0.5 * m.s);
            },
        },
        Edit {
            key: "smooth_spin",
            name: "Smooth spin",
            hint: "Spins from one clip into the next. Put it on several at once",
            search: "rotate roll transition seamless travel cut",
            goes: Goes::Ends,
            every: 1,
            shown: 0.94,
            make: |m| {
                let cam = m.effect("move", &[("zoom", 0.0), ("shake", 0.0)]);
                m.ends(cam, "turn", 0, 0.5, -100.0 * m.s, 100.0 * m.s);
                m.ends(cam, "zoom", 0, 0.5, 0.35, 0.35);
                let smear = m.effect("spin_blur", &[("angle", 0.0)]);
                m.ends(smear, "angle", 0, 0.38, 38.0 * m.s, 38.0 * m.s);
            },
        },
        Edit {
            key: "dreamy",
            name: "Dreamy slow",
            hint: "Half as fast, soft and warm",
            search: "slow motion romantic wedding memory soft bloom aesthetic",
            goes: Goes::Whole,
            every: 1,
            shown: 0.5,
            make: |m| {
                let slow = m.slow(0.5);
                m.pace(0.0, 0.0, slow);
                let s = m.s;
                let len = m.c.len as f64;
                let cam = m.effect("move", &[("zoom", 0.0), ("shake", 0.004 * s), ("speed", 0.6), ("blur", 0.0)]);
                m.keys(cam, "zoom", 0, &[(0.0, 0.03, SOFT), (len, 0.03 + 0.09 * s, LIN)]);
                m.effect("bloom", &[("amount", 0.7 * s), ("above", 0.5), ("warm", 0.5), ("haze", 0.12 * s), ("radius", 0.35)]);
                let look = m.effect(
                    "colour",
                    &[
                        ("temperature", 0.14 * s),
                        ("contrast", 0.05 * s),
                        ("fade", 0.06 * s),
                        ("saturation", -0.08 * s),
                        ("tone_light", 0.2 * s),
                    ],
                );
                m.colour(look, "light", [1.0, 0.86, 0.74]);
                m.effect("vignette", &[("amount", 0.3 * s), ("size", 0.6), ("soft", 0.9)]);
            },
        },
        Edit {
            key: "old_camera",
            name: "Old camera",
            hint: "Worn film that flickers and won't sit still",
            search: "super 8 vintage retro film 70s memory vhs camcorder",
            goes: Goes::Whole,
            every: 1,
            shown: 0.4,
            make: |m| {
                let s = m.s;
                m.effect("move", &[("zoom", 0.02), ("shake", 0.006 * s), ("speed", 7.0), ("blur", 0.0)]);
                let look = m.effect(
                    "colour",
                    &[
                        ("contrast", 0.1 * s),
                        ("saturation", -0.25 * s),
                        ("temperature", 0.22 * s),
                        ("fade", 0.22 * s),
                        ("tone_dark", 0.45 * s),
                        ("tone_light", 0.4 * s),
                    ],
                );
                m.colour(look, "dark", [0.16, 0.07, 0.05]);
                m.colour(look, "light", [1.0, 0.87, 0.62]);
                m.drive(look, "exposure", 1.0, Source::Formula(format!("value + wiggle(9, {:.2})", 0.28 * s)));
                m.effect("leaks", &[("amount", 0.6 * s), ("reach", 0.45)]);
                m.effect("dust", &[("amount", 0.35 * s), ("size", 0.25)]);
                m.effect("vignette", &[("amount", 0.6 * s), ("size", 0.5)]);
                m.effect("grain", &[("amount", 0.5 * s), ("size", 2.0), ("colour", 0.15)]);
            },
        },
        Edit {
            key: "photo_move",
            name: "Photo move",
            hint: "Slow moves that bring a slideshow of photos to life",
            search: "ken burns slideshow pan zoom pictures album memories",
            goes: Goes::Whole,
            every: 1,
            shown: 0.05,
            make: |m| {
                let kind = [MotionKind::SlowIn, MotionKind::Pan, MotionKind::SlowOut, MotionKind::Pan][m.nth as usize % 4];
                let left = m.nth % 4 == 3;
                if let Some(loops) = m.motion(When::Loop, kind, 0.9) {
                    loops.ease = SOFT;
                    loops.side = if left { Side::Left } else { Side::Right };
                }
                let s = m.s;
                let far = (0.7 * m.fps.f64()).min(m.c.len as f64 * 0.4);
                let cam = m.effect("move", &[("zoom", 0.0), ("shake", 0.0)]);
                m.keys(cam, "zoom", 0, &[(0.0, 0.35 * s, QUICK), (far, 0.0, LIN)]);
                m.keys(cam, "rush", 0, &[(0.0, 0.4 * s, QUICK), (far * 0.8, 0.0, LIN)]);
            },
        },
        Edit {
            key: "card",
            name: "Floating card",
            hint: "A card that turns in front of its own blur",
            search: "3d tilt frame rounded photo showcase product",
            goes: Goes::Whole,
            every: 1,
            shown: 0.2,
            make: |m| {
                m.effect("backdrop", &[("radius", 0.1), ("dark", 0.4), ("vivid", 0.3)]);
                m.effect("rounded", &[]);
                m.effect("shadow", &[]);
                m.motion(When::Loop, MotionKind::Card, 1.0);
            },
        },
        Edit {
            key: "slam",
            name: "Title slam",
            hint: "For a title: slams in, shakes, and glows with the beat",
            search: "intro text logo impact trailer opener",
            goes: Goes::Beat,
            every: 1,
            shown: 0.16,
            make: |m| {
                // the moment `MotionKind::Slam` hits the ground
                let hit = Motion::new(MotionKind::Slam, m.fps).len as f64 * 0.35;
                let fps = m.fps.f64();
                m.motion(When::In, MotionKind::Slam, 1.3);
                m.motion(When::Loop, MotionKind::SlowIn, 0.35);
                m.motion(When::Out, MotionKind::Blur, 1.0);
                let s = m.s;
                let split = m.effect("rgb_split", &[("distance", 0.0)]);
                m.keys(split, "distance", 0, &[(hit - 1.0, 0.0, HOLD), (hit, 0.016 * s, FALLS), (hit + 0.5 * fps, 0.0, LIN)]);
                let glow = m.effect("glow", &[("amount", 0.3 * s), ("radius", 0.12), ("above", 0.5)]);
                m.beat(glow, "amount", 1.4 * s, 0.5);
            },
        },
    ];

    pub fn find(key: &str) -> Option<&'static Edit> {
        Edit::ALL.iter().find(|e| e.key == key)
    }
    pub fn found(words: &str) -> impl Iterator<Item = &'static Edit> {
        Edit::ALL.iter().filter(move |e| crate::lang::fits(words, &[e.name, e.search, "edit edits combo preset beat"]))
    }
    /// "every so many beats" changes something
    pub fn counts(&self) -> bool {
        matches!(self.goes, Goes::Beat | Goes::Moment)
    }
}

impl Clip {
    /// This value belongs to an effect that came with its edit, which goes on at the tempo of the project while no beats are known.
    pub(super) fn of_edit(&self, a: &Address) -> bool {
        matches!(a, Address::Effect(id, ..) if self.edit.is_some() && self.effect(*id).is_some_and(|e| e.edit))
    }
    /// Its effects are those of `from` now. What an edit did to its speed it remembers by itself.
    pub fn wear_like(&mut self, from: &Clip) {
        let before = self.edit.take().and_then(|w| w.before);
        self.edit = from.edit.clone().map(|w| Worn { before: None, ..w });
        if before.is_some() {
            self.edit.get_or_insert(Worn::bare()).before = before;
        }
    }
    /// everything an edit put on it but the speed
    fn undress(&mut self) -> usize {
        let at = self.effects.iter().position(|e| e.edit).unwrap_or(self.effects.len());
        let gone: BTreeSet<Id> = self.effects.iter().filter(|e| e.edit).map(|e| e.id).collect();
        self.effects.retain(|e| !e.edit);
        self.drives.retain(|d| match &d.what {
            Address::Effect(id, ..) | Address::Mask((id, _), ..) => !gone.contains(id),
            _ => true,
        });
        When::ALL.iter().for_each(|w| self.moves_mut(*w).retain(|m| !m.edit));
        at
    }
}

impl Project {
    /// clips an edit can go on
    pub fn can_wear(&self, c: &Clip) -> bool {
        !c.unseen() && (c.kind.drawn() || self.media_of(c).is_some_and(|m| m.video))
    }
    /// the sounds that were separated from a clip and still go with it
    fn twins(&self, id: Id) -> Vec<Id> {
        let Some(c) = self.clip(id).filter(|c| c.media().is_some()) else { return vec![] };
        let same = |o: &&Clip| o.id != id && o.kind == c.kind && (o.start, o.len) == (c.start, c.len) && o.src_in == c.src_in;
        let group = self.with_groups(&[id].into());
        group.iter().filter_map(|g| self.clip(*g)).filter(same).filter(|o| (o.speed, &o.ramp) == (c.speed, &c.ramp)).map(|o| o.id).collect()
    }

    /// Put an edit on these clips, in the place of the one they have on. Gives how many got it.
    pub fn put_edit(&mut self, ids: &BTreeSet<Id>, e: &Edit, strength: f32, every: u8) -> usize {
        let mut all: Vec<(i64, Id)> = ids.iter().filter_map(|id| self.clip(*id)).map(|c| (c.start, c.id)).collect();
        all.sort();
        let can = |p: &Project, id: Id| p.edit(id).is_some() && p.clip(id).is_some_and(|c| p.can_wear(c));
        all.retain(|(_, id)| can(self, *id));
        for (nth, (_, id)) in all.iter().enumerate() {
            self.dress_in(*id, e, strength, every, nth as u32);
        }
        all.len()
    }
    /// the same edit with other settings, each clip keeps its way
    pub fn change_edit(&mut self, ids: &BTreeSet<Id>, set: impl Fn(&mut Worn)) {
        for id in ids {
            let Some(mut w) = self.clip(*id).and_then(|c| c.edit.clone()) else { continue };
            set(&mut w);
            w.tidy();
            if let Some(e) = w.edit().filter(|_| self.edit(*id).is_some() && self.clip(*id).is_some_and(|c| self.can_wear(c))) {
                self.dress_in(*id, e, w.strength, w.every, w.nth);
            }
        }
    }

    fn dress_in(&mut self, id: Id, e: &Edit, strength: f32, every: u8, nth: u32) {
        let was = self.clip(id).and_then(|c| c.effects.iter().position(|e| e.edit));
        self.take_edit_off(&[id].into());
        let twins = self.twins(id);
        let (fps, every) = (self.fps, every.max(1));
        let gap = every as f64 * self.beat_length();
        let loud = self.tracks.iter().any(|t| self.hears(t) && t.clips.iter().any(|c| self.sounds(c)));
        let Some(c) = self.clip(id) else { return };
        let hits = self.hits(c, every);
        let mut new = c.clone();
        let at = was.unwrap_or(new.effects.len()).min(new.effects.len());
        let free = new.effects.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        let mut m = Make { c: &mut new, fps, s: strength, every, gap, hits, loud, nth, at, id: free, speed: vec![] };
        (e.make)(&mut m);
        let end = m.secs();
        let mut speed = std::mem::take(&mut m.speed);
        new.edit = Some(Worn { key: e.key.into(), strength, every, nth, before: None });
        speed.retain(|p| p.0 < end);
        if let Some(c) = self.clip_mut(id) {
            *c = new;
        }
        for id in twins.into_iter().chain([id]) {
            self.bend(id, &speed);
        }
        // the sound that goes along has nothing else of it
        let worn = self.clip(id).and_then(|c| c.edit.clone());
        for t in self.with_groups(&[id].into()).into_iter().filter(|t| *t != id) {
            if let (Some(c), Some(w)) = (self.clip_mut(t), &worn)
                && let Some(mine) = &mut c.edit
            {
                *mine = Worn { before: mine.before.take(), ..w.clone() };
            }
        }
    }

    /// seconds between two beats, of the music or else of the project
    fn beat_length(&self) -> f64 {
        self.tempo_of_music().map_or(60.0 / self.tempo.told(), |t| 60.0 / t.told())
    }

    /// the first moment at which the edit of a clip does something, in its frames
    pub fn first_moment(&self, id: Id) -> Option<i64> {
        let c = self.clip(id)?;
        let w = c.edit.as_ref().filter(|w| w.edit().is_some_and(|e| e.goes == Goes::Moment))?;
        self.hits(c, w.every).first().copied()
    }
    /// Beats were found: what happens on one goes there, with the strength it has.
    pub fn fit_edits(&mut self) {
        let waits = |c: &&Clip| c.edit.as_ref().and_then(|w| w.edit()).is_some_and(|e| e.goes == Goes::Moment);
        let ids = self.tracks.iter().flat_map(|t| &t.clips).filter(waits).map(|c| c.id).collect();
        self.change_edit(&ids, |_| {});
    }

    /// Every so many beats an edit begins with. In a fast song every second one: more than three flashes a second are dangerous to some.
    pub fn usual_every(&self, e: &Edit) -> u8 {
        if e.goes == Goes::Beat && self.beat_length() * (e.every as f64) < 1.0 / 3.0 { e.every * 2 } else { e.every }
    }

    /// Where something happens in a clip: on every so manieth beat, on one at least, or in its middle while no beats are known.
    pub(super) fn hits(&self, c: &Clip, every: u8) -> Vec<i64> {
        let (low, high) = (c.len * 12 / 100, c.len * 88 / 100);
        let inside = |n: usize| {
            let all = self.beat_frames(&BTreeSet::new(), n);
            all.range(c.start..c.end()).map(|b| b - c.start).filter(|b| (low..=high).contains(b)).collect::<Vec<_>>()
        };
        let apart = (self.fps.f64() * 0.9) as i64;
        let mut out: Vec<i64> = vec![];
        for b in inside(every as usize) {
            if out.last().is_none_or(|l| b - l >= apart) {
                out.push(b);
            }
        }
        if out.is_empty() {
            out = inside(1).into_iter().min_by_key(|b| (b - c.len / 2).abs()).into_iter().collect();
        }
        if out.is_empty() { vec![c.len / 2] } else { out }
    }

    /// Play the same part of the source with another speed at each moment, in the same length. `speed` as in `Make`.
    fn bend(&mut self, id: Id, speed: &[(f64, f64, f64)]) {
        let fps = self.fps;
        let Some(c) = self.clip(id) else { return };
        let Some(dur) = self.media_of(c).filter(|m| !m.still).map(|m| m.dur) else { return };
        let long = fps.secs(c.len);
        let (Some(first), Some(last)) = (speed.first(), speed.last()) else { return };
        // too short for anything one could see, or played by keys of its own
        if c.freeze || c.remapped() || c.len < 8 {
            return;
        }
        let mut all = speed.to_vec();
        all.insert(0, (0.0, first.1, first.2));
        all.push((long, last.1, last.2));
        all.dedup_by(|b, a| b.0 - a.0 < 1e-3);
        let part = c.part(fps);
        let (from, to) = (part.0.clamp(0.0, dur), part.1.clamp(0.0, dur));
        let usual = (to - from) / long;
        let sum = |k: fn(&(f64, f64, f64)) -> f64| all.windows(2).map(|w| (k(&w[0]) + k(&w[1])) / 2.0 * (w[1].0 - w[0].0)).sum::<f64>();
        let (quick, slow) = (sum(|p| p.1), sum(|p| p.2));
        // so quick that in the end as much was seen as before
        let fast = if quick > 1e-6 { ((long - slow) / quick).clamp(1.0, 12.0) } else { 0.0 };
        let v = |p: &(f64, f64, f64)| ((p.1 * fast + p.2) * usual).clamp(SLOWEST, FASTEST);
        if c.reverse {
            all.iter_mut().for_each(|p| p.0 = long - p.0);
            all.reverse();
        }
        let mut at = from;
        let mut points = vec![];
        for (i, p) in all.iter().enumerate() {
            points.push(Point { at, v: v(p), ease: Ease::InOut });
            at += all.get(i + 1).map_or(0.0, |n| (v(p) + v(n)) / 2.0 * (n.0 - p.0));
        }
        let Some(c) = self.clip_mut(id) else { return };
        let was = c.clone();
        let mut ramp = Ramp { points, keep: true };
        ramp.tidy();
        let before = Played {
            src_in: c.src_in,
            speed: c.speed,
            ramp: c.ramp.take(),
            between: c.between,
            len: c.len,
            done: c.done,
            first: from,
            marks: c.marks.clone(),
        };
        (c.src_in, c.speed, c.ramp) = (from, 1.0, Some(ramp));
        if c.between == Between::Repeat {
            c.between = Between::Flow;
        }
        c.keep_marks(&was, fps);
        match &mut c.edit {
            Some(w) => w.before = Some(before),
            None => c.edit = Some(Worn { before: Some(before), ..Worn::bare() }),
        }
    }

    /// Take exactly what their edits added off these clips, and off the sounds that go with them.
    pub fn take_edit_off(&mut self, ids: &BTreeSet<Id>) -> usize {
        let mut n = 0;
        for id in ids {
            if self.edit(*id).is_none() {
                continue;
            }
            let twins: Vec<Id> = self.twins(*id).into_iter().filter(|t| self.clip(*t).is_some_and(|c| c.edit.is_some())).collect();
            let Some(c) = self.clip_mut(*id) else { continue };
            c.undress();
            let worn = c.edit.take();
            n += worn.is_some() as usize;
            let mut back = vec![(*id, worn)];
            back.extend(twins.into_iter().filter_map(|t| Some((t, self.clip_mut(t)?.edit.take()))));
            for (id, worn) in back {
                if let Some(b) = worn.and_then(|w| w.before) {
                    self.unbend(id, b);
                }
            }
        }
        n
    }

    /// Play it as it was before the edit, with the trims, the speed and the slips it got since.
    fn unbend(&mut self, id: Id, b: Played) {
        let fps = self.fps;
        let Some(dur) = self.clip(id).and_then(|c| self.media_of(c)).map(|m| m.dur) else { return };
        let Some(c) = self.clip_mut(id) else { return };
        let was = c.clone();
        // somebody has given it keys of the time or another speed since
        let Some(ramp) = was.ramp.as_ref().filter(|_| !was.freeze && !was.remapped()) else {
            if !was.freeze && !was.remapped() {
                c.between = b.between;
            }
            return;
        };
        let mut old = Clip {
            reverse: was.reverse,
            src_in: b.src_in,
            speed: b.speed,
            ramp: b.ramp,
            done: b.done,
            ..Clip::new(0, was.kind.clone(), 0, b.len)
        };
        let slip = ramp.points[0].at - b.first;
        if slip.abs() > 1e-9 {
            old.move_source(slip);
        }
        let head = (was.done - b.done).min(old.len - 1);
        if head != 0 {
            old.shift_head(head, fps);
        }
        if old.len != was.len {
            old.set_tail(was.len, fps);
        }
        // never behind the end of its file
        let over = old.run(fps.secs(was.len)) - dur;
        if over > fps.secs(1) {
            old.move_source(-over.min(old.src_in));
            let (has, needs) = (dur - old.src_in, old.run(fps.secs(was.len)) - old.src_in);
            if has < needs && has > 0.0 {
                old.speed = (old.speed * has / needs).max(SLOWEST);
            }
        }
        (c.src_in, c.speed, c.ramp, c.between) = (old.src_in, old.speed, old.ramp, b.between);
        c.settle_source();
        c.keep_marks(&was, fps);
        // there and back again some of them would be a frame off
        for m in &mut c.marks {
            let same = b.marks.iter().filter(|x| (&x.name, x.color) == (&m.name, m.color)).find(|x| (x.t - head - m.t).abs() <= 2);
            m.t = same.map_or(m.t, |x| x.t - head);
        }
    }
}
