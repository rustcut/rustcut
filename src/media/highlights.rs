//! What can be measured of a long recording to find its lively moments, see model/highlights.rs: how loud each sound track is, ten
//! times a second, and how much the picture changes. It is read as a stream, so hours of it take a few MB.
use crate::media::*;
use crate::model::*;
use std::collections::VecDeque;
use std::io::{BufReader, Read};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// samples a second, enough for voices
const RATE: usize = 8000;
const BLOCK: usize = (RATE as f64 * MOMENT) as usize;
/// the envelope in which a rhythm is looked for has a number for so many samples, and so many numbers
const DENSE: usize = RATE / 100;
const LONG: usize = 200;
/// a recording can have game, voice and chat apart, more than that nobody has
const TRACKS: usize = 8;
/// size of the pictures that are compared
const SMALL: (usize, usize) = (48, 27);
/// So many pixels are decoded to see every movement, a few minutes of a usual video. Longer ones only show their key frames.
const PIXELS: f64 = 2e10;
/// Key frames further apart than this, in seconds, say nothing about what goes on between them.
const RARE: f64 = 12.0;

/// Listens to and looks at this part of a file. `go` gets how much is done, 0 to 1, from several threads, and says whether to go on;
/// after a no the answer is worth nothing. Takes a minute or more for an hour.
pub fn liveliness(m: &Media, (from, to): (f64, f64), go: &(dyn Fn(f32) -> bool + Sync)) -> Result<Lively, String> {
    let part = (from.max(0.0), to.min(m.dur));
    let lost = || tf!("{} could not be read", m.name);
    if !m.path.exists() {
        return Err(lost());
    }
    let sounds = if m.audio { m.sounds.len().clamp(1, TRACKS) } else { 0 };
    let looks = m.video && !m.still && !m.is_lottie();
    let done: Vec<AtomicU32> = (0..sounds + looks as usize).map(|_| AtomicU32::new(0)).collect();
    let goes = |job: usize, at: f64| {
        done[job].store((at / (part.1 - part.0).max(MOMENT) * 1000.0) as u32, Relaxed);
        go(done.iter().map(|d| d.load(Relaxed).min(1000)).sum::<u32>() as f32 / 1000.0 / done.len() as f32)
    };
    let (ears, moves) = std::thread::scope(|s| {
        let goes = &goes;
        let ears: Vec<_> = (0..sounds).map(|i| s.spawn(move || hear(m, i, part, &|at| goes(i, at)))).collect();
        let moves = looks.then(|| s.spawn(move || watch(m, part, &|at| goes(sounds, at))));
        let ears: Vec<Ear> = ears.into_iter().filter_map(|t| t.join().ok()?).collect();
        (ears, moves.and_then(|t| t.join().ok()?))
    });
    if ears.is_empty() && moves.is_none() && !done.is_empty() {
        return Err(lost());
    }
    let moves = moves.unwrap_or_default();
    // a file with a broken clock can say that it lasts for months
    let long = ears.iter().map(|e| e.loud.len()).fold(moves.len(), usize::max);
    Ok(Lively { from: part.0, to: part.1.min(part.0 + long as f64 * MOMENT), ears, moves })
}

/// ffmpeg that begins to read at second `from` of a file, whose times stay as they are. Gives the time that belongs to `from`.
fn reads(path: &std::path::Path, from: f64, more: &[&str]) -> (Command, f64) {
    let clock = inside(path);
    let (mut c, zero) = (ffmpeg(), clock.video + from);
    c.args(more).arg("-copyts");
    let seek = zero - clock.start - clock.early - 1.0;
    if seek > 0.1 {
        c.args(["-ss", &format!("{seek:.3}")]);
    }
    open(&mut c, path);
    (c, zero)
}

/// Hands on what a program writes in pieces of this size until `each` has enough.
fn pieces(c: Command, size: usize, mut each: impl FnMut(&[u8]) -> bool) {
    let Ok(mut child) = gentle(c).stdout(Stdio::piped()).spawn() else { return };
    let mut pipe = BufReader::with_capacity(1 << 16, child.stdout.take().unwrap());
    let mut data = vec![0u8; size];
    while pipe.read_exact(&mut data).is_ok() && each(&data) {}
    let _ = child.kill();
    let _ = child.wait();
}

