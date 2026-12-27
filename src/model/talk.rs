//! Cutting by what was said. The words belong to their file and count in its time, so nobody who moves, cuts, speeds up or
//! turns a clip has to think of them: where each one is heard on the timeline, and which were cut out, is asked anew.
use super::spoken::{STOPS, ends_with};
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

/// What somebody says in one sound of a file, in its milliseconds. Without words: it was listened to, and nobody speaks.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Talk {
    pub sound: u8,
    pub side: Channel,
    pub words: Arc<Vec<Said>>,
}

/// a word of a file
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct WordId {
    pub media: Id,
    pub talk: usize,
    pub n: usize,
}

/// where a word is that nobody hears any more
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gone {
    /// it came before the first picture of the clip
    Before,
    /// it came after the last one
    After,
}

/// A word on the timeline.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Told {
    pub word: WordId,
    pub track: usize,
    /// the clip that says it, or the one it was cut off from
    pub clip: Id,
    /// In frames of the timeline. For one that is gone: where it would be if its clip was longer.
    pub from: f64,
    pub to: f64,
    pub gone: Option<Gone>,
}

/// All words in the order to read them, and the paragraphs they make.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Transcript {
    pub words: Vec<Told>,
    pub parts: Vec<Range<usize>>,
}

/// How loud a clip is around one of its frames, in dB. None while nobody knows.
pub type Level<'a> = &'a dyn Fn(&Clip, f64) -> Option<f32>;

/// a word in a file or a timeline, in its seconds
#[derive(Clone, Copy)]
struct Spot {
    from: f64,
    to: f64,
    word: WordId,
}
type Known = HashMap<(Id, u8, Channel), Rc<Vec<Spot>>>;

/// more than a day of talking, and a nest of compound clips from a stranger can have billions
const MOST: usize = 200_000;
/// So many seconds beside a clip are shown of what was cut off, or a short piece of a long recording would bring all of it.
const REACH: f64 = 30.0;
/// seconds of silence after which somebody else may have gone on, and after which a new paragraph begins
const BREATH: f64 = 0.7;
const PAUSE: f64 = 1.5;
/// words after which the next sentence begins a new paragraph
const LONG: usize = 60;
/// A cut stays so close to the word, in seconds.
const NEAR: f64 = 0.3;
/// The times of words are off by so much.
const LOOSE: f64 = 0.09;
/// what would be left of a clip and is shorter goes too
const SLIVER: f64 = 0.15;

impl Media {
    /// what was heard in this sound of it, or in all of the sound when nobody listened to one side alone
    pub fn talk(&self, sound: u8, side: Channel) -> Option<usize> {
        let is = |side| self.talks.iter().position(|t| (t.sound, t.side) == (sound, side));
        is(side).or_else(|| is(Channel::Both))
    }

    pub(super) fn tidy_talks(&mut self) {
        self.talks.truncate(TALKS_MOST.most);
        let mut seen = vec![];
        self.talks.retain(|t| t.sound < 64 && !seen.contains(&(t.sound, t.side)) && (seen.push((t.sound, t.side)), true).1);
        let far = (MOST_SECONDS * 1000.0) as i64;
        for t in &mut self.talks {
            let fine = |w: &Said| (0..=far).contains(&w.start) && (w.start + 1..=far).contains(&w.end) && w.sure <= 100;
            if t.words.len() <= WORDS_MOST.most
                && t.words.iter().all(|w| fine(w) && w.text.len() <= 400)
                && t.words.is_sorted_by_key(|w| w.start)
            {
                continue;
            }
            let words = Arc::make_mut(&mut t.words);
            words.retain(|w| w.text.len() <= 400);
            words.iter_mut().for_each(|w| {
                w.start = w.start.clamp(0, far - 1);
                (w.end, w.sure) = (w.end.clamp(w.start + 1, far), w.sure.min(100));
            });
            words.sort_by_key(|w| w.start);
            words.truncate(WORDS_MOST.most);
        }
    }
}

