mod calm;
mod check;
mod keymap;
mod light;
mod portable;
mod presets;
mod secrets;
#[cfg(test)]
mod tests;
mod window;

pub use calm::ask as ask_calm;
pub use light::{light_hint, light_off};
#[cfg(test)]
pub use presets::all as sets;
pub use secrets::{FREESOUND, PROXY};
pub use window::{GROUPS, MY_WORDS, Section, View, all, go, show};

use crate::light::{Light, now};
use crate::ui::shared::{Lists, Was, all_of, both};
use crate::ui::theme::{Density, Look};
use crate::ui::{Action, devices, export, keys, prompter, record, speech, split, voice};
use crate::update::Channel;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// When normal playback shows the small copies. Scrubbing always does, unless there are none.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum UseProxies {
    /// where the real pictures come too late
    #[default]
    Auto,
    Always,
    /// do not even make them
    Never,
}

/// how the sound tools were used last
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Tools {
    pub sync_mute: bool,
    pub sync_group: bool,
    pub sync_clock: bool,
}

impl Default for Tools {
    fn default() -> Self {
        Tools { sync_mute: true, sync_group: true, sync_clock: true }
    }
}

/// What the user chose for the whole program. Every field needs a default, so older files keep loading.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// only the shortcuts that differ from the defaults
    #[serde(deserialize_with = "known_keys")]
    pub keys: BTreeMap<Action, String>,
    /// what older versions can not read, and what is not for the whole window
    #[serde(deserialize_with = "known_more")]
    pub more_keys: Vec<keys::More>,
    /// gamepads, MIDI controllers and jog wheels do something
    pub devices: bool,
    /// what somebody has set on them, see devices/bind.rs for what is there without
    #[serde(deserialize_with = "devices::bind::known")]
    pub controls: Vec<devices::Bind>,
    /// code of a language, empty: that of the system
    pub language: String,
    /// a crash costs at most this much work
    pub autosave_secs: u64,
    pub hwaccel: bool,
    /// does less on a weak computer, see light.rs
    pub light: Light,
    /// that it has switched itself on was told
    pub light_told: bool,
    /// settings that light mode would change and somebody has set by hand, by their names here
    pub chosen: BTreeSet<String>,
    /// the scope that was looked at last
    pub scope: usize,
    /// lines of the preview picture, lower is faster
    pub preview_height: u32,
    pub proxies: UseProxies,
    /// while playing the picture gets smaller when the computer can not keep up
    pub smooth: bool,
    /// moving the playhead by hand plays what is there
    pub scrub_sound: bool,
    /// the timeline marks shots that come again and cuts that cut nothing
    pub show_twice: bool,
    pub cache_gb: u64,
    /// Parent of rustcut's cache, empty for the system default.
    pub cache_folder: PathBuf,
    pub undo_steps: usize,
    /// a click on a card of the library adds it, otherwise it only selects and a double click adds
    pub one_click: bool,
    /// a track goes when its last clip does
    pub drop_empty_tracks: bool,
    /// seconds of a new transition
    pub transition: f64,
    pub ui_scale: f32,
    pub accent: [u8; 3],
    pub look: Look,
    /// the buttons over the timeline, see timeline/toolbar.rs. Empty: those that rustcut comes with
    pub toolbar: Vec<String>,
    pub density: Density,
    /// whether the window moves less, None: as the system is set up. See calm.rs
    pub calm: Option<bool>,
    /// signal colours and scopes for who can not tell red from green, see theme::set_apart
    pub apart: bool,
    /// around New Year, see snow.rs
    pub snow: bool,
    /// security fixes are announced without it too
    pub ask_update: bool,
    /// keep looking while the program is open, every so many minutes
    pub poll_update: bool,
    pub poll_minutes: u32,
    /// for updates only, empty: as the system is set up
    pub proxy: String,
    /// what freesound.org gave this person, empty: none, or the one this version was built with
    pub freesound_key: String,
    /// What the file has instead of the two when the system keeps them, see secrets.rs. An older rustcut finds the fields empty.
    freesound_kept: String,
    proxy_kept: String,
    /// sounds from there that were used last
    pub sounds: Vec<crate::freesound::Found>,
    /// None: the channel this version comes from
    pub channel: Option<Channel>,
    /// the version that ran last, to say when it has changed
    pub last_version: String,
    /// the program that .rustcut files were given to, see opens.rs. Once for each, so what somebody changes later stays
    pub opens: PathBuf,
    /// and that it is offered for videos, which came later
    pub opens_videos: bool,
    pub recent: Vec<PathBuf>,
    /// computers in the network whose files may be opened
    pub computers: Vec<String>,
    /// effects out of projects that may run here, by their `effect_sum`
    pub effects: Vec<String>,
    /// what was used last from the search, by `search::What::key`
    pub searched: Vec<String>,
    /// fonts with a star, and those chosen last
    pub liked_fonts: Vec<String>,
    pub used_fonts: Vec<String>,
    /// the saved text style that new captions get, by its name. Empty: none of them
    pub caption_style: String,
    /// lessons of the tutorial that were done, by their key
    pub learned: Vec<String>,
    /// the step at which the first course goes on
    pub reached: String,
    /// show them when rustcut opens without a project
    pub start_page: bool,
    /// somebody has switched the magnet of the main track, so nobody has to explain it
    pub knows_magnet: bool,
    /// say in the Discord profile that rustcut is open
    pub discord: bool,
    /// an AI may see and edit the open project, see ui/mcp.rs
    pub ai: bool,
    /// folders it may take files from, besides those of the project
    pub ai_folders: Vec<PathBuf>,
    /// every video gets the small mark of rustcut. Not a part of `export`: choosing a preset would switch it off
    pub mark: bool,
    /// what the last export used
    pub export: export::Choice,
    /// what the last timeline for another editor used
    pub exchange: crate::ui::exchange::Choice,
    /// what the last recording used
    pub record: record::Choice,
    pub prompter: prompter::Choice,
    pub tools: Tools,
    pub speech: speech::Choice,
    /// names and terms, one on each line, see speech/known.rs
    pub words: String,
    /// every file is looked through, so that it is found by what is seen in it
    pub footage: bool,
    pub check_spelling: bool,
    pub voice: voice::Choice,
    pub split: split::Choice,
    pub export_presets: BTreeMap<String, export::Choice>,
    /// speed curves the user saved
    pub curves: BTreeMap<String, crate::model::Bend>,
    /// what new clips, effects and transitions begin with, ask `defaults()`
    pub own_defaults: crate::ui::defaults::Defaults,
    /// written by a newer rustcut, kept for it
    #[serde(flatten)]
    other: Map<String, Value>,
    /// what this person has set and the tutorial needs otherwise: `one_click` and `transition`
    #[serde(skip)]
    own: Option<(bool, f64)>,
    #[serde(skip)]
    was: Was,
    #[serde(skip)]
    secrets: secrets::Secrets,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            keys: BTreeMap::new(),
            more_keys: vec![],
            devices: true,
            controls: vec![],
            language: String::new(),
            autosave_secs: 5,
            hwaccel: true,
            light: Light::Auto,
            light_told: false,
            chosen: BTreeSet::new(),
            scope: 0,
            preview_height: 720,
            proxies: UseProxies::Auto,
            smooth: true,
            scrub_sound: true,
            show_twice: false,
            cache_gb: 20,
            cache_folder: PathBuf::new(),
            undo_steps: 200,
            one_click: true,
            drop_empty_tracks: true,
            transition: 0.5,
            ui_scale: 1.0,
            accent: crate::ui::theme::ACCENTS[0].0,
            look: Look::Dark,
            toolbar: vec![],
            density: Density::Usual,
            calm: None,
            apart: false,
            snow: true,
            ask_update: true,
            poll_update: true,
            poll_minutes: 10,
            proxy: String::new(),
            freesound_key: String::new(),
            freesound_kept: String::new(),
            proxy_kept: String::new(),
            sounds: vec![],
            channel: None,
            last_version: String::new(),
            opens: PathBuf::new(),
            opens_videos: false,
            recent: vec![],
            computers: vec![],
            effects: vec![],
            searched: vec![],
            liked_fonts: vec![],
            used_fonts: vec![],
            caption_style: String::new(),
            learned: vec![],
            reached: String::new(),
            start_page: true,
            knows_magnet: false,
            discord: false,
            ai: false,
            ai_folders: vec![],
            mark: false,
            export: Default::default(),
            exchange: Default::default(),
            record: Default::default(),
            prompter: Default::default(),
            tools: Default::default(),
            speech: Default::default(),
            words: String::new(),
            footage: false,
            check_spelling: true,
            voice: Default::default(),
            split: Default::default(),
            export_presets: BTreeMap::new(),
            curves: BTreeMap::new(),
            own_defaults: Default::default(),
            other: Map::new(),
            own: None,
            was: Default::default(),
            secrets: Default::default(),
        }
    }
}

