//! The process of a plugin: `rustcut plugin FILE`. It gets lines on its standard input and answers with lines:
//!
//! | rustcut says | and gets back |
//! |---|---|
//! | `new N ID`, and with tabs the memory for its sound and `offline` or `plays` | `here N DELAY` in samples, or `bad N` and a sentence |
//! | the same with a state behind another tab | |
//! | `load N` and a state | `here`, chunks wait meanwhile |
//! | `delay N` | `here`, and `delay N` once it is not being started again |
//! | `catch N` | what somebody has just done in its window, see below, and `catch N` |
//! | `save N` | `state N` and how it is set now, or `large` or `refused` |
//! | `values N` | `value N` for each, with tabs: number, least, most, start, now, step, name, part. Then `values N` |
//! | `text N ID BITS` | the same with a tab and what the plugin writes for this value |
//! | `end N` | |
//! | `show N` and a title, `hide N` | `window N 1` when its window is there, or `window N 0` and why not. This also when somebody closes it |
//! | `front 1` or `front 0`, whether the window of rustcut is in use | |
//! | `wake` | `woke N` whenever a chunk is done that somebody waits for |
//!
//! What somebody does in the window of a plugin comes by itself: `turned N ID V` for each value, and once the hand is off `own N` and
//! how it is set now.
//!
//! A state is its length, a colon, and base64. `here` comes again when the delay changes. When its input ends the process does too.
use super::kinds::{Library, Main, Running, is_vst2};
use super::parts::{Saved, Unsaved, Value, damaged_settings, packed, unpacked};
use super::shared::{ASKED, CHANGES, ERRS, FROM, Moment, SLEEPS, SLOTS, Shared, WANTED};
use super::window::{Windows, call_all, messages};
use crate::audio::CHUNK;
use crate::lock::Mutex;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering::*;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// for the main thread, where a plugin is made and changed
pub enum Msg {
    Line(String),
    /// the plugin wants to be switched off and on again, to change its delay for example
    Restart(u32),
    /// how late it is, asked for by rustcut. True the first time: what the plugin has asked for before comes first.
    Delay(u32, bool),
    /// the thread for sound has told the plugin all, for `catch`
    Told(u32),
    Callback(u32),
    /// in the window of the plugin: this value, and whether a hand is on something
    Turned(u32, u32, f32),
    Hand(u32, u32, bool),
    /// something else about it is not as before, or may be so
    Dirty(u32),
    /// it has something to say on the thread for sound
    Flush(u32),
    /// the half with the sound should know this value
    Pass(u32, u32, f32),
    /// Rustcut turns these now, and its window should show them.
    Follow(u32, Vec<(u32, f32)>),
    Resize(u32, (u32, u32)),
    /// its window is not there any more
    Closed(u32),
    /// its window is there, or not any more, or could not be opened
    Shown(u32, Result<bool, String>),
    /// nobody has changed it for a moment
    Save(u32),
    /// from the thread for sound, which lets go of it. True when it comes back there.
    Rests(Box<Unit>, bool),
    End,
}

/// for the thread for sound
enum Job {
    Add(Box<Unit>),
    /// let go of it, and whether it comes back
    Rest(u32, bool),
    /// say what was turned, and take this
    Flush(u32, Option<(u32, f32)>),
    /// it is late by this now
    Late(u32, u32),
    /// tell the plugin what was turned, and answer with `Msg::Told`
    Tell(u32),
    /// its window is open: some say what was turned only when they are asked
    Shows(u32, bool),
}

/// What is left of an echo gets smaller for ever, and numbers next to nothing take processors up to a hundred times as long. Plugins
/// expect that the host has made them 0 on this thread.
fn tiny_is_nothing() {
    // SAFETY: it changes how this thread computes and nothing else
    #[cfg(any(target_arch = "x86_64", all(target_arch = "x86", target_feature = "sse")))]
    // stays English
    unsafe {
        let mut how = 0u32;
        std::arch::asm!("stmxcsr [{0}]", in(reg) &raw mut how);
        how |= 0x8040;
        std::arch::asm!("ldmxcsr [{0}]", in(reg) &raw const how);
    }
    #[cfg(target_arch = "aarch64")]
    // SAFETY: as above
    // stays English
    unsafe {
        let mut how: u64;
        std::arch::asm!("mrs {0}, fpcr", out(reg) how);
        how |= 1 << 24;
        std::arch::asm!("msr fpcr, {0}", in(reg) how);
    }
}

