//! Writes the film of a plan, and looks at the finished file before anybody gets it.
use super::film::{self, Film, Sample};
use super::nal::{Codec, Mix, Sets};
use super::packets::{COLOURS, Listed, Packet, look, packets};
use super::{Part, Plan};
use crate::export::encoders::{rate_args, short_of_memory};
use crate::export::{CANCELLED, Format, Progress};
use crate::lock::Mutex;
use crate::media::{ffmpeg, free_memory, inside, open, within};
use crate::model::Fps;
use std::collections::HashMap;
use std::io::Read;
use std::ops::Range;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};

// stays English
/// Arguments for pieces that stand beside copied ones: nobody should see which are which, and nothing is shown out of order.
fn args(encoder: &str, l: &Listed) -> Option<Vec<String>> {
    let pixels = match (encoder.starts_with("lib"), l.pixels.as_str()) {
        // a plus keeps ffmpeg from taking another one when the encoder does not know it
        (true, p) => format!("+{p}"),
        (false, "yuv420p") => "nv12".into(),
        (false, "yuv420p10le") => "p010le".into(),
        _ => return None,
    };
    let mut a = rate_args(encoder, 100, None);
    if encoder.starts_with("lib") && l.rate > 0 {
        // enough for pictures without B-frames, and no end of it where the file itself has little
        let most = (l.rate * 2).to_string();
        a.extend(["-maxrate", &most, "-bufsize", &most].map(String::from));
    }
    a.extend(["-c:v", encoder, "-pix_fmt", &pixels, "-bf", "0", "-g", "600"].map(String::from));
    match encoder {
        "libx264" => {
            let kinds = [("Baseline", "baseline"), ("Main", "main"), ("High 10", "high10"), ("High 4:2:2", "high422"), ("High", "high")];
            if let Some((_, kind)) = kinds.into_iter().find(|k| l.profile.contains(k.0)) {
                a.extend(["-profile:v", kind].map(String::from));
            }
            // a player may throw away pictures it has not shown yet when the next ones need more or less room
            a.extend(["-refs", &l.refs.clamp(1, 6).to_string(), "-x264-params", "stitchable=1:scenecut=0"].map(String::from));
        }
        "libx265" => a.extend(["-x265-params", "log-level=error:bframes=0:scenecut=0:open-gop=0:info=0"].map(String::from)),
        _ => {}
    }
    a.extend(colours(l).flat_map(|(_, option, v)| [option, v].map(String::from)));
    Some(a)
}

/// What a file says about its colours: the name that filters have for it, the option of ffmpeg, and the value.
fn colours(l: &Listed) -> impl Iterator<Item = (&'static str, &'static str, &str)> {
    let all = ["range", "colorspace", "color_trc", "color_primaries"].into_iter().zip(COLOURS);
    all.map(|(filter, (what, option))| (filter, option, l.says(what))).filter(|x| !["", "unknown", "reserved", "gbr"].contains(&x.2))
}

/// The first encoder here that can make pictures of this kind. Tries it once.
pub fn encoder(l: &Listed) -> Option<&'static str> {
    static FOUND: LazyLock<Mutex<HashMap<(String, String), Option<&'static str>>>> = LazyLock::new(Default::default);
    let of = (l.codec.clone(), l.pixels.clone());
    if let Some(e) = FOUND.lock().unwrap().get(&of) {
        return *e;
    }
    let all = if l.codec == "h264" { Format::H264 } else { Format::Hevc }.encoders();
    // the processor makes the same every time, and these are few pictures
    let all = all.iter().rev().filter(|e| !e.ends_with("_vaapi"));
    let found = all.copied().find(|e| {
        let Some(a) = args(e, l) else { return false };
        let same: String = colours(l).map(|(filter, _, v)| format!(":{filter}={v}")).collect();
        let source = format!("testsrc2=s=640x360:r=30,format={},setparams=field_mode=prog{same}", l.pixels);
        let mut c = ffmpeg();
        c.args(["-f", "lavfi", "-i", &source, "-frames:v", "3"]).args(a);
        c.args(["-f", "null", "-"]);
        within(c, Duration::from_secs(60)).is_ok_and(|o| o.status.success())
    });
    FOUND.lock().unwrap().insert(of, found);
    found
}