impl Told {
    fn middle(&self) -> f64 {
        (self.from + self.to) / 2.0
    }
}

impl Project {
    pub fn word(&self, w: WordId) -> Option<&Said> {
        self.media(w.media)?.talks.get(w.talk)?.words.get(w.n)
    }

    /// Somebody corrects what was understood. Only the text changes.
    pub fn correct(&mut self, w: WordId, text: &str) {
        let talk = self.media.iter_mut().find(|m| m.id == w.media).and_then(|m| m.talks.get_mut(w.talk));
        let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(100).collect();
        if let Some(t) = talk.filter(|t| !text.is_empty() && w.n < t.words.len()) {
            let word = &mut Arc::make_mut(&mut t.words)[w.n];
            (word.text, word.sure) = (text, 100);
        }
    }

    fn spots(&self, m: &Media, sound: u8, side: Channel, known: &mut Known) -> Rc<Vec<Spot>> {
        // every sound of a timeline is its mix
        let key = if m.is_line() { (m.id, 0, Channel::Both) } else { (m.id, sound, side) };
        if let Some(k) = known.get(&key) {
            return k.clone();
        }
        known.insert(key, Rc::default());
        let mut all = vec![];
        if let Some(line) = &m.line {
            let fps = line.0.fps;
            for c in line.0.tracks.iter().filter(|t| !t.mute).flat_map(|t| &t.clips) {
                if all.len() > MOST {
                    break;
                }
                let inside = |w: &(f64, f64, WordId)| (0.0..c.len as f64).contains(&((w.0 + w.1) / 2.0));
                let secs = |t: f64| (c.start as f64 + t.clamp(0.0, c.len as f64)) / fps.f64();
                let words = self.words_on(c, fps, (0.0, 0.0), known).into_iter().filter(inside);
                all.extend(words.map(|(a, b, word)| Spot { from: secs(a), to: secs(b), word }));
            }
            all.sort_by(|a, b| (a.from + a.to).total_cmp(&(b.from + b.to)));
        } else if let Some(talk) = m.talk(sound, side) {
            let secs = |ms: i64| ms as f64 / 1000.0;
            let words = m.talks[talk].words.iter().enumerate();
            all.extend(words.map(|(n, w)| Spot { from: secs(w.start), to: secs(w.end), word: WordId { media: m.id, talk, n } }));
            all.sort_by(|a, b| (a.from + a.to).total_cmp(&(b.from + b.to)));
        }
        let all = Rc::new(all);
        known.insert(key, all.clone());
        all
    }

