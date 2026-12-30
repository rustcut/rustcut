//! Moving what is said to another place: two parts of the time that lie side by side change places, on all tracks that belong
//! together. Nothing is taken out and put in again, so nobody gets lost, longer or shorter, and what was cut out before goes along
//! with the clip that knows of it.
use super::cutout::Belongs;
use super::spoken::bare;
use super::talk::LOOSE;
use crate::model::*;
use std::collections::HashSet;

const OTHERS: &str = "Someone else is speaking right there, and it would cut into their words. Nothing was moved";
const LOCKED: &str = "Part of this is on a locked track. Unlock it to move the words";

impl Transcript {
    /// Which parts of the time have to change places, from the first frame to the second and from there to the third, so that the
    /// `chosen` words are said right before a word, or right after it. None when they are there already.
    pub fn to_move(
        &self,
        p: &Project,
        chosen: &dyn Fn(usize) -> bool,
        (word, after): (usize, bool),
        level: Level,
    ) -> Result<Option<[i64; 3]>, &'static str> {
        let heard = |i: &usize| self.words[*i].gone.is_none();
        let mine: Vec<usize> = (0..self.words.len()).filter(|i| heard(i) && chosen(*i)).collect();
        let cuts = self.without(p, chosen, true, level);
        let (Some(&(mut a, _)), Some(&(_, mut b))) = (cuts.first(), cuts.last()) else { return Ok(None) };
        let run = |w: &Told| p.find(w.clip).map(|(t, i)| (t, p.goes_through(t, i, i)));
        let alone = |r: (usize, (i64, i64)), but: &dyn Fn(usize) -> bool, part: (f64, f64)| {
            let other = |w: &Told| w.track == r.0 && part.0 < w.middle() && w.middle() < part.1;
            !(0..self.words.len()).any(|i| heard(&i) && !but(i) && other(&self.words[i]))
        };
        // all that is said in a recording goes with its silent ends
        for r in mine.iter().filter_map(|i| run(&self.words[*i])) {
            if alone(r, chosen, (r.1.0 as f64, r.1.1 as f64)) {
                (a, b) = (a.min(r.1.0), b.max(r.1.1));
            }
        }
        let w = &self.words[word];
        let own = run(w).ok_or(LOCKED)?;
        let same = mine.iter().any(|i| run(&self.words[*i]) == Some(own));
        let (first, last) = own.1;
        let part = if after { (w.middle(), last as f64) } else { (first as f64, w.middle()) };
        let to = match () {
            _ if w.gone.is_some() => w.from as i64,
            _ if !same && alone(own, &|_| false, part) => {
                if after {
                    last
                } else {
                    first
                }
            }
            _ => {
                let cuts = self.without(p, &|i| i == word, true, level);
                cuts.first().map_or(first, |c| if after { c.1 } else { c.0 })
            }
        };
        let (parts, between) = if to < a { ([to, a, b], (to, a)) } else { ([a, b, to], (b, to)) };
        let passes = |w: &Told| (between.0 as f64) < w.middle() && w.middle() < between.1 as f64;
        if between.0 >= between.1 || !(0..self.words.len()).any(|i| heard(&i) && !chosen(i) && passes(&self.words[i])) {
            return Ok(None);
        }
        // the same word at the same time is the same voice in another microphone
        let text = |i: usize| p.word(self.words[i].word).map(|w| bare(&w.text));
        let second = p.fps.f64();
        let near = |i: usize, k: usize| (self.words[i].from - self.words[k].from).abs() < second / 2.0 && text(i) == text(k);
        let voices = [Some(w.track), mine.first().map(|i| self.words[*i].track)];
        let own = |i: usize| voices.contains(&Some(self.words[i].track));
        let torn = |i: usize| {
            let w = &self.words[i];
            let inside = |f: &i64| w.from + LOOSE * second < *f as f64 && (*f as f64) < w.to - LOOSE * second;
            !own(i) && parts.iter().any(inside) && !(0..self.words.len()).any(|k| own(k) && heard(&k) && near(i, k))
        };
        if (0..self.words.len()).any(|i| heard(&i) && torn(i)) { Err(OTHERS) } else { Ok(Some(parts)) }
    }
}

