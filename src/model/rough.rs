//! A first cut made of raw footage and a song, on a timeline of its own. Nothing here understands what a picture shows: it goes by
//! what was measured (media/footage.rs) and by how loud the song is where. What comes out are ordinary clips.
use super::animation::random;
use super::beat::Beats;
use super::spoken::{STOPS, ends_with};
use crate::model::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// About so many seconds are between two looks at a file, and exactly as many between two numbers of a `Tune`.
pub const GLANCE: f64 = 0.1;
/// what rustcut calls the timelines
// stays English
pub const ROUGH: &str = "Rough cut";

pub type Sign = [u8; 96];
/// How much of what moves is in each sixteenth of a picture, across and down. In sum about 255.
pub type Busy = [[u8; 16]; 2];

/// What was measured at one moment of a file.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Glance {
    /// how bright, and how much that differs over the picture, 0 to 1
    pub light: f32,
    pub spread: f32,
    /// about 1 for sharp, None when nobody can tell
    pub sharp: Option<f32>,
    /// how far the camera went in `GLANCE`, right and down, in heights of the picture. None: nobody can say where to
    pub camera: Option<[f32; 2]>,
    /// how much changed that did not go with the camera, 0 to 1, and where
    pub moves: f32,
    pub at: Busy,
    pub sign: Sign,
}

/// A part of a file that was looked at, in its seconds.
#[derive(Clone, PartialEq, Debug)]
pub struct Stretch {
    pub from: f64,
    pub to: f64,
    /// seconds from one glance to the next: always as many pictures, or a steady pan would stutter
    pub step: f64,
    pub glances: Vec<Glance>,
    /// where another shot begins
    pub cuts: Vec<f64>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Footage {
    pub parts: Vec<Stretch>,
}

/// How loud a song is over time, in dB for every `GLANCE`: all of it, and its bass.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Tune {
    pub beats: Beats,
    pub loud: Vec<f32>,
    pub low: Vec<f32>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mood {
    Calm,
    #[default]
    Lively,
    Hard,
}

/// what is heard of the footage itself
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum OwnSound {
    Mute,
    #[default]
    Quiet,
    Keep,
}

/// Why a part of the footage was left out.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Unfit {
    Dark,
    Blurred,
    Shaky,
    Still,
    Twice,
    Short,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Wish {
    /// None: as long as the song, or as the footage gives without one
    pub secs: Option<f64>,
    pub tall: bool,
    pub mood: Mood,
    pub own: OwnSound,
    /// another number, another cut
    pub seed: u64,
    /// flaws that do not matter this time
    pub allow: BTreeSet<Unfit>,
}

/// What a rough cut was made of.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct MadeOf {
    pub line: Id,
    pub shots: usize,
    pub files: usize,
    pub secs: f64,
    /// how many places were left out for what
    pub left: BTreeMap<Unfit, usize>,
    /// the cuts are on beats, and where in the cut the song lets go, in seconds
    pub beat: bool,
    pub drop: Option<f64>,
    /// the footage did not last for the length that was asked for
    pub short: bool,
}

// how long a shot is in quiet and in loud parts of a song, and where it lets go, in seconds
fn lengths(m: Mood) -> [f64; 3] {
    match m {
        Mood::Calm => [5.0, 3.0, 5.0],
        Mood::Lively => [3.0, 1.2, 2.2],
        Mood::Hard => [1.8, 0.6, 1.6],
    }
}
/// nothing shorter is a shot
const SHORTEST: f64 = 0.35;
/// what may be left before the song lets go, and at the end
fn rest(m: Mood) -> f64 {
    (lengths(m)[1] * 0.6).max(SHORTEST)
}
/// nobody looks at one photo for longer, in seconds
const PHOTO: f64 = 6.0;
/// seconds from a change of shot that are not used, its moment is only known to a glance
const EDGE: f64 = 0.05;
/// dB that the footage is under the song when it should be quiet
const UNDER: f32 = -16.0;

fn part_of(v: &mut [f32], k: f64) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let n = ((v.len() - 1) as f64 * k).round() as usize;
    *v.select_nth_unstable_by(n, f32::total_cmp).1
}
fn mean(v: &[f32]) -> f32 {
    v.iter().sum::<f32>() / v.len().max(1) as f32
}
/// how different two tiny pictures are, 0 to 1
fn apart(a: &Sign, b: &Sign) -> f32 {
    a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as f32).sum::<f32>() / 96.0 / 255.0
}

// the song

impl Tune {
    /// dB of a part of it, from second to second
    fn level(v: &[f32], from: f64, to: f64) -> f32 {
        let at = |t: f64| ((t / GLANCE).round().max(0.0) as usize).min(v.len());
        let part = &v[at(from)..at(to).max(at(from))];
        if part.is_empty() { -90.0 } else { 10.0 * (part.iter().map(|d| 10f32.powf(d / 10.0)).sum::<f32>() / part.len() as f32).log10() }
    }
    fn secs(&self) -> f64 {
        self.loud.len() as f64 * GLANCE
    }
    /// The number of the beat at which the song lets go: a bar from which on it is a lot louder, above all its bass, and that is one of
    /// the loud ones. None when it goes on evenly.
    pub fn drop(&self) -> Option<usize> {
        let (at, bars) = (&self.beats.at, self.beats.bars());
        let after: Vec<f32> = at.windows(5).map(|w| Tune::level(&self.loud, w[0], w[4])).collect();
        let most = part_of(&mut after.clone(), 0.9);
        let grows = |i: usize| {
            let (from, to) = (at[i.saturating_sub(4)], *at.get(i + 8)?);
            let by = |v: &[f32], most: f32| (Tune::level(v, at[i], to) - Tune::level(v, from, at[i])).min(most);
            (i >= 4 && Tune::level(&self.loud, at[i], to) > most - 3.0).then(|| by(&self.loud, 24.0) + 0.5 * by(&self.low, 30.0))
        };
        let all = bars.into_iter().filter_map(|i| Some((i, grows(i)?)));
        let all: Vec<(usize, f32)> = all.filter(|a| a.1 > 6.0).collect();
        let most = all.iter().fold(0f32, |m, a| m.max(a.1));
        // of several that are about the same the first one
        all.iter().find(|a| a.1 > most - 2.0).map(|a| a.0)
    }
}

