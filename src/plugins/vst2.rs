//! Opens VST2 files and runs what is in them. Only in the process of a plugin, see side.rs. A plugin is one struct with a function
//! that takes a number for what is wanted.
//!
//! The interface is in vst2_api.rs.
// SAFETY, for all of this file: from the moment a plugin is loaded it keeps to the interface or brings down only this process. Its
// functions are called in the order and on the threads it expects, with pointers that are good until the call is over
#![allow(clippy::undocumented_unsafe_blocks)]
use super::parts::*;
use super::side::Msg;
use super::vst2_api::*;
use super::window::{self, Inside};
use crate::audio::{CHUNK, Chunk};
use crate::lock::Mutex;
use crate::model::{SR, STATE_MOST, fnv};
use std::cell::{Cell, UnsafeCell};
use std::collections::BTreeMap;
use std::ffi::{CStr, c_char, c_void};
use std::path::Path;
use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, Ordering::SeqCst};
use std::sync::mpsc::Sender;
use std::thread::ThreadId;
use std::time::{Duration, Instant};

/// plays, and beats, tempo, bar and its beats are filled in
const TIME_FLAGS: i32 = 1 << 1 | 1 << 9 | 1 << 10 | 1 << 11 | 1 << 13;
/// Nobody asks for the tempo of a video. This is what plugins expect when nobody knows it.
const TEMPO: f64 = 120.0;

/// what is known of a plugin when it calls
struct Hooks {
    n: u32,
    tx: Sender<Msg>,
    main: ThreadId,
    offline: bool,
    /// samples since it began
    at: AtomicI64,
    /// its delay, inputs and outputs when it was started
    known: [AtomicI32; 3],
    /// see `Running::restarts`
    restarts: AtomicBool,
    /// it is being switched off or on, and whatever it says about itself meanwhile is read afterwards
    switches: AtomicBool,
}
impl Hooks {
    /// It has another delay, or other channels, than when it was started.
    fn is_new(&self, e: Made) -> bool {
        self.known.iter().zip(e.shape()).any(|(a, b)| a.load(SeqCst) != b)
    }
    fn restart(&self) {
        if !self.restarts.swap(true, SeqCst) {
            _ = self.tx.send(Msg::Restart(self.n));
        }
    }
}
/// By the address of the plugin, so one that calls with something else gets no answer instead of a crash.
static ALL: Mutex<BTreeMap<usize, Arc<Hooks>>> = Mutex::new(BTreeMap::new());
/// which one of a shell is being made
static CURRENT: AtomicI32 = AtomicI32::new(0);
thread_local! {
    /// a value is being told, so what a plugin says about it is an echo
    static TELLS: Cell<bool> = const { Cell::new(false) };
    static TIME: UnsafeCell<Time> = UnsafeCell::new(Time::default());
}

fn give(to: *mut c_void, text: &CStr) -> isize {
    if to.is_null() {
        return 0;
    }
    let text = text.to_bytes_with_nul();
    // it has room for 64
    unsafe { to.cast::<u8>().copy_from_nonoverlapping(text.as_ptr(), text.len()) };
    1
}