    /// The words of a clip in its frames, and those up to so many seconds of its file before and after them.
    fn words_on(&self, c: &Clip, fps: Fps, reach: (f64, f64), known: &mut Known) -> Vec<(f64, f64, WordId)> {
        let Some(m) = self.media_of(c).filter(|_| self.sounds(c)) else { return vec![] };
        let all = self.spots(m, c.sound, c.side, known);
        let middle = |s: &Spot| (s.from + s.to) / 2.0;
        let mut out: Vec<_> = if c.remapped() {
            let at: Vec<f64> = all.iter().map(middle).collect();
            let long = |i: usize, k: f64| (all[i].to - all[i].from) / 2.0 * fps.f64() / c.rate(k, fps).abs().max(0.01);
            c.when(&at, fps).into_iter().map(|(i, k)| (k - long(i, k), k + long(i, k), all[i].word)).collect()
        } else {
            let (a, b) = c.part(fps);
            let (low, high) = if c.reverse { (reach.1, reach.0) } else { reach };
            let part = all.partition_point(|s| middle(s) < a - low)..all.partition_point(|s| middle(s) <= b + high);
            let on = |s: &Spot| {
                let (x, y) = (c.frame_at(s.from, fps)?, c.frame_at(s.to, fps)?);
                Some((x.min(y), x.max(y), s.word))
            };
            all[part].iter().filter_map(on).collect()
        };
        out.sort_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1)));
        out
    }

    /// Everything that is said on the open timeline, and what was cut out of it.
    pub fn transcript(&self) -> Transcript {
        let (mut known, mut seen, mut twice) = (Known::new(), HashSet::new(), HashSet::new());
        let mut all: Vec<(usize, Vec<Told>)> = vec![];
        for (track, t) in self.tracks.iter().enumerate().filter(|(_, t)| !t.mute) {
            for (i, c) in t.clips.iter().enumerate() {
                let (start, len) = (c.start as f64, c.len as f64);
                // What nobody hears any more belongs to the clip before it, as far as the next one goes on with the same file.
                let far = |o: Option<&Clip>, after| o.and_then(|o| self.apart(c, o, after)).map_or(REACH, |x| x.0.min(REACH));
                let reach = (far(i.checked_sub(1).map(|k| &t.clips[k]), false), far(t.clips.get(i + 1), true));
                let words = self.words_on(c, self.fps, reach, &mut known).into_iter().map(|(a, b, word)| {
                    let mid = (a + b) / 2.0;
                    let gone = if mid < 0.0 { Some(Gone::Before) } else { (mid >= len).then_some(Gone::After) };
                    let edge = |t: f64| start + if gone.is_none() { t.clamp(0.0, len) } else { t };
                    Told { word, track, clip: c.id, from: edge(a), to: edge(b), gone }
                });
                // the two sides of one recording can be on two tracks
                let words: Vec<Told> =
                    words.filter(|w| w.gone.is_some() || twice.insert((w.word, (w.middle() / 2.0).round() as i64))).collect();
                seen.extend(words.iter().filter(|w| w.gone.is_none()).map(|w| w.word));
                if !words.is_empty() {
                    all.push((track, words));
                }
            }
        }
        let mut tracks: Vec<Vec<Told>> = vec![vec![]; self.tracks.len()];
        for (track, words) in all {
            let of = |g: Option<Gone>| words.iter().copied().filter(move |w| w.gone == g);
            let before: Vec<Told> = of(Some(Gone::Before)).collect();
            let mut before: Vec<Told> = before.into_iter().rev().take_while(|w| seen.insert(w.word)).collect();
            before.reverse();
            let after: Vec<Told> = of(Some(Gone::After)).take_while(|w| seen.insert(w.word)).collect();
            tracks[track].extend(before.into_iter().chain(of(None)).chain(after));
        }
        self.paragraphs(tracks)
    }

    /// What is missing of the file between `c` and `o`, the clip after or before it: in seconds of the file, and in frames of `c`.
    /// None when that is another recording, or not further on in this one.
    fn apart(&self, c: &Clip, o: &Clip, after: bool) -> Option<(f64, f64)> {
        let same = c.kind == o.kind && (c.sound, c.reverse, c.freeze) == (o.sound, o.reverse, o.freeze) && !c.remapped() && !o.remapped();
        let at = o.moment(if after { 0.0 } else { o.len as f64 }, self.fps);
        let end = if after { c.len as f64 } else { 0.0 };
        let frames = (c.frame_at(at, self.fps).filter(|_| same)? - end) * if after { 1.0 } else { -1.0 };
        (frames >= -0.5).then(|| ((at - c.moment(end, self.fps)).abs(), frames.max(0.0)))
    }

    fn paragraphs(&self, tracks: Vec<Vec<Told>>) -> Transcript {
        let second = self.fps.f64();
        let media: HashMap<Id, &Media> = self.media.iter().map(|m| (m.id, m)).collect();
        let stops = |w: &Told| {
            let said = media.get(&w.word.media).and_then(|m| m.talks.get(w.word.talk)?.words.get(w.word.n));
            said.is_some_and(|s| ends_with(&s.text, STOPS))
        };
        // some write no full stops
        let full = |n: usize, last: &Told| n >= LONG && stops(last) || n >= 3 * LONG;
        // one that is gone stands at the edge it was cut off from
        let edges: HashMap<Id, (i64, i64)> = self.tracks.iter().flat_map(|t| &t.clips).map(|c| (c.id, (c.start, c.end()))).collect();
        let place = |w: &Told| match (w.gone, edges.get(&w.clip)) {
            (Some(Gone::Before), Some(c)) => (c.0 as f64, c.0 as f64),
            (Some(Gone::After), Some(c)) => (c.1 as f64, c.1 as f64),
            _ => (w.from, w.to),
        };
        // What was between two words in their file counts too, or the text would flow together once its pauses are cut. Another
        // recording is always a new paragraph.
        let paused = |a: &Told, b: &Told, now: f64| {
            if a.word.media != b.word.media {
                return f64::MAX;
            }
            let near = a.word.talk == b.word.talk && a.word.n.abs_diff(b.word.n) == 1;
            let (first, next) = if a.word.n < b.word.n { (a, b) } else { (b, a) };
            let own = self.word(first.word).zip(self.word(next.word)).filter(|_| near);
            now.max(own.map_or(0.0, |(x, y)| (y.start - x.end) as f64 / 1000.0 * second))
        };
        struct Phrase {
            from: f64,
            to: f64,
            words: Vec<Told>,
        }
        let mut all: Vec<Phrase> = vec![];
        for words in tracks {
            let mut open = false;
            for w in words {
                let (from, to) = place(&w);
                match all.last_mut().filter(|p| {
                    let last = &p.words[p.words.len() - 1];
                    open && paused(last, &w, from - p.to) < BREATH * second && !full(p.words.len(), last)
                }) {
                    Some(p) => {
                        p.to = p.to.max(to);
                        p.words.push(w);
                    }
                    None => all.push(Phrase { from, to, words: vec![w] }),
                }
                open = true;
            }
        }
        all.sort_by(|a, b| a.from.total_cmp(&b.from));
        let mut out = Transcript::default();
        let mut to = f64::MIN;
        for p in all {
            let goes_on = out.parts.last().is_some_and(|l| {
                let last = &out.words[l.end - 1];
                let full = full(l.len(), last);
                last.track == p.words[0].track && paused(last, &p.words[0], p.from - to) < PAUSE * second && !full
            });
            let from = out.words.len();
            out.words.extend(p.words);
            let end = out.words.len();
            match out.parts.last_mut().filter(|_| goes_on) {
                Some(l) => l.end = end,
                None => out.parts.push(from..end),
            }
            to = to.max(p.to);
        }
        out
    }
}

