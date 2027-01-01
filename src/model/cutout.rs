//! Taking parts of the time out of all tracks that belong together, and bringing them back. What is taken out is not thrown
//! away: it goes into `Project::bin` as it was, track by track, and the clip beside the cut says which part of the bin is missing
//! there. So what comes back is what was there, on every track equally long, whatever happened to the clips around it since.
use super::cut_bin::*;
use super::make_way::*;
use crate::model::*;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

/// a cut at which something comes back
pub(super) struct Return {
    /// the clip that knows what is missing, and whether that is after it
    pub clip: Id,
    pub after: bool,
    /// which frames of all that is missing there, in order and apart from each other
    pub parts: Vec<Range<i64>>,
}

/// The same clip but for its number, its group and what is missing around it.
fn like(c: &Clip, of: &Clip) -> bool {
    let mut of = of.clone();
    of.drop_far_finds(); // one that was cut by an older rustcut still has them
    let of = &of;
    let src_in = if (c.src_in - of.src_in).abs() < 1e-6 { of.src_in } else { c.src_in };
    let (id, kin, seed, camera, group, seam) = (of.id, of.kin, of.seed, of.camera, of.group, of.seam);
    let (cut_before, cut_after, moved) = (of.cut_before.clone(), of.cut_after.clone(), of.moved.clone());
    let anim_loop = of.anim_loop.clone();
    let late = of.late;
    Clip { id, late, kin, seed, camera, group, seam, src_in, anim_loop, cut_before, cut_after, moved, ..c.clone() } == *of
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

/// Clips that are cut and moved together.
pub(super) struct Belongs {
    /// everything on these tracks
    pub whole: BTreeSet<usize>,
    /// and what is grouped with something on them, wherever it is
    pub groups: HashSet<Id>,
}

impl Belongs {
    pub fn has(&self, t: usize, track: &Track, c: &Clip) -> bool {
        !track.lock && (self.whole.contains(&t) || c.group.is_some_and(|g| self.groups.contains(&g)))
    }
}

impl Project {
    pub(super) fn belongs(&self) -> Belongs {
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
    pub(super) fn split_at(&mut self, at: &[i64], mut own: Belongs) -> HashMap<Id, Id> {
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
    /// them make way, see `Row::cut`, and captions lose the words that went. `ranges` as `in_order` gives them.
    pub fn cut_out(&mut self, ranges: &[(i64, i64)]) {
        if ranges.is_empty() {
            return;
        }
        self.know_hands();
        let was = self.split_at(&ranges.iter().flat_map(|r| [r.0, r.1]).collect::<Vec<_>>(), self.belongs());
        let (own, voices, fps) = (self.belongs(), self.voices_on(), self.fps);
        let cuts = Cuts::new(ranges);
        // it looks into the bin to see what was moved by hand
        let mut lanes = self.lanes_beside(&own);
        let mut bin = self.open_bin();
        let base = bin.range.map_or(0, |r| r.1);
        let place = |n: usize, t: i64| base + cuts.gone[n] + t - ranges[n].0;

        // what was missing already, by the cut it goes into, and which clip shall know of all of it
        let mut known: Vec<Vec<(i64, Parts)>> = vec![vec![]; ranges.len()];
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
            let id = self.track_id_if(l.t, l.seats.iter().any(|s| s.gone.is_some()));
            for mut s in l.seats.extract_if(.., |s| s.gone.is_some()) {
                let lies = if s.kind == Sort::Grouped { Lies::Grouped } else { Lies::Guest };
                (s.c.start, s.c.len, s.c.moved) = (s.gone.expect("it is"), s.len, s.moved);
                bin_guest(&mut bin, &self.tracks[l.t], id, lies, s.c);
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
        self.sit_down(lanes, &own);
        self.pack_main();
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
        let all: Vec<(Return, i64, Parts)> =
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
        self.know_hands();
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
        let each = |j: usize, (r, at, missing): &(Return, i64, Parts)| {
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
            let mut set = |p: &mut Project, id: Id, after: bool, m: Parts, add: bool| {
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
            let (base, mut steps): (_, Vec<Step>) = (moved, vec![]);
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
                let at = (at + base.0 + before, at + base.1 + before);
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
                                let away = |c: &&Clip| c.start < cut.0 || c.start >= cut.0 + cut.1;
                                for c in b.clips.iter().filter(|c| captions && away(c)) {
                                    if let Some(new_one) = part_of_guest(c, &step, self.fps).filter(|_| came.insert((b.id, c.start, c.id)))
                                    {
                                        new.push((new_one, Sort::Caption));
                                    }
                                }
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
                        l.come(c, kind, &step, self.fps);
                    }
                }
                moved = (moved.0 + long.0, moved.1 + long.1);
            }
        }
        with_their_pictures(&mut lanes);
        fresh.extend(self.sit_down(lanes, &own));
        self.pack_main();
        self.mend_all(&fresh);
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
    pub(super) fn fill_main(&mut self, t: usize, parts: &[(i64, i64)]) {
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
            c.timing = c.timing.fit(c.len);
            (c.kin, c.id) = (c.family(), self.id());
            self.tracks[t].clips.insert(next, c);
        }
    }

    /// What of a clip lies between two frames.
    pub(super) fn part_of(&self, c: &Clip, from: i64, to: i64) -> Clip {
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
                late: 0,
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

    pub(super) fn mend_all(&mut self, fresh: &HashSet<Id>) {
        let mut one = HashMap::new();
        for t in 0..self.tracks.len() {
            self.mend(t, fresh, &mut one);
        }
        // the halves of a clip had a group each, so all that belonged to one of them belongs to the whole clip
        for c in self.tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|_| !one.is_empty()) {
            while let Some(g) = c.group.and_then(|g| one.get(&g)) {
                c.group = Some(*g);
            }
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
            if whole {
                c.trans = c.trans.take().filter(|t| !t.morphs());
            }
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
    pub(super) fn mended(&self, a: &Clip, b: &Clip) -> Option<Clip> {
        let mut one = a.clone();
        one.drop_far_finds();
        one.set_tail(a.len + b.len, self.fps);
        (one.fade_out, one.anim_out, one.cut_after) = (b.fade_out, b.anim_out.clone(), b.cut_after.clone());
        one.moved.iter_mut().for_each(|m| m.join(0, b.len));
        if b.marks.iter().any(|m| m.found) {
            one.marks.extend(b.marks.iter().filter(|m| m.found).map(|m| Marker { t: m.t + a.len, ..m.clone() }));
            one.marks.sort_by_key(|m| m.t);
        }
        for m in b.moved.iter().filter(|m| a.moved.iter().all(|o| o.cut != m.cut)) {
            one.moved.push(m.clone());
            one.moved.last_mut().expect("just now").join(a.len, 0);
        }
        self.gives(&one, a, b).then_some(one)
    }

    /// Does this clip, cut in two, give `a` and `b`? Numbers and groups do not count.
    pub(super) fn gives(&self, one: &Clip, a: &Clip, b: &Clip) -> bool {
        let mut p =
            Project { fps: self.fps, next_id: one.id + 1, tracks: vec![Track::new(TrackKind::Video, String::new())], ..Default::default() };
        p.tracks[0].clips.push(one.clone());
        p.cut(one.id, b.start).is_some() && like(&p.tracks[0].clips[0], a) && like(&p.tracks[0].clips[1], b)
    }
}
