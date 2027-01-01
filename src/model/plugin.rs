//! Plugins for sound in a project: which one, what it wants to be told again (its state), and whether the person at this computer
//! has said yes to that. A state is data for a program of somebody else, which may trust it more than is good. So nothing out of
//! a project of a stranger reaches a plugin before somebody has allowed it.
//!
//! Every computer has a secret, and marks with it what was made or allowed there. The marks go along in the project. Whoever finds
//! one of his own knows that nobody has changed what it stands on, and nobody else can make one.
use crate::lang::foreign;
use crate::lock::Mutex;
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[allow(deprecated)] // the only hash with a key in the standard library
use std::hash::SipHasher;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, LazyLock};

/// bytes of a state
pub const STATE_MOST: usize = 16 << 20;
const MARKS_MOST: usize = 10_000;

/// A plugin of somebody else. The project says which one, where its file is every computer knows for itself.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(from = "PluginSaved", into = "PluginSaved")]
pub struct Plugin {
    pub of: &'static PluginName,
    /// samples it is late, as it said last
    pub delay: u32,
}

#[derive(Debug)]
pub struct PluginName {
    /// "clap:" and the id its maker gave it
    pub id: String,
    /// these two are in the language of its maker, `t!` leaves them alone
    pub name: &'static str,
    pub maker: &'static str,
    /// this computer has it
    here: AtomicBool,
}
impl PartialEq for PluginName {
    fn eq(&self, o: &PluginName) -> bool {
        std::ptr::eq(self, o) || (&self.id, self.name, self.maker) == (&o.id, o.name, o.maker)
    }
}
static NAMES: Mutex<Vec<&'static PluginName>> = Mutex::new(vec![]);
/// This computer has the plugin with this id, or not any more.
pub fn plugin_is_here(id: &str, here: bool) {
    NAMES.lock().unwrap().iter().filter(|n| n.id == id).for_each(|n| n.here.store(here, Relaxed));
}

#[derive(Serialize, Deserialize)]
struct PluginSaved {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    maker: String,
    #[serde(default)]
    delay: u32,
}

impl Plugin {
    /// ten seconds
    pub const LATEST: u32 = 10 * SR as u32;

    pub fn new(id: &str, name: &str, maker: &str) -> Plugin {
        let short = |s: &str| s.chars().filter(|c| !c.is_control()).take(200).collect::<String>();
        let (id, name, maker) = (short(id), short(name), short(maker));
        let mut all = NAMES.lock().unwrap();
        let known = all.len();
        let of = all.iter().copied().find(|n| (&n.id, n.name, n.maker) == (&id, &name, &maker)).unwrap_or_else(|| {
            all.push(Box::leak(Box::new(PluginName { id, name: foreign(&name), maker: foreign(&maker), here: AtomicBool::new(false) })));
            all[all.len() - 1]
        });
        let new = all.len() > known;
        drop(all);
        if new {
            of.here.store(crate::plugins::is_known(&of.id), Relaxed);
        }
        Plugin { of, delay: 0 }
    }
    /// One that is not there needs no room for its delay.
    pub fn here(&self) -> bool {
        self.of.here.load(Relaxed)
    }
}
impl From<PluginSaved> for Plugin {
    fn from(s: PluginSaved) -> Plugin {
        Plugin { delay: s.delay.min(Plugin::LATEST), ..Plugin::new(&s.id, &s.name, &s.maker) }
    }
}
impl From<Plugin> for PluginSaved {
    fn from(p: Plugin) -> PluginSaved {
        PluginSaved { id: p.of.id.clone(), name: p.of.name.into(), maker: p.of.maker.into(), delay: p.delay }
    }
}

/// so many values of one plugin can be turned here, their places are counted in a byte
pub const TURNED_MOST: usize = 255;

