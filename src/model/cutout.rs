//! Taking parts of the time out of all tracks that belong together, and bringing them back. What is taken out is not thrown
//! away: it goes into `Project::bin` as it was, track by track, and the clip beside the cut says which part of the bin is missing
//! there. So what comes back is what was there, on every track equally long, whatever happened to the clips around it since.
use super::timeline::Timeline;
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

/// Parts of the bin that are missing at a cut, from where and how long, in the order they were on the timeline.
type Missing = Vec<(i64, i64)>;

/// What a cut did to a clip that only made way for it: a picture or a caption over the talk. It is taken back with the cut.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Moved {
    /// what was cut out there, as a part of the bin
    pub cut: (i64, i64),
    /// where it began and where it begins since, counted from the cut
    pub start: (i64, i64),
    /// How long it was and how long it is since. The second is 0 when somebody has moved or trimmed it, then that counts.
    pub len: (i64, i64),
    /// the track it was on, when it had to go to another one
    #[serde(default, skip_serializing_if = "is_nobody")]
    pub home: Id,
    /// words a caption lost, their time counts from the cut
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<Word>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<Wrote>,
}
fn is_nobody(id: &Id) -> bool {
    *id == NOBODY
}

/// A caption before it lost words, to have its lines and signs again when nobody has changed the text that was left.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Wrote {
    was: String,
    left: String,
    said: Vec<Word>,
}

impl Moved {
    /// to other frames
    pub(super) fn scale(&mut self, f: &dyn Fn(i64) -> i64) {
        self.cut = (f(self.cut.0), f(self.cut.0 + self.cut.1) - f(self.cut.0));
        let own = self.len.1 != 0;
        [&mut self.start, &mut self.len].into_iter().for_each(|x| *x = (f(x.0), f(x.1)));
        self.len = (self.len.0.max(1), if own { self.len.1.max(1) } else { 0 });
        self.words.iter_mut().chain(self.text.iter_mut().flat_map(|t| &mut t.said)).for_each(|w| (w.t, w.len) = (f(w.t), f(w.len)));
    }
    /// Something else has moved the clip or the cut, so both ends of the way are meant from here on.
    fn anchor(&mut self, start: i64, len: i64, cut: i64) {
        if self.len.1 != 0 {
            let (start, by) = (start - cut, start - cut - self.start.1);
            (self.start, self.len) = ((self.start.0 + by, start), (self.len.0 + len - self.len.1, len));
        }
    }
}

/// A frame when these parts of the time are shut, and whether it lies in one.
fn shut(parts: &[(i64, i64)], t: i64) -> (i64, bool) {
    let gone: i64 = parts.iter().map(|p| (t - p.0).clamp(0, p.1)).sum();
    (t - gone, parts.iter().any(|p| (p.0..p.0 + p.1).contains(&t)))
}
/// these parts without what lies from `x` on
fn opened(parts: &[(i64, i64)], (x, len): (i64, i64)) -> Vec<(i64, i64)> {
    let halves = parts.iter().flat_map(|&(a, n)| [(a, (a + n).min(x)), (a.max(x + len), a + n)]);
    halves.filter(|h| h.0 < h.1).map(|h| (h.0, h.1 - h.0)).collect()
}

/// a cut at which something comes back
pub(super) struct Return {
    /// the clip that knows what is missing, and whether that is after it
    pub clip: Id,
    pub after: bool,
    /// which frames of all that is missing there, in order and apart from each other
    pub parts: Vec<Range<i64>>,
}

/// how much is missing there
pub(super) fn long(m: &[(i64, i64)]) -> i64 {
    m.iter().map(|x| x.1).sum()
}

/// the frames `r` of what is missing, as parts of the bin
fn piece(m: &[(i64, i64)], r: Range<i64>) -> Missing {
    let mut at = 0;
    let part = m.iter().filter_map(|&(from, len)| {
        let (a, b) = (r.start.max(at), r.end.min(at + len));
        at += len;
        (a < b).then(|| (from + a - (at - len), b - a))
    });
    part.collect()
}

fn add(to: &mut Missing, (from, len): (i64, i64)) {
    // a copy of a clip knows the same as the first one
    if len <= 0 || to.contains(&(from, len)) {
        return;
    }
    match to.last_mut().filter(|l| l.0 + l.1 == from) {
        Some(l) => l.1 += len,
        None => to.push((from, len)),
    }
}

/// The number of a clip in the bin that only says: this track was cut here too, and had nothing.
const NOBODY: Id = 0;
/// In the bin this stands in `cut_after` of a clip that went on behind the cut.
const GOES_ON: (i64, i64) = (0, 1);

/// How the clips on a track of the bin got there. A track of the project can have one of each, with its number.
#[derive(Clone, Copy, PartialEq)]
enum Lies {
    /// all of the track was cut
    Whole,
    /// only what is grouped with something on such a track
    Grouped,
    /// a picture or caption that lay in the cut completely
    Guest,
}
impl Lies {
    fn of(t: &Track) -> Lies {
        match (t.mute, t.hide) {
            (_, true) => Lies::Guest,
            (true, _) => Lies::Grouped,
            _ => Lies::Whole,
        }
    }
}
fn bin_track(bin: &mut Timeline, t: &Track, id: Id, lies: Lies) -> usize {
    bin.tracks.iter().position(|b| b.id == id && Lies::of(b) == lies).unwrap_or_else(|| {
        let new = Track::new(t.kind, t.name.clone());
        bin.tracks.push(Track { id, mute: lies == Lies::Grouped, hide: lies == Lies::Guest, ..new });
        bin.tracks.len() - 1
    })
}
/// what a track of the bin has in this part of it
fn between(t: &Track, (from, len): (i64, i64)) -> Vec<&Clip> {
    let first = t.clips.partition_point(|c| c.end() <= from);
    t.clips[first..].iter().take_while(|c| c.start < from + len).collect()
}
/// Say that a track of the bin was cut in all of this part, also where it has nothing.
fn fill(t: &mut Track, (from, len): (i64, i64)) {
    let spans: Vec<(i64, i64)> = between(t, (from, len)).iter().map(|c| (c.start, c.end())).chain([(from + len, from + len)]).collect();
    let mut at = from;
    for (a, b) in spans {
        if a > at {
            t.clips.push(Clip { off: true, ..Clip::new(NOBODY, Kind::Controller, at, a - at) });
        }
        at = at.max(b);
    }
    t.sort();
}
/// The same clip but for its number, its group and what is missing around it.
fn like(c: &Clip, of: &Clip) -> bool {
    let src_in = if (c.src_in - of.src_in).abs() < 1e-6 { of.src_in } else { c.src_in };
    let (id, kin, seed, camera, group, seam) = (of.id, of.kin, of.seed, of.camera, of.group, of.seam);
    let (cut_before, cut_after, moved) = (of.cut_before.clone(), of.cut_after.clone(), of.moved.clone());
    let anim_loop = of.anim_loop.clone();
    Clip { id, kin, seed, camera, group, seam, src_in, anim_loop, cut_before, cut_after, moved, ..c.clone() } == *of
}

