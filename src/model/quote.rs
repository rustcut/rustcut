//! To find what somebody said by a few of its words, in every file of the project, and where that is on a timeline.
use super::spoken::{STOPS, ends_with, joined};
use crate::model::*;
use std::collections::HashMap;
use std::ops::Range;

/// A pause so long ends a sentence without a full stop, in milliseconds.
const PAUSE: i64 = 1500;
/// Some speak and some models write without any: no more words than that on each side.
const LONG: usize = 25;
/// what is left before and after a marked sentence, in milliseconds
const AIR: i64 = 150;
/// The same words in two sounds of one file are one thing that was said, when they are no further apart. In milliseconds.
const ECHO: i64 = 1000;

/// All that was heard in the files as one text, a line for each sound of a file.
#[derive(Default)]
pub struct AllSaid {
    text: String,
    words: Vec<Spot>,
}
struct Spot {
    /// where it begins in the text
    at: usize,
    start: i64,
    id: WordId,
}

/// A few words in a row that somebody said in a file.
#[derive(Clone, PartialEq, Debug)]
pub struct Quote {
    pub media: Id,
    pub talk: usize,
    pub words: Range<usize>,
    /// in milliseconds of the file
    pub start: i64,
    /// the last word is not only the beginning of one
    pub whole: bool,
}

/// where something is on a timeline
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Site {
    pub line: Id,
    pub at: i64,
    pub clip: Id,
}

/// Where each word is heard. A line of words for each timeline, the open one first, then the main one.
#[derive(Default)]
pub struct Places(Vec<(Vec<Heard>, HashMap<WordId, Vec<usize>>)>);
struct Heard {
    word: WordId,
    track: usize,
    site: Site,
}

/// Small letters with a space before each word. Signs are spaces, but "don't" is one word.
fn plain(text: &str, out: &mut String) {
    let mut fresh = true;
    for c in text.chars().filter(|c| !matches!(c, '\'' | '’')) {
        if !c.is_alphanumeric() {
            fresh = true;
            continue;
        }
        if std::mem::take(&mut fresh) {
            out.push(' ');
        }
        out.extend(c.to_lowercase().map(|c| if c == 'ё' { 'е' } else { c }));
    }
}

impl AllSaid {
    pub fn new(p: &Project) -> AllSaid {
        let mut s = AllSaid::default();
        for m in &p.media {
            for (talk, t) in m.talks.iter().enumerate() {
                for (n, w) in t.words.iter().enumerate() {
                    let at = s.text.len();
                    plain(&w.text, &mut s.text);
                    if s.text.len() > at {
                        s.words.push(Spot { at, start: w.start, id: WordId { media: m.id, talk, n } });
                    }
                }
                s.text.push('\n');
            }
        }
        s
    }

    /// Where these words are said one after the other, the last one may only be begun. Whole words first, then in the order of the
    /// files. Of two letters only whole words are found and of one nothing, or half of all that was said would be.
    pub fn find(&self, typed: &str) -> Vec<Quote> {
        let mut find = String::new();
        plain(typed, &mut find);
        let letters = find.chars().filter(|c| *c != ' ').count();
        if letters < 2 {
            return vec![];
        }
        let word = |at: usize| self.words.partition_point(|w| w.at <= at) - 1;
        let hit = |at: usize| {
            let end = at + find.len();
            let (a, b) = (&self.words[word(at)], &self.words[word(end - 1)]);
            let whole = matches!(self.text.as_bytes()[end], b' ' | b'\n');
            Quote { media: a.id.media, talk: a.id.talk, words: a.id.n..b.id.n + 1, start: a.start, whole }
        };
        let mut all: Vec<Quote> = self.text.match_indices(&find).map(|m| hit(m.0)).filter(|q| q.whole || letters > 2).collect();
        all.sort_by_key(|q| !q.whole);
        all
    }
}

impl Places {
    pub fn new(p: &Project) -> Places {
        let others = p.media.iter().filter(|m| m.is_line() && m.id != p.open).map(|m| m.id);
        let lines = [p.open].into_iter().chain(others).map(|id| {
            let mut p = p.clone();
            p.open_line(id);
            // a clip on a silent track lies there all the same
            p.tracks.iter_mut().for_each(|t| t.mute = false);
            let t = p.transcript();
            let starts: HashMap<Id, i64> = p.tracks.iter().flat_map(|t| &t.clips).map(|c| (c.id, c.start)).collect();
            let all = t.lanes().into_iter().flatten().map(|i| {
                let w = &t.words[i];
                let at = ((w.from + 1e-6).floor() as i64).max(starts.get(&w.clip).copied().unwrap_or(0));
                Heard { word: w.word, track: w.track, site: Site { line: id, at, clip: w.clip } }
            });
            let all: Vec<Heard> = all.collect();
            let mut by_word: HashMap<WordId, Vec<usize>> = HashMap::with_capacity(all.len());
            all.iter().enumerate().for_each(|(i, h)| by_word.entry(h.word).or_default().push(i));
            (all, by_word)
        });
        Places(lines.collect())
    }

