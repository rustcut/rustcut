//! Finds footage by describing it. Somebody switches it on once, then every video and picture of a project is looked through in the
//! background, one file after the other, while nothing plays and nothing is exported. What was seen stays in the cache under the
//! file, 784 bytes for each look, so a question is answered at once. Nothing leaves the computer.
mod moments;
mod net;
#[cfg(feature = "testing")]
pub mod tests;

use crate::fetch::FOOTAGE;
use crate::lock::{Condvar, Mutex};
use crate::media::people::net::Crew;
use crate::media::*;
use crate::model::*;
use moments::{Cutter, Look, Piece, STEP, closest};
#[cfg(not(feature = "testing"))]
use net::Net;
use net::SIDE;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::hash::{Hash, Hasher};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, MutexGuard};
use std::time::{Duration, Instant};
#[cfg(feature = "testing")]
use tests::Net;

/// begins every file, change it when anything about them or the network changes
const MAGIC: [u8; 8] = *b"rcfind01";
/// A thread stays that long when there is nothing to do.
const STAY: Duration = Duration::from_secs(20);
/// Decoding only key frames takes a fifth of the time, so it is done where these seconds or fewer lie between two. In a very long
/// file, of so many seconds, more of them do.
const KEYS: f64 = 1.1;
const LONG: f64 = 2.0 * 3600.0;
const LONG_KEYS: f64 = 5.0;
/// a photo takes about as long as so many seconds of film
const PHOTO: f64 = 2.0;

/// what was seen in a file
struct Film {
    m: Media,
    opened: bool,
    /// where it is kept, by the name and date the file had then
    cached: Option<PathBuf>,
    /// for writing, while it is looked through and when no other rustcut does that
    file: Option<File>,
    pieces: Arc<Vec<Piece>>,
    /// how many seconds are done
    upto: f64,
    done: bool,
    failed: Option<String>,
}

#[derive(Default)]
struct Shop {
    films: Option<HashMap<PathBuf, Film>>,
    /// what the open project has, in the order in which it is looked through
    wanted: Vec<PathBuf>,
    /// the computer is needed for something else
    rest: bool,
    running: bool,
    leaving: bool,
    /// the file with the model is not what it should be
    broken: bool,
    /// seconds of film that are done in a second
    pace: Option<f64>,
}
static SHOP: Mutex<Shop> =
    Mutex::new(Shop { films: None, wanted: vec![], rest: false, running: false, leaving: false, broken: false, pace: None });
/// whenever there is something new to do or to see
static NEWS: Condvar = Condvar::new();
/// stays once somebody has needed it, its matrices are in a file that is mapped
static NET: Mutex<Option<Arc<Net>>> = Mutex::new(None);

fn shop() -> MutexGuard<'static, Shop> {
    SHOP.lock().unwrap()
}

/// How far it is with the files of the open project.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct LookedThrough {
    pub files: usize,
    pub done: usize,
    /// names of those that could not be read
    pub failed: Vec<String>,
    /// 0 to 1
    pub part: f32,
    /// seconds until all are done, None while nobody knows
    pub left: Option<f64>,
    pub resting: bool,
    pub broken: bool,
    /// grows with everything that was seen, so that somebody can ask again
    pub looks: usize,
}

/// what somebody looks for
#[derive(Clone, PartialEq, Debug)]
pub enum Sought {
    Words(String),
    /// something like this picture of a file, in seconds
    Like(Box<Media>, f64),
}

/// A part of a file that shows one thing, in its seconds. `at` is the best picture of it.
#[derive(Clone, PartialEq, Debug)]
pub struct Moment {
    pub path: PathBuf,
    pub from: f64,
    pub to: f64,
    pub at: f64,
}

impl Film {
    fn new(m: &Media) -> Film {
        Film { m: m.clone(), opened: false, cached: None, file: None, pieces: Arc::default(), upto: 0.0, done: false, failed: None }
    }

    /// Name of its file in the cache. Not by its folder: who moves or renames a folder does not wait an hour again.
    fn name(m: &Media) -> std::io::Result<PathBuf> {
        let meta = std::fs::metadata(&m.path)?;
        let mut h = std::hash::DefaultHasher::new();
        (MAGIC, m.path.file_name(), meta.len(), meta.modified().ok(), format!("{:?}", m.treat), m.still).hash(&mut h);
        Ok(cache_dir().join(format!("{:016x}.find", h.finish())))
    }