/// parts of the time that go, in order
struct Cuts<'a> {
    ranges: &'a [(i64, i64)],
    /// how much has gone before each of them
    gone: Vec<i64>,
}
impl<'a> Cuts<'a> {
    fn new(ranges: &'a [(i64, i64)]) -> Cuts<'a> {
        let mut sum = 0;
        let before = |r: &(i64, i64)| {
            sum += r.1 - r.0;
            sum - (r.1 - r.0)
        };
        let gone = ranges.iter().map(before).collect();
        Cuts { ranges, gone }
    }
    fn all(&self) -> i64 {
        self.ranges.iter().map(|r| r.1 - r.0).sum()
    }
    /// where a frame is afterwards, and whether it is gone
    fn to(&self, t: i64) -> (i64, bool) {
        let Some(n) = self.ranges.partition_point(|r| r.0 <= t).checked_sub(1) else { return (t, false) };
        let (a, b) = self.ranges[n];
        if t < b { (a - self.gone[n], true) } else { (t - (b - a) - self.gone[n], false) }
    }
    /// the one that a frame lies in or at the edge of
    fn of(&self, t: i64) -> Option<usize> {
        let n = self.ranges.partition_point(|r| r.1 < t);
        (n < self.ranges.len() && self.ranges[n].0 <= t).then_some(n)
    }
}

/// How what is missing on one track fits to the clips beside the cut.
struct Edge {
    /// The frames that are not there. Somebody can have pulled the clip before or after the cut longer since.
    low: i64,
    high: i64,
    /// up to here it was one clip with the one before, and from here on with the one after, both counted from `low`
    left: i64,
    right: i64,
}
impl Edge {
    fn new(p: &Project, missing: &[(i64, i64)], there: &[Vec<&Clip>], before: Option<&Clip>, after: Option<&Clip>) -> Edge {
        let whole = long(missing);
        let mut e = Edge { low: 0, high: whole, left: 0, right: whole };
        // every piece with its place, and from which to which of its frames
        let (mut all, mut from): (Vec<(i64, &Clip, i64, i64)>, i64) = (vec![], 0);
        for (&(x, len), clips) in missing.iter().zip(there) {
            all.extend(clips.iter().map(|c| {
                let (a, z) = (c.start.max(x), c.end().min(x + len));
                (from + a - x, *c, a - c.start, z - c.start)
            }));
            from += len;
        }
        let torn = |x: &(i64, &Clip, i64, i64)| x.1.id != NOBODY && (x.2 > 0 || x.1.seam == Seam::Torn);
        let goes_on = |x: &(i64, &Clip, i64, i64)| x.1.id != NOBODY && (x.3 < x.1.len || x.1.cut_after == [GOES_ON]);
        let plain = |a: &Clip, b: &Clip| {
            a.kind == b.kind && (a.speed, a.reverse, &a.ramp) == (b.speed, b.reverse, &b.ramp) && !a.freeze && !b.freeze
        };
        for (i, x) in all.iter().enumerate() {
            let follows = i.checked_sub(1).is_none_or(|k| all[k].0 + all[k].3 - all[k].2 == x.0);
            if !torn(x) || !follows {
                break;
            }
            e.left = x.0 + x.3 - x.2;
        }
        for (i, x) in all.iter().enumerate().rev() {
            if i + 1 < all.len() && !torn(&all[i + 1]) || i + 1 == all.len() && !goes_on(x) {
                break;
            }
            e.right = x.0;
        }
        if let Some(x) = all.first().filter(|x| torn(x)) {
            let more =
                before.filter(|a| plain(a, x.1)).and_then(|a| Some(a.len as f64 - a.frame_at(x.1.moment(x.2 as f64, p.fps), p.fps)?));
            let more = more.map_or(0, |m| m.round() as i64);
            if more > 0 && before.is_some_and(|a| more <= a.len) {
                e.low = (x.0 + more).min(whole);
            }
        }
        if let Some(x) = all.last().filter(|x| goes_on(x)) {
            let more = after.filter(|b| plain(b, x.1)).and_then(|b| b.frame_at(x.1.moment(x.3 as f64, p.fps), p.fps));
            let more = more.map_or(0, |m| m.round() as i64);
            if more > 0 && after.is_some_and(|b| more <= b.len) {
                e.high = (x.0 + x.3 - x.2 - more).max(e.low);
            }
        }
        (e.left, e.right) = (e.left - e.low, e.right - e.low);
        e
    }
}

/// A part of a cut that comes back: where it is among all that is missing there, and in the bin.
struct Step {
    cut: (i64, i64),
    pos: i64,
    from: i64,
    len: i64,
    /// how much longer each track gets
    gain: Vec<(usize, i64)>,
}

impl Step {
    fn time(&self) -> i64 {
        self.gain.iter().map(|g| g.1).max().unwrap_or(0)
    }
}

/// A cut that is taken back, for the clips that made way for it.
struct Back {
    cut: (i64, i64),
    /// what is still shut of it, counted from its start
    shut: Vec<(i64, i64)>,
    /// where time comes in, and where the cut began. By the voices, then by the main track, which can have been locked for others
    at: (i64, i64),
    from: (i64, i64),
    /// how much longer these get
    long: (i64, i64),
}

#[derive(Clone, Copy, PartialEq)]
enum Sort {
    /// goes exactly where the clip goes that it is grouped with
    Grouped,
    Picture,
    Sound,
    Caption,
}

/// A clip that looks for its place.
struct Seat {
    c: Clip,
    kind: Sort,
    start: i64,
    len: i64,
    /// start and length before the step that is going on
    was: (i64, i64),
    /// it lay in a cut completely, and where in the bin it goes
    gone: Option<i64>,
    /// its track has no room: the number of the one it wants to go to, `NOBODY` for any
    away: Option<Id>,
    moved: Vec<Moved>,
}

/// The clips of a track that is not cut as a whole.
struct Lane {
    t: usize,
    /// they go along with the main track
    linked: bool,
    seats: Vec<Seat>,
}

/// What pictures did in a step, for the sounds that are grouped with them: how much shorter one with this group and end got, None
/// when it is gone.
type Less = HashMap<(Id, i64), Option<i64>>;

impl Lane {
    /// The time from `a` to `b` goes, and lies at `cut` in the bin. What is behind moves up. A picture over the cut keeps its
    /// length, one that begins in it begins at it, and nobody gets shorter than he has to: only when the next picture would find its
    /// place taken, by as much, and at the end like a trim. One that lies in the cut completely goes with it. Sounds are not cut,
    /// but those that belong to a picture stay as long as that.
    fn cut(&mut self, (a, b): (i64, i64), cut: (i64, i64), less: &mut Less, fps: Fps) {
        let (n, linked) = (b - a, self.linked);
        for s in &mut self.seats {
            s.was = (s.start, s.len);
            if s.gone.is_some() {
                continue;
            }
            let end = s.start + s.len;
            let inside = s.start >= a && s.start < b && end <= b;
            let key = s.c.group.map(|g| (g, end));
            match s.kind {
                Sort::Caption => s.lose((a, b), cut, fps),
                Sort::Grouped if inside => s.gone = Some(cut.0 + s.start - a),
                Sort::Grouped => s.start -= if s.start >= b { n } else { 0 },
                Sort::Picture if inside && linked => {
                    s.gone = Some(cut.0 + s.start - a);
                    key.into_iter().for_each(|k| _ = less.insert(k, None));
                }
                Sort::Sound if inside && linked && key.is_some_and(|k| less.get(&k) == Some(&None)) => s.gone = Some(cut.0 + s.start - a),
                _ if linked => s.start = if s.start >= b { s.start - n } else { s.start.min(a) },
                _ => {}
            }
        }
        // the order on a track stays, so the next one says how much room there is
        let mut next = i64::MAX;
        for s in self.seats.iter_mut().rev().filter(|s| s.gone.is_none()) {
            let over = s.start + s.len - next;
            if s.kind == Sort::Picture && over > 0 {
                s.len = (s.len - over).max(1);
                s.c.group.into_iter().for_each(|g| _ = less.insert((g, s.was.0 + s.was.1), Some(over)));
            }
            next = s.start;
        }
    }

    /// Sounds follow what their pictures did, nobody lies over another, and what does not go back by itself is written down.
    fn settle(&mut self, (a, b): (i64, i64), cut: (i64, i64), less: &Less) {
        let mut free = 0;
        for s in self.seats.iter_mut().filter(|s| s.gone.is_none() && s.kind != Sort::Caption) {
            let with = s.c.group.and_then(|g| less.get(&(g, s.was.0 + s.was.1))).copied().flatten().unwrap_or(0);
            if s.kind == Sort::Sound && with > 0 {
                s.len = (s.len - with).max(1);
            }
            let stood = s.away.is_none();
            if s.start < free && stood {
                match s.kind {
                    Sort::Grouped => s.away = Some(NOBODY),
                    _ => s.start = free,
                }
            }
            if s.away.is_none() {
                free = s.start + s.len;
            }
            let goes = s.kind == Sort::Grouped || self.linked;
            let back = if goes && s.start >= a { s.start + b - a } else { s.start };
            if (back, s.len) != s.was || stood && s.away.is_some() {
                let (start, len) = ((s.was.0 - a, s.start - a), (s.was.1, s.len));
                s.moved.push(Moved { cut, start, len, home: NOBODY, words: vec![], text: None });
            }
        }
    }

    /// The way back for those who made way.
    fn back(&mut self, step: &Back, partner: &dyn Fn(Option<Id>) -> i64, fps: Fps) {
        let mut said = HashSet::new();
        for s in &mut self.seats {
            let i = s.moved.iter().position(|m| m.cut == step.cut);
            let from = if s.kind == Sort::Picture || s.kind == Sort::Sound { step.from.1 } else { step.from.0 };
            i.into_iter().for_each(|i| s.moved[i].anchor(s.start, s.len, from));
            let own = i.map(|i| &s.moved[i]).filter(|m| m.len.1 != 0);
            s.was = (s.start, s.len);
            match s.kind {
                Sort::Caption => s.say(step, i, &mut said, fps),
                Sort::Grouped => {
                    s.away = own.map(|m| m.home).filter(|h| *h != NOBODY && step.shut.is_empty()).or(s.away);
                    s.start += if s.start >= step.at.0 { partner(s.c.group) } else { 0 };
                }
                _ if !self.linked => {}
                _ => match own {
                    Some(m) => {
                        s.start = step.from.1 + shut(&step.shut, m.start.0).0;
                        s.len = if step.shut.is_empty() { m.len.0 } else { m.len.0.min(s.len + step.long.1) };
                    }
                    None => s.start += if s.start >= step.at.1 { step.long.1 } else { 0 },
                },
            }
        }
        self.no_overlaps(step.cut);
        for s in &mut self.seats {
            let from = if s.kind == Sort::Picture || s.kind == Sort::Sound { step.from.1 } else { step.from.0 };
            s.moved.retain_mut(|m| {
                if m.cut == step.cut && m.len.1 != 0 {
                    (m.start.1, m.len.1) = (s.start - from, s.len);
                }
                m.cut != step.cut || !step.shut.is_empty()
            });
        }
    }

