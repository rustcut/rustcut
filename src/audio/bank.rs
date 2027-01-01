use crate::audio::*;
use crate::lock::{Condvar, Mutex, caught};
use crate::model::*;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, MutexGuard};
use std::time::{Duration, Instant};

/// Which sound of a file, and what is done to it before anything plays it. The speed is not: the mixer does that.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Heard {
    pub(super) sound: u8,
    /// with all channels of the file, not put together for two speakers
    pub(super) wide: bool,
    /// `Clip::repairs_key`
    pub(super) repairs: u64,
}

impl Heard {
    /// the first sound track as it is
    pub fn plain() -> Heard {
        Heard { sound: 0, wide: false, repairs: 0 }
    }
    pub fn by(c: &Clip) -> Heard {
        Heard { sound: c.sound, wide: false, repairs: c.repairs_key() }
    }
    /// as the mixer needs it for this project
    pub fn mixed(p: &Project, m: &Media, c: &Clip) -> Heard {
        let many = m.sounds.get(c.sound as usize).is_some_and(|s| s.channels > 2);
        Heard { wide: many && c.side == Channel::Both && (p.speakers.wide() || !c.route.is_empty()), ..Heard::by(c) }
    }
}

type Key = (PathBuf, Heard);

struct Slot {
    /// counts up, a later one knows more
    n: usize,
    /// None while it is made
    got: Option<Result<Arc<Pcm>, String>>,
    job: Option<Job>,
    turn: Turn,
    /// last time each of HEARD and SEEN wanted it
    wanted: [Option<Instant>; 2],
    /// it is the mix of a timeline
    line: bool,
    told: bool,
}

type Job = Box<dyn FnOnce(&Seat) + Send>;

#[derive(Clone, Copy, PartialEq)]
enum Turn {
    /// neither: it is not ready to begin, waits for other sounds, or is done
    Off,
    Waits,
    Works,
}

/// So many sounds are made at a time. Each is an ffmpeg that reads a whole file.
fn seats() -> usize {
    std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(2, 8)
}

pub(super) struct Seat {
    pub bank: Bank,
    key: Key,
}

impl Seat {
    /// Others have this seat while `wait` waits for them. Without that two mixes could wait for sounds that never get one.
    pub fn aside<T>(&self, wait: impl FnOnce() -> T) -> T {
        drop(self.turn(Turn::Off));
        let r = wait();
        let slots = self.turn(Turn::Waits);
        let waits = |s: &mut HashMap<Key, Slot>| s.get(&self.key).is_some_and(|s| s.turn == Turn::Waits);
        drop(self.bank.0.1.wait_while(slots, waits).unwrap());
        r
    }
    fn turn(&self, to: Turn) -> MutexGuard<'_, HashMap<Key, Slot>> {
        let mut slots = self.bank.0.0.lock().unwrap();
        slots.get_mut(&self.key).into_iter().for_each(|s| s.turn = to);
        self.bank.hire(&mut slots);
        slots
    }
}

/// Decoded sounds by file and what was done to them, made in the background. A compound clip's sound is the mix of its timeline.
#[derive(Clone, Default)]
pub struct Bank(Arc<(Mutex<HashMap<Key, Slot>>, Condvar, Mutex<Vec<Alone>>)>, Own);

/// What every clone has for itself.
#[derive(Default)]
struct Own {
    /// it gave a mix of before its last change
    old: AtomicBool,
    /// Tracks that were asked for in this picture, by the open timeline and their place in it. Its clones know them too.
    picture: Option<Arc<Mutex<HashMap<(Id, usize), Answer>>>>,
    /// who waits here gives up when it says so
    stop: Arc<AtomicBool>,
    /// it is for an export, which says itself what it lacks
    export: bool,
}
impl Clone for Own {
    fn clone(&self) -> Own {
        Own { old: AtomicBool::default(), picture: self.picture.clone(), stop: self.stop.clone(), export: self.export }
    }
}

/// what a track sounds like with its effects, and whether that is how it was before its last change
type Answer = (Result<Option<Arc<Pcm>>, Wait>, bool);

