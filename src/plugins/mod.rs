//! Plugins for sound, each file in a process of its own: what crashes or hangs there takes only its own sound with it.
//! This is the side of rustcut, audio/plugin.rs is the effect in the mixer. The process is side.rs, and the memory between the
//! two is shared.rs.
//!
//! A chunk that is handed out is taken back `AHEAD` chunks later. So the plugins work side by side while the mixer goes on, and
//! one wake is enough for a block. What waiting for every answer costs is in docs/DECISIONS.md.
mod clap;
mod header;
mod kinds;
mod parts;
mod shared;
mod side;
#[cfg(test)]
mod test_plugin;
#[cfg(test)]
mod test_vst2;
#[cfg(test)]
mod test_vst3;
#[cfg(test)]
mod tests;
mod vst2;
mod vst2_api;
mod vst3;
mod window;

use crate::audio::{Chunk, Whose};
use crate::lock::{Condvar, Mutex};
use crate::model::{Effect, Fx, Plugin, PluginState, Project, STATE_MOST, Value, allow_plugin, plugin_allowed, plugin_value};
use shared::{CHANGES, ERRS, FROM, SLEEPS, Shared, WANTED};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

pub use kinds::program;
pub use parts::{About, without_bits};
use parts::{packed, unpacked};
pub use side::{look, run};

/// chunks between handing one out and taking it back
pub const AHEAD: usize = 4;
/// how long loading one may take, some read a lot of samples
const LOADS: Duration = Duration::from_secs(60);
/// how long one may take to say what is in it
const LOOKS: Duration = Duration::from_secs(20);
/// how long an export waits for one chunk
const HANGS: Duration = Duration::from_secs(10);
/// how long a process may take to end
const ENDS: Duration = Duration::from_secs(3);
/// so long one that nobody uses stays, for the next jump of the playhead
const IDLE: Duration = Duration::from_secs(30);
/// A plugin that dies is started again once.
const LIVES: u32 = 2;
/// so often one gets a piece of sound before its delay counts, when it does not stay the same earlier
const TRIES: usize = 20;

/// What there is to know about all of them.
struct All {
    /// In which file the plugin with this id is. A project only knows the id.
    /// One for 64 bit and one for 32, which only counts when there is no other.
    known: BTreeMap<String, [Option<PathBuf>; 2]>,
    /// By file. VST2 plugins of that time are often not made to be opened twice in one process, so there each has its own number.
    running: BTreeMap<(PathBuf, u32), Weak<Process>>,
    deaths: BTreeMap<PathBuf, u32>,
    /// these are too slow for playing here
    slow: Vec<String>,
    /// Those that do not work while playing with this state, and why. Somebody was told.
    broken: Vec<((String, Option<u64>), String)>,
    /// effects whose plugin is later than the project says: where, which with which state, and samples
    late: Vec<(Seat, (String, Option<u64>), u32)>,
    idle: Vec<(Arc<Plug>, Instant)>,
    news: Vec<String>,
}
static ALL: Mutex<All> = Mutex::new(All {
    known: BTreeMap::new(),
    running: BTreeMap::new(),
    deaths: BTreeMap::new(),
    slow: vec![],
    broken: vec![],
    late: vec![],
    idle: vec![],
    news: vec![],
});

/// where an effect is: on what, and the how manieth there
pub type Seat = (Whose, usize);

/// what is called when there is something new for the window of rustcut
static BELL: Mutex<Option<Box<dyn Fn() + Send>>> = Mutex::new(None);
pub fn on_news(f: impl Fn() + Send + 'static) {
    *BELL.lock().unwrap() = Some(Box::new(f));
}
fn ring() {
    BELL.lock().unwrap().iter().for_each(|f| f());
}

/// The plugin with this id, "clap:", "vst3:" or "vst2:" and what its maker calls it, is in this file.
pub fn know(id: &str, file: &Path, bits32: bool) {
    let mut all = ALL.lock().unwrap();
    all.known.entry(id.into()).or_default()[bits32 as usize] = Some(file.into());
    all.broken.retain(|b| b.0.0 != id);
}
/// what went wrong since somebody asked last, each a sentence for the window
pub fn news() -> Vec<String> {
    std::mem::take(&mut ALL.lock().unwrap().news)
}
/// Ends those nobody has used for a while. Now and then, from any thread.
pub fn tidy() {
    let old: Vec<_> = ALL.lock().unwrap().idle.extract_if(.., |i| i.1.elapsed() > IDLE && !i.0.shows.load(Relaxed)).collect();
    drop(old); // outside of the lock, they may be the last of their process
}

/// Why there is no sound from a plugin. Everything but `Loads` stays as it is.
#[derive(Clone, PartialEq, Debug)]
pub enum No {
    Loads,
    Missing,
    /// it came with a project of somebody else, and nobody has said yes
    Stranger,
    /// it crashed too often, `news` has said so
    Off,
    /// it does not keep up while playing
    Slow,
    /// it said that it could not make this chunk
    Errs,
    /// a sentence
    Broken(String),
}

impl No {
    pub fn says(&self, name: &str) -> String {
        match self {
            No::Loads => tf!("The plugin {name} has stopped responding"),
            No::Missing => tf!("The plugin {name} isn't installed here"),
            No::Off => tf!("The plugin {name} has crashed"),
            No::Slow => tf!("The plugin {name} is too slow for this computer"),
            No::Stranger => tf!(
                "The plugin {name} is waiting for your yes, because this project comes from another computer. Open the project in rustcut to switch it on"
            ),
            No::Errs => tf!("{name}: {}", t!("The plugin reports an error")),
            No::Broken(why) => tf!("{name}: {why}"),
        }
    }
}