    fn no_overlaps(&mut self, cut: (i64, i64)) {
        self.seats.sort_by_key(|s| s.start);
        let mut free = 0;
        for i in 0..self.seats.len() {
            let next = self.seats[i + 1..].iter().find(|n| n.away.is_none()).map(|n| n.start);
            let s = &mut self.seats[i];
            if s.away.is_none() && s.start < free {
                match s.kind {
                    Sort::Grouped => s.away = Some(NOBODY),
                    _ => s.start = free,
                }
            }
            if s.away.is_some() {
                continue;
            }
            // what somebody has put there since stays as it is, only what gets longer again is kept short
            let longer = s.moved.iter().any(|m| m.cut == cut && m.len.1 != 0);
            if let Some(x) = next.filter(|x| longer && *x > s.start && s.start + s.len > *x) {
                s.len = x - s.start;
            }
            free = s.start + s.len;
        }
    }

    /// One comes back that lay in the cut completely.
    fn come(&mut self, mut c: Clip, kind: Sort, step: &Back) {
        let mut moved = std::mem::take(&mut c.moved);
        moved.retain(|m| m.cut != step.cut || !step.shut.is_empty());
        let (start, len) = (c.start, c.len);
        // those that had to make way are kept shorter than they were, but not what somebody has put there since
        let made_way = |s: &Seat| s.start < start && s.moved.iter().any(|m| m.cut == step.cut && m.len.1 != 0);
        let over = |s: &&mut Seat| s.away.is_none() && s.start < start + len && s.start + s.len > start;
        let taken = self.seats.iter_mut().filter(over).any(|s| !made_way(s));
        if !taken {
            self.seats.iter_mut().filter(over).for_each(|s| s.len = start - s.start);
        } else if kind == Sort::Caption {
            return;
        }
        let away = taken.then_some(NOBODY);
        self.seats.push(Seat { c, kind, start, len, was: (start, len), gone: None, away, moved });
        self.seats.sort_by_key(|s| s.start);
    }
}

/// A caption that starts at a cut, or before or behind it, loses what was said while it was `shut`. None when nothing is left.
fn lose_words(c: &mut Clip, cut: (i64, i64), parts: &[(i64, i64)], fps: Fps) -> Option<Moved> {
    let old = c.clone();
    if !c.lose(&|t| shut(parts, t), fps) {
        *c = old;
        return None;
    }
    let text = |c: &Clip| c.words().unwrap_or("").to_string();
    let (was, left) = (text(&old), text(c));
    let gone = old.spoken().into_iter().filter(|w| was != left && shut(parts, old.start + w.t + w.len / 2).1);
    let words = gone.map(|w| Word { text: was[w.at].into(), t: old.start + w.t, len: w.len, sure: w.sure }).collect();
    let text = Some(Wrote { was, left, said: old.said.to_vec() });
    Some(Moved { cut, start: (old.start, c.start), len: (old.len, c.len), home: NOBODY, words, text })
}

/// A picture or a caption that lay in a cut completely, when it can be seen again. A caption comes with its first word.
fn guest(c: &Clip, captions: bool, step: &Back, fps: Fps) -> Option<Clip> {
    let mut c = c.clone();
    let own = c.moved.iter().position(|m| m.cut == step.cut).map(|i| c.moved.remove(i));
    let mark = c.start - step.cut.0;
    (c.start, c.len) = own.map_or((mark, c.len), |m| (m.start.0, m.len.0));
    if captions && !step.shut.is_empty() {
        let moved = lose_words(&mut c, step.cut, &step.shut, fps)?;
        c.moved.push(moved);
    } else if step.shut.iter().any(|p| p.0 < mark + c.len && p.0 + p.1 > mark) {
        return None;
    } else {
        c.start = shut(&step.shut, c.start).0;
    }
    c.start += if captions { step.from.0 } else { step.from.1 };
    Some(c)
}

impl Seat {
    /// A caption when time goes: its words in there go, and it with the last of them.
    fn lose(&mut self, (a, b): (i64, i64), cut: (i64, i64), fps: Fps) {
        let (start, len, n) = (self.start, self.len, b - a);
        if start >= b {
            self.start -= n;
        }
        if start >= b || start + len <= a {
            return;
        }
        self.c.start = start - a;
        match lose_words(&mut self.c, cut, &[(0, n)], fps) {
            Some(m) => {
                (self.start, self.len) = (a + self.c.start, self.c.len);
                self.moved.push(m);
            }
            None => {
                let (from, till) = (start.max(a), (start + len).min(b));
                self.gone = Some(cut.0 + from - a);
                let (start, len) = ((start - a, from - a), (len, till - from));
                self.moved.push(Moved { cut, start, len, home: NOBODY, words: vec![], text: None });
                (self.start, self.len) = (from, till - from);
            }
        }
    }

    /// And when time comes back. `said` has what other captions on this track have taken already.
    fn say(&mut self, step: &Back, rec: Option<usize>, said: &mut HashSet<(i64, String)>, fps: Fps) {
        let (at, n, was) = (step.at.0, step.long.0, self.start);
        let begins = |t: i64| if t >= at { t + n } else { t };
        let place = |t: i64| step.from.0 + shut(&step.shut, t).0;
        let end = self.start + self.len;
        let touches = self.start <= at && end >= at;
        let (mut start, mut till) = (begins(self.start), if end > at { end + n } else { end });
        let (mut words, mut wrote) = (vec![], None);
        if let Some(m) = rec.map(|i| &mut self.moved[i]) {
            if m.len.1 != 0 {
                (start, till) = (place(m.start.0), place(m.start.0 + m.len.0));
                wrote = m.text.take_if(|_| step.shut.is_empty());
            }
            if touches {
                let back = m.words.extract_if(.., |w| !shut(&step.shut, w.t + w.len / 2).1);
                let back = back.filter(|w| said.insert((w.t, w.text.clone())));
                words = back.map(|w| Word { t: place(w.t) - start, ..w }).collect();
            }
        }
        if (start, till) == (was, end) && words.is_empty() {
            return;
        }
        let c = &mut self.c;
        c.start = start;
        c.set_tail((till - start).max(1), fps);
        c.retime(|w| w.t = begins(was + w.t) - start);
        match wrote.filter(|t| c.words() == Some(&t.left)) {
            Some(t) => {
                c.said = t.said.into();
                c.write(t.was);
            }
            None => c.say_again(&words),
        }
        (self.start, self.len) = (start, c.len);
    }
}

impl Clip {
    fn cut_loose_ends(mut self) -> Clip {
        self.cut_after.clear();
        self
    }
    /// a copy of it is somewhere else, where nothing is missing
    pub(super) fn forget_cuts(&mut self) {
        (self.cut_before, self.cut_after, self.moved) = (vec![], vec![], vec![]);
    }
    /// `thrown`: how much is in the bin
    pub(super) fn tidy_cuts(&mut self, thrown: i64) {
        let fits = |x: (i64, i64)| (0..thrown).contains(&x.0) && (1..=thrown - x.0).contains(&x.1);
        // nothing can be missing twice, and a stranger could make billions of words out of a few
        let mut left = thrown;
        for m in [&mut self.cut_before, &mut self.cut_after] {
            m.retain(|x| {
                fits(*x) && {
                    left -= x.1;
                    left >= 0
                }
            });
        }
        let sane = |x: (i64, i64)| (-FAR..FAR).contains(&x.0) && (-FAR..FAR).contains(&x.1);
        self.moved.retain(|m| {
            let words = m.words.iter().chain(m.text.iter().flat_map(|t| &t.said));
            fits(m.cut)
                && sane(m.start)
                && sane(m.len)
                && m.len.0 > 0
                && words.into_iter().all(|w| sane((w.t, w.len)) && w.text.len() <= 400)
        });
        self.moved.truncate(2000);
    }

    /// Words come back into a caption, each where it was said. `words` count in its frames.
    fn say_again(&mut self, words: &[Word]) {
        for w in words {
            let mut text = self.words().unwrap_or("").to_string();
            let next = self.spoken().into_iter().find(|s| s.t > w.t).map(|s| s.at.start);
            match next {
                Some(at) => text.insert_str(at, &format!("{} ", w.text)),
                None => text = format!("{} {}", text.trim_end(), w.text).trim_start().into(),
            }
            let mut said = self.said.to_vec();
            said.insert(said.partition_point(|s| s.t <= w.t), w.clone());
            self.said = said.into();
            self.write(text);
        }
    }
}

/// Clips that are cut and moved together.
struct Belongs {
    /// everything on these tracks
    whole: BTreeSet<usize>,
    /// and what is grouped with something on them, wherever it is
    groups: HashSet<Id>,
}

impl Belongs {
    fn has(&self, t: usize, track: &Track, c: &Clip) -> bool {
        !track.lock && (self.whole.contains(&t) || c.group.is_some_and(|g| self.groups.contains(&g)))
    }
}

impl Project {
    fn belongs(&self) -> Belongs {
        let mut whole = self.voices_on();
        whole.extend(self.of_kind(TrackKind::Video).first());
        self.with_grouped(whole)
    }
    fn with_grouped(&self, mut whole: BTreeSet<usize>) -> Belongs {
        whole.retain(|&t| !self.tracks[t].lock);
        let groups = whole.iter().flat_map(|&t| &self.tracks[t].clips).filter_map(|c| c.group).collect();
        Belongs { whole, groups }
    }

