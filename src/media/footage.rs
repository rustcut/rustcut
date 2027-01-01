//! Looks through raw footage for a rough cut (model/rough.rs): ten times a second how bright and how sharp it is, how the camera
//! goes and what moves by itself, and where a new shot begins. It is read as a stream, an hour of it stays as 5 MB of numbers.
use super::scenes::Shots;
use super::steady::{Sizes, moved};
use crate::lock::{Mutex, caught};
use crate::media::*;
use crate::model::*;
use std::io::{BufReader, Read};
use std::process::Stdio;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};

/// pixels along the longer side of the picture in which changes of shot are looked for. Movement is measured at twice that,
/// sharpness at `FINE` times
const SIDE: u32 = 64;
const FINE: usize = 8;
/// So many pixels are decoded at most, a few minutes on a usual computer. Of more footage than that only parts are looked at.
const PIXELS: f64 = 1.2e11;
/// seconds of each of these parts
const PART: f64 = 8.0;
/// More than this share is no quicker than all of it: every part is decoded from the key frame before it, which can be 10 s away.
const WHOLE: f64 = 0.4;
/// smaller pictures are blown up, and that looks like blur
const SMALLEST: u32 = 400;

/// What is known of each file, None for one that can not be read.
pub type Survey = Vec<Option<Footage>>;

/// Looks through these files, several at a time. `go` gets how much is done, 0 to 1, from several threads, and says whether to go
/// on; after a no the answer is worth nothing. Takes minutes for hours of footage.
pub fn survey(files: &[Media], go: &(dyn Fn(f32) -> bool + Sync)) -> Survey {
    survey_within(files, PIXELS, go)
}

fn survey_within(files: &[Media], pixels: f64, go: &(dyn Fn(f32) -> bool + Sync)) -> Survey {
    let cost = |m: &Media| if m.still { 3e7 } else { m.w as f64 * m.h as f64 * m.fps.clamp(1.0, 240.0) * m.dur.min(MOST_SECONDS) };
    let all: f64 = files.iter().map(cost).sum::<f64>().max(1.0);
    let share = (pixels / all).min(1.0);
    let parts: Vec<Vec<(f64, f64)>> = files.iter().map(|m| parts(m, share)).collect();
    let jobs: Vec<(usize, (f64, f64))> = parts.iter().enumerate().flat_map(|(i, p)| p.iter().map(move |p| (i, *p))).collect();
    // each counts by the work it is, in millionths of all
    let weight =
        |(i, p): &(usize, (f64, f64))| if files[*i].still { 3e7 } else { cost(&files[*i]) * (p.1 - p.0) / files[*i].dur.max(0.01) };
    let sum: f64 = jobs.iter().map(weight).sum::<f64>().max(1.0);
    let done: Vec<AtomicU32> = jobs.iter().map(|_| AtomicU32::new(0)).collect();
    let (next, found) = (AtomicUsize::new(0), Mutex::new(vec![]));
    let goes = |job: usize, x: f64| {
        done[job].store((x.clamp(0.0, 1.0) * weight(&jobs[job]) / sum * 1e6) as u32, Relaxed);
        go((done.iter().map(|d| d.load(Relaxed) as u64).sum::<u64>() as f32 / 1e6).min(1.0))
    };
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    let workers = if crate::light::now().memory { 1 } else { (cores / 4).clamp(1, 4) };
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loop {
                    let job = next.fetch_add(1, Relaxed);
                    let Some(&(i, part)) = jobs.get(job) else { break };
                    let seen = caught(|| look(&files[i], part, &|x| goes(job, x as f64))).flatten();
                    found.lock().unwrap().extend(seen.map(|s| (job, i, s)));
                    if !goes(job, 1.0) {
                        next.store(jobs.len(), Relaxed);
                    }
                }
            });
        }
    });
    let mut found = std::mem::take(&mut *found.lock().unwrap());
    found.sort_by_key(|f| f.0);
    let mut out: Survey = files.iter().map(|_| None).collect();
    for (_, i, s) in found {
        out[i].get_or_insert_with(Footage::default).parts.push(s);
    }
    out
}

/// The seconds of a file that are looked at when there is time for this share of it: all of it, or parts all over it.
fn parts(m: &Media, share: f64) -> Vec<(f64, f64)> {
    let dur = m.dur.min(MOST_SECONDS);
    if m.still || share >= WHOLE || dur <= 2.0 * PART {
        return vec![(0.0, dur)];
    }
    let n = (dur * share / PART).round().clamp(1.0, (dur / PART).floor());
    (0..n as usize).map(|i| (i as f64 + 0.5) * dur / n - PART / 2.0).map(|a| (a, a + PART)).collect()
}