struct Process {
    file: PathBuf,
    /// only for the number that says whether it sleeps
    shared: Shared,
    /// lines that wait until it has started
    input: Mutex<Result<ChildStdin, String>>,
    plugs: Mutex<BTreeMap<u32, Weak<Plug>>>,
    dead: AtomicBool,
    #[cfg(test)]
    pid: AtomicU32,
    _ticks: Ticks,
}

/// Windows looks at its clock every 15.6 ms, and so long every wait can take that should be over after 5. As long as this is there
/// it looks every millisecond.
struct Ticks;
#[cfg(windows)]
#[link(name = "winmm")]
unsafe extern "system" {
    fn timeBeginPeriod(ms: u32) -> u32;
    fn timeEndPeriod(ms: u32) -> u32;
}
impl Ticks {
    fn new() -> Ticks {
        #[cfg(windows)]
        // SAFETY: it takes a number
        unsafe {
            timeBeginPeriod(1);
        }
        Ticks
    }
}
impl Drop for Ticks {
    fn drop(&mut self) {
        #[cfg(windows)]
        // SAFETY: `new` has said the same number
        unsafe {
            timeEndPeriod(1);
        }
    }
}

impl Process {
    fn start(file: &Path) -> std::io::Result<Arc<Process>> {
        let shared = Shared::new()?;
        let first = format!("{}\n", shared.path().display());
        let p = Arc::new(Process {
            file: file.into(),
            shared,
            input: Mutex::new(Err(first)),
            plugs: Default::default(),
            dead: AtomicBool::new(false),
            #[cfg(test)]
            pid: AtomicU32::new(0),
            _ticks: Ticks::new(),
        });
        let me = Arc::downgrade(&p);
        let file = file.to_path_buf();
        // starting a program takes longer than a block of sound
        std::thread::spawn(move || {
            let child = command(&file, false).and_then(|mut c| c.spawn());
            let mut child = match child {
                Ok(c) => c,
                Err(e) => {
                    if let Some(p) = me.upgrade() {
                        p.died(Err(e));
                    }
                    return;
                }
            };
            #[cfg(test)]
            me.upgrade().iter().for_each(|p| p.pid.store(child.id(), SeqCst));
            let (input, output) = (child.stdin.take(), child.stdout.take());
            if let (Some(p), Some(mut input)) = (me.upgrade(), input) {
                let mut waits = p.input.lock().unwrap();
                if let Err(lines) = &*waits {
                    _ = input.write_all(lines.as_bytes());
                }
                *waits = Ok(input);
            }
            for l in BufReader::new(output.expect("it is a pipe")).lines().map_while(Result::ok) {
                let Some(p) = me.upgrade() else { break };
                p.heard(&l);
            }
            match me.upgrade() {
                Some(p) => p.died(Ok(child)),
                // the last plug was pulled, its input is closed
                None => ends(child),
            }
        });
        Ok(p)
    }

    fn say(&self, line: &str) {
        match &mut *self.input.lock().unwrap() {
            Ok(input) => _ = input.write_all(line.as_bytes()),
            Err(waits) => *waits += line,
        }
    }
    fn wake(&self) {
        if self.shared.at(SLEEPS).swap(0, SeqCst) == 1 {
            self.say("wake\n");
        }
    }

    fn plug(&self, n: u32) -> Option<Arc<Plug>> {
        self.plugs.lock().unwrap().get(&n)?.upgrade()
    }
    fn heard(&self, line: &str) {
        let mut words = line.splitn(3, ' ');
        let (what, n, rest) = (words.next(), words.next().and_then(|n| n.parse().ok()), words.next().unwrap_or(""));
        let Some(plug) = n.and_then(|n| self.plug(n)) else { return };
        match what {
            Some("here") => plug.set(match rest.parse().unwrap_or(0) {
                d if d > Plugin::LATEST => Err(too_late()),
                d => Ok(d),
            }),
            Some("bad") => plug.set(Err(No::Broken(translated(rest)))),
            Some("woke") => plug.set_nothing(),
            Some("state") => {
                *plug.says.lock().unwrap() = Some(unpacked(rest).ok_or(rest == "large"));
                plug.set_nothing();
            }
            Some("value") => {
                if let (Err(list), Some(p)) = (&mut *plug.list.lock().unwrap(), Param::read(rest)) {
                    list.push(p);
                }
            }
            Some("values") => {
                let mut list = plug.list.lock().unwrap();
                if let Err(l) = &mut *list {
                    *list = Ok(Arc::new(std::mem::take(l)));
                }
            }
            Some("text") => {
                if let Some((of, text)) = rest.split_once('\t')
                    && let Some((id, bits)) = of.split_once(' ')
                    && let (Ok(id), Ok(bits)) = (id.parse(), bits.parse())
                {
                    plug.words.lock().unwrap().insert((id, bits), Some(text.into()));
                }
            }
            Some("delay") => {
                plug.asks.store(false, SeqCst);
                plug.set_nothing();
            }
            Some("catch") => {
                plug.catches.store(false, SeqCst);
                plug.set_nothing();
            }
            Some("turned") => {
                if let Some((id, v)) = rest.split_once(' ')
                    && let (Ok(id), Ok(v)) = (id.parse(), v.parse::<f32>())
                {
                    plug.hand.lock().unwrap().turned.insert(id, v);
                }
                ring();
            }
            Some("own") => {
                let state = unpacked(rest).map(|s| if s.is_empty() { None } else { PluginState::new(s) });
                if let Some(s) = state.as_ref().and_then(|s| s.as_ref()) {
                    plug.said.lock().unwrap().push(s.id());
                }
                if state.is_none() {
                    plug.not_saved(rest == "large");
                }
                plug.hand.lock().unwrap().state = state;
                ring();
            }
            Some("window") => {
                let (there, why) = rest.split_once(' ').unwrap_or((rest, ""));
                plug.hand.lock().unwrap().window = Some(if why.is_empty() { Ok(there == "1") } else { Err(translated(why)) });
                ring();
            }
            _ => return,
        }
        [&plug.shared, &self.shared].into_iter().for_each(Shared::is_open);
    }
    /// It ended by itself, or could not even begin.
    fn died(&self, child: std::io::Result<Child>) {
        self.dead.store(true, SeqCst);
        let name = self.file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let mut all = ALL.lock().unwrap();
        let deaths = all.deaths.entry(self.file.clone()).or_default();
        *deaths += 1;
        let again = *deaths < LIVES;
        let (news, why) = match child {
            Err(e) => {
                let why = tf!("Its program couldn't be started: {}", crate::model::plain(&e));
                (No::Broken(why.clone()).says(&name), why)
            }
            Ok(mut c) => {
                let how = c.wait().map_or(String::new(), |s| format!(" ({s})"));
                let news = if again {
                    tf!("The plugin {name} has crashed{how} and was restarted")
                } else {
                    tf!("The plugin {name} has crashed again{how}, so it stays off until you restart rustcut")
                };
                (news, tf!("The plugin {name} has crashed{how}"))
            }
        };
        all.news.push(news);
        // what idles in it is of no use any more
        let gone: Vec<_> = all.idle.extract_if(.., |i| std::ptr::eq(&*i.0.process, self)).collect();
        drop(all);
        drop(gone);
        ring();
        let plugs: Vec<_> = self.plugs.lock().unwrap().values().filter_map(Weak::upgrade).collect();
        plugs.iter().for_each(|p| p.set(Err(No::Broken(why.clone()))));
    }
}

