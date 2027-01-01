//! Writes down what is said on the timeline. The sound is the mix one hears, so cuts, speed and gaps are in it already.
//! engine.rs does the listening. Sound comes in small pieces: two hours of film take no more memory than a minute.
pub(crate) mod engine;
mod known;
#[cfg(test)]
mod tests;

pub use engine::{ready, stop};
pub use known::Known;

use crate::audio::{Bank, Mixer};
use crate::fetch::{self, Item};
use crate::lock::Mutex;
use crate::model::*;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::time::Instant;

/// what listens, a file that is fetched
pub struct Model {
    pub item: &'static Item,
    pub name: &'static str,
    pub about: &'static str,
    pub languages: &'static [&'static str],
}

/// The languages of Parakeet, by how they are written in codes
const EUROPE: [&str; 25] = [
    "bg", "cs", "da", "de", "el", "en", "es", "et", "fi", "fr", "hr", "hu", "it", "lt", "lv", "mt", "nl", "pl", "pt", "ro", "ru", "sk",
    "sl", "sv", "uk",
];

/// code and name, those of Whisper that people make videos in. Without "auto", that is for the computer to find out
pub const LANGUAGES: [(&str, &str); 71] = [
    ("af", "Afrikaans"),
    ("sq", "Albanian"),
    ("ar", "Arabic"),
    ("hy", "Armenian"),
    ("az", "Azerbaijani"),
    ("ba", "Bashkir"),
    ("eu", "Basque"),
    ("be", "Belarusian"),
    ("bn", "Bengali"),
    ("bs", "Bosnian"),
    ("bg", "Bulgarian"),
    ("my", "Burmese"),
    ("yue", "Cantonese"),
    ("ca", "Catalan"),
    ("zh", "Chinese"),
    ("hr", "Croatian"),
    ("cs", "Czech"),
    ("da", "Danish"),
    ("nl", "Dutch"),
    ("en", "English"),
    ("et", "Estonian"),
    ("tl", "Filipino"),
    ("fi", "Finnish"),
    ("fr", "French"),
    ("gl", "Galician"),
    ("ka", "Georgian"),
    ("de", "German"),
    ("el", "Greek"),
    ("gu", "Gujarati"),
    ("he", "Hebrew"),
    ("hi", "Hindi"),
    ("hu", "Hungarian"),
    ("is", "Icelandic"),
    ("id", "Indonesian"),
    ("it", "Italian"),
    ("ja", "Japanese"),
    ("kn", "Kannada"),
    ("kk", "Kazakh"),
    ("km", "Khmer"),
    ("ko", "Korean"),
    ("lv", "Latvian"),
    ("lt", "Lithuanian"),
    ("mk", "Macedonian"),
    ("ms", "Malay"),
    ("ml", "Malayalam"),
    ("mt", "Maltese"),
    ("mr", "Marathi"),
    ("mn", "Mongolian"),
    ("ne", "Nepali"),
    ("no", "Norwegian"),
    ("fa", "Persian"),
    ("pl", "Polish"),
    ("pt", "Portuguese"),
    ("pa", "Punjabi"),
    ("ro", "Romanian"),
    ("ru", "Russian"),
    ("sr", "Serbian"),
    ("sk", "Slovak"),
    ("sl", "Slovenian"),
    ("es", "Spanish"),
    ("sw", "Swahili"),
    ("sv", "Swedish"),
    ("tg", "Tajik"),
    ("ta", "Tamil"),
    ("tt", "Tatar"),
    ("te", "Telugu"),
    ("th", "Thai"),
    ("tr", "Turkish"),
    ("uk", "Ukrainian"),
    ("uz", "Uzbek"),
    ("vi", "Vietnamese"),
];

pub static MODELS: [Model; 2] = [
    Model { item: &fetch::ALL[0], name: "Fast", about: "For 25 European languages, and the most accurate for them", languages: &EUROPE },
    Model { item: &fetch::ALL[1], name: "All languages", about: "99 languages, but about eight times slower", languages: &[] },
];

