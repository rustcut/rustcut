//! Finds a thing somebody has clicked on in every picture of a clip, in the background. From each picture with clicks it is followed
//! forwards to the next one that has some, and from the first one backwards too. What was found is a line around it, which stays in the
//! cache under the file and the clicks: clips can be cut, moved and used again, and nothing is looked at twice.
mod net;
#[cfg(feature = "testing")]
mod tests;

use crate::fetch::THINGS;
use crate::lock::{Condvar, Mutex};
use crate::media::*;
use crate::model::*;
use net::{Found, MASK, SIDE};
#[cfg(not(feature = "testing"))]
use net::{Net, Sight};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::hash::{Hash, Hasher};
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, MutexGuard};
use std::time::Duration;
#[cfg(feature = "testing")]
use tests::{Bright as Net, Sight};

/// begins every file, change it when anything about them changes
const MAGIC: [u8; 8] = *b"rcthing1";
/// A thread with the network stays that long, as somebody who clicks once clicks again.
const STAY: Duration = Duration::from_secs(20);
/// When it goes on after a pause it looks at so many pictures again, to remember.
const AGAIN: usize = 6;
/// stands for the length of a picture where there is none any more
const END: u32 = u32::MAX;

/// what follows from the clicks on one picture
struct Way {
    spec: Spec,
    /// the picture with the clicks
    from: usize,
    clicks: Vec<([f32; 2], bool)>,
    file: Option<File>,
    opened: bool,
    at: BTreeMap<usize, Arc<Rings>>,
    /// how many pictures the file has, known once somebody came to the end
    count: usize,
    failed: Option<String>,
}

/// These pictures are wanted of a way, with `back` those before the clicks first.
#[derive(Clone, PartialEq)]
struct Wish {
    way: u64,
    part: (usize, usize),
    back: bool,
}

/// Only look at the picture with the clicks, or go on from it, backwards or forwards.
#[derive(Clone, Copy, PartialEq)]
enum Task {
    Click,
    Go { back: bool },
}

#[derive(Default)]
struct Shop {
    ways: Option<HashMap<u64, Way>>,
    /// what somebody waits for goes first, then the open project
    waiting: Vec<Wish>,
    wishes: Vec<Wish>,
    stopped: Option<HashSet<PathBuf>>,
    running: bool,
    leaving: bool,
    /// the file with the model is not what it should be
    broken: bool,
}
static SHOP: Mutex<Shop> =
    Mutex::new(Shop { ways: None, waiting: vec![], wishes: vec![], stopped: None, running: false, leaving: false, broken: false });
/// whenever there is something new to do or to see
static NEWS: Condvar = Condvar::new();

fn shop() -> MutexGuard<'static, Shop> {
    SHOP.lock().unwrap()
}

/// A thing in a file: the clicks on it, the part of the file that is used in seconds, and which moment is at the playhead.
pub struct Wanted<'a> {
    pub media: &'a Media,
    pub clicks: Vec<Click>,
    pub part: (f64, f64),
    pub now: Option<f64>,
}

fn look_at(m: &Media) -> Spec {
    let side = SIDE as u32;
    let fps = if m.still { Fps { num: 1, den: 1 } } else { Fps::nearest(m.fps) };
    Spec {
        path: m.path.clone(),
        src_in: 0.0,
        speed: 1.0,
        fps,
        reverse: None,
        hold: m.still,
        still: m.still,
        w: side,
        h: side,
        alpha: true,
        hdr: m.hdr,
        matrix: m.matrix.clone(),
        vcodec: m.vcodec.clone(),
        treat: m.treat,
        dur: m.dur,
    }
}

/// The picture that is up at a moment. It counts one millisecond early, as in `Spec`.
fn index(spec: &Spec, secs: f64) -> usize {
    if spec.still { 0 } else { ((secs + 0.001) * spec.fps.f64()).max(0.0) as usize }
}

