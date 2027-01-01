use super::ease::bounce;
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};

/// where a clip comes from, or goes to when it leaves
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Side {
    Left,
    Right,
    Up,
    Down,
}

impl Side {
    pub fn vec(self) -> [f32; 2] {
        match self {
            Side::Left => [-1.0, 0.0],
            Side::Right => [1.0, 0.0],
            Side::Up => [0.0, -1.0],
            Side::Down => [0.0, 1.0],
        }
    }
    /// 1 for right and down
    fn sign(self) -> f32 {
        self.vec()[0] + self.vec()[1]
    }
    fn flat(self) -> bool {
        matches!(self, Side::Left | Side::Right)
    }
}

/// The ready-made animations. Saved by name, so a name never changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum MotionKind {
    Fade,
    Rise,
    Slide,
    Overshoot,
    Whip,
    ZoomIn,
    ZoomOut,
    Pop,
    Slam,
    Spin,
    Roll,
    Drop,
    Swing,
    Stretch,
    Flip,
    Unfold,
    Wipe,
    Curtain,
    Iris,
    SwitchOn,
    Blur,
    Pixels,
    Glitch,
    Shake,
    Flicker,
    Typewriter,
    LettersRise,
    LettersPop,
    LettersGather,
    Pulse,
    Float,
    Wiggle,
    Handheld,
    Drift,
    Sway,
    Turn,
    Tilt,
    Carousel,
    Hop,
    Jelly,
    Heartbeat,
    Breathe,
    Neon,
    Static,
    Wave,
    Jitter,
    SlowIn,
    SlowOut,
    Pan,
    Beat,
    Walk,
    Quake,
    Ticker,
    LettersBounce,
    Scramble,
    Counter,
    Credits,
    Rush,
    Whirl,
    Elastic,
    Door,
    Tumble,
    FlyIn,
    Hang,
    Steps,
    Blinds,
    Dissolve,
    LettersBlur,
    LettersFlip,
    LettersSlam,
    LettersHang,
    LettersGlitch,
    Cursor,
    Kick,
    StepsIn,
    Rock,
    Orbit,
    Paper,
    Card,
    Highlight,
    LettersPulse,
}

pub struct MotionInfo {
    pub name: &'static str,
    pub secs: f64,
    pub ease: Ease,
    /// the first one is the default, empty when there is no direction
    pub sides: &'static [Side],
    /// strength changes something
    pub strong: bool,
    /// easing changes something
    pub eased: bool,
    /// does something to single letters, only for text
    pub letters: bool,
}

const OUT: fn(Curve) -> Ease = |c| Ease::Curve(c, Dir::Out);
const SOFT: Ease = Ease::Curve(Curve::Sine, Dir::InOut);

impl MotionKind {
    pub const IN: [MotionKind; 48] = {
        use MotionKind::*;
        [
            Fade,
            Rise,
            Slide,
            Overshoot,
            Whip,
            ZoomIn,
            ZoomOut,
            Rush,
            Pop,
            Elastic,
            Slam,
            Spin,
            Whirl,
            Roll,
            Drop,
            Tumble,
            Swing,
            Hang,
            Stretch,
            Flip,
            FlyIn,
            Unfold,
            Door,
            Wipe,
            Curtain,
            Blinds,
            Iris,
            Dissolve,
            SwitchOn,
            Blur,
            Pixels,
            Glitch,
            Shake,
            Flicker,
            Steps,
            Typewriter,
            Cursor,
            LettersRise,
            LettersBlur,
            LettersPop,
            LettersFlip,
            LettersSlam,
            LettersGather,
            LettersBounce,
            LettersHang,
            LettersGlitch,
            Scramble,
            Counter,
        ]
    };
    pub const LOOP: [MotionKind; 33] = {
        use MotionKind::*;
        [
            SlowIn,
            SlowOut,
            Pan,
            Beat,
            Kick,
            StepsIn,
            Pulse,
            Float,
            Wiggle,
            Paper,
            Handheld,
            Walk,
            Quake,
            Drift,
            Orbit,
            Sway,
            Rock,
            Turn,
            Tilt,
            Card,
            Carousel,
            Hop,
            Jelly,
            Heartbeat,
            Breathe,
            Neon,
            Static,
            Wave,
            LettersPulse,
            Highlight,
            Jitter,
            Ticker,
            Credits,
        ]
    };

    /// Goes over the clip once, from its start to its end.
    pub fn whole(self) -> bool {
        use MotionKind::*;
        matches!(self, SlowIn | SlowOut | Pan | Credits | Highlight)
    }

    /// Every so manieth round looks the same: some go left and then right.
    pub fn rounds(self) -> i64 {
        match self {
            MotionKind::Kick => 2,
            MotionKind::StepsIn => 4,
            _ => 1,
        }
    }

    /// So quick that it is blurred the way a camera does it, also when nobody has switched motion blur on.
    fn swift(self) -> bool {
        use MotionKind::*;
        matches!(self, Rush | Whirl | Elastic | Door | Tumble | FlyIn | Hang | StepsIn | LettersSlam | LettersFlip)
    }

