//! What takes longer than an assistant waits for an answer: it gets a number, and `job` says how far it is.
use super::Call;
use super::report::{at as told, name, none, short};
use super::speech::listen;
use super::tools::{Kit, Wishes, read};
use crate::audio::{Onsets, find_beats};
use crate::lock::Mutex;
use crate::media::{liveliness, scene_changes};
use crate::model::*;
use crate::speech::{self, LANGUAGES, MODELS};
use serde::Deserialize;
use std::fmt::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// Programs give up on an answer after a minute, some earlier.
const PATIENCE: Duration = Duration::from_secs(25);
const AT_ONCE: usize = 4;
/// finished ones that are remembered
const KEPT: usize = 30;

pub struct Job {
    pub id: u32,
    pub what: &'static str,
    part: Box<dyn Fn() -> f32 + Send + Sync>,
    halt: Box<dyn Fn() + Send + Sync>,
    end: Mutex<Option<Result<String, String>>>,
}

#[derive(Clone, Default)]
pub struct Jobs(Arc<Mutex<(u32, Vec<Arc<Job>>)>>);

impl Job {
    pub fn runs(&self) -> bool {
        self.end.lock().unwrap().is_none()
    }
    /// 0 to 1
    pub fn part(&self) -> f32 {
        (self.part)().clamp(0.0, 1.0)
    }
    pub fn stop(&self) {
        (self.halt)();
    }
    fn says(&self) -> Result<String, String> {
        match &*self.end.lock().unwrap() {
            None => Ok(format!(
                "job {} ({}) is running, {:.0}% done. Call `job` with this id, it waits for the end",
                self.id,
                self.what,
                self.part() * 100.0
            )),
            Some(Ok(t)) => Ok(format!("job {} ({}) is done. {t}", self.id, self.what)),
            Some(Err(e)) => Err(format!("job {} ({}) did not work: {e}", self.id, self.what)),
        }
    }
    /// its end, or how far it is when nobody wants to wait any longer
    pub(super) fn wait(&self, stop: &AtomicBool) -> Result<String, String> {
        let begin = Instant::now();
        while self.runs() && begin.elapsed() < PATIENCE && !stop.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(50));
        }
        self.says()
    }
}