/// It has nothing to do any more and ends itself, or it hangs.
fn ends(mut child: Child) {
    let begin = Instant::now();
    while matches!(child.try_wait(), Ok(None)) && begin.elapsed() < ENDS {
        std::thread::sleep(Duration::from_millis(20));
    }
    _ = child.kill();
    _ = child.wait();
}

/// The program beside this one that runs plugins for 32 bit, see plugin32/. Only Windows has such plugins.
fn small() -> Option<PathBuf> {
    let file = std::env::current_exe().ok()?.with_file_name("rustcut-plugin32.exe");
    (cfg!(windows) && file.is_file()).then_some(file)
}

/// This program as the one that runs a plugin, or only looks what is in the file.
fn command(file: &Path, look: bool) -> std::io::Result<Command> {
    let small = small().filter(|_| kinds::is_vst2(file) && is_bits32(file));
    let mut c = Command::new(small.clone().map_or_else(std::env::current_exe, Ok)?);
    if !cfg!(test) || small.is_some() {
        c.arg("plugin").args(look.then_some("look")).arg(file);
    }
    #[cfg(test)]
    if small.is_none() {
        c.args(["--exact", "plugins::tests::the_other_side", "--ignored", "--nocapture"])
            .env("RUSTCUT_TEST_PLUGIN", file)
            .env("RUSTCUT_TEST_LOOK", look.to_string());
    }
    c.env("RUSTCUT_SPEAK", crate::lang::now().code);
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // no console window
    Ok(c)
}

/// A plugin on one pair of speakers of one strip.
pub struct Plug {
    id: String,
    n: u32,
    process: Arc<Process>,
    shared: Shared,
    /// its delay in samples once it is there
    state: Mutex<Result<u32, No>>,
    news: Condvar,
    /// which state it was told last, and the one it has said itself, see `saved`
    told: Mutex<Option<u64>>,
    says: Mutex<Option<Result<Vec<u8>, bool>>>,
    /// the values that were turned in it, they stay so when it idles
    turned: Mutex<BTreeMap<u32, f32>>,
    /// Which effect it plays. Two can be alike, and only one of them is in the window.
    seat: Mutex<Option<Seat>>,
    /// Its own window is open, so this one plays wherever its effect is played.
    shows: AtomicBool,
    /// what somebody has done in that window
    hand: Mutex<Hand>,
    /// the states it has said by itself since it was told one, and which the project does not know yet
    said: Mutex<Vec<u64>>,
    /// all values it has, complete once it is an `Ok`
    list: Mutex<Result<Arc<Vec<Param>>, Vec<Param>>>,
    asked: AtomicBool,
    /// what it writes for a value, None while it is asked
    words: Mutex<HashMap<(u32, u32), Option<String>>>,
    /// how late it is was asked, and what a hand has just done in its window
    asks: AtomicBool,
    catches: AtomicBool,
    /// see `hold_as`
    offline: bool,
    /// the number of the next chunk, numbers never come again
    next: AtomicU32,
    /// Its last chunk came too late. Until it has caught up nobody who is in a hurry waits for it, the others need that time.
    behind: AtomicBool,
}

/// What comes out of the window of a plugin.
#[derive(Default)]
struct Hand {
    turned: BTreeMap<u32, f32>,
    /// how it is set afterwards, `Some(None)` when it has nothing to say about that
    state: Option<Option<PluginState>>,
    /// it is open, or closed, or why it can not be opened
    window: Option<Result<bool, String>>,
}

impl Plug {
    fn set(&self, to: Result<u32, No>) {
        *self.state.lock().unwrap() = to;
        self.news.notify_all();
    }
    fn set_nothing(&self) {
        // whoever is about to wait has the lock
        drop(self.state.lock().unwrap());
        self.news.notify_all();
    }
    /// its delay in samples
    pub fn state(&self) -> Result<u32, No> {
        self.state.lock().unwrap().clone()
    }