    pub fn info(self) -> MotionInfo {
        use Curve::*;
        use Side::*;
        const NONE: &[Side] = &[];
        const ANY: &[Side] = &[Left, Right, Up, Down];
        const BELOW: &[Side] = &[Down, Up, Left, Right];
        const ABOVE: &[Side] = &[Up, Down, Left, Right];
        const FLAT: &[Side] = &[Left, Right];
        const CLOCK: &[Side] = &[Right, Left];
        const ASIDE: &[Side] = &[Right, Left, Up, Down];
        const AXIS: &[Side] = &[Left, Up];
        let (name, secs, ease, sides, strong) = match self {
            MotionKind::Fade => ("Fade", 0.5, SOFT, NONE, false),
            MotionKind::Rise => ("Rise", 0.7, OUT(Quint), BELOW, true),
            MotionKind::Slide => ("Slide", 0.7, OUT(Quint), ANY, false),
            MotionKind::Overshoot => ("Overshoot", 0.7, Ease::Linear, ANY, true),
            MotionKind::Whip => ("Whip", 0.5, OUT(Expo), ANY, true),
            MotionKind::ZoomIn => ("Zoom in", 0.6, OUT(Quint), NONE, true),
            MotionKind::ZoomOut => ("Zoom out", 0.6, OUT(Quint), NONE, true),
            MotionKind::Pop => ("Pop", 0.45, Ease::Linear, NONE, true),
            MotionKind::Slam => ("Slam", 0.7, Ease::Linear, NONE, true),
            MotionKind::Spin => ("Spin", 0.8, OUT(Quint), FLAT, true),
            MotionKind::Roll => ("Roll", 0.9, OUT(Cubic), ANY, true),
            MotionKind::Drop => ("Drop", 1.0, Ease::Linear, ABOVE, true),
            MotionKind::Swing => ("Swing", 1.4, Ease::Linear, FLAT, true),
            MotionKind::Stretch => ("Stretch", 0.8, Ease::Linear, AXIS, true),
            MotionKind::Flip => ("Flip", 0.7, OUT(Back), ANY, false),
            MotionKind::Unfold => ("Unfold", 0.8, OUT(Cubic), ANY, false),
            MotionKind::Wipe => ("Wipe", 0.7, SOFT, ANY, true),
            MotionKind::Curtain => ("Curtain", 0.7, SOFT, AXIS, true),
            MotionKind::Iris => ("Iris", 0.8, SOFT, NONE, true),
            MotionKind::SwitchOn => ("Switch on", 0.6, OUT(Cubic), NONE, false),
            MotionKind::Blur => ("Blur", 0.7, SOFT, NONE, true),
            MotionKind::Pixels => ("Pixels", 0.7, Ease::Linear, NONE, true),
            MotionKind::Glitch => ("Glitch", 0.6, Ease::Linear, NONE, true),
            MotionKind::Shake => ("Shake", 0.7, Ease::Linear, NONE, true),
            MotionKind::Flicker => ("Flicker", 0.8, Ease::Linear, NONE, false),
            MotionKind::Typewriter => ("Typewriter", 1.2, Ease::Linear, NONE, false),
            MotionKind::LettersRise => ("Letters rise", 1.0, OUT(Quint), BELOW, true),
            MotionKind::LettersPop => ("Letters pop", 1.0, OUT(Back), NONE, false),
            MotionKind::LettersGather => ("Letters fly", 1.2, OUT(Quint), NONE, true),
            MotionKind::Pulse => ("Pulse", 1.0, SOFT, NONE, true),
            MotionKind::Float => ("Float", 3.0, SOFT, NONE, true),
            MotionKind::Wiggle => ("Wiggle", 3.0, Ease::Linear, NONE, true),
            MotionKind::Handheld => ("Handheld", 8.0, Ease::Linear, NONE, true),
            MotionKind::Drift => ("Drift", 14.0, SOFT, ANY, true),
            MotionKind::Sway => ("Swing", 2.4, SOFT, NONE, true),
            MotionKind::Turn => ("Spin", 4.0, Ease::Linear, CLOCK, false),
            MotionKind::Tilt => ("Tilt", 4.0, SOFT, AXIS, true),
            MotionKind::Carousel => ("Carousel", 3.0, Ease::Linear, ANY, false),
            MotionKind::Hop => ("Bounce", 0.8, Ease::Linear, NONE, true),
            MotionKind::Jelly => ("Jelly", 1.2, Ease::Linear, NONE, true),
            MotionKind::Heartbeat => ("Heartbeat", 1.2, Ease::Linear, NONE, true),
            MotionKind::Breathe => ("Breathe", 2.0, SOFT, NONE, true),
            MotionKind::Neon => ("Flicker", 2.0, Ease::Linear, NONE, true),
            MotionKind::Static => ("Glitch", 2.5, Ease::Linear, NONE, true),
            MotionKind::SlowIn => ("Slow zoom in", 5.0, Ease::Linear, NONE, true),
            MotionKind::SlowOut => ("Slow zoom out", 5.0, Ease::Linear, NONE, true),
            MotionKind::Pan => ("Slow pan", 5.0, SOFT, ASIDE, true),
            MotionKind::Beat => ("Beat", 0.5, Ease::Linear, NONE, true),
            MotionKind::Walk => ("Walking", 1.1, Ease::Linear, NONE, true),
            MotionKind::Quake => ("Earthquake", 2.0, Ease::Linear, NONE, true),
            MotionKind::Wave => ("Wave", 1.6, Ease::Linear, NONE, true),
            MotionKind::Jitter => ("Jitter", 1.0, Ease::Linear, NONE, true),
            MotionKind::Ticker => ("Ticker", 8.0, Ease::Linear, ANY, false),
            MotionKind::LettersBounce => ("Letters bounce", 1.6, Ease::Linear, ABOVE, true),
            MotionKind::Scramble => ("Scramble", 1.6, Ease::Linear, NONE, false),
            MotionKind::Counter => ("Counter", 2.0, OUT(Cubic), NONE, false),
            MotionKind::Credits => ("Credits", 10.0, Ease::Linear, ABOVE, false),
            MotionKind::Rush => ("Rush in", 0.5, OUT(Expo), NONE, true),
            MotionKind::Whirl => ("Whirl", 0.7, OUT(Expo), FLAT, true),
            MotionKind::Elastic => ("Elastic", 1.0, Ease::Linear, NONE, true),
            MotionKind::Door => ("Swing in 3D", 1.3, Ease::Linear, FLAT, true),
            MotionKind::Tumble => ("Tumble", 0.9, OUT(Quart), ABOVE, true),
            MotionKind::FlyIn => ("Fly in 3D", 0.9, OUT(Quint), FLAT, true),
            MotionKind::Hang => ("Hang", 1.6, Ease::Linear, FLAT, true),
            MotionKind::Steps => ("Cut-out", 0.5, Ease::Linear, FLAT, true),
            MotionKind::Blinds => ("Blinds", 0.7, SOFT, AXIS, false),
            MotionKind::Dissolve => ("Dissolve", 0.9, Ease::Linear, NONE, false),
            MotionKind::LettersBlur => ("Letters blur", 1.0, OUT(Cubic), ASIDE, true),
            MotionKind::LettersFlip => ("Letters flip", 1.0, OUT(Back), NONE, false),
            MotionKind::LettersSlam => ("Letters slam", 0.9, Ease::Curve(Cubic, Dir::In), NONE, true),
            MotionKind::LettersHang => ("Letters hang", 1.6, Ease::Linear, NONE, true),
            MotionKind::LettersGlitch => ("Letters glitch", 0.9, Ease::Linear, NONE, true),
            MotionKind::Cursor => ("With cursor", 1.4, Ease::Linear, NONE, false),
            MotionKind::Kick => ("Headbang", 0.5, Ease::Linear, NONE, true),
            MotionKind::StepsIn => ("Zoom in steps", 0.5, Ease::Linear, NONE, true),
            MotionKind::Rock => ("Rocking", 2.0, SOFT, NONE, true),
            MotionKind::Orbit => ("Circle", 3.0, Ease::Linear, CLOCK, true),
            MotionKind::Paper => ("Stop motion", 1.0, Ease::Linear, NONE, true),
            MotionKind::Card => ("Turning card", 5.0, SOFT, AXIS, true),
            MotionKind::Highlight => ("Word by word", 5.0, Ease::Linear, NONE, true),
            MotionKind::LettersPulse => ("Letter wave", 1.6, Ease::Linear, NONE, true),
        };
        use MotionKind::*;
        let eased =
            !matches!(self, Wiggle | Handheld | Beat | Walk | Quake | Hop | Jelly | Heartbeat | Neon | Static | Wave | Jitter | Credits)
                && !matches!(self, Kick | StepsIn | Orbit | Paper | Highlight | LettersPulse);
        let letters =
            matches!(self, Typewriter | LettersRise | LettersPop | LettersGather | LettersBounce | Scramble | Counter | Wave | Jitter)
                || matches!(
                    self,
                    LettersBlur | LettersFlip | LettersSlam | LettersHang | LettersGlitch | Cursor | Highlight | LettersPulse
                );
        MotionInfo { name, secs, ease, sides, strong, eased, letters }
    }
}