    /// Cut everything that belongs together at these frames. The right halves of a group become a group of their own, but nothing
    /// loses the clip it goes along with. Gives for each new group the one it was.
    fn split_at(&mut self, at: &[i64], mut own: Belongs) -> HashMap<Id, Id> {
        // what the right halves are called, and what those groups were before any of these cuts
        let (mut groups, mut first) = (HashMap::new(), HashMap::new());
        let mut order: Vec<usize> = (0..self.tracks.len()).collect();
        order.sort_by_key(|t| !own.whole.contains(t));
        for t in order {
            for (n, &at) in at.iter().enumerate() {
                let Some(c) = self.tracks[t].at(at).map(|i| &self.tracks[t].clips[i]) else { continue };
                if c.start == at || !own.has(t, &self.tracks[t], c) {
                    continue;
                }
                let (id, group) = (c.id, c.group);
                if self.cut(id, at).is_none() {
                    continue;
                }
                let group = group.map(|now| {
                    let g: Id = first.get(&now).copied().unwrap_or(now);
                    if !own.whole.contains(&t) {
                        return now;
                    }
                    let new = *groups.entry((g, n)).or_insert_with(|| self.id());
                    first.insert(new, g);
                    own.groups.insert(new);
                    new
                });
                let i = self.tracks[t].at(at).expect("it was just cut there");
                let c = &mut self.tracks[t].clips[i];
                (c.group, c.seam) = (group, Seam::Torn);
            }
            // what lies elsewhere goes with the half that begins last before it
            let elsewhere = !own.whole.contains(&t) && !self.tracks[t].lock && !groups.is_empty();
            for c in self.tracks[t].clips.iter_mut().filter(|_| elsewhere) {
                let last = at.partition_point(|a| *a <= c.start);
                let with = c.group.and_then(|g| (0..last).rev().find_map(|n| groups.get(&(g, n))));
                c.group = with.copied().or(c.group);
            }
        }
        first
    }

    /// Take these parts of the time out of the voices and of all that belongs to them, and close the gaps. Pictures and titles over
    /// them make way, see `Lane::cut`, and captions lose the words that went. `ranges` as `in_order` gives them.
    pub fn cut_out(&mut self, ranges: &[(i64, i64)]) {
        if ranges.is_empty() {
            return;
        }
        let was = self.split_at(&ranges.iter().flat_map(|r| [r.0, r.1]).collect::<Vec<_>>(), self.belongs());
        let (own, voices, fps) = (self.belongs(), self.voices_on(), self.fps);
        let cuts = Cuts::new(ranges);
        let mut bin = self.open_bin();
        let base = bin.range.map_or(0, |r| r.1);
        let place = |n: usize, t: i64| base + cuts.gone[n] + t - ranges[n].0;
        let mut lanes = self.lanes_beside(&own);

        // what was missing already, by the cut it goes into, and which clip shall know of all of it
        let mut known: Vec<Vec<(i64, Missing)>> = vec![vec![]; ranges.len()];
        let mut keeper: Vec<Option<(usize, Id, bool)>> = vec![None; ranges.len()];
        for c in lanes.iter_mut().flat_map(|l| &mut l.seats).map(|s| &mut s.c) {
            for (at, missing) in [(c.start, &mut c.cut_before), (c.start + c.len, &mut c.cut_after)] {
                if let Some(n) = cuts.of(at).filter(|_| !missing.is_empty()) {
                    known[n].push((at, std::mem::take(missing)));
                }
            }
        }
        for &t in &own.whole {
            let id = self.track_id(t);
            let into = bin_track(&mut bin, &self.tracks[t], id, Lies::Whole);
            let clips = std::mem::take(&mut self.tracks[t].clips);
            let torn: HashSet<i64> = clips.iter().filter(|c| c.seam == Seam::Torn).map(|c| c.start).collect();
            let mut stay = Vec::with_capacity(clips.len());
            // the transition into a clip that lost its first words
            let mut turn: Option<(i64, Trans)> = None;
            for mut c in clips {
                let (start, end) = (c.start, c.end());
                for (at, missing) in [(start, &mut c.cut_before), (end, &mut c.cut_after)] {
                    if let Some(n) = cuts.of(at).filter(|_| !missing.is_empty()) {
                        known[n].push((at, std::mem::take(missing)));
                    }
                }
                let (now, out) = cuts.to(start);
                if out {
                    let n = cuts.of(start).expect("it lies in one");
                    turn = turn.take().or(c.trans.clone().map(|t| (now, t)));
                    c.start = place(n, start);
                    c.cut_after = if torn.contains(&end) { vec![GOES_ON] } else { vec![] };
                    bin.tracks[into].clips.push(c);
                    continue;
                }
                c.start = now;
                if let Some((_, t)) = turn.take().filter(|t| t.0 == now && c.seam == Seam::Torn) {
                    c.trans = Some(t);
                }
                // best the voice after the cut, then the one before it, then whatever there is
                let rank = if voices.contains(&t) && !self.tracks[t].mute { 0 } else { 2 };
                for (after, at) in [(false, start), (true, end)] {
                    let Some(n) = cuts.of(at).filter(|&n| at == if after { ranges[n].0 } else { ranges[n].1 }) else { continue };
                    if !after && c.seam == Seam::None {
                        c.seam = Seam::Soft;
                    }
                    let rank = rank + after as usize;
                    if keeper[n].is_none_or(|k| k.0 > rank) {
                        keeper[n] = Some((rank, c.id, after));
                    }
                }
                stay.push(c);
            }
            bin.tracks[into].sort();
            ranges.iter().enumerate().for_each(|(n, &(a, b))| fill(&mut bin.tracks[into], (place(n, a), b - a)));
            self.tracks[t].clips = stay;
        }

        let mut knows = HashMap::new();
        for (n, &(a, b)) in ranges.iter().enumerate() {
            bin.markers.push(Marker { t: place(n, a), len: b - a, ..Default::default() });
            let Some((_, id, after)) = keeper[n] else { continue };
            let (mut all, mut at) = (vec![], a);
            known[n].sort_by_key(|k| k.0);
            for (t, missing) in &known[n] {
                add(&mut all, (place(n, at), t - at));
                missing.iter().for_each(|m| add(&mut all, *m));
                at = *t;
            }
            add(&mut all, (place(n, at), b - at));
            knows.insert((id, after), all);
        }
        for c in own.whole.iter().flat_map(|t| self.tracks[*t].clips.iter().map(|c| c.id).collect::<Vec<_>>()).collect::<Vec<_>>() {
            for after in [false, true] {
                if let Some(m) = knows.remove(&(c, after)) {
                    let c = self.clip_mut(c).expect("it is there");
                    *if after { &mut c.cut_after } else { &mut c.cut_before } = m;
                }
            }
        }
        bin.range = Some((0, base + cuts.all()));

        for (n, &(a, b)) in ranges.iter().enumerate().rev() {
            let mut less = HashMap::new();
            lanes.iter_mut().for_each(|l| l.cut((a, b), (place(n, a), b - a), &mut less, fps));
            lanes.iter_mut().for_each(|l| l.settle((a, b), (place(n, a), b - a), &less));
        }
        for l in &mut lanes {
            let id = self.track_id_if(l.t, l.seats.iter().any(|s| s.gone.is_some() || s.away.is_some()));
            for s in l.seats.iter_mut().filter(|s| s.away.is_some()) {
                s.moved.last_mut().into_iter().for_each(|m| m.home = id);
            }
            for mut s in l.seats.extract_if(.., |s| s.gone.is_some()) {
                let into = bin_track(&mut bin, &self.tracks[l.t], id, if s.kind == Sort::Grouped { Lies::Grouped } else { Lies::Guest });
                (s.c.start, s.c.len, s.c.moved) = (s.gone.expect("it is"), s.len, s.moved);
                bin.tracks[into].clips.push(s.c);
            }
        }
        bin.tracks.iter_mut().for_each(Track::sort);
        self.bin = Some(Line(Arc::new(bin)));

        // The clip that something was grouped with can be gone. Then it goes with another half of that, or with what is there now, or
        // it would stay behind when more is cut.
        let left: BTreeSet<Id> = own.whole.iter().flat_map(|&t| &self.tracks[t].clips).filter_map(|c| c.group).collect();
        let root = |g: Id| was.get(&g).copied().unwrap_or(g);
        let lead = self.of_kind(TrackKind::Video).first().copied().filter(|t| own.whole.contains(t)).or(own.whole.first().copied());
        for s in lanes.iter_mut().flat_map(|l| &mut l.seats).filter(|s| s.kind == Sort::Grouped) {
            let Some(g) = s.c.group.filter(|g| !left.contains(g)) else { continue };
            s.c.group = left.iter().copied().find(|l| root(*l) == root(g)).or_else(|| {
                let clips = &mut self.tracks[lead?].clips;
                let i = clips.partition_point(|o| o.start <= s.start).saturating_sub(1);
                Some(*clips.get_mut(i)?.group.get_or_insert(g))
            });
        }
        self.sit_down(lanes);
        self.pack_main();
    }

