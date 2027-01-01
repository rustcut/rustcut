//! Export without encoding, for a video whose clips were only cut. Their packets are taken over as they are. A cut between two key
//! frames needs the few pictures up to the next one encoded anew, that works for H.264 and HEVC. The sound is always mixed and
//! encoded: its packets are 21 ms long, so cuts would be heard and sound and picture would drift apart.
mod film;
pub mod make;
mod nal;
mod packets;
#[cfg(test)]
mod tests;

use crate::export::Settings;
use crate::model::*;
use packets::{COLOURS, Listed, NEVER, listed};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Whether an export takes over pictures as they are.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Copy {
    #[default]
    No,
    /// where every cut stays where it is
    Exact,
    /// also when clips have to begin a little earlier for it, at a key frame
    Keys,
}

/// Why pictures can not be taken over as they are.
#[derive(Clone, PartialEq, Debug)]
pub struct Why {
    pub text: String,
    /// the frame one has to look at
    pub at: Option<i64>,
    /// It would work with `Copy::Keys`. Clips begin or end up to so many seconds later than they should then.
    pub off: Option<f64>,
}

fn no<T>(text: impl Into<String>, at: Option<i64>) -> Result<T, Why> {
    Err(Why { text: text.into(), at, off: None })
}

/// pictures of one file, one after the other
struct Piece {
    file: usize,
    first: usize,
    /// when each is shown, from the start of the film
    times: Vec<i64>,
    parts: Vec<Part>,
}

#[derive(Clone, PartialEq, Debug)]
enum Part {
    /// these packets, without those of pictures before the first one
    As(Range<usize>),
    /// these pictures of the file, encoded
    Anew(Range<usize>),
}

pub struct Plan {
    files: Vec<(PathBuf, Arc<Listed>)>,
    pieces: Vec<Piece>,
    /// how many parts of a second its times are, and where the last picture ends
    rate: u32,
    end: i64,
    fps: Fps,
    /// for the pictures that have to be encoded
    encoder: &'static str,
    /// how many pictures there are, and how many of them are encoded
    pub pictures: usize,
    pub anew: usize,
    /// about how large the picture will be
    pub bytes: u64,
    pub codec: String,
    pub hdr: bool,
}

/// the codecs whose packets all are key frames, they live in MOV files
const EDITING: [&str; 3] = ["prores", "dnxhd", "mjpeg"];
// stays English
const SQUARE: [&str; 4] = ["1:1", "N/A", "", "0:1"];
/// More than this and it is an ordinary export, only worse.
const MOST: f64 = 0.6;

fn clock(p: &Project, frame: i64) -> String {
    let s = p.fps.secs(frame);
    format!("{}:{:02}", s as i64 / 60, s as i64 % 60)
}

/// What stands on the timeline and is no piece of a video, or changes one. Quick, it looks into no file.
pub fn why_not(p: &Project, set: &Settings) -> Option<Why> {
    clips(p, set).err()
}

/// The clips that make the film, without a gap, when nothing but them is seen and nothing is done to them.
fn clips<'a>(p: &'a Project, set: &Settings) -> Result<Vec<&'a Clip>, Why> {
    if p.globe {
        return no(t!("A 360° video is always drawn anew."), None);
    }
    if set.mark {
        return no(t!("The rustcut logo is switched on, see More."), None);
    }
    if (set.w, set.h) != (p.w, p.h) {
        return no(t!("Another resolution is chosen above."), None);
    }
    if set.fps != p.fps {
        return no(t!("Another frame rate is chosen above."), None);
    }
    let (from, to) = p.part(set.range);
    let seen = p.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.hide && !(t.captions && set.captions.contains(&t.name)));
    let all = seen.flat_map(|t| &t.clips).filter(|c| !c.off && !c.unseen() && c.start < to && c.end() > from);
    let mut all: Vec<&Clip> = all.collect();
    all.sort_by_key(|c| c.start);
    for (a, b) in all.iter().zip(all.iter().skip(1)).filter(|(a, b)| b.start < a.end()) {
        let (here, time) = (b.start.max(from), clock(p, b.start.max(from)));
        let text = [a, b].iter().any(|c| matches!(c.kind, Kind::Text(_)));
        let text = if text { tf!("There is text over the video at {time}.") } else { tf!("Something lies over the video at {time}.") };
        return no(text, Some(here));
    }
    let mut at = from;
    for c in &all {
        if c.start > at {
            break;
        }
        if let Some(text) = changed(p, c, &clock(p, c.start.max(from))) {
            return no(text, Some(c.start.max(from)));
        }
        at = c.end();
    }
    if at < to {
        return no(tf!("There is a gap at {time}.", time = clock(p, at)), Some(at));
    }
    Ok(all)
}