/// One ready-made animation on a clip.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Motion {
    pub kind: MotionKind,
    /// frames, for a loop the time until it starts over
    pub len: i64,
    pub ease: Ease,
    /// 1 is the normal look, 0 to 2
    pub strength: f32,
    pub side: Side,
    /// frames a loop has already done when the clip starts
    #[serde(default)]
    pub done: i64,
    /// what random motion comes from, 0 takes the id of the clip
    #[serde(default)]
    pub seed: Id,
    /// frames it begins later than it could, for an out animation frames it is over earlier
    #[serde(default)]
    pub wait: i64,
    /// a loop starts over with every so manieth beat of the music, 0 when it does not care
    #[serde(default)]
    pub beat: u8,
    /// or it goes by what is heard, `beat` does not count then
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listen: Option<Listen>,
    /// Of a ticker: from the end of one copy to the beginning of the next, as a part of the picture. With 1 there is only one.
    #[serde(default = "all_of_it", skip_serializing_if = "is_all")]
    pub gap: f32,
    /// what moves as one, when it is letters
    #[serde(default, skip_serializing_if = "Each::is_letter")]
    pub each: Each,
    /// where a counter begins
    #[serde(default, skip_serializing_if = "is_zero")]
    pub from: f64,
    /// it came with an edit and goes with it, see edits.rs
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub edit: bool,
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}
fn all_of_it() -> f32 {
    1.0
}
fn is_all(gap: &f32) -> bool {
    *gap == 1.0
}

impl Motion {
    pub fn new(kind: MotionKind, fps: Fps) -> Motion {
        let i = kind.info();
        let len = ((i.secs * fps.f64()).round() as i64).max(1);
        Motion {
            kind,
            len,
            ease: i.ease,
            strength: 1.0,
            side: i.sides.first().copied().unwrap_or(Side::Left),
            done: 0,
            seed: 0,
            wait: 0,
            beat: (kind == MotionKind::Beat) as u8,
            listen: None,
            gap: 1.0,
            each: if matches!(kind, MotionKind::Highlight | MotionKind::LettersSlam) { Each::Word } else { Each::Letter },
            from: 0.0,
            edit: false,
        }
    }

    /// An older rustcut can not read it, or shows something else.
    pub(super) fn is_new(&self) -> bool {
        use MotionKind::*;
        matches!(self.kind, LettersBounce | Scramble | Counter | Credits) || self.each != Each::Letter
    }

    /// It came after `WRITES`, and an older rustcut can not read it.
    pub(super) fn is_newest(&self) -> bool {
        self.kind as u8 >= MotionKind::Rush as u8
    }

    /// rounds a loop has done at frame `t` of its clip
    fn round(&self, t: f64) -> f64 {
        (t + (self.done - self.wait) as f64) / self.len.max(1) as f64
    }

    pub(super) fn tidy(&mut self) {
        self.len = self.len.clamp(1, FAR);
        self.done = self.done.clamp(-FAR, FAR);
        self.wait = self.wait.clamp(0, FAR);
        self.beat = self.beat.min(64);
        self.strength = self.strength.clamp(0.0, 2.0);
        self.gap = self.gap.clamp(0.0, 1.0);
        self.from = if self.from.is_finite() { self.from.clamp(-1e12, 1e12) } else { 0.0 };
        self.ease.tidy();
        self.listen.iter_mut().for_each(|l| l.tidy());
    }
}

/// What the animations do to a clip, or to one letter of it, at one moment.
/// Nothing in here is in pixels, so every size of the picture looks the same.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pose {
    /// fractions of the canvas, of the font size for a letter
    pub shift: [f32; 2],
    /// 1 is just outside the canvas on `side`
    pub travel: f32,
    /// parts of a round of a ticker: the way on `side` to where the copy before was
    pub through: f32,
    /// of a ticker: its `gap`, and how many rounds it has done
    pub row: Option<(f32, i64)>,
    /// from outside to outside: frames it has been on its way, and how many it has
    pub roll: Option<[f32; 2]>,
    pub side: Side,
    pub scale: [f32; 2],
    /// degrees
    pub turn: f32,
    /// degrees out of the picture, around the upright and the level axis
    pub tilt: [f32; 2],
    /// the point that stays in place, 0 to 1 in the visible part. None is the anchor.
    pub pivot: Option<[f32; 2]>,
    pub alpha: f32,
    /// visible part, l t r b
    pub mask: [f32; 4],
    /// radius of a round opening, 1 reaches the corners
    pub iris: f32,
    /// soft edge of both, as a part of the clip
    pub soft: f32,
    // the rest is in canvas heights
    pub blur: [f32; 2],
    pub split: [f32; 2],
    pub block: f32,
    pub slice: f32,
    pub seed: f32,
    /// a pattern that opens: 1 upright blinds, 2 level ones, 3 grains. Then how far it is open, 0 to 1
    pub pattern: [f32; 2],
}

impl Pose {
    pub const REST: Pose = Pose {
        shift: [0.0; 2],
        travel: 0.0,
        through: 0.0,
        row: None,
        roll: None,
        side: Side::Left,
        scale: [1.0; 2],
        turn: 0.0,
        tilt: [0.0; 2],
        pivot: None,
        alpha: 1.0,
        mask: [-9.0, -9.0, 9.0, 9.0],
        iris: 9.0,
        soft: 0.0,
        blur: [0.0; 2],
        split: [0.0; 2],
        block: 0.0,
        slice: 0.0,
        seed: 0.0,
        pattern: [0.0; 2],
    };
}

