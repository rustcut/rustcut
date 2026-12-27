//! How long the way to a plugin takes that runs in a process of its own: the samples lie in shared memory, a byte through a pipe
//! wakes who sleeps. Lines with TRIP in the log of the tests.
use crate::audio::CHUNK;
use crate::model::SR;
use memmap2::MmapMut;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering::*};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// chunks the player mixes at a time
const BLOCK: u32 = 4;
const TRACKS: usize = 8;
const PLUGINS: usize = 4;
/// chunks that can be on their way for one track
const SLOTS: usize = 32;
/// While playing a block waits as long as this for all plugins together, then goes on without them.
const PATIENCE: Duration = Duration::from_millis(5);

type Sound = [f32; CHUNK * 2];

/// The memory both sides see. First numbers, then for each track a ring of what goes in and one of what comes out.
struct Shared(MmapMut);
const SLEEPS: usize = 0;
/// the slot whose number the other side waits for, plus one
const WANTED: usize = 1;
const ASKED: usize = 16;
/// for each slot the number of the chunk that lies in it finished, plus one
const MADE: usize = ASKED + TRACKS;
const NUMBERS: usize = (MADE + TRACKS * SLOTS) * 4;
const BYTES: usize = NUMBERS + 2 * TRACKS * SLOTS * size_of::<Sound>();

impl Shared {
    fn open(path: &Path) -> Shared {
        let f = std::fs::OpenOptions::new().read(true).write(true).open(path).unwrap();
        // SAFETY: only these two processes know the file, and it keeps its length
        Shared(unsafe { MmapMut::map_mut(&f).unwrap() })
    }
    fn at(&self, i: usize) -> &AtomicU32 {
        assert!(i * 4 < NUMBERS);
        // SAFETY: the map begins at a page, and these bytes are only touched as atomics
        unsafe { &*self.0.as_ptr().cast::<AtomicU32>().add(i) }
    }
    fn place(&self, out: bool, slot: usize) -> *mut Sound {
        assert!(slot < TRACKS * SLOTS);
        // SAFETY: it lies in the map, see BYTES
        unsafe { self.0.as_ptr().add(NUMBERS).cast_mut().cast::<Sound>().add(slot + out as usize * TRACKS * SLOTS) }
    }
    fn read(&self, out: bool, slot: usize) -> Sound {
        // SAFETY: any bytes are numbers. Who is so late that the other side writes here again throws the chunk away
        unsafe { self.place(out, slot).read_volatile() }
    }
    fn write(&self, out: bool, slot: usize, sound: &Sound) {
        // SAFETY: only one side writes to each of the two rings
        unsafe { self.place(out, slot).write_volatile(*sound) }
    }
}

fn slot(track: usize, k: u32) -> usize {
    track * SLOTS + k as usize % SLOTS
}

/// Half as loud, after as much work as so many filters are.
fn plugin(sound: &mut Sound, filters: u32) {
    for _ in 0..filters {
        let (mut a, mut b) = (0f32, 0f32);
        for v in sound.iter() {
            let y = v * 0.2 + a;
            a = v * 0.3 - y * 0.1 + b;
            b = v * 0.2 - y * 0.05;
        }
        std::hint::black_box((a, b));
    }
    sound.iter_mut().for_each(|v| *v *= 0.5);
}

struct Plugin {
    child: Child,
    woken: Receiver<()>,
    shared: Shared,
    path: PathBuf,
    wakes: usize,
    /// Its last answer did not come in time. Nobody waits for it again before it has caught up.
    behind: bool,
}

impl Plugin {
    fn start(dir: &Path, i: usize, filters: u32, slow: &str) -> Plugin {
        let path = dir.join(format!("trip-{i}"));
        std::fs::write(&path, vec![0u8; BYTES]).unwrap();
        let mut c = Command::new(std::env::current_exe().unwrap());
        c.args(["--exact", "audio::trip_tests::the_other_side", "--ignored", "--nocapture"]);
        c.env("RUSTCUT_TRIP", &path).env("RUSTCUT_TRIP_FILTERS", filters.to_string()).env("RUSTCUT_TRIP_SLOW", slow);
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap();
        let (mut bytes, (tx, woken)) = (child.stderr.take().unwrap(), channel());
        std::thread::spawn(move || while matches!(bytes.read(&mut [0; 64]), Ok(1..)) && tx.send(()).is_ok() {});
        Plugin { child, woken, shared: Shared::open(&path), path, wakes: 0, behind: false }
    }