/// A value of a plugin that somebody has turned, with all that is needed to show it where the plugin is missing.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(from = "TurnedSaved", into = "TurnedSaved")]
pub struct Turned {
    pub of: &'static Value,
    pub v: f32,
}

#[derive(Serialize, Deserialize)]
struct TurnedSaved {
    /// the number the plugin gave it
    id: u32,
    name: String,
    min: f32,
    max: f32,
    default: f32,
    #[serde(default)]
    step: f32,
    v: f32,
}

/// A value of a plugin for the tables that have only ours otherwise. The same one is always the same, and lives as long as the program.
pub fn plugin_value(id: u32, name: &str, [min, max, default]: [f32; 3], step: f32) -> &'static Value {
    type Exactly = (u32, String, [u32; 4]);
    static ALL: Mutex<BTreeMap<Exactly, &'static Value>> = Mutex::new(BTreeMap::new());
    let sane = |v: f32| if v.is_finite() { v.clamp(-1e30, 1e30) } else { 0.0 };
    let min = sane(min);
    let max = sane(max).max(min + 1e-6 * min.abs().max(1.0));
    let (default, step) = (sane(default).clamp(min, max), sane(step).max(0.0));
    let name: String = name.chars().filter(|c| !c.is_control()).take(100).collect();
    ALL.lock().unwrap().entry((id, name, [min, max, default, step].map(f32::to_bits))).or_insert_with_key(|(id, name, _)| {
        let (key, name) = (id.to_string().leak(), foreign(name));
        Box::leak(Box::new(Value { step, ..Value::sound(key, name, min, max, default, "", Scale::Even) }))
    })
}
impl Turned {
    pub fn id(&self) -> u32 {
        self.of.key.parse().unwrap_or(u32::MAX)
    }
}
impl From<TurnedSaved> for Turned {
    fn from(s: TurnedSaved) -> Turned {
        let of = plugin_value(s.id, &s.name, [s.min, s.max, s.default], s.step);
        Turned { of, v: if s.v.is_finite() { s.v.clamp(of.min, of.max) } else { of.default[0] } }
    }
}
impl From<Turned> for TurnedSaved {
    fn from(t: Turned) -> TurnedSaved {
        let of = t.of;
        TurnedSaved { id: t.id(), name: of.name.into(), min: of.min, max: of.max, default: of.default[0], step: of.step, v: t.v }
    }
}

impl Effect {
    /// The values of a plugin at a moment, in frames, each once.
    /// A number for how somebody has set the plugin. Keys that move a value do not change it.
    pub fn settings(&self) -> u64 {
        let still = self.turned.iter().filter(|x| self.lines.get(x.of.key).is_none_or(|a| a.keys.is_empty()));
        let values = still.flat_map(|x| [x.id().to_le_bytes(), x.v.to_le_bytes()]).flatten();
        fnv(&self.state.as_ref().map_or(0, PluginState::id).to_le_bytes().into_iter().chain(values).collect::<Vec<u8>>())
    }
    pub fn turned_at(&self, t: f64) -> Vec<(u32, f32)> {
        let now = |x: &Turned| self.lines.get(x.of.key).map_or(x.v, |a| a.at(t)).clamp(x.of.min, x.of.max);
        self.turned.iter().map(|x| (x.id(), now(x))).collect()
    }
    /// Turn a value of a plugin at frame `t`. False when there are too many.
    pub fn turn(&mut self, of: &'static Value, v: f32, t: i64) -> bool {
        let v = v.clamp(of.min, of.max);
        if let Some(a) = self.lines.get_mut(of.key).filter(|a| !a.keys.is_empty()) {
            a.set(t, v);
        } else if let Some(x) = self.turned.iter_mut().find(|x| x.of.key == of.key) {
            (x.of, x.v) = (of, v);
        } else if self.turned.len() < TURNED_MOST {
            self.turned.push(Turned { of, v });
        } else {
            return false;
        }
        true
    }
}