/// same input, same number from 0 to 1, on every machine
pub(super) fn random(seed: u64, n: i64) -> f32 {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (n as u64).wrapping_mul(0xD1B5_4A32_D192_ED03);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((x ^ (x >> 31)) >> 40) as f32 / (1u64 << 24) as f32
}

/// -1 to 1
fn jump(seed: u64, n: i64) -> f32 {
    random(seed, n) * 2.0 - 1.0
}

/// Smooth random motion from -1 to 1 that is back where it began after 1. `waves` sets how busy it is.
fn noise(seed: u64, n: i64, u: f32, waves: &[f32]) -> f32 {
    let wave = |(i, w): (usize, &f32)| (TAU * (u * w + random(seed, n * 16 + i as i64))).sin() / (i + 1) as f32;
    let top: f32 = (1..=waves.len()).map(|i| 1.0 / i as f32).sum();
    waves.iter().enumerate().map(wave).sum::<f32>() / top
}

/// 0 to 1 over the first part of the way
fn ramp(x: f32, until: f32) -> f32 {
    Ease::InOut.at(x / until)
}

/// 0, up to 1 and back
fn there_and_back(u: f32) -> f32 {
    1.0 - (2.0 * u.rem_euclid(1.0) - 1.0).abs()
}

fn back(x: f32, over: f32) -> f32 {
    1.0 + (over + 1.0) * (x - 1.0).powi(3) + over * (x - 1.0).powi(2)
}

impl Motion {
    /// `x` goes from 0, gone, to 1, the untouched clip. Leaving plays the same way backwards.
    fn enter(&self, x: f32, secs: f32, seed: u64) -> Pose {
        if x >= 1.0 {
            return Pose::REST;
        }
        let mut p = Pose { side: self.side, ..Pose::REST };
        let s = self.strength;
        let e = self.ease.at(x);
        let t = e.clamp(0.0, 1.0);
        let left = 1.0 - e;
        let [dx, dy] = self.side.vec();
        let turn = self.side.sign();
        match self.kind {
            MotionKind::Fade => p.alpha = e,
            MotionKind::Rise => {
                p.shift = [dx * 0.12 * s * left, dy * 0.12 * s * left];
                p.alpha = ramp(x, 0.5);
            }
            MotionKind::Slide => p.travel = left,
            MotionKind::Overshoot => p.travel = 1.0 - back(t, 1.7 * s),
            MotionKind::Whip => {
                p.travel = left;
                let speed = (self.ease.at(x + 0.02) - self.ease.at(x - 0.02)).abs() / 0.04;
                let b = (speed * 0.03 * s).min(0.12);
                p.blur = [dx.abs() * b, dy.abs() * b];
            }
            MotionKind::ZoomIn => {
                p.scale = [(1.0 - 0.5 * s * left).max(0.0); 2];
                p.alpha = ramp(x, 0.4);
            }
            MotionKind::ZoomOut => {
                p.scale = [1.0 + 0.5 * s * left; 2];
                p.alpha = ramp(x, 0.4);
            }
            MotionKind::Pop => {
                p.scale = [back(t, 3.0 * s).max(0.0); 2];
                p.alpha = ramp(x, 0.2);
            }
            MotionKind::Slam => {
                const HIT: f32 = 0.35;
                let fall = (t / HIT).min(1.0);
                let far = 1.0 - fall.powf(2.5);
                let calm = ((1.0 - t) / (1.0 - HIT)).min(1.0).powi(3) * (t >= HIT) as u8 as f32;
                let big = if t < HIT { 1.0 } else { calm };
                p.scale = [1.0 + 2.0 * s * far + 0.05 * s * big; 2];
                p.shift = [0, 1].map(|n| 0.022 * s * calm * noise(seed, n, t, &[7.0, 11.0]));
                p.turn = 1.6 * s * calm * noise(seed, 2, t, &[6.0, 9.0]);
                p.alpha = ramp(fall, 0.8);
                p.blur = [0.02 * s * far * fall; 2];
            }
            MotionKind::Spin => {
                p.turn = turn * 180.0 * s * left;
                p.scale = [(1.0 - 0.7 * left).max(0.0); 2];
                p.alpha = ramp(x, 0.3);
            }
            MotionKind::Roll => {
                p.travel = left;
                p.turn = turn * 360.0 * s * left;
            }
            MotionKind::Drop => {
                p.travel = 1.0 - bounce(t);
                self.hit(&mut p, t, 0.16 * s);
            }
            MotionKind::Swing => {
                p.pivot = Some([0.5, 0.0]);
                p.turn = turn * 65.0 * s * (t * PI * 5.0).cos() * (1.0 - t).powi(2);
                p.alpha = ramp(x, 0.15);
            }
            MotionKind::Stretch => {
                let k = (0.75 * s * (t * PI * 4.0).cos() * (1.0 - t).powi(2)).exp();
                p.scale = if self.side.flat() { [k, 1.0 / k] } else { [1.0 / k, k] };
                p.alpha = ramp(x, 0.15);
            }
            MotionKind::Flip => {
                p.tilt = if self.side.flat() { [turn * 88.0 * left, 0.0] } else { [0.0, turn * 88.0 * left] };
                p.alpha = ramp(x, 0.12);
            }
            MotionKind::Unfold => {
                p.tilt = if self.side.flat() { [-turn * 88.0 * left, 0.0] } else { [0.0, -turn * 88.0 * left] };
                p.pivot = Some([0.5 + dx * 0.5, 0.5 + dy * 0.5]);
                p.alpha = ramp(x, 0.12);
            }
            MotionKind::Wipe => {
                p.soft = 0.12 * s;
                let edge = e * (1.0 + p.soft) - p.soft / 2.0;
                match self.side {
                    Side::Left => p.mask[2] = edge,
                    Side::Right => p.mask[0] = 1.0 - edge,
                    Side::Up => p.mask[3] = edge,
                    Side::Down => p.mask[1] = 1.0 - edge,
                }
            }
            MotionKind::Curtain => {
                p.soft = 0.06 * s;
                let half = e * (0.5 + p.soft) - p.soft / 2.0;
                let (a, b) = (0.5 - half, 0.5 + half);
                p.mask = if self.side.flat() { [a, -9.0, b, 9.0] } else { [-9.0, a, 9.0, b] };
            }
            MotionKind::Iris => {
                p.soft = 0.06 * s;
                p.iris = e * (1.0 + p.soft) - p.soft / 2.0;
            }
            MotionKind::SwitchOn => {
                let line = self.ease.at(x / 0.45);
                let open = self.ease.at((x - 0.4) / 0.6);
                p.scale = [line, 0.03 + 0.97 * open];
            }
            MotionKind::Blur => {
                p.blur = [(0.07 * s * left).max(0.0); 2];
                p.scale = [1.0 + 0.06 * s * left; 2];
                p.alpha = ramp(x, 0.4);
            }
            MotionKind::Pixels => {
                p.block = 0.16 * s * 0.5f32.powf((t * 6.0).floor());
                p.alpha = ramp(x, 0.25);
            }
            MotionKind::Glitch => p = self.glitch(p, 1.0 - t, (t * (secs * 15.0).round().max(4.0)) as i64, seed),
            MotionKind::Shake => {
                let k = s * (1.0 - t).powi(2);
                let waves = [(secs * 9.0).round().max(1.0), (secs * 14.0).round().max(2.0)];
                p.shift = [0.05 * k * noise(seed, 0, t, &waves), 0.05 * k * noise(seed, 1, t, &waves)];
                p.turn = 7.0 * k * noise(seed, 2, t, &waves);
                p.scale = [1.0 + 0.1 * k; 2];
                p.alpha = ramp(x, 0.15);
            }
            MotionKind::Flicker => {
                let slot = (t * (secs * 18.0).round().max(6.0)) as i64;
                let on = random(seed, slot) < 0.2 + 0.9 * t;
                p.alpha = if on { 0.6 + 0.4 * t } else { 0.12 * t };
            }
            MotionKind::Rush => {
                p.scale = [1.0 + 1.8 * s * left; 2];
                p.alpha = ramp(x, 0.15);
            }
            MotionKind::Whirl => {
                p.turn = turn * 150.0 * s * left;
                // as large as it takes to fill a canvas of 16:9 when it lies like that
                let (sin, cos) = p.turn.to_radians().sin_cos();
                p.scale = [cos.abs() + 1.78 * sin.abs() + 0.6 * left.max(0.0); 2];
                p.alpha = ramp(x, 0.12);
            }
            MotionKind::Elastic => {
                let off = (-6.0 * t).exp() * (t * PI * 5.0).cos() * (1.0 - t);
                p.scale = [(1.0 - off * if off < 0.0 { 1.5 * s } else { 1.0 }).max(0.0); 2];
                p.alpha = ramp(x, 0.06);
            }
            MotionKind::Door => {
                let a = 88.0 * (1.0 + (s - 1.0) * t) * (-2.2 * t).exp() * (t * PI * 4.5).cos() * (1.0 - t);
                p.tilt = [-turn * a, 0.0];
                p.pivot = Some([0.5 + dx * 0.5, 0.5]);
                p.alpha = ramp(x, 0.08);
            }
            MotionKind::Tumble => {
                p.travel = left;
                p.tilt = [150.0 * s * left, 110.0 * s * left];
                p.turn = 35.0 * s * left;
                p.alpha = ramp(x, 0.12);
            }
            MotionKind::FlyIn => {
                p.shift = [dx * 0.55 * left, 0.2 * left];
                p.scale = [(1.0 - 0.75 * left).max(0.0); 2];
                p.tilt = [turn * 75.0 * s * left, -20.0 * s * left];
                p.alpha = ramp(x, 0.2);
            }
            MotionKind::Hang => {
                const DOWN: f32 = 0.22;
                (p.side, p.travel) = (Side::Up, 1.0 - OUT(Curve::Cubic).at(t / DOWN));
                p.pivot = Some([0.5, -0.5]);
                p.turn = turn * 20.0 * s * (t / DOWN).min(1.0) * (t * PI * 6.0).cos() * (1.0 - t).powi(2);
            }
            MotionKind::Steps => {
                const AT: [[f32; 2]; 5] = [[-0.45, -14.0], [0.16, 8.0], [-0.1, -5.0], [0.06, 3.0], [-0.02, -1.5]];
                let [size, by] = AT[((t * 5.0) as usize).min(4)];
                (p.scale, p.turn) = ([(1.0 + size * s).max(0.0); 2], turn * by * s);
            }
            MotionKind::Blinds => p.pattern = [if self.side.flat() { 1.0 } else { 2.0 }, t],
            MotionKind::Dissolve => (p.pattern, p.seed) = ([3.0, t], (seed % 4096) as f32),
            _ => {}
        }
        p
    }