/// a stretch without words that are still there, between two that are
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pause {
    /// places of the two in the transcript
    pub after: usize,
    pub before: usize,
    pub secs: f64,
    /// nothing is heard in it, as far as one knows
    pub quiet: bool,
}

impl Transcript {
    /// The heard words of each track in order, by their place in the list.
    pub(super) fn lanes(&self) -> Vec<Vec<usize>> {
        let mut out: Vec<Vec<usize>> = vec![];
        for (i, w) in self.words.iter().enumerate().filter(|(_, w)| w.gone.is_none()) {
            out.resize(out.len().max(w.track + 1), vec![]);
            out[w.track].push(i);
        }
        out.iter_mut().for_each(|l| l.sort_by(|a, b| self.words[*a].from.total_cmp(&self.words[*b].from)));
        out
    }

    pub fn tracks(&self) -> BTreeSet<usize> {
        self.words.iter().map(|w| w.track).collect()
    }

    /// The parts of the timeline to take out so that the words `out` says are gone. Each cut goes into the quietest frame between
    /// two words, close to the one that goes: a long pause around it stays.
    pub fn without(&self, p: &Project, out: &dyn Fn(usize) -> bool, level: Level) -> Vec<(i64, i64)> {
        let f = |secs: f64| secs * p.fps.f64();
        let mut cuts = vec![];
        for lane in self.lanes() {
            let mut i = 0;
            while i < lane.len() {
                if !out(lane[i]) {
                    i += 1;
                    continue;
                }
                let from = i;
                while i < lane.len() && out(lane[i]) {
                    i += 1;
                }
                let (a, b) = (&self.words[lane[from]], &self.words[lane[i - 1]]);
                let (Some(x), Some(y)) = (p.clip(a.clip), p.clip(b.clip)) else { continue };
                let low = from.checked_sub(1).map(|k| &self.words[lane[k]]).filter(|w| w.clip == a.clip);
                let high = lane.get(i).map(|k| &self.words[*k]).filter(|w| w.clip == b.clip);
                let (before, after) = (low.map_or(x.start as f64, |w| w.to), high.map_or(y.end() as f64, |w| w.from));

                let gap = (a.from - before).max(0.0);
                let window =
                    ((a.from - gap.min(f(2.0 * NEAR)) - f(LOOSE)).max(low.map_or(x.start as f64, Told::middle)), a.from + f(LOOSE));
                let window = (window.0, window.1.min(a.middle()));
                let mut start = quietest(x, window, a.from - (gap / 2.0).min(f(NEAR)), f(NEAR), level);
                let gap = (after - b.to).max(0.0);
                let window = (b.to - f(LOOSE), (b.to + gap.min(f(2.0 * NEAR)) + f(LOOSE)).min(high.map_or(y.end() as f64, Told::middle)));
                let window = (window.0.max(b.middle()), window.1);
                let mut end = quietest(y, window, b.to + (gap / 2.0).min(f(NEAR)), f(NEAR), level);
                if low.is_none() && ((start - x.start) as f64) < f(SLIVER) {
                    start = x.start;
                }
                if high.is_none() && ((y.end() - end) as f64) < f(SLIVER) {
                    end = y.end();
                }
                end = end.max(start + 1).min(y.end().max(start + 1));
                cuts.push((start, end));
            }
        }
        in_order(cuts)
    }