    /// The clips on tracks that are not cut as a whole, taken off to find new places. Locked tracks stay.
    fn lanes_beside(&mut self, own: &Belongs) -> Vec<Lane> {
        self.know_hands();
        let linked = self.linked && self.of_kind(TrackKind::Video).first().is_some_and(|t| own.whole.contains(t));
        let mut out = vec![];
        for t in (0..self.tracks.len()).filter(|t| !own.whole.contains(t)) {
            let track = &mut self.tracks[t];
            if track.lock || track.clips.is_empty() {
                continue;
            }
            let clips = std::mem::take(&mut track.clips);
            let sort = |c: &Clip| match () {
                _ if own.has(t, track, c) => Sort::Grouped,
                _ if track.captions => Sort::Caption,
                _ if track.kind == TrackKind::Video => Sort::Picture,
                _ => Sort::Sound,
            };
            let seats = clips.into_iter().map(|mut c| {
                let (start, len, moved) = (c.start, c.len, std::mem::take(&mut c.moved));
                Seat { kind: sort(&c), start, len, was: (start, len), gone: None, away: None, moved, c }
            });
            out.push(Lane { t, linked, seats: seats.collect() });
        }
        // who shares a group with a picture has to go the same way
        out.sort_by_key(|l| self.tracks[l.t].kind != TrackKind::Video);
        out
    }

    /// Where every cut is that somebody still knows, by its part of the bin: the frame at which it began.
    fn cut_places(&self) -> HashMap<(i64, i64), i64> {
        let mut out: HashMap<(i64, i64), (i64, i64)> = HashMap::new();
        let Some(bin) = &self.bin else { return HashMap::new() };
        let still = self.still_missing(&[]);
        let marks = &bin.0.markers;
        let missing = self.tracks.iter().flat_map(|t| &t.clips);
        let missing = missing.flat_map(|c| [(c.start, &c.cut_before), (c.end(), &c.cut_after)]);
        for (at, &(x, len)) in missing.flat_map(|(at, all)| all.iter().map(move |m| (at, m))) {
            let first = marks.partition_point(|m| m.t + m.len <= x);
            for m in marks[first..].iter().take_while(|m| m.t < x + len) {
                let o = x.max(m.t);
                let known = still[still.partition_point(|s| s.0 + s.1 <= m.t)..].iter().take_while(|s| s.0 < o);
                let shut: i64 = known.map(|s| (s.0 + s.1).min(o) - s.0.max(m.t)).sum();
                let new = (o, at - (o - m.t - shut));
                out.entry((m.t, m.len)).and_modify(|p| *p = (*p).min(new)).or_insert(new);
            }
        }
        out.into_iter().map(|(cut, p)| (cut, p.1)).collect()
    }

    /// See which of the clips that made way for a cut were moved or trimmed since. Before anything else changes them.
    pub(super) fn know_hands(&mut self) {
        let places = self.cut_places();
        for c in self.tracks.iter_mut().flat_map(|t| &mut t.clips) {
            for m in &mut c.moved {
                if places.get(&m.cut) != Some(&(c.start - m.start.1)) || m.len.1 != c.len {
                    m.len.1 = 0;
                }
            }
        }
    }
    /// And after everything has its place.
    pub(super) fn anchor(&mut self) {
        let places = self.cut_places();
        for c in self.tracks.iter_mut().flat_map(|t| &mut t.clips) {
            let (start, len) = (c.start, c.len);
            let place = |m: &mut Moved| places.get(&m.cut).map(|at| m.anchor(start, len, *at));
            c.moved.iter_mut().for_each(|m| _ = place(m));
        }
    }

    /// Everybody goes to the place that was found for him.
    fn sit_down(&mut self, lanes: Vec<Lane>) {
        let fps = self.fps;
        let mut away = vec![];
        for l in lanes {
            for s in l.seats {
                let mut c = Clip { start: s.start, moved: s.moved, ..s.c };
                if c.len != s.len {
                    c.set_tail(s.len, fps);
                }
                match s.away {
                    Some(home) => away.push((l.t, home, c)),
                    None => self.tracks[l.t].clips.push(c),
                }
            }
        }
        for (t, home, c) in away {
            let home = self.tracks.iter().position(|t| home != NOBODY && t.id == home && !t.lock).unwrap_or(t);
            let track = &mut self.tracks[home];
            if track.free(c.start, c.end()) {
                track.clips.insert(track.clips.partition_point(|o| o.start < c.start), c);
            } else {
                self.place(self.tracks[t].kind, c);
            }
        }
        self.anchor();
    }

