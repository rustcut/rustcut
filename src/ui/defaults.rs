//! "Make this the default": what somebody wants new clips, effects and transitions to begin with. Kept in the settings, never in a project.
use crate::model::*;
use crate::ui::inspector::attributes;
use crate::ui::{Editor, Settings};
use eframe::egui::Ui;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Each is a clip that has nothing but the one thing, so all of them are saved, checked and read as those in a project are.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Defaults(BTreeMap<String, Clip>);

const NONE: &Defaults = &Defaults(BTreeMap::new());

/// how a default is kept: "effect", "turn", "sound" or "clip", and which one
pub fn key(what: &str, which: impl AsRef<str>) -> String {
    [what, which.as_ref()].join(" ")
}

fn holder() -> Clip {
    Clip::new(1, Kind::Adjust, 0, 1)
}

/// What it is at the moment `t` of its clip: a default has no keys.
fn still(a: &mut Anim, t: f64) {
    *a = Anim { v: a.at(t), ..Default::default() };
}

fn bare(e: &VisualEffect, t: f64) -> VisualEffect {
    let mut values = e.values.clone();
    values.values_mut().flatten().for_each(|a| still(a, t));
    VisualEffect {
        id: e.id,
        kind: e.kind.clone(),
        off: false,
        values,
        look: String::new(),
        masks: vec![],
        stick: None,
        lut: None,
        edit: false,
        guide: None,
    }
}

impl Defaults {
    /// out of the file with the settings, which somebody may have edited
    pub fn tidy(&mut self) {
        self.0.retain(|_, c| {
            let mut p = Project::default();
            p.tracks[0].clips.push(Clip { id: 1, start: 0, ..c.clone() });
            let good = p.check().ok().and_then(|_| p.tracks[0].clips.pop());
            good.map(|new| *c = new).is_some()
        });
    }
    /// their names for people, and the keys to forget them by
    pub fn names(&self) -> Vec<(String, String)> {
        let name = |key: &str| {
            let (what, key) = key.split_once(' ')?;
            Some(match what {
                "effect" => t!(EffectKind::find(key)?.name).to_string(),
                "turn" => tf!("Transition: {name}", name = t!(TransKind::find(key)?.look.name)),
                "sound" => t!(Fx::by_name(key)?.name()).to_string(),
                _ => t!(attributes::NEW.iter().find(|n| n.0 == key)?.1).to_string(),
            })
        };
        self.0.keys().map(|k| (name(k).unwrap_or_else(|| k.clone()), k.clone())).collect()
    }
    pub fn has(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }
    pub fn forget(&mut self, key: &str) {
        self.0.remove(key);
    }

    /// a new effect
    pub fn effect(&self, kind: &EffectKind) -> VisualEffect {
        let own = self.0.get(&key("effect", kind.key)).and_then(|c| c.effects.first());
        own.map_or_else(|| VisualEffect::new(1, kind), |e| VisualEffect { id: 1, ..e.clone() })
    }
    pub fn keep_effect(&mut self, e: &VisualEffect, t: f64) {
        self.0.insert(key("effect", &e.kind), Clip { effects: vec![bare(e, t)], ..holder() });
    }

    /// a new transition, `len` frames long
    pub fn turn(&self, kind: &str, len: i64) -> Trans {
        let own = self.0.get(&key("turn", kind)).and_then(|c| c.trans.clone());
        own.map_or_else(|| Trans::new(kind, len), |t| Trans { len: len.max(1), ..t })
    }
    /// The length of new ones is a setting for all of them, and a picture belongs to its project.
    pub fn keep_turn(&mut self, t: &Trans) {
        let t = Trans { len: 1, picture: None, look: bare(&t.look, 0.0), ..t.clone() };
        self.0.insert(key("turn", &t.look.kind), Clip { trans: Some(t), ..holder() });
    }

    /// the own default of one value on this clip, None when it has the usual one
    pub fn value(&self, c: &Clip, s: Slot) -> Option<f32> {
        let Slot::Effect(id, v, part) = s else { return None };
        let (own, kind) = match c.effect(id)? {
            e if id == TRANS => (key("turn", &e.kind), e),
            e => (key("effect", &e.kind), e),
        };
        let own = self.0.get(&own)?;
        let own = own.trans.as_ref().map(|t| &t.look).or(own.effects.first()).filter(|e| e.kind == kind.kind)?;
        own.values.get(v.key)?.get(part as usize).map(|a| a.v)
    }