    /// The pauses longer than `longer` seconds, as if the words `out` says were gone already. One in which another voice speaks
    /// or another clip begins is none.
    pub fn pauses(&self, p: &Project, out: &dyn Fn(usize) -> bool, longer: f64, level: Level) -> Vec<Pause> {
        let mut heard: Vec<usize> = (0..self.words.len()).filter(|&i| self.words[i].gone.is_none()).collect();
        heard.sort_by(|a, b| self.words[*a].from.total_cmp(&self.words[*b].from));
        // a voice is as loud as most of its words
        let some = heard.iter().step_by((heard.len() / 200).max(1)).map(|&i| &self.words[i]);
        let mut voice: Vec<f32> = some.filter_map(|w| loud(p, w, w.middle(), level)).collect();
        voice.sort_by(f32::total_cmp);
        let voice = voice.get(voice.len() / 2).copied();
        let (mut last, mut between, mut all) = (None, vec![], vec![]);
        for i in heard {
            let b = &self.words[i];
            if out(i) {
                between.push((i, b));
                continue;
            }
            let was = last.replace(i);
            let gone = std::mem::take(&mut between);
            // what comes after the first words when they go was a pause as well
            let Some(was) = was.or(gone.last().map(|w| w.0)) else { continue };
            let a: &Told = &self.words[was];
            if a.to > b.to {
                last = Some(was);
            }
            let secs = (b.from - a.to) / p.fps.f64();
            if secs <= longer || !self.goes_on(p, a, b) {
                continue;
            }
            let steps = (secs * 20.0) as usize;
            let part = (3..steps.saturating_sub(2)).map(|s| a.to + (b.from - a.to) * s as f64 / steps as f64);
            let part = part.filter(|t| !gone.iter().any(|(_, w)| w.from - 3.0 <= *t && *t <= w.to + 3.0));
            let heard = |t: f64| loud(p, a, t, level).or_else(|| loud(p, b, t, level));
            let quiet = voice.is_none_or(|v| part.filter_map(heard).all(|l| l < v - 14.0));
            all.push(Pause { after: was, before: i, secs, quiet });
        }
        all
    }