/// The clicks by their picture, with the pictures that go by them: from the first to the last one.
fn ways(spec: &Spec, clicks: &[Click]) -> Vec<(u64, usize, Vec<([f32; 2], bool)>, (usize, usize))> {
    let mut by: BTreeMap<usize, Vec<([f32; 2], bool)>> = BTreeMap::new();
    clicks.iter().for_each(|c| by.entry(index(spec, c.secs)).or_default().push((c.at, c.yes)));
    let starts: Vec<usize> = by.keys().copied().collect();
    let one = |(n, (from, clicks)): (usize, (usize, Vec<([f32; 2], bool)>))| {
        let mut h = std::hash::DefaultHasher::new();
        format!("{spec:?} {from} {clicks:?}").hash(&mut h);
        (h.finish(), from, clicks, (if n == 0 { 0 } else { from }, starts.get(n + 1).map_or(usize::MAX, |s| s - 1)))
    };
    by.into_iter().enumerate().map(one).collect()
}

impl Way {
    /// Take what is there from an earlier time. Another window that has it open writes, this one only remembers then.
    fn open(&mut self, key: u64) {
        self.opened = true;
        let mut h = std::hash::DefaultHasher::new();
        let meta = std::fs::metadata(&self.spec.path).ok();
        (key, meta.as_ref().map(|m| m.len()), meta.and_then(|m| m.modified().ok())).hash(&mut h);
        let path = cache_dir().join(format!("{:016x}.thing", h.finish()));
        // not for appending, Windows lets nobody shorten a file then
        let Ok(mut file) = File::options().read(true).write(true).create(true).truncate(false).open(path) else { return };
        let mut all = vec![];
        if file.read_to_end(&mut all).is_err() {
            return;
        }
        let _ = file.set_modified(std::time::SystemTime::now());
        let mut rest = all.strip_prefix(&MAGIC).unwrap_or(&[]);
        while let Some((head, data)) = rest.split_at_checked(8) {
            let [k, len] = [0, 4].map(|i| u32::from_le_bytes(head[i..i + 4].try_into().unwrap()) as usize);
            if len == END as usize {
                (self.count, rest) = (k, data);
                continue;
            }
            // rustcut was ended while it wrote the last one
            let Some((data, more)) = data.split_at_checked(len) else { break };
            let Some(rings) = unpacked(data) else { break };
            self.at.insert(k, rings.into());
            rest = more;
        }
        if file.try_lock().is_err() {
            return;
        }
        let good = all.len() - rest.len();
        let begin = match () {
            _ if good < MAGIC.len() => file.set_len(0).and_then(|_| file.rewind()).and_then(|_| file.write_all(&MAGIC)),
            _ if good < all.len() => file.set_len(good as u64),
            _ => Ok(()),
        };
        if begin.and_then(|_| file.seek(std::io::SeekFrom::End(0))).is_err() {
            return;
        }
        self.file = Some(file);
    }

    fn put(&mut self, k: usize, rings: Rings) {
        let data = packed(&rings);
        self.write(k, data.len() as u32, data);
        self.at.insert(k, rings.into());
    }
    fn write(&mut self, k: usize, len: u32, data: Vec<u8>) {
        let all = [(k as u32).to_le_bytes().to_vec(), len.to_le_bytes().to_vec(), data].concat();
        // on a full disk it is only looked for again the next time
        if self.file.as_mut().is_some_and(|f| f.write_all(&all).is_err()) {
            self.file = None;
        }
    }
    /// The file has no picture `k`, it is over before that.
    fn end(&mut self, k: usize) {
        self.count = k;
        self.write(k, END, vec![]);
    }

    fn part(&self, (from, to): (usize, usize)) -> (usize, usize) {
        let last = self.count.max(1) - 1;
        (from.min(last), to.min(last))
    }
    fn next(&self, w: &Wish) -> Option<Task> {
        if !self.at.contains_key(&self.from) {
            return Some(Task::Click);
        }
        let (low, high) = self.part(w.part);
        let missing = |back: bool| {
            let any = if back {
                (low..self.from).any(|k| !self.at.contains_key(&k))
            } else {
                (self.from..=high).any(|k| !self.at.contains_key(&k))
            };
            any.then_some(Task::Go { back })
        };
        missing(w.back).or(missing(!w.back))
    }
}