/// How far it is, of `WHOLE`: when the pictures are written, and when the sound is beside them.
pub const WHOLE: usize = 1000;
const WRITTEN: usize = 500;
pub const MUXED: usize = 750;
/// how much longer a picture takes that is encoded than one that is copied
const HARD: usize = 20;

fn tell(prog: &Progress, encodes: bool) {
    *prog.stage.lock().unwrap() = if encodes { "Encoding the pictures at the cuts" } else { "Copying the pictures" };
}

/// one that was encoded
struct Made {
    data: Vec<u8>,
    packets: Vec<Packet>,
    sets: Sets,
}

fn encode(plan: &Plan, file: usize, part: &Range<usize>, to: &Path, prog: &Progress) -> Result<Made, String> {
    let (path, l) = &plan.files[file];
    let clock = inside(path);
    let (from, until) = (l.time(part.start) + l.zero, l.time(part.end - 1) + l.zero);
    let mut c = ffmpeg();
    c.arg("-copyts");
    let seek = from - clock.start - clock.early;
    if seek > 0.1 {
        c.args(["-noaccurate_seek", "-ss", &format!("{seek:.6}")]);
    }
    c.arg("-noautorotate");
    open(&mut c, path);
    // evenly here, whenever they are shown: an encoder drops what comes too soon after another
    let Fps { num, den } = plan.fps;
    let pick = format!("select='between(t,{:.6},{:.6})',settb={den}/{num},setpts=N", from - 0.0003, until + 0.0003);
    c.args(["-map", "0:V:0", "-vf", &pick, "-fps_mode", "passthrough", "-frames:v", &part.len().to_string()]);
    c.args(["-enc_time_base", &format!("{den}:{num}")]).args(args(plan.encoder, l).unwrap_or_default()).args(["-f", "mp4"]).arg(to);
    heard(c, prog)?;
    let packets = packets(to, &prog.stop)?;
    let data = std::fs::read(to).map_err(|e| e.to_string())?;
    if packets.len() != part.len() {
        // stays English
        let said = format!("{} pictures instead of {}", packets.len(), part.len());
        return Err(said);
    }
    let sets = Codec::of(&l.codec).and_then(|c| Some(Sets::read(c, film::settings(film::atom(&data, &[b"moov"])?, c.atom())?)));
    // stays English
    let sets = sets.ok_or("no settings")?.map_err(|e| e.to_string())?;
    Ok(Made { data, packets, sets })
}