    /// both in one piece of a recording, or in pieces of it that touch
    fn goes_on(&self, p: &Project, a: &Told, b: &Told) -> bool {
        if a.clip == b.clip {
            return true;
        }
        let (Some((t, i)), Some((u, k))) = (p.find(a.clip), p.find(b.clip)) else { return false };
        let clips = &p.tracks[t].clips;
        t == u && i < k && clips[i..=k].windows(2).all(|w| w[0].kind == w[1].kind && w[0].end() == w[1].start)
    }

    /// what to take out of a pause so that `keep` seconds are left
    pub fn shorten(&self, p: &Project, pause: &Pause, keep: f64, level: Level) -> Option<(i64, i64)> {
        let (a, b) = (&self.words[pause.after], &self.words[pause.before]);
        let (x, y) = (p.clip(a.clip)?, p.clip(b.clip)?);
        let (half, slack) = (keep * p.fps.f64() / 2.0, 0.05 * p.fps.f64());
        let (from, to) = (a.to + half, b.from - half);
        let start = quietest(x, (from - slack, from + slack), from, slack * 4.0, level);
        let end = quietest(y, (to - slack, to + slack), to, slack * 4.0, level);
        (end > start).then_some((start, end))
    }
}

/// how loud the clip of a word is at a frame of the timeline
fn loud(p: &Project, w: &Told, t: f64, level: Level) -> Option<f32> {
    let c = p.clip(w.clip)?;
    (c.start as f64..c.end() as f64).contains(&t).then(|| level(c, t - c.start as f64)).flatten()
}

/// The frame between two others at which a clip is quietest. Of several that are alike the one closest to `want`.
fn quietest(c: &Clip, (low, high): (f64, f64), want: f64, near: f64, level: Level) -> i64 {
    let cost = |t: i64| {
        let k = (t - c.start) as f64;
        let level = level(c, k).unwrap_or(-60.0).max(-60.0) as f64;
        level + 9.0 * (t as f64 - want).abs() / near
    };
    let all = low.ceil() as i64..=high.floor() as i64;
    all.min_by(|a, b| cost(*a).total_cmp(&cost(*b))).unwrap_or(want.round() as i64)
}

/// sorted, and those that touch as one
pub fn in_order(mut all: Vec<(i64, i64)>) -> Vec<(i64, i64)> {
    all.retain(|r| r.0 < r.1);
    all.sort();
    let mut out: Vec<(i64, i64)> = vec![];
    for r in all {
        match out.last_mut().filter(|l| l.1 >= r.0) {
            Some(l) => l.1 = l.1.max(r.1),
            None => out.push(r),
        }
    }
    out
}

impl Project {
    /// The tracks that are cut together with the voices on `on`: the main one, and what is grouped with a clip on any of them.
    fn together(&self, on: &BTreeSet<usize>) -> BTreeSet<usize> {
        let mut all = on.clone();
        all.extend(self.of_kind(TrackKind::Video).first());
        loop {
            let groups: HashSet<Id> =
                all.iter().filter_map(|&t| self.tracks.get(t)).flat_map(|t| &t.clips).filter_map(|c| c.group).collect();
            let joins = |t: &Track| t.clips.iter().any(|c| c.group.is_some_and(|g| groups.contains(&g)));
            let more: BTreeSet<usize> = (0..self.tracks.len()).filter(|t| all.contains(t) || joins(&self.tracks[*t])).collect();
            if more == all {
                break;
            }
            all = more;
        }
        all.retain(|&t| self.tracks.get(t).is_some_and(|t| !t.lock));
        all
    }

    fn split_across(&mut self, on: &BTreeSet<usize>, at: i64) {
        for &t in on {
            let across = self.tracks[t].at(at).map(|i| &self.tracks[t].clips[i]).filter(|c| c.start < at).map(|c| c.id);
            across.and_then(|id| self.split(id, at));
        }
    }

