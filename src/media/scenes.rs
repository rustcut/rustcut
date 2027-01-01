//! Where a finished video changes from one shot to the next.
use crate::media::steady::jump;
use crate::media::*;
use crate::model::*;
use std::collections::VecDeque;
use std::io::{BufReader, Read};
use std::process::Stdio;
use std::rc::Rc;

/// no shot is shorter, in seconds
const SHORTEST: f64 = 0.25;
/// seconds around a change that have to agree that it is one: a flash is over by then
const AROUND: f64 = 0.3;
/// pixels along the longer side of the pictures that are compared
const SIDE: u32 = 64;
/// pixels along each side of the pieces that are looked for in the picture before
const PIECE: usize = 8;
/// Less than this of the picture is new: no change of shot, whatever is around it.
const LEAST: f32 = 0.42;

/// The seconds of the file where a new shot begins, of its part `from..to`. `go` gets the second it has come to and says whether to
/// go on, what comes back after a no is worth nothing. Reads all of that part, not for the ui thread.
pub fn scene_changes(m: &Media, (from, to): (f64, f64), mut go: impl FnMut(f64) -> bool) -> Result<Vec<f64>, String> {
    let from = from.max(0.0);
    let side = |a: u32, b: u32| ((SIDE * a) as f32 / a.max(b).max(1) as f32 / 8.0).round().max(2.0) as u32 * 8;
    let s = Spec {
        path: m.path.clone(),
        src_in: from,
        speed: 1.0,
        fps: Fps::nearest(m.fps),
        reverse: None,
        hold: false,
        still: false,
        w: side(m.w, m.h),
        h: side(m.h, m.w),
        alpha: false,
        hdr: m.hdr,
        matrix: m.matrix.clone(),
        vcodec: m.vcodec.clone(),
        treat: m.treat,
        dur: m.dur,
    };
    // graphics cards refuse some files halfway, then the processor starts over
    for hwaccel in [true, false] {
        if hwaccel && hardware::usable(&s, true) != Some(true) {
            continue;
        }
        let mut all = Shots::new(s.w as usize, s.h as usize);
        let mut stopped = false;
        let good = read(&s, hwaccel, |t, data| {
            all.add(t, data);
            stopped = !go(t);
            !stopped && t < to
        });
        // an error in the file does not take away what came before it
        if stopped || good || !hwaccel && all.last.is_some() {
            return Ok(all.found(from, to));
        }
    }
    Err(tf!("{} could not be read", m.name))
}

/// Every picture from `src_in` on, small, with its second in the file, until `each` has enough. False when ffmpeg was not happy.
fn read(s: &Spec, hwaccel: bool, mut each: impl FnMut(f64, &[u8]) -> bool) -> bool {
    // the first four pixels are the time in units of 10 µs, raw pictures have no other place for it
    const OUT: &str = ":out_range=pc,format=yuv444p,\
        geq=lum='if(Y,lum(X,Y),mod(floor(max(T,0)*1e5/pow(256,X)),256))':cb='cb(X,Y)':cr='cr(X,Y)'";
    let mut c = s.paced(ffmpeg(), 0, hwaccel, "", Some("bt709"), OUT);
    c.args(["-f", "rawvideo", "pipe:1"]);
    let Ok(mut child) = gentle(c).stdout(Stdio::piped()).spawn() else { return false };
    let mut pipe = BufReader::with_capacity(1 << 20, child.stdout.take().unwrap());
    let mut data = vec![0u8; (s.w * s.h * 3) as usize];
    let mut some = false;
    while pipe.read_exact(&mut data).is_ok() {
        some = true;
        let time = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
        if !each(s.src_in + time as f64 / 1e5 + 0.001, &data) {
            let _ = child.kill();
            let _ = child.wait();
            return true;
        }
    }
    child.wait().is_ok_and(|s| s.success()) && some
}

/// a small picture, all of them equally bright
struct Look {
    raw: Vec<u8>,
    light: Vec<i16>,
    /// half as large, to see where all of it went
    half: Vec<f32>,
}

/// it looks like a new shot, what comes after it can still say no
struct Maybe {
    at: f64,
    new: f32,
    before: Rc<Look>,
}

pub(super) struct Shots {
    w: usize,
    h: usize,
    last: Option<Rc<Look>>,
    recent: VecDeque<(f64, Rc<Look>)>,
    /// how much of each picture is new
    new: Vec<(f64, f32)>,
    maybe: Vec<Maybe>,
}

impl Shots {
    pub(super) fn new(w: usize, h: usize) -> Shots {
        Shots { w, h, last: None, recent: VecDeque::new(), new: vec![], maybe: vec![] }
    }

    fn look(&self, data: &[u8]) -> Look {
        let (w, h) = (self.w, self.h);
        let mut raw = data.to_vec();
        raw.copy_within(w..2 * w, 0); // over the time
        let mean = raw[..w * h].iter().map(|v| *v as f32).sum::<f32>() / (w * h) as f32;
        let gain = 110.0 / mean.max(25.0);
        let light: Vec<i16> = raw[..w * h].iter().map(|v| (*v as f32 * gain) as i16).collect();
        let half = |i: usize| {
            let at = i / (w / 2) * 2 * w + i % (w / 2) * 2;
            (light[at] + light[at + 1] + light[at + w] + light[at + w + 1]) as f32 / 4.0
        };
        Look { half: (0..w * h / 4).map(half).collect(), raw, light }
    }