// stays English, what goes wrong here is for a bug report
impl Plan {
    /// Makes an MP4 with the picture alone. What went wrong is for the log, mostly in the words of ffmpeg.
    pub fn write(&self, to: &Path, prog: &Progress) -> Result<(), String> {
        let io = |e: std::io::Error| e.to_string();
        let mut film = Film::new(to).map_err(io)?;
        let first = &self.files[0].1;
        let mut mix = Codec::of(&first.codec).filter(|_| first.sets.is_some()).map(Mix::new);
        let mut runs = vec![];
        for (_, l) in &self.files {
            runs.push(match (&mut mix, &l.sets) {
                (Some(m), Some(s)) => m.add(s)?,
                _ => 0,
            });
        }
        let (weight, done) = (self.pictures - self.anew + self.anew * HARD, AtomicUsize::new(0));
        let on = |n: usize| {
            let part = (done.fetch_add(n, Relaxed) + n) * WRITTEN / weight.max(1);
            prog.done.store(part as i64, Relaxed);
        };
        tell(prog, self.anew > 0);
        let parts: Vec<(&super::Piece, &Part)> = self.pieces.iter().flat_map(|p| p.parts.iter().map(move |x| (p, x))).collect();
        let anew: Vec<_> = (0..parts.len()).filter(|i| matches!(parts[*i].1, Part::Anew(_))).collect();
        let mut samples: Vec<Vec<Sample>> = parts.iter().map(|_| vec![]).collect();
        let small = short_of_memory(self.encoder, first.size, free_memory());
        let next = AtomicUsize::new(0);
        std::thread::scope(|s| -> Result<(), String> {
            let (next, (tx, rx)) = (&next, sync_channel(1));
            for _ in 0..anew.len().min(if small { 1 } else { 4 }) {
                let (tx, parts, anew) = (tx.clone(), &parts, &anew);
                s.spawn(move || {
                    while let Some(i) = anew.get(next.fetch_add(1, Relaxed)).filter(|_| !prog.stop.load(Relaxed)) {
                        let (piece, Part::Anew(r)) = parts[*i] else { continue };
                        let file = to.with_extension(format!("{i}.anew"));
                        let made = encode(self, piece.file, r, &file, prog);
                        let _ = std::fs::remove_file(file);
                        let bad = made.is_err();
                        if tx.send((*i, made)).is_err() || bad {
                            break;
                        }
                    }
                });
            }
            drop(tx);
            // one error ends it: the channel is gone then, and with it the others
            for (i, made) in rx {
                let (made, mix) = (made?, mix.as_mut().ok_or("no settings")?);
                let (piece, Part::Anew(r)) = parts[i] else { continue };
                let n = mix.add(&made.sets)?;
                for (k, p) in made.packets.iter().enumerate() {
                    let data = p.of(&made.data).ok_or("a piece is damaged")?;
                    let data = mix.fit(data, n, k == 0)?;
                    samples[i].push(film.put(&data, p.key, piece.times[r.start + k - piece.first]).map_err(io)?);
                    on(HARD);
                }
            }
            Ok(())
        })?;
        tell(prog, false);
        for (i, (piece, part)) in parts.iter().enumerate() {
            let Part::As(r) = part else { continue };
            let l = &self.files[piece.file].1;
            let mut f = l.open()?;
            let start = l.nth[r.start];
            for k in r.clone().filter(|k| l.nth[*k] >= start) {
                if prog.stop.load(Relaxed) {
                    return Err(CANCELLED.into());
                }
                let mut data = l.read(&mut f, k)?;
                if let Some(m) = &mix {
                    data = m.fit(&data, runs[piece.file], k == r.start)?;
                }
                let at = piece.times[l.nth[k] as usize - piece.first];
                samples[i].push(film.put(&data, l.packets[k].key, at).map_err(io)?);
                on(1);
            }
        }
        if prog.stop.load(Relaxed) {
            return Err(CANCELLED.into());
        }
        let sets = match (&mix, Codec::of(&first.codec)) {
            (Some(m), Some(c)) => Some((c.atom(), m.atom()?)),
            _ => None,
        };
        film.end(&samples.concat(), (self.rate, self.end), &first.moov, sets).map_err(io)
    }