    /// a new effect on sound, None for a name nobody knows
    pub fn sound(&self, name: &str) -> Option<Fx> {
        let own = self.0.get(&key("sound", name)).and_then(|c| c.sound_effects.first());
        own.map(|e| e.fx).or_else(|| Fx::by_name(name))
    }
    pub fn keep_sound(&mut self, fx: Fx) {
        self.0.insert(key("sound", fx.name()), Clip { sound_effects: vec![Effect::new(fx)], ..holder() });
    }

    /// what new clips of this kind get, see `attributes::NEW`
    pub fn clip(&self, new: &str) -> Option<&Clip> {
        self.0.get(&key("clip", new))
    }
    /// `c` has only what new ones shall get. A LUT is a file of its own and stays out.
    pub fn keep_clip(&mut self, new: &str, mut c: Clip, t: f64) {
        c.params.values_mut().for_each(|a| still(a, t));
        c.drives.clear();
        c.effects.retain(|e| e.lut.is_none());
        for e in &mut c.effects {
            *e = VisualEffect { look: e.look.clone(), off: e.off, ..bare(e, t) };
        }
        for e in &mut c.sound_effects {
            (e.fx, e.lines) = (e.at(t), BTreeMap::new());
        }
        self.0.insert(key("clip", new), c);
    }
}

impl Settings {
    /// None of them during the tutorial, it needs those of a new person.
    pub fn defaults(&self) -> &Defaults {
        if self.lent() { NONE } else { &self.own_defaults }
    }
}

/// The two lines for the menu of an effect or a transition, `key` as in `Defaults`. True when it shall be the default from now on.
pub fn menu(ed: &mut Editor, ui: &mut Ui, key: &str) -> bool {
    let hint = t!("Every new one begins with these settings, in all projects. Those that are there already stay as they are");
    let make = ui.button(t!("Make this the default")).on_hover_text(hint).clicked();
    usual(ed, ui, key);
    make
}

/// The line that takes it back, when there is something to take back.
pub fn usual(ed: &mut Editor, ui: &mut Ui, key: &str) {
    if ed.settings.own_defaults.has(key) && ui.button(t!("Back to the usual default")).clicked() {
        ed.forget_default(key);
    }
}

impl Editor {
    pub fn keep_default(&mut self, f: impl FnOnce(&mut Defaults)) {
        f(&mut self.settings.own_defaults);
        self.cut.forget(); // the cards show how it looks when it is added
        self.save_settings();
        self.say("New ones begin like this from now on");
    }
    pub fn forget_default(&mut self, key: &str) {
        self.settings.own_defaults.forget(key);
        self.cut.forget();
        self.save_settings();
        self.say("New ones begin as usual again");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_default_has_the_values_of_now_and_survives_the_file() {
        let mut d = Defaults::default();
        let mut c = holder();
        let blur = EffectKind::find("blur").unwrap();
        let id = c.add_effect(blur);
        let radius = c.effect(id).unwrap().slot("radius", 0).unwrap();
        c.anim_mut(radius).unwrap().key(0, 0.0);
        c.anim_mut(radius).unwrap().key(10, 0.2);
        d.keep_effect(&c.effects[0], 10.0);
        let mut t = Trans::new("to_wipe", 40);
        (t.sits, t.picture, t.ease) = (Sits::Before, Some(7), Some(Ease::In));
        d.keep_turn(&t);
        let mut fx = Fx::by_name("Reverb").unwrap();
        *fx.knobs()[0].v = 1.23;
        d.keep_sound(fx);

        let mut d: Defaults = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
        d.tidy();
        c.effects = vec![d.effect(blur)];
        assert_eq!([0.0, 99.0].map(|t| c.get(radius, t)), [0.2; 2]);
        let new = d.turn("to_wipe", 15);
        assert_eq!((new.len, new.sits, new.picture, new.ease), (15, Sits::Before, None, Some(Ease::In)));
        assert_eq!(d.turn("to_push", 15), Trans::new("to_push", 15));
        assert_eq!(d.sound("Reverb"), Some(fx));
        assert_eq!(d.names().len(), 3);
        d.forget("effect blur");
        assert_eq!(d.effect(blur), VisualEffect::new(1, blur));
    }

    #[test]
    fn a_broken_one_costs_nothing_else() {
        let mut d = Defaults::default();
        d.keep_turn(&Trans::new("to_wipe", 9));
        let mut c = holder();
        c.anim(Param::Opacity).v = f32::INFINITY;
        c.speed = f64::NAN;
        d.0.insert("clip video".into(), c);
        d.tidy();
        assert_eq!(d.turn("to_wipe", 9), Trans::new("to_wipe", 9));
        assert!(d.clip("video").is_none_or(|c| c.speed.is_finite() && c.get(Param::Opacity, 0.0).is_finite()));
    }
}
