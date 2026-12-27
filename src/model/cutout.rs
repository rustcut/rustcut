//! Taking parts of the time out of all tracks that belong together, and bringing them back. What is taken out is not thrown
//! away: it goes into `Project::bin` as it was, track by track, and the clip beside the cut says which part of the bin is missing
//! there. So what comes back is what was there, on every track equally long, whatever happened to the clips around it since.
use super::timeline::Timeline;
use crate::model::*;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

/// Parts of the bin that are missing at a cut, from where and how long, in the order they were on the timeline.
type Missing = Vec<(i64, i64)>;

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

impl Clip {
    /// a copy of it is somewhere else, where nothing is missing
    pub(super) fn forget_cuts(&mut self) {
        (self.cut_before, self.cut_after, self.seam) = (vec![], vec![], Seam::None);
    }
    /// `thrown`: how much is in the bin
    pub(super) fn tidy_cuts(&mut self, thrown: i64) {
        for m in [&mut self.cut_before, &mut self.cut_after] {
            m.retain(|&(from, len)| (0..thrown).contains(&from) && (1..=thrown - from).contains(&len));
            m.truncate(100_000);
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
        whole.retain(|&t| !self.tracks[t].lock);
        let groups = whole.iter().flat_map(|&t| &self.tracks[t].clips).filter_map(|c| c.group).collect();
        Belongs { whole, groups }
    }

    /// Cut everything that belongs together at these frames. The right halves of a group become a group of their own, but nothing
    /// loses the clip it goes along with. Gives for each new group the one it was.
    fn split_at(&mut self, at: &[i64]) -> HashMap<Id, Id> {
        let mut own = self.belongs();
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

    /// Take these parts of the time out of the voices and of all that belongs to them, and close the gaps. What sits on the main
    /// track moves along as after every other edit, and captions lose the words that went. `ranges` as `in_order` gives them.
    pub fn cut_out(&mut self, ranges: &[(i64, i64)]) {
        if ranges.is_empty() {
            return;
        }
        let was = self.split_at(&ranges.iter().flat_map(|r| [r.0, r.1]).collect::<Vec<_>>());
        let own = self.belongs();
        let voices = self.voices_on();
        let before = self.clone();
        let mut gone = 0;
        let mut sums = vec![];
        for &(a, b) in ranges {
            sums.push((a, b, gone));
            gone += b - a;
        }
        // where a frame is afterwards, and whether it is gone
        let to = |t: i64| match sums.partition_point(|r| r.0 <= t).checked_sub(1).map(|i| sums[i]) {
            Some((a, b, gone)) if t < b => (a - gone, true),
            Some((a, b, gone)) => (t - (b - a) - gone, false),
            None => (t, false),
        };
        // the range that a frame lies in or at the edge of
        let near = |t: i64| ranges.partition_point(|r| r.1 < t);
        let of = |t: i64| Some(near(t)).filter(|&n| n < ranges.len() && ranges[n].0 <= t);

        let mut bin = self.open_bin();
        let base = bin.range.map_or(0, |r| r.1);
        // what was missing already, by the range it goes into, and which clip shall know of all of it
        let mut known: Vec<Vec<(i64, Missing)>> = vec![vec![]; ranges.len()];
        let mut keeper: Vec<Option<(usize, Id, bool)>> = vec![None; ranges.len()];
        let mut lifted = vec![];
        for t in 0..self.tracks.len() {
            let whole = own.whole.contains(&t);
            if !self.tracks[t].clips.iter().any(|c| own.has(t, &self.tracks[t], c)) {
                continue;
            }
            let id = self.track_id(t);
            let mut into = None;
            let clips = std::mem::take(&mut self.tracks[t].clips);
            let mut stay = Vec::with_capacity(clips.len());
            // the transition into a clip that lost its first words
            let mut turn: Option<(i64, Trans)> = None;
            for mut c in clips {
                if !own.has(t, &self.tracks[t], &c) {
                    stay.push(c);
                    continue;
                }
                let (start, end) = (c.start, c.end());
                for (at, missing) in [(start, &mut c.cut_before), (end, &mut c.cut_after)] {
                    if let Some(n) = of(at).filter(|_| !missing.is_empty()) {
                        known[n].push((at, std::mem::take(missing)));
                    }
                }
                let (now, out) = to(start);
                if out {
                    let n = of(start).expect("it lies in one");
                    turn = turn.take().or(c.trans.clone().map(|t| (now, t)));
                    c.start = base + sums[n].2 + start - ranges[n].0;
                    let track = *into.get_or_insert_with(|| {
                        bin.tracks.iter().position(|t| t.id == id).unwrap_or_else(|| {
                            bin.tracks.push(Track { id, ..Track::new(self.tracks[t].kind, self.tracks[t].name.clone()) });
                            bin.tracks.len() - 1
                        })
                    });
                    bin.tracks[track].clips.push(c);
                    continue;
                }
                c.start = now;
                if let Some((_, t)) = turn.take().filter(|t| t.0 == now && c.seam == Seam::Torn) {
                    c.trans = Some(t);
                }
                // best the voice after the cut, then the one before it, then whatever there is
                let rank = if voices.contains(&t) && !self.tracks[t].mute { 0 } else { 2 + !whole as usize };
                for (after, at) in [(false, start), (true, end)] {
                    let Some(n) = of(at).filter(|&n| at == if after { ranges[n].0 } else { ranges[n].1 }) else { continue };
                    if !after && c.seam == Seam::None {
                        c.seam = Seam::Soft;
                    }
                    let rank = rank + after as usize;
                    if keeper[n].is_none_or(|k| k.0 > rank) {
                        keeper[n] = Some((rank, c.id, after));
                    }
                }
                if whole { stay.push(c) } else { lifted.push((Some(t), self.tracks[t].kind, c)) }
            }
            self.tracks[t].clips = stay;
        }

        let mut knows = HashMap::new();
        for (n, &(a, b)) in ranges.iter().enumerate() {
            let Some((_, id, after)) = keeper[n] else { continue };
            let (mut all, mut at) = (vec![], a);
            let place = |t: i64| base + sums[n].2 + t - a;
            known[n].sort_by_key(|k| k.0);
            for (t, missing) in &known[n] {
                add(&mut all, (place(at), t - at));
                missing.iter().for_each(|m| add(&mut all, *m));
                at = *t;
            }
            add(&mut all, (place(at), b - at));
            knows.insert((id, after), all);
        }
        let all = self.tracks.iter_mut().flat_map(|t| &mut t.clips).chain(lifted.iter_mut().map(|l| &mut l.2));
        for c in all {
            knows.remove(&(c.id, false)).into_iter().for_each(|m| c.cut_before = m);
            knows.remove(&(c.id, true)).into_iter().for_each(|m| c.cut_after = m);
        }
        // The clip that something was grouped with can be gone. Then it goes with another half of that, or with what is there now, or
        // it would stay behind when more is cut.
        let left: BTreeSet<Id> = own.whole.iter().flat_map(|&t| &self.tracks[t].clips).filter_map(|c| c.group).collect();
        let root = |g: Id| was.get(&g).copied().unwrap_or(g);
        let lead = self.of_kind(TrackKind::Video).first().copied().filter(|t| own.whole.contains(t)).or(own.whole.first().copied());
        for (_, _, c) in &mut lifted {
            let Some(g) = c.group.filter(|g| !left.contains(g)) else { continue };
            c.group = left.iter().copied().find(|l| root(*l) == root(g)).or_else(|| {
                let clips = &mut self.tracks[lead?].clips;
                let i = clips.partition_point(|o| o.start <= c.start).saturating_sub(1);
                Some(*clips.get_mut(i)?.group.get_or_insert(g))
            });
        }
        bin.range = Some((0, base + gone));
        self.bin = Some(Line(Arc::new(bin)));

        let fps = self.fps;
        let captions = self.tracks.iter_mut().enumerate().filter(|(t, tr)| tr.captions && !tr.lock && !own.whole.contains(t));
        captions.for_each(|(_, t)| t.clips.retain_mut(|c| c.lose(&to, fps)));
        self.follow_main(&before);
        self.put_down(lifted);
        self.pack_main();
    }

    /// Bring back what was cut out, on every track as it was and everywhere for the same time.
    pub(super) fn bring_in(&mut self, mut all: Vec<Return>) {
        let place = |p: &Project, r: &Return| Some(p.clip(r.clip).map(|c| if r.after { c.end() } else { c.start })?);
        all.retain(|r| place(self, r).is_some() && self.edit(r.clip).is_some() && r.parts.iter().any(|r| !r.is_empty()));
        all.sort_by_cached_key(|r| (place(self, r), !r.after));
        let mut at: Vec<i64> = all.iter().filter_map(|r| place(self, r)).collect();
        let Some(bin) = self.bin.clone().filter(|_| !all.is_empty()) else { return };
        at.dedup();
        self.split_at(&at);
        let (own, fps) = (self.belongs(), self.fps);
        // the main track when it can have no gaps, and where it ends: behind that its picture was taken away, and none comes back
        let main = self.of_kind(TrackKind::Video).first().copied().filter(|t| self.magnetic && own.whole.contains(t));
        let ends_at = main.and_then(|t| self.tracks[t].clips.last()).map_or(0, |c| c.end());
        let before = self.clone();

        // where each goes, in frames of the new timeline, with the track of the clip that knew of it
        struct Chunk {
            home: usize,
            knows: Id,
            after: bool,
            at: i64,
            /// where that was before anything came back
            was: i64,
            missing: Missing,
            left: Missing,
        }
        let (mut chunks, mut sums, mut more) = (vec![], vec![], 0);
        for r in &all {
            let Some((home, i)) = self.find(r.clip) else { continue };
            let c = &mut self.tracks[home].clips[i];
            let at = if r.after { c.end() } else { c.start };
            let missing = std::mem::take(if r.after { &mut c.cut_after } else { &mut c.cut_before });
            let (mut from, whole) = (0, long(&missing));
            for part in &r.parts {
                let part = part.start.clamp(from, whole)..part.end.clamp(from, whole);
                if part.is_empty() {
                    continue;
                }
                let (missing, left) = (piece(&missing, part.clone()), piece(&missing, from..part.start));
                chunks.push(Chunk { home, knows: r.clip, after: r.after, at: at + more, was: at, missing, left });
                more += part.end - part.start;
                sums.push((at, more));
                from = part.end;
            }
            let left = piece(&missing, from..whole);
            // what is still missing is known by the clip after it, or by the last one that came back
            if !r.after {
                self.tracks[home].clips[i].cut_before = left;
            } else if !left.is_empty() {
                chunks.push(Chunk { home, knows: r.clip, after: true, at: at + more, was: at, missing: vec![], left });
            }
        }
        // what begins there moves, what ends there does not
        let begins = |t: i64| t + sums.partition_point(|s| s.0 <= t).checked_sub(1).map_or(0, |i| sums[i].1);
        let ends = |t: i64| t + sums.partition_point(|s| s.0 < t).checked_sub(1).map_or(0, |i| sums[i].1);
        let mut lifted = vec![];
        for t in 0..self.tracks.len() {
            let whole = own.whole.contains(&t);
            let clips = std::mem::take(&mut self.tracks[t].clips);
            for mut c in clips {
                if own.has(t, &self.tracks[t], &c) {
                    c.start = begins(c.start);
                    if !whole {
                        lifted.push((Some(t), self.tracks[t].kind, c));
                        continue;
                    }
                }
                self.tracks[t].clips.push(c);
            }
        }

        let homes: HashMap<Id, usize> =
            bin.0.tracks.iter().filter_map(|b| Some((b.id, self.tracks.iter().position(|t| t.id == b.id)?))).collect();
        let mut used: HashSet<Id> = self.tracks.iter().flat_map(|t| &t.clips).chain(lifted.iter().map(|l| &l.2)).map(|c| c.id).collect();
        let mut fresh = HashSet::new();
        let mut last: HashMap<usize, Id> = HashMap::new();
        for chunk in &chunks {
            let mut at = chunk.at;
            let mut first: Option<(bool, usize, usize)> = None;
            for &(from, len) in &chunk.missing {
                for b in &bin.0.tracks {
                    let some = b.clips.partition_point(|c| c.end() <= from);
                    for c in b.clips[some..].iter().take_while(|c| c.start < from + len) {
                        // a timeline that holds this one by now can not lie in it
                        if c.media().is_some_and(|m| self.refuses(m).is_some()) {
                            continue;
                        }
                        let mut c = self.part_of(c, from, from + len);
                        c.start += at - from;
                        if used.contains(&c.id) {
                            let id = self.id();
                            (c.kin, c.seed) = (c.family(), if c.seed == 0 { c.id } else { c.seed });
                            c.id = id;
                        }
                        used.insert(c.id);
                        fresh.insert(c.id);
                        let home = homes.get(&b.id).copied().filter(|t| self.tracks[*t].kind == b.kind);
                        match home {
                            Some(t) if self.tracks[t].lock || Some(t) == main && chunk.was > ends_at => {}
                            Some(t) if own.whole.contains(&t) => {
                                let starts = c.start == chunk.at;
                                if starts && !chunk.left.is_empty() && c.seam == Seam::None {
                                    c.seam = Seam::Soft;
                                }
                                self.tracks[t].clips.push(c);
                                let i = self.tracks[t].clips.len() - 1;
                                if starts && first.is_none_or(|f| f.0 && t == chunk.home) {
                                    first = Some((t != chunk.home, t, i));
                                }
                                last.insert(t, self.tracks[t].clips[i].id);
                            }
                            _ => lifted.push((home, b.kind, c)),
                        }
                    }
                }
                at += len;
            }
            if chunk.left.is_empty() {
                continue;
            }
            let mine = |id: Id| self.tracks[chunk.home].clips.iter().rposition(|c| c.id == id).map(|i| (chunk.home, i));
            // the first that came back behind it, or the last one before it, or else who knew of it
            let (t, i, after) =
                match first.map(|f| (f.1, f.2, false)).or(last.get(&chunk.home).and_then(|id| mine(*id)).map(|x| (x.0, x.1, true))) {
                    Some(x) => x,
                    None => mine(chunk.knows).map_or((0, usize::MAX, false), |x| (x.0, x.1, chunk.after)),
                };
            let Some(c) = self.tracks[t].clips.get_mut(i) else { continue };
            let known = if after { &mut c.cut_after } else { &mut c.cut_before };
            *known = if after { [&known[..], &chunk.left].concat() } else { [&chunk.left[..], known].concat() };
        }
        for &t in &own.whole {
            self.tracks[t].sort();
        }
        if let Some(t) = main {
            self.fill_main(t, &chunks.iter().map(|c| (c.at, c.at + long(&c.missing))).collect::<Vec<_>>());
        }
        for (_, track) in self.tracks.iter_mut().enumerate().filter(|(t, tr)| tr.captions && !tr.lock && !own.whole.contains(t)) {
            for c in &mut track.clips {
                let (was, start, end) = (c.start, begins(c.start), ends(c.end()));
                c.start = start;
                if end - start != c.len {
                    c.set_tail(end - start, fps);
                    c.retime(|w| w.t = begins(was + w.t) - start);
                }
            }
        }
        self.follow_main(&before);
        self.put_down(lifted);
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
        self.empty_bin();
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

    /// Lay clips on their tracks, or on another one when a place is taken: when it is seen or heard counts more than where it lies.
    fn put_down(&mut self, clips: Vec<(Option<usize>, TrackKind, Clip)>) {
        let mut left = vec![];
        for (t, kind, c) in clips {
            match t.map(|t| &mut self.tracks[t]).filter(|t| t.free(c.start, c.end())) {
                Some(track) => {
                    let i = track.clips.partition_point(|o| o.start < c.start);
                    track.clips.insert(i, c);
                }
                None => left.push((kind, c)),
            }
        }
        left.into_iter().for_each(|(kind, c)| self.place(kind, c));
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
        half.unwrap_or_else(|| p.tracks[0].clips[0].clone())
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
            let one =
                (whole && c.seam == Seam::Torn && self.camera_of(a) == self.camera_of(&c)).then(|| self.mended(a, &c, fresh)).flatten();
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

    /// One clip of two that were one, when cutting it again gives the same. What came back looks as its other half does by now.
    fn mended(&self, a: &Clip, b: &Clip, fresh: &HashSet<Id>) -> Option<Clip> {
        let ends = |one: Clip| Clip {
            trans: a.trans.clone(),
            fade_in: a.fade_in,
            anim_in: a.anim_in.clone(),
            fade_out: b.fade_out,
            anim_out: b.anim_out.clone(),
            cut_before: a.cut_before.clone(),
            cut_after: b.cut_after.clone(),
            seam: a.seam,
            ..one
        };
        let longer = || {
            let mut one = a.clone();
            one.set_tail(a.len + b.len, self.fps);
            ends(one)
        };
        let earlier = || {
            let mut one = b.clone();
            one.shift_head(-a.len, self.fps);
            one.start = a.start;
            ends(one)
        };
        let fits = |one: Clip, left: bool, right: bool| self.gives(&one, a, b, left, right).then_some(one);
        fits(longer(), true, true)
            .or_else(|| fits(longer(), true, false).filter(|_| fresh.contains(&b.id)))
            .or_else(|| fits(earlier(), false, true).filter(|_| fresh.contains(&a.id)))
    }

    /// Does this clip, cut in two, give `a` and `b`? Numbers and groups do not count. Only one of them has to look the same, and
    /// both show the same part of the file.
    pub(super) fn gives(&self, one: &Clip, a: &Clip, b: &Clip, left: bool, right: bool) -> bool {
        let mut p =
            Project { fps: self.fps, next_id: one.id + 1, tracks: vec![Track::new(TrackKind::Video, String::new())], ..Default::default() };
        p.tracks[0].clips.push(one.clone());
        if p.cut(one.id, b.start).is_none() {
            return false;
        }
        let same = |c: &Clip, of: &Clip, looks: bool| {
            let src_in = if (c.src_in - of.src_in).abs() < 1e-6 { of.src_in } else { c.src_in };
            if !looks {
                return src_in == of.src_in && (c.len, c.speed, c.reverse, &c.ramp) == (of.len, of.speed, of.reverse, &of.ramp);
            }
            let (id, kin, seed, camera, group) = (of.id, of.kin, of.seed, of.camera, of.group);
            let (cut_before, cut_after, seam) = (of.cut_before.clone(), of.cut_after.clone(), of.seam);
            let anim_loop = of.anim_loop.clone();
            let bare = Clip { id, kin, seed, camera, group, src_in, anim_loop, cut_before, cut_after, seam, ..c.clone() };
            bare == *of
        };
        let halves = &p.tracks[0].clips;
        same(&halves[0], a, left) && same(&halves[1], b, right)
    }

    /// the bin, to put something in
    fn open_bin(&mut self) -> Timeline {
        self.empty_bin();
        self.bin.take().map_or_else(
            || Timeline { magnetic: false, linked: false, tracks: vec![], range: None, ..self.blank() },
            |b| Arc::unwrap_or_clone(b.0),
        )
    }

    /// When no clip misses anything any more, nothing can come back.
    fn empty_bin(&mut self) {
        let misses = |c: &Clip| !c.cut_before.is_empty() || !c.cut_after.is_empty();
        if !self.tracks.iter().flat_map(|t| &t.clips).any(misses) {
            self.bin = None;
        }
    }

    /// The clips of `q` come here, and what was cut out beside them.
    pub(super) fn take_bin(&mut self, q: &mut Project) {
        let Some(other) = q.bin.take() else { return };
        let mut bin = self.open_bin();
        let base = bin.range.map_or(0, |r| r.1);
        for t in &other.0.tracks {
            let clips = t.clips.iter().map(|c| Clip { start: c.start + base, ..c.clone() });
            match bin.tracks.iter_mut().find(|b| b.id == t.id) {
                Some(b) => b.clips.extend(clips),
                None => bin.tracks.push(Track { clips: clips.collect(), ..t.clone() }),
            }
        }
        bin.range = Some((0, base + other.0.range.map_or(1, |r| r.1)));
        self.bin = Some(Line(Arc::new(bin)));
        let clips = q.tracks.iter_mut().flat_map(|t| &mut t.clips);
        clips.for_each(|c| c.cut_before.iter_mut().chain(&mut c.cut_after).for_each(|x| x.0 += base));
    }

    /// The bin of a file from a stranger has to be in order like any timeline. Returns how much is in it.
    pub(super) fn check_bin(&mut self, ids: &BTreeSet<Id>, files: &BTreeSet<Id>) -> Result<i64, String> {
        let Some(bin) = self.bin.take() else { return Ok(0) };
        let mut good = Ok(());
        let new = self.with_line(bin.clone(), |p| {
            (p.bin, p.magnetic, p.linked) = (None, false, false);
            p.tracks.iter_mut().for_each(Track::sort);
            // what they follow is not in there, but it will be around them again
            let follows: Vec<_> = p.tracks.iter_mut().flat_map(|t| &mut t.clips).map(|c| c.follow.take()).collect();
            good = p.check_open(ids, files);
            p.tracks.iter_mut().flat_map(|t| &mut t.clips).zip(follows).for_each(|(c, f)| c.follow = f);
        });
        good?;
        let bin = new.unwrap_or(bin);
        let long = bin.0.range.map_or(0, |r| r.1);
        self.bin = Some(bin);
        Ok(long)
    }
}