/// a track as it was, and `Project::alone` for it: that is asked for in every picture
type Alone = (Track, Fps, Vec<(PathBuf, Vec<(i64, i64)>)>, Option<Arc<(Project, Media)>>);

/// places in `Slot::wanted`
const HEARD: usize = 0;
const SEEN: usize = 1;

impl Bank {
    /// None while it is being decoded or when it failed. Without repairs, for a clip ask `sound`.
    pub fn get(&self, p: &Project, m: &Media, how: Heard) -> Option<Arc<Pcm>> {
        self.want(p, m, Heard { repairs: 0, ..how }, &[], SEEN)
    }

    /// The sound a clip plays, with its repairs, at the speed of the file. With `wait` only a failed one is None.
    pub fn sound(&self, p: &Project, m: &Media, c: &Clip, wait: bool) -> Option<Arc<Pcm>> {
        if wait {
            return self.wait(p, m, Heard::by(c), &c.repairs, &self.1.stop).ok();
        }
        self.want(p, m, Heard::by(c), &c.repairs, SEEN)
    }

    /// The sound of a file as `how` says, `repairs` are those `how` was made with. `p` has the files of a timeline.
    pub(super) fn start(&self, p: &Project, m: &Media, how: Heard, repairs: &[Repair]) -> Option<Arc<Pcm>> {
        self.want(p, m, how, repairs, HEARD)
    }

    fn want(&self, p: &Project, m: &Media, how: Heard, repairs: &[Repair], why: usize) -> Option<Arc<Pcm>> {
        let key = (m.path.clone(), how);
        let mut slots = self.0.0.lock().unwrap();
        if let Some(s) = slots.get_mut(&key) {
            s.wanted[why] = Some(Instant::now());
            return s.got.as_ref()?.as_ref().ok().cloned();
        }
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let mut wanted = [None; 2];
        wanted[why] = Some(Instant::now());
        let line = m.is_line();
        slots.insert(key.clone(), Slot { n, got: None, job: None, turn: Turn::Off, wanted, line, told: false });
        drop(slots);
        let inside = p.inside(m);
        let channels = m.sounds.get(how.sound as usize).map_or(2, |s| s.channels);
        let channels = if how.wide || channels == 1 { channels } else { 2 };
        let repairs = repairs.to_vec();
        let job = move |seat: &Seat| {
            let (bank, key) = (&seat.bank, seat.key.clone());
            let made = caught(|| match &inside {
                Some(q) => mixed(seat, q, &key.0, how, channels, &repairs),
                None => decode(&key.0, how, channels, &repairs),
            });
            let r = made.unwrap_or_else(|| Err(t!("rustcut hit a bug with this file").into())).map(Arc::new);
            if let (true, Ok(pcm)) = (why == SEEN && inside.is_some(), &r) {
                // or what moves with it would stop until its spectrum is there
                pcm.bands(true);
            }
            let mut slots = bank.0.0.lock().unwrap();
            if r.is_ok() && inside.is_some() {
                // Nobody asks for what it sounded like before, unless something still plays or exports that.
                slots.retain(|k, s| {
                    let old = k.0.parent() == key.0.parent() && k.1 == key.1 && s.n < n;
                    let keep = !old || s.got.as_ref().is_none_or(|g| g.as_ref().is_ok_and(|p| Arc::strong_count(p) > 1));
                    if let (false, Some(Ok(pcm))) = (keep, &s.got) {
                        pcm.forget();
                    }
                    keep
                });
            }
            let got = Some(r);
            // not when its file was written over meanwhile, see `forget`
            if slots.get(&key).is_some_and(|s| s.n == n) {
                slots.insert(key, Slot { n, got, job: None, turn: Turn::Off, wanted: [None; 2], line, told: false });
            }
            bank.hire(&mut slots);
            bank.0.1.notify_all();
        };
        let mut slots = self.0.0.lock().unwrap();
        if let Some(s) = slots.get_mut(&key) {
            s.job = Some(Box::new(job));
            s.turn = Turn::Waits;
        }
        self.hire(&mut slots);
        None
    }