/// one plugin on one strip
pub struct Unit {
    n: u32,
    shared: Arc<Shared>,
    /// two when it has only one channel
    all: Vec<Running>,
    /// the chunk that is next, and where this piece of sound began
    next: u32,
    from: u32,
    late: u32,
    /// where the last chunk was
    at: Moment,
    /// for the next chunk
    turned: Vec<(u32, f32)>,
    /// then it gets silence, or it never hears of what was turned
    flush: Option<Instant>,
    shows: bool,
}

/// so long no chunk comes when nothing is played
const SILENT: Duration = Duration::from_millis(60);

impl Unit {
    /// chunks that wait
    fn waiting(&self) -> u32 {
        // One that wants to be started again may be made for something else already, other channels for example. And an export is the
        // same every time only when it waits for that.
        if self.shared.at(CHANGES).load(SeqCst) == 1 || self.all.iter().any(Running::restarts) {
            return 0;
        }
        let from = self.shared.at(FROM).load(SeqCst);
        self.shared.at(ASKED).load(SeqCst).wrapping_sub(self.next.max(from)).min(i32::MAX as u32)
    }

    /// Tells it what was turned while nothing is played. Some do nothing at all without samples.
    fn silence(&mut self) {
        self.flush = self.shows.then(|| Instant::now() + SILENT);
        let turned = std::mem::take(&mut self.turned);
        self.all.iter_mut().for_each(|r| _ = r.run(&mut [[0.0; 2]; CHUNK], None, &turned, self.at));
    }

    /// Does the next one. True when somebody has waited for it.
    fn work(&mut self, tx: &Sender<Msg>) -> bool {
        let (from, asked) = (self.shared.at(FROM).load(SeqCst), self.shared.at(ASKED).load(SeqCst));
        if from != self.from {
            (self.from, self.next) = (from, from.max(self.next));
            self.all.iter_mut().for_each(Running::reset);
            if self.all.iter().any(Running::restarts) {
                return false;
            }
        }
        // Nobody waits for those any more, and soon they would be written over. An export never gets this far ahead.
        let mut turned = std::mem::take(&mut self.turned);
        self.flush = self.shows.then(|| Instant::now() + SILENT);
        if asked - self.next > SLOTS / 2 {
            // What was turned in them counts all the same. The oldest may be written over in this moment, rustcut says that again.
            let there = self.next.max(asked.saturating_sub(SLOTS * 3 / 4));
            if there > self.next {
                self.shared.lose(self.next..there);
            }
            (there..asked).for_each(|k| turned.extend(self.shared.turned(k)));
            // each once, many begin anew with every value they are told
            turned = turned.into_iter().collect::<BTreeMap<_, _>>().into_iter().collect();
            self.next = asked - 1;
        } else {
            turned.extend(self.shared.turned(self.next));
        }
        let k = self.next;
        let mut chunk = self.shared.handed(k);
        // before the plugin gets them, or its answer would be there first
        if !turned.is_empty() {
            _ = tx.send(Msg::Follow(self.n, turned.clone()));
        }
        self.at = self.shared.moment(k);
        let two = self.all.len() == 2;
        let mut good = true;
        for (i, r) in self.all.iter_mut().enumerate() {
            good &= r.run(&mut chunk, two.then_some(i), &turned, self.at);
        }
        self.shared.give(k, &chunk, if good { self.late } else { ERRS });
        self.next = k + 1;
        let wanted = self.shared.at(WANTED);
        let w = wanted.load(SeqCst);
        w != 0 && w <= k + 1 && wanted.compare_exchange(w, 0, SeqCst, SeqCst).is_ok()
    }
}

