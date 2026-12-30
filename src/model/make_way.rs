//! How pictures, titles, captions and sounds make way for a cut in the transcript that they lie over, and how they go back when the
//! words do.
use super::cut_bin::*;
use super::cutout::*;
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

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
pub(super) fn is_nobody(id: &Id) -> bool {
    *id == NOBODY
}

/// A caption before it lost words, to have its lines and signs again when nobody has changed the text that was left.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Wrote {
    was: String,
    left: String,
    pub said: Vec<Word>,
    /// those of `was`
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    parts: Vec<TextPart>,
}

impl Moved {
    pub(super) fn had_parts(&self) -> bool {
        self.text.as_ref().is_some_and(|t| !t.parts.is_empty())
    }
    /// to other frames
    pub(super) fn scale(&mut self, f: &dyn Fn(i64) -> i64) {
        self.cut = (f(self.cut.0), f(self.cut.0 + self.cut.1) - f(self.cut.0));
        let own = self.len.1 != 0;
        [&mut self.start, &mut self.len].into_iter().for_each(|x| *x = (f(x.0), f(x.1)));
        self.len = (self.len.0.max(1), if own { self.len.1.max(1) } else { 0 });
        self.words.iter_mut().chain(self.text.iter_mut().flat_map(|t| &mut t.said)).for_each(|w| (w.t, w.len) = (f(w.t), f(w.len)));
    }
    /// so much of another clip was joined to this one, before and after it
    pub fn join(&mut self, before: i64, after: i64) {
        if self.len.1 != 0 {
            self.start = (self.start.0 - before, self.start.1 - before);
            self.len = (self.len.0 + before + after, self.len.1 + before + after);
        }
    }
    /// Something else has moved the clip or the cut, so both ends of the way are meant from here on. A caption is long as its words
    /// are, a picture wants to be as long as it was before all cuts.
    pub(super) fn anchor(&mut self, start: i64, len: i64, cut: i64, caption: bool) {
        if self.len.1 == ALONE {
            let (now, (from, till)) = (start - cut, self.start);
            let (from, till) = if now >= 0 { (from, now + self.cut.1 + len) } else { (now, till) };
            (self.start, self.len) = ((from, now), ((till - from).max(len), len));
            return;
        }
        if self.len.1 != 0 {
            let (start, by) = (start - cut, start - cut - self.start.1);
            let more = if caption { len - self.len.1 } else { 0 };
            (self.start, self.len) = ((self.start.0 + by, start), (self.len.0 + more, len));
        }
    }
}

/// A clip of `whole` frames was cut in two at `d`. Only the second half can get its end back, and lost words go to the half that
/// touches the place they were cut out at.
pub(super) fn halve(left: &mut Clip, right: &mut Clip, d: i64, whole: i64) {
    for m in &mut left.moved {
        if m.text.is_none() {
            m.len = (d, if m.len.1 == whole { d } else { 0 });
        } else if d + m.start.1 < 0 {
            m.words.clear();
        }
    }
    for m in &mut right.moved {
        if m.text.is_none() && m.len.1 == whole {
            m.join(-d, 0);
        } else if m.text.is_some() && d + m.start.1 >= 0 {
            m.words.clear();
        }
    }
}

/// A frame when these parts of the time are shut, and whether it lies in one.
pub(super) fn shut(parts: &[(i64, i64)], t: i64) -> (i64, bool) {
    let gone: i64 = parts.iter().map(|p| (t - p.0).clamp(0, p.1)).sum();
    (t - gone, parts.iter().any(|p| (p.0..p.0 + p.1).contains(&t)))
}
/// these parts without what lies from `x` on
pub(super) fn opened(parts: &[(i64, i64)], (x, len): (i64, i64)) -> Vec<(i64, i64)> {
    let halves = parts.iter().flat_map(|&(a, n)| [(a, (a + n).min(x)), (a.max(x + len), a + n)]);
    halves.filter(|h| h.0 < h.1).map(|h| (h.0, h.1 - h.0)).collect()
}