pub fn config_dir() -> PathBuf {
    #[cfg(test)]
    return tests::own_dir();
    #[cfg(not(test))]
    crate::media::our_dir("APPDATA", "Library/Application Support", ("XDG_CONFIG_HOME", ".config"))
}

/// what light mode changes as long as nobody has chosen something else
pub const HEIGHT: &str = "preview_height";
pub const PROXIES: &str = "proxies";
pub const SNOW: &str = "snow";
/// Lines of the player in light mode. A picture takes half of the time of one with 720, and the small copies have 432.
const LIGHT_HEIGHT: u32 = 540;

impl Settings {
    /// Is this left to light mode? What was set before there was one counts too, when it is not as rustcut comes with it.
    fn left<T: PartialEq>(&self, name: &str, now: &T, usual: &T) -> bool {
        !self.chosen.contains(name) && now == usual
    }
    /// lines of the player
    pub fn player_lines(&self) -> u32 {
        let less = now().drawing && self.left(HEIGHT, &self.preview_height, &720);
        if less { LIGHT_HEIGHT } else { self.preview_height }
    }
    pub fn use_proxies(&self) -> UseProxies {
        let more = now().reading && self.left(PROXIES, &self.proxies, &UseProxies::Auto);
        if more { UseProxies::Always } else { self.proxies }
    }
    pub fn snows(&self) -> bool {
        self.snow && !self.is_calm() && !(now().drawing && self.left(SNOW, &self.snow, &true))
    }
    pub fn choose_lines(&mut self, lines: u32) {
        self.preview_height = lines;
        self.chosen.insert(HEIGHT.into());
    }
    pub fn choose_proxies(&mut self, p: UseProxies) {
        self.proxies = p;
        self.chosen.insert(PROXIES.into());
    }
}