// stays English
fn sound(jobs: Receiver<Job>, tx: Sender<Msg>, sleeps: Arc<Shared>, say: impl Fn(&str)) {
    tiny_is_nothing();
    let mut all: Vec<Box<Unit>> = vec![];
    let sleeps = sleeps.at(SLEEPS);
    loop {
        while let Ok(j) = jobs.try_recv() {
            match j {
                Job::Add(u) => all.push(u),
                Job::Rest(n, back) => {
                    if let Some(i) = all.iter().position(|u| u.n == n) {
                        let mut u = all.swap_remove(i);
                        u.all.iter_mut().for_each(Running::rest);
                        _ = tx.send(Msg::Rests(u, back));
                    }
                }
                Job::Shows(n, on) => {
                    if let Some(u) = all.iter_mut().find(|u| u.n == n) {
                        (u.shows, u.flush) = (on, on.then(Instant::now));
                    }
                }
                Job::Late(n, late) => all.iter_mut().filter(|u| u.n == n).for_each(|u| u.late = late),
                Job::Tell(n) => {
                    all.iter_mut().filter(|u| u.n == n && u.flush.is_some()).for_each(|u| u.silence());
                    _ = tx.send(Msg::Told(n));
                }
                Job::Flush(n, new) => {
                    if let Some(u) = all.iter_mut().find(|u| u.n == n) {
                        u.turned.extend(new);
                        u.flush = Some(Instant::now() + SILENT);
                    }
                }
            }
        }
        // whoever is behind the most, so that all tracks go on together
        if let Some(u) = all.iter_mut().max_by_key(|u| u.waiting()).filter(|u| u.waiting() > 0) {
            if u.work(&tx) {
                say(&format!("woke {}", u.n));
            }
            continue;
        }
        let now = Instant::now();
        all.iter_mut().filter(|u| u.flush.is_some_and(|f| f <= now)).for_each(|u| u.silence());
        let flush = all.iter().filter_map(|u| u.flush).min();
        sleeps.store(1, SeqCst);
        // it may have asked in this moment and not seen that we sleep
        if all.iter().all(|u| u.waiting() == 0) {
            flush.map_or_else(std::thread::park, |f| std::thread::park_timeout(f.saturating_duration_since(now)));
        }
        sleeps.store(0, SeqCst);
    }
}

/// What a plugin prints must not get between our lines, so it gets other places for that.
fn private() -> std::io::Result<(File, File)> {
    let nothing = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let nothing = File::options().read(true).write(true).open(nothing)?;
    #[cfg(unix)]
    {
        use std::os::fd::{AsRawFd, FromRawFd};
        // SAFETY: these calls only take numbers, and what comes out of `fcntl` belongs to nobody else
        let own = |fd: i32| unsafe {
            // programs that the plugin starts do not get it, or rustcut would wait for them too
            let own = libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3);
            if own < 0 || libc::dup2(nothing.as_raw_fd(), fd) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(File::from_raw_fd(own))
        };
        _ = own(2);
        Ok((own(0)?, own(1)?))
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::{FromRawHandle, IntoRawHandle, RawHandle};
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetStdHandle(which: u32) -> usize;
            fn SetStdHandle(which: u32, to: usize) -> i32;
            fn SetHandleInformation(handle: usize, which: u32, to: u32) -> i32;
            fn SetErrorMode(mode: u32) -> u32;
        }
        // SAFETY: it takes a number. Without it Windows shows a window for every crash and holds the process until somebody looks
        unsafe { SetErrorMode(3) };
        let nothing = nothing.into_raw_handle() as usize;
        let own = |which: i32| -> std::io::Result<File> {
            // SAFETY: the handles are open as long as this process, and from here on only these two files use them
            unsafe {
                let own = GetStdHandle(which as u32);
                SetStdHandle(which as u32, nothing);
                // programs that the plugin starts do not get it, or rustcut would wait for them too
                SetHandleInformation(own, 1, 0);
                if own == 0 || own == usize::MAX {
                    Err(std::io::ErrorKind::BrokenPipe.into())
                } else {
                    Ok(File::from_raw_handle(own as RawHandle))
                }
            }
        };
        _ = own(-12);
        Ok((own(-10)?, own(-11)?))
    }
}