impl Model {
    /// does it know this language? "auto" is for the ones it knows
    pub fn knows(&self, code: &str) -> bool {
        code == "auto" || self.languages.is_empty() || self.languages.contains(&code)
    }
}

/// what is listened to
#[derive(Clone, PartialEq, Debug)]
pub enum Who {
    /// tracks by their place
    Tracks(BTreeSet<usize>),
    Clips(BTreeSet<Id>),
}

#[derive(Clone)]
pub struct Order {
    pub who: Who,
    pub model: PathBuf,
    /// a code, or "auto"
    pub language: String,
    /// on the graphics card if there is one. The fast model does without, nobody waits for it and no driver can spoil it
    pub card: bool,
}

/// how far it is, shared with the window
#[derive(Default)]
pub struct Progress {
    pub stop: AtomicBool,
    /// milliseconds of sound that are done, and all there are
    pub done: AtomicI64,
    pub all: AtomicI64,
    /// when the first piece came back, and how much was done then. The time left is reckoned from there
    pub first: Mutex<Option<(Instant, i64)>>,
    pub language: Mutex<Option<String>>,
}

impl Progress {
    pub fn part(&self) -> f32 {
        self.done.load(Ordering::Relaxed) as f32 / self.all.load(Ordering::Relaxed).max(1) as f32
    }
    /// seconds left, None while nobody can say
    pub fn left(&self) -> Option<f64> {
        let (since, first) = (*self.first.lock().unwrap())?;
        let (done, all) = (self.done.load(Ordering::Relaxed), self.all.load(Ordering::Relaxed));
        let took = since.elapsed().as_secs_f64();
        (done > first && took > 2.0).then(|| (all - done) as f64 * took / (done - first) as f64)
    }
}

fn named(name: &str) -> bool {
    ["music", "song", "музык", "песн"].iter().any(|w| name.to_lowercase().contains(w))
}
fn is_song(m: &Media) -> bool {
    !m.video && !m.is_line() && (!m.beats.at.is_empty() || named(&m.name))
}

/// Which tracks somebody speaks on, as far as one can tell without listening: all that are heard, but no music. Music is what is
/// lowered under others, what has beats and what is called so.
pub fn speaks(p: &Project) -> BTreeSet<usize> {
    let sounds = |t: &Track| p.hears(t) && t.clips.iter().any(|c| p.sounds(c));
    let all: BTreeSet<usize> = (0..p.tracks.len()).filter(|&i| sounds(&p.tracks[i])).collect();
    let voices: BTreeSet<Id> = p.strips().flat_map(|t| t.duck.by.iter().copied()).collect();
    let song = |c: &Clip| p.media_of(c).is_some_and(is_song);
    let music = |i: &usize| {
        let t = &p.tracks[*i];
        let lowered = !t.duck.by.is_empty() || named(&t.name);
        !voices.contains(&t.id) && t.kind == TrackKind::Audio && (lowered || t.clips.iter().filter(|c| p.sounds(c)).all(song))
    };
    let some: BTreeSet<usize> = all.iter().copied().filter(|i| !music(i)).collect();
    if some.is_empty() { all } else { some }
}

/// The project with nothing in it to hear but those, and from which frame to which they last. None when that is nothing.
fn only(p: &Project, who: &Who) -> Option<(Project, i64, i64)> {
    let mut p = p.clone();
    p.hide_nothing();
    for (i, t) in p.tracks.iter_mut().enumerate() {
        match who {
            Who::Tracks(some) => t.mute = !some.contains(&i),
            Who::Clips(ids) => {
                t.mute = false;
                t.clips.iter_mut().for_each(|c| c.off |= !ids.contains(&c.id));
            }
        }
        t.solo = false;
    }
    let heard = p.tracks.iter().filter(|t| p.hears(t)).flat_map(|t| &t.clips).filter(|c| p.sounds(c));
    let (from, to) = heard.fold((i64::MAX, 0), |(a, b), c| (a.min(c.start), b.max(c.end())));
    // what comes after the end of the video nobody sees
    let to = if p.duration() > from { to.min(p.duration()) } else { to };
    (from < to).then_some((p, from, to))
}