const LENT: (bool, f64) = (true, 0.5);

impl Settings {
    /// is there a file with them? Not before rustcut has run once
    pub fn there() -> bool {
        config_dir().join("settings.json").exists()
    }
    /// `unlock` brings what the system keeps, without it the key and the proxy can be empty.
    pub fn load() -> Settings {
        let file = config_dir().join("settings.json");
        // a key and maybe a password, drafts and older versions of projects: nobody else on this computer needs to read those
        #[cfg(unix)]
        let _ = std::fs::set_permissions(config_dir(), std::os::unix::fs::PermissionsExt::from_mode(0o700));
        let mut s = Settings::default();
        if let Ok(bytes) = std::fs::read(&file) {
            let text = String::from_utf8_lossy(&bytes);
            let whole;
            (s, whole) = read(&text);
            if !whole {
                let _ = std::fs::write(config_dir().join("settings.broken.json"), without_secrets(&text));
            }
        }
        s.was = Was::now(&s);
        s.computers.iter().for_each(|c| crate::model::away::allow(c));
        crate::ui::plugins::secret();
        s.effects.iter().for_each(|e| crate::model::allow_effect(e));
        crate::media::start_cache(&s.cache_folder);
        s
    }
    /// As every new person has them. What is saved meanwhile is still what somebody has set.
    pub fn lend(&mut self) {
        self.own = Some((self.one_click, self.transition));
        (self.one_click, self.transition) = LENT;
    }
    /// has a new person's settings for a while
    pub fn lent(&self) -> bool {
        self.own.is_some()
    }
    pub fn take_back(&mut self) {
        let Some(own) = self.own.take() else { return };
        // changed on purpose meanwhile, that stays
        if self.one_click == LENT.0 {
            self.one_click = own.0;
        }
        if self.transition == LENT.1 {
            self.transition = own.1;
        }
    }
    /// what this window has changed, see shared.rs
    pub fn save(&mut self) -> Result<(), String> {
        self.save_to(&config_dir().join("settings.json"), |_, _| Ok(()))
    }

