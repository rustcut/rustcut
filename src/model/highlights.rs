//! Which moments of a long recording stand out, and short clips around them. Nothing here understands what happens: it goes by
//! how loud it is, how much the picture changes, and who calls out in a transcript, each compared with what is usual in this
//! recording. A quiet great moment is not found, a door that slams can be.
use super::beep::swears;
use super::filler::knows_swears;
use super::spoken::{STOPS, bare, ends_with};
use crate::model::*;
use std::collections::{BTreeMap, BTreeSet};

/// seconds between two numbers of `Lively`
pub const MOMENT: f64 = 0.1;
/// what rustcut calls them, in markers, parts and timelines
// stays English
pub const HIGHLIGHT: &str = "Highlight";

/// dB below which there is nothing
const SILENT: f32 = -50.0;
/// seconds around a moment that say what is usual there
const AROUND: f64 = 150.0;
/// heat of a moment that is worth a look
const LEAST: f32 = 0.22;
/// nothing shorter is suggested, in seconds
const SHORTEST: f64 = 5.0;

/// What is heard in one sound track of a file, a number for every `MOMENT`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ear {
    /// dB of everything, and of the tones that get stronger when somebody raises their voice
    pub loud: Vec<f32>,
    pub voice: Vec<f32>,
    /// 0 to 1, how much it goes on and off in a steady rhythm as in laughing
    pub bursts: Vec<f32>,
}

/// How lively a part of a file is, from second `from` to `to`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lively {
    pub from: f64,
    pub to: f64,
    pub ears: Vec<Ear>,
    /// how much of the picture changes, 0 to 1. Empty when nobody can tell
    pub moves: Vec<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reason {
    Loud,
    Voice,
    Bursts,
    Moves,
    /// what somebody called out
    Words(String),
}

/// A suggestion, in seconds of the file.
#[derive(Clone, Debug, PartialEq)]
pub struct Highlight {
    pub from: f64,
    pub to: f64,
    pub peak: f64,
    pub why: Vec<Reason>,
}

/// What a recording is compared with itself.
#[derive(Clone, Debug, Default)]
pub struct Heat {
    from: f64,
    to: f64,
    /// for each step: loud, voice, bursts, moves, words
    parts: [Vec<f32>; 5],
    all: Vec<f32>,
    /// dB of the loudest track
    level: Vec<f32>,
    words: Vec<Spoken>,
}

#[derive(Clone, Debug)]
struct Spoken {
    from: f64,
    to: f64,
    text: String,
    called: bool,
}

fn part_of(v: &mut [f32], k: f64) -> f32 {
    if v.is_empty() {
        return f32::MIN;
    }
    let n = ((v.len() - 1) as f64 * k) as usize;
    *v.select_nth_unstable_by(n, f32::total_cmp).1
}

/// The middle of the numbers of a second, so a click or a knock on the microphone does not count.
fn steady(v: &[f32]) -> Vec<f32> {
    let near = |i: usize| &v[i.saturating_sub(4)..(i + 5).min(v.len())];
    (0..v.len()).map(|i| part_of(&mut near(i).to_vec(), 0.5)).collect()
}

fn averaged(v: &[f32], secs: f64) -> Vec<f32> {
    let half = (secs / MOMENT / 2.0) as usize;
    let mut sums = vec![0f64];
    v.iter().for_each(|x| sums.push(sums[sums.len() - 1] + *x as f64));
    let at = |i: usize| {
        let (a, b) = (i.saturating_sub(half), (i + half + 1).min(v.len()));
        ((sums[b] - sums[a]) / (b - a) as f64) as f32
    };
    (0..v.len()).map(at).collect()
}