    /// Take what is there from an earlier time.
    fn open(&mut self) {
        self.opened = true;
        match Film::name(&self.m) {
            Ok(path) => {
                self.take(&std::fs::read(&path).unwrap_or_default());
                // the cache drops what nobody has used for a year
                let _ = File::options().write(true).open(&path).and_then(|f| f.set_modified(std::time::SystemTime::now()));
                self.cached = Some(path);
            }
            Err(e) => self.failed = Some(crate::model::plain(&e)),
        }
    }
    /// what a file of the cache has, and how many bytes of it are good
    fn take(&mut self, all: &[u8]) -> usize {
        const SIZE: usize = size_of::<Piece>();
        (self.pieces, self.upto, self.done) = Default::default();
        let Some(rest) = all.strip_prefix(&MAGIC) else { return 0 };
        let mut pieces: Vec<Piece> = rest.chunks_exact(SIZE).map(bytemuck::pod_read_unaligned).take_while(Piece::is_good).collect();
        let good = MAGIC.len() + pieces.len() * SIZE;
        self.done = pieces.pop_if(|p| p.is_end()).is_some();
        self.upto = pieces.last().map_or(0.0, |p| p.to as f64);
        self.pieces = Arc::new(pieces);
        good
    }

    /// From now on what is seen is written down. Not when another window does it already, this one only remembers then. Held only
    /// while somebody looks: a project can have more photos than a program may have files open.
    fn hold(&mut self) {
        let Some(path) = &self.cached else { return };
        // not for appending, Windows lets nobody shorten a file then
        let Ok(mut file) = File::options().read(true).write(true).create(true).truncate(false).open(path) else { return };
        let mut all = vec![];
        if file.try_lock().is_err() || file.read_to_end(&mut all).is_err() {
            return;
        }
        // rustcut may have ended while it wrote the last one
        let begin = match self.take(&all) {
            0 => file.set_len(0).and_then(|_| file.rewind()).and_then(|_| file.write_all(&MAGIC)),
            good => file.set_len(good as u64),
        };
        if begin.and_then(|_| file.seek(SeekFrom::End(0))).is_ok() {
            self.file = Some(file);
        }
    }

    fn put(&mut self, new: &[Piece]) {
        // on a full disk it is only looked through again the next time
        if self.file.as_mut().is_some_and(|f| f.write_all(bytemuck::cast_slice(new)).is_err()) {
            self.file = None;
        }
        self.done = new.last().is_some_and(Piece::is_end);
        Arc::make_mut(&mut self.pieces).extend(new.iter().filter(|p| !p.is_end()));
    }

    /// seconds of work, a photo counts too
    fn long(&self) -> f64 {
        if self.m.still { PHOTO } else { self.m.dur.max(PHOTO) }
    }
}

/// Is there something to see in it?
pub fn footage_fits(m: &Media) -> bool {
    m.video && !m.is_line() && !m.is_lottie()
}

impl Shop {
    fn film(&self, path: &Path) -> Option<&Film> {
        self.films.as_ref()?.get(path)
    }
    fn change(&mut self, path: &Path) -> Option<&mut Film> {
        self.films.as_mut()?.get_mut(path)
    }
    fn of_project(&self) -> impl Iterator<Item = &Film> {
        self.wanted.iter().filter_map(|p| self.film(p))
    }
    fn closed(&self) -> Option<PathBuf> {
        self.of_project().find(|f| !f.opened).map(|f| f.m.path.clone())
    }
    /// What to look through now: a film, or as many photos as there are threads.
    fn next(&self) -> Vec<PathBuf> {
        if self.rest || self.leaving || self.broken || !here() {
            return vec![];
        }
        let mut left = self.of_project().filter(|f| f.opened && !f.done && f.failed.is_none()).peekable();
        let many = if left.peek().is_some_and(|f| f.m.still) { threads() } else { 1 };
        left.take_while(|f| f.m.still || many == 1).take(many).map(|f| f.m.path.clone()).collect()
    }
    /// Have somebody look when there is something to look at.
    fn begin(&mut self) {
        if self.running {
            NEWS.notify_all();
        } else if self.closed().is_some() || !self.next().is_empty() {
            self.running = true;
            std::thread::spawn(|| {
                let r = std::panic::catch_unwind(work);
                let mut s = shop();
                s.running = false;
                s.broken |= r.is_err();
                NEWS.notify_all();
            });
        }
    }
}

