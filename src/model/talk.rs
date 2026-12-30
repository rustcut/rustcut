//! Cutting by what was said. The words belong to their file and count in its time, so nobody who moves, cuts, speeds up or
//! turns a clip has to think of them: where each one is heard on the timeline, and which were cut out, is asked anew.
use super::cutout::Return;
use super::spoken::{STOPS, bare, ends_with};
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
    /// from when to when a beep is heard instead, see beep.rs
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<(i64, i64)>,
}

/// a word of a file
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct WordId {
    pub media: Id,
    pub talk: usize,
    pub n: usize,
}

/// where a word is that was cut out
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Gone {
    /// after the clip that knows of it, or before it
    pub after: bool,
    /// from when to when, in frames of all that is missing there
    from: f64,
    to: f64,
    /// its middle, which counts when only a part of it is there
    middle: f64,
}

/// A word on the timeline.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Told {
    pub word: WordId,
    pub track: usize,
    /// the clip that says it, or the one beside which it was cut out
    pub clip: Id,
    /// in frames of the timeline, both are the place of the cut for one that is gone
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
/// seconds of silence after which somebody else may have gone on, and after which a new paragraph begins
const BREATH: f64 = 0.7;
const PAUSE: f64 = 1.5;
/// words after which the next sentence begins a new paragraph
const LONG: usize = 60;
/// A cut stays so close to the word, in seconds.
const NEAR: f64 = 0.3;
/// The times of words are off by so much.
pub(super) const LOOSE: f64 = 0.09;
/// so much sums of seconds and frames are off by
const TIE: f64 = 1e-6;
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
            t.tidy_hidden(far);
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
    pub(super) fn middle(&self) -> f64 {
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

    /// Do this to all that was heard in any file. Gives how many words are others now.
    pub fn in_all_talks(&mut self, change: &dyn Fn(&mut Vec<Said>)) -> usize {
        let mut count = 0;
        for t in self.media.iter_mut().flat_map(|m| &mut m.talks) {
            let mut words = t.words.to_vec();
            change(&mut words);
            if words != *t.words {
                count += words.iter().zip(t.words.iter()).filter(|w| w.0.text != w.1.text).count();
                t.words = Arc::new(words);
            }
        }
        count
    }

    /// The same for each word of the captions, None leaves it. Gives how many are others now.
    pub fn in_captions(&mut self, change: &dyn Fn(&str) -> Option<String>) -> usize {
        let mut count = 0;
        for c in self.tracks.iter_mut().filter(|t| t.captions && !t.lock).flat_map(|t| &mut t.clips) {
            let Some(mut text) = c.words().map(String::from) else { continue };
            let new: Vec<_> = words_of(&text).into_iter().filter_map(|r| Some((r.clone(), change(&text[r])?))).collect();
            if new.is_empty() {
                continue;
            }
            count += new.len();
            new.into_iter().rev().for_each(|(r, w)| text.replace_range(r, &w));
            c.write(text);
        }
        count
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
                let secs = |t: f64| (c.start as f64 + t.clamp(0.0, c.len as f64)) / fps.f64();
                let words = self.words_on(c, fps, known).into_iter();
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

    /// The words of a clip in its frames. The first and the last can reach over its ends.
    fn words_on(&self, c: &Clip, fps: Fps, known: &mut Known) -> Vec<(f64, f64, WordId)> {
        let Some(m) = self.media_of(c).filter(|_| self.sounds(c)) else { return vec![] };
        let all = self.spots(m, c.sound, c.side, known);
        let middle = |s: &Spot| (s.from + s.to) / 2.0;
        let mut out: Vec<_> = if c.remapped() {
            let at: Vec<f64> = all.iter().map(middle).collect();
            let long = |i: usize, k: f64| (all[i].to - all[i].from) / 2.0 * fps.f64() / c.rate(k, fps).abs().max(0.01);
            c.when(&at, fps).into_iter().map(|(i, k)| (k - long(i, k), k + long(i, k), all[i].word)).collect()
        } else {
            let (a, b) = c.part(fps);
            let part = all.partition_point(|s| middle(s) < a - TIE)..all.partition_point(|s| middle(s) <= b);
            let on = |s: &Spot| {
                let (x, y) = (c.frame_at(s.from, fps)?, c.frame_at(s.to, fps)?);
                Some((x.min(y), x.max(y), s.word))
            };
            all[part].iter().filter_map(on).collect()
        };
        for w in &mut out {
            let k = (w.0 + w.1) / 2.0;
            // one right at a cut belongs to what comes after it, on both sides of the cut
            let off = k.round() - k;
            if off > 0.0 && off < TIE {
                (w.0, w.1) = (w.0 + 2.0 * off, w.1 + 2.0 * off);
            }
        }
        out.retain(|w| (0.0..c.len as f64).contains(&((w.0 + w.1) / 2.0)));
        out.sort_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1)));
        out
    }

    /// The tracks with a voice whose words are known, also those that are switched off right now: they must not lose their place. One
    /// whose words were all cut out still is one, or what else lies on it would stay behind.
    pub(super) fn voices_on(&self) -> BTreeSet<usize> {
        let mut known = Known::new();
        let mut speaks = |t: &Track| {
            let mut files = t.clips.iter().filter(|c| self.sounds(c)).filter_map(|c| Some((self.media_of(c)?, c.sound, c.side)));
            files.any(|(m, sound, side)| (m.is_line() || !m.talks.is_empty()) && !self.spots(m, sound, side, &mut known).is_empty())
        };
        let silent: BTreeSet<Id> = self.bin.iter().flat_map(|b| &b.0.tracks).filter(|t| speaks(t)).map(|t| t.id).collect();
        let had = |t: &Track| t.id != 0 && silent.contains(&t.id);
        (0..self.tracks.len()).filter(|&t| had(&self.tracks[t]) || speaks(&self.tracks[t])).collect()
    }

    /// The words in the bin by the time of their middle, with the track they were on.
    fn thrown(&self, known: &mut Known) -> Vec<(f64, Spot, &Track)> {
        let mut all = vec![];
        for (t, c) in self.bin.iter().flat_map(|b| &b.0.tracks).flat_map(|t| t.clips.iter().map(move |c| (t, c))) {
            let edge = |k: f64| c.start as f64 + k.clamp(0.0, c.len as f64);
            let words = self.words_on(c, self.fps, known).into_iter();
            // rounded up it would count to the next clip
            let middle = |a: f64, b: f64| (c.start as f64 + (a + b) / 2.0).min(c.end() as f64 - 1e-3);
            all.extend(words.map(|(a, b, word)| (middle(a, b), Spot { from: edge(a), to: edge(b), word }, t)));
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all
    }

    /// Everything that is said on the open timeline, and what was cut out of it.
    pub fn transcript(&self) -> Transcript {
        let (mut known, mut twice) = (Known::new(), HashSet::new());
        let thrown = self.thrown(&mut known);
        let by_number: HashMap<Id, usize> = self.tracks.iter().enumerate().filter(|(_, t)| t.id != 0).map(|(n, t)| (t.id, n)).collect();
        let mut tracks: Vec<Vec<Told>> = vec![vec![]; self.tracks.len()];
        let mut count = 0;
        for (track, t) in self.tracks.iter().enumerate() {
            for (i, c) in t.clips.iter().enumerate() {
                for (after, missing) in [(false, &c.cut_before), (true, &c.cut_after)] {
                    let (mut before, at) = (0, if after { c.end() } else { c.start });
                    let mut here = HashSet::new();
                    // who gets something back there, each track by its number
                    let mut wants: HashMap<Id, Option<usize>> = HashMap::new();
                    for &(from, len) in missing {
                        if count > MOST {
                            break;
                        }
                        let (a, b) = (from as f64, (from + len) as f64);
                        let part = thrown.partition_point(|w| w.0 < a)..thrown.partition_point(|w| w.0 < b);
                        for &(middle, Spot { from, to, word }, lost) in &thrown[part] {
                            let track = wants.entry(lost.id).or_insert_with(|| {
                                let own = by_number.get(&lost.id).copied().filter(|t| !self.tracks[*t].mute)?;
                                (own == track || self.wants(own, lost, missing, at)).then_some(own)
                            });
                            let Some(track) = track.filter(|_| count <= MOST && here.insert(word)) else { continue };
                            let inside = |t: f64| (t.clamp(a, b) - a) + before as f64;
                            let gone = Some(Gone { after, from: inside(from), to: inside(to), middle: inside(middle) });
                            tracks[track].push(Told { word, track, clip: c.id, from: at as f64, to: at as f64, gone });
                            count += 1;
                        }
                        before += len;
                    }
                }
                if t.mute || count > MOST {
                    continue;
                }
                // a word goes on over a cut that changes nothing
                let on = |o: Option<&Clip>, f: &dyn Fn(&Clip) -> bool| o.filter(|o| f(o)).map_or(0.0, |o| o.len as f64);
                let low = -on(i.checked_sub(1).map(|k| &t.clips[k]), &|o| self.goes_on(o, c));
                let high = c.len as f64 + on(t.clips.get(i + 1), &|o| self.goes_on(c, o));
                let edge = |k: f64| c.start as f64 + k.clamp(low, high);
                for (a, b, word) in self.words_on(c, self.fps, &mut known) {
                    let told = Told { word, track, clip: c.id, from: edge(a), to: edge(b), gone: None };
                    // the two sides of one recording can be on two tracks
                    if twice.insert((word, (told.middle() / 2.0).round() as i64)) {
                        tracks[track].push(told);
                        count += 1;
                    }
                }
            }
        }
        tracks.iter_mut().for_each(|t| t.sort_by(|a, b| a.from.total_cmp(&b.from).then(b.gone.is_some().cmp(&a.gone.is_some()))));
        self.paragraphs(tracks)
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
                let (from, to) = (w.from, w.to);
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

    /// The parts of the timeline to take out so that the words `out` says are gone. Each cut goes into the quietest frame between
    /// two words, close to the one that goes: a long pause around it stays. What lies between two of them that go stays too when
    /// it is long, unless somebody chose them `by_hand` and it is known to be silent.
    pub fn without(&self, p: &Project, out: &dyn Fn(usize) -> bool, by_hand: bool, level: Level) -> Vec<(i64, i64)> {
        let f = |secs: f64| secs * p.fps.f64();
        let places = places(p);
        let voice = std::cell::OnceCell::new();
        // what is still heard before and after a word, whoever says it
        let mut rest: Vec<&Told> = self.words.iter().enumerate().filter(|(i, w)| w.gone.is_none() && !out(*i)).map(|x| x.1).collect();
        rest.sort_by(|a, b| a.from.total_cmp(&b.from));
        let mut cuts = vec![];
        for lane in self.lanes() {
            let mut i = 0;
            while i < lane.len() {
                if !out(lane[i]) {
                    i += 1;
                    continue;
                }
                let from = i;
                i += 1;
                while i < lane.len() && out(lane[i]) {
                    let (a, b) = (&self.words[lane[i - 1]], &self.words[lane[i]]);
                    let short = b.from - a.to <= f(PAUSE);
                    let silent = || by_hand && self.silent(p, a, b, &[], *voice.get_or_init(|| self.voice(p, level)), level);
                    if !linked(p, &places, a, b) || !(short || silent()) {
                        break;
                    }
                    i += 1;
                }
                let (a, b) = (&self.words[lane[from]], &self.words[lane[i - 1]]);
                let (Some(&(t, x)), Some(&(_, y))) = (places.get(&a.clip), places.get(&b.clip)) else { continue };
                let (first, last) = p.goes_through(t, x, y);
                let next = rest.partition_point(|w| w.from < a.from);
                let own = |w: &&&Told| w.track == a.track;
                let low = rest[..next].iter().rev().take(20);
                let before = low.clone().filter(|w| w.to <= a.from + f(LOOSE)).map(|w| w.to).fold(first as f64, f64::max);
                let low = low.filter(own).map(|w| w.middle()).fold(first as f64, f64::max);
                let next = rest.partition_point(|w| w.from < b.middle());
                let high = rest[next..].iter().take(20);
                let after = high.clone().filter(|w| w.from >= b.to - f(LOOSE)).map(|w| w.from).fold(last as f64, f64::min);
                let high = high.filter(own).map(|w| w.middle()).fold(last as f64, f64::min);

                let gap = (a.from - before).max(0.0);
                let window = ((a.from - gap.min(f(2.0 * NEAR)) - f(LOOSE)).max(low), (a.from + f(LOOSE)).min(a.middle()));
                let mut start = quietest(p, t, window, a.from - (gap / 2.0).min(f(NEAR)), f(NEAR), level);
                let gap = (after - b.to).max(0.0);
                let window = ((b.to - f(LOOSE)).max(b.middle()), (b.to + gap.min(f(2.0 * NEAR)) + f(LOOSE)).min(high));
                let mut end = quietest(p, t, window, b.to + (gap / 2.0).min(f(NEAR)), f(NEAR), level);
                if low <= first as f64 && ((start - first) as f64) < f(SLIVER) {
                    start = first;
                }
                if high >= last as f64 && ((last - end) as f64) < f(SLIVER) {
                    end = last;
                }
                // a word is where its middle is
                let start = start.min(a.middle().floor() as i64).clamp(first, last - 1);
                cuts.push((start, end.max(b.middle().floor() as i64 + 1).clamp(start + 1, last)));
            }
        }
        in_order(cuts)
    }

    /// The words of other voices that these cuts take along, by their place. One that says the same at the same time is the same
    /// voice in another microphone.
    pub fn others(&self, p: &Project, cuts: &[(i64, i64)], out: &dyn Fn(usize) -> bool) -> Vec<usize> {
        let mut going: HashMap<String, Vec<f64>> = HashMap::new();
        let text = |w: &Told| p.word(w.word).map_or(String::new(), |s| bare(&s.text));
        if cuts.is_empty() {
            return vec![];
        }
        for w in self.words.iter().enumerate().filter(|(i, w)| w.gone.is_none() && out(*i)).map(|x| x.1) {
            going.entry(text(w)).or_default().push(w.from);
        }
        let lost = |w: &Told| {
            let first = cuts.partition_point(|c| (c.1 as f64) <= w.from);
            let part = cuts[first..].iter().take_while(|c| (c.0 as f64) < w.to);
            let part: f64 = part.map(|c| (c.1 as f64).min(w.to) - (c.0 as f64).max(w.from)).sum();
            part * 3.0 > w.to - w.from
        };
        let echo = |w: &Told| going.get(&text(w)).is_some_and(|all| all.iter().any(|t| (t - w.from).abs() < 0.5 * p.fps.f64()));
        (0..self.words.len())
            .filter(|&i| self.words[i].gone.is_none() && !out(i) && lost(&self.words[i]) && !echo(&self.words[i]))
            .collect()
    }

    /// How loud most of the words are.
    fn voice(&self, p: &Project, level: Level) -> Option<f32> {
        let heard: Vec<&Told> = self.words.iter().filter(|w| w.gone.is_none()).collect();
        let some = heard.iter().step_by((heard.len() / 200).max(1));
        let mut all: Vec<f32> = some.filter_map(|w| loud(p, w.track, w.middle(), level)).collect();
        all.sort_by(f32::total_cmp);
        all.get(all.len() / 2).copied()
    }

    /// Nothing is heard between two words but the ones in `but`. False too when nobody knows, because a sound is missing.
    fn silent(&self, p: &Project, a: &Told, b: &Told, but: &[&Told], voice: Option<f32>, level: Level) -> bool {
        let steps = ((b.from - a.to) / p.fps.f64() * 20.0) as usize;
        let part = (3..steps.saturating_sub(2)).map(|s| a.to + (b.from - a.to) * s as f64 / steps as f64);
        let mut part = part.filter(|t| !but.iter().any(|w| w.from - 3.0 <= *t && *t <= w.to + 3.0));
        voice.is_some_and(|v| part.all(|t| loud(p, a.track, t, level).is_some_and(|l| l < v - 14.0)))
    }

    /// The pauses longer than `longer` seconds, as if the words `out` says were gone already. One in which another voice speaks
    /// or another clip begins is none.
    pub fn pauses(&self, p: &Project, out: &dyn Fn(usize) -> bool, longer: f64, level: Level) -> Vec<Pause> {
        let mut heard: Vec<usize> = (0..self.words.len()).filter(|&i| self.words[i].gone.is_none()).collect();
        heard.sort_by(|a, b| self.words[*a].from.total_cmp(&self.words[*b].from));
        let (voice, places) = (self.voice(p, level), places(p));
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
            if secs <= longer || !linked(p, &places, a, b) {
                continue;
            }
            let but: Vec<&Told> = gone.iter().map(|w| w.1).collect();
            let quiet = self.silent(p, a, b, &but, voice, level);
            all.push(Pause { after: was, before: i, secs, quiet });
        }
        all
    }

    /// what to take out of a pause so that `keep` seconds are left
    pub fn shorten(&self, p: &Project, pause: &Pause, keep: f64, level: Level) -> Option<(i64, i64)> {
        let (a, b) = (&self.words[pause.after], &self.words[pause.before]);
        let (t, _) = p.find(a.clip)?;
        let (half, slack) = (keep * p.fps.f64() / 2.0, 0.05 * p.fps.f64());
        let (from, to) = (a.to + half, b.from - half);
        let start = quietest(p, t, (from - slack, from + slack), from, slack * 4.0, level);
        let end = quietest(p, t, (to - slack, to + slack), to, slack * 4.0, level);
        (end > start).then_some((start, end))
    }
}