/// What is done to a clip, or to the picture of its file. A new field of `Clip` has to say here whether it is seen.
fn changed(p: &Project, c: &Clip, time: &str) -> Option<String> {
    #[rustfmt::skip]
    let Clip {
        kind: _, freeze, reverse, speed, ramp, between, flip_h, flip_v, fade_in, fade_out, trans, params, drives, follow, aim, space, body,
        globe, orient, shutter: _, anim_in, anim_out, anim_loop, effects, masks, matte, blend, camera,
        // nobody sees these
        id: _, start: _, len: _, src_in: _, muted: _, group: _, timing: _, kin: _, tape: _, sound: _, side: _, gain: _, sound_effects: _,
        route: _, repairs: _, takes: _, done: _, seed: _, marks: _, said: _, cut_before: _, cut_after: _, moved: _, late: _, seam: _,
        name: _, color: _, off: _, opening: _, pressed: _,
        // it is seen by its effects, animations and keys, which are asked above
        edit: _,
    } = c;
    let film = p.media_of(c).filter(|m| m.video && !m.still && !m.loops && !m.is_line() && !m.is_lottie() && !c.is_open());
    let Some(m) = film else {
        return Some(tf!("The picture at {time} doesn't come from a video file."));
    };
    let touched = |all: &[Param]| all.iter().any(|x| params.get(x).is_some_and(|a| !a.keys.is_empty() || a.v != x.info().default));
    let after = p.find(c.id).is_some_and(|(t, i)| p.tracks[t].clips.get(i + 1).is_some_and(|n| n.start == c.end() && n.trans.is_some()));
    if trans.is_some() || after {
        return Some(tf!("There is a transition beside the clip at {time}."));
    }
    if effects.iter().any(|e| !e.off) {
        return Some(tf!("The clip at {time} has an effect."));
    }
    if *freeze || *reverse || *speed != 1.0 || ramp.is_some() || *between != Between::Repeat || touched(&[Param::Time]) {
        return Some(tf!("The clip at {time} doesn't play at its usual speed."));
    }
    let heard = |d: &Drive| matches!(d.what, Address::Clip(x) if Param::SOUND.contains(&x));
    let moves = !anim_in.is_empty() || !anim_out.is_empty() || !anim_loop.is_empty() || !drives.iter().all(heard);
    if moves || follow.is_some() || aim.is_some() {
        return Some(tf!("The clip at {time} is animated."));
    }
    if *fade_in != 0 || *fade_out != 0 || touched(&[Param::Opacity]) {
        return Some(tf!("The clip at {time} fades or is see-through."));
    }
    if !masks.is_empty() || matte.is_some() || *blend != Blend::Normal || m.alpha {
        return Some(tf!("The clip at {time} has a mask, a blend mode or empty areas."));
    }
    let placed = [space.is_some(), body.is_some(), globe.is_some(), camera.is_some(), *orient, *flip_h, *flip_v].contains(&true);
    if placed || touched(&Param::PICTURE) || touched(&Param::SPACE) {
        return Some(tf!("The clip at {time} was moved, scaled, turned or cropped."));
    }
    if m.treat.combed {
        return Some(tf!("The clip at {time} has comb lines, and rustcut removes them."));
    }
    if m.treat.chosen() != Treat::default() {
        return Some(tf!("The file of the clip at {time} says something wrong about itself, and a copy would say it too."));
    }
    if (m.w, m.h) != (p.w, p.h) {
        return Some(tf!("The clip at {time} is {} x {} and the video {} x {}.", m.w, m.h, p.w, p.h));
    }
    None
}