    /// Free seats go to what is heard or waited for, then to what is on screen, then to whoever asked first.
    fn hire(&self, slots: &mut HashMap<Key, Slot>) {
        while slots.values().filter(|s| s.turn == Turn::Works).count() < seats() {
            let late = |t: Option<Instant>| t.is_none_or(|t| t.elapsed() > Duration::from_secs(1));
            let next = slots.iter_mut().filter(|s| s.1.turn == Turn::Waits).min_by_key(|(_, s)| (s.wanted.map(late), s.n));
            let Some((key, s)) = next else { return };
            s.turn = Turn::Works;
            match s.job.take() {
                Some(job) => {
                    let seat = Seat { bank: self.clone(), key: key.clone() };
                    std::thread::spawn(move || job(&seat));
                }
                // it was here before and stands in `aside`
                None => self.0.1.notify_all(),
            }
        }
    }

    /// What a timeline sounded like before its last change, to be heard until the new mix is there.
    pub fn before(&self, m: &Media, how: Heard) -> Option<Arc<Pcm>> {
        let slots = self.0.0.lock().unwrap();
        let mine = slots.iter().filter(|(k, _)| m.is_line() && k.0.parent() == m.path.parent() && k.1 == how);
        mine.filter_map(|(_, s)| Some((s.n, s.got.as_ref()?.as_ref().ok()?))).max_by_key(|s| s.0).map(|s| s.1.clone())
    }

    /// the sound if it is there already, without starting to decode it
    pub fn peek(&self, m: &Media, how: Heard) -> Option<Arc<Pcm>> {
        self.0.0.lock().unwrap().get(&(m.path.clone(), how))?.got.as_ref()?.as_ref().ok().cloned()
    }

    /// Forget the sound of all other files, except what is being made or an export still holds. It stays in the disk cache.
    pub fn keep_only(&self, files: &BTreeSet<&Path>) {
        self.0.0.lock().unwrap().retain(|k, s| {
            let used = match &s.got {
                Some(got) => got.as_ref().is_ok_and(|p| Arc::strong_count(p) > 1),
                None => s.job.is_none(),
            };
            used || files.contains(k.0.as_path())
        });
    }

    /// Try again what did not work, or lacks a plugin. `lines`: also make the mixes of timelines anew, one of their files is back that was silent.
    pub fn forget_failures(&self, lines: bool) {
        let whole = |g: &Result<Arc<Pcm>, String>| g.as_ref().is_ok_and(|p| p.lacks.is_none());
        self.0.0.lock().unwrap().retain(|_, s| s.got.as_ref().is_none_or(|g| whole(g) && !(lines && s.line)));
    }

    /// This file was written over: forget how it sounded, and the mixes of timelines it can be in.
    pub fn forget(&self, path: &Path) {
        self.0.0.lock().unwrap().retain(|k, s| k.0 != path && !s.line);
        self.0.1.notify_all();
    }

    /// One of its own for an export, with all that is there: what is forgotten here stays there until its end.
    pub fn fork(&self) -> Bank {
        let slots = self.0.0.lock().unwrap();
        let ready = slots.iter().filter_map(|(k, s)| {
            let got = Some(Ok(s.got.as_ref()?.as_ref().ok().filter(|p| p.lacks.is_none())?.clone()));
            Some((k.clone(), Slot { n: s.n, got, job: None, turn: Turn::Off, wanted: [None; 2], line: s.line, told: false }))
        });
        Bank(Arc::new((Mutex::new(ready.collect()), Default::default(), Default::default())), Own::default())
    }

    /// Sounds that failed since the last time, by the path of their file, and why.
    pub fn news(&self) -> Vec<(PathBuf, String)> {
        let mut slots = self.0.0.lock().unwrap();
        let new = slots.iter_mut().filter(|(_, s)| !s.told).filter_map(|(k, s)| {
            let e = s.got.as_ref()?.as_ref().err()?.clone();
            s.told = true;
            Some((k.0.clone(), e))
        });
        new.collect()
    }