    fn save_to(&mut self, file: &std::path::Path, check: impl FnOnce(&Value, &Value) -> std::io::Result<()>) -> Result<(), String> {
        let lent = self.own.map(|own| {
            let now = (self.one_click, self.transition);
            self.take_back();
            (own, now)
        });
        let mut was = std::mem::take(&mut self.was);
        let lists: Lists = |k, w, t, m| match k {
            "recent" | "sounds" | "searched" => Some(both(w, t, m)),
            // what somebody has said yes to
            "computers" | "effects" => Some(all_of(w, t, m)),
            _ => None,
        };
        self.keep();
        let r = was.save_checked(file, &self.without_kept(), lists, check);
        // where nobody keeps the key it can be read in there
        #[cfg(unix)]
        let _ = std::fs::set_permissions(file, std::os::unix::fs::PermissionsExt::from_mode(0o600));
        self.was = was;
        if let Some((own, now)) = lent {
            (self.own, self.one_click, self.transition) = (Some(own), now.0, now.1);
        }
        r.map_err(|e| tf!("could not save the settings: {e}"))
    }
}

/// The text of a damaged file, whatever it looks like, without what is nobody's business.
fn without_secrets(text: &str) -> String {
    let secret = |l: &&str| ["\"freesound_", "\"proxy\"", "\"proxy_kept\"", "://"].iter().any(|s| l.contains(s));
    // we write a line for each value
    let end = if text.contains('\n') { '\n' } else { ',' };
    text.split_inclusive(end).filter(|l| !secret(l)).collect()
}

/// Take every field that makes sense and the default for the others. False when something was dropped.
fn read(text: &str) -> (Settings, bool) {
    let file = serde_json::from_str::<Map<String, Value>>(text);
    let mut whole = file.is_ok();
    let Ok(Value::Object(mut good)) = serde_json::to_value(Settings::default()) else { return Default::default() };
    for (k, v) in file.unwrap_or_else(|_| lines(text, &good)) {
        let old = good.insert(k.clone(), v);
        if serde_json::from_value::<Settings>(Value::Object(good.clone())).is_err() {
            whole = false;
            match old {
                Some(o) => good.insert(k, o),
                None => good.remove(&k),
            };
        }
    }
    let mut s: Settings = serde_json::from_value(Value::Object(good)).unwrap_or_default();
    s.autosave_secs = s.autosave_secs.clamp(1, 600);
    s.preview_height = s.preview_height.clamp(144, 4320);
    s.cache_gb = s.cache_gb.clamp(1, 2000);
    s.undo_steps = s.undo_steps.clamp(10, 10_000);
    s.transition = s.transition.clamp(0.04, 10.0);
    s.ui_scale = s.ui_scale.clamp(0.5, 3.0);
    s.own_defaults.tidy();
    s.prompter.speed = s.prompter.speed.clamp(40.0, 320.0);
    s.prompter.size = s.prompter.size.clamp(20.0, 200.0);
    s.poll_minutes = s.poll_minutes.clamp(5, 1440); // GitHub allows 60 looks an hour for everyone behind one address
    (s, whole)
}

/// The file is cut off or has a typo. We write one value per line, so read it line by line.
fn lines(text: &str, known: &Map<String, Value>) -> Map<String, Value> {
    let (mut out, mut keys) = (Map::new(), Map::new());
    for l in text.lines() {
        let l = l.trim().trim_matches(',');
        for (k, v) in serde_json::from_str::<Map<String, Value>>(&format!("{{{l}}}")).unwrap_or_default() {
            if serde_json::from_value::<Action>(Value::String(k.clone())).is_ok() {
                keys.insert(k, v);
            } else if known.contains_key(&k) {
                out.insert(k, v);
            }
        }
    }
    if !keys.is_empty() {
        out.insert("keys".into(), Value::Object(keys));
    }
    out
}

/// one unknown action or key must not cost all the others
fn known_keys<'d, D: Deserializer<'d>>(d: D) -> Result<BTreeMap<Action, String>, D::Error> {
    let all = Map::<String, Value>::deserialize(d)?;
    Ok(all
        .into_iter()
        .filter_map(|(a, k)| {
            let k = k.as_str()?.to_string();
            let a = serde_json::from_value(Value::String(a)).ok()?;
            let k = if k.is_empty() { k } else { keys::parse(&k).map(|s| keys::write(s.modifiers, s.logical_key))? };
            Some((a, k))
        })
        .collect())
}

fn known_more<'d, D: Deserializer<'d>>(d: D) -> Result<Vec<keys::More>, D::Error> {
    let all = Vec::<Value>::deserialize(d)?;
    Ok(all
        .into_iter()
        .filter_map(|v| {
            let m: keys::More = serde_json::from_value(v).ok()?;
            Some(keys::More { key: keys::clean(&m.key)?, ..m })
        })
        .collect())
}