/// The moments a cut can be at, in seconds from its start.
#[derive(Clone, Debug)]
struct Grid {
    at: Vec<f64>,
    /// how many beats since the last bar began, and how many one has
    phase: Vec<usize>,
    bar: usize,
    /// how loud it is from each to the next, 0 for the quiet parts of the song and 1 for its loudest
    loud: Vec<f32>,
    drop: Option<usize>,
    /// second of the song it begins with
    from: f64,
    beat: bool,
}

impl Grid {
    /// without a song, or one without a beat: twice a second
    fn plain(secs: f64, tune: Option<&Tune>) -> Grid {
        let n = (secs * 2.0 + 1e-6).floor().max(1.0) as usize;
        let at: Vec<f64> = (0..=n).map(|i| i as f64 / 2.0).collect();
        // it begins and ends calmly
        let arc = |i: usize| (0.25 + 1.6 * (i as f32 / n as f32 * std::f32::consts::PI).sin()).min(0.6);
        let loud = tune.map_or_else(|| (0..n).map(arc).collect(), |t| heights(t, &at, 0.0));
        Grid { phase: (0..=n).map(|i| i % 4).collect(), bar: 4, loud, drop: None, from: 0.0, beat: false, at }
    }

    /// The part of a song that is `secs` long at most. The moment it lets go is in it, after about a third.
    fn of(tune: &Tune, secs: f64) -> Grid {
        let b = &tune.beats;
        if b.at.len() < 8 {
            return Grid::plain(secs.min(tune.secs()), Some(tune));
        }
        let (drop, bars, bar) = (tune.drop(), b.bars(), if b.bar > 1 { b.bar as usize } else { 4 });
        let end = tune.secs().min(b.at[b.at.len() - 1] + 2.0);
        let latest = end - secs;
        let want = drop.map_or(0.0, |d| b.at[d] - secs * 0.36).min(latest);
        let near = bars.iter().copied().filter(|i| b.at[*i] <= latest.max(b.at[bars[0]]) + 0.01);
        let first = near.min_by(|x, y| (b.at[*x] - want).abs().total_cmp(&(b.at[*y] - want).abs())).unwrap_or(bars[0]);
        // the whole song begins where it begins
        let whole = secs >= end - 1.0;
        let first = if whole { 0 } else { first };
        let from = if whole { 0.0 } else { b.at[first] };
        let lead = bars[0] % bar;
        let mut at: Vec<f64> = b.at[first..].iter().map(|t| t - from).take_while(|t| *t <= secs + 1e-6).collect();
        let mut phase: Vec<usize> = (first..first + at.len()).map(|i| (i + bar - lead) % bar).collect();
        let mut before = 0;
        if at[0] > SHORTEST {
            // what the song has before its first beat belongs to the first shot
            at.insert(0, 0.0);
            phase.insert(0, (phase[0] + bar - 1) % bar);
            before = 1;
        } else {
            at[0] = 0.0;
        }
        if whole && secs - at[at.len() - 1] > SHORTEST {
            at.push(secs.min(tune.secs()));
            phase.push((phase[phase.len() - 1] + 1) % bar);
        }
        let n = at.len();
        let drop = drop.and_then(|d| (d + before).checked_sub(first)).filter(|d| (1..n.saturating_sub(2)).contains(d));
        Grid { loud: heights(tune, &at, from), at, phase, bar, drop, from, beat: true }
    }
    fn end(&self) -> usize {
        self.at.len() - 1
    }
    fn secs(&self, i: usize, n: usize) -> f64 {
        self.at[i + n] - self.at[i]
    }
    fn height(&self, i: usize, n: usize) -> f32 {
        mean(&self.loud[i..(i + n).clamp(i + 1, self.loud.len())])
    }
}

/// How loud a song is between these moments, each together with the bar it is in.
fn heights(t: &Tune, at: &[f64], from: f64) -> Vec<f32> {
    let n = (t.secs() / 2.0) as usize;
    let mut all: Vec<f32> = (0..n).map(|i| Tune::level(&t.loud, i as f64 * 2.0, i as f64 * 2.0 + 2.0)).filter(|d| *d > -60.0).collect();
    let (low, high) = (part_of(&mut all, 0.12), part_of(&mut all, 0.9));
    let one = |i: usize| {
        let around = at[(i + 4).min(at.len() - 1)].max(at[i] + 1.0);
        // one that is as loud everywhere has no quiet parts
        let d = if high - low < 3.0 { 0.65 } else { (Tune::level(&t.loud, from + at[i], from + around) - low) / (high - low) };
        d.clamp(0.0, 1.0)
    };
    (0..at.len() - 1).map(one).collect()
}

// the footage

/// A good part of one shot.
#[derive(Clone, Debug)]
struct Run {
    /// which of the files, and the seconds in it
    file: usize,
    from: f64,
    to: f64,
    step: f64,
    still: bool,
    /// sums over its glances from the first on: how lively among all of them, and how lively by itself
    sums: Vec<[f32; 2]>,
    busy: Vec<Busy>,
    sign: Sign,
    sharp: f32,
}