/// How far each of these dB is above what is usual around it: 0 for that and below, 1 for a lot. What goes on for minutes is
/// usual, however loud it is.
fn unusual(v: &[f32]) -> Vec<f32> {
    let mut heard: Vec<f32> = v.iter().copied().filter(|x| *x > SILENT).collect();
    if heard.is_empty() {
        return vec![0.0; v.len()];
    }
    let most = part_of(&mut heard, 0.8);
    // a voice behind a limiter gets louder by a few dB where another one does by twenty
    let spread = ((most - part_of(&mut heard, 0.5)) / 0.84).clamp(1.0, 3.0);
    const EVERY: usize = 100;
    let around = (AROUND / MOMENT) as usize;
    let places: Vec<f32> = (0..=v.len() / EVERY)
        .map(|k| {
            let at = k * EVERY;
            let near = &v[at.saturating_sub(around).min(v.len())..(at + around).min(v.len())];
            // after a long silence the first word is nothing special
            part_of(&mut near.to_vec(), 0.8).max(most - 4.0)
        })
        .collect();
    let usual = |i: usize| {
        let (k, x) = (i / EVERY, (i % EVERY) as f32 / EVERY as f32);
        places[k] * (1.0 - x) + places[(k + 1).min(places.len() - 1)] * x
    };
    v.iter().enumerate().map(|(i, x)| (((x - usual(i)) / spread - 1.5) / 3.5).clamp(0.0, 1.3)).collect()
}

// stays English
const CALLS: &str = " wow whoa woah omg yay lol вау ого ура офигеть обалдеть капец жесть ";

/// something one calls out, `latin` as in `swears`
fn called(text: &str, latin: bool) -> bool {
    let w = bare(text);
    let letters: Vec<char> = w.chars().collect();
    let drawn = letters.windows(3).any(|l| l[0] == l[1] && l[1] == l[2] && l[0].is_alphabetic());
    let laughs = ["haha", "хаха", "ахах"].iter().any(|l| w.contains(l));
    !w.is_empty() && (ends_with(text, "!！") || drawn || laughs || CALLS.contains(&format!(" {w} ")) || swears(text, latin))
}

fn spoken(m: &Media, (from, to): (f64, f64)) -> Vec<Spoken> {
    let mut out = vec![];
    for t in &m.talks {
        let latin = knows_swears(&t.words.iter().map(|w| bare(&w.text)).collect::<Vec<_>>());
        let secs = |w: &Said| (w.start as f64 / 1000.0, w.end as f64 / 1000.0);
        let mine = t.words.iter().filter(|w| secs(w).1 > from && secs(w).0 < to);
        out.extend(mine.map(|w| Spoken { from: secs(w).0, to: secs(w).1, text: w.text.clone(), called: called(&w.text, latin) }));
    }
    out.sort_by(|a, b| a.from.total_cmp(&b.from));
    out
}

impl Heat {
    /// Takes a second for a recording of hours, not for the ui thread.
    pub fn new(l: &Lively, m: &Media) -> Heat {
        let n = ((l.to - l.from) / MOMENT - 1e-6).ceil().max(0.0) as usize;
        let most = |parts: Vec<Vec<f32>>, none: f32| -> Vec<f32> {
            (0..n).map(|i| parts.iter().filter_map(|p| p.get(i)).fold(none, |a, b| a.max(*b))).collect()
        };
        let of = |which: fn(&Ear) -> &Vec<f32>| most(l.ears.iter().map(|e| unusual(&steady(which(e)))).collect(), 0.0);
        let (loud, voice) = (of(|e| &e.loud), of(|e| &e.voice));
        let rhythm = |e: &Ear| {
            // music has one all the time
            let usual = part_of(&mut e.bursts.clone(), 0.9).clamp(0.2, 1.0);
            let heard = |i: usize| e.loud.get(i).is_some_and(|x| *x > SILENT);
            let over = e.bursts.iter().enumerate().map(|(i, b)| if heard(i) { (b - usual).max(0.0) * 1.6 } else { 0.0 });
            over.collect::<Vec<f32>>()
        };
        let bursts = most(l.ears.iter().map(|e| averaged(&rhythm(e), 1.0)).collect(), 0.0);
        let db: Vec<f32> = averaged(&l.moves, 5.0).iter().map(|v| 20.0 * v.max(1e-4).log10()).collect();
        let moves = most(vec![unusual(&db)], 0.0);

        let said = spoken(m, (l.from, l.to));
        let count = said.iter().filter(|w| w.called).count();
        // some models put "!" behind everything
        let weight = (0.5 * (l.to - l.from) / (15.0 * count.max(1) as f64)).min(0.5) as f32;
        let mut words = vec![0f32; n];
        for w in said.iter().filter(|w| w.called) {
            let at = |t: f64| (((t - l.from) / MOMENT).max(0.0) as usize).min(n);
            words[at(w.from - 1.5)..at(w.to + 1.5)].iter_mut().for_each(|v| *v = (*v + weight).min(1.0));
        }
        let sum = |i: usize| {
            let (a, b) = (loud[i].max(voice[i]), loud[i].min(voice[i]));
            a + 0.25 * b + 0.5 * bursts[i] + 0.6 * moves[i] + 0.7 * words[i]
        };
        let all = averaged(&(0..n).map(sum).collect::<Vec<_>>(), 2.0);
        let level = averaged(&most(l.ears.iter().map(|e| e.loud.clone()).collect(), -90.0), 0.3);
        Heat { from: l.from, to: l.to, parts: [loud, voice, bursts, moves, words], all, level, words: said }
    }