    /// `u` counts periods, every whole number looks the same
    fn cycle(&self, u: f64, secs: f32, seed: u64) -> Pose {
        let mut p = Pose { side: self.side, ..Pose::REST };
        let (rounds, rounded) = (u.floor() as i64, u);
        let u = if self.kind.whole() { u.clamp(0.0, 1.0) } else { u.rem_euclid(1.0) } as f32;
        let s = self.strength;
        let one = self.ease.at(there_and_back(u));
        let both = 2.0 * self.ease.at(there_and_back(u + 0.25)) - 1.0;
        let [dx, dy] = self.side.vec();
        match self.kind {
            MotionKind::SlowIn => p.scale = [(1.0 + 0.25 * s).powf(self.ease.at(u)); 2],
            MotionKind::SlowOut => p.scale = [(1.0 + 0.25 * s).powf(1.0 - self.ease.at(u)); 2],
            MotionKind::Pan => {
                let far = 0.1 * s;
                p.scale = [1.0 + 2.0 * far; 2];
                p.shift = [dx, dy].map(|d| d * far * 0.98 * (1.0 - 2.0 * self.ease.at(u)));
            }
            MotionKind::Beat => p.scale = [1.0 + 0.15 * s * (1.0 - u / 0.7).max(0.0).powi(2); 2],
            MotionKind::Walk => {
                p.shift = [0.008 * s * (TAU * u).sin(), 0.014 * s * (TAU * u).sin().abs()];
                p.turn = 0.5 * s * (TAU * u).sin();
                p.scale = [1.0 + 0.05 * s; 2];
            }
            MotionKind::Quake => {
                let waves = [11.0, 17.0, 23.0, 31.0];
                p.shift = [0.035 * s * noise(seed, 0, u, &waves), 0.045 * s * noise(seed, 1, u, &waves)];
                p.turn = 2.2 * s * noise(seed, 2, u, &waves);
                p.scale = [1.0 + 0.14 * s; 2];
            }
            MotionKind::Kick => {
                let k = s * (1.0 - u / 0.75).max(0.0).powi(2);
                p.turn = 3.5 * k * if rounds.rem_euclid(2) == 0 { 1.0 } else { -1.0 };
                p.scale = [1.0 + 0.2 * k; 2];
                p.shift = [0.0, 0.03 * k];
            }
            MotionKind::StepsIn => {
                let n = rounds.rem_euclid(4) as f32;
                let before = if n == 0.0 { 3.0 } else { n - 1.0 };
                p.scale = [1.0 + 0.14 * s * (before + (n - before) * OUT(Curve::Expo).at(u / 0.35)); 2];
            }
            MotionKind::Rock => {
                p.pivot = Some([0.5, 1.0]);
                p.turn = 6.0 * s * both;
            }
            MotionKind::Orbit => {
                let a = TAU * u * self.side.sign();
                p.shift = [0.018 * s * a.cos(), 0.032 * s * a.sin()];
                p.scale = [1.0 + 0.07 * s; 2];
            }
            MotionKind::Paper => {
                let slot = (u * (secs * 7.0).round().max(2.0)) as i64 * 4;
                p.shift = [0.006 * s * jump(seed, slot), 0.01 * s * jump(seed, slot + 1)];
                p.turn = 1.3 * s * jump(seed, slot + 2);
                p.scale = [1.0 + s * (0.07 + 0.012 * jump(seed, slot + 3)); 2];
            }
            MotionKind::Card => {
                let small = 5.0 * s * (TAU * u).cos();
                p.tilt = if self.side.flat() { [20.0 * s * both, small] } else { [small, 20.0 * s * both] };
                p.scale = [1.0 - 0.22 * s; 2];
            }
            MotionKind::Pulse => p.scale = [1.0 + 0.1 * s * one; 2],
            MotionKind::Float => {
                p.shift = [0.0, -0.025 * s * both];
                p.turn = 1.2 * s * (TAU * u).cos();
            }
            MotionKind::Wiggle => {
                let waves = [2.0, 3.0, 5.0];
                p.shift = [0.025 * s * noise(seed, 0, u, &waves), 0.03 * s * noise(seed, 1, u, &waves)];
                p.turn = 5.0 * s * noise(seed, 2, u, &waves);
            }
            MotionKind::Handheld => {
                let waves = [2.0, 3.0, 5.0, 11.0, 17.0];
                p.shift = [0.014 * s * noise(seed, 0, u, &waves), 0.018 * s * noise(seed, 1, u, &waves)];
                p.turn = 0.7 * s * noise(seed, 2, u, &waves[..3]);
                p.scale = [1.0 + 0.07 * s; 2];
            }
            MotionKind::Drift => {
                p.scale = [1.0 + 0.14 * s * one; 2];
                p.shift = [-dx * 0.055 * s * one, -dy * 0.055 * s * one];
            }
            MotionKind::Sway => {
                p.pivot = Some([0.5, 0.0]);
                p.turn = 9.0 * s * both;
            }
            MotionKind::Turn => p.turn = self.side.sign() * 360.0 * self.ease.at(u),
            MotionKind::Tilt => {
                let small = 6.0 * s * (TAU * u).cos();
                p.tilt = if self.side.flat() { [28.0 * s * both, small] } else { [small, 28.0 * s * both] };
            }
            MotionKind::Carousel => {
                let a = self.side.sign() * 360.0 * self.ease.at(u);
                p.tilt = if self.side.flat() { [a, 0.0] } else { [0.0, a] };
            }
            MotionKind::Hop => {
                let h = 4.0 * u * (1.0 - u);
                let k = 0.13 * s * (1.0 - h / 0.35).max(0.0).powi(2);
                p.shift = [0.0, -0.09 * s * h];
                p.scale = [1.0 + k * 0.7, 1.0 - k];
                p.pivot = Some([0.5, 1.0]);
            }
            MotionKind::Jelly => {
                let k = 1.0 + 0.09 * s * (TAU * u).sin() + 0.03 * s * (2.0 * TAU * u).sin();
                p.scale = [k, 1.0 / k];
            }
            MotionKind::Heartbeat => {
                let beat = |at: f32| {
                    let d = (u - at).abs();
                    (-(d.min(1.0 - d) / 0.055).powi(2)).exp()
                };
                p.scale = [1.0 + 0.16 * s * (beat(0.12) + 0.6 * beat(0.34)); 2];
            }
            MotionKind::Credits => p.roll = Some([(rounded * self.len as f64) as f32, self.len as f32]),
            MotionKind::Ticker => (p.through, p.row) = (self.ease.at(u), Some((self.gap, rounds))),
            MotionKind::Breathe => p.alpha = (1.0 - 0.55 * s * one).max(0.0),
            MotionKind::Neon => {
                let slots = (secs * 14.0).round().max(4.0);
                let r = random(seed, (u * slots) as i64);
                p.alpha = (1.0 - s * if r < 0.16 { 0.75 } else { 0.12 * r }).max(0.0);
            }
            MotionKind::Static => {
                let near = |from: f32, len: f32| if (from..from + len).contains(&u) { 1.0 } else { 0.0 };
                let k = near(0.1, 0.12) + 0.6 * near(0.62, 0.07);
                if k > 0.0 {
                    p = self.glitch(p, k * 0.7, (u * (secs * 15.0).round().max(8.0)) as i64, seed);
                    p.alpha = 1.0;
                }
            }
            _ => {}
        }
        p
    }