impl Run {
    /// means of what `sums` has, for a part of it
    fn mean(&self, from: f64, to: f64) -> [f32; 2] {
        let (a, b) = self.part(from, to);
        if b <= a { [0.5; 2] } else { std::array::from_fn(|i| (self.sums[b][i] - self.sums[a][i]) / (b - a) as f32) }
    }
}

impl Run {
    /// the glances of a part of it
    fn part(&self, from: f64, to: f64) -> (usize, usize) {
        let at = |t: f64| (((t - self.from) / self.step).round().max(0.0) as usize).min(self.sums.len() - 1);
        (at(from), at(to))
    }
    /// Where to look, 0 to 1 across (0) or down (1), when only this share of the picture is seen: where most of what moves fits in.
    /// Somebody between two others who move would be the middle of them, and nobody is there.
    fn view(&self, from: f64, to: f64, way: usize, share: f32) -> f32 {
        let (a, b) = self.part(from, to);
        let mut all = [0f32; 16];
        self.busy[a.min(self.busy.len())..b.min(self.busy.len())].iter().for_each(|g| (0..16).for_each(|i| all[i] += g[way][i] as f32));
        let sum = all.iter().sum::<f32>().max(1.0);
        let inside = |c: f32| {
            let (l, r) = ((c - share / 2.0) * 16.0, (c + share / 2.0) * 16.0);
            (0..16).map(|i| all[i] * (r.min(i as f32 + 1.0) - l.max(i as f32)).clamp(0.0, 1.0)).sum::<f32>() / sum
        };
        let room = (1.0 - share).max(0.0) / 2.0;
        // a little more does not take it away from the middle
        let worth = |c: f32| inside(c) - 0.15 * (c - 0.5).abs();
        (0..=32).map(|i| 0.5 + room * (i as f32 / 16.0 - 1.0)).max_by(|a, b| worth(*a).total_cmp(&worth(*b))).unwrap_or(0.5)
    }
}

/// The footage as a rough cut sees it.
struct Stock<'a> {
    files: Vec<(&'a Media, Arc<Footage>)>,
    runs: Vec<Run>,
    /// what is said in each, in seconds
    said: Vec<Vec<(f64, f64)>>,
    left: BTreeMap<Unfit, usize>,
}

/// How much goes on at a glance.
fn lively(g: &Glance) -> f32 {
    let speed = g.camera.map_or(0.1, |c| c[0].hypot(c[1]));
    g.moves / 0.05 + speed.min(0.1) / 0.06
}

/// What is wrong at each glance of one shot.
fn flaws(all: &[Glance], sharp: f32) -> Vec<Option<Unfit>> {
    let near = |i: usize, by: usize| i.saturating_sub(by)..(i + by + 1).min(all.len());
    // the first one is compared with the shot before
    let step = |i: usize| if i == 0 { all.get(1).map_or(Some([0.0; 2]), |g| g.camera) } else { all[i].camera };
    let jolt: Vec<f32> = (0..all.len())
        .map(|i| {
            let both = step(i).zip(step((i + 1).min(all.len() - 1)));
            both.map_or(0.1, |(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) - 0.2 * a[0].hypot(a[1]))
        })
        .collect();
    let calm = |i: usize| all.len() > 3 && (i == 0 || lively(&all[i]) < 0.06);
    let one = |i: usize| {
        let g = &all[i];
        if g.light < 0.06 && g.spread < 0.08 || g.spread < 0.02 {
            return Some(Unfit::Dark);
        }
        let soft: Vec<f32> = near(i, 3).filter_map(|k| all[k].sharp).collect();
        if !soft.is_empty() && part_of(&mut soft.clone(), 0.5) < sharp {
            return Some(Unfit::Blurred);
        }
        // one jolt is a step or the start of a pan, many are a camera that shakes
        if all.len() > 3 && part_of(&mut jolt[near(i, 6)].to_vec(), 0.5) > 0.016 {
            return Some(Unfit::Shaky);
        }
        // for two seconds, and this is one of them
        (calm(i) && near(i, 20).filter(|k| near(*k, 10).all(calm)).any(|k| k.abs_diff(i) <= 10)).then_some(Unfit::Still)
    };
    (0..all.len()).map(one).collect()
}