    /// Bring back what was cut out, on every track that was cut there as it was, and for the same time.
    pub(super) fn bring_in(&mut self, mut all: Vec<Return>) {
        let place = |p: &Project, r: &Return| p.clip(r.clip).map(|c| if r.after { c.end() } else { c.start });
        all.retain(|r| place(self, r).is_some() && r.parts.iter().any(|r| !r.is_empty()));
        all.sort_by_cached_key(|r| (place(self, r), !r.after));
        let Some(bin) = self.bin.clone().filter(|_| !all.is_empty()) else { return };
        let bin = &bin.0;
        let places: HashMap<Id, (usize, usize)> =
            self.tracks.iter().enumerate().flat_map(|(t, tr)| tr.clips.iter().enumerate().map(move |(i, c)| (c.id, (t, i)))).collect();
        let known = |r: &Return| {
            let c = &self.tracks[places[&r.clip].0].clips[places[&r.clip].1];
            if r.after { c.cut_after.clone() } else { c.cut_before.clone() }
        };
        let all: Vec<(Return, i64, Missing)> =
            all.into_iter().filter_map(|r| Some((place(self, &r)?, known(&r), r))).map(|(at, m, r)| (r, at, m)).collect();

        // only the tracks that were cut there make room
        let whole: Vec<(usize, &Track)> = bin
            .tracks
            .iter()
            .filter(|b| Lies::of(b) == Lies::Whole)
            .filter_map(|b| Some((self.tracks.iter().position(|t| t.id == b.id && t.kind == b.kind && !t.lock)?, b)))
            .collect();
        let whole: Vec<(usize, &Track)> =
            whole.into_iter().filter(|(_, b)| all.iter().any(|(_, _, m)| m.iter().any(|x| !between(b, *x).is_empty()))).collect();
        // they are all locked, or gone
        if whole.is_empty() {
            return;
        }
        let own = self.with_grouped(whole.iter().map(|w| w.0).collect());
        self.split_at(
            &all.iter().map(|x| x.1).collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>(),
            self.with_grouped(own.whole.clone()),
        );
        let own = Belongs { groups: self.with_grouped(own.whole.clone()).groups, ..own };
        let main = self.of_kind(TrackKind::Video).first().copied().filter(|t| own.whole.contains(t));
        let ends_at = main.filter(|_| self.magnetic).map_or(i64::MAX, |t| self.tracks[t].clips.last().map_or(0, |c| c.end()));
        let mut lanes = self.lanes_beside(&own);
        let mut shut: HashMap<(i64, i64), Vec<(i64, i64)>> = HashMap::new();
        let (known, mut came) = (self.still_missing(&lanes), HashSet::new());
        let mut used: HashSet<Id> =
            self.tracks.iter().flat_map(|t| &t.clips).chain(lanes.iter().flat_map(|l| &l.seats).map(|s| &s.c)).map(|c| c.id).collect();
        let mut fresh = HashSet::new();

        // Track by track: what comes back where, and how far everything behind it goes. `gains` has for each cut and part how much
        // longer each track gets.
        let mut gains: HashMap<(usize, usize, usize), Vec<(usize, i64)>> = HashMap::new();
        let mut firsts: HashMap<(usize, usize), (bool, Id)> = HashMap::new();
        let mut lasts: HashMap<usize, Id> = HashMap::new();
        let mut holes = vec![];
        let each = |j: usize, (r, at, missing): &(Return, i64, Missing)| {
            let wants = |(t, b): &(usize, &Track)| ((*t, j), *t == places[&r.clip].0 || self.wants(*t, b, missing, *at));
            whole.iter().map(wants).collect::<Vec<_>>()
        };
        let wants: HashMap<(usize, usize), bool> = all.iter().enumerate().flat_map(|(j, r)| each(j, r)).collect();
        for &(t, b) in &whole {
            let clips = std::mem::take(&mut self.tracks[t].clips);
            let (mut sums, mut more, mut new) = (vec![], 0, vec![]);
            for (j, (r, at, missing)) in all.iter().enumerate() {
                let i = clips.partition_point(|c| c.start < *at);
                let (before, after) =
                    (i.checked_sub(1).map(|i| &clips[i]).filter(|c| c.end() == *at), clips.get(i).filter(|c| c.start == *at));
                let there: Vec<Vec<&Clip>> = missing.iter().map(|m| between(b, *m)).collect();
                let wanted = wants[&(t, j)];
                let edge = Edge::new(self, missing, &there, before, after);
                for (k, part) in r.parts.iter().enumerate() {
                    let mut from = 0;
                    for (n, &(x, len)) in missing.iter().enumerate() {
                        let (a, z) = (part.start.max(from).max(edge.low), part.end.min(from + len).min(edge.high));
                        let shift = x - from;
                        from += len;
                        if a >= z || there[n].is_empty() {
                            continue;
                        }
                        let gain = gains.entry((j, k, n)).or_default();
                        gain.push((t, z - a));
                        for c in there[n].iter().filter(|c| c.start < z + shift && c.end() > a + shift) {
                            let refused = c.media().is_some_and(|m| self.refuses(m).is_some());
                            if c.id == NOBODY || !wanted || refused || Some(t) == main && *at > ends_at {
                                continue;
                            }
                            let mut c = self.part_of(c, a + shift, z + shift);
                            let from_start = c.start - shift - edge.low;
                            c = self.looking_like(c, before, after, from_start, &edge).cut_loose_ends();
                            c.start += at + more - (a + shift);
                            self.fresh_id(&mut c, &mut used);
                            fresh.insert(c.id);
                            let (first, home) = (c.start - more - at, t == places[&r.clip].0);
                            if first == 0 && a == part.start.max(edge.low) && firsts.get(&(j, k)).is_none_or(|f| !f.0 && home) {
                                firsts.insert((j, k), (home, c.id));
                            }
                            if home {
                                lasts.insert(j, c.id);
                            }
                            new.push(c);
                        }
                        if Some(t) == main && *at <= ends_at {
                            holes.push((at + more, at + more + z - a));
                        }
                        more += z - a;
                        sums.push((*at, more));
                    }
                }
            }
            let begins = |t: i64| t + sums.partition_point(|s| s.0 <= t).checked_sub(1).map_or(0, |i| sums[i].1);
            new.extend(clips.into_iter().map(|c| Clip { start: begins(c.start), ..c }));
            self.tracks[t].clips = new;
            self.tracks[t].sort();
        }
        if let Some(t) = main.filter(|_| self.magnetic) {
            self.fill_main(t, &holes);
        }

        // who knows what is still missing
        let index: HashMap<Id, (usize, usize)> =
            self.tracks.iter().enumerate().flat_map(|(t, tr)| tr.clips.iter().enumerate().map(move |(i, c)| (c.id, (t, i)))).collect();
        for (j, (r, _, missing)) in all.iter().enumerate() {
            let whole = long(missing);
            let mut set = |p: &mut Project, id: Id, after: bool, m: Missing, add: bool| {
                let c = match index.get(&id) {
                    Some(&(t, i)) => Some(&mut p.tracks[t].clips[i]),
                    None => lanes.iter_mut().flat_map(|l| &mut l.seats).map(|s| &mut s.c).find(|c| c.id == id),
                };
                let Some(c) = c else { return };
                let known = if after { &mut c.cut_after } else { &mut c.cut_before };
                *known = if !add {
                    m
                } else if after {
                    [&known[..], &m].concat()
                } else {
                    [&m[..], known].concat()
                };
                if !after && !known.is_empty() && c.seam == Seam::None {
                    c.seam = Seam::Soft;
                }
            };
            set(self, r.clip, r.after, vec![], false);
            let mut from = 0;
            for (k, part) in r.parts.iter().enumerate() {
                let left = piece(missing, from..part.start);
                from = part.end;
                if !left.is_empty() {
                    match firsts.get(&(j, k)) {
                        Some(f) => set(self, f.1, false, left, true),
                        None => set(self, r.clip, r.after, left, true),
                    }
                }
            }
            let left = piece(missing, from..whole);
            if !left.is_empty() {
                let last = lasts.get(&j).filter(|_| r.after);
                set(self, last.copied().unwrap_or(r.clip), r.after, left, last.is_some());
            }
        }

        // The others go back step by step: the later cut first where one was made around another.
        let mut moved = (0, 0);
        let with: HashMap<Id, usize> =
            own.whole.iter().flat_map(|&t| self.tracks[t].clips.iter().filter_map(move |c| Some((c.group?, t)))).collect();
        for (j, (r, at, missing)) in all.iter().enumerate() {
            let mut steps: Vec<Step> = vec![];
            let mut from = 0;
            for (n, &(x, len)) in missing.iter().enumerate() {
                for (k, part) in r.parts.iter().enumerate() {
                    let (a, z) = (part.start.max(from), part.end.min(from + len));
                    let mut a = a;
                    while a < z {
                        let y = x + a - from;
                        let cut = bin.markers[..bin.markers.partition_point(|m| m.t <= y)].last().map_or((y, z - a), |m| (m.t, m.len));
                        let end = z.min(a + (cut.0 + cut.1 - y).max(1));
                        let gain = gains.get(&(j, k, n)).map_or(&[][..], |g| g);
                        steps.push(Step {
                            cut,
                            pos: a,
                            from: y,
                            len: end - a,
                            gain: gain.iter().map(|g| (g.0, g.1.min(end - a))).collect(),
                        });
                        a = end;
                    }
                }
                from += len;
            }
            let mut order: Vec<(i64, i64)> = steps.iter().map(|s| s.cut).collect::<BTreeSet<_>>().into_iter().rev().collect();
            order.dedup();
            for cut in order {
                let mine: Vec<&Step> = steps.iter().filter(|s| s.cut == cut).collect();
                // the cuts made later are open again, so this one lies behind their first parts
                let before: i64 = steps.iter().filter(|s| s.cut.0 > cut.0 && s.pos < mine[0].pos).map(|s| s.len).sum();
                let left = shut.entry(cut).or_insert_with(|| {
                    let parts = known.iter().map(|m| (m.0.max(cut.0) - cut.0, (m.0 + m.1).min(cut.0 + cut.1) - cut.0));
                    parts.filter(|p| p.0 < p.1).map(|p| (p.0, p.1 - p.0)).collect()
                });
                let open = self::shut(left, mine[0].from - cut.0).0;
                mine.iter().for_each(|s| *left = opened(left, (s.from - cut.0, s.len)));
                let gain = |t: usize| mine.iter().flat_map(|s| &s.gain).filter(|g| g.0 == t).map(|g| g.1).sum::<i64>();
                let long = (mine.iter().map(|s| s.time()).sum::<i64>(), main.map_or(0, gain));
                let partner = |g: Option<Id>| g.and_then(|g| with.get(&g)).map_or(0, |t| gain(*t));
                let at = (at + moved.0 + before, at + moved.1 + before);
                let step = Back { cut, shut: left.clone(), at, from: (at.0 - open, at.1 - open), long };
                for l in &mut lanes {
                    let id = self.tracks[l.t].id;
                    let captions = self.tracks[l.t].captions;
                    let mut new = vec![];
                    for b in bin.tracks.iter().filter(|b| b.id == id && id != NOBODY) {
                        let may = |c: &&&Clip| c.media().is_none_or(|m| self.refuses(m).is_none());
                        match Lies::of(b) {
                            Lies::Whole => {}
                            Lies::Grouped => {
                                let mut from = at.0;
                                for s in &mine {
                                    for c in between(b, (s.from, s.len)).iter().filter(may) {
                                        let mut c = self.part_of(c, s.from, s.from + s.len).cut_loose_ends();
                                        c.start += from - s.from;
                                        new.push((c, Sort::Grouped));
                                    }
                                    from += s.len;
                                }
                            }
                            Lies::Guest => {
                                for c in between(b, cut).iter().filter(may) {
                                    if let Some(c) = guest(c, captions, &step, self.fps).filter(|_| came.insert((b.id, c.start, c.id))) {
                                        let sound = b.kind != TrackKind::Video;
                                        new.push((
                                            c,
                                            if captions {
                                                Sort::Caption
                                            } else if sound {
                                                Sort::Sound
                                            } else {
                                                Sort::Picture
                                            },
                                        ));
                                    }
                                }
                            }
                        }
                    }
                    l.back(&step, &partner, self.fps);
                    for (mut c, kind) in new {
                        self.fresh_id(&mut c, &mut used);
                        fresh.insert(c.id);
                        l.come(c, kind, &step);
                    }
                }
                moved = (moved.0 + long.0, moved.1 + long.1);
            }
        }
        self.sit_down(lanes);
        self.pack_main();
        let mut one = HashMap::new();
        for t in 0..self.tracks.len() {
            self.mend(t, &fresh, &mut one);
        }
        // the halves of a clip had a group each, so all that belonged to one of them belongs to the whole clip
        for c in self.tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|_| !one.is_empty()) {
            while let Some(g) = c.group.and_then(|g| one.get(&g)) {
                c.group = Some(*g);
            }
        }
        if let Some(bin) = self.bin.as_mut().filter(|_| !came.is_empty()) {
            let bin = Arc::make_mut(&mut bin.0);
            for t in bin.tracks.iter_mut().filter(|t| Lies::of(t) == Lies::Guest) {
                t.clips.retain(|c| !came.contains(&(t.id, c.start, c.id)));
            }
        }
        self.sweep_bin();
    }