    /// It has to be set like this from the next chunk on.
    pub fn tell(&self, state: Option<&PluginState>) {
        let Some((id, bytes)) = state.and_then(|s| Some((s.id(), s.bytes()?))) else { return };
        let mut told = self.told.lock().unwrap();
        if told.replace(id) == Some(id) {
            return;
        }
        // It comes from its own window, so it is set like this or is already further on.
        let mut said = self.said.lock().unwrap();
        if let Some(i) = said.iter().position(|s| *s == id) {
            said.drain(..=i);
            return;
        }
        said.clear();
        self.turned.lock().unwrap().clear();
        // chunks that are handed out meanwhile wait for it on the other side
        self.shared.at(CHANGES).store(1, SeqCst);
        self.set(Err(No::Loads));
        // stays English
        self.process.say(&format!("load {} {}\n", self.n, packed(bytes)));
    }
    /// Its process has ended by itself.
    pub fn died(&self) -> bool {
        self.process.dead.load(SeqCst)
    }
    /// How many samples late it is now that it has done all it was handed. This waits for it.
    pub fn delay(&self) -> Result<u32, No> {
        self.asks.store(true, SeqCst);
        // stays English
        self.answer(&format!("delay {}\n", self.n), &self.asks, HANGS)?;
        self.state()
    }
    /// Says this and waits until `flag` is off again.
    fn answer(&self, line: &str, flag: &AtomicBool, most: Duration) -> Result<(), No> {
        self.process.say(line);
        let begin = Instant::now();
        let mut state = self.state.lock().unwrap();
        while flag.load(SeqCst) {
            if let Err(no) = &*state
                && *no != No::Loads
            {
                return Err(no.clone());
            }
            let left = most.saturating_sub(begin.elapsed());
            if left.is_zero() {
                return Err(No::Loads);
            }
            state = self.news.wait_timeout(state, left).unwrap().0;
        }
        Ok(())
    }
    /// Lets it run in silence with these values and forget that.
    pub fn prepare(&self, turned: &[(u32, f32)]) -> Result<(), No> {
        for i in 0..AHEAD * 2 {
            let k = self.hand(&[[0.0; 2]; crate::audio::CHUNK], if i == 0 { turned } else { &[] });
            self.take(k)?;
        }
        self.delay()?;
        self.shared.at(FROM).store(self.next.load(SeqCst), SeqCst);
        Ok(())
    }
    /// How late it is with these values. Many only know once they have run, so it gets silence and then noise.
    fn tried(&self, turned: &[(u32, f32)]) -> Result<u32, No> {
        let mut noise = 1u32;
        let mut last = None;
        for round in 0..TRIES {
            let mut all = [0; AHEAD * 2].map(|_| [[0.0; 2]; crate::audio::CHUNK]);
            for v in all.iter_mut().flatten().flatten().filter(|_| round > 1) {
                noise = noise.wrapping_mul(1664525).wrapping_add(1013904223);
                *v = (noise >> 16) as f32 / 65536.0 * 0.2 - 0.1;
            }
            let all: Vec<u32> = all.iter().enumerate().map(|(i, c)| self.hand(c, if round + i == 0 { turned } else { &[] })).collect();
            all.into_iter().try_for_each(|k| self.take(k).map(|_| ()))?;
            let now = self.delay()?;
            if round > 3 && last.replace(now) == Some(now) {
                break;
            }
            last = Some(now);
        }
        last.ok_or(No::Loads)
    }

    /// How it is set now. None when it has nothing to say about that.
    fn saved(&self) -> Result<Option<PluginState>, No> {
        *self.says.lock().unwrap() = None;
        // stays English
        self.process.say(&format!("save {}\n", self.n));
        let begin = Instant::now();
        loop {
            let state = self.state.lock().unwrap();
            if let Some(s) = self.says.lock().unwrap().take() {
                drop(state);
                let bytes = match s {
                    Ok(b) => b,
                    Err(true) => return Err(No::Broken(most())),
                    // it works all the same
                    Err(false) => {
                        self.not_saved(false);
                        vec![]
                    }
                };
                return Ok(if bytes.is_empty() { None } else { PluginState::new(bytes) });
            }
            state.clone()?;
            let left = HANGS.saturating_sub(begin.elapsed());
            if left.is_zero() {
                return Err(No::Loads);
            }
            drop(self.news.wait_timeout(state, left).unwrap());
        }
    }

    /// All values that can be turned. None until it has said them, ask again.
    // stays English
    pub fn list(&self) -> Option<Arc<Vec<Param>>> {
        if self.state().is_ok() && !self.asked.swap(true, SeqCst) {
            self.process.say(&format!("values {}\n", self.n));
        }
        self.list.lock().unwrap().as_ref().ok().cloned()
    }
    /// It is set like this from now on and has to say its values anew. False when it has not said the last ones yet.
    pub fn ask_again(&self, state: Option<&PluginState>) -> bool {
        let mut list = self.list.lock().unwrap();
        if list.is_err() || state.is_none() {
            return false;
        }
        *list = Err(vec![]);
        drop(list);
        self.tell(state);
        self.asked.store(false, SeqCst);
        true
    }
    /// What it writes for this value, like "-12 dB". None until it has said it, ask again.
    // stays English
    pub fn words(&self, id: u32, v: f32) -> Option<String> {
        let mut words = self.words.lock().unwrap();
        if let Some(w) = words.get(&(id, v.to_bits())) {
            return w.clone();
        }
        // whoever drags a slider goes through many
        if words.len() > 5000 {
            words.clear();
        }
        words.insert((id, v.to_bits()), None);
        self.process.say(&format!("text {} {id} {}\n", self.n, v.to_bits()));
        None
    }

    /// Says that its settings are not in the project, because they are too large or because it could not say them.
    fn not_saved(&self, large: bool) {
        let name = self.process.file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let why = if large { most() } else { t!("It couldn't save its settings, so the project doesn't have them").into() };
        ALL.lock().unwrap().news.push(No::Broken(why).says(&name));
    }