    fn wake(&mut self) {
        if self.shared.at(SLEEPS).swap(0, SeqCst) == 1 {
            self.wakes += 1;
            self.child.stdin.as_mut().unwrap().write_all(&[1]).unwrap();
        }
    }

    /// Hands out chunk `k` and takes back the one `ahead` chunks before it, as it was when it does not come in `time`.
    /// True when it came.
    fn step(&mut self, track: usize, k: u32, ahead: u32, sound: &mut Sound, time: &mut Duration) -> bool {
        self.shared.write(false, slot(track, k), sound);
        self.shared.at(ASKED + track).store(k + 1, SeqCst);
        if k < ahead {
            *sound = [0.0; CHUNK * 2];
            return true;
        }
        let want = k - ahead;
        let s = slot(track, want);
        let ready = |p: &Plugin| p.shared.at(MADE + s).load(SeqCst) == want + 1;
        while !ready(self) {
            self.wake();
            self.shared.at(WANTED).store(s as u32 + 1, SeqCst);
            if ready(self) {
                break;
            }
            let begin = Instant::now();
            let came = !self.behind && self.woken.recv_timeout(*time).is_ok();
            *time = time.saturating_sub(begin.elapsed());
            if !came && !ready(self) {
                *sound = self.shared.read(false, s);
                self.behind = true;
                return false;
            }
        }
        *sound = self.shared.read(true, s);
        self.behind = false;
        true
    }
}

impl Drop for Plugin {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        _ = self.child.wait();
        _ = std::fs::remove_file(&self.path);
    }
}

#[test]
#[ignore = "a process of its own, for the_way_to_a_plugin"]
fn the_other_side() {
    let Some(path) = std::env::var_os("RUSTCUT_TRIP") else { return };
    let filters = std::env::var("RUSTCUT_TRIP_FILTERS").unwrap().parse().unwrap();
    let slow = std::env::var("RUSTCUT_TRIP_SLOW").unwrap();
    let shared = Shared::open(Path::new(&path));
    let mut input = std::io::stdin().lock();
    let mut next = [0u32; TRACKS];
    loop {
        let asked = |t: usize| shared.at(ASKED + t).load(SeqCst);
        let Some(t) = (0..TRACKS).filter(|t| asked(*t) > next[*t]).min_by_key(|t| next[*t]) else {
            shared.at(SLEEPS).store(1, SeqCst);
            // it may have asked in this moment and not seen that we sleep
            let news = (0..TRACKS).any(|t| asked(t) > next[t]);
            if (!news || shared.at(SLEEPS).swap(0, SeqCst) == 0) && !matches!(input.read(&mut [0]), Ok(1)) {
                return;
            }
            continue;
        };
        if asked(t) - next[t] > SLOTS as u32 / 2 {
            next[t] = asked(t) - 1;
        }
        let k = next[t];
        let s = slot(t, k);
        let mut sound = shared.read(false, s);
        plugin(&mut sound, filters);
        if t == 0 && (slow == "once" && k % 188 == 100 || slow == "always" && k % BLOCK == 0) {
            let begin = Instant::now();
            while begin.elapsed() < Duration::from_millis(30) {
                std::hint::spin_loop();
            }
        }
        shared.write(true, s, &sound);
        shared.at(MADE + s).store(k + 1, SeqCst);
        next[t] = k + 1;
        if shared.at(WANTED).compare_exchange(s as u32 + 1, 0, SeqCst, SeqCst).is_ok() {
            std::io::stderr().write_all(&[1]).unwrap();
        }
    }
}

/// ms that this thread was really on a processor. What is missing to the time that went by it has slept.
#[cfg(unix)]
fn computed() -> f64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: it fills in the struct
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) };
    t.tv_sec as f64 * 1e3 + t.tv_nsec as f64 / 1e6
}
#[cfg(not(unix))]
fn computed() -> f64 {
    f64::NAN
}