fn hear(m: &Media, track: usize, (from, to): (f64, f64), go: &dyn Fn(f64) -> bool) -> Option<Ear> {
    let (mut c, zero) = reads(&m.path, from, &[]);
    // left all of it, right only the tones that a raised voice has more of
    let af = format!(
        "asetpts=PTS-({zero:.6})/TB,aresample={RATE}:async=1:first_pts=0,aformat=channel_layouts=mono,pan=stereo|c0=c0|c1=c0,\
         highpass=f=80:c=FL,highpass=f=900:c=FR,lowpass=f=3500:c=FR"
    );
    c.args(["-map", &format!("0:a:{track}"), "-af", &af, "-f", "s16le", "pipe:1"]);
    let steps = ((to - from) / MOMENT).ceil() as usize;
    let (mut ear, mut near) = (Ear::default(), VecDeque::from(vec![-60f32; LONG]));
    let db = |sum: f64, n: usize| (10.0 * (sum / n as f64).max(1e-9).log10()) as f32;
    pieces(c, BLOCK * 4, |data| {
        let v: Vec<[f64; 2]> =
            data.as_chunks::<4>().0.iter().map(|b| [0, 2].map(|i| i16::from_le_bytes([b[i], b[i + 1]]) as f64 / 32768.0)).collect();
        let sum = |v: &[[f64; 2]], side: usize| v.iter().map(|x| x[side] * x[side]).sum::<f64>();
        ear.loud.push(db(sum(&v, 0), BLOCK));
        ear.voice.push(db(sum(&v, 1), BLOCK));
        near.extend(v.chunks(DENSE).map(|v| db(sum(v, 1), DENSE).max(-60.0)));
        near.drain(..near.len() - LONG);
        ear.bursts.push(rhythm(near.make_contiguous()));
        ear.loud.len() < steps && go(ear.loud.len() as f64 * MOMENT)
    });
    // what was found in two seconds belongs to their middle
    let late = (LONG / 2 * DENSE / BLOCK).min(ear.bursts.len());
    ear.bursts.drain(..late);
    (!ear.loud.is_empty()).then_some(ear)
}

/// Writes what is heard from second `a` to `b` of a file as a sound file, so that nobody waits until hours of it are decoded.
pub fn sound_part(path: &std::path::Path, track: u8, (a, b): (f64, f64), to: &std::path::Path) -> Result<(), String> {
    let (mut c, zero) = reads(path, a, &[]);
    let af = format!("asetpts=PTS-({zero:.6})/TB,aresample=48000:async=1:first_pts=0,aformat=channel_layouts=stereo");
    c.args(["-map", &format!("0:a:{track}"), "-af", &af, "-t", &format!("{:.3}", b - a), "-c:a", "pcm_f32le"]).arg(to);
    let out = within(c, std::time::Duration::from_secs(120)).map_err(|e| no_start("ffmpeg", e))?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().into()) }
}

/// How much an envelope goes up and down three to eight times a second, always at the same distance: 0 for noise, 1 for a clock.
fn rhythm(v: &[f32]) -> f32 {
    let mean = v.iter().sum::<f32>() / v.len() as f32;
    let v: Vec<f32> = v.iter().map(|x| x - mean).collect();
    let all = v.iter().map(|x| x * x).sum::<f32>();
    if (all / v.len() as f32).sqrt() < 4.0 {
        return 0.0;
    }
    let like = |by: usize| {
        let (a, b) = (&v[by..], &v[..v.len() - by]);
        let both = a.iter().map(|x| x * x).sum::<f32>() * b.iter().map(|x| x * x).sum::<f32>();
        a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>() / both.sqrt().max(1e-6)
    };
    let (mut low, mut best) = (1f32, 0f32);
    for by in 4..=32 {
        let r = like(by);
        low = low.min(r);
        if by >= 12 && r - low > 0.4 {
            best = best.max(r);
        }
    }
    ((best - 0.4) / 0.6).clamp(0.0, 1.0)
}

/// How much each picture differs from the one before it. None when there are too few to tell.
fn watch(m: &Media, (from, to): (f64, f64), go: &dyn Fn(f64) -> bool) -> Option<Vec<f32>> {
    let all = m.w as f64 * m.h as f64 * m.fps * (to - from) < PIXELS;
    let (mut c, zero) = reads(&m.path, from, if all { &[] } else { &["-skip_frame", "nokey"] });
    let ((w, h), pace) = (SMALL, if all { "fps=4," } else { "" });
    // the first four pixels are the time in ms, raw pictures have no other place for it
    let vf = format!(
        "settb=AVTB,setpts=PTS-{:.0},{pace}scale={w}:{h}:flags=area:out_range=pc,format=gray,\
         geq=lum='if(Y,lum(X,Y),if(lt(X,4),mod(floor(max(T,0)*1e3/pow(256,X)),256),lum(X,Y)))'",
        zero * 1e6
    );
    filter(&mut c, &m.path, &vf);
    c.args(["-f", "rawvideo", "pipe:1"]);
    let steps = ((to - from) / MOMENT).ceil() as usize;
    let (mut last, mut count): (Option<Vec<u8>>, _) = (None, 0);
    let mut moves = vec![];
    pieces(c, w * h, |data| {
        let at = u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as f64 / 1000.0;
        let apart = last.as_ref().map_or(0, |l| l[w..].iter().zip(&data[w..]).map(|(a, b)| a.abs_diff(*b) as u32).sum());
        let now = ((at / MOMENT).ceil() as usize).min(steps);
        moves.resize(moves.len().max(now), apart as f32 / 255.0 / (w * (h - 1)) as f32);
        (last, count) = (Some(data.to_vec()), count + 1);
        now < steps && go(at)
    });
    (count > 2 && (all || moves.len() as f64 * MOMENT / (count as f64) < RARE)).then_some(moves)
}

#[cfg(feature = "testing")]
pub mod tests;
