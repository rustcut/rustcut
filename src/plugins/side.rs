//! The process of a plugin: `rustcut plugin FILE`. It gets lines on its standard input and answers with lines:
//!
//! | rustcut says | and gets back |
//! |---|---|
//! | `new N ID`, and with tabs the memory for its sound and `offline` or `plays` | `here N DELAY` in samples, or `bad N` and a sentence |
//! | the same with a state behind another tab | |
//! | `load N` and a state | `here`, chunks wait meanwhile |
//! | `save N` | `state N` and how it is set now |
//! | `values N` | `value N` for each, with tabs: number, least, most, start, now, step, name, part. Then `values N` |
//! | `text N ID BITS` | the same with a tab and what the plugin writes for this value |
//! | `end N` | |
//! | `wake` | `woke N` whenever a chunk is done that somebody waits for |
//!
//! A state is its length, a colon, and base64. `here` comes again when the delay changes. When its input ends the process does too.
use super::clap::Value;
use super::kinds::{Library, Main, Running};
use super::shared::{ASKED, CHANGES, FROM, SLEEPS, SLOTS, Shared, WANTED};
use super::{packed, unpacked};
use crate::lock::Mutex;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering::*;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

/// for the main thread, where a plugin is made and changed
pub enum Msg {
    Line(String),
    /// the plugin wants to be switched off and on again, to change its delay for example
    Restart(u32),
    Callback(u32),
    /// from the thread for sound, which lets go of it. True when it comes back there.
    Rests(Box<Unit>, bool),
    End,
}

/// for the thread for sound
enum Job {
    Add(Box<Unit>),
    /// let go of it, and whether it comes back
    Rest(u32, bool),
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
}

impl Unit {
    /// chunks that wait
    fn waiting(&self) -> u32 {
        if self.shared.at(CHANGES).load(SeqCst) == 1 {
            return 0;
        }
        let from = self.shared.at(FROM).load(SeqCst);
        self.shared.at(ASKED).load(SeqCst).wrapping_sub(self.next.max(from)).min(i32::MAX as u32)
    }

    /// Does the next one. True when somebody has waited for it.
    fn work(&mut self) -> bool {
        let (from, asked) = (self.shared.at(FROM).load(SeqCst), self.shared.at(ASKED).load(SeqCst));
        if from != self.from {
            (self.from, self.next) = (from, from.max(self.next));
            self.all.iter_mut().for_each(Running::reset);
        }
        // Nobody waits for those any more, and soon they would be written over. An export never gets this far ahead.
        let mut turned = vec![];
        if asked - self.next > SLOTS / 2 {
            // what was turned in them counts all the same
            (self.next.max(asked.saturating_sub(SLOTS))..asked - 1).for_each(|k| turned.extend(self.shared.turned(k)));
            self.next = asked - 1;
        }
        let k = self.next;
        let mut chunk = self.shared.handed(k);
        turned.extend(self.shared.turned(k));
        let two = self.all.len() == 2;
        for (i, r) in self.all.iter_mut().enumerate() {
            r.run(&mut chunk, two.then_some(i), &turned);
        }
        self.shared.give(k, &chunk);
        self.next = k + 1;
        let wanted = self.shared.at(WANTED);
        let w = wanted.load(SeqCst);
        w != 0 && w <= k + 1 && wanted.compare_exchange(w, 0, SeqCst, SeqCst).is_ok()
    }
}