/// Ends this process at once. What plugins want to do at its end is not done, many crash or hang there.
fn end() -> ! {
    #[cfg(unix)]
    // SAFETY: it takes a number and does not come back
    unsafe {
        libc::_exit(0)
    }
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcess() -> isize;
            fn TerminateProcess(process: isize, code: u32) -> i32;
        }
        // SAFETY: a process may always end itself
        unsafe { TerminateProcess(GetCurrentProcess(), 0) };
        std::process::abort()
    }
}

/// the language of the window, for what goes wrong
fn speak() {
    std::env::var("RUSTCUT_SPEAK").iter().for_each(|l| crate::lang::speak(l));
}

/// `rustcut plugin look FILE`: a line for each effect in it, its id, name and maker with tabs between them, and one for the end.
pub fn look(file: &Path) -> Result<(), String> {
    speak();
    let (_, mut out) = private().map_err(|e| e.to_string())?;
    let all = Library::open(file).and_then(|l| {
        let all: Vec<_> = l.all()?.into_iter().map(|a| format!("plugin\t{}\t{}\t{}\n", a.id, a.name, a.maker)).collect();
        std::mem::forget(l);
        // stays English. Without it one that has only instruments would be taken for one that crashed
        Ok(all.concat() + "that is all\n")
    });
    _ = out.write_all(all.unwrap_or_else(|e| format!("bad\t{}\n", e.lines().next().unwrap_or(""))).as_bytes());
    end()
}

// stays English
fn here(n: u32, delay: u32) -> String {
    format!("here {n} {delay}")
}
// stays English
fn bad(n: u32, why: &str) -> String {
    format!("bad {n} {}", why.lines().next().unwrap_or(""))
}

// stays English
fn value(n: u32, v: &Value) -> String {
    let [min, max, default, now, step] = v.numbers;
    format!("value {n} {}\t{min}\t{max}\t{default}\t{now}\t{step}\t{}\t{}", v.id, v.name, v.part)
}
// stays English
fn with_text(line: &str, text: &str) -> String {
    format!("{line}\t{text}")
}
// stays English
fn late(n: u32) -> String {
    format!("delay {n}")
}
// stays English
fn caught(n: u32) -> String {
    format!("catch {n}")
}
// stays English
fn turned(n: u32, id: u32, v: f32) -> String {
    format!("turned {n} {id} {v}")
}
// stays English
fn own(n: u32, state: Saved) -> String {
    format!("own {n} {}", saved(state))
}
// stays English
fn saved(state: Saved) -> String {
    match state {
        Ok(s) => packed(&s),
        Err(Unsaved::TooLarge) => "large".into(),
        Err(Unsaved::Refused) => "refused".into(),
    }
}
// stays English
fn shown(n: u32, r: Result<bool, String>) -> String {
    match r {
        Ok(there) => format!("window {n} {}", there as u8),
        Err(why) => format!("window {n} 0 {}", why.lines().next().unwrap_or("")),
    }
}
// stays English
fn says(n: u32, state: Saved) -> String {
    format!("state {n} {}", saved(state))
}

