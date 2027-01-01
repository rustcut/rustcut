//! Effects with values that make something of its own, beside the plain one in the library: "Displacement" as water, smoke or glass.
use crate::model::*;

pub struct Ready {
    /// `EffectKind::key`
    pub kind: &'static str,
    pub name: &'static str,
    pub search: &'static str,
    /// what differs from the defaults
    pub values: &'static [(&'static str, f32)],
    /// These get so much more on every beat, and fall back in so many seconds.
    pub beat: &'static [(&'static str, f32, f32)],
}

const SLOPES: f32 = 2.0;
const COLOURS: f32 = 1.0;

/// in the order the library shows them
pub static READY: [Ready; 6] = [
    Ready {
        kind: DISPLACE,
        name: "Heat haze",
        search: "hot air desert fire asphalt shimmer mirage flimmer",
        values: &[
            ("pattern", 1.0),
            ("by", SLOPES),
            ("across", 0.018),
            ("down", 0.012),
            ("size", 0.7),
            ("soft", 0.0),
            ("speed", 1.2),
            ("fringe", 0.1),
            ("light", 0.0),
        ],
        beat: &[],
    },
    Ready {
        kind: DISPLACE,
        name: "Under water",
        search: "sea pool underwater waves caustics dive",
        values: &[("pattern", 2.0), ("by", SLOPES), ("across", 0.06), ("down", 0.06), ("size", 1.1), ("fringe", 0.3), ("light", 0.45)],
        beat: &[],
    },
    Ready {
        kind: DISPLACE,
        name: "Through smoke",
        search: "fog steam ghost dream melt swirl",
        values: &[
            ("pattern", 0.0),
            ("by", SLOPES),
            ("across", 0.08),
            ("down", 0.08),
            ("size", 1.6),
            ("soft", 0.02),
            ("fringe", 0.2),
            ("light", 0.1),
        ],
        beat: &[],
    },
    Ready {
        kind: DISPLACE,
        name: "Broken glass",
        search: "shattered shards cracked mirror window splinter",
        values: &[
            ("pattern", 4.0),
            ("by", COLOURS),
            ("across", 0.1),
            ("down", 0.07),
            ("soft", 0.0),
            ("speed", 0.0),
            ("fringe", 0.35),
            ("light", 0.6),
        ],
        beat: &[],
    },
    Ready {
        kind: DISPLACE,
        name: "Liquid beat",
        search: "music bass pulse wobble jelly amv edit phonk drop",
        values: &[
            ("pattern", 2.0),
            ("by", SLOPES),
            ("across", 0.03),
            ("down", 0.03),
            ("size", 2.2),
            ("soft", 0.03),
            ("speed", 0.6),
            ("fringe", 0.5),
            ("light", 0.35),
        ],
        beat: &[("across", 0.22, 0.45), ("down", 0.22, 0.45)],
    },
    Ready {
        kind: DISPLACE,
        name: "Fabric",
        search: "cloth curtain flag silk folds textile wind",
        values: &[
            ("pattern", 5.0),
            ("by", SLOPES),
            ("across", 0.05),
            ("down", 0.015),
            ("size", 0.8),
            ("speed", 0.8),
            ("fringe", 0.0),
            ("light", 0.8),
        ],
        beat: &[],
    },
];

impl Ready {
    pub fn kind(&self) -> &'static EffectKind {
        EffectKind::find(self.kind).expect("a test looks for each")
    }
    /// every word has to be somewhere in what people call it
    pub fn found(&self, words: &str) -> bool {
        let k = self.kind();
        crate::lang::fits(words, &[self.name, self.search, k.name, k.group, k.search])
    }
    /// On a clip that has nothing else, see `Clip::put_from`.
    pub fn layer(&self, fps: Fps) -> Clip {
        let mut c = Clip::layer(fps, &[VisualEffect::new(1, self.kind())]);
        let id = c.effects[0].id;
        self.set(&mut c, id);
        c
    }
    /// Gives an effect of this kind these values and no others. What it goes by stays.
    pub fn set(&self, c: &mut Clip, id: Id) {
        let Some(e) = c.effect_mut(id).filter(|e| e.kind == self.kind) else { return };
        e.values.clear();
        let e = e.clone();
        c.drives.retain(|d| !matches!(&d.what, Address::Effect(of, key, _) if *of == id && key != MIX.key));
        for (key, v) in self.values {
            let slot = e.slot(key, 0).expect("a test looks for each");
            c.anim_mut(slot).into_iter().for_each(|a| a.v = *v);
        }
        for (key, much, fall) in self.beat {
            let slot = e.slot(key, 0).expect("a test looks for each");
            let (what, by) = (slot.address().unwrap(), Source::Beat { hear: Hear::Mix, every: 1, fall: *fall });
            c.set_drive(slot, Some(Drive { what, by, factor: much * slot.info().show, offset: 0.0, replace: false }));
        }
    }
}

impl Clip {
    /// Put the effects of another clip at the end of the stack, with what moves their values.
    pub fn put_from(&mut self, from: &Clip) {
        let free = self.effects.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        self.put_effects(&from.effects);
        for d in &from.drives {
            let Address::Effect(id, key, part) = &d.what else { continue };
            let Some(nth) = from.effects.iter().position(|e| e.id == *id) else { continue };
            self.drives.push(Drive { what: Address::Effect(free + nth as Id, key.clone(), *part), ..d.clone() });
        }
    }
}

#[test]
fn ready_ones_are_what_they_say() {
    let fps = Fps { num: 30, den: 1 };
    for r in &READY {
        let layer = r.layer(fps);
        let mut c = Clip::new(7, Kind::Text(TextStyle::default()), 0, 60);
        c.add_effect(EffectKind::find("blur").unwrap());
        c.put_from(&layer);
        c.put_from(&layer);
        let id = c.effects[2].id;
        for (key, v) in r.values {
            let slot = c.effects[2].slot(key, 0).unwrap();
            assert_eq!(c.get(slot, 0.0), *v, "{} {key}", r.name);
            assert_eq!(slot.limit(*v), *v, "{} {key}", r.name);
        }
        assert_eq!(c.drives.len(), 2 * r.beat.len());
        assert!(c.drives.iter().all(|d| c.slot(&d.what).is_some()), "{}", r.name);
        assert!(r.found(&r.name.to_lowercase()) && r.found("displace"));
        // another one in its place leaves nothing behind
        READY[0].set(&mut c, id);
        assert_eq!(c.drives.len(), r.beat.len());
        assert_eq!(c.effects[2].values.len(), READY[0].values.len());
    }
}