    /// Hands out the next chunk and gives its number.
    pub fn hand(&self, chunk: &Chunk, turned: &[(u32, f32)]) -> u32 {
        if !turned.is_empty() {
            self.turned.lock().unwrap().extend(turned.iter().copied());
        }
        let k = self.next.fetch_add(1, SeqCst);
        self.shared.hand(k, chunk, turned);
        TOUCHED.with_borrow_mut(|t| {
            if !t.iter().any(|p| Arc::ptr_eq(p, &self.process)) {
                t.push(self.process.clone());
            }
        });
        k
    }

    /// The chunk with this number, and how many samples late the plugin was. `No::Loads` when it is not there in time.
    pub fn take(&self, k: u32) -> Result<(Chunk, u32), No> {
        self.taken(k).and_then(|c| match c.1 {
            ERRS => Err(No::Errs),
            d if d > Plugin::LATEST => Err(too_late()),
            _ => Ok(c),
        })
    }
    fn taken(&self, k: u32) -> Result<(Chunk, u32), No> {
        if let Some(c) = self.shared.back(k) {
            self.behind.store(false, Relaxed);
            return Ok(c);
        }
        wake_all();
        if hurries() && self.behind.load(Relaxed) {
            self.state()?;
            return Err(No::Loads);
        }
        let begin = Instant::now();
        let r = self.wait(k);
        self.behind.store(r.is_err(), Relaxed);
        HURRY.set(HURRY.get().map(|h| h.saturating_sub(begin.elapsed())));
        r
    }
    fn wait(&self, k: u32) -> Result<(Chunk, u32), No> {
        let mut state = self.state.lock().unwrap();
        if HURRY.get().is_none() {
            let loads = |s: &mut Result<u32, No>| *s == Err(No::Loads);
            state = self.news.wait_timeout_while(state, LOADS, loads).unwrap().0;
            if *state == Err(No::Loads) {
                return Err(too_long());
            }
        }
        state.clone()?;
        let begin = Instant::now();
        let most = HURRY.get().unwrap_or(HANGS);
        loop {
            self.shared.at(WANTED).store(k + 1, SeqCst);
            if let Some(c) = self.shared.back(k) {
                return Ok(c);
            }
            state.clone()?;
            let left = most.saturating_sub(begin.elapsed());
            if left.is_zero() {
                return Err(No::Loads);
            }
            state = self.news.wait_timeout(state, left).unwrap().0;
        }
    }
}

// stays English
impl Drop for Plug {
    fn drop(&mut self) {
        self.process.plugs.lock().unwrap().remove(&self.n);
        self.process.say(&format!("end {}\n", self.n));
    }
}

/// What the process of a plugin says is English when it is the small program, and the name of a step may be behind it.
fn translated(why: &str) -> String {
    match why.rsplit_once(" (") {
        Some((why, step)) => format!("{} ({step}", t!(why)),
        None => t!(why).into(),
    }
}
fn too_late() -> No {
    No::Broken(t!("It says that it's more than 10 seconds late").into())
}
fn too_long() -> No {
    No::Broken(tf!("It took longer than {} seconds to start", LOADS.as_secs()))
}
fn most() -> String {
    tf!("Its settings are larger than {} MB", STATE_MOST >> 20)
}

/// a value of a plugin
pub struct Param {
    pub of: &'static Value,
    /// as it was when somebody asked
    pub now: f32,
    /// where its maker has put it, like "Band 1/Filter"
    pub part: String,
}

impl Param {
    fn read(line: &str) -> Option<Param> {
        let [id, min, max, default, now, step, name, part] = line.split('\t').collect::<Vec<_>>()[..] else { return None };
        let n = |t: &str| t.parse::<f32>().ok();
        let of = plugin_value(id.parse().ok()?, name, [n(min)?, n(max)?, n(default)?], n(step)?);
        Some(Param { of, now: n(now)?.clamp(of.min, of.max), part: part.into() })
    }
}

/// Holds a plug as long as somebody uses it. Then it idles for the next one, who may need it in a moment after a jump.
pub struct Hold(Arc<Plug>);
impl std::ops::Deref for Hold {
    type Target = Plug;
    fn deref(&self) -> &Plug {
        &self.0
    }
}
impl Drop for Hold {
    fn drop(&mut self) {
        if !self.0.process.dead.load(SeqCst) && !matches!(self.0.state(), Err(No::Broken(_))) {
            ALL.lock().unwrap().idle.push((self.0.clone(), Instant::now()));
        }
    }
}