// stays English
fn sound(jobs: Receiver<Job>, tx: Sender<Msg>, sleeps: Arc<Shared>, say: impl Fn(&str)) {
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
            }
        }
        // whoever is behind the most, so that all tracks go on together
        if let Some(u) = all.iter_mut().max_by_key(|u| u.waiting()).filter(|u| u.waiting() > 0) {
            if u.work() {
                say(&format!("woke {}", u.n));
            }
            continue;
        }
        sleeps.store(1, SeqCst);
        // it may have asked in this moment and not seen that we sleep
        if all.iter().all(|u| u.waiting() == 0) {
            std::thread::park();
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
        // SAFETY: these three calls only take numbers, and what comes out of `dup` belongs to nobody else
        let own = |fd: i32| unsafe {
            let own = libc::dup(fd);
            if own < 0 || libc::dup2(nothing.as_raw_fd(), fd) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(File::from_raw_fd(own))
        };
        Ok((own(0)?, own(1)?))
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::{FromRawHandle, IntoRawHandle, RawHandle};
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetStdHandle(which: u32) -> usize;
            fn SetStdHandle(which: u32, to: usize) -> i32;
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
                if own == 0 || own == usize::MAX {
                    Err(std::io::ErrorKind::BrokenPipe.into())
                } else {
                    Ok(File::from_raw_handle(own as RawHandle))
                }
            }
        };
        Ok((own(-10)?, own(-11)?))
    }
}

/// the language of the window, for what goes wrong
fn speak() {
    std::env::var("RUSTCUT_SPEAK").iter().for_each(|l| crate::lang::speak(l));
}

/// `rustcut plugin look FILE`: a line for each plugin in it, its id, name and maker with tabs between them.
pub fn look(file: &Path) -> Result<(), String> {
    speak();
    let (_, mut out) = private().map_err(|e| e.to_string())?;
    let end = Library::open(file).map(|l| {
        let all: Vec<_> = l.all().into_iter().map(|a| format!("plugin\t{}\t{}\t{}\n", a.id, a.name, a.maker)).collect();
        std::mem::forget(l);
        all.concat()
    });
    _ = out.write_all(end.unwrap_or_else(|e| format!("bad\t{}\n", e.lines().next().unwrap_or(""))).as_bytes());
    std::process::exit(0);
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
/// None is too much
// stays English
fn says(n: u32, state: Option<Vec<u8>>) -> String {
    state.map_or(format!("state {n} -"), |s| format!("state {n} {}", packed(&s)))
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
            std::process::exit(0);
        });
    }
    let give = |j: Job| {
        _ = jobs.send(j);
        worker.unpark();
    };
    // all that needs the plugins ends before it is closed
    let mut library: Option<Result<Library, String>> = None;
    let mut mains: HashMap<u32, (Vec<Main>, Arc<Shared>)> = HashMap::new();
    while let Ok(m) = rx.recv() {
        match m {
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
                                mains.insert(n, (u.all.iter().map(Running::main).collect(), u.shared.clone()));
                                give(Job::Add(Box::new(u)));
                                say(&here(n, delay));
                            }
                            Err(e) => say(&bad(n, &e)),
                        }
                    }
                    "load" => {
                        let Some((all, shared)) = mains.get(&n) else { continue };
                        let took = unpacked(rest).is_some_and(|s| all.iter().all(|m| m.load(&s)));
                        shared.at(CHANGES).store(0, SeqCst);
                        worker.unpark();
                        say(&if took { here(n, all[0].delay()) } else { bad(n, t!("The plugin does not take its settings")) });
                    }
                    "save" => {
                        let state = mains.get(&n).map(|(all, _)| all[0].save());
                        say(&says(n, state.unwrap_or(Some(vec![]))));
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
                    "end" => give(Job::Rest(n, false)),
                    _ => {}
                }
            }
            Msg::Restart(n) => give(Job::Rest(n, true)),
            Msg::Rests(mut u, back) => {
                u.all.iter_mut().for_each(Running::deactivate);
                if !back {
                    mains.remove(&u.n);
                    continue;
                }
                if u.all.iter_mut().all(Running::activate) {
                    say(&here(u.n, u.all[0].main().delay()));
                    give(Job::Add(u));
                } else {
                    say(&bad(u.n, t!("The plugin did not start")));
                }
            }
            Msg::Callback(n) => mains.get(&n).into_iter().flat_map(|m| &m.0).for_each(Main::call),
            Msg::End => break,
        }
    }
    // many plugins crash when they are taken apart at the end, and nobody needs that
    std::process::exit(0);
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
        all.push(library.make(id, n, tx.clone(), state, offline)?);
    }
    let delay = all[0].main().delay();
    Ok((Unit { n, shared, all, next: 0, from: 0 }, delay))
}