pub fn run(file: &Path) -> Result<(), String> {
    speak();
    let (input, out) = private().map_err(|e| e.to_string())?;
    let out = Arc::new(Mutex::new(out));
    // in one piece, two threads write
    let say = move |line: &str| _ = out.lock().unwrap().write_all(format!("{line}\n").as_bytes());
    let (tx, rx) = channel();
    let mut lines = BufReader::new(input).lines().map_while(Result::ok);
    let sleeps = lines.next().unwrap_or_default();
    let sleeps = Arc::new(Shared::open(Path::new(&sleeps)).map_err(|e| e.to_string())?);
    let (jobs, rj) = channel();
    let worker = {
        let (tx, sleeps, say) = (tx.clone(), sleeps.clone(), say.clone());
        std::thread::spawn(move || sound(rj, tx, sleeps, say)).thread().clone()
    };
    {
        let (tx, worker) = (tx.clone(), worker.clone());
        std::thread::spawn(move || {
            for l in lines {
                if l == "wake" {
                    worker.unpark();
                } else {
                    _ = tx.send(Msg::Line(l));
                }
            }
            _ = tx.send(Msg::End);
            // a plugin that hangs would stay for ever
            std::thread::sleep(Duration::from_secs(3));
            end();
        });
    }
    let give = |j: Job| {
        _ = jobs.send(j);
        worker.unpark();
    };
    // all that needs the plugins ends before it is closed
    let mut library: Option<Result<Library, String>> = None;
    let mut mains: HashMap<u32, (Vec<Main>, Arc<Shared>)> = HashMap::new();
    let mut windows = Windows::new(is_vst2(file));
    let mut edits = Edits::default();
    // those that are being started again, and whether somebody has asked how late they are meanwhile
    let mut resting: HashMap<u32, bool> = HashMap::new();
    loop {
        match next(&rx, &mut windows, &mut edits) {
            Msg::Line(l) => {
                let mut words = l.splitn(3, ' ');
                let (what, n) = (words.next().unwrap_or(""), words.next().and_then(|n| n.parse::<u32>().ok()).unwrap_or(0));
                let rest = words.next().unwrap_or("");
                match what {
                    "new" => {
                        let mut parts = rest.split('\t');
                        let (id, memory, offline) =
                            (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next() == Some("offline"));
                        let state = parts.next().and_then(unpacked);
                        // what is behind it is for the tests
                        let id = id.split(' ').next().unwrap_or("");
                        let library = library.get_or_insert_with(|| Library::open(file));
                        let unit = |l: &Library| unit(l, id, n, &tx, Path::new(memory), (state.as_deref(), offline));
                        match library.as_ref().map_err(|e| e.clone()).and_then(unit) {
                            Ok((u, delay)) => {
                                edits.quiet(n);
                                mains.insert(n, (u.all.iter().map(Running::main).collect(), u.shared.clone()));
                                give(Job::Add(Box::new(u)));
                                say(&here(n, delay));
                            }
                            Err(e) => say(&bad(n, &e)),
                        }
                    }
                    "load" => {
                        let Some((all, shared)) = mains.get(&n) else { continue };
                        edits.quiet(n);
                        let took = unpacked(rest).ok_or_else(damaged_settings).and_then(|s| all.iter().try_for_each(|m| m.load(&s)));
                        give(Job::Late(n, all[0].delay()));
                        shared.at(CHANGES).store(0, SeqCst);
                        worker.unpark();
                        say(&took.map_or_else(|e| bad(n, &e), |()| here(n, all[0].delay())));
                    }
                    "delay" => _ = tx.send(Msg::Delay(n, true)),
                    "catch" => give(Job::Tell(n)),
                    "save" => {
                        let state = mains.get(&n).map(|(all, _)| all[0].save());
                        say(&says(n, state.unwrap_or(Ok(vec![]))));
                    }
                    "values" => {
                        let all = mains.get(&n).map(|(all, _)| all[0].values()).unwrap_or_default();
                        all.iter().for_each(|v| say(&value(n, v)));
                        say(&l);
                    }
                    "text" => {
                        if let (Some((all, _)), Some((id, bits))) = (mains.get(&n), rest.split_once(' ')) {
                            let v = f32::from_bits(bits.parse().unwrap_or(0));
                            say(&with_text(&l, &all[0].text(id.parse().unwrap_or(0), v)));
                        }
                    }
                    "show" => {
                        if let Some((all, _)) = mains.get(&n) {
                            if !windows.has(n) {
                                edits.quiet(n);
                                edits.known.insert(n, all[0].values().iter().map(|v| v.id).collect());
                            }
                            windows.show(n, rest, all[0].clone());
                        }
                    }
                    "hide" => windows.hide(n),
                    "front" => windows.front(n == 1),
                    "end" => {
                        windows.hide(n);
                        give(Job::Rest(n, false))
                    }
                    _ => {}
                }
            }
            Msg::Restart(n) => {
                resting.entry(n).or_insert(false);
                give(Job::Rest(n, true))
            }
            Msg::Delay(n, true) => _ = tx.send(Msg::Delay(n, false)),
            Msg::Delay(n, false) => match (resting.get_mut(&n), mains.get(&n)) {
                (Some(asked), _) => *asked = true,
                (None, Some((all, _))) => {
                    let delay = all[0].delay();
                    give(Job::Late(n, delay));
                    say(&here(n, delay));
                    say(&late(n));
                }
                _ => {}
            },
            Msg::Told(n) => {
                if let (true, Some((all, _))) = (edits.take(n), mains.get(&n)) {
                    say(&own(n, keep(all)));
                }
                say(&caught(n));
            }
            Msg::Rests(mut u, back) => {
                u.all.iter_mut().for_each(Running::deactivate);
                let asked = resting.remove(&u.n) == Some(true);
                if !back {
                    mains.remove(&u.n);
                    edits.forget(u.n);
                    continue;
                }
                let goes = u.all.iter_mut().try_for_each(Running::activate);
                if let Err(why) = goes {
                    // nothing may reach it after it was closed
                    windows.hide(u.n);
                    mains.remove(&u.n);
                    edits.forget(u.n);
                    say(&bad(u.n, &why));
                } else {
                    u.late = u.all[0].main().delay();
                    say(&here(u.n, u.late));
                    if asked {
                        say(&late(u.n));
                    }
                    give(Job::Add(u));
                }
            }
            // an answer to what rustcut has turned, which may be older than that by now
            Msg::Turned(n, id, _) | Msg::Pass(n, id, _) if edits.is_ours(n, Some(id), &windows) => {}
            Msg::Hand(n, id, on) if !(!on && edits.is_held(n)) && edits.is_ours(n, Some(id), &windows) => {}
            Msg::Dirty(n) if edits.is_ours(n, None, &windows) => {}
            Msg::Turned(n, id, v) => {
                if edits.turned(n, id, windows.any()) {
                    say(&turned(n, id, v));
                }
            }
            Msg::Hand(n, _, on) => edits.hand(n, on),
            Msg::Dirty(n) => edits.dirty(n),
            Msg::Flush(n) => give(Job::Flush(n, None)),
            Msg::Pass(n, id, v) => give(Job::Flush(n, Some((id, v)))),
            Msg::Follow(n, all) => {
                let Some((mains, _)) = mains.get(&n) else { continue };
                edits.ours.entry(n).or_default().extend(all.iter().map(|t| (t.0, Instant::now())));
                // no test has a screen
                if windows.any() || cfg!(feature = "testing") {
                    mains[0].follow(&all);
                }
            }
            Msg::Resize(n, size) => windows.resize(n, size),
            Msg::Shown(n, r) => {
                give(Job::Shows(n, r == Ok(true)));
                say(&shown(n, r))
            }
            Msg::Closed(n) => windows.hide(n),
            Msg::Save(n) => {
                let Some((all, _)) = mains.get(&n) else { continue };
                say(&own(n, keep(all)));
            }
            Msg::Callback(n) => mains.get(&n).into_iter().flat_map(|m| &m.0).for_each(Main::call),
            Msg::End => break,
        }
    }
    end()
}