/// Four plugins on eight tracks. Other tests may run beside this one, so it goes several times and the best and the middle one are
/// said.
#[test]
#[ignore = "measures for a minute, numbers are in docs/DECISIONS.md"]
fn the_way_to_a_plugin() {
    // past the test program, which keeps what a test says when it goes well
    let say = |s: String| _ = std::io::stderr().write_all(format!("TRIP {s}\n").as_bytes());
    let d = crate::media::tests::dir("trip");
    say(format!("{} processors", std::thread::available_parallelism().map_or(0, |n| n.get())));
    for (name, ahead, filters, slow) in [
        ("no process, light plugins", None, 0, ""),
        ("no process, plugins with work", None, 32, ""),
        ("waits for each answer, light", Some(0), 0, ""),
        ("waits for each answer, with work", Some(0), 32, ""),
        ("takes the answer 4 chunks later, light", Some(4), 0, ""),
        ("takes the answer 4 chunks later, with work", Some(4), 32, ""),
        ("4 later, one needs 30 ms once a second", Some(4), 0, "once"),
        ("4 later, one needs 30 ms in every block", Some(4), 0, "always"),
    ] {
        let start = |i| Plugin::start(&d, i, filters, if i == 1 { slow } else { "" });
        let mut all: Vec<Plugin> = (0..if ahead.is_some() { PLUGINS } else { 0 }).map(start).collect();
        let ahead = ahead.unwrap_or(0);
        let level = |t: usize, k: u32| (k % 1000 + t as u32 + 1) as f32;
        let mut k = 0;
        for plays in [false, true] {
            if !slow.is_empty() && !plays {
                continue;
            }
            let mut runs: Vec<(Duration, Duration)> = vec![];
            let blocks = SR as u32 / (BLOCK * CHUNK as u32);
            let (mut missed, mut wakes, mut work) = (0, 0, 0.0);
            // the first run is not counted, the processes start in it
            for run in 0..6 {
                let (mut spent, mut longest, begin) = (Duration::ZERO, Duration::ZERO, Instant::now());
                all.iter_mut().for_each(|p| p.wakes = 0);
                for b in 0..blocks {
                    if plays {
                        let due = begin + Duration::from_secs_f64((b * BLOCK) as f64 * CHUNK as f64 / SR as f64);
                        std::thread::sleep(due.saturating_duration_since(Instant::now()));
                    }
                    let (from, on) = (Instant::now(), computed());
                    let mut time = if plays && run > 0 { PATIENCE } else { Duration::from_secs(20) };
                    for _ in 0..BLOCK {
                        for t in 0..TRACKS {
                            let mut sound = [level(t, k); CHUNK * 2];
                            for p in &mut all {
                                missed += !p.step(t, k, ahead, &mut sound, &mut time) as usize * (run > 0) as usize;
                            }
                            if all.is_empty() {
                                (0..PLUGINS).for_each(|_| plugin(&mut sound, filters));
                            }
                            let late = ahead * PLUGINS as u32;
                            let right = if k < late { 0.0 } else { level(t, k - late) };
                            let made = [sound[0], sound[CHUNK * 2 - 1]];
                            assert!(made == [right / 16.0; 2] || plays && (0..4).any(|n| made == [right / (1 << n) as f32; 2]), "{made:?}");
                        }
                        k += 1;
                    }
                    all.iter_mut().for_each(Plugin::wake);
                    spent += from.elapsed();
                    work += if run > 0 { computed() - on } else { 0.0 };
                    longest = longest.max(from.elapsed());
                }
                if run > 0 {
                    runs.push((spent, longest));
                    wakes += all.iter().map(|p| p.wakes).sum::<usize>();
                }
            }
            runs.sort();
            let ms = |d: Duration| d.as_secs_f64() * 1e3;
            let secs = (blocks * BLOCK) as f64 * CHUNK as f64 / SR as f64;
            let what = if plays { "playing" } else { "export" };
            let longest = runs.iter().map(|r| r.1).max().unwrap();
            assert!(plays || missed == 0);
            say(format!(
                "{name}, {what}: best {:.1}, middle {:.1} ms per second, {:.1} of it computing, longest block {:.1} ms, {:.0} wakes and {:.1} chunks missed per second",
                ms(runs[0].0) / secs,
                ms(runs[2].0) / secs,
                work / secs / 5.0,
                ms(longest),
                wakes as f64 / secs / 5.0,
                missed as f64 / secs / 5.0
            ));
        }
    }
    crate::media::tests::clear(&d);
}