impl Shop {
    fn way(&mut self, key: u64, spec: &Spec, from: usize, clicks: &[([f32; 2], bool)]) -> &mut Way {
        self.ways.get_or_insert_default().entry(key).or_insert_with(|| Way {
            spec: spec.clone(),
            from,
            clicks: clicks.to_vec(),
            file: None,
            opened: false,
            at: BTreeMap::new(),
            count: if spec.still { 1 } else { usize::MAX },
            failed: None,
        })
    }
    /// what of each way these clicks need
    fn wish(&mut self, w: &Wanted) -> Vec<Wish> {
        let spec = look_at(w.media);
        let (low, high) = (index(&spec, w.part.0), index(&spec, w.part.1));
        let now = w.now.map(|n| index(&spec, n));
        let mut out = vec![];
        for (key, from, clicks, own) in ways(&spec, &w.clicks) {
            let part = (low.max(own.0), high.min(own.1));
            self.way(key, &spec, from, &clicks);
            if part.0 <= part.1 {
                let here = now.is_some_and(|n| (own.0..=own.1).contains(&n));
                out.push((!here, Wish { way: key, part, back: now.is_some_and(|n| n < from) }));
            }
        }
        out.sort_by_key(|w| w.0);
        out.into_iter().map(|w| w.1).collect()
    }
    fn next(&self) -> Option<(u64, Task)> {
        if self.leaving || self.broken || !here() {
            return None;
        }
        let all = self.waiting.iter().map(|w| (w, true)).chain(self.wishes.iter().map(|w| (w, false)));
        let mut open = all.filter_map(|(w, must)| {
            let way = self.ways.as_ref()?.get(&w.way).filter(|f| f.failed.is_none() && f.opened)?;
            let stopped = !must && self.stopped.as_ref().is_some_and(|s| s.contains(&way.spec.path));
            way.next(w).filter(|t| !stopped || *t == Task::Click).map(|t| (w.way, t))
        });
        // whoever clicks wants to see what it was, before anything is followed
        let first = open.next()?;
        Some(if first.1 == Task::Click { first } else { open.find(|o| o.1 == Task::Click).unwrap_or(first) })
    }
    fn closed(&self) -> Option<u64> {
        self.ways.iter().flatten().find(|w| !w.1.opened).map(|w| *w.0)
    }
    /// Have somebody look when there is something to look at.
    fn begin(&mut self) {
        if self.running {
            NEWS.notify_all();
        } else if self.closed().is_some() || self.next().is_some() {
            self.running = true;
            std::thread::spawn(|| {
                let r = std::panic::catch_unwind(work);
                let mut s = shop();
                s.running = false;
                // nobody may wait for something that never comes
                s.broken |= r.is_err();
                NEWS.notify_all();
            });
        }
    }
}

fn here() -> bool {
    cfg!(feature = "testing") || THINGS.path().is_some()
}
/// Is what it takes to find things on this computer?
pub fn things_ready() -> bool {
    here() && !shop().broken
}

/// The line around a thing `secs` into its file, None when nobody has looked there yet, and no ring when it is not in the picture.
pub fn thing_at(m: &Media, clicks: &[Click], secs: f64) -> Option<Arc<Rings>> {
    let spec = look_at(m);
    let k = index(&spec, secs);
    let mut s = shop();
    let (key, from, clicks, _) = ways(&spec, clicks).into_iter().find(|w| (w.3.0..=w.3.1).contains(&k))?;
    let way = s.way(key, &spec, from, &clicks);
    let k = k.min(way.count.max(1) - 1);
    way.at.get(&k).cloned()
}

/// What the open project needs, once for each picture of the window. What is no longer in here is not looked at any more.
pub fn things_wanted(all: &[Wanted]) {
    let mut s = shop();
    s.wishes = all.iter().flat_map(|w| s.wish(w)).collect();
    if !all.is_empty() {
        s.begin();
    }
}