    pub(super) fn add(&mut self, at: f64, data: &[u8]) {
        let now = Rc::new(self.look(data));
        let Some(last) = self.last.clone() else {
            self.recent.push_back((at, now.clone()));
            self.last = Some(now);
            return;
        };
        let apart: u32 = now.raw.iter().zip(&last.raw).map(|(a, b)| a.abs_diff(*b) as u32).sum();
        if apart * 8 < now.raw.len() as u32 {
            self.new.push((at, 0.0)); // the same picture again
            return;
        }
        let new = self.new_in(&last, &now);
        self.new.push((at, new));
        // whatever came since then was the flash, also while it got darker
        if let Some(i) = self.maybe.iter().position(|m| at - m.at <= AROUND && self.back(m.new, &m.before, &now)) {
            self.maybe.truncate(i);
        }
        // the first one left is what was up when that time began, however long before it came
        while self.recent.get(1).is_some_and(|(t, _)| at - t > AROUND) {
            self.recent.pop_front();
        }
        if new > LEAST && !self.recent.iter().any(|(_, before)| self.back(new, before, &now)) {
            self.maybe.push(Maybe { at, new, before: last });
        }
        self.recent.push_back((at, now.clone()));
        self.last = Some(now);
    }

    /// after something else for a moment it is the same shot again
    fn back(&self, new: f32, before: &Look, now: &Look) -> bool {
        self.new_in(before, now) < new * 0.65
    }

    /// How much of `b` is not in `a`, from 0 to about 1. Every piece may have come from somewhere near the place where all of the
    /// picture went, or from near its own, so what only moves is not new.
    fn new_in(&self, a: &Look, b: &Look) -> f32 {
        const REACH: i32 = 3;
        let (w, h) = (self.w, self.h);
        let all = w * h;
        let (dx, dy) = jump(&a.half, &b.half, w / 2, h / 2);
        let still = dx.abs().max(dy.abs()) * 2 <= 1;
        let (mut new, mut most) = (0.0, 0.0);
        for y in (0..h).step_by(PIECE) {
            for x in (0..w).step_by(PIECE) {
                let (mut off, mut px, mut py) = (i32::MAX, 0, 0);
                for (cx, cy) in [(0, 0), (-dx * 2, -dy * 2)].into_iter().skip(still as usize) {
                    for ay in (y as i32 + cy - REACH).max(0)..=(y as i32 + cy + REACH).min((h - PIECE) as i32) {
                        for ax in (x as i32 + cx - REACH).max(0)..=(x as i32 + cx + REACH).min((w - PIECE) as i32) {
                            let sum = (0..PIECE)
                                .map(|r| {
                                    let (p, q) = ((ay as usize + r) * w + ax as usize, (y + r) * w + x);
                                    let rows = a.light[p..p + PIECE].iter().zip(&b.light[q..q + PIECE]);
                                    rows.map(|(a, b)| (a - b).abs() as i32).sum::<i32>()
                                })
                                .sum();
                            if sum < off {
                                (off, px, py) = (sum, ax as usize, ay as usize);
                            }
                        }
                    }
                }
                let n = (PIECE * PIECE) as f32;
                let rich = |l: &Look, x: usize, y: usize| {
                    let piece = || (0..PIECE).flat_map(move |r| &l.light[(y + r) * w + x..][..PIECE]).map(|v| *v as f32);
                    let mean = piece().sum::<f32>() / n;
                    piece().map(|v| (v - mean).abs()).sum::<f32>() / n
                };
                let tint = |l: &Look, plane: usize, x: usize, y: usize| {
                    let rows = (0..PIECE).flat_map(|r| &l.raw[plane * all + (y + r) * w + x..][..PIECE]);
                    rows.map(|v| *v as f32).sum::<f32>() / n
                };
                let tinted: f32 = [1, 2].map(|c| (tint(a, c, px, py) - tint(b, c, x, y)).abs()).iter().sum();
                // noise in something flat is not new
                let limit = (rich(a, px, py) + rich(b, x, y)) / 2.0 + 5.0;
                new += (off as f32 / n + tinted).min(limit);
                most += limit;
            }
        }
        new / f32::max(most, 1.0)
    }

    /// A change of shot has to stand out from what goes on around it: in a wild shot every picture is half new.
    pub(super) fn found(mut self, from: f64, to: f64) -> Vec<f64> {
        self.maybe.retain(|m| m.at - from > SHORTEST - 0.002 && to - m.at > SHORTEST - 0.002);
        self.maybe.retain(|m| {
            let at = |t: f64| self.new.partition_point(|n| n.0 < t);
            let near = self.new[at(m.at - AROUND)..at(m.at + AROUND)].iter();
            let mut near: Vec<f32> = near.filter(|n| n.0 != m.at).map(|n| n.1).collect();
            near.sort_by(f32::total_cmp);
            let usual = near.get(near.len() * 2 / 3).map_or(0.0, |n| *n);
            m.new > usual + (1.0 - usual) * LEAST
        });
        self.maybe.sort_by(|a, b| b.new.total_cmp(&a.new));
        let mut out: Vec<f64> = vec![];
        for m in &self.maybe {
            if out.iter().all(|t| (t - m.at).abs() > SHORTEST - 0.002) {
                out.push(m.at);
            }
        }
        out.sort_by(f64::total_cmp);
        out
    }
}

#[cfg(test)]
mod tests;