/// What a plugin asks or says, from any thread and also before it is finished. 0 is "no" and "never heard of it".
extern "C" fn called(e: *mut Effect, what: i32, index: i32, value: isize, ptr: *mut c_void, opt: f32) -> isize {
    let hooks = ALL.lock().unwrap().get(&(e as usize)).cloned();
    let say = |m: &dyn Fn(u32) -> Msg| {
        hooks.iter().for_each(|h| _ = h.tx.send(m(h.n)));
        hooks.is_some() as isize
    };
    match what {
        host::AUTOMATE if !TELLS.get() && index >= 0 && opt.is_finite() => say(&|n| Msg::Turned(n, index as u32, opt)),
        host::VERSION => 2400,
        host::CURRENT_ID => CURRENT.load(SeqCst) as isize,
        host::TIME => TIME.with(|t| {
            let at = hooks.map_or(0, |h| h.at.load(SeqCst)) as f64;
            let beats = at / SR as f64 * TEMPO / 60.0;
            let now = Time {
                sample: at,
                rate: SR as f64,
                beats,
                tempo: TEMPO,
                bar: (beats / 4.0).floor() * 4.0,
                beats_in_bar: 4,
                beat_is: 4,
                flags: TIME_FLAGS,
                ..Time::default()
            };
            // only this thread has it, and it lives as long
            unsafe { t.get().write(now) };
            t.get() as isize
        }),
        host::IO_CHANGED => {
            let Some(h) = hooks else { return 0 };
            if !h.switches.load(SeqCst) && h.is_new(Made(e)) {
                h.restart();
            }
            1
        }
        host::SIZE if index > 0 && value > 0 => say(&|n| Msg::Resize(n, (index as u32, value as u32))),
        host::RATE => SR as isize,
        host::BLOCK => CHUNK as isize,
        // 1 is the thread of the window, 2 the one for sound, 4 not while playing
        host::LEVEL => hooks.map_or(1, |h| match () {
            _ if h.main == std::thread::current().id() => 1,
            _ if h.offline => 4,
            _ => 2,
        }),
        host::VENDOR | host::PRODUCT => give(ptr, c"rustcut"),
        host::VENDOR_VERSION | host::LANGUAGE => 1,
        host::CAN_DO if !ptr.is_null() => {
            let can = [c"sizeWindow", c"startStopProcess", c"sendVstTimeInfo", c"shellCategory"];
            can.contains(&unsafe { CStr::from_ptr(ptr.cast()) }) as isize
        }
        host::UPDATE => say(&Msg::Dirty),
        host::BEGIN => say(&|n| Msg::Hand(n, index as u32, true)),
        host::END => say(&|n| Msg::Hand(n, index as u32, false)),
        _ => 0,
    }
}

/// Many write more than they may, so there is more room than they should need.
type Room = [c_char; 2048];

/// one that was made, whoever has it closes it
#[derive(Clone, Copy, PartialEq)]
struct Made(*mut Effect);
impl Made {
    fn ask(self, what: i32, index: i32, value: isize, ptr: *mut c_void, opt: f32) -> isize {
        unsafe { (*self.0).ask }.map_or(0, |f| f(self.0, what, index, value, ptr, opt))
    }
    fn plain(self, what: i32) -> isize {
        self.ask(what, 0, 0, null_mut(), 0.0)
    }
    fn text(self, what: i32, index: i32) -> String {
        let mut text: Room = [0; 2048];
        self.ask(what, index, 0, text.as_mut_ptr().cast(), 0.0);
        words(&text)
    }
    fn get(self, i: u32) -> f32 {
        let v = unsafe { (*self.0).get }.map_or(0.0, |f| f(self.0, i as i32));
        if v.is_finite() { v } else { 0.0 }
    }
    fn set(self, i: u32, v: f32) {
        if i < self.count() {
            TELLS.set(true);
            unsafe { (*self.0).set }.iter().for_each(|f| f(self.0, i as i32, v.clamp(0.0, 1.0)));
            TELLS.set(false);
        }
    }
    /// its delay, inputs and outputs
    fn shape(self) -> [i32; 3] {
        unsafe { [(*self.0).delay, (*self.0).inputs, (*self.0).outputs] }
    }
    fn count(self) -> u32 {
        unsafe { (*self.0).values }.clamp(0, VALUES_MOST as i32) as u32
    }
    fn has(self, flag: i32) -> bool {
        unsafe { (*self.0).flags & flag != 0 }
    }
}

/// Names from that time are in the letters of one country.
fn words(text: &[c_char]) -> String {
    let bytes: Vec<u8> = text.iter().take_while(|c| **c != 0).map(|c| *c as u8).collect();
    let text = String::from_utf8(bytes).unwrap_or_else(|e| e.into_bytes().into_iter().map(char::from).collect());
    text.chars().filter(|c| !c.is_control()).take(100).collect::<String>().trim().into()
}