pub fn thing_going(w: &Wanted) -> Going {
    let mut s = shop();
    let stopped = s.stopped.as_ref().is_some_and(|s| s.contains(&w.media.path));
    let mut g = Going { done: 0, all: 0, nobody: true, stopped, failed: None };
    g.failed = s.broken.then(|| t!("The part of rustcut that finds things does not work here").into());
    for wish in s.wish(w) {
        let way = &s.ways.as_ref().unwrap()[&wish.way];
        let (low, high) = way.part(wish.part);
        g.all += (high + 1).saturating_sub(low);
        let found = way.at.range(low..=high.max(low));
        g.done += found.clone().count();
        g.nobody &= found.clone().all(|r| r.1.is_empty());
        g.failed = g.failed.or(way.failed.clone());
    }
    g.nobody &= g.done == g.all;
    g
}

/// Stop following things in this file, or go on. An export that waits for it goes on in any case.
pub fn things_stop(m: &Media, stop: bool) {
    let mut s = shop();
    let all = s.stopped.get_or_insert_default();
    if stop {
        all.insert(m.path.clone())
    } else {
        all.remove(&m.path)
    };
    s.begin();
}

/// Stay until it is known what was found of a thing earlier.
pub fn things_open(w: &Wanted) {
    let mut s = shop();
    let all = s.wish(w);
    while all.iter().any(|w| s.ways.as_ref().is_some_and(|a| a.get(&w.way).is_some_and(|w| !w.opened))) {
        s.begin();
        s = NEWS.wait_timeout(s, Duration::from_millis(300)).unwrap().0;
    }
}

/// Stay until a thing was looked for in all of its part. `on` hears how many pictures are done and says whether to go on.
pub fn things_finish(w: &Wanted, on: impl Fn(usize) -> bool) {
    let mut s = shop();
    let wishes = s.wish(w);
    s.waiting.extend(wishes.iter().cloned());
    loop {
        s.begin();
        let of = |s: &Shop, w: &Wish| {
            s.ways.as_ref().is_some_and(|all| all.get(&w.way).is_some_and(|f| !f.opened || f.failed.is_none() && f.next(w).is_some()))
        };
        let open = wishes.iter().any(|w| of(&s, w));
        drop(s);
        let go = on(thing_going(w).done);
        s = shop();
        if !open || !go || s.broken || s.leaving || !here() && s.closed().is_none() {
            break;
        }
        s = NEWS.wait_timeout(s, Duration::from_millis(300)).unwrap().0;
    }
    for w in wishes {
        if let Some(i) = s.waiting.iter().position(|o| *o == w) {
            s.waiting.remove(i);
        }
    }
}

/// this file was written over
pub(super) fn forget_things(path: &Path) {
    shop().ways.iter_mut().for_each(|w| w.retain(|_, w| w.spec.path != path));
}
pub(super) fn forget_lost_things() {
    shop().ways.iter_mut().for_each(|w| w.retain(|_, w| w.failed.is_none()));
}

/// rustcut is closed. When this is over no ffmpeg of ours runs any more.
pub fn things_leave() {
    let mut s = shop();
    s.leaving = true;
    NEWS.notify_all();
    while s.running {
        let (next, late) = NEWS.wait_timeout(s, Duration::from_secs(3)).unwrap();
        s = next;
        if late.timed_out() {
            return;
        }
    }
}

/// the picture somebody clicked on last, it is asked again with the next click
type Last = Option<((PathBuf, usize), Sight)>;