    /// Block until every sound the project uses is there.
    pub fn wait_all(&self, p: &Project, stop: &AtomicBool) -> Result<Vec<Arc<Pcm>>, String> {
        let mut all = vec![];
        let mut lines = vec![];
        for t in p.tracks.iter().filter(|t| p.hears(t)) {
            for c in t.clips.iter().filter(|c| p.sounds(c)) {
                let Some(m) = p.media_of(c).filter(|m| m.audio) else { continue };
                all.push(self.wait(p, m, Heard::mixed(p, m, c), &c.repairs, stop)?);
                // without the song its part is heard all the same
                all.extend(song_of_part(p, m, c).and_then(|(song, how, _)| self.wait(p, song, how, &[], stop).ok()));
                if m.is_line() && !lines.iter().any(|l: &&Media| l.id == m.id) {
                    lines.push(m);
                }
            }
        }
        let mut by: Vec<&Vec<Id>> = p.strips().map(|t| &t.duck.by).filter(|by| !by.is_empty()).collect();
        by.dedup();
        for (m, by) in lines.iter().flat_map(|m| by.iter().map(move |by| (m, by))) {
            if let Some((q, m)) = p.voices(m, by) {
                all.push(self.wait(&q, &m, Heard::plain(), &[], stop)?);
            }
        }
        Ok(all)
    }

    /// The same for an export: an error when a compound clip lacks a plugin.
    pub fn wait_whole(&self, p: &Project, stop: &AtomicBool) -> Result<Vec<Arc<Pcm>>, String> {
        let all = self.wait_all(p, stop)?;
        all.iter().find_map(|p| p.lacks.as_ref()).map_or(Ok(()), |why| Err(crate::plugins::without(why)))?;
        Ok(all)
    }
    pub(super) fn stop(&self) -> Arc<AtomicBool> {
        self.1.stop.clone()
    }
    pub(super) fn exports(&self) -> bool {
        self.1.export
    }

    pub(super) fn wait(&self, p: &Project, m: &Media, how: Heard, repairs: &[Repair], stop: &AtomicBool) -> Result<Arc<Pcm>, String> {
        let key = (m.path.clone(), how);
        while !stop.load(Ordering::Relaxed) {
            // again every time: an unheld one can be forgotten before we see it
            if let Some(pcm) = self.start(p, m, how, repairs) {
                return Ok(pcm);
            }
            let slots = self.0.0.lock().unwrap();
            match slots.get(&key).map(|s| &s.got) {
                Some(Some(Err(e))) => return Err(tf!("sound of {}: {e}", m.name)),
                Some(None) => _ = self.0.1.wait_timeout(slots, Duration::from_millis(200)).unwrap(),
                _ => {}
            }
        }
        Err("cancelled".into())
    }

    /// The same one, but nobody waits for a sound in it any more once `stop` says so.
    pub fn until(&self, stop: Arc<AtomicBool>) -> Bank {
        Bank(self.0.clone(), Own { stop, export: true, ..Own::default() })
    }

    /// From here to `picture_ends` the project stays as it is, so a track is compared once.
    pub fn picture_begins(&mut self) {
        self.1.picture = Some(Arc::default());
    }
    pub fn picture_ends(&mut self) {
        self.1.picture = None;
    }

    /// What track `i` sounds like with its effects, before its fader. None when it has none, or they can not be heard.
    pub(super) fn alone(&self, p: &Project, i: usize, wait: bool) -> Result<Option<Arc<Pcm>>, Wait> {
        let Some(known) = &self.1.picture else { return self.alone_now(p, &p.tracks[i], wait) };
        let had = known.lock().unwrap().get(&(p.open, i)).cloned();
        let (answer, old) = had.unwrap_or_else(|| {
            let before = self.was_old();
            let answer = (self.alone_now(p, &p.tracks[i], wait), self.was_old());
            self.1.old.store(before, Ordering::Relaxed);
            known.lock().unwrap().insert((p.open, i), answer.clone());
            answer
        });
        self.1.old.fetch_or(old, Ordering::Relaxed);
        answer
    }