fn here() -> bool {
    cfg!(feature = "testing") || FOOTAGE.path().is_some()
}
/// Is what it takes on this computer?
pub fn footage_ready() -> bool {
    here() && !shop().broken
}

/// The files that shall be looked through, once for each picture of the window, none when nobody has asked for it. With `rest` the
/// computer has something better to do.
pub fn footage_wanted(all: &[&Media], rest: bool) {
    let mut s = shop();
    let mut seen = HashSet::new();
    let mut files: Vec<&Media> = all.iter().copied().filter(|m| footage_fits(m) && seen.insert(&m.path)).collect();
    // a question finds the most when many short ones are done
    files.sort_by(|a, b| (!a.still, a.dur).partial_cmp(&(!b.still, b.dur)).unwrap_or(std::cmp::Ordering::Equal));
    let same = s.rest == rest && s.wanted.iter().eq(files.iter().map(|m| &m.path)) && files.iter().all(|m| s.film(&m.path).is_some());
    if same {
        return if !s.running {
            s.begin()
        };
    }
    let films = s.films.get_or_insert_default();
    for m in &files {
        films.entry(m.path.clone()).or_insert_with(|| Film::new(m));
    }
    films.retain(|p, _| files.iter().any(|m| m.path == *p));
    (s.wanted, s.rest) = (files.iter().map(|m| m.path.clone()).collect(), rest);
    s.begin();
}

pub fn footage_going() -> LookedThrough {
    let s = shop();
    let mut g = LookedThrough { resting: s.rest, broken: s.broken, ..Default::default() };
    let (mut all, mut left) = (0.0, 0.0);
    for f in s.of_project() {
        g.files += 1;
        g.done += f.done as usize;
        g.looks += f.pieces.len();
        all += f.long();
        match &f.failed {
            Some(_) => g.failed.push(f.m.shown().into()),
            None if f.done => {}
            None => left += (f.long() - f.upto).max(0.0),
        }
    }
    g.part = (1.0 - left / f64::max(all, 1e-6)) as f32;
    g.left = if left > 0.0 { s.pace.map(|p| left / p) } else { Some(0.0) };
    g
}

/// this file was written over
pub(super) fn forget_footage(path: &Path) {
    shop().films.iter_mut().for_each(|f| _ = f.remove(path));
}
pub(super) fn forget_lost_footage() {
    shop().films.iter_mut().for_each(|f| f.retain(|_, f| f.failed.is_none()));
}

/// The model is about to be deleted. Windows does not do that while somebody has it open.
pub fn footage_let_go() {
    let mut s = shop();
    let (wanted, _) = (std::mem::take(&mut s.wanted), NET.lock().unwrap().take());
    NEWS.notify_all();
    let end = Instant::now() + Duration::from_secs(3);
    while s.running && Instant::now() < end {
        s = NEWS.wait_timeout(s, Duration::from_millis(100)).unwrap().0;
    }
    s.wanted = wanted;
}

/// rustcut is closed. When this is over no ffmpeg of ours runs any more.
pub fn footage_leave() {
    let mut s = shop();
    s.leaving = true;
    NEWS.notify_all();
    let end = Instant::now() + Duration::from_secs(3);
    while s.running && Instant::now() < end {
        s = NEWS.wait_timeout(s, Duration::from_millis(100)).unwrap().0;
    }
}

/// Half of what the system counts are the real cores, and somebody goes on editing meanwhile.
fn threads() -> usize {
    std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 12))
}

/// This thread only gets what others leave.
fn step_back() {
    #[cfg(target_os = "linux")]
    // SAFETY: numbers only. For Linux a thread is a process of its own here
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10);
    }
    #[cfg(target_os = "macos")]
    // SAFETY: numbers only
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0);
    }
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentThread() -> isize;
            fn SetThreadPriority(thread: isize, priority: i32) -> i32;
        }
        // SAFETY: what it gives stands for this thread and need not be closed
        unsafe { SetThreadPriority(GetCurrentThread(), -1) };
    }
}