/// means of blocks of `k` by `k` pixels
fn smaller(v: &[u8], w: usize, k: usize) -> Vec<u8> {
    let (sw, sh) = (w / k, v.len() / w / k);
    let mut sums = vec![0u32; sw * sh];
    for (y, row) in v.chunks_exact(w).take(sh * k).enumerate() {
        let to = &mut sums[y / k * sw..][..sw];
        for (s, px) in to.iter_mut().zip(row.chunks_exact(k)) {
            *s += px.iter().map(|v| *v as u32).sum::<u32>();
        }
    }
    sums.into_iter().map(|s| (s / (k * k) as u32) as u8).collect()
}

/// How much every pixel differs from those beside it, as a mean for each tile of `k` by `k`.
fn edges(v: &[u8], w: usize, k: usize) -> Vec<f32> {
    let h = v.len() / w;
    let mut sums = vec![0u32; (w / k) * (h / k)];
    for y in 1..h - 1 {
        let at = |x: usize, y: usize| v[y * w + x] as i32;
        for x in 1..w - 1 {
            sums[y / k * (w / k) + x / k] += (4 * at(x, y) - at(x - 1, y) - at(x + 1, y) - at(x, y - 1) - at(x, y + 1)).unsigned_abs();
        }
    }
    sums.into_iter().map(|s| s as f32 / (4 * k * k) as f32).collect()
}

/// How sharp the sharpest parts of a picture are: what it has of fine lines for every coarse one, about 1 when it is sharp and less
/// the more it is blurred. A face in front of a blurred background is sharp. None when there is nothing in it to tell by.
fn sharpness(fine: &[u8], coarse: &[u8], w: usize) -> Option<f32> {
    let k = FINE / 2;
    let (a, b) = (edges(fine, w, 8 * k), edges(coarse, w / k, 8));
    let mut all: Vec<f32> = a.iter().zip(&b).filter(|(_, b)| **b > 2.5).map(|(a, b)| a / b).collect();
    if all.len() < 4 {
        return None;
    }
    let n = (all.len() * 9 / 10).min(all.len() - 1);
    Some(*all.select_nth_unstable_by(n, f32::total_cmp).1)
}