/// One of these plugins, for a new piece of sound. It may still be loading.
/// `turned` are the values it will be told.
pub fn hold(p: &Plugin, state: Option<&PluginState>, turned: &[(u32, f32)], seat: Option<Seat>) -> Result<Hold, No> {
    let h = hold_as(p, state, turned, !hurries(), seat)?;
    *h.seat.lock().unwrap() = seat.filter(|_| hurries());
    Ok(h)
}
/// `offline`: it may take its time, some do it better then
fn hold_as(p: &Plugin, state: Option<&PluginState>, turned: &[(u32, f32)], offline: bool, seat: Option<Seat>) -> Result<Hold, No> {
    let id = &p.of.id;
    if !plugin_allowed(p, state) {
        return Err(No::Stranger);
    }
    if state.is_some_and(|s| s.bytes().is_none()) {
        return Err(No::Broken(t!("Its settings are missing from the project").into()));
    }
    let told = state.map(PluginState::id);
    let mut all = ALL.lock().unwrap();
    if HURRY.get().is_some() && all.slow.iter().any(|s| s == id) {
        return Err(No::Slow);
    }
    let file = loop {
        let files = all.known.get_mut(id).ok_or(No::Missing)?;
        let Some(file) = files.iter_mut().find(|f| f.is_some()) else {
            all.known.remove(id);
            return Err(No::Missing);
        };
        // somebody may have removed it since it was found
        match file.take_if(|f| !f.exists() && !in_tests(f)) {
            Some(_) => {}
            None => break file.clone().expect("it was there a moment ago"),
        }
    };
    let own = id.split_once(':').map_or("", |i| i.1);
    if all.deaths.get(&file).is_some_and(|d| *d >= LIVES) {
        return Err(No::Off);
    }
    let fits = |p: &Plug| p.turned.lock().unwrap().keys().all(|id| turned.iter().any(|t| t.0 == *id));
    // whoever turns something in a window wants to hear that one
    let shown = |i: &(Arc<Plug>, Instant)| {
        i.0.shows.load(SeqCst) && i.0.id == *id && *i.0.seat.lock().unwrap() == seat && !i.0.process.dead.load(SeqCst)
    };
    if let Some(i) = all.idle.iter().rposition(|i| hurries() && seat.is_some() && shown(i)) {
        let plug = all.idle.swap_remove(i).0;
        plug.shared.at(FROM).store(plug.next.load(SeqCst), SeqCst);
        if !fits(&plug) {
            *plug.told.lock().unwrap() = None;
        }
        plug.tell(state);
        return Ok(Hold(plug));
    }
    // Many plugins keep something of the sound before when they are told to forget it. An export has to be the same every time, so
    // it gets a new one.
    let idles = |i: &(Arc<Plug>, Instant)| {
        hurries()
            && i.0.id == *id
            && !i.0.shows.load(SeqCst)
            && !i.0.offline
            && *i.0.told.lock().unwrap() == told
            && fits(&i.0)
            && !i.0.process.dead.load(SeqCst)
    };
    if let Some(i) = all.idle.iter().rposition(idles) {
        let plug = all.idle.swap_remove(i).0;
        plug.shared.at(FROM).store(plug.next.load(SeqCst), SeqCst);
        return Ok(Hold(plug));
    }
    let broken = |e: std::io::Error| No::Broken(crate::model::plain(&e));
    static N: AtomicU32 = AtomicU32::new(1);
    let n = N.fetch_add(1, Relaxed);
    let alone = if kinds::is_vst2(&file) { n } else { 0 };
    let place = (file, alone);
    let process = match all.running.get(&place).and_then(Weak::upgrade).filter(|p| !p.dead.load(SeqCst)) {
        Some(p) => p,
        None => {
            let p = Process::start(&place.0).map_err(broken)?;
            all.running.retain(|_, p| p.strong_count() > 0);
            all.running.insert(place, Arc::downgrade(&p));
            p
        }
    };
    drop(all);
    let plug = Arc::new(Plug {
        id: id.clone(),
        n,
        process: process.clone(),
        shared: Shared::new().map_err(broken)?,
        state: Mutex::new(Err(No::Loads)),
        news: Condvar::new(),
        next: AtomicU32::new(0),
        behind: AtomicBool::new(false),
        told: Mutex::new(told),
        says: Mutex::new(None),
        turned: Default::default(),
        seat: Mutex::new(None),
        shows: AtomicBool::new(false),
        hand: Default::default(),
        said: Default::default(),
        asks: AtomicBool::new(false),
        catches: AtomicBool::new(false),
        offline,
        list: Mutex::new(Err(vec![])),
        asked: AtomicBool::new(false),
        words: Default::default(),
    });
    process.plugs.lock().unwrap().insert(plug.n, Arc::downgrade(&plug));
    let state = state.and_then(|s| s.bytes()).map_or(String::new(), packed);
    let how = if offline { "offline" } else { "plays" };
    // stays English
    process.say(&format!("new {} {own}\t{}\t{how}\t{state}\n", plug.n, plug.shared.path().display()));
    Ok(Hold(plug))
}

/// Loads every plugin that is heard in these frames of the open timeline and writes down how late each is, all others are switched
/// off. What does not work is switched off too, and comes back with its state and the reason. This takes its time.
pub fn settle(p: &mut Project, frames: (i64, i64)) -> Vec<(Plugin, Option<u64>, No)> {
    let mut failed: Vec<(Plugin, Option<u64>, No)> = vec![];
    p.each_heard_plugin(frames, |e, heard| {
        let state = e.state.clone();
        // values that change on their way could make it later there
        let mut times: Vec<i64> = e.lines.values().flat_map(|l| l.keys.iter().map(|k| k.t)).chain([0]).collect();
        times.sort();
        times.dedup();
        let mut values: Vec<_> = times.iter().map(|t| e.turned_at(*t as f64)).collect();
        values.dedup();
        let step = values.len().div_ceil(MOMENTS).max(1);
        let Fx::Plugin(p) = &mut e.fx else { return };
        if !heard {
            e.off = true;
            return;
        }
        let late = || -> Result<u32, No> {
            let plug = loaded(p, state.as_ref(), true)?;
            values.iter().step_by(step).try_fold(0, |most, v| Ok(plug.tried(v)?.max(most)))
        };
        match late() {
            Ok(d) => p.delay = d,
            Err(no) => {
                failed.push((*p, state.as_ref().map(PluginState::id), no));
                e.off = true;
            }
        }
    });
    failed
}
/// so many moments of a value with keys are tried
const MOMENTS: usize = 32;