/// None when the model is not here, or not what it should be.
fn network() -> Option<Arc<Net>> {
    let mut net = NET.lock().unwrap();
    if net.is_none() {
        *net = Some(Arc::new(load()?));
    }
    net.clone()
}
#[cfg(not(feature = "testing"))]
fn load() -> Option<Net> {
    let file = File::open(FOOTAGE.path().filter(|_| FOOTAGE.right())?).ok()?;
    // SAFETY: `fetch` gave it its name when it was whole, and nobody writes into it after that. Deleting it takes only the name.
    Net::new(unsafe { memmap2::Mmap::map(&file) }.ok()?)
}
#[cfg(feature = "testing")]
use tests::load;

fn work() {
    step_back();
    loop {
        let mut s = shop();
        let paths = loop {
            while let Some(path) = s.closed() {
                // the disk may be asleep, nobody should wait for that
                let Some(mut f) = s.film(&path).map(|f| Film::new(&f.m)) else { break };
                drop(s);
                f.open();
                s = shop();
                s.change(&path).into_iter().for_each(|old| *old = std::mem::replace(&mut f, Film::new(&old.m)));
                NEWS.notify_all();
            }
            let next = s.next();
            if !next.is_empty() {
                break next;
            }
            let (next, late) = NEWS.wait_timeout(s, STAY).unwrap();
            s = next;
            if s.leaving || late.timed_out() && s.closed().is_none() && s.next().is_empty() {
                return;
            }
        };
        drop(s);
        let Some(net) = network() else {
            // somebody has just deleted it, or it is not the right one
            let mut s = shop();
            s.broken = here();
            return;
        };
        std::thread::scope(|s| {
            for path in &paths {
                let net = &net;
                s.spawn(move || {
                    step_back();
                    if let Err(e) = look_through(net, path)
                        && let Some(f) = shop().change(path)
                    {
                        f.failed = Some(e);
                    }
                });
            }
        });
        NEWS.notify_all();
    }
}

fn spec(m: &Media, from: f64) -> Spec {
    Spec {
        path: m.path.clone(),
        src_in: from,
        speed: 1.0,
        fps: Fps { num: (1.0 / STEP) as u32, den: 1 },
        reverse: None,
        hold: m.still,
        still: m.still,
        w: SIDE as u32,
        h: SIDE as u32,
        alpha: false,
        hdr: m.hdr,
        matrix: m.matrix.clone(),
        vcodec: m.vcodec.clone(),
        treat: m.treat,
        dur: m.dur,
    }
}

/// The most seconds between two key frames at the beginning of a file, None when it does not say.
fn key_gap(m: &Media) -> Option<f64> {
    let mut c = tool("ffprobe");
    // stays English
    c.args([
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        "packet=pts_time,flags",
        "-of",
        "csv=p=0",
        "-read_intervals",
        "%+30",
    ]);
    let out = within(
        {
            c.arg(input(&m.path));
            c
        },
        Duration::from_secs(20),
    )
    .ok()?
    .stdout;
    let text = String::from_utf8_lossy(&out);
    let keys: Vec<f64> =
        text.lines().filter_map(|l| l.split_once(',')).filter(|l| l.1.contains('K')).filter_map(|l| l.0.parse().ok()).collect();
    (keys.len() > 3).then(|| keys.windows(2).map(|k| k[1] - k[0]).fold(0.0, f64::max))
}

enum Pass {
    Whole,
    /// ffmpeg was not happy, so many pictures came all the same
    Broken(usize),
    /// it is not wanted any more, or not now
    Left,
}

fn look_through(net: &Arc<Net>, path: &Path) -> Result<(), String> {
    let Some(m) = shop().film(path).map(|f| f.m.clone()) else { return Ok(()) };
    shop().change(path).into_iter().for_each(Film::hold);
    let r = passes(net, path, &m);
    shop().change(path).into_iter().for_each(|f| f.file = None);
    r
}
fn passes(net: &Arc<Net>, path: &Path, m: &Media) -> Result<(), String> {
    let gap = if m.still { None } else { key_gap(m) };
    let gap = gap.filter(|g| *g <= if m.dur > LONG { LONG_KEYS } else { KEYS });
    if shop().film(path).is_none_or(|f| f.done) {
        return Ok(()); // another window was quicker
    }
    // graphics cards refuse some files halfway, then the processor goes on
    for hwaccel in [true, false] {
        let Some(from) = shop().film(path).map(|f| f.upto) else { return Ok(()) };
        let spec = spec(m, from);
        if hwaccel && (m.still || hardware::usable(&spec, true) != Some(true)) {
            continue;
        }
        match pass(net, m, &spec, hwaccel, gap)? {
            Pass::Left => return Ok(()),
            Pass::Broken(_) if hwaccel => continue,
            // an error in the file does not take away what came before it
            Pass::Broken(0) if from == 0.0 => return Err(t!("it could not be read to the end").into()),
            _ => {}
        }
        if let Some(f) = shop().change(path) {
            f.put(&[Piece::END]);
        }
        return Ok(());
    }
    Ok(())
}