fn look(m: &Media, (from, to): (f64, f64), go: &dyn Fn(f32) -> bool) -> Option<Stretch> {
    let side = |a: u32, b: u32| ((SIDE * a) as f32 / a.max(b).max(1) as f32 / 8.0).round().max(2.0) as usize * 8;
    let (sw, sh) = (side(m.w, m.h), side(m.h, m.w));
    let (w, h) = (sw * FINE, sh * FINE);
    let rate = Fps::nearest(m.fps);
    let fps = Fps { den: rate.den * (rate.f64() * GLANCE).round().max(1.0) as u32, ..rate };
    let step = fps.secs(1);
    let count = if m.still { 1 } else { ((to - from) / step - 1e-6).ceil().max(1.0) as usize };
    let spec = Spec {
        path: m.path.clone(),
        src_in: from,
        speed: 1.0,
        fps,
        reverse: None,
        hold: false,
        still: m.still,
        w: w as u32,
        h: h as u32,
        alpha: false,
        hdr: m.hdr,
        matrix: m.matrix.clone(),
        vcodec: m.vcodec.clone(),
        treat: m.treat,
        dur: m.dur,
    };
    let mut c = ffmpeg();
    if crate::light::now().memory {
        c.args(["-threads", "2"]);
    }
    let mut c = spec.filtered(c, 0, false, Some("bt709"), ":out_range=pc,format=yuv420p");
    c.args(["-frames:v", &count.to_string(), "-f", "rawvideo", "pipe:1"]);
    let mut child = gentle(c).stdout(Stdio::piped()).spawn().ok()?;
    let mut pipe = BufReader::with_capacity(1 << 20, child.stdout.take()?);
    let mut data = vec![0u8; w * h * 3 / 2];
    let (mut shots, mut before) = (Shots::new(sw, sh), None::<(Sizes, Vec<u8>)>);
    let mut glances: Vec<Glance> = vec![];
    let same = (GLANCE / step) as f32;
    while glances.len() < count && pipe.read_exact(&mut data).is_ok() {
        let (light, colour) = data.split_at(w * h);
        let (cb, cr) = colour.split_at(w * h / 4);
        let mid = smaller(light, w, FINE / 2);
        let small = smaller(&mid, sw * 2, 2);
        let (cb, cr) = (smaller(cb, w / 2, FINE / 2), smaller(cr, w / 2, FINE / 2));
        let mean = small.iter().map(|v| *v as f32).sum::<f32>() / small.len() as f32;
        let spread = (small.iter().map(|v| (*v as f32 - mean).powi(2)).sum::<f32>() / small.len() as f32).sqrt();
        let views = Sizes::new(&mid, sw * 2, sh * 2, mean);
        let went = before.as_ref().map(|b| went((&b.0, &b.1), (&views, &mid), sw * 2));
        let (way, left) = went.unwrap_or((Some([0.0; 2]), 0.0));
        let at = before.as_ref().map_or([[16; 16]; 2], |b| busy(&b.1, &mid, sw * 2, way.unwrap_or_default()));
        glances.push(Glance {
            light: mean / 255.0,
            spread: spread / 255.0,
            sharp: sharpness(light, &mid, w).filter(|_| m.w.max(m.h) >= SMALLEST),
            camera: way.map(|w| w.map(|v| v * same)),
            moves: left / 255.0 * same,
            at,
            sign: sign(&small, &cb, &cr, sw),
        });
        shots.add(from + (glances.len() - 1) as f64 * step, &[&small[..], &cb, &cr].concat());
        before = Some((views, mid));
        if glances.len().is_multiple_of(10) && !go(glances.len() as f32 / count as f32) {
            break;
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    let cuts = shots.found(from, to);
    (!glances.is_empty()).then_some(Stretch {
        from,
        to: if m.still { to } else { to.min(from + glances.len() as f64 * step) },
        step,
        glances,
        cuts,
    })
}

/// How the camera went from one picture to the next, None for a jump that nobody can follow, and what moved besides in steps of 255.
fn went((a, before): (&Sizes, &[u8]), (b, now): (&Sizes, &[u8]), w: usize) -> (Option<[f32; 2]>, f32) {
    // Somebody large who walks through can look like a camera that moves. Where most edges are where they were it stands still
    let (mut edges, mut same, mut sum) = (0u32, 0u32, 0u32);
    for (i, v) in now.iter().enumerate().skip(w).take(now.len() - w) {
        let apart = v.abs_diff(before[i]) as u32;
        sum += apart;
        if v.abs_diff(now[i - 1]).max(v.abs_diff(now[i - w])) > 6 {
            (edges, same) = (edges + 1, same + (apart < 5) as u32);
        }
    }
    if same * 2 > edges {
        return (Some([0.0; 2]), sum as f32 / now.len() as f32);
    }
    moved(a, b).map_or((None, 60.0), |(m, left)| (Some([m[0], m[1]]), left))
}

/// Where in the picture something moves that does not go with the camera. Mostly in the middle when nothing does.
fn busy(a: &[u8], b: &[u8], w: usize, way: [f32; 2]) -> Busy {
    let h = b.len() / w;
    let by = way.map(|v| (v * h as f32).round() as i32);
    // noise is everywhere
    let calm = (w * h) as f32 * 0.05;
    let mut all = [[0f32; 16]; 2].map(|side| std::array::from_fn::<f32, 16, _>(|i| side[i] + calm * (8.0 - (i as f32 - 7.5).abs()) / 64.0));
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let (ax, ay) = (x - by[0], y - by[1]);
            if (0..w as i32).contains(&ax) && (0..h as i32).contains(&ay) {
                let apart = a[ay as usize * w + ax as usize].abs_diff(b[y as usize * w + x as usize]) as f32;
                let k = (apart - 14.0).max(0.0);
                all[0][x as usize * 16 / w] += k;
                all[1][y as usize * 16 / h] += k;
            }
        }
    }
    all.map(|side| {
        let sum = side.iter().sum::<f32>();
        side.map(|v| (v / sum * 255.0) as u8)
    })
}

/// A tiny picture to tell whether two shots look alike: 8 by 8 of its brightness and 4 by 4 of both colours.
fn sign(light: &[u8], cb: &[u8], cr: &[u8], w: usize) -> Sign {
    let mut out = [0u8; 96];
    for (plane, k, from) in [(light, 8usize, 0usize), (cb, 4, 64), (cr, 4, 80)] {
        let h = plane.len() / w;
        for (i, v) in out[from..from + k * k].iter_mut().enumerate() {
            let (x, y) = (i % k, i / k);
            let rows = (y * h / k..(y + 1) * h / k).flat_map(|r| &plane[r * w + x * w / k..r * w + (x + 1) * w / k]);
            let (sum, n) = rows.fold((0u32, 0u32), |a, v| (a.0 + *v as u32, a.1 + 1));
            *v = (sum / n.max(1)) as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests;