    /// Where all of it is heard in one go, in order: on the open timeline, or else on the first of the others that has it. Empty when
    /// it is on none, or a word of it was cut out.
    pub fn of(&self, q: &Quote) -> Vec<Site> {
        let (len, word) = (q.words.len(), |n: usize| WordId { media: q.media, talk: q.talk, n });
        let on = |(all, by_word): &(Vec<Heard>, HashMap<WordId, Vec<usize>>)| -> Vec<Site> {
            let from = |i: &usize| {
                let is = |k: usize, n: usize| all.get(k).is_some_and(|h| h.word == word(q.words.start + n) && h.track == all[*i].track);
                // a clip that is played backwards says it the other way round
                let back = || i.checked_sub(len - 1).filter(|a| (0..len).all(|n| is(i - n, n)) && *a < all.len());
                (0..len).all(|n| is(i + n, n)).then_some(*i).or_else(back).map(|i| all[i].site)
            };
            let mut found: Vec<Site> = by_word.get(&word(q.words.start)).into_iter().flatten().filter_map(from).collect();
            found.sort_by_key(|p| p.at);
            found
        };
        self.0.iter().map(on).find(|p| !p.is_empty()).unwrap_or_default()
    }

    /// Two microphones in one file hear the same: keep one of them, rather the one that is on a timeline.
    pub fn once(&self, all: Vec<Quote>) -> Vec<Quote> {
        if all.iter().all(|q| q.talk == 0) {
            return all;
        }
        let mut order: Vec<usize> = (0..all.len()).collect();
        order.sort_by_key(|i| (all[*i].media, all[*i].start));
        let mut kept: Vec<usize> = vec![];
        for i in order {
            let same = |k: &usize| {
                (all[*k].media, all[i].start - all[*k].start <= ECHO, all[*k].talk != all[i].talk) == (all[i].media, true, true)
            };
            match kept.last_mut().filter(|k| same(k)) {
                Some(k) => *k = if self.of(&all[*k]).is_empty() && !self.of(&all[i]).is_empty() { i } else { *k },
                None => kept.push(i),
            }
        }
        kept.sort();
        kept.into_iter().map(|i| all[i].clone()).collect()
    }
}

impl Project {
    fn said(&self, q: &Quote) -> &[Said] {
        self.media(q.media).and_then(|m| m.talks.get(q.talk)).map_or(&[], |t| &t.words)
    }

    /// the words of the sentence around it
    fn sentence(&self, q: &Quote) -> Range<usize> {
        let words = self.said(q);
        let ends = |i: usize| ends_with(&words[i].text, STOPS) || words[i + 1].start - words[i].end >= PAUSE;
        let from = (q.words.start.saturating_sub(LONG)..q.words.start).rev().find(|i| ends(*i)).map(|i| i + 1);
        let last = words.len() - 1;
        let to = (q.words.end - 1..last.min(q.words.end + LONG)).find(|i| ends(*i)).unwrap_or(last.min(q.words.end + LONG));
        from.unwrap_or(q.words.start.saturating_sub(LONG))..to + 1
    }

    /// From when to when that sentence lasts, in seconds of its file, with a little air.
    pub fn sentence_part(&self, q: &Quote) -> (f64, f64) {
        let (words, r) = (self.said(q), self.sentence(q));
        let (from, to) = (words[r.start].start, words[r.end - 1].end);
        let before = r.start.checked_sub(1).map_or(from, |i| (from - words[i].end).max(0) / 2);
        let after = words.get(r.end).map_or(AIR, |w| (w.start - to).max(0) / 2);
        ((from - before.min(AIR)) as f64 / 1000.0, (to + after.min(AIR)) as f64 / 1000.0)
    }

    /// How to show it: what is said before in the same sentence, the words themselves, and how it goes on. A word under a beep has
    /// stars, as everywhere.
    pub fn quoted(&self, q: &Quote) -> [String; 3] {
        const BEFORE: usize = 36;
        const AFTER: usize = 140;
        let (words, sentence) = (self.said(q), self.sentence(q));
        let long = |i: usize| words[i].text.chars().count() + 1;
        let mut room = BEFORE;
        let fits = |i: &usize| room.checked_sub(long(*i)).inspect(|left| room = *left).is_some();
        let from = (sentence.start..q.words.start).rev().take_while(fits).last().unwrap_or(q.words.start);
        let mut room = AFTER;
        let fits = |i: &usize| room.checked_sub(long(*i)).inspect(|left| room = *left).is_some();
        let to = (q.words.end..words.len()).take_while(fits).last().map_or(q.words.end, |i| i + 1);
        let shown = |i: usize| {
            let id = WordId { media: q.media, talk: q.talk, n: i };
            if self.is_hidden(id) { Said { text: starred(&words[i].text), ..words[i].clone() } } else { words[i].clone() }
        };
        let some: Vec<Said> = (from..to).map(shown).collect();
        let whole = joined(&some);
        let upto = |i: usize| joined(&some[..i - from]).len();
        let (a, b) = (upto(q.words.start), upto(q.words.end));
        let a = a + whole[a..b].starts_with(' ') as usize;
        let more = if from > sentence.start { "… " } else { "" };
        [format!("{more}{}", &whole[..a]), whole[a..b].into(), whole[b..].into()]
    }
}
