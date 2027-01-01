//! `Project::bin`: what was cut out by its words, on a timeline that is never shown. Its tracks have the numbers of the tracks they
//! were cut from, a marker says what one cut took, and `Clip::cut_before` and `cut_after` say which parts are missing around a clip.
use super::make_way::Row;
use super::timeline::Timeline;
use crate::model::*;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

/// Parts of the bin that are missing at a cut, from where and how long, in the order they were on the timeline.
pub(super) type Parts = Vec<(i64, i64)>;

/// how much is missing there
pub(super) fn long(m: &[(i64, i64)]) -> i64 {
    m.iter().map(|x| x.1).sum()
}

/// the frames `r` of what is missing, as parts of the bin
pub(super) fn piece(m: &[(i64, i64)], r: Range<i64>) -> Parts {
    let mut at = 0;
    let part = m.iter().filter_map(|&(from, len)| {
        let (a, b) = (r.start.max(at), r.end.min(at + len));
        at += len;
        (a < b).then(|| (from + a - (at - len), b - a))
    });
    part.collect()
}

pub(super) fn add(to: &mut Parts, (from, len): (i64, i64)) {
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
pub(super) const NOBODY: Id = 0;
/// In the bin this stands in `cut_after` of a clip that went on behind the cut.
pub(super) const GOES_ON: (i64, i64) = (0, 1);

/// How the clips on a track of the bin got there. A track of the project can have one of each, with its number.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Lies {
    /// all of the track was cut
    Whole,
    /// only what is grouped with something on such a track
    Grouped,
    /// a picture or caption that lay in the cut completely
    Guest,
}
impl Lies {
    pub(super) fn of(t: &Track) -> Lies {
        match (t.mute, t.hide) {
            (_, true) => Lies::Guest,
            (true, _) => Lies::Grouped,
            _ => Lies::Whole,
        }
    }
}
pub(super) fn bin_track(bin: &mut Timeline, t: &Track, id: Id, lies: Lies) -> usize {
    bin.tracks.iter().position(|b| b.id == id && Lies::of(b) == lies).unwrap_or_else(|| {
        let new = Track::new(t.kind, t.name.clone());
        bin.tracks.push(Track { id, mute: lies == Lies::Grouped, hide: lies == Lies::Guest, ..new });
        bin.tracks.len() - 1
    })
}
/// Put a clip there that only lay beside what was cut. It can be longer than the cut and reach over the next one, where another clip
/// of the same track lies: then there is a second track with this number.
pub(super) fn bin_guest(bin: &mut Timeline, t: &Track, id: Id, lies: Lies, c: Clip) {
    let open = |b: &Track| b.id == id && Lies::of(b) == lies && b.free(c.start, c.end());
    let into = bin.tracks.iter().position(open).unwrap_or_else(|| {
        let all = bin.tracks.len();
        match bin_track(bin, t, id, lies) {
            new if new == all => new,
            old => {
                bin.tracks.push(Track { clips: vec![], ..bin.tracks[old].clone() });
                all
            }
        }
    });
    bin.tracks[into].clips.push(c);
    bin.tracks[into].sort();
}
/// what a track of the bin has in this part of it
pub(super) fn between(t: &Track, (from, len): (i64, i64)) -> Vec<&Clip> {
    let first = t.clips.partition_point(|c| c.end() <= from);
    t.clips[first..].iter().take_while(|c| c.start < from + len).collect()
}
/// Say that a track of the bin was cut in all of this part, also where it has nothing.
pub(super) fn fill(t: &mut Track, (from, len): (i64, i64)) {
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
impl Clip {
    pub(super) fn cut_loose_ends(mut self) -> Clip {
        self.cut_after.clear();
        self
    }
    /// a copy of it is somewhere else, where nothing is missing
    pub(super) fn forget_cuts(&mut self) {
        (self.cut_before, self.cut_after, self.moved, self.late) = (vec![], vec![], vec![], 0);
    }
    /// `thrown`: how much is in the bin
    pub(super) fn tidy_cuts(&mut self, thrown: i64) {
        let fits = |x: (i64, i64)| (0..thrown).contains(&x.0) && (1..=thrown - x.0).contains(&x.1);
        // nothing can be missing twice, and a stranger could make billions of words out of a few
        let mut left = thrown;
        for m in [&mut self.cut_before, &mut self.cut_after] {
            m.truncate(10_000);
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
        self.late = self.late.clamp(0, FAR);
        self.moved.truncate(2000);
    }
}

impl Project {
    /// `GOES_ON` is a sign and no length, so it stays what it is
    pub(super) fn set_bin_fps(&mut self, fps: Fps) {
        let on: BTreeSet<Id> = self.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.cut_after == [GOES_ON]).map(|c| c.id).collect();
        self.set_fps(fps);
        let clips = self.tracks.iter_mut().flat_map(|t| &mut t.clips);
        clips.filter(|c| on.contains(&c.id)).for_each(|c| c.cut_after = vec![GOES_ON]);
    }
    /// Where every cut is that somebody still knows, by its part of the bin: the frame at which it began.
    pub(super) fn cut_places(&self) -> HashMap<(i64, i64), i64> {
        let mut out: HashMap<(i64, i64), (i64, i64)> = HashMap::new();
        let Some(bin) = &self.bin else { return HashMap::new() };
        let still = self.still_missing(&[]);
        // how much of the bin before a frame is missing
        let sums: Vec<i64> = still
            .iter()
            .scan(0, |sum, s| {
                *sum += s.1;
                Some(*sum)
            })
            .collect();
        let shut = |t: i64| {
            let n = still.partition_point(|s| s.0 < t);
            n.checked_sub(1).map_or(0, |n| sums[n] - (still[n].0 + still[n].1 - t).max(0))
        };
        let marks = &bin.0.markers;
        let missing = self.tracks.iter().flat_map(|t| &t.clips);
        let missing = missing.flat_map(|c| [(c.start, &c.cut_before), (c.end(), &c.cut_after)]);
        for (at, &(x, len)) in missing.flat_map(|(at, all)| all.iter().map(move |m| (at, m))) {
            let first = marks.partition_point(|m| m.t + m.len <= x);
            for m in marks[first..].iter().take_while(|m| m.t < x + len) {
                let o = x.max(m.t);
                let new = (o, at - (o - m.t - (shut(o) - shut(m.t))));
                out.entry((m.t, m.len)).and_modify(|p| *p = (*p).min(new)).or_insert(new);
            }
        }
        out.into_iter().map(|(cut, p)| (cut, p.1)).collect()
    }

    /// By which cut each stretch of what is missing went, as its part of the bin.
    pub(super) fn cut_spans(&self, missing: &[(i64, i64)]) -> Vec<((i64, i64), Range<i64>)> {
        let marks = self.bin.as_ref().map_or(&[][..], |b| &b.0.markers);
        let (mut out, mut before): (Vec<((i64, i64), Range<i64>)>, i64) = (vec![], 0);
        for &(x, len) in missing {
            let mut at = x;
            while at < x + len {
                let mark = marks[..marks.partition_point(|m| m.t <= at)].last().filter(|m| m.t + m.len > at);
                let cut = mark.map_or((at, x + len - at), |m| (m.t, m.len));
                let end = (cut.0 + cut.1).min(x + len);
                out.push((cut, before + at - x..before + end - x));
                at = end;
            }
            before += len;
        }
        out
    }

    /// the bin, to put something in
    pub(super) fn open_bin(&mut self) -> Timeline {
        let Some(b) = self.bin.take() else {
            return Timeline { magnetic: false, linked: false, tracks: vec![], range: None, ..self.blank() };
        };
        let mut b = Arc::unwrap_or_clone(b.0);
        // another frame rate can make a piece of less than a frame reach past the end
        let end = b.tracks.iter().flat_map(|t| &t.clips).map(|c| c.end()).max().unwrap_or(0);
        b.range = b.range.map(|r| (r.0, r.1.max(end)));
        b
    }

    /// Every part of the bin that some clip misses, in order.
    pub(super) fn still_missing(&self, lanes: &[Row]) -> Parts {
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
    pub(super) fn sweep_bin(&mut self) {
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
        let (still, mut done) = (self.still_missing(&[]), HashSet::new());
        // how many a clip got that begins behind them
        let mut given: HashMap<Id, usize> = HashMap::new();
        for t in &before.tracks {
            for (i, c) in t.clips.iter().enumerate() {
                for (after, all) in [(false, &c.cut_before), (true, &c.cut_after)] {
                    if all.is_empty() {
                        continue;
                    }
                    let mut gone = |x: &&(i64, i64)| {
                        let next = still.get(still.partition_point(|m| m.0 + m.1 <= x.0));
                        next.is_none_or(|m| m.0 >= x.0 + x.1)
                            && bin.tracks.iter().any(|t| Lies::of(t) == Lies::Whole && !between(t, **x).is_empty())
                            && done.insert(**x)
                    };
                    let gone: Parts = all.iter().filter(&mut gone).copied().collect();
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

    /// `ids`: which number the tracks have here. One that did not come along gets a new one, its old number can be somebody else's.
    pub(super) fn join_bin(&mut self, tracks: Vec<Track>, mut ids: HashMap<Id, Id>) {
        tracks.iter().for_each(|t| _ = ids.entry(t.id).or_insert_with(|| self.id()));
        let Some(bin) = self.bin.as_mut().map(|b| Arc::make_mut(&mut b.0)) else { return };
        for t in tracks {
            let (id, lies) = (ids[&t.id], Lies::of(&t));
            if lies != Lies::Whole {
                t.clips.iter().for_each(|c| bin_guest(bin, &t, id, lies, c.clone()));
                continue;
            }
            let into = bin_track(bin, &t, id, lies);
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
            // cuts lie one after the other
            let mut free = 0;
            p.markers.retain(|m| {
                let fits = m.t >= free && m.len > 0 && m.len <= thrown - m.t;
                free = if fits { m.t + m.len } else { free };
                fits
            });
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