impl Jobs {
    pub fn running(&self) -> Vec<Arc<Job>> {
        self.0.lock().unwrap().1.iter().filter(|j| j.runs()).cloned().collect()
    }
    /// Stop all of them and wait until they have cleaned up.
    pub fn end(&self) {
        let begin = Instant::now();
        self.running().iter().for_each(|j| j.stop());
        while !self.running().is_empty() && begin.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    /// Begin something in the background. `work` gives what the assistant reads at the end.
    pub(super) fn start(
        &self,
        what: &'static str,
        part: impl Fn() -> f32 + Send + Sync + 'static,
        halt: impl Fn() + Send + Sync + 'static,
        work: impl FnOnce() -> Result<String, String> + Send + 'static,
    ) -> Result<Arc<Job>, String> {
        let job = {
            let mut all = self.0.lock().unwrap();
            if all.1.iter().filter(|j| j.runs()).count() >= AT_ONCE {
                return Err("Too many jobs are running, wait for one of them or stop it".into());
            }
            all.0 += 1;
            let job = Arc::new(Job { id: all.0, what, part: Box::new(part), halt: Box::new(halt), end: Mutex::new(None) });
            all.1.push(job.clone());
            let many = all.1.len().saturating_sub(KEPT);
            all.1.drain(..many);
            job
        };
        let j = job.clone();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
            *j.end.lock().unwrap() = Some(r.unwrap_or_else(|_| Err("rustcut hit a bug with this".into())));
        });
        Ok(job)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Which {
    id: Option<u32>,
    #[serde(default)]
    stop: bool,
}

pub fn job(kit: &Kit, c: &Call) -> Result<String, String> {
    let a: Which = read(&c.args)?;
    let all = kit.jobs.0.lock().unwrap().1.clone();
    let Some(id) = a.id else {
        let all: Vec<String> = all.iter().map(|j| j.says().unwrap_or_else(|e| e)).collect();
        return Ok(if all.is_empty() { "There are no jobs".into() } else { all.join("\n") });
    };
    let j = all.iter().find(|j| j.id == id).ok_or(format!("There is no job {id}"))?;
    if a.stop {
        j.stop();
    }
    j.wait(&c.stop)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Find {
    what: String,
    clip: Option<Id>,
    media: Option<Id>,
    language: Option<String>,
    count: Option<usize>,
    length: Option<f64>,
}

pub(super) const NO_MODEL: &str = "What recognises speech is not on this computer yet, and it can not be fetched from here. Ask the person to click once in rustcut: Tools, Captions from speech, and there on the button that fetches it. Then try again";

/// the language and which of `MODELS` is for it
pub(super) fn model(language: Option<String>, w: &Wishes) -> Result<(String, usize), String> {
    if !speech::ready() {
        return Err("This copy of rustcut was built without speech recognition".into());
    }
    let language = language.unwrap_or(if w.language.is_empty() { "auto".into() } else { w.language.clone() }).to_lowercase();
    if language != "auto" && !LANGUAGES.iter().any(|l| l.0 == language) {
        return Err(format!("There is no language {language:?}, write a code such as en, de or ru"));
    }
    let which = usize::from(w.all_languages || !MODELS[0].knows(&language));
    if MODELS[which].item.path().is_none() { Err(NO_MODEL.into()) } else { Ok((language, which)) }
}

pub fn analyse(kit: &Kit, c: &Call) -> Result<String, String> {
    let a: Find = read(&c.args)?;
    let now = kit.desk.now()?;
    kit.desk.allow(c)?;
    let job = match a.what.as_str() {
        "words" => {
            if now.p.duration() == 0 {
                return Err("The timeline is empty. Put the video there first, then its words can be recognised".into());
            }
            model(a.language.clone(), &now.wishes)?;
            let prog = Arc::new(speech::Progress::default());
            let (p1, p2, k) = (prog.clone(), prog.clone(), kit.clone());
            kit.jobs.start(
                "speech recognition",
                move || p1.part(),
                move || p2.stop.store(true, Relaxed),
                move || listen(&k, &now, a.language, &prog),
            )?
        }
        "beats" => {
            let (k, stop) = (kit.clone(), c.stop.clone());
            let call = Call {
                tool: c.tool.clone(),
                args: serde_json::json!({ "clip": a.clip, "media": a.media }),
                client: c.client.clone(),
                run: c.run.clone(),
                stop,
            };
            kit.jobs.start("finding beats", || 0.0, || {}, move || hear_beats(&k, &call))?
        }
        "scenes" | "highlights" => {
            let p = now.p.clone();
            let film = |c: &Clip| {
                p.media_of(c).is_some_and(|m| !m.still && !m.is_line() && !m.is_lottie() && (m.video || a.what == "highlights" && m.audio))
            };
            let of: Vec<(Media, Option<Clip>)> = match (a.clip, a.media) {
                (Some(id), _) => {
                    let c = p.clip(id).ok_or_else(|| none(id))?;
                    vec![(p.media_of(c).filter(|_| film(c)).ok_or(format!("Clip {id} is no video"))?.clone(), Some(c.clone()))]
                }
                (_, Some(id)) => {
                    let m = p.media(id).filter(|m| !m.still && !m.is_line()).ok_or(format!("There is no such video {id}"))?;
                    vec![(m.clone(), p.tracks.iter().flat_map(|t| &t.clips).find(|c| c.media() == Some(id)).cloned())]
                }
                _ => {
                    let all = p.tracks.iter().flat_map(|t| &t.clips).filter(|c| film(c));
                    let all: Vec<_> = all.filter_map(|c| Some((p.media_of(c)?.clone(), Some(c.clone())))).collect();
                    // the longest is what somebody wants the best of
                    match a.what.as_str() {
                        "scenes" => all,
                        _ => all.into_iter().max_by_key(|x| x.1.as_ref().map(|c| c.len)).into_iter().collect(),
                    }
                }
            };
            if of.is_empty() {
                return Err("There is no video on the timeline. Say which file with media".into());
            }
            let (whole, scenes) = (a.media.is_some() && a.clip.is_none(), a.what == "scenes");
            let (count, length) = (a.count.unwrap_or(5).clamp(1, 50), a.length.unwrap_or(15.0).clamp(1.0, 600.0));
            let (part, stop) = (Arc::new(AtomicU32::new(0)), Arc::<AtomicBool>::default());
            let (p1, s1) = (part.clone(), stop.clone());
            let work = move || {
                if scenes { find_scenes(&p, &of, &part, &stop) } else { find_highlights(&p, &of[0], whole, (count, length), &part, &stop) }
            };
            kit.jobs.start(
                if scenes { "finding scenes" } else { "finding highlights" },
                move || p1.load(Relaxed) as f32 / 1000.0,
                move || s1.store(true, Relaxed),
                work,
            )?
        }
        other => return Err(format!("what is words, beats, scenes or highlights, not {other:?}")),
    };
    job.wait(&c.stop)
}

/// the seconds of its file a clip shows, all of it without one
fn part_of(p: &Project, m: &Media, c: Option<&Clip>) -> (f64, f64) {
    c.map_or((0.0, m.dur), |c| (c.part(p.fps).0.max(0.0), c.part(p.fps).1.min(m.dur)))
}
/// where a second of its file is on the timeline
fn place(p: &Project, c: &Clip, secs: f64) -> Option<i64> {
    let k = c.frame_at(secs, p.fps)?.round() as i64;
    (0..=c.len).contains(&k).then_some(c.start + k)
}

fn find_scenes(p: &Project, of: &[(Media, Option<Clip>)], part: &AtomicU32, stop: &AtomicBool) -> Result<String, String> {
    let mut out = String::from("New shots begin at these seconds of the timeline. Nothing was cut, `edit` with split does that.\n");
    for (n, (m, c)) in of.iter().enumerate() {
        let (from, to) = part_of(p, m, c.as_ref());
        let all = scene_changes(m, (from, to), |at| {
            let here = ((at - from) / (to - from).max(1e-3)).clamp(0.0, 1.0);
            part.store(((n as f64 + here) / of.len() as f64 * 1000.0) as u32, Relaxed);
            !stop.load(Relaxed)
        })?;
        if stop.load(Relaxed) {
            return Err("This was stopped".into());
        }
        let times: Vec<String> = match c {
            Some(c) => all.iter().filter_map(|s| place(p, c, *s)).map(|f| told(p, f)).collect(),
            None => all.iter().map(|s| short(*s)).collect(),
        };
        let what = c.as_ref().map_or(format!("file {} (its own seconds)", m.id), |c| format!("clip {}", c.id));
        _ = writeln!(out, "{what}: {}", if times.is_empty() { "none".into() } else { times.join(" ") });
    }
    Ok(out)
}

fn find_highlights(
    p: &Project,
    (m, c): &(Media, Option<Clip>),
    whole: bool,
    (count, length): (usize, f64),
    part: &AtomicU32,
    stop: &AtomicBool,
) -> Result<String, String> {
    let of = part_of(p, m, c.as_ref().filter(|_| !whole));
    let go = |x: f32| {
        part.store((x * 1000.0) as u32, Relaxed);
        !stop.load(Relaxed)
    };
    let l = liveliness(m, of, &go)?;
    let all = Heat::new(&l, m).pick(count, length);
    if all.is_empty() {
        return Ok("Nothing in it stands out by loudness or movement. Use `look` with from and to and choose by eye, or `words`".into());
    }
    let why = |h: &Highlight| {
        let one = |r: &Reason| match r {
            Reason::Loud => "loud".to_string(),
            Reason::Voice => "raised voice".into(),
            Reason::Bursts => "like laughter".into(),
            Reason::Moves => "movement".into(),
            Reason::Words(w) => name(w),
        };
        h.why.iter().map(one).collect::<Vec<_>>().join(", ")
    };
    let mut out = format!(
        "The liveliest moments of file {} {}, the best first, by loudness and movement only. Look at them before you choose. \
To put them in a row: `edit` with one add for each (media {}, from, to), and delete what was there before.\n",
        m.id,
        name(&m.name),
        m.id
    );
    for h in &all {
        _ = write!(out, "from {} to {}: {}", short(h.from), short(h.to), why(h));
        if let Some((a, b)) = c.as_ref().and_then(|c| Some((place(p, c, h.from)?, place(p, c, h.to)?))) {
            _ = write!(out, " (timeline {}-{})", told(p, a.min(b)), told(p, a.max(b)));
        }
        out.push('\n');
    }
    Ok(out)
}

/// below this no beat is taken
const SURE: f32 = 0.5;

/// Look for the beats of the music where nobody has done that yet. Waits for it.
pub(super) fn hear_beats(kit: &Kit, c: &Call) -> Result<String, String> {
    let p = kit.desk.now()?.p;
    let (clip, media) = (c.args["clip"].as_u64(), c.args["media"].as_u64());
    let all = || {
        p.tracks
            .iter()
            .flat_map(|t| t.clips.iter().map(move |c| (t, c)))
            .filter(|(_, c)| p.media_of(c).is_some_and(|m| m.audio && !m.is_line()))
    };
    let song = |(t, c): &(&Track, &Clip)| match (clip, media) {
        (Some(id), _) => c.id == id,
        (_, Some(id)) => c.media() == Some(id),
        _ => t.kind == TrackKind::Audio && p.media_of(c).is_some_and(|m| !m.video && m.talks.iter().all(|t| t.words.is_empty())),
    };
    let mut songs: Vec<(Media, u8)> = vec![];
    for (_, c) in all().filter(song) {
        let m = p.media_of(c).expect("it has sound");
        if !songs.iter().any(|s| s.0.id == m.id) {
            songs.push((m.clone(), c.sound));
        }
    }
    if songs.is_empty() {
        return Ok("There is no music on a track for sound. Say which clip".into());
    }
    let mut out = String::new();
    let mut found = vec![];
    for (m, sound) in songs {
        if !m.beats.at.is_empty() {
            _ = writeln!(out, "{}: {} beats a minute", name(&m.name), m.beats.bpm().unwrap_or(0.0).round());
            continue;
        }
        let c = Clip { sound, ..Clip::new(0, Kind::Media(m.id), 0, 1) };
        let beats = kit.bank.sound(&p, &m, &c, true).and_then(|s| find_beats(&Onsets::new(s.samples()))).filter(|b| b.1 >= SURE);
        match beats {
            Some((mut b, _)) => {
                b.tidy();
                let some: Vec<String> = b.at.iter().take(8).map(|t| short(*t)).collect();
                _ = writeln!(
                    out,
                    "{}: {} beats a minute, the first at {} s of the file",
                    name(&m.name),
                    b.bpm().unwrap_or(0.0).round(),
                    some.join(" ")
                );
                found.push((m.id, m.path.clone(), b));
            }
            None => _ = writeln!(out, "{}: no steady beat found", name(&m.name)),
        }
    }
    if !found.is_empty() {
        kit.desk.learn(Box::new(move |p| {
            for (id, path, b) in &found {
                p.media.iter_mut().filter(|m| m.id == *id && m.path == *path).for_each(|m| m.beats = b.clone());
            }
        }));
    }
    Ok(out.trim_end().into())
}