fn work() {
    let (mut net, mut last) = (None, None);
    loop {
        let mut s = shop();
        let job = loop {
            while let Some(key) = s.closed() {
                s.ways.as_mut().and_then(|w| w.get_mut(&key)).into_iter().for_each(|w| w.open(key));
                NEWS.notify_all();
            }
            if let Some(job) = s.next() {
                break job;
            }
            let (next, late) = NEWS.wait_timeout(s, STAY).unwrap();
            s = next;
            if s.leaving || late.timed_out() && s.closed().is_none() && s.next().is_none() {
                return;
            }
        };
        drop(s);
        if net.is_none() {
            // somebody has just deleted it, the button to fetch it comes back
            let Some(file) = model() else { return };
            // Half of what the system counts are the real cores, and somebody goes on editing meanwhile
            let threads = std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 12));
            net = Net::new(&file, threads);
        }
        let Some(net) = &net else {
            shop().broken = true;
            return;
        };
        if let Err(e) = look(net, &mut last, job)
            && let Some(w) = shop().ways.as_mut().and_then(|w| w.get_mut(&job.0))
        {
            w.failed = Some(e);
        }
        NEWS.notify_all();
    }
}
#[cfg(not(feature = "testing"))]
fn model() -> Option<Vec<u8>> {
    THINGS.path().filter(|_| THINGS.right()).and_then(|p| std::fs::read(p).ok())
}
#[cfg(feature = "testing")]
use tests::model;

fn colours(f: &Frame) -> Vec<u8> {
    f.data.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect()
}

/// Do one task, or as much of it as is still what is wanted next.
fn look(net: &Net, last: &mut Last, (key, task): (u64, Task)) -> Result<(), String> {
    let put = |k: usize, f: &Found| {
        let mut s = shop();
        if let Some(w) = s.ways.as_mut().and_then(|w| w.get_mut(&key)).filter(|w| !w.at.contains_key(&k)) {
            w.put(k, if f.there > 0.0 { rings(&f.mask) } else { vec![] });
            NEWS.notify_all();
        }
    };
    let Some((spec, from, clicks)) = shop().ways.as_ref().and_then(|w| w.get(&key).map(|w| (w.spec.clone(), w.from, w.clicks.clone())))
    else {
        return Ok(());
    };
    let here = (spec.path.clone(), from);
    if last.as_ref().is_none_or(|l| l.0 != here) {
        let mut s = Stream::open(spec.clone(), from as i64, from as i64, 1, true, true, None);
        let (f, right) = s.get(from as i64, true, |_, _| {});
        let f = f.filter(|_| right).ok_or(t!("it could not be read to the end"))?;
        *last = Some((here, net.see(&colours(&f.1))));
    }
    let Some((_, sight)) = &last else { return Ok(()) };
    let found = net.click(sight, &clicks);
    put(from, &found);
    let Task::Go { back } = task else { return Ok(()) };

    let mut memory = net.remember(sight, &found);
    let known = |k: usize| shop().ways.as_ref().and_then(|w| w.get(&key)).is_some_and(|w| w.at.contains_key(&k));
    // the nth picture away from the clicks
    let place = |n: usize| if back { from - n } else { from + n };
    let first = (1..=if back { from } else { usize::MAX }).find(|n| !known(place(*n))).unwrap_or(1).saturating_sub(AGAIN).max(1);
    let (spec, begin) = if back { (Spec { reverse: Some(from as i64), ..spec }, first as i64 - 1) } else { (spec, place(first) as i64) };
    let mut stream = Stream::open(spec, begin, begin, 3, true, true, None);
    for (n, number) in (first..).zip(begin..) {
        if back && n > from {
            break;
        }
        let (f, right) = stream.get(number, true, |_, _| {});
        let Some((_, f)) = f.filter(|f| right && f.0 == number) else {
            if !right || back {
                return Err(t!("it could not be read to the end").into());
            }
            shop().ways.as_mut().and_then(|w| w.get_mut(&key)).into_iter().for_each(|w| w.end(place(n)));
            break;
        };
        put(place(n), &net.follow(&net.see(&colours(&f)), &mut memory));
        if shop().next() != Some((key, task)) {
            break;
        }
    }
    Ok(())
}