/// How a plugin is set after a hand was on it. The other channel has no window of its own and gets the same.
fn keep(all: &[Main]) -> Saved {
    let state = all[0].save();
    if let Ok(s) = &state
        && !s.is_empty()
    {
        all[1..].iter().for_each(|m| _ = m.load(s));
    }
    state
}

/// What somebody changes in the windows of plugins, until it is worth saying so.
#[derive(Default)]
struct Edits {
    /// by plugin: since when nothing has moved, and how many hands are on it
    all: HashMap<u32, (Option<Instant>, u32)>,
    /// Until then it is only busy with what we have told it.
    quiet: HashMap<u32, Instant>,
    /// what somebody can turn, others are meters
    known: HashMap<u32, HashSet<u32>>,
    /// when rustcut has turned which value of a plugin
    ours: HashMap<u32, HashMap<u32, Instant>>,
}

impl Edits {
    const CALM: Duration = Duration::from_millis(250);

    fn quiet(&mut self, n: u32) {
        self.all.remove(&n);
        self.quiet.insert(n, Instant::now() + 2 * Edits::CALM);
    }
    fn forget(&mut self, n: u32) {
        self.all.remove(&n);
        self.quiet.remove(&n);
        self.known.remove(&n);
        self.ours.remove(&n);
    }
    /// Rustcut has just turned this value, or any. What the plugin says about it then is no hand, unless its window is in use.
    fn is_ours(&self, n: u32, id: Option<u32>, windows: &Windows) -> bool {
        let new = |t: (&u32, &Instant)| id.is_none_or(|id| id == *t.0) && t.1.elapsed() < 2 * Edits::CALM;
        !(windows.has(n) && windows.in_use()) && self.ours.get(&n).is_some_and(|o| o.iter().any(new))
    }
    fn is_held(&self, n: u32) -> bool {
        self.all.get(&n).is_some_and(|e| e.1 > 0)
    }
    fn hand(&mut self, n: u32, on: bool) {
        let e = self.all.entry(n).or_default();
        *e = (Some(Instant::now()), if on { e.1 + 1 } else { e.1.saturating_sub(1) });
    }
    /// Whether a hand has done that. Not all say when one is there.
    fn turned(&mut self, n: u32, id: u32, any_window: bool) -> bool {
        let held = self.is_held(n);
        let known = self.known.get(&n).is_none_or(|k| k.contains(&id));
        let by_hand = known && (held || any_window && self.known.contains_key(&n) && !self.is_quiet(n));
        if by_hand {
            self.all.entry(n).or_default().0 = Some(Instant::now());
        }
        by_hand
    }
    fn dirty(&mut self, n: u32) {
        if self.known.contains_key(&n) && !self.is_quiet(n) {
            self.all.entry(n).or_default().0 = Some(Instant::now());
        }
    }
    fn is_quiet(&self, n: u32) -> bool {
        self.quiet.get(&n).is_some_and(|q| *q > Instant::now())
    }
    /// Whether it has changed since it was saved last. Then it is saved now.
    fn take(&mut self, n: u32) -> bool {
        self.all.remove(&n).is_some_and(|e| e.0.is_some())
    }
    /// one that is to be saved now
    fn due(&mut self) -> Option<u32> {
        let due = |e: &(Option<Instant>, u32)| e.1 == 0 && e.0.is_some_and(|t| t.elapsed() >= Edits::CALM);
        let n = *self.all.iter().find(|(_, e)| due(e))?.0;
        self.all.remove(&n);
        Some(n)
    }
}