    /// The most that goes on between two seconds, about 0 to 1.
    pub fn most(&self, from: f64, to: f64) -> f32 {
        self.all[self.at(from)..self.at(to).max(self.at(from) + 1).min(self.all.len())].iter().fold(0.0, |a, v| a.max(*v))
    }
    /// How loud it is there, 0 to 1.
    pub fn loud(&self, from: f64, to: f64) -> f32 {
        let all = &self.level[self.at(from)..self.at(to).max(self.at(from) + 1).min(self.level.len())];
        all.iter().fold(0f32, |a, v| a.max((v + 50.0) / 45.0)).min(1.0)
    }
    fn at(&self, secs: f64) -> usize {
        (((secs - self.from) / MOMENT + 0.01).max(0.0) as usize).min(self.all.len().saturating_sub(1))
    }

    /// Up to `many` suggestions of at most `secs` seconds, the best first. They never overlap.
    pub fn pick(&self, many: usize, secs: f64) -> Vec<Highlight> {
        let secs = secs.min(self.to - self.from);
        let mut heat = self.all.clone();
        let mut out: Vec<Highlight> = vec![];
        while out.len() < many {
            let Some((i, top)) = heat.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0))) else { break };
            if top < LEAST {
                break;
            }
            let peak = self.from + (i as f64 + 0.5) * MOMENT;
            let lo = out.iter().map(|h| h.to).filter(|t| *t <= peak).fold(self.from, f64::max);
            let hi = out.iter().map(|h| h.from).filter(|t| *t >= peak).fold(self.to, f64::min);
            // the rest of a moment that is longer is no other one
            let (begins, ends) = self.moment(peak, top);
            heat[self.at(begins - 2.0)..=self.at(ends + 2.0)].fill(0.0);
            if let Some(h) = self.around((begins, peak, ends), (lo, hi), secs) {
                heat[self.at(h.from)..=self.at(h.to)].fill(0.0);
                out.push(h);
            }
        }
        out
    }

    /// From when to when it goes on around a peak of this heat.
    fn moment(&self, peak: f64, top: f32) -> (f64, f64) {
        let hot = |i: usize| self.all[i] > 0.35 * top;
        // it goes on over a breath
        let run = |way: &mut dyn Iterator<Item = usize>| {
            let (mut last, mut rest) = (self.at(peak), 0);
            for i in way {
                rest = if hot(i) { 0 } else { rest + 1 };
                if rest > (2.0 / MOMENT) as usize {
                    break;
                }
                last = if hot(i) { i } else { last };
            }
            self.from + last as f64 * MOMENT
        };
        (run(&mut (0..self.at(peak)).rev()), run(&mut (self.at(peak)..self.all.len())) + MOMENT)
    }

    /// From before a moment to after it, None when there is no room for that.
    fn around(&self, (begins, peak, ends): (f64, f64, f64), (lo, hi): (f64, f64), secs: f64) -> Option<Highlight> {
        if hi - lo < SHORTEST.min(secs) || hi - lo < secs / 3.0 {
            return None;
        }
        let secs = secs.min(hi - lo);
        let spare = secs - (ends - begins);
        // what led to it is worth more than what follows
        let start = if spare > secs * 0.25 { begins - spare * 0.65 } else { (peak - secs * 0.6).max(begins - secs * 0.2) };
        let start = start.clamp(lo, (hi - secs).max(lo));
        let loose = (secs / 8.0).min(3.0);
        // earlier, and what follows the moment would be cut off
        let first = ((ends + 1.0).min(hi).max(peak) - secs).clamp(start - loose, start);
        let fits = first.max(lo)..=(start + loose).min(peak - 1.0).max(start);
        let from = if start <= self.from { start } else { self.quiet(fits, start, true) };
        let end = (from + secs).min(hi);
        let least = (end - 2.0 * loose).max((ends + 1.0).min(end - loose / 2.0)).max(peak + 1.0).min(end);
        let to = if end >= self.to - 1.0 { end } else { self.quiet(least..=end, end - loose / 2.0, false) };
        Some(Highlight { from, to, peak, why: self.why(begins - 0.5, ends + 0.5) })
    }

    /// The best place for a cut: where it is quiet, between two words, rather where a sentence begins or ends.
    fn quiet(&self, within: std::ops::RangeInclusive<f64>, want: f64, begins: bool) -> f64 {
        let (a, b) = (*within.start(), *within.end());
        let near = || {
            let i = self.words.partition_point(|w| w.from < a - 10.0);
            self.words[i..].iter().take_while(|w| w.from < b + 10.0)
        };
        let cost = |t: f64| {
            let inside = near().any(|w| w.from < t && t < w.to);
            let before = near().filter(|w| w.to <= t).max_by(|x, y| x.to.total_cmp(&y.to));
            let after = near().find(|w| w.from >= t);
            let gap = after.map_or(t + 1.0, |w| w.from) - before.map_or(t - 1.0, |w| w.to);
            let sentence = !self.words.is_empty() && (gap > 0.7 || before.is_some_and(|w| ends_with(&w.text, STOPS)));
            let air = if begins { after.map_or(1.0, |w| w.from - t) } else { before.map_or(1.0, |w| t - w.to) };
            self.level[self.at(t)].max(-60.0) as f64 + (t - want).abs() + if inside { 60.0 } else { 0.0 }
                - if sentence { 12.0 } else { 0.0 }
                - air.clamp(0.0, 0.15) * 20.0
        };
        let steps = (0..=((b - a) / MOMENT) as usize).map(|i| a + i as f64 * MOMENT);
        // words can follow each other closer than that
        let gaps = near().zip(near().skip(1)).map(|(x, y)| (x.to + y.from) / 2.0).filter(|t| within.contains(t));
        steps.chain(gaps).chain([b]).min_by(|x, y| cost(*x).total_cmp(&cost(*y))).unwrap_or(want)
    }

    fn why(&self, from: f64, to: f64) -> Vec<Reason> {
        let top = |k: usize| self.parts[k][self.at(from)..=self.at(to)].iter().fold(0f32, |a, v| a.max(*v));
        let weighed = [top(0), top(1), top(2) * 0.5, top(3) * 0.6, top(4) * 0.7];
        let most = weighed.iter().fold(0f32, |a, v| a.max(*v));
        let mut order: Vec<usize> = (0..5).filter(|k| weighed[*k] >= (most * 0.35).max(0.05)).collect();
        // both hear the same, the one that says more is enough
        if order.contains(&0) && order.contains(&1) {
            let less = if weighed[1] > weighed[0] * 1.15 { 0 } else { 1 };
            order.retain(|k| *k != less);
        }
        order.sort_by(|a, b| weighed[*b].total_cmp(&weighed[*a]));
        let name = |k| match k {
            0 => Reason::Loud,
            1 => Reason::Voice,
            2 => Reason::Bursts,
            3 => Reason::Moves,
            _ => Reason::Words(self.call(from, to)),
        };
        order.into_iter().map(name).collect()
    }

    /// what is called out there, with the words that lead to it
    fn call(&self, from: f64, to: f64) -> String {
        let here = |w: &Spoken| w.called && w.to > from - 1.5 && w.from < to + 1.5;
        let Some(end) = self.words.iter().position(here) else { return String::new() };
        let mut first = end;
        while first > 0 && end - first < 5 {
            let (a, b) = (&self.words[first - 1], &self.words[first]);
            if ends_with(&a.text, STOPS) || b.from - a.to > 0.7 {
                break;
            }
            first -= 1;
        }
        self.words[first..=end].iter().map(|w| w.text.trim()).collect::<Vec<_>>().join(" ")
    }
}