/// Stays as long as the computer has something better to do. False when this file is not wanted any more.
fn go_on(path: &Path) -> bool {
    let mut s = shop();
    while s.rest && !s.leaving && s.wanted.iter().any(|p| p == path) {
        s = NEWS.wait_timeout(s, STAY).unwrap().0;
    }
    !s.leaving && s.wanted.iter().any(|p| p == path) && s.film(path).is_some_and(|f| f.opened)
}

fn pass(net: &Arc<Net>, m: &Media, spec: &Spec, hwaccel: bool, gap: Option<f64>) -> Result<Pass, String> {
    let (n, mut c) = (if m.still { 1 } else { threads() }, ffmpeg());
    c.args(["-threads", &n.to_string()]);
    if gap.is_some() {
        c.args(["-skip_frame", "nokey"]);
    } else if ["h264", "hevc"].contains(&&*spec.vcodec) {
        // those no other picture needs, half of them in most films, and the one before is as good
        c.args(["-skip_frame", "noref"]);
    }
    let mut c = spec.filtered(c, 0, hwaccel, None, ",format=rgb24");
    c.args(["-f", "rawvideo", "pipe:1"]);
    let mut child = gentle(c).stdout(Stdio::piped()).spawn().map_err(|e| no_start("ffmpeg", e))?;
    dies_first(&child);
    let mut pipe = child.stdout.take().unwrap();
    let mut cutter = Cutter::new(spec.src_in, gap.unwrap_or(0.0));
    let (mut count, mut looks) = (0, vec![]);
    let mut since = (Instant::now(), spec.src_in);
    loop {
        let mut rgb = vec![0u8; SIDE * SIDE * 3];
        if pipe.read_exact(&mut rgb).is_err() {
            break;
        }
        count += 1;
        looks.extend(cutter.add(rgb));
        let begin = Instant::now();
        if !go_on(&m.path) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(Pass::Left);
        }
        // a rest says nothing about how quick it is
        since.0 += begin.elapsed();
        if looks.len() >= n * 2 || cutter.now() - since.1 > 60.0 {
            see(net, m, std::mem::take(&mut looks), n);
            let mut s = shop();
            let pace = (cutter.now() - since.1) / since.0.elapsed().as_secs_f64().max(1e-3);
            s.pace = Some(s.pace.map_or(pace, |p| p * 0.9 + pace * 0.1));
            since = (Instant::now(), cutter.now());
            drop(s);
            NEWS.notify_all();
        }
    }
    let good = child.wait().is_ok_and(|s| s.success());
    looks.extend(cutter.end(if m.still { f64::MAX } else { m.dur }));
    see(net, m, looks, n);
    Ok(if good && count > 0 { Pass::Whole } else { Pass::Broken(count) })
}

/// Look at these pictures, a few at a time, and write down what was seen.
fn see(net: &Arc<Net>, m: &Media, looks: Vec<Look>, threads: usize) {
    let left = Mutex::new(looks.iter().enumerate());
    let seen = Mutex::new(vec![None; looks.len()]);
    std::thread::scope(|s| {
        for _ in 0..threads.min(looks.len()) {
            s.spawn(|| {
                step_back();
                let crew = Crew::new(1);
                loop {
                    let next = left.lock().unwrap().next();
                    let Some((i, l)) = next else { return };
                    let piece = Piece::new((l.from, l.to, l.at), net.see(&crew, &l.rgb));
                    seen.lock().unwrap()[i] = Some(piece);
                }
            });
        }
    });
    let all: Vec<Piece> = std::mem::take(&mut *seen.lock().unwrap()).into_iter().flatten().collect();
    if let Some(f) = shop().change(&m.path)
        && let Some(last) = all.last()
    {
        f.put(&all);
        f.upto = last.to as f64;
    }
}