/// Waits for the next thing to do. The windows have their turns meanwhile.
fn next(rx: &Receiver<Msg>, windows: &mut Windows, edits: &mut Edits) -> Msg {
    loop {
        if windows.waits() {
            windows.turn(Duration::ZERO);
        }
        if let Some((n, r)) = windows.news() {
            return Msg::Shown(n, r);
        }
        if let Ok(m) = rx.try_recv() {
            return m;
        }
        if let Some(n) = edits.due() {
            return Msg::Save(n);
        }
        let most = call_all().min(if edits.all.is_empty() { Duration::MAX } else { Duration::from_millis(20) });
        if windows.any() {
            windows.turn(most);
            continue;
        }
        messages();
        if let Ok(m) = rx.recv_timeout(if cfg!(windows) { most.min(Duration::from_millis(20)) } else { most }) {
            return m;
        }
    }
}

fn unit(
    library: &Library,
    id: &str,
    n: u32,
    tx: &Sender<Msg>,
    memory: &Path,
    (state, offline): (Option<&[u8]>, bool),
) -> Result<(Unit, u32), String> {
    let shared = Arc::new(Shared::open(memory).map_err(|e| e.to_string())?);
    let mut all = vec![library.make(id, n, tx.clone(), state, offline)?];
    if all[0].channels() == [1, 1] {
        // One that is alone gets both sides added up. A process for the second would keep them apart, but hardly one refuses: every
        // other host opens a plugin many times in one process.
        all.extend(library.make(id, n, tx.clone(), state, offline).ok());
    }
    let delay = all[0].main().delay();
    Ok((Unit { n, shared, all, next: 0, from: 0, late: delay, at: Moment::NONE, turned: vec![], flush: None, shows: false }, delay))
}