/// This one does not work while playing. Says so once.
pub fn does_not_work(p: &Plugin, state: Option<u64>, why: String) {
    let of = (p.of.id.clone(), state);
    let mut all = ALL.lock().unwrap();
    if all.broken.iter().any(|b| b.0 == of) {
        return;
    }
    all.news.push(tf!("{why}. You hear the sound without it"));
    all.broken.push((of, why));
    drop(all);
    ring();
}
/// It does after all.
pub fn works(p: &Plugin, state: Option<u64>) {
    ALL.lock().unwrap().broken.retain(|b| (&b.0.0, b.0.1) != (&p.of.id, state));
}
/// The plugin that plays there is later than its effect says.
pub fn is_later(seat: Seat, p: &Plugin, state: Option<u64>, delay: u32) {
    let of = (p.of.id.clone(), state);
    let mut all = ALL.lock().unwrap();
    all.late.retain(|l| l.0 != seat);
    all.late.push((seat, of, delay));
    drop(all);
    ring();
}
/// What `is_later` was told since somebody asked last.
pub fn later() -> Vec<(Seat, (String, Option<u64>), u32)> {
    std::mem::take(&mut ALL.lock().unwrap().late)
}
/// this file is a part of the test program
fn in_tests(_file: &Path) -> bool {
    #[cfg(test)]
    return _file.starts_with(test_plugin::FILE) && !_file.ends_with("gone");
    #[cfg(not(test))]
    false
}
/// One that only answers questions.
pub fn desk(p: &Plugin, state: Option<&PluginState>) -> Result<Hold, No> {
    hold_as(p, state, &[], false, None)
}
/// Loads a plugin and waits until it is there.
fn loaded(p: &Plugin, state: Option<&PluginState>, offline: bool) -> Result<Hold, No> {
    let plug = hold_as(p, state, &[], offline, None)?;
    let loads = |s: &mut Result<u32, No>| *s == Err(No::Loads);
    let state = plug.news.wait_timeout_while(plug.state.lock().unwrap(), LOADS, loads).unwrap().0.clone();
    state.map_err(|no| if no == No::Loads { too_long() } else { no })?;
    Ok(plug)
}
/// A plugin that somebody puts into a project now, as an effect.
pub fn ready(p: Plugin) -> Result<Effect, String> {
    allow_plugin(&p, None);
    let of = || {
        let plug = loaded(&p, None, false)?;
        let state = plug.saved()?;
        allow_plugin(&p, state.as_ref());
        let delay = plug.tried(&[])?;
        Ok(Effect { state, ..Effect::new(Fx::Plugin(Plugin { delay, ..p })) })
    };
    of().map_err(|no: No| no.says(&p.of.name))
}

/// The own window of a plugin, as long as this is there.
pub struct Window {
    plug: Arc<Plug>,
    /// it was there at some time
    was: bool,
}
/// Opens it for the effect at `seat`, for the one that plays or the next one that will.
pub fn show(p: &Plugin, state: Option<&PluginState>, seat: Seat, title: &str) -> Result<Window, No> {
    if !plugin_allowed(p, state) {
        return Err(No::Stranger);
    }
    let here = |p: &Arc<Process>| p.plugs.lock().unwrap().values().filter_map(Weak::upgrade).collect::<Vec<_>>();
    let (running, idle) = {
        let all = ALL.lock().unwrap();
        let running: Vec<_> = all.running.values().filter_map(Weak::upgrade).filter(|p| !p.dead.load(SeqCst)).collect();
        (running, all.idle.iter().map(|i| i.0.n).collect::<Vec<_>>())
    };
    let sits = |x: &Arc<Plug>| x.id == p.of.id && *x.seat.lock().unwrap() == Some(seat);
    // one that idles was there before
    let plug = match running.iter().flat_map(here).filter(sits).min_by_key(|p| idle.contains(&p.n)) {
        Some(plug) => plug,
        None => {
            let h = hold_as(p, state, &[], false, None)?;
            *h.seat.lock().unwrap() = Some(seat);
            h.0.clone()
        }
    };
    plug.shows.store(true, SeqCst);
    *plug.hand.lock().unwrap() = Hand::default();
    // stays English
    plug.process.say(&format!("front 1\nshow {} {}\n", plug.n, title.replace(char::is_control, " ")));
    Ok(Window { plug, was: false })
}
impl Window {
    /// False when somebody has closed it, or an error when it can not be opened.
    pub fn is_open(&mut self) -> Result<bool, String> {
        if let Err(No::Broken(_)) = self.plug.state() {
            return Ok(false);
        }
        self.plug.list(); // for `value`, which has no time to wait
        match self.plug.hand.lock().unwrap().window.take() {
            Some(Err(why)) => return Err(why),
            Some(Ok(false)) if self.was => return Ok(false),
            Some(Ok(there)) => self.was = there,
            None => {}
        }
        Ok(true)
    }
    /// What somebody has turned in it and how it is set now, once the hand is off.
    pub fn news(&self) -> Option<(Vec<(u32, f32)>, Option<PluginState>)> {
        let mut h = self.plug.hand.lock().unwrap();
        let state = h.state.take()?;
        Some((std::mem::take(&mut h.turned).into_iter().collect(), state))
    }
    /// The project says this now. Without sound nobody else tells it.
    pub fn tell(&self, state: Option<&PluginState>, turned: &[(u32, f32)]) {
        // one that somebody has let go of is as the state has it
        if !self.plug.turned.lock().unwrap().keys().all(|id| turned.iter().any(|t| t.0 == *id)) {
            *self.plug.told.lock().unwrap() = None;
        }
        self.plug.tell(state);
        let new: Vec<_> = {
            let known = self.plug.turned.lock().unwrap();
            turned.iter().copied().filter(|(id, v)| known.get(id) != Some(v)).collect()
        };
        if !new.is_empty() {
            self.plug.hand(&[[0.0; 2]; crate::audio::CHUNK], &new);
            wake_all();
        }
    }
    /// Whatever somebody has just done in it is there at once, for a project that is saved or exported now.
    pub fn catch_up(&self) {
        // stays English
        let line = format!("catch {}\n", self.plug.n);
        self.plug.catches.store(true, SeqCst);
        _ = self.plug.answer(&line, &self.plug.catches, Duration::from_secs(1));
    }
    /// The window of rustcut is in use, or another program.
    // stays English
    pub fn front(&self, on: bool) {
        self.plug.process.say(&format!("front {}\n", on as u8));
    }
    pub fn is_for(&self, p: &Plugin) -> bool {
        self.plug.id == p.of.id
    }
    /// Over all others again.
    // stays English
    pub fn raise(&self) {
        self.plug.process.say(&format!("show {} \n", self.plug.n));
    }
    /// what it calls this value, None when it does not know, or has not said it yet
    pub fn value(&self, id: u32) -> Option<&'static Value> {
        self.plug.list()?.iter().map(|p| p.of).find(|v| v.key.parse() == Ok(id))
    }
}
impl Drop for Window {
    // stays English
    fn drop(&mut self) {
        self.plug.shows.store(false, SeqCst);
        self.plug.process.say(&format!("hide {}\n", self.plug.n));
    }
}
/// Why this effect is not heard while playing, None when it is.
pub fn trouble(p: &Plugin, state: Option<&PluginState>) -> Option<No> {
    if !plugin_allowed(p, state) {
        return Some(No::Stranger);
    }
    let all = ALL.lock().unwrap();
    let Some(file) = all.known.get(&p.of.id).and_then(|f| f.iter().flatten().next()) else { return Some(No::Missing) };
    let of = state.map(PluginState::id);
    if let Some(b) = all.broken.iter().find(|b| (&b.0.0, b.0.1) == (&p.of.id, of)) {
        return Some(No::Broken(b.1.clone()));
    }
    match () {
        _ if all.deaths.get(file).is_some_and(|d| *d >= LIVES) => Some(No::Off),
        _ if all.slow.contains(&p.of.id) => Some(No::Slow),
        _ => None,
    }
}