/// What becomes of every picture, or why it does not work. Slow, it reads files and may try out an encoder.
pub fn plan(p: &Project, set: &Settings, stop: &AtomicBool) -> Result<Plan, Why> {
    let all = clips(p, set)?;
    let (from, to) = p.part(set.range);
    if all.is_empty() {
        return no(t!("there is nothing to export"), None);
    }
    // ffmpeg makes the same choice for its own films
    let mut finer = 1;
    while p.fps.num * finer < 10_000 {
        finer *= 2;
    }
    let (rate, unit) = (p.fps.num * finer, (p.fps.den * finer) as i64);
    let mut files: Vec<(PathBuf, Arc<Listed>)> = vec![];
    let mut pieces: Vec<Piece> = vec![];
    // the clip each piece begins with, and the one before
    let (mut heads, mut before): (Vec<&Clip>, Option<&Clip>) = (vec![], None);
    for c in &all {
        let Some(m) = p.media_of(c) else { continue };
        let (start, end) = (c.start.max(from), c.end().min(to));
        let time = clock(p, start);
        let bad = |e: String| Why { text: format!("{}: {e}", m.name), at: Some(start), off: None };
        let file = match files.iter().position(|f| f.0 == m.path) {
            Some(n) => n,
            None => {
                let l = listed(&m.path, stop).map_err(bad)?;
                fits(set, &l, files.first().map(|f| &*f.1), &time).map_err(|text| Why { text, at: Some(start), off: None })?;
                files.push((m.path.clone(), l));
                files.len() - 1
            }
        };
        let l = &files[file].1;
        let (mut first, mut times) = times(l, c, (start, end), p.fps, unit).ok_or_else(|| Why {
            text: tf!(
                "The clip at {time} has {} frames per second and the video {}.",
                crate::lang::point((m.fps * 100.0).round() / 100.0),
                crate::lang::point((p.fps.f64() * 100.0).round() / 100.0)
            ),
            at: Some(start),
            off: None,
        })?;
        times.iter_mut().for_each(|t| *t += (start - from) * unit);
        let before = before.replace(c);
        let last = pieces.last_mut().filter(|l| l.file == file);
        if last.as_ref().is_some_and(|l| l.first + l.times.len() == first + 1) && before.is_some_and(|b| p.goes_on(b, c)) {
            // cut in the middle of a picture, which goes on
            first += 1;
            times.remove(0);
        }
        match last.filter(|l| l.first + l.times.len() == first) {
            Some(l) => l.times.extend(times),
            None => {
                pieces.push(Piece { file, first, times, parts: vec![] });
                heads.push(c);
            }
        }
    }
    let codec = files[0].1.codec.clone();
    let smart = files[0].1.sets.is_some();
    let (mut pictures, mut anew, mut bytes) = (0, 0, 0u64);
    for p in &mut pieces {
        let l = &files[p.file].1;
        let mut f = l.open().map_err(|text| Why { text, at: None, off: None })?;
        let all = p.first..p.first + p.times.len();
        p.parts = split(l, all.clone(), |i| l.starts(&mut f, i));
        pictures += all.len();
        for part in &p.parts {
            match part {
                Part::As(r) => bytes += l.packets[r.clone()].iter().map(|p| p.size as u64).sum::<u64>(),
                Part::Anew(r) => {
                    anew += r.len();
                    bytes += r.clone().map(|i| l.packets[l.shown[i] as usize].size as u64).sum::<u64>() * 2;
                }
            }
        }
    }
    let encoder = if anew == 0 { Some("") } else { files[0].1.sets.as_ref().and_then(|_| make::encoder(&files[0].1)) };
    let Some(encoder) = encoder else {
        let name = codec.to_uppercase();
        let text = if smart {
            tf!("This computer can't encode {name} of this kind, so clips can only begin at its key frames, and some begin elsewhere.")
        } else {
            tf!("{name} can only be cut at its key frames without loss, and some clips begin elsewhere.")
        };
        let at = pieces.iter().position(|p| p.parts.iter().any(|p| matches!(p, Part::Anew(_)))).map(|n| heads[n].start.max(from));
        let off = on_keys(p, set, stop).map(|k| k.1);
        return Err(Why { text, at, off });
    };
    if anew as f64 > pictures as f64 * MOST {
        return no(
            t!("Nearly everything would be encoded anyway: the clips are short, or their files have few places where a video can begin."),
            None,
        );
    }
    let hdr = all.iter().any(|c| p.media_of(c).is_some_and(|m| m.hdr));
    Ok(Plan { files, pieces, rate, end: (to - from) * unit, fps: p.fps, encoder, pictures, anew, bytes, codec, hdr })
}