/// track and place of every clip
fn places(p: &Project) -> HashMap<Id, (usize, usize)> {
    p.tracks.iter().enumerate().flat_map(|(t, tr)| tr.clips.iter().enumerate().map(move |(i, c)| (c.id, (t, i)))).collect()
}

/// Is there nothing between two words but the clips that say them and more of the same recording?
fn linked(p: &Project, places: &HashMap<Id, (usize, usize)>, a: &Told, b: &Told) -> bool {
    let (Some(&(t, i)), Some(&(u, k))) = (places.get(&a.clip), places.get(&b.clip)) else { return false };
    let clips = &p.tracks[t].clips;
    t == u
        && i <= k
        && clips[i..=k].windows(2).all(|w| w[0].end() == w[1].start)
        && clips[i..=k].iter().all(|c| c.kind == clips[i].kind || c.kind == clips[k].kind)
}

/// how loud a track is at a frame of the timeline
fn loud(p: &Project, track: usize, t: f64, level: Level) -> Option<f32> {
    let clips = &p.tracks[track].clips;
    let c = &clips[clips.partition_point(|c| c.start as f64 <= t).checked_sub(1)?];
    (t <= c.end() as f64).then(|| level(c, t - c.start as f64)).flatten()
}

/// The frame between two others at which a track is quietest. Of several that are alike the one closest to `want`.
fn quietest(p: &Project, track: usize, (low, high): (f64, f64), want: f64, near: f64, level: Level) -> i64 {
    let cost = |t: i64| {
        let level = loud(p, track, t as f64, level).unwrap_or(-60.0).max(-60.0) as f64;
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

/// the cut that a word went with
fn cut_at(spans: &[((i64, i64), Range<i64>)], w: &Gone) -> (i64, i64) {
    let middle = w.middle.floor() as i64;
    spans[spans.partition_point(|s| s.1.end <= middle).min(spans.len() - 1)].0
}

/// Which frames belong to each word that was cut out, from where to where. `spans` says by which cut each stretch went, and a word
/// only brings back what went with it: one cut can lie in the middle of another.
fn by_cut(words: &[(Gone, usize)], spans: &[((i64, i64), Range<i64>)]) -> Vec<Vec<(i64, i64)>> {
    let mut out = vec![vec![]; words.len()];
    let mut parts: HashMap<(i64, i64), Vec<Range<i64>>> = HashMap::new();
    spans.iter().for_each(|s| parts.entry(s.0).or_default().push(s.1.clone()));
    let mut mine: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    (0..words.len()).for_each(|i| mine.entry(cut_at(spans, &words[i].0)).or_default().push(i));
    for (cut, all) in mine {
        let parts = &parts[&cut];
        // in frames of this cut alone
        let to = |t: f64| parts.iter().map(|p| (t - p.start as f64).clamp(0.0, (p.end - p.start) as f64)).sum::<f64>();
        let own = all.iter().map(|&i| {
            let (g, t) = words[i];
            (Gone { from: to(g.from), to: to(g.to), middle: to(g.middle), ..g }, t)
        });
        let whole = parts.iter().map(|p| p.end - p.start).sum();
        for (i, share) in all.iter().zip(shares(own.collect(), whole)) {
            let mut before = 0;
            for p in parts {
                let (a, z) = (share.start.max(before), share.end.min(before + p.end - p.start));
                if a < z {
                    out[*i].push((p.start + a - before, p.start + z - before));
                }
                before += p.end - p.start;
            }
        }
    }
    out
}

/// Which frames of a cut belong to each of its words, given with their tracks. All together that is every frame, so nothing is left
/// when the last one is back.
fn shares(words: Vec<(Gone, usize)>, whole: i64) -> Vec<Range<i64>> {
    let mut order: Vec<usize> = (0..words.len()).collect();
    order.sort_by(|a, b| words[*a].0.middle.total_cmp(&words[*b].0.middle));
    let mut out = vec![0..whole; words.len()];
    // how far the words before reach, by track
    let mut ends: HashMap<usize, f64> = HashMap::new();
    for &i in &order {
        let (w, t) = words[i];
        for (track, end) in &ends {
            let edge = if *track != t && *end > w.from { w.from.floor() } else { ((end + w.from) / 2.0).round() };
            out[i].start = out[i].start.max(edge as i64);
        }
        out[i].start = out[i].start.min(w.middle.floor() as i64);
        ends.entry(t).and_modify(|e| *e = e.max(w.to)).or_insert(w.to);
    }
    let mut starts: HashMap<usize, f64> = HashMap::new();
    for &i in order.iter().rev() {
        let (w, t) = words[i];
        for (track, start) in &starts {
            let edge = if *track != t && *start < w.to { w.to.ceil() } else { ((start + w.to) / 2.0).round() };
            out[i].end = out[i].end.min(edge as i64);
        }
        out[i].end = out[i].end.max(w.middle.floor() as i64 + 1);
        starts.entry(t).and_modify(|e| *e = e.min(w.from)).or_insert(w.from);
    }
    order.sort_by_key(|i| out[*i].start);
    let mut reach = 0;
    for &i in &order {
        out[i].start = out[i].start.min(reach);
        reach = reach.max(out[i].end);
    }
    if let Some(i) = order.into_iter().max_by_key(|i| out[*i].end) {
        out[i].end = whole;
    }
    out
}

impl Project {
    /// From where to where a recording goes on without a jump around the clips `i` to `k` of a track.
    pub(super) fn goes_through(&self, t: usize, mut i: usize, mut k: usize) -> (i64, i64) {
        let clips = &self.tracks[t].clips;
        while i > 0 && self.goes_on(&clips[i - 1], &clips[i]) {
            i -= 1;
        }
        while k + 1 < clips.len() && self.goes_on(&clips[k], &clips[k + 1]) {
            k += 1;
        }
        (clips[i].start, clips[k].end())
    }

    /// Words that were cut out come back, all that are missing at a cut or some of them. The pauses around them are shared. What
    /// others said in the time of a word comes with it, or it would be half a word.
    pub fn bring_back(&mut self, told: &Transcript, back: &dyn Fn(usize) -> bool) {
        type Spans = Vec<((i64, i64), Range<i64>)>;
        // every place where something is missing, by which cut, and the words that lie there
        let mut all: Vec<((Id, bool), Spans, Vec<(Gone, usize, bool)>)> = vec![];
        for c in self.tracks.iter().flat_map(|t| &t.clips) {
            for (after, missing) in [(false, &c.cut_before), (true, &c.cut_after)].into_iter().filter(|m| !m.1.is_empty()) {
                all.push(((c.id, after), self.cut_spans(missing), vec![]));
            }
        }
        let which: HashMap<(Id, bool), usize> = all.iter().enumerate().map(|(n, p)| (p.0, n)).collect();
        for (i, (w, g)) in told.words.iter().enumerate().filter_map(|(i, w)| Some((i, (w, w.gone?)))) {
            if let Some(n) = which.get(&(w.clip, g.after)) {
                // one on a locked track can not
                all[*n].2.push((g, w.track, back(i) && !self.tracks[w.track].lock));
            }
        }
        // Which cuts still have words, wherever they are. One without any goes with the words next to it.
        let words = |p: &(_, Spans, Vec<(Gone, usize, bool)>)| p.2.iter().map(|w| cut_at(&p.1, &w.0)).collect::<Vec<_>>();
        let spoken: HashSet<(i64, i64)> = all.iter().flat_map(words).collect();
        let mut left = HashSet::new();
        let mut comes: Vec<Vec<(i64, i64)>> = vec![];
        for (_, spans, words) in &mut all {
            let last = spans.iter().map(|s| s.0).find(|c| words.iter().any(|w| cut_at(spans, &w.0) == *c));
            if let Some(mut last) = last {
                for s in &mut *spans {
                    last = if spoken.contains(&s.0) { s.0 } else { last };
                    s.0 = last;
                }
            }
            let shares = by_cut(&words.iter().map(|w| (w.0, w.1)).collect::<Vec<_>>(), spans);
            let mut some: Vec<bool> = words.iter().map(|w| w.2).collect();
            // a word whose middle comes brings its own share, or frames without a word would stay behind
            comes.push(loop {
                let runs = in_order(shares.iter().zip(&some).filter(|x| *x.1).flat_map(|(r, _)| r.clone()).collect());
                let inside = |m: i64| runs.get(runs.partition_point(|r| r.1 <= m)).is_some_and(|r| r.0 <= m);
                let more: Vec<usize> = (0..words.len()).filter(|&i| !some[i] && inside(words[i].0.middle.floor() as i64)).collect();
                if more.is_empty() {
                    break runs;
                }
                more.into_iter().for_each(|i| some[i] = true);
            });
            left.extend(words.iter().zip(some).filter(|w| !w.1).map(|w| cut_at(spans, &w.0.0)));
        }
        let returns = all.into_iter().zip(comes).map(|(((clip, after), spans, words), mut runs)| {
            // with the last word of a cut comes all of it, also what lies somewhere else without a word
            let here: HashSet<(i64, i64)> = words.iter().map(|w| cut_at(&spans, &w.0)).collect();
            let rest = spans.into_iter().filter(|s| spoken.contains(&s.0) && !left.contains(&s.0) && !here.contains(&s.0));
            runs.extend(rest.map(|s| (s.1.start, s.1.end)));
            Return { clip, after, parts: in_order(runs).into_iter().map(|r| r.0..r.1).collect() }
        });
        let all: Vec<Return> = returns.filter(|r| !r.parts.is_empty()).collect();
        self.bring_in(all);
        self.star_hidden(0);
    }
}

impl Clip {
    /// A caption after parts of the time were taken out: `to` says where a frame is then, and whether it is gone. False when
    /// nothing is left of it.
    pub(super) fn lose(&mut self, to: &dyn Fn(i64) -> (i64, bool), fps: Fps) -> bool {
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