    /// The main track has no gaps with the magnet on. Where something else than before was cut there, its picture stands still
    /// for as long as the others need, or it would run away from them.
    fn fill_main(&mut self, t: usize, parts: &[(i64, i64)]) {
        let mut holes = vec![];
        for &(a, b) in parts {
            let mut at = a;
            for c in self.tracks[t].clips.iter().filter(|c| c.end() > a) {
                if c.start > at {
                    holes.push((at, c.start.min(b)));
                }
                at = c.end();
                if at >= b {
                    break;
                }
            }
        }
        for (from, b) in holes {
            let clips = &self.tracks[t].clips;
            let next = clips.partition_point(|c| c.start < b);
            let like = next.checked_sub(1).unwrap_or(next);
            let mut c = clips[like].clone();
            let edge = if like == next { 0 } else { c.len - 1 };
            if c.media().is_some() {
                (c.src_in, c.freeze) = (c.source_at(edge as f64, self.fps).max(0.0), true);
                c.params.remove(&Param::Time);
                c.ramp = None;
            }
            (c.start, c.len, c.trans, c.fade_in, c.fade_out) = (from, b - from, None, 0, 0);
            (c.anim_in, c.anim_out) = (vec![], vec![]);
            c.forget_cuts();
            (c.kin, c.id) = (c.family(), self.id());
            self.tracks[t].clips.insert(next, c);
        }
    }

    /// What of a clip lies between two frames.
    fn part_of(&self, c: &Clip, from: i64, to: i64) -> Clip {
        if c.start >= from && c.end() <= to {
            return c.clone();
        }
        let mut p =
            Project { fps: self.fps, next_id: c.id + 1, tracks: vec![Track::new(TrackKind::Video, String::new())], ..Default::default() };
        p.tracks[0].clips.push(c.clone());
        p.cut(c.id, to);
        let half = p.cut(c.id, from).and_then(|id| p.clip(id).cloned());
        // it is torn from its first half, and gets a number of its own like one
        let half = half.map(|h| Clip { id: c.id, kin: c.family(), seam: Seam::Torn, ..h });
        let mut half = half.unwrap_or_else(|| p.tracks[0].clips[0].clone());
        if to < c.end() {
            half.cut_after = vec![GOES_ON];
        }
        half
    }

    /// A number nobody has yet, if somebody has its own.
    fn fresh_id(&mut self, c: &mut Clip, used: &mut HashSet<Id>) {
        if !used.insert(c.id) {
            let id = self.id();
            (c.kin, c.seed) = (c.family(), if c.seed == 0 { c.id } else { c.seed });
            c.id = id;
            used.insert(id);
        }
    }
    fn track_id_if(&mut self, t: usize, need: bool) -> Id {
        if need { self.track_id(t) } else { NOBODY }
    }

    /// `c` as it would be if the clip beside the cut was longer, when it is a piece of that one: what was done to the rest since is
    /// done to it too. `at` counts from the start of what is missing on this track.
    fn looking_like(&self, c: Clip, before: Option<&Clip>, after: Option<&Clip>, at: i64, edge: &Edge) -> Clip {
        let long = edge.high - edge.low;
        let like = if at + c.len <= edge.left {
            before.and_then(|a| self.further(a, a.len + at, c.len))
        } else if at >= edge.right {
            after.and_then(|b| self.further(b, at - long, c.len))
        } else {
            None
        };
        let near = |a: f64, b: f64| (a - b).abs() < 0.001;
        let same = |o: &Clip| {
            let ends = near(o.moment(0.0, self.fps), c.moment(0.0, self.fps))
                && near(o.moment(o.len as f64, self.fps), c.moment(c.len as f64, self.fps));
            ends && (&o.kind, o.sound, o.side, o.len) == (&c.kind, c.sound, c.side, c.len)
        };
        match like.filter(same) {
            Some(o) => Clip {
                id: c.id,
                kin: c.kin,
                seed: c.seed,
                group: c.group,
                start: c.start,
                camera: c.camera,
                seam: c.seam,
                trans: c.trans,
                fade_in: c.fade_in,
                fade_out: c.fade_out,
                anim_in: c.anim_in,
                anim_out: c.anim_out,
                cut_before: vec![],
                cut_after: vec![],
                moved: vec![],
                ..o
            },
            None => c,
        }
    }

    /// What a clip would show from frame `from` of it on, before its start or after its end. None when it would not be itself any
    /// more with that at its end.
    fn further(&self, c: &Clip, from: i64, len: i64) -> Option<Clip> {
        let mut one = Clip { start: 0, trans: None, ..c.clone() };
        let bare = Clip { start: 0, trans: None, ..c.clone() };
        if from >= c.len {
            one.set_tail(from + len, self.fps);
            let same = like(&self.part_of(&one, 0, c.len), &bare);
            same.then(|| self.part_of(&one, from, from + len))
        } else if from + len <= 0 {
            one.shift_head(from, self.fps);
            let own = Clip { start: -from, ..bare };
            let same = like(&self.part_of(&one, -from, one.len), &own);
            same.then(|| self.part_of(&one, 0, len))
        } else {
            None
        }
    }

    /// Take away the cuts that nobody can see any more after something came back. `fresh` are the clips that did, `groups` gets
    /// those that are one now.
    fn mend(&mut self, t: usize, fresh: &HashSet<Id>, groups: &mut HashMap<Id, Id>) {
        let near = |a: &Clip, b: &Clip| fresh.contains(&a.id) || fresh.contains(&b.id);
        let clips = &self.tracks[t].clips;
        if !clips.windows(2).any(|w| near(&w[0], &w[1])) {
            return;
        }
        let mut out: Vec<Clip> = Vec::with_capacity(clips.len());
        let mut touched = false;
        // the transition into what came back, a clip behind it may have taken it over
        let mut turn = None;
        for mut c in std::mem::take(&mut self.tracks[t].clips) {
            if fresh.contains(&c.id) {
                turn = c.trans.clone().or(turn);
            } else if let Some(t) = turn.take().filter(|_| c.seam == Seam::Torn) {
                c.trans = c.trans.take().filter(|own| *own != t);
            }
            let Some(a) = out.last().filter(|a| touched || near(a, &c)) else {
                touched = false;
                out.push(c);
                continue;
            };
            let whole = a.cut_after.is_empty() && c.cut_before.is_empty() && self.goes_on(a, &c);
            let one = (whole && c.seam == Seam::Torn && self.camera_of(a) == self.camera_of(&c)).then(|| self.mended(a, &c)).flatten();
            touched = one.is_some();
            match one {
                Some(one) => {
                    if let (Some(mut a), Some(mut b)) = (a.group, c.group) {
                        [&mut a, &mut b].into_iter().for_each(|g| {
                            while let Some(n) = groups.get(g) {
                                *g = *n
                            }
                        });
                        if a != b {
                            groups.insert(b, a);
                        }
                    }
                    *out.last_mut().unwrap() = Clip { group: a.group.or(c.group), ..one };
                }
                None => {
                    if whole && c.seam == Seam::Soft {
                        c.seam = Seam::None;
                    }
                    out.push(c);
                }
            }
        }
        self.tracks[t].clips = out;
    }

    /// One clip of two that were one, when cutting it again gives the same.
    fn mended(&self, a: &Clip, b: &Clip) -> Option<Clip> {
        let mut one = a.clone();
        one.set_tail(a.len + b.len, self.fps);
        (one.fade_out, one.anim_out, one.cut_after) = (b.fade_out, b.anim_out.clone(), b.cut_after.clone());
        self.gives(&one, a, b).then_some(one)
    }

    /// Does this clip, cut in two, give `a` and `b`? Numbers and groups do not count.
    pub(super) fn gives(&self, one: &Clip, a: &Clip, b: &Clip) -> bool {
        let mut p =
            Project { fps: self.fps, next_id: one.id + 1, tracks: vec![Track::new(TrackKind::Video, String::new())], ..Default::default() };
        p.tracks[0].clips.push(one.clone());
        p.cut(one.id, b.start).is_some() && like(&p.tracks[0].clips[0], a) && like(&p.tracks[0].clips[1], b)
    }

    /// the bin, to put something in
    fn open_bin(&mut self) -> Timeline {
        self.bin.take().map_or_else(
            || Timeline { magnetic: false, linked: false, tracks: vec![], range: None, ..self.blank() },
            |b| Arc::unwrap_or_clone(b.0),
        )
    }