/// from when to when whole sentences are said
fn sentences(m: &Media) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = vec![];
    for t in &m.talks {
        let mut open = None;
        for (i, w) in t.words.iter().enumerate() {
            let from = *open.get_or_insert(w.start);
            let pause = t.words.get(i + 1).is_none_or(|n| n.start - w.end >= 1200);
            if pause || ends_with(&w.text, STOPS) {
                out.push((from as f64 / 1000.0, w.end as f64 / 1000.0));
                open = None;
            }
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    // two who talk at once
    out.dedup_by(|b, a| b.0 < a.1 && (a.1 = a.1.max(b.1)) == ());
    out
}

impl<'a> Stock<'a> {
    fn new(files: Vec<(&'a Media, Arc<Footage>)>, wish: &Wish) -> Stock<'a> {
        let glances = || files.iter().flat_map(|f| &f.1.parts).flat_map(|p| &p.glances);
        // all of it can be soft, old tapes are
        let usual = part_of(&mut glances().filter(|g| g.spread > 0.05).filter_map(|g| g.sharp).collect::<Vec<_>>(), 0.75);
        let limit = usual.clamp(0.3, 0.9) * 0.45;
        let mut sorted: Vec<f32> = glances().map(lively).collect();
        sorted.sort_by(f32::total_cmp);
        let rank = |g: &Glance| sorted.partition_point(|v| *v < lively(g)) as f32 / sorted.len().max(1) as f32;
        let most = sorted.get(sorted.len() * 99 / 100).map_or(1.0, |v| v.max(0.1));
        let heard = wish.own != OwnSound::Mute;
        let said: Vec<_> = files.iter().map(|f| if heard { sentences(f.0) } else { vec![] }).collect();
        let mut s = Stock { runs: vec![], said, left: BTreeMap::new(), files: vec![] };
        let mut spare = vec![];
        for (file, (m, footage)) in files.iter().enumerate() {
            for p in &footage.parts {
                let edges: Vec<f64> = [p.from].into_iter().chain(p.cuts.iter().copied()).chain([p.to]).collect();
                for e in edges.windows(2) {
                    let at = |t: f64| (((t - p.from) / p.step).round().max(0.0) as usize).min(p.glances.len());
                    let (shot, a) = (&p.glances[at(e[0])..at(e[1]).max(at(e[0]))], at(e[0]));
                    let wrong = flaws(shot, limit);
                    let mut i = 0;
                    for group in wrong.chunk_by(|a, b| a == b) {
                        let (from, to) = (i, i + group.len());
                        i = to;
                        let time = |k: usize| p.from + (a + k) as f64 * p.step;
                        // the picture of a glance is there until the next one, and a shot is over before the next one begins
                        let (begin, end) = (time(from).max(e[0]) + EDGE, if to == shot.len() { e[1] - p.step } else { time(to) - p.step });
                        let end = if e[1] >= p.to && to == shot.len() { p.to } else { end };
                        let begin = if a + from == 0 { p.from } else { begin };
                        let flaw = group[0].filter(|f| !wish.allow.contains(f));
                        // somebody who talks may sit still
                        let talks = || s.said[file].iter().any(|t| t.0 < end && t.1 > begin);
                        let flaw = flaw.filter(|f| *f != Unfit::Still || !talks());
                        if !m.still && end - begin < SHORTEST {
                            if let (Some(f), true) = (flaw, group.len() > 2) {
                                *s.left.entry(f).or_default() += 1;
                            } else if flaw.is_none() && shot.len() == group.len() {
                                *s.left.entry(Unfit::Short).or_default() += 1;
                            }
                            continue;
                        }
                        let mut sums = vec![[0f32; 2]];
                        for g in &shot[from..to] {
                            let l = sums[sums.len() - 1];
                            sums.push([l[0] + rank(g), l[1] + lively(g) / most]);
                        }
                        let sharp: Vec<f32> = shot[from..to].iter().filter_map(|g| g.sharp).collect();
                        let sign = shot[(from + to) / 2].sign;
                        let run = Run {
                            file,
                            from: begin,
                            to: end,
                            step: p.step,
                            still: m.still,
                            sums,
                            busy: shot[from..to].iter().map(|g| g.at).collect(),
                            sign,
                            sharp: mean(&sharp) / usual.max(0.1),
                        };
                        match flaw {
                            None => s.runs.push(run),
                            Some(f) => {
                                *s.left.entry(f).or_default() += 1;
                                if f != Unfit::Dark {
                                    spare.push((f, run));
                                }
                            }
                        }
                    }
                }
            }
        }
        if s.runs.is_empty() {
            // better than nothing: what only stands still, or else what is blurred or shaky
            let still = spare.iter().any(|r| r.0 == Unfit::Still);
            s.runs = spare.into_iter().filter(|r| !still || r.0 == Unfit::Still).map(|r| r.1).collect();
        }
        s.files = files;
        s.same();
        s
    }

    /// Of shots in different files that look the same the longest and sharpest one stays. People who talk always look the same.
    fn same(&mut self) {
        let worth = |r: &Run| if r.still { r.sharp as f64 } else { (r.to - r.from).min(20.0) + r.sharp as f64 };
        let mut order: Vec<usize> = (0..self.runs.len()).filter(|i| self.said[self.runs[*i].file].is_empty()).collect();
        order.sort_by(|a, b| worth(&self.runs[*b]).total_cmp(&worth(&self.runs[*a])).then(a.cmp(b)));
        let (mut kept, mut gone): (Vec<usize>, BTreeSet<usize>) = Default::default();
        for i in order {
            let r = &self.runs[i];
            let twin = |k: &usize| {
                let o = &self.runs[*k];
                o.file != r.file && apart(&o.sign, &r.sign) < 0.02
            };
            if kept.iter().any(twin) {
                gone.insert(i)
            } else {
                kept.push(i);
                false
            };
        }
        if !gone.is_empty() {
            self.left.insert(Unfit::Twice, gone.len());
        }
        let mut i = 0;
        self.runs.retain(|_| (!gone.contains(&i), i += 1).0);
    }

    /// Seconds it can fill, `photo` for each picture.
    fn secs(&self, photo: f64) -> f64 {
        self.runs.iter().map(|r| if r.still { photo } else { r.to - r.from }).sum()
    }
    /// Is no sentence cut in two from `a` to `b` of a file?
    fn whole(&self, file: usize, a: f64, b: f64) -> bool {
        self.said[file].iter().all(|s| s.1 <= a + 0.03 || s.0 >= b - 0.03 || s.0 >= a - 0.03 && s.1 <= b + 0.03)
    }
    fn talks(&self, file: usize, a: f64, b: f64) -> bool {
        self.said[file].iter().any(|s| s.0 < b - 0.03 && s.1 > a + 0.03)
    }
}

// choosing

/// One shot of the cut: beats of the grid, and from which second of which run.
#[derive(Clone, Debug)]
struct Piece {
    i: usize,
    n: usize,
    run: usize,
    at: f64,
    loud: f32,
    talks: bool,
}

struct Chooser<'a> {
    stock: &'a Stock<'a>,
    grid: &'a Grid,
    wish: &'a Wish,
    out: Vec<Piece>,
    /// for each run the seconds that are taken, for each file how often
    taken: BTreeMap<usize, Vec<(f64, f64)>>,
    often: Vec<usize>,
}

impl Chooser<'_> {
    fn dice(&self, a: usize, b: usize) -> f32 {
        random(self.wish.seed.wrapping_add(1).wrapping_mul(0x1000_0001) ^ (a as u64) << 20, b as i64)
    }

    /// How many beats a shot may have from beat `i` on so that it ends well in its bar, the best first.
    fn lengths(&self, i: usize) -> Vec<usize> {
        let (g, [slow, fast, drop]) = (self.grid, lengths(self.wish.mood));
        let stop = g.drop.filter(|d| *d > i).unwrap_or(g.end()) - i;
        let loud = g.height(i, stop.min(g.bar));
        let mut want = slow + (fast - slow) * loud as f64;
        want *= (0.7 * (self.dice(1, i) as f64 - 0.5)).exp();
        if g.drop == Some(i) {
            want = drop;
        } else if g.drop.is_some_and(|d| d > i && d - i <= g.bar) && self.wish.mood != Mood::Calm {
            // quicker and quicker until the song lets go
            want *= 0.6;
        } else if i == 0 {
            want = want.max(slow * 0.7);
        }
        let hold = i + stop == g.end() && g.secs(i, stop) <= (slow * 0.9).max(want * 1.3);
        if hold {
            return vec![stop];
        }
        let b = g.bar;
        let ends = |n: &usize| match *n {
            n if n <= b => g.phase[i].is_multiple_of(n),
            _ => g.phase[i] == 0,
        };
        let mut all: Vec<usize> = match g.beat {
            true => [1, 2, b, 2 * b, 4 * b].into_iter().filter(|n| *n != 2 || b % 2 == 0).filter(ends).collect(),
            false => (1..=16).collect(),
        };
        all.retain(|n| *n <= stop);
        all.retain(|n| g.secs(i, *n) >= SHORTEST);
        // what is left would be too short for a shot
        all.iter_mut().for_each(|n| *n = if g.secs(i + *n, stop - *n) < rest(self.wish.mood) { stop } else { *n });
        if all.is_empty() {
            let n = (1..=stop).find(|n| g.secs(i, *n) >= SHORTEST && (*n == stop || g.secs(i + n, stop - n) >= rest(self.wish.mood)));
            all.push(n.unwrap_or(stop));
        }
        let off = |n: &usize| (g.secs(i, *n) / want).ln().abs();
        all.sort_by(|a, b| off(a).total_cmp(&off(b)));
        all.dedup();
        all
    }

    fn free(&self, run: usize, a: f64, b: f64) -> bool {
        self.taken.get(&run).is_none_or(|t| t.iter().all(|t| t.1 <= a || t.0 >= b))
    }

    /// The best shot of `n` beats from beat `i` on. `next` is the file of the one that follows when that is known.
    fn best(&self, i: usize, n: usize, next: Option<usize>, top: bool) -> Option<Piece> {
        let (s, g) = (self.stock, self.grid);
        let long = g.secs(i, n);
        let loud = g.height(i, n);
        let want = if i == 0 || i + n == g.end() { 0.3 } else { 0.2 + 0.75 * loud };
        let place = i as f32 / g.end() as f32;
        let order = match self.wish.mood {
            Mood::Calm => 0.9,
            Mood::Lively => 0.5,
            Mood::Hard => 0.15,
        };
        let last = self.out.iter().filter(|p| p.i < i).max_by_key(|p| p.i);
        let near: Vec<usize> = self.out.iter().filter(|p| p.i < i).rev().take(3).map(|p| s.runs[p.run].file).collect();
        let fair = (g.end() as f32 / 2.0 / s.files.len() as f32).max(1.0);
        let mut best: Option<(f32, Piece)> = None;
        for (k, r) in s.runs.iter().enumerate() {
            if r.still && (self.taken.contains_key(&k) || long > PHOTO) || !r.still && r.to - r.from < long {
                continue;
            }
            let beside = last.is_some_and(|l| s.runs[l.run].file == r.file) || next == Some(r.file);
            let mut base = -0.25 * self.often[r.file] as f32 / fair + 0.3 * r.sharp.min(1.2);
            base -= if beside { 2.0 } else { 0.0 } + if near.contains(&r.file) { 0.25 } else { 0.0 };
            base -= if self.taken.contains_key(&k) { 0.3 } else { 0.0 };
            base -= if last.is_some_and(|l| apart(&s.runs[l.run].sign, &r.sign) < 0.06) { 0.5 } else { 0.0 };
            // somebody filmed the same place several times
            base -= if self.out.iter().any(|p| p.run != k && apart(&s.runs[p.run].sign, &r.sign) < 0.05) { 0.6 } else { 0.0 };
            base -= if top { 0.0 } else { order * (place - k as f32 / s.runs.len() as f32).abs() };
            base += self.dice(2 + i, k) * if top { 0.12 } else { 0.7 };
            let span = if r.still { 0.0 } else { r.to - r.from - long };
            let steps = ((span / 0.3) as usize).min(24);
            let even = (0..=steps).map(|j| r.from + span * j as f64 / steps.max(1) as f64);
            // right before somebody begins to talk, and so that it ends after the last word
            let spoken = s.said[r.file].iter().flat_map(|t| [t.0 - 0.12, t.1 + 0.15 - long]);
            for a in even.chain(spoken) {
                let b = a + long;
                if !r.still && (a < r.from - 1e-6 || b > r.to + 1e-6 || !self.free(k, a, b) || !s.whole(r.file, a, b)) {
                    continue;
                }
                let talks = s.talks(r.file, a, b);
                let much = if r.still { 0.5 } else { r.mean(a, b)[top as usize] };
                // what goes on right after the last shot looks like a cut that failed
                let goes_on = last.is_some_and(|l| l.run == k && a > l.at && a - l.at - g.secs(l.i, l.n) < 1.0);
                let score = base - if goes_on { 3.0 } else { 0.0 }
                    + 0.2 * self.dice(k * 1000 + i, (a * 10.0) as usize)
                    + if top { much } else { -(much - want).abs() }
                    + if talks && self.wish.own == OwnSound::Keep { 0.6 } else { 0.0 };
                if best.as_ref().is_none_or(|b| score > b.0) {
                    best = Some((score, Piece { i, n, run: k, at: a, loud, talks }));
                }
            }
        }
        best.map(|b| b.1)
    }

    /// A sentence that needs more beats than a shot has here.
    fn sentence(&self, i: usize) -> Option<Piece> {
        let g = self.grid;
        let stop = g.drop.filter(|d| *d > i).unwrap_or(g.end()) - i;
        if self.wish.own != OwnSound::Keep || self.stock.said.iter().all(|s| s.is_empty()) || self.out.last().is_some_and(|p| p.talks) {
            return None;
        }
        let fits = |n: &usize| *n == stop || g.secs(i + n, stop - n) >= rest(self.wish.mood);
        (1..=stop).filter(fits).take_while(|n| g.secs(i, *n) < 12.0).filter_map(|n| self.best(i, n, None, false)).find(|p| p.talks)
    }

    fn take(&mut self, p: Piece) {
        let long = self.grid.secs(p.i, p.n);
        self.taken.entry(p.run).or_default().push((p.at - 0.1, p.at + long + 0.1));
        self.often[self.stock.runs[p.run].file] += 1;
        self.out.push(p);
    }

    /// Shots from the first beat to the last, or as far as the footage goes.
    fn go(mut self) -> Vec<Piece> {
        let g = self.grid;
        if let Some(d) = g.drop {
            let best = self.lengths(d).into_iter().find_map(|n| self.best(d, n, None, true));
            best.into_iter().for_each(|p| self.take(p));
        }
        let drop = self.out.first().cloned();
        let mut i = 0;
        while i < g.end() {
            if let Some(d) = drop.as_ref().filter(|d| d.i == i) {
                i += d.n;
                continue;
            }
            let after = |n: usize| drop.as_ref().filter(|d| d.i == i + n).map(|d| self.stock.runs[d.run].file);
            let mut all = self.lengths(i);
            let found = self.sentence(i).or_else(|| all.iter().find_map(|n| self.best(i, *n, after(*n), false)));
            let found = found.or_else(|| {
                // what is left of the footage is shorter than that
                let stop = g.drop.filter(|d| *d > i).unwrap_or(g.end()) - i;
                all = (1..stop).rev().filter(|n| g.secs(i, *n) >= SHORTEST && g.secs(i + n, stop - n) >= rest(self.wish.mood)).collect();
                all.iter().find_map(|n| self.best(i, *n, None, false))
            });
            let Some(p) = found else { break };
            i += p.n;
            self.take(p);
        }
        self.out.retain(|p| p.i < i);
        self.out.sort_by_key(|p| p.i);
        self.out
    }
}

fn choose(stock: &Stock, grid: &Grid, wish: &Wish) -> Vec<Piece> {
    Chooser { stock, grid, wish, out: vec![], taken: BTreeMap::new(), often: vec![0; stock.files.len()] }.go()
}

// building

impl Media {
    /// something somebody filmed or took a picture of, and not a sticker or a timeline
    pub fn is_footage(&self) -> bool {
        self.video && !self.is_line() && !self.is_lottie() && !self.loops && self.w > 0 && self.h > 0
    }
}

impl Project {
    /// Makes a timeline of the best parts of these files. It is not opened, and nothing else changes but the beats of the song, which
    /// are known from now on. Takes a second with hours of footage.
    pub fn rough_cut(&mut self, all: &[(Id, Arc<Footage>)], song: Option<(Id, &Tune)>, wish: &Wish) -> Result<MadeOf, &'static str> {
        let media: Vec<(Media, Arc<Footage>)> =
            all.iter().filter_map(|(id, f)| Some((self.media(*id).filter(|m| m.is_footage())?.clone(), f.clone()))).collect();
        let stock = Stock::new(media.iter().map(|(m, f)| (m, f.clone())).collect(), wish);
        if stock.runs.is_empty() {
            return Err("Nothing in this footage can be used: it is black or too short");
        }
        let (song, tune) = (song.map(|s| s.0), song.map(|s| s.1));
        let [slow, fast, _] = lengths(wish.mood);
        let usual = (slow + fast) / 2.0;
        let asked = wish.secs.or(tune.map(Tune::secs)).unwrap_or(f64::MAX).min(3600.0);
        let ask = asked.min(tune.map_or(f64::MAX, Tune::secs)).max(1.0);
        // without a length and a song it gets as long as it does not repeat itself
        let most = stock.secs((usual * 1.3).min(PHOTO));
        let mut secs = ask.min(if wish.secs.is_none() && tune.is_none() { most.min(60.0) } else { most * 1.1 }).max(SHORTEST * 2.0);
        let (mut grid, mut pieces) = (Grid::plain(1.0, None), vec![]);
        for _ in 0..8 {
            grid = tune.map_or_else(|| Grid::plain(secs, None), |t| Grid::of(t, secs));
            pieces = choose(&stock, &grid, wish);
            let reached = pieces.last().map_or(0.0, |p: &Piece| grid.at[p.i + p.n]);
            if reached >= grid.at[grid.end()] - 1e-6 {
                break;
            }
            // the footage was over before, so the end belongs earlier, and the moment the song lets go with it
            secs = (secs * 0.85).min(reached * 1.02 + 0.5).max(1.0);
        }
        let Some(last) = pieces.last() else { return Err("Every shot in this footage is shorter than a beat of the song") };
        let long = grid.at[last.i + last.n];

        if let (Some(t), Some(m)) = (tune, song.and_then(|id| self.media.iter_mut().find(|m| m.id == id)))
            && m.beats.at.is_empty()
        {
            m.beats = t.beats.clone();
        }
        let files: BTreeSet<usize> = pieces.iter().map(|p| stock.runs[p.run].file).collect();
        let mut told = MadeOf {
            shots: pieces.len(),
            files: files.len(),
            secs: long,
            left: stock.left.clone(),
            beat: grid.beat,
            drop: grid.drop.map(|d| grid.at[d]),
            short: wish.secs.is_some_and(|s| s <= tune.map_or(s, Tune::secs)) && long < ask * 0.85,
            ..Default::default()
        };
        let (size, fps) = self.shape_for(&stock, wish.tall);
        let (id, name) = (self.new_line(), self.free_name(ROUGH, 1));
        self.media.iter_mut().filter(|m| m.id == id).for_each(|m| m.name = name.clone());
        self.change_line(id, |p| {
            (p.w, p.h, p.fps, p.globe) = (size.0, size.1, fps, false);
            p.lay_rough(&stock, &grid, &pieces, song, wish);
        });
        told.line = id;
        Ok(told)
    }

    /// Size and rate: those of the open timeline, or of most of the footage as long as nothing lies anywhere.
    fn shape_for(&self, stock: &Stock, tall: bool) -> ((u32, u32), Fps) {
        let empty = self.all_tracks().all(|t| t.clips.is_empty());
        let films = || stock.files.iter().map(|f| f.0).filter(|m| !m.still);
        let most = |all: Vec<(u32, u32)>| {
            let mut count: BTreeMap<(u32, u32), usize> = BTreeMap::new();
            all.into_iter().for_each(|k| *count.entry(k).or_default() += 1);
            count.into_iter().max_by_key(|c| c.1).map(|c| c.0)
        };
        let even = |v: u32| (v.clamp(16, 7680) / 2) * 2;
        let mut size = (self.w, self.h);
        let mut fps = self.fps;
        if empty {
            size = most(films().map(|m| (even(m.w), even(m.h))).collect()).unwrap_or(size);
            let rate = most(films().map(|m| m.own_rate(fps)).map(|f| (f.num, f.den)).collect());
            fps = rate.map_or(fps, |(num, den)| Fps { num, den });
        }
        if tall {
            let short = size.0.min(size.1).clamp(720, 2160);
            size = (even(short), even(short * 16 / 9));
        }
        (size, fps)
    }

    fn lay_rough(&mut self, s: &Stock, g: &Grid, pieces: &[Piece], song: Option<Id>, wish: &Wish) {
        let fps = self.fps;
        let (video, audio) = (self.of_kind(TrackKind::Video)[0], self.of_kind(TrackKind::Audio)[0]);
        let last = pieces.last().map_or(0, |p| p.i + p.n);
        let mut frames: Vec<i64> = g.at.iter().map(|t| (t * fps.f64()).round() as i64).collect();
        let mut music = None;
        if let Some((_, c)) = song.and_then(|id| self.clip_of_part(id, g.from, g.from + g.at[last], Take::Sound, 0)) {
            let c = Clip { muted: false, ..c };
            // a beat is where the song says so once it lies there, and a cut is on that very frame
            let beats: Vec<(i64, bool)> = self.beats(&c).collect();
            for f in frames.iter_mut().skip(1).filter(|_| g.beat) {
                *f = beats.iter().map(|b| b.0).min_by_key(|b| (b - *f).abs()).filter(|b| (b - *f).abs() <= 1).unwrap_or(*f);
            }
            music = Some(c);
        }
        let end = frames[last];
        let half = |secs: f64| (secs * fps.f64()).round() as i64;
        if let Some(mut c) = music {
            c.len = c.len.min(end);
            let long = if wish.mood == Mood::Calm { 2.5 } else { 1.2 };
            c.fade_out = half(long).min(c.len / 3);
            self.tracks[audio].clips.push(c);
            if wish.own == OwnSound::Keep && pieces.iter().any(|p| p.talks) {
                let id = self.track_id(video);
                self.tracks[audio].duck.by = vec![id];
            }
        }
        for p in pieces {
            let (r, m) = (&s.runs[p.run], s.files[s.runs[p.run].file].0);
            let (from, to) = (frames[p.i], frames[p.i + p.n]);
            let Some((_, mut c)) = self.clip_of_part(m.id, p.at, p.at + fps.secs(to - from), Take::Both, from) else { continue };
            c.len = (to - from).max(1);
            if !m.still {
                // rounding must not reach over the end of the file
                c.src_in = c.src_in.min(m.dur - fps.secs(c.len)).max(0.0);
            }
            if m.audio {
                c.muted = wish.own == OwnSound::Mute;
                c.seam = Seam::Soft;
                if wish.own == OwnSound::Quiet {
                    c.set_gain(UNDER);
                }
            }
            let to = p.at + fps.secs(c.len);
            self.stand(&mut c, m, &|way, share| if r.still { 0.5 } else { r.view(p.at, to, way, share) });
            self.tracks[video].clips.push(c);
        }
        let ids: Vec<Id> = self.tracks[video].clips.iter().map(|c| c.id).collect();
        if ids.len() == pieces.len() {
            self.dress_rough(s, g, pieces, &ids, wish);
        }
        let fade = match wish.mood {
            Mood::Calm => (0.6, 1.2),
            Mood::Lively => (0.0, 0.5),
            Mood::Hard => (0.0, 0.2),
        };
        let clips = &mut self.tracks[video].clips;
        if let Some(c) = clips.first_mut() {
            c.fade_in = half(fade.0).min(c.len / 3);
        }
        if let Some(c) = clips.last_mut() {
            c.fade_out = half(fade.1).min(c.len / 3);
        }
    }

    /// How a clip of another shape stands on the canvas: it fills it, around where something moves. Something upright in a wide
    /// video stands in front of itself, blurred.
    fn stand(&self, c: &mut Clip, m: &Media, look: &dyn Fn(usize, f32) -> f32) {
        let (w, h) = (self.w as f32 / m.w as f32, self.h as f32 / m.h as f32);
        let grow = w.max(h) / w.min(h);
        if c.is_globe() || grow < 1.01 {
            return;
        }
        if self.w > self.h && m.h > m.w {
            EffectKind::find("backdrop").into_iter().for_each(|k| _ = c.add_effect(k));
            return;
        }
        c.anim(Param::Scale).v = grow.min(10.0);
        // how many canvases long the side is that reaches over the edge
        let (param, at) = if w < h { (Param::X, look(0, 1.0 / grow)) } else { (Param::Y, look(1, 1.0 / grow)) };
        let most = (grow - 1.0) / 2.0;
        c.anim(param).v = ((0.5 - at) * grow).clamp(-most, most);
    }

    fn dress_rough(&mut self, s: &Stock, g: &Grid, pieces: &[Piece], ids: &[Id], wish: &Wish) {
        let fps = self.fps;
        let dice = |a: usize, b: usize| random(wish.seed.wrapping_mul(77).wrapping_add(a as u64), b as i64);
        let secs = |p: &Piece| g.secs(p.i, p.n);
        // what there is of a run before and after a piece, for the pictures under a transition
        let room = |p: &Piece| {
            let r = &s.runs[p.run];
            if r.still { (99.0, 99.0) } else { (p.at - r.from, r.to - p.at - secs(p)) }
        };
        let mut last = 0;
        for (k, w) in pieces.windows(2).enumerate() {
            let (a, b) = (&w[0], &w[1]);
            if a.talks || b.talks {
                continue;
            }
            let lets_go = g.drop == Some(b.i) && wish.mood != Mood::Calm;
            let new = g.phase[b.i] == 0 && (a.loud - b.loud).abs() > 0.25;
            let (chance, long, kinds): (f32, f64, &[&str]) = match wish.mood {
                Mood::Calm => (if b.loud < 0.6 { 0.5 } else { 0.2 }, 0.8, &["to_dissolve"]),
                Mood::Lively => (0.14, 0.4, &["to_zoom", "to_push", "to_whip"]),
                Mood::Hard => (0.14, 0.27, &["to_whip", "to_zoom", "to_glitch", "to_shake"]),
            };
            if !lets_go && (k < last + 2 && k > 0 || dice(1, k) > if new { chance + 0.4 } else { chance }) {
                continue;
            }
            let long = long.min(secs(a).min(secs(b)) * 0.45);
            let (key, sits) = if lets_go {
                ("to_flash", Sits::After)
            } else {
                (kinds[(dice(2, k) * kinds.len() as f32) as usize % kinds.len()], Sits::Middle)
            };
            let needs = if lets_go { (0.0, long) } else { (long / 2.0, long / 2.0) };
            let len = (long * fps.f64()).round() as i64;
            if room(b).0 < needs.0 || room(a).1 < needs.1 || len < 4 {
                continue;
            }
            if let Some(c) = self.clip_mut(ids[k + 1]) {
                c.trans = Some(Trans { sits, ..Trans::new(key, len) });
            }
            last = k;
        }

        let mut worn: BTreeMap<&str, BTreeSet<Id>> = BTreeMap::new();
        for (k, (p, id)) in pieces.iter().zip(ids).enumerate() {
            let (still, lets_go) = (s.runs[p.run].still, g.drop == Some(p.i));
            let long = secs(p);
            let key = match wish.mood {
                _ if still => "photo_move",
                _ if !g.beat || p.talks => continue,
                Mood::Calm => continue,
                Mood::Lively if lets_go || p.loud > 0.6 && long > 0.9 && dice(3, k) < 0.25 => "beat_zoom",
                Mood::Hard if lets_go && long > 1.2 => "heavy_hit",
                Mood::Hard if p.loud > 0.5 && long > 1.5 && dice(3, k) < 0.5 => "velocity",
                Mood::Hard if p.loud > 0.5 && long > 0.7 && dice(3, k) < 0.4 => {
                    ["beat_zoom", "bass_shake"][(dice(4, k) * 2.0) as usize % 2]
                }
                _ => continue,
            };
            worn.entry(key).or_default().insert(*id);
        }
        let strength = match wish.mood {
            Mood::Calm => 0.5,
            Mood::Lively => 0.7,
            Mood::Hard => 1.0,
        };
        for (key, ids) in worn {
            if let Some(e) = Edit::find(key) {
                let every = self.usual_every(e);
                self.put_edit(&ids, e, strength, every);
            }
        }
    }
}