/// Is this file like the first one, and can what is exported hold it?
fn fits(set: &Settings, l: &Listed, first: Option<&Listed>, time: &str) -> Result<(), String> {
    let codec = l.codec.to_uppercase();
    let to = set.path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let takes: &[&str] = match to.as_str() {
        "mkv" => &["h264", "hevc", "av1", "vp9", "mpeg2video", "mpeg4", "prores", "mjpeg"],
        "mov" => &["h264", "hevc", "prores", "dnxhd", "mjpeg", "mpeg4"],
        _ => &["h264", "hevc", "av1", "vp9", "mpeg2video", "mpeg4"],
    };
    if !takes.contains(&l.codec.as_str()) {
        return Err(tf!("{codec} can't be copied into this kind of file."));
    }
    if !SQUARE.contains(&l.says("sample_aspect_ratio")) {
        return Err(tf!("The pixels of the clip at {time} are not square."));
    }
    let Some(first) = first else { return Ok(()) };
    if l.codec != first.codec {
        return Err(tf!("The clip at {time} is {codec} and the first one {}.", first.codec.to_uppercase()));
    }
    let other = l.look.iter().zip(&first.look).find(|(a, b)| a != b);
    if let Some(((what, _), _)) = other {
        return Err(if *what == "rotation" {
            tf!("The clip at {time} was filmed with the camera turned another way than the first one.")
        } else {
            tf!("The clip at {time} has other colours than the first one: {} and not {}.", said(l), said(first))
        });
    }
    if l.sets.is_none() && film::entry(&l.moov) != film::entry(&first.moov) {
        return Err(tf!("The clip at {time} was encoded in another way than the first one."));
    }
    Ok(())
}

/// colours in the words of ffmpeg
fn said(l: &Listed) -> String {
    let all = ["pix_fmt"].into_iter().chain(COLOURS.map(|c| c.0)).map(|k| l.says(k)).filter(|x| !x.is_empty());
    all.collect::<Vec<_>>().join(" ")
}

/// The pictures a clip shows from frame `start` to `end` of the timeline: the first one, and when each is shown, from `start`. None
/// when that are other ones than those in the file, because it runs at another speed than the video.
fn times(l: &Listed, c: &Clip, (start, end): (i64, i64), fps: Fps, unit: i64) -> Option<(usize, Vec<i64>)> {
    let at = |k: i64| l.picture_at(c.src_in + fps.secs(k - c.start));
    let (first, last) = (at(start), at(end - 1));
    let begins: Vec<i64> = {
        let mut of: Vec<i64> = vec![];
        for k in start..end {
            let n = at(k) - first;
            if n > of.len() {
                of.clear(); // one was left out
                break;
            }
            if n == of.len() {
                of.push((k - start) * unit);
            }
        }
        of
    };
    let all = (end - start) * unit;
    // held only where the file begins or ends, each other one for a frame
    let even = begins.len() == last - first + 1
        && (0..begins.len()).all(|n| {
            let held = n + first == 0 || n + first + 1 == l.shown.len();
            held || begins.get(n + 1).unwrap_or(&all) - begins[n] == unit
        });
    if even {
        return Some((first, begins));
    }
    // phones film at a rate that changes: each picture at its own time, as long as it is meant to be the rate of the video
    let n = l.shown.len();
    let own = (n - 1) as f64 / (l.time(n - 1) - l.time(0)).max(1e-9);
    if (own / fps.f64() - 1.0).abs() > 0.03 {
        return None;
    }
    let (zero, ticks) = (c.src_in + fps.secs(start - c.start), unit as f64 * fps.f64());
    let mut shown = vec![0i64];
    for n in first + 1..n {
        let t = ((l.time(n) - zero) * ticks).round() as i64;
        if t >= all {
            break;
        }
        shown.push(t.max(shown[shown.len() - 1] + 1));
    }
    Some((first, shown))
}