    /// Every part of the bin that some clip misses, in order.
    fn still_missing(&self, lanes: &[Lane]) -> Missing {
        let clips = self.tracks.iter().flat_map(|t| &t.clips).chain(lanes.iter().flat_map(|l| &l.seats).map(|s| &s.c));
        let all: Vec<(i64, i64)> = clips.flat_map(|c| c.cut_before.iter().chain(&c.cut_after)).map(|x| (x.0, x.0 + x.1)).collect();
        in_order(all).into_iter().map(|r| (r.0, r.1 - r.0)).collect()
    }

    /// After a file was taken out of the bin or changed there. `before`: how the bin was.
    pub(super) fn keep_filled(&mut self, before: &Line) {
        let Some(bin) = self.bin.as_mut().map(|b| Arc::make_mut(&mut b.0)) else { return };
        for (t, was) in bin.tracks.iter_mut().zip(&before.0.tracks).filter(|(_, was)| Lies::of(was) == Lies::Whole) {
            was.clips.iter().for_each(|c| fill(t, (c.start, c.len)));
        }
    }

    /// Throw away what nobody misses any more. What is left keeps its place, that is how clips know it.
    fn sweep_bin(&mut self) {
        let still = self.still_missing(&[]);
        let touches = |a: i64, z: i64| still.get(still.partition_point(|m| m.0 + m.1 <= a)).is_some_and(|m| m.0 < z);
        self.tracks.iter_mut().flat_map(|t| &mut t.clips).for_each(|c| c.moved.retain(|m| touches(m.cut.0, m.cut.0 + m.cut.1)));
        let Some(bin) = self.bin.take().filter(|_| !still.is_empty()) else {
            self.bin = None;
            return;
        };
        let mut bin = Arc::unwrap_or_clone(bin.0);
        for t in &mut bin.tracks {
            if Lies::of(t) == Lies::Guest {
                t.clips.retain(|c| touches(c.start, c.end()));
                continue;
            }
            let clips = std::mem::take(&mut t.clips);
            for c in clips {
                let first = still.partition_point(|m| m.0 + m.1 <= c.start);
                let parts = still[first..].iter().take_while(|m| m.0 < c.end());
                t.clips.extend(parts.map(|m| self.part_of(&c, m.0.max(c.start), (m.0 + m.1).min(c.end()))));
            }
        }
        bin.tracks.retain(|t| !t.clips.is_empty());
        bin.markers.retain(|m| touches(m.t, m.t + m.len));
        self.bin = Some(Line(Arc::new(bin)));
    }

    /// After any edit: when a clip is gone that knew what was cut out beside it, the one next to it knows it from now on.
    pub fn keep_cuts(&mut self, before: &Project) {
        let known = |p: &Project| !p.still_missing(&[]).is_empty();
        if self.open != before.open || self.bin.is_none() || !known(before) {
            return;
        }
        let here: HashMap<Id, (usize, usize)> =
            self.tracks.iter().enumerate().flat_map(|(t, tr)| tr.clips.iter().enumerate().map(move |(i, c)| (c.id, (t, i)))).collect();
        let bin = self.bin.clone().expect("it was just there").0;
        let mut given: HashMap<Id, usize> = HashMap::new();
        for t in &before.tracks {
            for (i, c) in t.clips.iter().enumerate() {
                for (after, all) in [(false, &c.cut_before), (true, &c.cut_after)] {
                    if all.is_empty() {
                        continue;
                    }
                    let still = self.still_missing(&[]);
                    let gone = |x: &&(i64, i64)| {
                        let next = still.get(still.partition_point(|m| m.0 + m.1 <= x.0));
                        next.is_none_or(|m| m.0 >= x.0 + x.1) && bin.tracks.iter().any(|t| !between(t, **x).is_empty())
                    };
                    let gone: Missing = all.iter().filter(gone).copied().collect();
                    if gone.is_empty() {
                        continue;
                    }
                    let k = i + after as usize;
                    let left = t.clips[..k].iter().rev().find_map(|c| here.get(&c.id)).map(|h| (*h, true));
                    let right = || t.clips[k..].iter().find_map(|c| here.get(&c.id)).map(|h| (*h, false));
                    // on another track, when nothing is left on this one
                    let at = if after { c.end() } else { c.start };
                    let other = || {
                        let all = before.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.end() <= at);
                        all.max_by_key(|c| (here.contains_key(&c.id), c.end())).and_then(|c| here.get(&c.id)).map(|h| (*h, true))
                    };
                    let any = || here.values().min().map(|h| (*h, false));
                    let Some(((t, i), after)) = left.or_else(right).or_else(other).or_else(any) else { continue };
                    let c = &mut self.tracks[t].clips[i];
                    if after {
                        gone.into_iter().for_each(|x| add(&mut c.cut_after, x));
                    } else {
                        let n = given.entry(c.id).or_default();
                        let next = *n + gone.len();
                        c.cut_before.splice(*n..*n, gone);
                        *n = next;
                    }
                }
            }
        }
    }

    /// The clips of `q` come here, and what was cut out beside them. Gives that for `join_bin`, once its tracks have a place.
    pub(super) fn take_bin(&mut self, q: &mut Project) -> Vec<Track> {
        let Some(other) = q.bin.take().map(|b| Arc::unwrap_or_clone(b.0)) else { return vec![] };
        let mut bin = self.open_bin();
        let base = bin.range.map_or(0, |r| r.1);
        bin.markers.extend(other.markers.into_iter().map(|m| Marker { t: m.t + base, ..m }));
        bin.range = Some((0, base + other.range.map_or(1, |r| r.1)));
        self.bin = Some(Line(Arc::new(bin)));
        for c in q.tracks.iter_mut().flat_map(|t| &mut t.clips) {
            c.cut_before.iter_mut().chain(&mut c.cut_after).for_each(|x| x.0 += base);
            c.moved.iter_mut().for_each(|m| m.cut.0 += base);
        }
        let mut tracks = other.tracks;
        for c in tracks.iter_mut().flat_map(|t| &mut t.clips) {
            c.start += base;
            c.moved.iter_mut().for_each(|m| m.cut.0 += base);
        }
        tracks
    }

    /// `ids`: which number the tracks have here
    pub(super) fn join_bin(&mut self, tracks: Vec<Track>, ids: &HashMap<Id, Id>) {
        let Some(bin) = self.bin.as_mut().map(|b| Arc::make_mut(&mut b.0)) else { return };
        for t in tracks {
            let into = bin_track(bin, &t, ids.get(&t.id).copied().unwrap_or(t.id), Lies::of(&t));
            bin.tracks[into].clips.extend(t.clips);
            bin.tracks[into].sort();
        }
    }

    /// Whether a track that was cut wants this back. Not when it went on there with something that somebody has thrown away since,
    /// or a snippet of it would be heard alone.
    pub(super) fn wants(&self, t: usize, b: &Track, missing: &[(i64, i64)], at: i64) -> bool {
        let second = self.fps.f64() as i64;
        let near = |c: &Clip| c.start <= at + second && c.end() >= at - second;
        let all: Vec<(&Clip, &(i64, i64))> = missing.iter().flat_map(|m| between(b, *m).into_iter().map(move |c| (c, m))).collect();
        let torn = all.first().is_some_and(|(c, m)| c.id != NOBODY && (c.start < m.0 || c.seam == Seam::Torn));
        let goes_on = all.last().is_some_and(|(c, m)| c.id != NOBODY && (c.end() > m.0 + m.1 || c.cut_after == [GOES_ON]));
        !torn && !goes_on || self.tracks[t].clips.iter().any(near)
    }

    /// The bin of a file from a stranger has to be in order like any timeline. Returns how much is in it.
    pub(super) fn check_bin(&mut self, ids: &BTreeSet<Id>, files: &BTreeSet<Id>) -> Result<i64, String> {
        let Some(bin) = self.bin.take() else { return Ok(0) };
        let mut good = Ok(());
        let new = self.with_line(bin.clone(), |p| {
            (p.bin, p.magnetic, p.linked) = (None, false, false);
            p.tracks.iter_mut().for_each(Track::sort);
            // what they follow is not in there, but it will be around them again
            let clips = p.tracks.iter_mut().flat_map(|t| &mut t.clips);
            let own: Vec<_> = clips.map(|c| (c.follow.take(), c.cut_after == [GOES_ON], std::mem::take(&mut c.moved))).collect();
            good = p.check_open(ids, files);
            let thrown = p.range.map_or(0, |r| r.1);
            for (c, (follow, on, moved)) in p.tracks.iter_mut().flat_map(|t| &mut t.clips).zip(own) {
                (c.follow, c.moved) = (follow, moved);
                c.tidy_cuts(thrown);
                c.cut_after = if on { vec![GOES_ON] } else { vec![] };
            }
        });
        good?;
        let bin = new.unwrap_or(bin);
        let long = bin.0.range.map_or(0, |r| r.1);
        self.bin = Some(bin);
        Ok(long)
    }
}