/// The number a maker gave it is only four letters, which several have taken. So the names belong to it, and some write into them
/// which file it is.
fn id(number: i32, name: &str, maker: &str) -> String {
    let name = without_bits(name);
    format!("vst2:{number:08X}-{:016X}", fnv(format!("{name}\n{maker}").as_bytes()))
}

/// so long those in a shell are asked what they are
const CHECKS: Duration = Duration::from_secs(8);

struct Names {
    shell: bool,
    named: Vec<(i32, About)>,
}

pub struct Library {
    entry: Entry,
    /// never closed, the process ends anyway
    _file: Option<libloading::Library>,
}

impl Library {
    pub fn open(path: &Path) -> Result<Library, String> {
        #[cfg(test)]
        if path.starts_with(super::test_plugin::FILE) {
            use super::test_vst2::*;
            let is = |what: &str| path.to_string_lossy().contains(what);
            let entry = match () {
                _ if is("wrong") => wrong,
                _ if is("synth") => synth,
                _ if is("alone") => alone,
                _ => shell,
            };
            return Ok(Library { entry, _file: None });
        }
        // it may bring other libraries, which lie beside it
        #[cfg(windows)]
        let file = {
            use libloading::os::windows::{LOAD_WITH_ALTERED_SEARCH_PATH, Library};
            unsafe { Library::load_with_flags(path, LOAD_WITH_ALTERED_SEARCH_PATH) }.map(libloading::Library::from)
        };
        #[cfg(not(windows))]
        let file = unsafe { libloading::Library::new(super::parts::program(path)) };
        let file = file.map_err(|e| e.to_string())?;
        let entry =
            [&b"VSTPluginMain\0"[..], b"main_macho\0", b"main\0"].iter().find_map(|n| unsafe { file.get::<Entry>(n) }.ok().map(|e| *e));
        Ok(Library { entry: entry.ok_or(t!("This isn't a VST2 plugin"))?, _file: Some(file) })
    }

    /// Makes the one with this number, which only a shell asks for.
    fn create(&self, number: i32) -> Result<Made, String> {
        CURRENT.store(number, SeqCst);
        let e = (self.entry)(called);
        if e.is_null() {
            return Err(refused("VSTPluginMain"));
        }
        if unsafe { (*e).magic } != MAGIC {
            return Err(t!("This isn't a VST2 plugin").into());
        }
        Ok(Made(e))
    }

    /// All in it that work on sound. It can take ten seconds.
    pub fn all(&self) -> Result<Vec<About>, String> {
        let mut all = self.names()?;
        if all.shell {
            // Only each one itself says whether it is an instrument. There can be hundreds, those nobody has time for stay in.
            let begin = Instant::now();
            let plays = |n: i32| begin.elapsed() < CHECKS && self.create(n).is_ok_and(|e| e.has(flags::SYNTH));
            all.named.retain(|(n, _)| !plays(*n));
        }
        // not closed: this process ends in a moment, and many crash on the way out
        Ok(all.named.into_iter().map(|a| a.1).collect())
    }

    /// The same without asking each one in a shell, so instruments are among them.
    fn names(&self) -> Result<Names, String> {
        let e = self.create(0)?;
        e.plain(ask::OPEN);
        let maker = e.text(ask::VENDOR, 0);
        let number = unsafe { (*e.0).id };
        let mut all = vec![];
        let kind = e.plain(ask::CATEGORY);
        if kind == category::SHELL {
            // it says one after the other, and 0 at the end
            for _ in 0..1000 {
                let mut name: Room = [0; 2048];
                let number = e.ask(ask::NEXT_IN_SHELL, 0, 0, name.as_mut_ptr().cast(), 0.0) as i32;
                if number == 0 {
                    break;
                }
                let name = words(&name);
                all.push((number, About { id: id(number, &name, &maker), name, maker: maker.clone() }));
            }
        } else if !e.has(flags::SYNTH) && kind != category::SYNTH {
            let name = [ask::EFFECT_NAME, ask::PRODUCT].map(|w| e.text(w, 0)).into_iter().find(|n| !n.is_empty()).unwrap_or_default();
            all.push((number, About { id: id(number, &name, &maker), name, maker }));
        }
        Ok(Names { shell: kind == category::SHELL, named: all })
    }