    /// Is every picture there, at its time, and can the places be played where something was put together?
    pub fn check(&self, file: &Path, prog: &Progress) -> Result<(), String> {
        let want: Vec<i64> = self.pieces.iter().flat_map(|p| &p.times).copied().collect();
        let l = look(file, &prog.stop)?;
        let got = l.shown.len();
        if got != want.len() {
            return Err(format!("{got} pictures instead of {}", want.len()));
        }
        // MKV counts in milliseconds
        let off = |n: &usize| (l.time(*n) - l.time(0) - want[*n] as f64 / self.rate as f64).abs() > 0.0015;
        if let Some(n) = (0..got).find(off) {
            return Err(format!("picture {n} is shown at {}", l.time(n) - l.time(0)));
        }
        // By the clock of the file and not by ours: an encoder puts 21 ms of nothing in front of the sound, and ours moves with that.
        let first = l.time(0) + l.zero;
        if first.abs() > 0.002 {
            return Err(format!("the first picture is shown at {first}"));
        }
        // from a key frame over each seam, a few pictures on
        const ON: usize = 12;
        let mut seams = vec![0, want.len()];
        let mut at = 0;
        for p in &self.pieces {
            for part in &p.parts {
                seams.push(at);
                at += match part {
                    Part::Anew(r) => r.len(),
                    Part::As(r) => r.clone().filter(|k| self.files[p.file].1.nth[*k] >= self.files[p.file].1.nth[r.start]).count(),
                };
            }
        }
        seams.sort();
        seams.dedup();
        let (mut looks, mut f): (Vec<Range<usize>>, _) = (vec![], l.open()?);
        for n in seams {
            let from = (0..n).rev().find(|k| l.starts(&mut f, l.shown[*k] as usize)).unwrap_or(0);
            let to = (n + ON).min(got);
            match looks.last_mut().filter(|l| l.end >= from) {
                Some(l) => l.end = l.end.max(to),
                None => looks.push(from..to),
            }
        }
        let (next, bad) = (AtomicUsize::new(0), Mutex::new(None));
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    while let Some(r) = looks.get(next.fetch_add(1, Relaxed)).filter(|_| !prog.stop.load(Relaxed)) {
                        prog.done.fetch_add(((WHOLE - MUXED) / looks.len()) as i64, Relaxed);
                        if let Err(e) = plays(file, (l.time(r.start) + l.zero, l.time(r.end - 1) + l.zero), r.len(), prog) {
                            *bad.lock().unwrap() = Some(e);
                            next.store(looks.len(), Relaxed);
                        }
                    }
                });
            }
        });
        bad.lock().unwrap().take().map_or(Ok(()), Err)
    }
}

/// Decodes what is shown from one second to the other, and counts it.
fn plays(file: &Path, (from, to): (f64, f64), count: usize, prog: &Progress) -> Result<(), String> {
    let mut c = ffmpeg();
    c.args(["-xerror", "-copyts"]);
    if from > 0.1 {
        c.args(["-noaccurate_seek", "-ss", &format!("{from:.6}")]);
    }
    open(&mut c, file);
    let pick = format!("select='between(t,{:.6},{:.6})',scale=16:16,format=gray,settb=1,setpts=N", from - 0.0006, to + 0.0006);
    c.args(["-map", "0:V:0", "-vf", &pick, "-fps_mode", "passthrough", "-frames:v", &count.to_string(), "-f", "rawvideo", "pipe:1"]);
    let (out, said) = heard(c, prog)?;
    let got = out.len() / 256;
    if got != count || !said.is_empty() {
        // stays English
        let said = format!("{got} of {count} pictures from {from:.3} s can be played. {said}");
        return Err(said);
    }
    Ok(())
}

/// What an ffmpeg writes, and what it complains about without giving up: pictures before the one it was sent to may lack others.
/// It ends with the export, and after ten minutes.
pub fn heard(mut c: Command, prog: &Progress) -> Result<(Vec<u8>, String), String> {
    let child = c.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let mut child = child.map_err(|e| crate::media::no_start("ffmpeg", e))?;
    let (mut out, mut err) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let start = Instant::now();
    std::thread::scope(|s| {
        let all = |from: &mut dyn Read| {
            let mut all = vec![];
            let _ = from.read_to_end(&mut all);
            all
        };
        let (out, err) = (s.spawn(move || all(&mut out)), s.spawn(move || all(&mut err)));
        let good = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status.success(),
                Ok(None) if !prog.stop.load(Relaxed) && start.elapsed() < Duration::from_secs(600) => {}
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break false;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
        let said = String::from_utf8_lossy(&err).trim().to_string();
        match (prog.stop.load(Relaxed), good) {
            (true, _) => Err(CANCELLED.into()),
            (_, true) => Ok((out, said)),
            // stays English
            _ => Err(format!("ffmpeg after {} s: {said}", start.elapsed().as_secs())),
        }
    })
}