    /// what falls the way `bounce` goes is pressed flat for a moment whenever it hits the ground
    fn hit(&self, p: &mut Pose, t: f32, much: f32) {
        let hit = [(1.0, 1.0), (2.0, 0.5), (2.5, 0.25)].map(|(at, k)| k * (-((t - at / 2.75) / 0.035f32).powi(2)).exp());
        let k = much * hit.iter().sum::<f32>();
        p.scale = if self.side.flat() { [1.0 - k, 1.0 + k * 0.6] } else { [1.0 + k * 0.6, 1.0 - k] };
        let [dx, dy] = self.side.vec();
        p.pivot = Some([0.5 - dx * 0.5, 0.5 - dy * 0.5]);
    }

    /// everything jumps at once, and the jumps get smaller with `k`
    fn glitch(&self, p: Pose, k: f32, slot: i64, seed: u64) -> Pose {
        let s = self.strength * (0.1 + 0.9 * k);
        let j = |n| jump(seed, slot * 8 + n);
        Pose {
            shift: [0.05 * s * j(0), 0.012 * s * j(1)],
            split: [0.022 * s * (0.4 + 0.6 * random(seed, slot * 8 + 2)) * j(3).signum(), 0.004 * s * j(4)],
            slice: 0.2 * s,
            seed: (random(seed, slot * 8 + 5) * 4096.0).floor(),
            alpha: if random(seed, slot * 8 + 6) < 0.45 * k * k { 0.0 } else { 1.0 },
            ..p
        }
    }