    /// One of them, ready to get sound. `n` is what it is called in `Msg`.
    pub fn make(&self, id: &str, n: u32, tx: Sender<Msg>, state: Option<&[u8]>, offline: bool) -> Result<Running, String> {
        let number = id.split('-').next().and_then(|h| u32::from_str_radix(h, 16).ok()).ok_or_else(not_in_file)? as i32;
        let e = self.create(number)?;
        let hooks = Arc::new(Hooks {
            n,
            tx,
            main: std::thread::current().id(),
            offline,
            at: AtomicI64::new(0),
            known: Default::default(),
            restarts: AtomicBool::new(false),
            switches: AtomicBool::new(false),
        });
        ALL.lock().unwrap().insert(e.0 as usize, hooks.clone());
        let spare = [0; 2].map(|_| Box::new([0.0; CHUNK]));
        let mut r = Running { main: Main { e, n, start: Arc::from([]) }, hooks, ports: [vec![], vec![]], spare, goes: false };
        e.plain(ask::OPEN);
        // Some only know now who they are. The file may be another one since it was looked at, and that gets no settings of this.
        let own = |what| self::id(number, &e.text(what, 0), &e.text(ask::VENDOR, 0));
        let whole = format!("vst2:{id}");
        let named = [ask::EFFECT_NAME, ask::PRODUCT].into_iter().any(|w| own(w) == whole);
        if unsafe { (*e.0).id } != number || !named && !self.names()?.named.iter().any(|a| a.1.id == whole) {
            return Err(not_in_file());
        }
        if !e.has(flags::REPLACES) || unsafe { (*e.0).process }.is_none() {
            return Err(t!("This plugin is too old for rustcut").into());
        }
        r.main.start = (0..e.count()).map(|i| e.get(i)).collect();
        r.activate()?;
        state.map_or(Ok(()), |s| r.main.load(s))?;
        Ok(r)
    }
}

/// What the main thread may do with a plugin while another thread has it for sound.
#[derive(Clone)]
pub struct Main {
    e: Made,
    n: u32,
    /// its values as they were at first
    start: Arc<[f32]>,
}

/// what a state begins with: bytes that only the plugin understands, or all its values
const BYTES: u8 = b'b';
const VALUES: u8 = b'v';
/// the clock of its window, all other clocks have the address of something
const IDLE: usize = 1;