/// A cut that is taken back, for the clips that made way for it.
pub(super) struct Back {
    pub cut: (i64, i64),
    /// what is still shut of it, counted from its start
    pub shut: Vec<(i64, i64)>,
    /// where time comes in, and where the cut began. By the voices, then by the main track, which can have been locked for others
    pub at: (i64, i64),
    pub from: (i64, i64),
    /// how much longer these get
    pub long: (i64, i64),
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Sort {
    /// goes exactly where the clip goes that it is grouped with
    Grouped,
    Picture,
    Sound,
    Caption,
}

/// A clip that looks for its place.
pub(super) struct Seat {
    pub c: Clip,
    pub kind: Sort,
    pub start: i64,
    pub len: i64,
    /// start and length before the step that is going on
    pub was: (i64, i64),
    /// its length before all steps
    pub had: i64,
    /// it lay in a cut completely, and where in the bin it goes
    pub gone: Option<i64>,
    /// its track has no room: the number of the one it belongs on
    pub away: Option<Id>,
    pub moved: Vec<Moved>,
}

/// The clips of a track that is not cut as a whole.
pub(super) struct Row {
    pub t: usize,
    pub id: Id,
    /// they go along with the main track
    pub linked: bool,
    pub seats: Vec<Seat>,
}

/// What pictures did in a step, for the sounds that are grouped with them: how much shorter one with this group and end got, None
/// when it is gone.
pub(super) type Less = HashMap<(Id, i64), Option<i64>>;

impl Row {
    /// The time from `a` to `b` goes, and lies at `cut` in the bin. What is behind moves up. A picture over the cut keeps its
    /// length, one that begins in it begins at it, and nobody gets shorter than he has to: only when the next picture would find its
    /// place taken, by as much, and at the end like a trim. One that lies in the cut completely goes with it. Sounds are not cut,
    /// but those that belong to a picture stay as long as that.
    pub(super) fn cut(&mut self, (a, b): (i64, i64), cut: (i64, i64), less: &mut Less, fps: Fps) {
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

    /// Sounds follow what their pictures did, and what does not go back by itself is written down.
    pub(super) fn settle(&mut self, (a, b): (i64, i64), cut: (i64, i64), less: &Less) {
        let mut free = 0;
        for s in self.seats.iter_mut().filter(|s| s.gone.is_none() && s.kind != Sort::Caption) {
            let with = s.c.group.and_then(|g| less.get(&(g, s.was.0 + s.was.1))).copied().flatten().unwrap_or(0);
            if s.kind == Sort::Sound && with > 0 {
                s.len = (s.len - with).max(1);
            }
            let stood = s.away.is_none();
            if s.start < free && s.kind == Sort::Grouped {
                s.away.get_or_insert(self.id);
            }
            if s.away.is_none() {
                free = s.start.max(free) + s.len;
            }
            let goes = s.kind == Sort::Grouped || self.linked;
            let back = if goes && s.start >= a { s.start + b - a } else { s.start };
            // over a cut it is remembered in any case: what comes back may need room
            let picture = s.kind == Sort::Picture || s.kind == Sort::Sound && s.c.group.is_some();
            let over = picture && s.was.0 < a && s.was.0 + s.was.1 > a;
            if (back, s.len) != s.was || stood && s.away.is_some() || over {
                let (start, len) = ((s.was.0 - a, s.start - a), (s.wants().unwrap_or(s.was.1), s.len));
                let home = s.away.filter(|_| stood).unwrap_or(NOBODY);
                s.moved.push(Moved { cut, start, len, home, words: vec![], text: None });
            }
        }
    }

    /// The way back for those who made way.
    pub(super) fn back(&mut self, step: &Back, partner: &dyn Fn(Option<Id>) -> i64, fps: Fps) {
        for s in &mut self.seats {
            let i = s.moved.iter().position(|m| m.cut == step.cut);
            let wants = s.wants();
            let from = if s.kind == Sort::Picture || s.kind == Sort::Sound { step.from.1 } else { step.from.0 };
            i.into_iter().for_each(|i| s.moved[i].anchor(s.start, s.len, from, s.kind == Sort::Caption));
            let own = i.map(|i| &s.moved[i]).filter(|m| m.len.1 != 0);
            s.was = (s.start, s.len);
            match s.kind {
                Sort::Caption => s.say(step, i, fps),
                Sort::Grouped => {
                    s.away = own.map(|m| m.home).filter(|h| *h != NOBODY && step.shut.is_empty()).or(s.away);
                    s.start += if s.start >= step.at.0 { partner(s.c.group) } else { 0 };
                }
                _ if !self.linked => {}
                _ => {
                    s.away = own.map(|m| m.home).filter(|h| *h != NOBODY && step.shut.is_empty()).or(s.away);
                    s.start = match own {
                        Some(m) => step.from.1 + shut(&step.shut, m.start.0).0,
                        None => s.start + if s.start >= step.at.1 { step.long.1 } else { 0 },
                    };
                    s.len = wants.unwrap_or(s.len);
                }
            }
        }
        self.no_overlaps();
        for s in &mut self.seats {
            let from = if s.kind == Sort::Picture || s.kind == Sort::Sound { step.from.1 } else { step.from.0 };
            s.moved.retain_mut(|m| {
                if m.cut == step.cut && m.len.1 != 0 {
                    m.start.1 = s.start - from;
                }
                if m.len.1 != 0 && (m.cut == step.cut || s.kind != Sort::Caption) {
                    m.len.1 = s.len;
                }
                m.cut != step.cut || !step.shut.is_empty()
            });
        }
    }

    fn no_overlaps(&mut self) {
        self.seats.sort_by_key(|s| s.start);
        // one that goes with a clip elsewhere gives way to those that belong here
        let here = |s: &Seat| s.kind != Sort::Grouped && s.away.is_none();
        let (mut free, mut next) = (i64::MIN, i64::MAX);
        for s in &mut self.seats {
            if here(s) {
                free = free.max(s.start) + s.len;
            } else if s.start < free {
                s.away.get_or_insert(self.id);
            }
        }
        for s in self.seats.iter_mut().rev() {
            if here(s) {
                next = s.start;
            } else if s.start + s.len > next {
                s.away.get_or_insert(self.id);
            }
        }
        let mut free = 0;
        for i in 0..self.seats.len() {
            let next = self.seats[i + 1..].iter().find(|n| n.away.is_none()).map(|n| n.start);
            let s = &mut self.seats[i];
            if s.away.is_none() && s.start < free {
                match s.kind {
                    Sort::Grouped => s.away = Some(self.id),
                    // see `Clip::late`
                    Sort::Sound => {}
                    _ => s.start = free,
                }
            }
            if s.away.is_some() {
                continue;
            }
            // what somebody has put there since stays as it is, only what gets longer again is kept short
            let longer = s.wants().is_some() && (s.kind != Sort::Sound || s.c.group.is_some());
            if let Some(x) = next.filter(|x| longer && *x > s.start && s.start + s.len > *x) {
                s.len = x - s.start;
            }
            free = s.start.max(free) + s.len;
        }
    }

    /// One comes back that lay in the cut completely.
    pub(super) fn come(&mut self, mut c: Clip, kind: Sort, step: &Back, fps: Fps) {
        let mut moved = std::mem::take(&mut c.moved);
        moved.retain(|m| m.cut != step.cut || !step.shut.is_empty());
        // the words it lay over can be the first ones now, and it began before them
        let early = (-c.start).max(0);
        c.start += early;
        if early > 0 && kind == Sort::Caption {
            c.retime(|w| w.t = (w.t - early).max(0));
            c.set_tail((c.len - early).max(1), fps);
        }
        let (start, len) = (c.start, c.len);
        // those that had to make way are kept shorter than they were, but not what somebody has put there since
        let made_way = |s: &Seat| kind != Sort::Grouped && s.start < start && s.wants().is_some();
        let over = |s: &&mut Seat| s.away.is_none() && s.start < start + len && s.start + s.len > start;
        let taken = self.seats.iter_mut().filter(over).any(|s| !made_way(s));
        if !taken {
            for s in self.seats.iter_mut().filter(over) {
                s.len = start - s.start;
                s.moved.iter_mut().filter(|m| m.len.1 != 0).for_each(|m| m.len.1 = s.len);
            }
        } else if kind == Sort::Caption {
            return;
        }
        let away = taken.then_some(self.id);
        self.seats.push(Seat { c, kind, start, len, was: (start, len), had: len, gone: None, away, moved });
        self.seats.sort_by_key(|s| s.start);
    }
}

/// While some of the time is still missing, a picture can have less room than its own sound.
pub(super) fn with_their_pictures(lanes: &mut [Row]) {
    let of = |s: &Seat, kind: Sort| s.c.group.filter(|_| s.kind == kind && s.wants().is_some()).map(|g| (g, s.start));
    let long: HashMap<(Id, i64), i64> = lanes.iter().flat_map(|l| &l.seats).filter_map(|s| Some((of(s, Sort::Picture)?, s.len))).collect();
    for s in lanes.iter_mut().flat_map(|l| &mut l.seats) {
        if let Some(len) = of(s, Sort::Sound).and_then(|k| long.get(&k)) {
            s.len = s.len.min(*len);
        }
    }
}

/// A caption that starts at a cut, or before or behind it, loses what was said while it was `shut`. None when nothing is left.
pub(super) fn lose_words(c: &mut Clip, cut: (i64, i64), parts: &[(i64, i64)], fps: Fps) -> Option<Moved> {
    let old = c.clone();
    if !c.lose(&|t| shut(parts, t), fps) {
        *c = old;
        return None;
    }
    let text = |c: &Clip| c.words().unwrap_or("").to_string();
    let (was, left) = (text(&old), text(c));
    let gone = old.spoken().into_iter().filter(|w| was != left && shut(parts, old.start + w.t + w.len / 2).1);
    let words = gone.map(|w| Word { text: was[w.at].into(), t: old.start + w.t, len: w.len, sure: w.sure }).collect();
    let parts = if let Kind::Text(s) = &old.kind { s.parts.clone() } else { vec![] };
    let text = Some(Wrote { was, left, said: old.said.to_vec(), parts });
    Some(Moved { cut, start: (old.start, c.start), len: (old.len, c.len), home: NOBODY, words, text })
}

/// In `Moved::len` of a caption whose other words are still cut out: `start` says from where to where it lay in that cut, and the
/// rest is known when it has a place.
const ALONE: i64 = -1;

/// A caption can have lost some words to one cut and then the rest to another, and only the first ones come back.
pub(super) fn part_of_guest(c: &Clip, step: &Back, fps: Fps) -> Option<Clip> {
    let mut m = c.moved.iter().find(|m| m.cut == step.cut)?.clone();
    let mut other = c.moved.iter().find(|m| (m.cut.0..m.cut.0 + m.cut.1).contains(&c.start))?.clone();
    let words: Vec<Word> = m.words.extract_if(.., |w| !shut(&step.shut, w.t + w.len / 2).1).collect();
    let from = m.start.0.max(0);
    let till = (m.start.0 + m.len.0).min(step.cut.1);
    if words.is_empty() || till <= from {
        return None;
    }
    let place = |t: i64| shut(&step.shut, t).0;
    let mut c = Clip { len: other.len.0, ..c.clone() };
    let text = c.words()?.to_string();
    let still = c.spoken().into_iter().map(|w| Word { text: text[w.at].into(), t: other.start.0 + w.t, len: w.len, sure: w.sure });
    other.words.extend(still.collect::<Vec<_>>());
    (other.start, other.len, other.text) = ((other.start.0, other.start.0 + other.len.0), (0, ALONE), None);
    c.set_tail((place(till) - place(from)).max(1), fps);
    c.start = step.from.0 + place(from);
    c.said = [].into();
    c.write(String::new());
    let back = words.into_iter().map(|w| Word { t: place(w.t) - place(from), len: (place(w.t + w.len) - place(w.t)).max(1), ..w });
    c.say_again(&back.collect::<Vec<_>>());
    (m.start, m.len, m.text) = ((from, place(from)), (till - from, c.len), None);
    c.moved = vec![other, m];
    Some(c)
}

/// A picture or a caption that lay in a cut completely, when it can be seen again. A caption comes with its first word.
pub(super) fn guest(c: &Clip, captions: bool, step: &Back, fps: Fps) -> Option<Clip> {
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
    /// how long it was before it made way for anything
    fn wants(&self) -> Option<i64> {
        self.moved.iter().find(|m| m.len.1 != 0).map(|m| m.len.0)
    }

    /// A caption when time goes: its words in there go, and it with the last of them.
    pub(super) fn lose(&mut self, (a, b): (i64, i64), cut: (i64, i64), fps: Fps) {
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

    /// And when time comes back.
    pub(super) fn say(&mut self, step: &Back, rec: Option<usize>, fps: Fps) {
        let (at, n, was) = (step.at.0, step.long.0, self.start);
        let begins = |t: i64| if t >= at { t + n } else { t };
        let place = |t: i64| step.from.0 + shut(&step.shut, t).0;
        let end = self.start + self.len;
        let (mut start, mut till) = (begins(self.start), if end > at { end + n } else { end });
        let (mut words, mut wrote) = (vec![], None);
        if let Some(m) = rec.map(|i| &mut self.moved[i]) {
            if m.len.1 != 0 {
                (start, till) = (place(m.start.0), place(m.start.0 + m.len.0));
                wrote = m.text.take_if(|_| step.shut.is_empty());
            }
            let back = m.words.extract_if(.., |w| !shut(&step.shut, w.t + w.len / 2).1);
            words = back.map(|w| Word { t: place(w.t) - start, len: (place(w.t + w.len) - place(w.t)).max(1), ..w }).collect();
        }
        if (start, till) == (was, end) && words.is_empty() {
            return;
        }
        let text = rec.filter(|_| wrote.is_none()).and_then(|i| self.moved[i].text.as_mut()).filter(|t| self.c.words() == Some(&t.left));
        let c = &mut self.c;
        c.start = start;
        c.set_tail((till - start).max(1), fps);
        // a word can begin before the cut that it belongs to
        c.retime(|w| w.t = begins(was + w.t + w.len / 2) - w.len / 2 - start);
        // the same text can be another part of it when words are repeated
        let there = |w: &Word, all: &[Word]| all.iter().any(|o| o.text == w.text && (o.t - w.t).abs() <= o.len);
        let same = |t: &Wrote| {
            let count = t.said.len() == c.said.len() + words.len();
            count && c.words() == Some(&t.left) && c.said.iter().chain(&words).all(|w| there(w, &t.said))
        };
        match wrote.filter(same) {
            Some(t) => {
                c.said = t.said.into();
                if let Kind::Text(s) = &mut c.kind {
                    s.write_back(&t.left, TextStyle { text: t.was, parts: t.parts, ..Default::default() });
                }
            }
            None => c.say_again(&words),
        }
        // nobody has written in it, and when the rest of the words comes back that still counts
        text.into_iter().for_each(|t| t.left = c.words().unwrap_or("").into());
        (self.start, self.len) = (start, c.len);
    }
}

impl Clip {
    /// Words come back into a caption, each where it was said. `words` count in its frames.
    pub(super) fn say_again(&mut self, words: &[Word]) {
        for w in words {
            let mut text = self.words().unwrap_or("").to_string();
            let next = self.spoken().into_iter().find(|s| s.t + s.len / 2 > w.t + w.len / 2).map(|s| s.at.start);
            match next {
                Some(at) => text.insert_str(at, &format!("{} ", w.text)),
                None => text = format!("{} {}", text.trim_end(), w.text).trim_start().into(),
            }
            let mut said = self.said.to_vec();
            said.insert(said.partition_point(|s| s.t + s.len / 2 <= w.t + w.len / 2), w.clone());
            self.said = said.into();
            self.write(text);
        }
    }
}

impl Project {
    /// The clips on tracks that are not cut as a whole, taken off to find new places. Locked tracks stay.
    pub(super) fn lanes_beside(&mut self, own: &Belongs) -> Vec<Row> {
        self.know_hands();
        let linked = self.linked && self.of_kind(TrackKind::Video).first().is_some_and(|t| own.whole.contains(t));
        let mut out = vec![];
        for t in (0..self.tracks.len()).filter(|t| !own.whole.contains(t)) {
            let track = &mut self.tracks[t];
            // one whose clips were all cut out has a number, they come back to it
            if track.lock || track.clips.is_empty() && track.id == 0 {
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
                let (start, len, moved) = (c.start - c.late, c.len, std::mem::take(&mut c.moved));
                c.late = 0;
                Seat { kind: sort(&c), start, len, was: (start, len), had: len, gone: None, away: None, moved, c }
            });
            let seats: Vec<Seat> = seats.collect();
            let id = if seats.iter().any(|s| s.kind == Sort::Grouped) { self.track_id(t) } else { self.tracks[t].id };
            out.push(Row { t, id, linked, seats });
        }
        // who shares a group with a picture has to go the same way
        out.sort_by_key(|l| self.tracks[l.t].kind != TrackKind::Video);
        out
    }

    /// See which of the clips that made way for a cut were moved or trimmed since. Before anything else changes them.
    pub(super) fn know_hands(&mut self) {
        let places = self.cut_places();
        for t in &mut self.tracks {
            let mut free = 0;
            for c in &mut t.clips {
                // it does not stand behind another one any more
                if c.start != free || c.late > c.start {
                    c.late = 0;
                }
                free = c.end();
                for m in &mut c.moved {
                    if places.get(&m.cut) != Some(&(c.start - c.late - m.start.1)) || m.len.1 != c.len {
                        m.len.1 = 0;
                    }
                }
            }
        }
    }
    /// And after everything has its place.
    pub(super) fn anchor(&mut self) {
        let places = self.cut_places();
        for (caption, c) in self.tracks.iter_mut().flat_map(|t| t.clips.iter_mut().map(|c| (t.captions, c))) {
            let (start, len) = (c.start - c.late, c.len);
            let place = |m: &mut Moved| places.get(&m.cut).map(|at| m.anchor(start, len, *at, caption));
            c.moved.iter_mut().for_each(|m| _ = place(m));
        }
    }

    /// Everybody goes to the place that was found for him. Gives those that are on another track now.
    pub(super) fn sit_down(&mut self, lanes: Vec<Row>, own: &Belongs) -> Vec<Id> {
        self.in_place = true;
        let fps = self.fps;
        let (mut away, mut later, mut others) = (vec![], vec![], vec![]);
        for l in lanes {
            let mut free = 0;
            for mut s in l.seats {
                let late = (free - s.start).max(0);
                if late > 0 && s.kind == Sort::Grouped {
                    s.away.get_or_insert(l.id);
                }
                let late = if s.kind == Sort::Sound && s.away.is_none() { late } else { 0 };
                let mut c = Clip { start: (s.start + late).max(0), late, moved: s.moved, ..s.c };
                if s.away.is_none() {
                    free = c.start + s.len;
                }
                if c.len != s.len {
                    c.set_tail(s.len, fps);
                }
                // somebody may have chosen another part of its file since
                let most = self.longest(&c).max(s.had);
                if c.len > most {
                    c.set_tail(most, fps);
                }
                match s.away {
                    Some(home) => away.push((l.t, home, c)),
                    None => self.tracks[l.t].clips.push(c),
                }
            }
        }
        for (t, home, c) in away {
            // not between voices, there it would be cut with them from now on
            let kind = self.tracks[t].kind;
            let open = |i: &usize| {
                let o = &self.tracks[*i];
                o.kind == kind && !o.lock && (!o.captions || *i == t) && !own.whole.contains(i) && o.free(c.start, c.end())
            };
            let own = self.tracks.iter().position(|t| home != NOBODY && t.id == home).filter(open);
            if home != NOBODY && own.is_none() {
                later.push((c.id, home));
            }
            let to = own.or(Some(t).filter(open)).or_else(|| (0..self.tracks.len()).find(open));
            let to = to.unwrap_or_else(|| self.add_track(kind));
            others.push(c.id);
            self.tracks[to].clips.push(c);
            self.tracks[to].sort();
        }
        self.anchor();
        // its own track may have room when the cut before it is taken back too
        let (places, still) = (self.cut_places(), self.still_missing(&[]));
        for (id, home) in later {
            let Some(c) = self.clip_mut(id) else { continue };
            let Some((at, cut)) = places.iter().filter(|p| *p.1 <= c.start).map(|p| (*p.1, *p.0)).max() else { continue };
            match c.moved.iter_mut().find(|m| m.cut == cut) {
                Some(m) if m.home != NOBODY => {}
                Some(m) => m.home = home,
                None => {
                    // where it will be when that is open again, as if it had made way for it
                    let start = still
                        .iter()
                        .filter(|m| m.0 < cut.0 + cut.1 && m.0 + m.1 > cut.0)
                        .fold(c.start - at, |t, m| if t >= m.0 - cut.0 { t + m.1.min(cut.0 + cut.1 - m.0) } else { t });
                    c.moved.push(Moved { cut, start: (start, c.start - at), len: (c.len, c.len), home, words: vec![], text: None });
                }
            }
        }
        others
    }
}
