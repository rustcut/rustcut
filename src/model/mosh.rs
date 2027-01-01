//! Datamosh: when an old picture is dragged along, and for how long. What is done with it is in render/renderer/mosh.rs.
use crate::model::*;

/// the key of the effect, and that of the transition
pub const MOSH: &str = "datamosh";
pub const TO_MOSH: &str = "to_datamosh";

/// What the effect does at one frame of its clip.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Moshing {
    /// frames since the picture that is dragged, and how many it will be
    pub gone: i64,
    pub all: i64,
    /// 0 while it holds, then more and more blocks are the new picture, 1 is over
    pub heals: f32,
}

impl EffectNow {
    /// `run` counts the frames of the clip, those before a cut too. None when nothing is dragged then.
    pub fn moshes(&self, run: i64, fps: Fps) -> Option<Moshing> {
        let frames = |key| (self.get(key) as f64 * fps.f64()).round() as i64;
        let (mut gone, every, hold, heal) = (run - frames("start"), frames("every"), frames("hold").max(1), frames("heal").max(0));
        if gone < 0 {
            return None;
        }
        if self.get("every") > 0.0 {
            gone %= every.max(1);
        }
        let all = if self.get("every") > 0.0 { (hold + heal).min(every.max(1)) } else { hold + heal };
        let heals = ((gone - hold + 1) as f32 / (heal + 1) as f32).clamp(0.0, 1.0);
        (gone < all).then_some(Moshing { gone, all: all - 1, heals })
    }
}

impl Trans {
    pub fn moshes(&self) -> bool {
        self.look.kind == TO_MOSH
    }
}

#[test]
fn it_holds_heals_and_comes_again() {
    let fps = Fps { num: 10, den: 1 };
    let mut c = Clip::new(1, Kind::Text(TextStyle::default()), 0, 100);
    c.add_effect(EffectKind::find(MOSH).unwrap());
    for (key, v) in [("start", 1.0), ("every", 0.0), ("hold", 2.0), ("heal", 1.0)] {
        let slot = c.effects[0].slot(key, 0).unwrap();
        c.anim_mut(slot).unwrap().v = v;
    }
    let at = |c: &Clip, run: i64| c.effects_at(0.0)[0].moshes(run, fps).map(|m| (m.gone, m.heals));
    assert_eq!((at(&c, 9), at(&c, 10), at(&c, 28), at(&c, 40)), (None, Some((0, 0.0)), Some((18, 0.0)), None));
    let (_, half) = at(&c, 34).unwrap();
    assert!((0.4..0.6).contains(&half) && at(&c, 39).unwrap().1 < 1.0);
    let slot = c.effects[0].slot("every", 0).unwrap();
    c.anim_mut(slot).unwrap().v = 5.0;
    assert_eq!((at(&c, 55), at(&c, 65), at(&c, 95)), (None, Some((5, 0.0)), None), "{:?}", at(&c, 65));
}