    /// letter, word or line `i` of `n`, on top of what the whole clip does
    fn enter_letter(&self, x: f32, i: usize, n: usize, seed: u64) -> Pose {
        if x >= 1.0 {
            return Pose::REST;
        }
        let mut p = Pose { side: self.side, ..Pose::REST };
        let at = i as f32 / n.max(1) as f32;
        if matches!(self.kind, MotionKind::Typewriter | MotionKind::Cursor) {
            p.alpha = (self.ease.at(x) * (n as f32 + 0.5) > i as f32 + 0.5) as u8 as f32;
            return p;
        }
        if self.kind == MotionKind::Scramble {
            p.alpha = super::scramble::here(self.ease.at(x), at) as u8 as f32;
            return p;
        }
        if self.kind == MotionKind::LettersGlitch {
            let slot = (x * 14.0) as i64 * 4;
            let (s, seed) = (self.strength, seed ^ (i as u64) << 32);
            let on = x > 0.25 + 0.6 * random(seed, 999);
            if !on {
                p.shift = [0.35 * s * jump(seed, slot), 0.22 * s * jump(seed, slot + 1)];
                p.scale = [1.0 + 0.5 * s * jump(seed, slot + 2), 1.0];
                p.alpha = (random(seed, slot + 3) < 0.15 + x) as u8 as f32;
            }
            return p;
        }
        const PART: f32 = 0.45;
        let (at, part) = match self.each {
            Each::Letter => (at, PART),
            // two words are so few that they would be done long before the time is over
            _ => (i as f32 / (n.max(2) - 1) as f32, PART.max(2.0 / (n as f32 + 1.0))),
        };
        let x = ((x - at * (1.0 - part)) / part).clamp(0.0, 1.0);
        let s = self.strength;
        let left = 1.0 - self.ease.at(x);
        let [dx, dy] = self.side.vec();
        let seed = seed ^ (i as u64) << 32;
        match self.kind {
            MotionKind::LettersRise => {
                p.shift = [dx * 0.8 * s * left, dy * 0.8 * s * left];
                p.alpha = ramp(x, 0.6);
            }
            MotionKind::LettersPop => {
                p.scale = [(1.0 - left).max(0.0); 2];
                p.alpha = ramp(x, 0.2);
            }
            MotionKind::LettersGather => {
                p.shift = [2.4 * s * left * jump(seed, 0), 1.8 * s * left * jump(seed, 1)];
                p.turn = 160.0 * s * left * jump(seed, 2);
                p.scale = [1.0 + 0.8 * s * left * random(seed, 3); 2];
                p.alpha = ramp(x, 0.5);
            }
            MotionKind::LettersBounce => {
                let t = (1.0 - left).clamp(0.0, 1.0);
                let high = 1.6 * s * (1.0 - super::ease::bounce(t));
                p.shift = [dx * high, dy * high];
                p.alpha = ramp(x, 0.15);
                self.hit(&mut p, t, 0.2 * s);
            }
            MotionKind::LettersBlur => {
                p.shift = [dx * 0.7 * s * left, dy * 0.7 * s * left];
                p.blur = [0.3 * s * left; 2];
                p.alpha = ramp(x, 0.8);
            }
            MotionKind::LettersFlip => {
                p.tilt = [0.0, -88.0 * left];
                p.pivot = Some([0.5, 0.9]);
                p.alpha = ramp(x, 0.1);
            }
            MotionKind::LettersSlam => {
                p.scale = [1.0 + 1.6 * s * left; 2];
                p.alpha = ramp(x, 0.5);
            }
            MotionKind::LettersHang => {
                p.pivot = Some([0.5, -0.1]);
                p.turn = 75.0 * s * (x * PI * 4.0).cos() * (1.0 - x).powi(2);
                p.alpha = ramp(x, 0.12);
            }
            _ => {}
        }
        p
    }

    fn cycle_letter(&self, u: f64, i: usize, n: usize, secs: f32, seed: u64) -> Pose {
        let mut p = Pose { side: self.side, ..Pose::REST };
        let u = if self.kind.whole() { u.clamp(0.0, 1.0) } else { u.rem_euclid(1.0) } as f32;
        let s = self.strength;
        match self.kind {
            MotionKind::Highlight => {
                // 0 while it is the turn of this one, then how far away that is
                let d = u * n as f32 - i as f32;
                let edge = (0.12 / secs * n as f32).clamp(0.05, 0.5);
                // the first one is there from the start
                let on = if i == 0 { 1.0 } else { ramp(d / edge + 0.5, 1.0) } * ramp((1.0 - d) / edge + 0.5, 1.0);
                p.alpha = 1.0 - (0.65 * s).min(1.0) * (1.0 - on);
                p.scale = [1.0 + 0.1 * s * on; 2];
            }
            MotionKind::LettersPulse => p.scale = [1.0 + 0.45 * s * (TAU * (u - i as f32 * 0.07)).sin().max(0.0).powi(3); 2],
            MotionKind::Wave => p.shift = [0.0, -0.14 * s * (TAU * (u - i as f32 * 0.09)).sin()],
            MotionKind::Jitter => {
                let slots = (secs * 8.0).round().max(2.0);
                let j = |n| jump(seed ^ (i as u64) << 32, (u * slots) as i64 * 4 + n);
                p.shift = [0.035 * s * j(0), 0.045 * s * j(1)];
                p.turn = 6.0 * s * j(2);
            }
            _ => {}
        }
        p
    }
}

/// which part of a clip a ready-made animation is for
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum When {
    #[default]
    In,
    Out,
    Loop,
}

impl When {
    /// in the order they are applied
    pub const ALL: [When; 3] = [When::Loop, When::In, When::Out];
}

/// Lists of animations, saved as one when there is only one, so older versions open them.
pub(super) mod one_or_many {
    use super::Motion;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Saved {
        One(Option<Motion>),
        Many(Vec<Motion>),
    }

    pub fn serialize<S: Serializer>(all: &Vec<Motion>, s: S) -> Result<S::Ok, S::Error> {
        if all.len() < 2 { all.first().serialize(s) } else { all.serialize(s) }
    }
    pub fn deserialize<'a, D: Deserializer<'a>>(d: D) -> Result<Vec<Motion>, D::Error> {
        Ok(match Saved::deserialize(d)? {
            Saved::One(m) => m.into_iter().collect(),
            Saved::Many(all) => all,
        })
    }
}

