//! Lets an assistant see the video: several moments in one picture, each with its time below it.
use super::report::{at as told, frame, short};
use super::tools::{Kit, read};
use super::{Answer, Call, picture, text};
use crate::media::ffmpeg;
use crate::model::*;
use crate::render::Renderer;
use serde::Deserialize;
use std::io::Write;
use std::process::Stdio;
use std::sync::atomic::Ordering::Relaxed;

/// More pixels than this the models do not look at, and they are paid for.
const SIDE: u32 = 1500;
const MOST: usize = 9;
/// the line with the time
const LOW: u32 = 30;
const GAP: u32 = 6;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Want {
    at: Option<Vec<f64>>,
    from: Option<f64>,
    to: Option<f64>,
    count: Option<usize>,
    media: Option<Id>,
}

/// How many beside each other, and how large each is, so that all of it is as large as it may be.
fn tiles(n: usize, wide: f32) -> (u32, u32, u32) {
    let best = |cols: u32| {
        let rows = (n as u32).div_ceil(cols);
        let w = (SIDE / cols - GAP) as f32;
        let h = (SIDE / rows - GAP - LOW) as f32;
        let w = w.min(h * wide).min(if n == 1 { 1280.0 } else { 960.0 });
        (cols, (w as u32).max(32) / 2 * 2, ((w / wide) as u32).max(32) / 2 * 2)
    };
    (1..=n as u32).map(best).max_by_key(|t| t.1 * t.2).unwrap_or((1, 32, 32))
}

pub fn look(kit: &Kit, c: &Call) -> Answer {
    let (a, now): (Want, _) = (read(&c.args)?, kit.desk.now()?);
    // a file alone is a project with one clip
    let p = match a.media {
        None => (*now.p).clone(),
        Some(id) => {
            let m = now.p.media(id).ok_or(format!("There is no file {id}, `project` lists them"))?;
            if !m.video {
                return Err(format!("File {id} is a sound, there is nothing to see"));
            }
            let mut p = (*now.p).clone();
            p.name_the_open_one();
            let line = p.new_line();
            p.open_line(line);
            p.set_canvas((m.w.max(16), m.h.max(16)));
            let (_, mut clip) = p.clip_from(id, 0).ok_or("This file can not be shown")?;
            clip.muted = true;
            let t = p.of_kind(TrackKind::Video)[0];
            p.tracks[t].clips.push(clip);
            p
        }
    };
    let end = p.duration();
    if end == 0 {
        return Err("The timeline is empty, there is nothing to see. Use `add_media`, then `edit` with add".into());
    }
    let frames: Vec<i64> = match &a.at {
        Some(all) if all.is_empty() || all.len() > MOST => return Err(format!("at takes 1 to {MOST} times")),
        Some(all) => all.iter().map(|s| frame(&p, *s)).collect(),
        None => {
            let (from, to) = (a.from.map_or(0, |s| frame(&p, s)), a.to.map_or(end, |s| frame(&p, s)).min(end));
            let n = a.count.unwrap_or(6).clamp(1, MOST) as i64;
            // the middle of equal parts
            (0..n).map(|i| from + (to - from).max(1) * (2 * i + 1) / (2 * n)).collect()
        }
    };
    if let Some(f) = frames.iter().find(|f| **f >= end) {
        return Err(format!("{} s is behind the end, which is at {} s", told(&p, *f), told(&p, end)));
    }
    let wide = p.w as f32 / p.h as f32;
    let (cols, w, h) = tiles(frames.len(), wide);
    let rows = (frames.len() as u32).div_ceil(cols);
    let (all_w, all_h) = (cols * (w + GAP) - GAP, rows * (h + LOW + GAP) - GAP);
    let mut all = [24u8, 24, 24, 255].repeat((all_w * all_h) as usize);
    let mut put = |rgba: &[u8], size: (u32, u32), at: (u32, u32)| {
        for (y, line) in rgba.chunks_exact(size.0 as usize * 4).enumerate() {
            let i = ((at.1 as usize + y) * all_w as usize + at.0 as usize) * 4;
            all[i..i + line.len()].copy_from_slice(line);
        }
    };
    // what others drew with it stays out of the way while this one waits for files
    let mut r = kit.renderer.lock().unwrap();
    let r = r.get_or_insert_with(|| {
        let mut r = Renderer::new(kit.gpu.clone());
        r.sound = kit.bank.clone();
        r
    });
    for (i, f) in frames.iter().enumerate() {
        if c.stop.load(Relaxed) {
            return Err("This was cancelled".into());
        }
        let (x, y) = ((i as u32 % cols) * (w + GAP), (i as u32 / cols) * (h + LOW + GAP));
        r.draw(&p, *f, (w, h), true);
        put(&r.grab(false).read(&r.gpu)?, (w, h), (x, y));
        let time = TextStyle { text: format!("{} s", told(&p, *f)), size: 20.0, ..Default::default() };
        // as large as its letters are
        let t = r.text_picture(&time, w, 1080);
        if t.w <= w && t.h <= LOW {
            let over = |p: &[u8]| {
                [0, 1, 2, 3].map(|i| if i == 3 { 255 } else { ((p[i] as u32 * p[3] as u32 + 24 * (255 - p[3] as u32)) / 255) as u8 })
            };
            let over: Vec<u8> = t.data.chunks_exact(4).flat_map(over).collect();
            put(&over, (t.w, t.h), (x + (w - t.w) / 2, y + h + (LOW - t.h) / 2));
        }
    }
    r.pool.close_unused(std::time::Duration::ZERO);
    let times: Vec<String> = frames.iter().map(|f| told(&p, *f)).collect();
    let of = a.media.map_or(format!("state {}", now.state), |id| format!("file {id}, {} s long", short(p.fps.secs(end))));
    Ok(vec![text(format!("{of}, at {} s", times.join(", "))), picture(&jpeg(&all, (all_w, all_h))?, "image/jpeg")])
}

fn jpeg(rgba: &[u8], (w, h): (u32, u32)) -> Result<Vec<u8>, String> {
    let mut c = ffmpeg();
    c.args(["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-i", "pipe:0", "-frames:v", "1"]);
    c.args(["-q:v", "4", "-f", "mjpeg", "pipe:1"]).stdin(Stdio::piped()).stdout(Stdio::piped());
    let bad = |e: std::io::Error| e.to_string();
    let mut child = c.spawn().map_err(bad)?;
    let sent = child.stdin.take().map_or(Ok(()), |mut i| i.write_all(rgba));
    let out = child.wait_with_output().map_err(bad)?.stdout;
    sent.map_err(bad)?;
    if out.is_empty() { Err("The picture could not be made".into()) } else { Ok(out) }
}

#[test]
fn moments_fill_the_picture() {
    for n in 1..=MOST {
        for wide in [16.0 / 9.0, 9.0 / 16.0, 1.0, 21.0 / 9.0] {
            let (cols, w, h) = tiles(n, wide);
            let rows = (n as u32).div_ceil(cols);
            assert!(cols * (w + GAP) <= SIDE && rows * (h + LOW + GAP) <= SIDE, "{n} {wide}");
            assert!((w as f32 / h as f32 / wide - 1.0).abs() < 0.03 && w.min(h) >= 250, "{n} {wide}: {w}x{h}");
        }
    }
}