/// What was looked through: a file, or what a clip shows of it with everything that is grouped with that.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Looked {
    File(Id),
    Clip(Id),
}

impl Project {
    pub fn media_looked(&self, of: Looked) -> Option<&Media> {
        match of {
            Looked::File(m) => self.media(m),
            Looked::Clip(c) => self.media_of(self.clip(c)?),
        }
    }

    /// Which frames of a clip show this part, counted from its start. None when it is trimmed off.
    pub fn frames_of(&self, c: &Clip, h: &Highlight) -> Option<(i64, i64)> {
        let fps = self.fps;
        let (a, b) = match c.frame_at(h.from, fps).zip(c.frame_at(h.to, fps)) {
            Some((a, b)) => (a.min(b), a.max(b)),
            None => {
                // played by keyframes: the seconds around the first time the moment comes up
                let peak = c.when(&[h.peak], fps).first()?.1;
                (peak - (h.peak - h.from) * fps.f64(), peak + (h.to - h.peak) * fps.f64())
            }
        };
        let (a, b) = ((a.round() as i64).max(0), (b.round() as i64).min(c.len));
        (b - a >= 2).then_some((a, b))
    }

    /// The clip that shows it: this one, or the piece of it after somebody has cut it meanwhile.
    fn showing(&self, id: Id, h: &Highlight) -> Option<&Clip> {
        let c = self.clip(id)?;
        let shows = |x: &&Clip| x.media() == c.media() && x.when(&[h.peak], self.fps).iter().any(|w| (0.0..x.len as f64).contains(&w.1));
        Some(c).filter(shows).or_else(|| self.pieces(id).find(shows))
    }
    fn pieces(&self, id: Id) -> impl Iterator<Item = &Clip> {
        let family = self.clip(id).map(|c| c.family());
        self.tracks.iter().filter(|t| !t.lock).flat_map(|t| &t.clips).filter(move |c| Some(c.family()) == family)
    }