/// Mixes the timeline as the engine wants it: one channel, 16000 samples a second.
struct Feed<'a> {
    p: &'a Project,
    bank: &'a Bank,
    mixer: Mixer,
    at: i64,
    to: i64,
    /// the end of the last block, the filter reaches back into it
    past: Vec<f32>,
}

/// for every third sample: everything above 8000 Hz has to go, or it comes back as a sound that was never there
const TAPS: usize = 96;
const THIRD: i64 = SR / 16000;

fn taps() -> [f32; TAPS] {
    let mut out: [f64; TAPS] = std::array::from_fn(|i| {
        let x = i as f64 - (TAPS - 1) as f64 / 2.0;
        let w = std::f64::consts::TAU * i as f64 / (TAPS - 1) as f64;
        let edge = 7200.0 / SR as f64;
        // a sinc in a Blackman window
        (std::f64::consts::TAU * edge * x).sin() / (std::f64::consts::PI * x) * (0.42 - 0.5 * w.cos() + 0.08 * (2.0 * w).cos())
    });
    let sum: f64 = out.iter().sum();
    out.iter_mut().for_each(|t| *t /= sum);
    out.map(|t| t as f32)
}

impl<'a> Feed<'a> {
    fn new(p: &'a Project, bank: &'a Bank, from: i64, to: i64) -> Feed<'a> {
        Feed { p, bank, mixer: Mixer::new(None), at: from, to, past: vec![0.0; TAPS - 1] }
    }
}

impl Iterator for Feed<'_> {
    type Item = Vec<f32>;
    /// the next second
    fn next(&mut self) -> Option<Vec<f32>> {
        let n = (self.to - self.at).min(SR) / THIRD * THIRD;
        if n <= 0 {
            return None;
        }
        let taps = taps();
        let mut both = vec![0f32; n as usize * 2];
        self.mixer.mix_to(self.p, self.bank, self.at, 1, &mut both, 2);
        self.at += n;
        let mut all = std::mem::take(&mut self.past);
        all.extend(both.chunks_exact(2).map(|s| (s[0] + s[1]) / 2.0));
        let out = (0..n as usize / THIRD as usize).map(|i| {
            let from = i * THIRD as usize;
            all[from..from + TAPS].iter().zip(&taps).map(|(s, t)| s * t).sum()
        });
        let out = out.collect();
        self.past = all.split_off(all.len() - (TAPS - 1));
        Some(out)
    }
}

/// Listen to a part of the project. The words have their times on the timeline. Takes as long as it takes, `prog` says how far it is.
pub fn listen(p: &Project, bank: &Bank, order: &Order, prog: &Progress) -> Result<Vec<Said>, String> {
    let program = engine::program().ok_or(t!("This copy of rustcut came without speech recognition"))?;
    let (p, from, to) = only(p, &order.who).ok_or(t!("There is nothing to hear on these tracks"))?;
    let _all = bank.wait_all(&p, &prog.stop)?;
    let (from, to) = (p.fps.sample(from), p.fps.sample(to));
    let start = from * 1000 / SR;
    prog.all.store((to - from) * 1000 / SR, Ordering::Relaxed);
    let sound = |ms: i64| Feed::new(&p, bank, from + ms * SR / 1000, to);
    let mut words = engine::run(&program, sound, order, prog)?;
    words.iter_mut().for_each(|w| (w.start, w.end) = (w.start + start, w.end + start));
    Ok(words)
}

/// a sound of a file: which file, which of its sounds, and which side
pub type Voice = (Id, u8, Channel);