/// The moments that come closest to what somebody looks for, the best first. There are some whenever anything was looked at: what is
/// not there can not be told from what is. Takes a tenth of a second and the first time longer, so not in the thread of the window.
pub fn footage_find(what: &Sought) -> Result<Vec<Moment>, String> {
    let broken = || String::from(t!("The part of rustcut that finds footage does not work here"));
    let net = network().ok_or_else(broken)?;
    let crew = Crew::new(threads().min(8));
    let asked = match what {
        Sought::Words(w) => Piece::new((0.0, 0.0, 0.0), net.say(&crew, w)),
        Sought::Like(m, secs) => {
            let known = shop().film(&m.path).and_then(|f| f.pieces.iter().find(|p| covers(p, m, *secs)).copied());
            match known {
                Some(p) => p,
                None => Piece::new((0.0, 0.0, 0.0), net.see(&crew, &picture(m, *secs)?)),
            }
        }
    };
    let films: Vec<(PathBuf, Arc<Vec<Piece>>)> = shop().of_project().map(|f| (f.m.path.clone(), f.pieces.clone())).collect();
    let pieces: Vec<_> = films.iter().map(|f| f.1.clone()).collect();
    let found = closest(&pieces, &asked).into_iter().map(|f| Moment { path: films[f.film].0.clone(), from: f.from, to: f.to, at: f.at });
    // the picture itself is not "like this"
    let own = |f: &Moment| matches!(what, Sought::Like(m, s) if m.path == f.path && (m.still || (f.from..=f.to).contains(s)));
    Ok(found.filter(|f| !own(f)).collect())
}

fn covers(p: &Piece, m: &Media, secs: f64) -> bool {
    m.still || (p.from as f64..=p.to as f64).contains(&secs)
}

fn picture(m: &Media, secs: f64) -> Result<Vec<u8>, String> {
    let mut c = spec(m, secs).filtered(ffmpeg(), 0, false, None, ",format=rgb24");
    c.args(["-frames:v", "1", "-f", "rawvideo", "pipe:1"]);
    let out = within(c, Duration::from_secs(30)).map_err(|e| no_start("ffmpeg", e))?;
    Some(out.stdout).filter(|d| d.len() == SIDE * SIDE * 3).ok_or_else(|| tf!("{} could not be read", m.name))
}

/// all of the picture, `CARD` pixels along its longer side
fn card_spec(m: &Media, secs: f64) -> Spec {
    const CARD: f64 = 320.0;
    let k = CARD / m.w.max(m.h).max(1) as f64;
    let [w, h] = [m.w, m.h].map(|v| ((v as f64 * k / 2.0).round() as u32 * 2).max(2));
    Spec { fps: Fps { num: FOOTAGE_RATE, den: 1 }, w, h, alpha: true, ..spec(m, secs) }
}
/// The picture of a file at this second, for a card.
pub fn footage_picture(m: &Media, secs: f64) -> Option<Frame> {
    cards(card_spec(m, secs), 1).pop()
}
fn cards(s: Spec, many: usize) -> Vec<Frame> {
    let (w, h) = (s.w, s.h);
    let mut c = ffmpeg();
    c.args(["-threads", "2"]);
    let mut c = s.filtered(c, 0, false, None, ",format=rgba");
    c.args(["-frames:v", &many.to_string(), "-f", "rawvideo", "pipe:1"]);
    let Ok(out) = within(c, Duration::from_secs(20)) else { return vec![] };
    out.stdout.chunks_exact((w * h * 4) as usize).map(|f| Frame { w, h, rgba: true, data: f.to_vec() }).collect()
}

/// A moment as it moves, for the card under the mouse: small pictures, `FOOTAGE_RATE` a second and three seconds at most.
pub fn footage_reel(m: &Media, f: &Moment) -> Vec<Frame> {
    const MOST: f64 = 3.0;
    let from = (f.at - MOST / 2.0).min(f.to - MOST).max(f.from);
    cards(card_spec(m, from), ((f.to - from).clamp(0.1, MOST) * FOOTAGE_RATE as f64).ceil() as usize)
}
pub const FOOTAGE_RATE: u32 = 12;