/// What a plugin has said about its settings. A project file has each of them once, effects only know the number.
#[derive(Clone, Debug)]
pub struct PluginState {
    /// made of the bytes
    id: u64,
    /// the same with the secret of this computer
    own: u64,
    /// None when the file it came from did not have it
    bytes: Option<Arc<Vec<u8>>>,
}

impl PluginState {
    /// None when it is too large
    pub fn new(bytes: Vec<u8>) -> Option<PluginState> {
        let fits = bytes.len() <= STATE_MOST;
        fits.then(|| PluginState { id: fnv(&bytes), own: secret(&[&bytes]), bytes: Some(Arc::new(bytes)) })
    }
    pub fn id(&self) -> u64 {
        self.id
    }
    pub fn bytes(&self) -> Option<&[u8]> {
        self.bytes.as_ref().map(|b| &b[..])
    }
}
impl PartialEq for PluginState {
    fn eq(&self, o: &PluginState) -> bool {
        self.id == o.id && self.bytes.is_some() == o.bytes.is_some()
    }
}
impl Serialize for PluginState {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.id.serialize(s)
    }
}
impl<'de> Deserialize<'de> for PluginState {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<PluginState, D::Error> {
        u64::deserialize(d).map(|id| PluginState { id, own: 0, bytes: None })
    }
}