/// The sounds that somebody speaks in, as far as one can tell, and that nobody has listened to yet. `again`: also the others.
pub fn unheard(p: &Project, again: bool) -> Vec<Voice> {
    fn look(p: &Project, again: bool, seen: &mut BTreeSet<Id>, out: &mut Vec<Voice>) {
        let clips = speaks(p).into_iter().flat_map(|t| &p.tracks[t].clips).filter(|c| p.sounds(c));
        for (c, m) in clips.filter_map(|c| Some((c, p.media_of(c)?))) {
            if m.is_line() {
                if seen.insert(m.id) {
                    p.inside(m).iter().for_each(|q| look(q, again, seen, out));
                }
                continue;
            }
            let known = m.talk(c.sound, c.side).map(|t| &m.talks[t]);
            let voice = known.map_or((m.id, c.sound, c.side), |t| (m.id, t.sound, t.side));
            if (again || known.is_none()) && !out.contains(&voice) {
                out.push(voice);
            }
        }
    }
    let mut out = vec![];
    look(p, again, &mut BTreeSet::new(), &mut out);
    out
}

/// The same for every timeline and for files that are on none. Left out are songs, what comes from a library of sounds, and files
/// on a timeline where nobody seems to speak in them.
pub fn unheard_files(p: &Project) -> Vec<Voice> {
    let mut out = unheard(p, false);
    let mut used: BTreeSet<Id> = BTreeSet::new();
    let others = p.media.iter().filter(|m| m.is_line() && m.id != p.open).map(|m| m.id);
    for id in [p.open].into_iter().chain(others) {
        let mut q = p.clone();
        q.open_line(id);
        unheard(&q, false).into_iter().for_each(|v| {
            if !out.contains(&v) {
                out.push(v)
            }
        });
        used.extend(q.tracks.iter().flat_map(|t| &t.clips).filter_map(|c| q.media_of(c)).map(|m| m.id));
    }
    let new = |m: &&Media| m.audio && m.talks.is_empty() && !m.is_line() && !is_song(m) && m.credit.is_none() && !used.contains(&m.id);
    out.extend(p.media.iter().filter(new).map(|m| (m.id, 0, Channel::Both)));
    out.retain(|v| p.media(v.0).is_some_and(|m| m.path.is_file()));
    out
}

/// These sounds one after the other on a timeline of their own, with a pause between them.
fn in_a_row(p: &Project, voices: &[Voice]) -> Project {
    let mut q = Project { media: p.media.clone(), fps: Fps { num: 30, den: 1 }, tracks: vec![], magnetic: false, ..Default::default() };
    q.master.limiter = false;
    let (t, mut at) = (q.add_track(TrackKind::Audio), 0);
    for (n, &(media, sound, side)) in voices.iter().enumerate() {
        let len = p.media(media).map_or(1, |m| (m.dur * q.fps.f64()).ceil() as i64);
        q.tracks[t].clips.push(Clip { sound, side, ..Clip::new(n as Id + 1, Kind::Media(media), at, len) });
        at += len + 60;
    }
    q
}

/// The words that were heard on such a timeline, for each of its clips, in the time of its file.
fn by_file(q: &Project, words: &[Said]) -> Vec<Talk> {
    let ms = |f: i64| (q.fps.secs(f) * 1000.0).round() as i64;
    let talk = |c: &Clip| {
        let (from, to) = (ms(c.start), ms(c.end()));
        let mine = words.iter().filter(|w| (from..to).contains(&((w.start + w.end) / 2)));
        let mine = mine.map(|w| Said { start: (w.start - from).max(0), end: w.end.min(to) - from, ..w.clone() });
        Talk { sound: c.sound, side: c.side, words: Arc::new(mine.collect()), hidden: vec![] }
    };
    q.tracks[0].clips.iter().map(talk).collect()
}

/// Listen to whole files, so that no cut ever needs it again. Gives what was heard in each of `voices`.
pub fn listen_to(p: &Project, voices: &[Voice], bank: &Bank, order: &Order, prog: &Progress) -> Result<Vec<Talk>, String> {
    let q = in_a_row(p, voices);
    let order = Order { who: Who::Tracks([0].into()), ..order.clone() };
    Ok(by_file(&q, &listen(&q, bank, &order, prog)?))
}