impl Clip {
    /// every ready-made animation, for the few places that treat them alike
    pub fn motions(&mut self) -> impl Iterator<Item = &mut Motion> {
        self.anim_in.iter_mut().chain(&mut self.anim_out).chain(&mut self.anim_loop)
    }
    pub fn rolls(&self) -> bool {
        self.anim_loop.iter().any(|m| m.kind == MotionKind::Credits)
    }
    /// The clip as its words are written: all of them there, themselves and in their place.
    pub fn at_rest(&mut self) {
        (self.anim_in, self.anim_out) = (vec![], vec![]);
        self.anim_loop.retain(|m| !m.kind.info().letters && m.kind != MotionKind::Credits);
    }
    pub fn moves(&self, w: When) -> &Vec<Motion> {
        match w {
            When::In => &self.anim_in,
            When::Out => &self.anim_out,
            When::Loop => &self.anim_loop,
        }
    }
    pub fn moves_mut(&mut self, w: When) -> &mut Vec<Motion> {
        match w {
            When::In => &mut self.anim_in,
            When::Out => &mut self.anim_out,
            When::Loop => &mut self.anim_loop,
        }
    }
    pub fn add_motion(&mut self, w: When, m: Motion) {
        let n = self.moves(w).len();
        // two random ones must not shake the same way
        let seed = if n == 0 { 0 } else { (if self.seed == 0 { self.id } else { self.seed }) ^ (n as Id) << 40 };
        let m = self.fitted(m);
        self.moves_mut(w).push(Motion { seed, ..m });
    }
    /// one that goes over the whole clip gets its length
    pub fn fitted(&self, m: Motion) -> Motion {
        if m.kind.whole() { Motion { len: self.len, done: 0, ..m } } else { m }
    }
    pub(super) fn whole_motions(&mut self) -> impl Iterator<Item = &mut Motion> {
        self.anim_loop.iter_mut().filter(|m| m.kind.whole())
    }
    pub(super) fn tidy_motions(&mut self) {
        When::ALL.iter().for_each(|w| self.moves_mut(*w).truncate(MOTIONS_MOST.most));
        self.motions().for_each(|m| m.tidy());
    }

    /// How far an in or out animation is at frame `t`, from 0, gone, to 1.
    fn progress(&self, m: &Motion, out: bool, t: f64, tail: i64) -> f32 {
        let all = (self.len + tail) as f64;
        let long = |l: &[Motion]| l.iter().map(|m| m.len + m.wait).max().unwrap_or(0) as f64;
        let fit = (all / (long(&self.anim_in) + long(&self.anim_out)).max(1.0)).min(1.0);
        // the middle of the frame, so in and out are exact mirrors
        let t = t + 0.5;
        let t = if out { all - t } else { t } - m.wait as f64 * fit;
        (t / (m.len as f64 * fit).max(1e-6)).clamp(0.0, 1.0) as f32
    }

    fn seed(&self, m: &Motion, w: When) -> u64 {
        (if m.seed == 0 { self.id } else { m.seed }) << 2 | (w != When::Loop) as u64
    }

    /// Motion blur of this clip at frame `t` in degrees. `usual` is what the project says.
    pub fn open_shutter(&self, t: f64, tail: i64, usual: f32) -> f32 {
        let on = |w: When, m: &Motion| m.kind.swift() && (w == When::Loop || self.progress(m, w == When::Out, t, tail) < 1.0);
        let swift = || When::ALL.iter().any(|w| self.moves(*w).iter().any(|m| on(*w, m)));
        self.shutter.unwrap_or_else(|| if usual < 180.0 && swift() { 180.0 } else { usual })
    }

    /// What is typed right now: how many signs of `n` are there, and whether the cursor is lit.
    pub fn typed(&self, t: f64, tail: i64, n: usize, fps: Fps) -> Option<(usize, bool)> {
        let (m, x, _) = self.coming(MotionKind::Cursor, t, tail)?;
        let there = (m.ease.at(x) * (n as f32 + 0.5) + 0.5).floor() as usize;
        // by how far it is and not by the clock, it goes the way it came
        let blinks = (fps.secs((x as f64 * m.len as f64) as i64) * 2.0).fract() < 0.6;
        Some((there.min(n), there < n && there > 0 || blinks))
    }

    /// what one ready-made animation does at frame `t`
    pub fn pose(&self, w: When, i: usize, t: f64, tail: i64, fps: Fps) -> Pose {
        let m = &self.moves(w)[i];
        let (secs, seed) = (fps.secs(m.len) as f32, self.seed(m, w));
        match w {
            When::Loop => m.cycle(m.round(t), secs, seed),
            _ => m.enter(self.progress(m, w == When::Out, t, tail), secs, seed),
        }
    }

    /// what all of them do, to apply in this order
    pub fn poses(&self, t: f64, tail: i64, fps: Fps) -> Vec<Pose> {
        self.numbered().map(|(w, i)| self.pose(w, i, t, tail, fps)).collect()
    }

    fn numbered(&self) -> impl Iterator<Item = (When, usize)> {
        When::ALL.into_iter().flat_map(|w| (0..self.moves(w).len()).map(move |i| (w, i)))
    }

    /// Letters move on their own at frame `t`. Otherwise the text can be drawn in one piece.
    pub fn moves_letters(&self, t: f64, tail: i64) -> bool {
        let moving = |k: MotionKind| k.info().letters && k != MotionKind::Counter;
        let on = |w: When, m: &Motion| moving(m.kind) && (w == When::Loop || self.progress(m, w == When::Out, t, tail) < 1.0);
        matches!(self.kind, Kind::Text(_)) && When::ALL.iter().any(|w| self.moves(*w).iter().any(|m| on(*w, m)))
    }

    /// The same as `poses` for one letter, each with what moves as one with it.
    pub fn letter(&self, t: f64, tail: i64, fps: Fps, me: &[Unit; 3]) -> Vec<(Pose, Unit)> {
        let one = |(w, i)| {
            let m: &Motion = &self.moves(w)[i];
            let (seed, unit) = (self.seed(m, w), &me[m.each as usize]);
            let pose = match w {
                When::Loop => m.cycle_letter(m.round(t), unit.nth, unit.of, fps.secs(m.len) as f32, seed),
                _ => m.enter_letter(self.progress(m, w == When::Out, t, tail), unit.nth, unit.of, seed),
            };
            (pose, *unit)
        };
        self.numbered().map(one).collect()
    }

    /// The in or out animation of this kind that is going on at frame `t`, how far it is, and what its chance comes from.
    pub(super) fn coming(&self, kind: MotionKind, t: f64, tail: i64) -> Option<(&Motion, f32, u64)> {
        let of = |w: When| self.moves(w).iter().filter(move |m| m.kind == kind).map(move |m| (w, m));
        let all = of(When::In).chain(of(When::Out)).map(|(w, m)| (m, self.progress(m, w == When::Out, t, tail), self.seed(m, w)));
        all.filter(|m| m.1 < 1.0).min_by(|a, b| a.1.total_cmp(&b.1))
    }
}