    /// Take these parts of the time out of the voices on the tracks `on` and of all that belongs to them, and close the gaps.
    /// What sits on the main track moves along as after every other edit, and captions lose the words that went.
    /// `ranges` as `in_order` gives them.
    pub fn cut_out(&mut self, ranges: &[(i64, i64)], on: &BTreeSet<usize>) {
        let on = self.together(on);
        ranges.iter().flat_map(|r| [r.0, r.1]).for_each(|at| self.split_across(&on, at));
        let before = self.clone();
        let mut sum = 0;
        let sums: Vec<(i64, i64, i64)> = ranges
            .iter()
            .map(|&(a, b)| {
                (a, b, {
                    sum += b - a;
                    sum - (b - a)
                })
            })
            .collect();
        // where a frame is afterwards, and whether it is gone
        let to = |t: i64| match sums.partition_point(|r| r.0 <= t).checked_sub(1).map(|i| sums[i]) {
            Some((a, b, gone)) if t < b => (a - gone, true),
            Some((a, b, gone)) => (t - (b - a) - gone, false),
            None => (t, false),
        };
        for &t in &on {
            // the transition into a clip that lost its first words
            let mut turn: Option<(i64, Trans)> = None;
            self.tracks[t].clips.retain_mut(|c| {
                let gone;
                (c.start, gone) = to(c.start);
                if gone {
                    turn = turn.take().or(c.trans.take().map(|t| (c.start, t)));
                } else if let Some((_, t)) = turn.take().filter(|t| t.0 == c.start) {
                    c.trans = c.trans.take().or(Some(t));
                }
                !gone
            });
        }
        let fps = self.fps;
        let captions = self.tracks.iter_mut().enumerate().filter(|(t, tr)| tr.captions && !tr.lock && !on.contains(t));
        captions.for_each(|(_, t)| t.clips.retain_mut(|c| c.lose(&to, fps)));
        self.follow_main(&before);
        self.pack_main();
    }

    /// Words that were cut out come back, all of a stretch or some of it.
    pub fn bring_back(&mut self, told: &Transcript, back: &dyn Fn(usize) -> bool, level: Level) {
        let (on, second) = (told.tracks(), self.fps.f64());
        let mut i = 0;
        let mut stretches = vec![];
        while i < told.words.len() {
            let w = told.words[i];
            let same = |o: &Told| w.gone.is_some() && (o.clip, o.gone) == (w.clip, w.gone);
            let end = i + told.words[i..].iter().take_while(|o| same(o)).count().max(1);
            if (i..end).any(back) {
                stretches.push(i..end);
            }
            i = end;
        }
        // from the last to the first, so that the places of the others stay right
        stretches.sort_by(|a, b| told.words[b.start].from.total_cmp(&told.words[a.start].from));
        let mut not = HashSet::new();
        for s in stretches {
            let (id, after) = (told.words[s.start].clip, told.words[s.start].gone == Some(Gone::After));
            let Some((t, i)) = self.edit(id) else { continue };
            let clips = &self.tracks[t].clips;
            let c = &clips[i];
            let (start, end) = (c.start as f64, c.end() as f64);
            let other = if after { clips.get(i + 1) } else { i.checked_sub(1).map(|k| &clips[k]) };
            let limit = other.and_then(|o| self.apart(c, o, after));
            let wanted = s.clone().filter(|i| back(*i)).map(|i| &told.words[i]);
            let far = wanted.map(|w| if after { w.to - end } else { start - w.from }).fold(0.0, f64::max);
            // half of the pause behind it comes too
            let rest = s.clone().filter(|i| !back(*i)).map(|i| &told.words[i]);
            let rest = rest.map(|w| if after { w.from - end } else { start - w.to }).filter(|x| *x >= far).fold(f64::MAX, f64::min);
            // more can be gone there than is shown
            let whole = limit.filter(|x| rest == f64::MAX && x.0 <= REACH).map(|x| x.1);
            let n = whole.unwrap_or_else(|| far + ((rest.min(limit.map_or(f64::MAX, |x| x.1)) - far) / 2.0).clamp(0.0, NEAR * second));
            self.give_back(id, after, n.round() as i64, &on);
            not.extend(s.filter(|i| !back(*i)).map(|i| told.words[i].word));
        }
        // the ones between those that were asked for go again
        if !not.is_empty() {
            let now = self.transcript();
            let cuts = now.without(self, &|i| not.contains(&now.words[i].word), level);
            self.cut_out(&cuts, &on);
        }
    }