/// What a project file has besides its effects: the states, and the marks.
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PluginParts {
    /// so that nobody sees by the marks which projects come from the same computer
    salt: u64,
    marks: Vec<Mark>,
    /// only in files
    #[serde(skip_serializing_if = "Vec::is_empty")]
    states: Vec<SavedState>,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
struct Mark {
    /// plugin and state, everybody can compute that
    of: u64,
    /// the same with the secret of a computer
    by: u64,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
struct SavedState {
    len: usize,
    /// base64, filled up with zeros
    data: String,
}

impl PluginParts {
    pub fn none(&self) -> bool {
        self.marks.is_empty() && self.states.is_empty()
    }
    /// from a file of a stranger
    pub(super) fn tidy(&mut self) {
        self.marks.truncate(MARKS_MOST);
        self.states.retain(|s| s.len <= STATE_MOST && s.data.len() == s.len.div_ceil(3) * 4);
    }
}

type Secret = (u64, u64);
struct Known {
    secret: Secret,
    /// plugins with their states, as `sum` computes them
    allowed: BTreeSet<u64>,
}
/// Without a secret that was saved nothing that comes from a file is known here.
static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(|| Mutex::new(Known { secret: new_secret(), allowed: BTreeSet::new() }));
#[cfg(feature = "testing")]
thread_local!(static OTHER: std::cell::RefCell<Option<Known>> = const { std::cell::RefCell::new(None) });

fn known<T>(f: impl FnOnce(&mut Known) -> T) -> T {
    // a test that is another computer for a while
    #[cfg(feature = "testing")]
    if OTHER.with_borrow(|o| o.is_some()) {
        return OTHER.with_borrow_mut(|o| f(o.as_mut().unwrap()));
    }
    f(&mut KNOWN.lock().unwrap())
}

pub fn new_secret() -> Secret {
    // the standard library takes its keys from the system
    (RandomState::new().hash_one(0), RandomState::new().hash_one(1))
}
/// The one of this computer, before the first project is opened.
pub fn set_secret(s: Secret) {
    known(|k| k.secret = s);
}
#[allow(deprecated)]
fn secret(parts: &[&[u8]]) -> u64 {
    let (a, b) = known(|k| k.secret);
    let mut h = SipHasher::new_with_keys(a, b);
    for p in parts {
        h.write(&(p.len() as u64).to_le_bytes());
        h.write(p);
    }
    h.finish()
}
/// `project` is the number of the project it is a mark in, 0 for what this computer allows everywhere.
fn sum(p: &Plugin, state: Option<&PluginState>, project: u64) -> u64 {
    let state = state.map_or([0; 9], |s| {
        let mut all = [1; 9];
        all[1..].copy_from_slice(&s.own.to_le_bytes());
        all
    });
    secret(&[&project.to_le_bytes(), p.of.id.as_bytes(), &state])
}
fn open_sum(p: &Plugin, state: Option<&PluginState>) -> u64 {
    fnv(format!("{} {:?}", p.of.id, state.map(|s| s.id)).as_bytes())
}

/// Somebody at this computer has put it there, or said yes to it.
pub fn allow_plugin(p: &Plugin, state: Option<&PluginState>) {
    let sum = sum(p, state, 0);
    known(|k| _ = k.allowed.insert(sum));
}
pub fn plugin_allowed(p: &Plugin, state: Option<&PluginState>) -> bool {
    // without its bytes nothing goes to the plugin, `hold` says that they are missing
    let sum = sum(p, state, 0);
    state.is_some_and(|s| s.bytes.is_none()) || known(|k| k.allowed.contains(&sum))
}

impl Effect {
    pub fn plugin(&self) -> Option<&Plugin> {
        if let Fx::Plugin(p) = &self.fx { Some(p) } else { None }
    }
}

impl Project {
    /// every effect on sound, in all timelines and in what was cut out of them
    pub fn sound_effects(&self) -> impl Iterator<Item = &Effect> {
        let closed = self.media.iter().filter(|m| m.id != self.open).filter_map(|m| m.line.as_ref()).flat_map(|l| &l.0.buses);
        let strips = self.kept_tracks().chain(&self.buses).chain(closed);
        strips.flat_map(|t| t.effects.iter().chain(t.clips.iter().flat_map(|c| &c.sound_effects)))
    }
    pub fn each_sound_effect(&mut self, mut f: impl FnMut(&mut Effect)) {
        self.everywhere(|p| {
            for t in p.tracks.iter_mut().chain(&mut p.buses) {
                t.effects.iter_mut().chain(t.clips.iter_mut().flat_map(|c| &mut c.sound_effects)).for_each(&mut f);
            }
        });
    }
    /// Every plugin among the effects of the open timeline that is not switched off, and whether somebody hears it in these frames.
    /// Those in compound clips belong to the timelines of these.
    pub fn each_heard_plugin(&mut self, (from, to): (i64, i64), mut f: impl FnMut(&mut Effect, bool)) {
        let n = self.tracks.len();
        // a transition lets a clip begin earlier and end later
        let more = self.tracks.iter().flat_map(|t| &t.clips).filter_map(|c| Some(c.trans.as_ref()?.len)).max().unwrap_or(0);
        let (from, to) = (from - more, to + more);
        let brings = |t: &Track| self.hears(t) && t.clips.iter().any(|c| self.sounds(c) && c.start < to && c.end() > from);
        let mut heard: Vec<bool> = self.strips().map(brings).collect();
        // from the tracks into the groups, which can lie in each other
        while let Some(b) = (n..heard.len()).find(|b| {
            let of = self.buses[b - n].id;
            let goes = |(i, t): (usize, &Track)| heard[i] && t.goes().any(|to| to == of);
            !heard[*b] && self.hears(&self.buses[b - n]) && self.strips().enumerate().any(goes)
        }) {
            heard[b] = true;
        }
        let clips: BTreeSet<Id> = (0..n)
            .filter(|i| heard[*i])
            .flat_map(|i| &self.tracks[i].clips)
            .filter(|c| self.sounds(c) && c.start < to && c.end() > from)
            .map(|c| c.id)
            .collect();
        for (t, heard) in self.tracks.iter_mut().chain(&mut self.buses).zip(heard) {
            let of_clips = t.clips.iter_mut().flat_map(|c| {
                let heard = clips.contains(&c.id);
                c.sound_effects.iter_mut().map(move |e| (e, heard))
            });
            let all = t.effects.iter_mut().map(|e| (e, heard)).chain(of_clips);
            all.filter(|(e, _)| !e.off && matches!(e.fx, Fx::Plugin(_))).for_each(|(e, heard)| f(e, heard));
        }
    }
    /// Plugins that wait for a yes, each once.
    pub fn strange_plugins(&self) -> Vec<Plugin> {
        let mut all: Vec<Plugin> = vec![];
        for e in self.sound_effects() {
            let Some(p) = e.plugin().filter(|p| !plugin_allowed(p, e.state.as_ref())) else { continue };
            if !all.iter().any(|o| o.of == p.of) {
                all.push(*p);
            }
        }
        all
    }
    pub fn allow_plugins(&self) {
        self.sound_effects().for_each(|e| e.plugin().iter().for_each(|p| allow_plugin(p, e.state.as_ref())));
    }

    /// with the marks for all that is allowed here
    pub fn marked(&self) -> Project {
        Project { plugins: PluginParts { states: vec![], ..self.plugin_parts() }, ..self.clone() }
    }
    /// what goes into a file, see `packed`
    pub(super) fn plugin_parts(&self) -> PluginParts {
        let used: Vec<(&Plugin, Option<&PluginState>)> =
            self.sound_effects().filter_map(|e| Some((e.plugin()?, e.state.as_ref()))).collect();
        if used.is_empty() {
            return PluginParts::default();
        }
        let old = &self.plugins;
        let salt = if old.salt == 0 { new_secret().0 | 1 } else { old.salt };
        let known: BTreeSet<u64> = used.iter().map(|(p, s)| open_sum(p, *s)).collect();
        // those of others stay, they want to open it again too
        let mut marks: Vec<Mark> = old.marks.iter().copied().filter(|m| known.contains(&m.of)).collect();
        for (p, s) in used.iter().filter(|(p, s)| s.is_none_or(|s| s.bytes.is_some()) && plugin_allowed(p, *s)) {
            let m = Mark { of: open_sum(p, *s), by: sum(p, *s, salt) };
            if !marks.contains(&m) {
                marks.push(m);
            }
        }
        let mut seen = BTreeSet::new();
        let states = used.iter().filter_map(|u| u.1).filter(|s| seen.insert(s.id)).filter_map(|s| s.bytes());
        let states = states.map(|b| {
            let mut whole = b.to_vec();
            whole.resize(b.len().next_multiple_of(3), 0);
            SavedState { len: b.len(), data: to_base64(&whole) }
        });
        PluginParts { salt, marks, states: states.collect() }
    }

    /// Give the effects of a file their states back, and look which of them this computer knows.
    pub(super) fn unpack_plugins(&mut self) {
        let states: Vec<PluginState> = std::mem::take(&mut self.plugins.states)
            .into_iter()
            .filter_map(|s| {
                let mut bytes = from_base64(&s.data)?;
                bytes.truncate(s.len);
                PluginState::new(bytes)
            })
            .collect();
        let parts = self.plugins.clone();
        self.each_sound_effect(|e| {
            if let Some(s) = &mut e.state
                && s.bytes.is_none()
                && let Some(whole) = states.iter().find(|x| x.id == s.id)
            {
                *s = whole.clone();
            }
            let state = e.state.as_ref();
            if let Some(p) = e.plugin().filter(|_| state.is_none_or(|s| s.bytes.is_some())) {
                let own = sum(p, state, parts.salt);
                if parts.marks.iter().any(|m| m.by == own) {
                    allow_plugin(p, state);
                }
            }
            // whoever says yes to it hears from the player how late it is
            let plays = e.plugin().is_some_and(|p| state.is_none_or(|s| s.bytes.is_some()) && plugin_allowed(p, state));
            if let (false, Fx::Plugin(p)) = (plays, &mut e.fx) {
                p.delay = 0;
            }
        });
    }
}

#[cfg(test)]
#[path = "plugin_tests.rs"]
mod tests;