impl Main {
    pub fn delay(&self) -> u32 {
        unsafe { (*self.e.0).delay }.max(0) as u32
    }
    /// All values go from 0 to 1 here.
    pub fn values(&self) -> Vec<Value> {
        let can = |i: &u32| self.e.ask(ask::AUTOMATES, *i as i32, 0, null_mut(), 0.0) != 0;
        let mut all: Vec<u32> = (0..self.e.count()).filter(can).collect();
        // the oldest do not know this question
        if all.is_empty() {
            all = (0..self.e.count()).collect();
        }
        let one = |i: u32| {
            let start = self.start.get(i as usize).copied().unwrap_or(0.0);
            let name = Some(self.e.text(ask::NAME, i as i32)).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("{}", i + 1));
            Value { id: i, name, part: String::new(), numbers: [0.0, 1.0, start, self.e.get(i), 0.0] }
        };
        all.into_iter().map(one).collect()
    }
    /// It only knows the text for how it is set, so it is set like this for a moment. Nobody hears the one that is asked.
    pub fn text(&self, id: u32, v: f32) -> String {
        let old = self.e.get(id);
        if old != v {
            self.e.set(id, v);
        }
        let (text, unit) = (self.e.text(ask::DISPLAY, id as i32), self.e.text(ask::LABEL, id as i32));
        if old != v {
            self.e.set(id, old);
        }
        if unit.is_empty() || text.ends_with(&unit) { text } else { format!("{text} {unit}") }
    }
    pub fn save(&self) -> Saved {
        if self.e.has(flags::CHUNKS) {
            let mut data: *mut c_void = null_mut();
            let n = self.e.ask(ask::SAVE, 0, 0, (&raw mut data).cast(), 0.0);
            if n > 0 && !data.is_null() {
                if n as usize >= STATE_MOST {
                    return Err(Unsaved::TooLarge);
                }
                let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), n as usize) };
                return Ok([&[BYTES], bytes].concat());
            }
        }
        let values = (0..self.e.count()).flat_map(|i| self.e.get(i).to_le_bytes());
        Ok([VALUES].into_iter().chain(values).collect())
    }
    pub fn load(&self, state: &[u8]) -> Result<(), String> {
        match state.split_first() {
            Some((&BYTES, bytes)) if self.e.has(flags::CHUNKS) && !bytes.is_empty() => {
                // it may change them while it reads
                let mut bytes = bytes.to_vec();
                TELLS.set(true);
                self.e.ask(ask::LOAD, 0, bytes.len() as isize, bytes.as_mut_ptr().cast(), 0.0);
                TELLS.set(false);
                Ok(())
            }
            // with fewer values it was made with an older version, more belong to something else
            Some((&VALUES, values)) if values.len().is_multiple_of(4) && values.len() / 4 <= self.e.count() as usize => {
                let values = values.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b));
                values.enumerate().filter(|v| v.1.is_finite()).for_each(|(i, v)| self.e.set(i as u32, v));
                Ok(())
            }
            Some((&BYTES, [_, ..])) | Some((&VALUES, _)) => Err(t!("Its settings were saved by another version of the plugin").into()),
            _ => Err(damaged_settings()),
        }
    }

    /// it has something for a window
    pub fn shows(&self) -> bool {
        self.e.has(flags::EDITOR)
    }
    fn size(&self) -> Option<(u32, u32)> {
        // top, left, bottom, right, and it belongs to the plugin
        let mut rect: *const [i16; 4] = std::ptr::null();
        self.e.ask(ask::RECT, 0, 0, (&raw mut rect).cast(), 0.0);
        let [top, left, bottom, right] = unsafe { rect.as_ref() }?.map(i32::from);
        (right > left && bottom > top).then_some(((right - left) as u32, (bottom - top) as u32))
    }
    /// Puts what it shows into this window.
    pub fn open(&self, parent: usize, _: f64) -> Result<Inside, String> {
        // some want to be asked before, and some only know it afterwards
        let before = self.size();
        self.e.ask(ask::SHOW, 0, 0, parent as *mut c_void, 0.0);
        let Some(size) = self.size().or(before) else {
            self.e.plain(ask::HIDE);
            return Err(window::refused("effEditGetRect"));
        };
        let e = self.e;
        window::call_every((self.n, IDLE), Duration::from_millis(30), move |_| _ = e.plain(ask::IDLE));
        Ok(Inside { size, resizes: false })
    }
    pub fn fit(&self, size: (u32, u32)) -> (u32, u32) {
        size
    }
    pub fn close(&self) {
        window::call_no_more((self.n, IDLE));
        self.e.plain(ask::HIDE);
    }
}

impl Main {
    /// other kinds have to be told these, see kinds.rs
    pub fn call(&self) {}
    pub fn follow(&self, _: &[(u32, f32)]) {}
}

pub struct Running {
    main: Main,
    hooks: Arc<Hooks>,
    /// all channels of a side are one port
    ports: [Vec<Port>; 2],
    /// what it reads and writes behind those, when it suddenly has more
    spare: [Box<[f32; CHUNK]>; 2],
    goes: bool,
}