    fn alone_now(&self, p: &Project, t: &Track, wait: bool) -> Result<Option<Arc<Pcm>>, Wait> {
        if t.effects.is_empty() && t.clips.iter().all(|c| c.sound_effects.is_empty()) {
            return Ok(None);
        }
        let file = |c: &Clip| p.media_of(c).map(|m| (m.path.clone(), m.hidden(c.sound, c.side)));
        let files: Vec<_> = t.clips.iter().filter_map(file).collect();
        let made = {
            let mut known = self.0.2.lock().unwrap();
            let same = |a: &Alone| a.1 == p.fps && a.2 == files && a.0 == *t;
            match known.iter().position(same) {
                Some(i) => known[i].3.clone(),
                None => {
                    known.retain(|a| a.0.id != t.id || t.id == 0);
                    let drop = known.len().saturating_sub(15);
                    known.drain(..drop);
                    known.push((t.clone(), p.fps, files, p.alone(t).map(Arc::new)));
                    known.last().unwrap().3.clone()
                }
            }
        };
        let Some(made) = made else { return Ok(None) };
        let ((q, m), how) = (&*made, Heard::plain());
        if wait {
            return Ok(self.wait(q, m, how, &[], &self.1.stop).ok());
        }
        // while a knob is turned one mix is made after the other, not all at once
        let busy =
            self.0.0.lock().unwrap().iter().any(|(k, s)| s.line && s.got.is_none() && k.0 != m.path && k.0.parent() == m.path.parent());
        let now = if busy { self.peek(m, how) } else { self.want(q, m, how, &[], SEEN) };
        if now.is_none() {
            self.1.old.store(true, Ordering::Relaxed);
        }
        match now.or_else(|| self.before(m, how)) {
            Some(pcm) => Ok(Some(pcm)),
            None if self.error(m, how).is_some() => Ok(None),
            None => Err(Wait),
        }
    }

    /// Did it answer with a sound of before the last change since somebody asked this? Then the right one is being made, or will be
    /// when somebody asks again.
    pub fn was_old(&self) -> bool {
        self.1.old.swap(false, Ordering::Relaxed)
    }

    pub fn error(&self, m: &Media, how: Heard) -> Option<String> {
        self.0.0.lock().unwrap().get(&(m.path.clone(), how))?.got.as_ref()?.as_ref().err().cloned()
    }
}

#[test]
fn a_few_at_a_time_and_what_is_heard_goes_first() {
    let mut s = crate::audio::tests::Studio::new("places");
    let all: Vec<_> = (0..seats() * 4).map(|_| s.media(10.0, |i| (i * 0.05).sin() * 0.2)).collect();
    let (p, bank) = (s.p.clone(), s.bank.clone());
    let media = |i: usize| p.media(all[i]).unwrap();
    let count = |turn: Turn| bank.0.0.lock().unwrap().values().filter(|s| s.turn == turn).count();
    (0..all.len()).for_each(|i| _ = bank.get(&p, media(i), Heard::plain()));
    let last = media(all.len() - 1);
    bank.start(&p, last, Heard::plain(), &[]);
    let begun = |m: &Media| bank.0.0.lock().unwrap()[&(m.path.clone(), Heard::plain())].turn != Turn::Waits;
    while !begun(last) {
        assert!(count(Turn::Works) <= seats());
        std::thread::sleep(Duration::from_micros(200));
    }
    let others = (0..all.len()).filter(|i| begun(media(*i))).count();
    assert!(others <= seats() * 3, "{others} of {} went before it", all.len());
    let q = p.clone();
    let (some, waits) = (q.media(all[all.len() - 2]).unwrap().clone(), bank.clone());
    let hand = std::thread::spawn(move || waits.wait(&q, &some, Heard::plain(), &[], &AtomicBool::new(false)).is_ok());
    bank.keep_only(&BTreeSet::new());
    assert!(hand.join().unwrap());
    assert!(bank.0.0.lock().unwrap().len() < all.len());
}