    /// `n` more frames of its file at the end or at the start of a clip. All that is cut together gets them too.
    fn give_back(&mut self, id: Id, after: bool, n: i64, on: &BTreeSet<usize>) {
        let (Some(c), on, fps) = (self.clip(id), self.together(on), self.fps) else { return };
        let at = if after { c.end() } else { c.start };
        let own = self.find(id).map_or(0, |f| f.0);
        if n <= 0 || !on.contains(&own) {
            return;
        }
        self.split_across(&on, at);
        let before = self.clone();
        let mut longer = vec![];
        for &t in &on {
            let clips = &self.tracks[t].clips;
            let ends = clips.iter().position(|c| c.end() == at);
            let begins = clips.iter().position(|c| c.start == at);
            let front = !after && begins.is_some();
            let one = if front { begins } else { ends };
            let room = one.map_or(0, |i| if front { self.room(&clips[i]).0 } else { self.room(&clips[i]).1 }).min(n);
            let clips = &mut self.tracks[t].clips;
            for (i, c) in clips.iter_mut().enumerate().filter(|(_, c)| c.start >= at) {
                c.start += if front && Some(i) == one { n - room } else { n };
            }
            if let Some(c) = one.map(|i| &mut clips[i]) {
                if front {
                    c.shift_head(-room, fps)
                } else {
                    c.set_tail(c.len + room, fps)
                }
                longer.push(c.id);
            }
        }
        for (t, track) in self.tracks.iter_mut().enumerate().filter(|(_, t)| t.captions && !t.lock) {
            for c in track.clips.iter_mut().filter(|_| !on.contains(&t)) {
                if c.start >= at {
                    c.start += n;
                } else if c.end() > at {
                    let k = at - c.start;
                    c.set_tail(c.len + n, fps);
                    c.retime(|w| w.t += if w.t >= k { n } else { 0 });
                }
            }
        }
        self.follow_main(&before);
        self.pack_main();
        for id in longer {
            self.heal(id, false);
            self.heal(id, true);
        }
    }

    /// Take away a cut that nobody can see any more.
    fn heal(&mut self, id: Id, before: bool) {
        let Some((t, i)) = self.edit(id) else { return };
        let i = if before { i.checked_sub(1) } else { Some(i) };
        if let Some(i) = i.filter(|i| self.tracks[t].clips.get(i + 1).is_some_and(|b| self.goes_on(&self.tracks[t].clips[*i], b))) {
            self.join_exactly(t, i);
        }
    }
}

impl Clip {
    /// A caption after parts of the time were taken out: `to` says where a frame is then, and whether it is gone. False when
    /// nothing is left of it.
    fn lose(&mut self, to: &dyn Fn(i64) -> (i64, bool), fps: Fps) -> bool {
        let (start, end) = (to(self.start).0, to(self.end()).0);
        if end <= start {
            return false;
        }
        let was = self.start;
        if !self.said.is_empty() && end - start < self.len {
            let gone = |t: i64, len: i64| to(was + t + len / 2).1;
            let mut text = self.words().unwrap_or("").to_string();
            let out: Vec<Range<usize>> = self.spoken().into_iter().filter(|w| gone(w.t, w.len)).map(|w| w.at).collect();
            if !out.is_empty() {
                out.into_iter().rev().for_each(|r| text.replace_range(r, ""));
                let lines = text.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "));
                let text = lines.filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
                if words_of(&text).is_empty() {
                    return false;
                }
                self.write(text);
                self.said = self.said.iter().filter(|w| !gone(w.t, w.len)).cloned().collect();
            }
        }
        self.retime(|w| {
            let (a, b) = (to(was + w.t).0, to(was + w.t + w.len).0);
            (w.t, w.len) = (a - start, b - a);
        });
        self.start = start;
        if end - start != self.len {
            self.set_tail(end - start, fps);
        }
        true
    }
}