/// The effects in this file, none when it only has instruments. A process of its own opens it, for the case that it crashes.
pub fn look_into(file: &Path) -> Result<Vec<About>, String> {
    match header::look(&program(file), kinds::is_vst2(file)) {
        header::Is::Other => return Ok(vec![]),
        header::Is::Bits32 if !kinds::is_vst2(file) => {
            return Err(t!("This is a 32 bit plugin. rustcut can only run those when they're VST2").into());
        }
        header::Is::Bits32 if small().is_none() => return Err(bits32()),
        _ => {}
    }
    let c = command(file, true).map_err(|e| crate::model::plain(&e))?;
    let begin = Instant::now();
    let out = crate::media::within(c, LOOKS).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout);
    if let Some(why) = text.lines().find_map(|l| l.strip_prefix("bad\t")) {
        return Err(translated(why));
    }
    let mut all = vec![];
    for l in text.lines() {
        if let ["plugin", id, name, maker] = l.split('\t').collect::<Vec<_>>()[..] {
            // some say no name
            let name = if name.is_empty() { file.file_stem().unwrap_or_default().to_string_lossy().into() } else { name.into() };
            all.push(About { id: id.into(), name, maker: maker.into() });
        }
    }
    // stays English
    let whole = text.lines().last() == Some("that is all");
    match () {
        _ if whole => Ok(all),
        _ if begin.elapsed() >= LOOKS => Err(t!("The plugin hangs when it's opened").into()),
        _ => Err(t!("The plugin crashes when it's opened").into()),
    }
}
/// it is for a 32 bit program
pub fn is_bits32(file: &Path) -> bool {
    header::look(&program(file), kinds::is_vst2(file)) == header::Is::Bits32
}
/// This computer can run VST2 plugins for 32 bit.
pub fn runs_bits32() -> bool {
    small().is_some()
}
/// what is said about such a plugin otherwise
fn bits32() -> String {
    if cfg!(windows) {
        let lacks = t!("This is a 32 bit plugin, and rustcut-plugin32.exe is missing. It is the program that runs those.");
        format!("{lacks} {}", crate::media::belongs_beside())
    } else {
        t!("This is a 32 bit plugin, rustcut can only run those on Windows").into()
    }
}
/// This one does not keep up while playing. An export has the time for it.
pub fn too_slow(id: &str, name: &str) {
    let mut all = ALL.lock().unwrap();
    if !all.slow.iter().any(|s| s == id) {
        all.slow.push(id.into());
        all.news.push(tf!("The plugin {name} is too slow for this computer, so it's off during playback. Your export will have it"));
    }
}

thread_local! {
    /// How long this thread may still wait for all plugins together, None for as long as it takes.
    static HURRY: Cell<Option<Duration>> = const { Cell::new(None) };
    static TOUCHED: RefCell<Vec<Arc<Process>>> = const { RefCell::new(vec![]) };
    /// which, and a sentence
    static FAILED: RefCell<Option<(Plugin, String)>> = const { RefCell::new(None) };
}

/// For the player: the sound that this thread mixes next is heard in a moment, so it goes on without what comes too late.
pub fn hurry(most: Duration) {
    HURRY.set(Some(most));
}
pub fn hurries() -> bool {
    HURRY.get().is_some()
}
/// The mixer jumped and has more to do before it goes on.
pub fn jumped() {
    HURRY.set(HURRY.get().map(|h| h + Duration::from_millis(60)));
}
/// So that they work while nobody waits. At the end of a block.
pub fn wake_all() {
    TOUCHED.take().iter().for_each(|p| p.wake());
}
/// Why what this thread has mixed since it asked last lacks a plugin. Only when it had the time to wait.
pub fn failed() -> Option<String> {
    which_failed().map(|f| f.1)
}
/// For an export: an error when anything lacks a plugin.
pub fn all_worked() -> Result<(), String> {
    failed().map_or(Ok(()), |why| Err(without(&why)))
}
/// what else one can do about it
pub fn without(why: &str) -> String {
    tf!("{why}. Switch the effect off to export without it")
}
/// the same, and which one it was
pub fn which_failed() -> Option<(Plugin, String)> {
    FAILED.take()
}
pub fn fail(p: &Plugin, why: String) {
    FAILED.with_borrow_mut(|f| _ = f.get_or_insert((*p, why)));
}