    /// Markers as long as the suggestions, on the clip or on every clip of the open timeline that shows the file. A file that
    /// lies nowhere gets kept parts instead. Gives how many, and whether they are on the timeline.
    pub fn mark_highlights(&mut self, of: Looked, all: &[(Highlight, String)], color: [u8; 3]) -> (usize, bool) {
        let open = self.tracks.iter().filter(|t| !t.lock).flat_map(|t| &t.clips);
        let clips: Vec<Clip> = match of {
            Looked::Clip(id) => self.pieces(id).filter(|c| c.media() == self.clip(id).and_then(|c| c.media())).cloned().collect(),
            Looked::File(m) => open.filter(|c| c.media() == Some(m) && !c.freeze).cloned().collect(),
        };
        let mut count = 0;
        for c in &clips {
            let marks: Vec<Marker> = all
                .iter()
                .filter_map(|(h, note)| {
                    let (a, b) = self.frames_of(c, h)?;
                    Some(Marker { t: a, len: b - a, name: HIGHLIGHT.into(), note: note.clone(), color, found: true })
                })
                .collect();
            count += marks.len();
            let Some(c) = self.clip_mut(c.id).filter(|_| !marks.is_empty()) else { continue };
            c.marks.retain(|m| !(m.found && m.name == HIGHLIGHT));
            c.marks.extend(marks);
            c.marks.sort_by_key(|m| m.t);
        }
        if let (0, Looked::File(id)) = (count, of)
            && let Some(m) = self.media.iter_mut().find(|m| m.id == id)
        {
            for (h, _) in all {
                let name = (1..).map(|n| format!("{HIGHLIGHT} {n}")).find(|n| m.parts.iter().all(|p| p.name != *n)).unwrap();
                m.parts.push(Part { name, from: h.from, to: h.to });
            }
            return (all.len(), false);
        }
        (count, true)
    }