/// What can be taken over of these pictures. `starts` says of a packet whether a film can begin with it.
fn split(l: &Listed, all: Range<usize>, mut starts: impl FnMut(usize) -> bool) -> Vec<Part> {
    let mut parts = vec![];
    let mut at = all.start;
    let anew = |from: usize, to: usize, parts: &mut Vec<Part>| {
        if from < to {
            parts.push(Part::Anew(from..to));
        }
    };
    let mut from = at;
    while at < all.end {
        let packet = l.shown[at] as usize;
        if !l.packets[packet].key || !starts(packet) {
            at += 1;
            continue;
        }
        // as many packets as show all pictures up to one of them, and none behind the end
        let (mut last, mut count, mut good) = (at, 0, None);
        for i in packet..l.packets.len() {
            let n = l.nth[i] as usize;
            if l.nth[i] == NEVER || n >= all.end {
                break;
            }
            if n < at {
                continue;
            }
            (last, count) = (last.max(n), count + 1);
            if last - at + 1 == count {
                good = Some((i + 1, last + 1));
            }
        }
        let Some((packets, to)) = good else {
            at += 1;
            continue;
        };
        anew(from, at, &mut parts);
        parts.push(Part::As(packet..packets));
        (at, from) = (to, to);
    }
    anew(from, all.end, &mut parts);
    parts
}

/// The project with clips that begin and end where they can be copied, and how many seconds that is off at most. What comes later
/// makes room, so nothing is cut away. None when the next key frame is too far.
pub fn on_keys(p: &Project, set: &Settings, stop: &AtomicBool) -> Option<(Project, f64)> {
    const FAR: f64 = 12.0;
    let (mut from, mut to) = p.part(set.range);
    let all: Vec<Id> = clips(p, set).ok()?.iter().map(|c| c.id).collect();
    let (mut q, mut off) = (p.clone(), 0i64);
    let mut before: Option<(PathBuf, usize)> = None;
    for id in all {
        let c = q.clip(id)?.clone();
        let path = q.media_of(&c)?.path.clone();
        let l = listed(&path, stop).ok()?;
        let mut f = l.open().ok()?;
        let source = |k: i64| c.src_in + p.fps.secs(k - c.start);
        let (begin, end) = (c.start.max(from), c.end().min(to));
        let (first, until) = (l.picture_at(source(begin)), l.picture_at(source(end - 1)) + 1);
        let key = if before.as_ref().is_some_and(|b| b.0 == path && b.1 == first) {
            first
        } else {
            (0..=first).rev().find(|n| l.starts(&mut f, l.shown[*n] as usize))?
        };
        let early = if key == first { 0 } else { ((source(begin) - l.time(key) + 0.001) * p.fps.f64()).floor() as i64 };
        // the last picture may need some that are shown after it
        let whole = |to: &usize| split(&l, key..*to, |i| l.nth[i] as usize == key).iter().all(|p| matches!(p, Part::As(_)));
        let late = ((until..=l.shown.len().min(until + 32)).find(whole)? - until) as i64;
        before = Some((path, until + late as usize));
        off = off.max(early).max(late);
        // where a marked range begins or ends in the middle of a clip there is more of it already
        let (front, back) = (begin - c.start, c.end() - end);
        if p.fps.secs(off) > FAR || front > 0 && front < early || back > 0 && back < late {
            return None;
        }
        let (front, back) = (if front > 0 { 0 } else { early }, if back > 0 { 0 } else { late });
        for o in q.tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|o| o.id != id) {
            o.start += if o.start >= c.end() {
                front + back
            } else if o.start >= c.start {
                front
            } else {
                0
            };
        }
        let later = |t: i64| {
            t + if t >= c.end() {
                front + back
            } else if t >= c.start {
                front
            } else {
                0
            }
        };
        q.markers.iter_mut().for_each(|m| m.t = later(m.t));
        let now = q.clip_mut(id)?;
        now.src_in = (now.src_in - p.fps.secs(front)).max(0.0);
        now.len += front + back;
        from -= early - front;
        to += early.min(front) + late;
    }
    q.range = set.range.map(|_| (from, to));
    Some((q, p.fps.secs(off)))
}