impl Project {
    /// The time from `lo` to `mid` and that from `mid` to `hi` change places. Voices, the main track, captions and what is grouped
    /// with them are cut there. A picture goes with the part that it begins in and mostly lies in, a sound with one that it lies in
    /// completely, and music that goes on stays. An error changes nothing.
    pub fn change_places(&mut self, [lo, mid, hi]: [i64; 3]) -> Result<(), &'static str> {
        if lo < 0 || lo >= mid || mid >= hi {
            return Ok(());
        }
        // how far something goes that lies between two frames
        let by = |from: i64, to: i64| match () {
            _ if lo <= from && to <= mid => hi - mid,
            _ if mid <= from && to <= hi => lo - mid,
            _ => 0,
        };
        let linked = self.linked;
        let begins = |c: &Clip| by(c.start, c.start + (c.len + 1) / 2);
        let (voices, own) = (self.voices_on(), self.belongs());
        let main = self.of_kind(TrackKind::Video).first().copied();
        let holds = |(t, track): (usize, &Track)| {
            let whole = track.captions || voices.contains(&t) || Some(t) == main;
            let goes = |c: &Clip| match () {
                _ if whole || c.group.is_some_and(|g| own.groups.contains(&g)) => c.start < hi && c.end() > lo,
                _ => linked && track.kind == TrackKind::Video && begins(c) != 0,
            };
            track.lock && track.clips.iter().any(goes)
        };
        if self.tracks.iter().enumerate().any(holds) {
            return Err(LOCKED);
        }
        self.know_hands();
        self.split_at(&[lo, mid, hi], own);
        for t in (0..self.tracks.len()).filter(|t| self.tracks[*t].captions && !self.tracks[*t].lock).collect::<Vec<_>>() {
            [lo, mid, hi].into_iter().for_each(|at| self.part_caption(t, at));
        }
        let own = self.belongs();
        let (mut away, mut fresh) = (vec![], HashSet::new());
        for (t, track) in self.tracks.iter_mut().enumerate().filter(|(_, t)| !t.lock) {
            let (whole, picture) = (track.captions || own.whole.contains(&t), track.kind == TrackKind::Video);
            let clips = std::mem::take(&mut track.clips);
            let sure: Vec<bool> = clips.iter().map(|c| whole || c.group.is_some_and(|g| own.groups.contains(&g))).collect();
            let each = clips.iter().zip(&sure).map(|(c, sure)| match () {
                _ if !sure && !linked => 0,
                _ if !sure && picture => begins(c),
                _ => by(c.start, c.end()),
            });
            let mut goes: Vec<i64> = each.collect();
            let place = |i: usize, goes: &[i64]| (clips[i].start + goes[i], clips[i].end() + goes[i]);
            // two songs at once are worse than one at its old place
            while let Some(i) = (0..clips.len()).find(|&i| {
                let (a, b) = place(i, &goes);
                let hits = |k: usize| goes[k] == 0 && place(k, &goes).0 < b && place(k, &goes).1 > a;
                !picture && !sure[i] && goes[i] != 0 && (0..clips.len()).any(hits)
            }) {
                goes[i] = 0;
            }
            // those that stay have the first choice, then those that lie completely in what moves
            let mut order: Vec<usize> = (0..clips.len()).collect();
            order.sort_by_key(|&i| (goes[i] != 0, by(clips[i].start, clips[i].end()) != goes[i]));
            let (mut taken, mut seated): (Vec<(i64, i64)>, HashSet<usize>) = (vec![], HashSet::new());
            for i in order {
                let (a, b) = place(i, &goes);
                let at = taken.partition_point(|s| s.1 <= a);
                if taken.get(at).is_none_or(|s| s.0 >= b) {
                    taken.insert(at, (a, b));
                    seated.insert(i);
                }
            }
            for (i, c) in clips.into_iter().enumerate() {
                let mut c = Clip { start: c.start + goes[i], ..c };
                if own.whole.contains(&t) && [lo, lo + hi - mid, hi].contains(&c.start) {
                    if c.seam == Seam::None && c.start > 0 {
                        c.seam = Seam::Soft;
                    }
                    fresh.insert(c.id);
                }
                if seated.contains(&i) { track.clips.push(c) } else { away.push((track.kind, c)) }
            }
            track.sort();
        }
        away.into_iter().for_each(|(kind, c)| self.elsewhere(kind, c, &own));
        self.markers.iter_mut().for_each(|m| m.t += by(m.t, m.t + 1));
        self.markers.sort_by_key(|m| m.t);
        if let Some(t) = main.filter(|_| self.magnetic) {
            self.fill_main(t, &[(lo, hi)]);
        }
        self.pack_main();
        self.anchor();
        self.mend_all(&fresh);
        // or what lies over the main track would be moved a second time
        self.in_place = true;
        Ok(())
    }

    /// On a track that has room, but not between voices: there it would be cut with them from now on.
    fn elsewhere(&mut self, kind: TrackKind, c: Clip, own: &Belongs) {
        let open = |t: &usize| {
            let track = &self.tracks[*t];
            !track.lock && !track.captions && !track.under && !own.whole.contains(t) && track.free(c.start, c.end())
        };
        let t = self.of_kind(kind).into_iter().find(open).unwrap_or_else(|| self.add_track(kind));
        self.tracks[t].clips.push(c);
        self.tracks[t].sort();
    }

    /// Cut a caption between two of its words. Where it only stands on after its last word, or begins before its first one, it is
    /// trimmed.
    fn part_caption(&mut self, t: usize, at: i64) {
        let Some(c) = self.tracks[t].at(at).map(|i| &self.tracks[t].clips[i]).filter(|c| c.start < at) else { return };
        let (id, d) = (c.id, at - c.start);
        let before: Vec<bool> = c.spoken().iter().map(|w| 2 * w.t + w.len <= 2 * d).collect();
        let both = before.contains(&true) && before.contains(&false);
        if both && self.split_caption(id, SplitAt::Frame(at)).is_ok() {
            return;
        }
        let fps = self.fps;
        let c = self.clip_mut(id).expect("it was just there");
        let first = if before.is_empty() || both { 2 * d > c.len } else { before[0] };
        if first {
            c.set_tail(d, fps);
        } else {
            c.shift_head(d, fps);
            c.start = at;
        }
    }
}