    /// The clips that show a suggestion, from frame 0 on, with the kind of their track.
    fn clips_of(&mut self, of: Looked, h: &Highlight) -> Vec<(TrackKind, Clip)> {
        let id = match of {
            Looked::File(m) => return self.clip_of_part(m, h.from, h.to, Take::Both, 0).into_iter().collect(),
            Looked::Clip(id) => id,
        };
        let Some((id, at, (a, b))) = self.showing(id, h).and_then(|c| Some((c.id, c.start, self.frames_of(c, h)?))) else { return vec![] };
        let (from, to, ids) = (at + a, at + b, self.with_groups(&[id].into()));
        let mut p = self.clone();
        p.cut_loose(&ids);
        let (mut out, mut groups) = (vec![], BTreeMap::new());
        for t in &p.tracks {
            for c in t.clips.iter().filter(|c| ids.contains(&c.id) && c.start < to && c.end() > from) {
                let mut c = p.part_of(c, from, to);
                c.forget_cuts();
                c.marks.retain(|m| m.name != HIGHLIGHT);
                (c.trans, c.seam, c.start, c.id) = (None, Seam::None, c.start - from, self.id());
                c.group = c.group.map(|g| *groups.entry(g).or_insert_with(|| self.id()));
                out.push((t.kind, c));
            }
        }
        out
    }

    /// The suggestions one after the other behind everything on the open timeline. Gives their clips.
    pub fn highlights_in_a_row(&mut self, of: Looked, all: &[Highlight], frame: &dyn Fn(&Project, &mut Clip)) -> BTreeSet<Id> {
        let mut new = BTreeSet::new();
        for h in all {
            let clips = self.clips_of(of, h);
            let main = self.of_kind(TrackKind::Video).first().copied().filter(|t| !self.tracks[*t].lock);
            let picture = clips.iter().any(|c| c.0 == TrackKind::Video);
            // with the magnet on the main track has no gap, music can go on below it
            let at = match main.filter(|_| self.magnetic && picture) {
                Some(t) => self.tracks[t].clips.last().map_or(0, |c| c.end()),
                None => self.tracks.iter().filter_map(|t| t.clips.last()).map(|c| c.end()).max().unwrap_or(0),
            };
            for (kind, mut c) in clips {
                c.start += at;
                frame(self, &mut c);
                new.insert(c.id);
                match main.filter(|t| kind == TrackKind::Video && self.tracks[*t].free(c.start, c.end())) {
                    Some(t) => {
                        self.tracks[t].clips.push(c);
                        self.tracks[t].sort();
                    }
                    None => self.place(kind, c),
                }
            }
        }
        new
    }

    /// The same on new timelines of this size, all on one or each on its own. Gives the timelines.
    pub fn highlights_apart(
        &mut self,
        of: Looked,
        all: &[Highlight],
        each: bool,
        size: (u32, u32),
        frame: &dyn Fn(&Project, &mut Clip),
    ) -> Vec<Id> {
        let groups: Vec<&[Highlight]> = if each { all.chunks(1).collect() } else { vec![all] };
        let mut out = vec![];
        for group in groups.into_iter().filter(|g| !g.is_empty()) {
            let clips: Vec<Vec<(TrackKind, Clip)>> = group.iter().map(|h| self.clips_of(of, h)).collect();
            if clips.iter().all(|c| c.is_empty()) {
                continue;
            }
            let (id, name) = (self.new_line(), self.free_name(if each { HIGHLIGHT } else { "Highlights" }, 1));
            self.media.iter_mut().filter(|m| m.id == id).for_each(|m| m.name = name.clone());
            self.change_line(id, |p| {
                if size != (p.w, p.h) {
                    p.set_canvas(size);
                }
                let mut at = 0;
                for (kind, mut c) in clips.into_iter().flat_map(|c| {
                    let (from, long) = (at, c.iter().map(|c| c.1.end()).max().unwrap_or(0));
                    at += long;
                    c.into_iter().map(move |(k, c)| (k, Clip { start: c.start + from, ..c }))
                }) {
                    frame(p, &mut c);
                    p.place(kind, c);
                }
                // where only the sound goes on, the picture waits for its place
                let main = p.of_kind(TrackKind::Video).first().map(|&t| &p.tracks[t].clips);
                let gap = main.is_some_and(|c| c.first().is_some_and(|c| c.start > 0) || c.windows(2).any(|w| w[0].end() != w[1].start));
                p.magnetic &= !gap;
            });
            out.push(id);
        }
        out
    }
}