/// Lines where a mask goes through zero, clockwise around the thing. They reach over the edge of the picture where the thing does.
fn rings(mask: &[f32]) -> Rings {
    // one more place around it with the same value, and one where surely nothing is
    const N: usize = MASK + 4;
    let value = |x: usize, y: usize| {
        let edge = [x, y].iter().any(|v| *v == 0 || *v == N - 1);
        let at = |v: usize| v.clamp(2, MASK + 1) - 2;
        if edge { -100.0 } else { mask[at(y) * MASK + at(x)] }
    };
    // Each side of a square of four places has a number, and the line goes from side to side
    let mut to: HashMap<usize, usize> = HashMap::new();
    for (x, y) in (0..N - 1).flat_map(|y| (0..N - 1).map(move |x| (x, y))) {
        let inside = [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)].map(|(x, y)| value(x, y) > 0.0);
        if inside.iter().all(|i| *i == inside[0]) {
            continue;
        }
        let side = [(x, y, 0), (x + 1, y, 1), (x, y + 1, 0), (x, y, 1)].map(|(x, y, way)| (y * N + x) * 2 + way);
        for i in (0..4).filter(|i| inside[*i] && !inside[(i + 1) % 4]) {
            // back to where it came in
            let into = (1..4).map(|n| (i + 4 - n) % 4).find(|k| !inside[*k]).unwrap_or(i);
            to.insert(side[i], side[into]);
        }
    }
    let point = |side: usize| {
        let (x, y) = (side / 2 % N, side / 2 / N);
        let (a, b) = (value(x, y), if side % 2 == 0 { value(x + 1, y) } else { value(x, y + 1) });
        let k = a / (a - b);
        let (x, y) = if side % 2 == 0 { (x as f32 + k, y as f32) } else { (x as f32, y as f32 + k) };
        [x, y].map(|v| (v - 1.5) / MASK as f32 - 0.5)
    };
    let mut out: Vec<(f32, Vec<[f32; 2]>)> = vec![];
    while let Some(begin) = to.keys().min().copied() {
        let (mut ring, mut at) = (vec![], begin);
        while let Some(next) = to.remove(&at) {
            ring.push(point(at));
            at = next;
        }
        let ring = calm(ring);
        let area = ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f32>().abs() / 2.0;
        out.push((area, ring));
    }
    // specks and pinholes come and go from picture to picture
    let largest = out.iter().map(|r| r.0).fold(0.0, f32::max);
    out.retain(|r| r.0 >= (12.0 / (MASK * MASK) as f32).max(largest / 1000.0));
    out.into_iter().map(|r| r.1).collect()
}

/// Leaves out points that lie on the way between their neighbours.
fn calm(ring: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    let off = 0.03 / MASK as f32;
    let mut out: Vec<[f32; 2]> = vec![];
    for (i, &p) in ring.iter().enumerate() {
        let next = ring[(i + 1) % ring.len()];
        let flat = out.last().is_some_and(|a| {
            let (d, e) = ([next[0] - a[0], next[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
            let long = d[0].hypot(d[1]);
            long < 3.0 / MASK as f32 && (d[0] * e[1] - d[1] * e[0]).abs() <= off * long
        });
        if !flat {
            out.push(p);
        }
    }
    out
}

/// how many points each ring has, then those: a place is two numbers of 16 bits, a little further than the picture goes
fn packed(all: &Rings) -> Vec<u8> {
    let one = |v: &f32| (((v / 1.2 + 0.5).clamp(0.0, 1.0) * 65535.0).round() as u16).to_le_bytes();
    let ring = |r: &Vec<[f32; 2]>| [(r.len() as u32).to_le_bytes().to_vec(), r.iter().flatten().flat_map(one).collect()].concat();
    all.iter().flat_map(ring).collect()
}
fn unpacked(mut data: &[u8]) -> Option<Rings> {
    let mut out = vec![];
    while !data.is_empty() {
        let (n, rest) = data.split_at_checked(4)?;
        let (points, rest) = rest.split_at_checked(u32::from_le_bytes(n.try_into().unwrap()) as usize * 4)?;
        let one = |b: [u8; 2]| (u16::from_le_bytes(b) as f32 / 65535.0 - 0.5) * 1.2;
        out.push(points.as_chunks::<4>().0.iter().map(|b| [one([b[0], b[1]]), one([b[2], b[3]])]).collect());
        data = rest;
    }
    Some(out)
}