// SAFETY: a plugin may be handed from its main thread to the one for sound and back. `Main` stays behind on the main thread, and
// plugins of this kind expect to be asked and to work at the same time.
unsafe impl Send for Running {}

/// more has nothing to do with stereo sound
const CHANNELS_MOST: i32 = 64;
/// so many it may use at once after it said that it has more
const PLACES: usize = 256;

impl Running {
    pub fn main(&self) -> Main {
        self.main.clone()
    }
    /// It wants to be started again, and what it makes until then is not right.
    pub fn restarts(&self) -> bool {
        self.hooks.restarts.load(SeqCst)
    }
    /// on the main thread
    pub fn activate(&mut self) -> Result<(), String> {
        let e = self.main.e;
        e.ask(ask::RATE, 0, 0, null_mut(), SR as f32);
        e.ask(ask::BLOCK, 0, CHUNK as isize, null_mut(), 0.0);
        self.switch(true);
        self.hooks.restarts.store(false, SeqCst);
        let now = e.shape();
        self.hooks.known.iter().zip(now).for_each(|(k, v)| k.store(v, SeqCst));
        if now[1..].iter().any(|n| !(0..=CHANNELS_MOST).contains(n)) {
            return Err(t!("The plugin has too many channels for rustcut").into());
        }
        self.ports = [now[1], now[2]].map(|n| vec![(0..n).map(|_| Box::new([0.0; CHUNK])).collect()]);
        Ok(())
    }
    /// on the main thread, after `rest`
    pub fn deactivate(&mut self) {
        self.switch(false);
    }
    fn switch(&self, on: bool) {
        self.hooks.switches.store(true, SeqCst);
        self.main.e.ask(ask::ON, 0, on as isize, null_mut(), 0.0);
        self.hooks.switches.store(false, SeqCst);
    }
    pub fn channels(&self) -> [usize; 2] {
        [0, 1].map(|i| self.ports[i].first().map_or(0, |p| p.len()))
    }
    /// on the thread for sound, like all below. Switching it off and on is the only way to make it forget.
    pub fn reset(&mut self) {
        self.rest();
        self.switch(false);
        self.switch(true);
        self.hooks.at.store(0, SeqCst);
        if self.hooks.is_new(self.main.e) {
            self.hooks.restart();
        }
    }
    pub fn rest(&mut self) {
        if std::mem::take(&mut self.goes) {
            self.main.e.plain(ask::STOP);
        }
    }
    pub fn run(&mut self, chunk: &mut Chunk, side: Option<usize>, turned: &[(u32, f32)]) -> bool {
        let e = self.main.e;
        if !std::mem::replace(&mut self.goes, true) {
            e.plain(ask::START);
        }
        turned.iter().for_each(|(i, v)| e.set(*i, *v));
        put_in(&mut self.ports[0], chunk, side);
        // some do not write all of it when nothing comes in
        self.ports[1].iter_mut().flatten().for_each(|c| c.fill(0.0));
        let [mut ins, mut outs] = places(&mut self.ports);
        self.spare[0].fill(0.0);
        for (all, spare) in [&mut ins, &mut outs].into_iter().zip(&mut self.spare) {
            all[0].resize(PLACES, spare.as_mut_ptr());
        }
        let Some(f) = (unsafe { (*e.0).process }) else { return false };
        f(e.0, ins[0].as_ptr().cast(), outs[0].as_mut_ptr(), CHUNK as i32);
        // not all of them say so
        if self.hooks.is_new(e) {
            self.hooks.restart();
        }
        self.hooks.at.fetch_add(CHUNK as i64, SeqCst);
        take_out(&self.ports[1], chunk, side);
        true
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        window::forget(self.hooks.n);
        self.main.e.plain(ask::CLOSE);
        ALL.lock().unwrap().remove(&(self.main.e.0 as usize));
    }
}
