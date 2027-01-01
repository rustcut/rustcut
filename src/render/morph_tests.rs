//! The morph cut, mostly on somebody who is drawn, so every picture between two others is known.
use super::tests::{drawn, error, far};
use super::work_tests::used;
use super::*;
use crate::export::tests::put;
use crate::media::Frame;
use crate::media::tests::{clear, dir, make};
use crate::model::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// how somebody sits there: where the head is and how it is turned, in canvas heights, and how far the mouth is open
#[derive(Clone, Copy)]
struct Pose {
    x: f32,
    y: f32,
    turn: f32,
    mouth: f32,
}
impl Pose {
    fn at(t: f32) -> Pose {
        let s = |v: f32| (v * std::f32::consts::TAU).sin();
        Pose { x: 0.11 * s(t / 4.0), y: 0.03 * s(t / 2.7 + 0.1), turn: 0.16 * s(t / 5.0 + 0.2), mouth: 0.5 + 0.5 * s(t * 2.3) }
    }
    fn to(self, o: Pose, k: f32) -> Pose {
        let m = |a: f32, b: f32| a + (b - a) * k;
        Pose { x: m(self.x, o.x), y: m(self.y, o.y), turn: m(self.turn, o.turn), mouth: m(self.mouth, o.mouth) }
    }
}

const SIZE: (u32, u32) = (640, 360);

fn rough(x: f32, y: f32) -> f32 {
    let cell = |x: f32, y: f32| {
        let n = (x as i64 as u32).wrapping_mul(0x9E37_79B1) ^ (y as i64 as u32).wrapping_mul(0x85EB_CA77);
        let n = (n ^ (n >> 15)).wrapping_mul(0x2C1B_3C6D);
        ((n ^ (n >> 13)) & 0xffff) as f32 / 65535.0
    };
    let (i, j, u, v) = (x.floor(), y.floor(), x - x.floor(), y - y.floor());
    let (u, v) = (u * u * (3.0 - 2.0 * u), v * v * (3.0 - 2.0 * v));
    let row = |j: f32| cell(i, j) * (1.0 - u) + cell(i + 1.0, j) * u;
    row(j) * (1.0 - v) + row(j + 1.0) * v
}

/// somebody in front of a shelf
fn person(p: Pose) -> Arc<Frame> {
    let soft = |d: f32| (0.5 - d * 180.0).clamp(0.0, 1.0);
    let mix = |a: [f32; 3], b: [f32; 3], k: f32| std::array::from_fn::<f32, 3, _>(|i| a[i] + (b[i] - a[i]) * k);
    drawn(SIZE.0, SIZE.1, |px, py| {
        let (x, y) = ((px + 0.5) / SIZE.1 as f32 - 0.889, (py + 0.5) / SIZE.1 as f32 - 0.5);
        let round = |x: f32, y: f32, a: f32, b: f32| ((x / a).powi(2) + (y / b).powi(2)).sqrt() * a.min(b) - a.min(b);
        // books on a shelf
        let board = (y + 0.5) / 0.24;
        let book = (x * 26.0 + board.floor() * 7.3).floor();
        let tone = rough(book * 3.7 + 11.0, board.floor() * 5.1);
        let mut c = mix([0.25, 0.2, 0.3], [0.62, 0.5, 0.36], tone);
        c = mix(c, [0.16, 0.11, 0.08], (board.fract() > 0.88) as u8 as f32);
        c = c.map(|v| v * (0.9 + 0.2 * rough(px * 0.35, py * 0.35)));
        // the shoulders go along a little
        let (sx, sy) = (x - p.x * 0.45, y - p.y * 0.3);
        let cloth = 0.8 + 0.25 * rough(sx * 90.0 + 50.0, sy * 30.0 + 50.0);
        c = mix(c, [0.2 * cloth, 0.32 * cloth, 0.5 * cloth], soft(round(sx, sy - 0.62, 0.46, 0.42)));
        c = mix(c, [0.66, 0.47, 0.38], soft(round(sx - p.x * 0.3, sy - 0.2, 0.085, 0.16)));
        let (hx, hy) = (x - p.x, y - p.y + 0.06);
        let (sin, cos) = p.turn.sin_cos();
        let (hx, hy) = (hx * cos + hy * sin, hy * cos - hx * sin);
        let hair = 0.7 + 0.6 * rough(hx * 120.0 + 90.0, hy * 40.0 + 90.0);
        c = mix(c, [0.24 * hair, 0.15 * hair, 0.09 * hair], soft(round(hx, hy + 0.035, 0.155, 0.195)));
        let light = 0.95 - 1.1 * hx - 0.3 * hy + 0.07 * rough(hx * 60.0 + 30.0, hy * 60.0 + 30.0);
        c = mix(c, [0.84 * light, 0.62 * light, 0.5 * light], soft(round(hx, hy - 0.02, 0.125, 0.165)));
        for side in [-1.0, 1.0] {
            let (ex, ey) = (hx - side * 0.052, hy + 0.01);
            c = mix(c, [0.93, 0.93, 0.92], soft(round(ex, ey, 0.024, 0.012)));
            c = mix(c, [0.12, 0.16, 0.22], soft(round(ex, ey, 0.01, 0.011)));
            c = mix(c, [0.2, 0.12, 0.08], soft(round(ex, ey + 0.034, 0.03, 0.006)));
        }
        c = mix(c, [0.62, 0.42, 0.33], soft(round(hx - 0.006, hy - 0.045, 0.008, 0.028)));
        c = mix(c, [0.62, 0.25, 0.24], soft(round(hx, hy - 0.1, 0.045, 0.012 + 0.022 * p.mouth)));
        mix(c, [0.16, 0.05, 0.06], soft(round(hx, hy - 0.1, 0.034, 0.002 + 0.02 * p.mouth)))
    })
}

fn at(frame: i64) -> Pose {
    Pose::at(frame as f32 / 30.0)
}

fn film(d: &Path, frames: i64) -> PathBuf {
    let (raw, out) = (d.join("film.rgba"), d.join("film.mp4"));
    std::fs::write(&raw, (0..frames).flat_map(|n| person(at(n)).data.clone()).collect::<Vec<u8>>()).unwrap();
    let size = format!("{}x{}", SIZE.0, SIZE.1);
    let from = ["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &size, "-r", "30", "-i", raw.to_str().unwrap()];
    let to = ["-vf", "scale=out_color_matrix=bt709:out_range=tv", "-colorspace", "bt709", "-color_range", "tv"];
    make(&[&from[..], &to, &["-c:v", "libx264", "-crf", "8", "-pix_fmt", "yuv420p"]].concat(), &out);
    std::fs::remove_file(raw).unwrap();
    out
}

/// A cut in the middle of a second, `gone` frames are left out. The morph cut is 12 long.
fn cut(f: &Path, from: i64, gone: i64) -> (Project, Id) {
    let mut p = Project { w: SIZE.0, h: SIZE.1, magnetic: false, fps: Fps { num: 30, den: 1 }, ..Default::default() };
    put(&mut p, 0, f, 0, 15, from);
    let b = put(&mut p, 0, f, 15, 15, from + 15 + gone);
    p.clip_mut(b).unwrap().trans = Some(Trans::new(MORPH, 12));
    (p, b)
}

fn shot(r: &mut Renderer, p: &Project, f: i64, size: (u32, u32)) -> Vec<u8> {
    assert!(r.draw(p, f, size, true));
    r.grab(false).read(&r.gpu.clone()).unwrap()
}

/// how much edge there is where `here` says: a dissolve between two places has each edge twice and half as strong
fn edges(px: &[u8], here: &[bool]) -> f64 {
    let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
    let at = |i: usize| px[i * 4 + 1] as f64;
    let some = (0..w * (h - 1) - 1).filter(|i| here[*i] && i % w != w - 1);
    some.map(|i| (at(i + 1) - at(i)).powi(2) + (at(i + w) - at(i)).powi(2)).sum()
}

#[test]
fn a_morph_cut_is_close_to_what_lies_between() {
    let gpu = Gpu::headless().unwrap();
    let d = dir("morph");
    let f = film(&d, 62);
    let mut r = Renderer::new(gpu.clone());
    for (from, gone) in [(10, 20), (2, 30)] {
        let (mut p, b) = cut(&f, from, gone);
        for k in [2, 5, 9] {
            let t = 9 + k;
            let (old, new) = (at(from + t), at(from + t + gone));
            let truth = person(old.to(new, (k as f32 + 0.5) / 12.0)).data.clone();
            // only where something is in another place
            let sides = [old, new].map(|p| person(p).data.clone());
            let here: Vec<bool> = sides[0].chunks(4).zip(sides[1].chunks(4)).map(|(a, b)| error(a, b) > 12.0).collect();
            let only = |px: &[u8]| px.chunks(4).zip(&here).filter(|x| *x.1).flat_map(|x| x.0.to_vec()).collect::<Vec<u8>>();
            let mut off = |key: &str| {
                p.clip_mut(b).unwrap().trans = Some(Trans::new(key, 12));
                let px = shot(&mut r, &p, t, SIZE);
                (error(&only(&px), &only(&truth)), edges(&px, &here) / edges(&truth, &here))
            };
            let (plain, morph) = (off("to_dissolve"), off(MORPH));
            println!(
                "{gone} frames gone, {k} of 12: off by {:.1}, {:.1} dissolving, edges {:.2} and {:.2}",
                morph.0, plain.0, morph.1, plain.1
            );
            assert!(morph.0 < 0.35 * plain.0, "off by {}, a dissolve is by {}", morph.0, plain.0);
            assert!(morph.1 > 0.7 && plain.1 < 0.85, "twice there: {} of the edges, {} in a dissolve", morph.1, plain.1);
        }
        assert!(r.morph_fit(&p, b).unwrap() > ALIKE + 0.15);
    }
    clear(&d);
}

#[test]
fn what_has_nothing_in_common_only_dissolves() {
    let gpu = Gpu::headless().unwrap();
    let d = dir("apart");
    let (f, other) = (film(&d, 40), d.join("other.png"));
    make(&["-f", "lavfi", "-i", "mandelbrot=s=640x360:start_scale=0.01", "-frames:v", "1", "-pix_fmt", "rgb24"], &other);
    let mut r = Renderer::new(gpu.clone());
    let (mut p, b) = cut(&f, 5, 0);
    p.tracks[0].clips.pop();
    let c = put(&mut p, 0, &other, 15, 15, 0);
    p.clip_mut(c).unwrap().trans = Some(Trans::new(MORPH, 12));
    assert!(p.clip(b).is_none() && r.morph_fit(&p, c).unwrap() < ALIKE - 0.15);
    for k in [1, 5, 10] {
        let mix = shot(&mut r, &p, 9 + k, SIZE);
        let mut plain = p.clone();
        let x = (((k as f32 + 0.5) / 12.0 - 0.25) / 0.5).clamp(0.0, 1.0);
        let t = Trans { ease: Some(Ease::Hold), ..Trans::new("to_dissolve", 12) };
        plain.clip_mut(c).unwrap().trans = Some(t);
        let old = shot(&mut r, &plain, 9 + k, SIZE);
        plain.tracks[0].clips[0].off = true;
        plain.clip_mut(c).unwrap().trans = None;
        let new = shot(&mut r, &plain, 15, SIZE);
        let x = x * x * (3.0 - 2.0 * x);
        let want: Vec<u8> = old.iter().zip(&new).map(|(a, b)| (*a as f32 * (1.0 - x) + *b as f32 * x).round() as u8).collect();
        assert!(far(&mix, &want, 640, 1) < 1.5, "{k} of 12 is off by {}", far(&mix, &want, 640, 1));
    }
    // and over nothing it comes in like one too
    p.tracks[0].clips.remove(0);
    shot(&mut r, &p, 17, SIZE);
    clear(&d);
}

#[test]
fn a_morph_cut_holds_out_odd_clips() {
    let gpu = Gpu::headless().unwrap();
    let d = dir("oddmorph");
    let f = film(&d, 62);
    let mut r = Renderer::new(gpu.clone());
    let (p, b) = cut(&f, 5, 20);
    let a = p.tracks[0].clips[0].id;
    let both = |change: &dyn Fn(&mut Clip)| {
        let mut p = p.clone();
        [a, b].into_iter().for_each(|id| change(p.clip_mut(id).unwrap()));
        p
    };
    let mut tall = both(&|c| _ = c.params.insert(Param::Scale, Anim { v: 3.0, ..Default::default() }));
    (tall.w, tall.h) = (360, 640);
    let mut short = p.clone();
    (short.tracks[0].clips[0].len, short.tracks[0].clips[1].len) = (5, 5);
    short.tracks[0].clips[0].start = 10;
    let mut trimmed = p.clone();
    trimmed.clip_mut(b).unwrap().trans.as_mut().unwrap().len = 3;
    let odd = [
        ("plain", p.clone()),
        ("vertical", tall),
        ("five frames", short),
        ("three frames of it", trimmed),
        (
            "smaller and turned",
            both(&|c| {
                _ = c.params.insert(Param::Scale, Anim { v: 0.6, ..Default::default() });
                _ = c.params.insert(Param::Rotation, Anim { v: 20.0, ..Default::default() });
            }),
        ),
        (
            "cropped with an effect",
            both(&|c| {
                _ = c.params.insert(Param::CropL, Anim { v: 0.2, ..Default::default() });
                c.add_effect(EffectKind::find("glow").unwrap());
            }),
        ),
        ("fast", both(&|c| c.speed = 1.5)),
        ("backwards", both(&|c| c.reverse = true)),
    ];
    for (what, p) in &odd {
        let size = (p.w, p.h);
        let px = shot(&mut r, p, 15, size);
        assert!(shot(&mut Renderer::new(gpu.clone()), p, 15, size) == px, "{what}: another picture every time");
        // the player is smaller than the export
        let small = shot(&mut r, p, 15, (size.0 / 2, size.1 / 2));
        let apart = {
            let (a, b) = (blocks_of(&px, size.0 as usize, 8), blocks_of(&small, size.0 as usize / 2, 4));
            a.iter().zip(&b).map(|(a, b)| (a - b).abs()).sum::<f32>() / a.len() as f32
        };
        assert!(apart < 3.0, "{what}: off by {apart} at half the size");
        let fit = r.morph_fit(p, b).unwrap();
        println!("{what}: {fit:.2}, {apart:.2} at half the size");
        assert!(fit > ALIKE, "{what}: {fit}");
        let c = &p.tracks[0].clips;
        let (before, after) = p.tracks[0].around(1);
        // whole at both ends
        for (f, side) in [(c[1].start - before - 1, 0), (c[1].start + after, 1)] {
            let mut alone = p.clone();
            alone.tracks[0].clips[1].trans = None;
            alone.tracks[0].clips[1 - side].off = true;
            assert!(shot(&mut r, p, f, size) == shot(&mut r, &alone, f, size), "{what} is longer than it says");
        }
    }
    // nothing jumps, and nothing may change
    let (mut same, b) = cut(&f, 5, 0);
    let morph = shot(&mut r, &same, 15, SIZE);
    assert!(r.morph_fit(&same, b).unwrap() > 0.95);
    same.clip_mut(b).unwrap().trans = None;
    assert!(far(&morph, &shot(&mut r, &same, 15, SIZE), 640, 1) < 0.6);
    clear(&d);
}

/// means of blocks of `k` pixels
fn blocks_of(px: &[u8], w: usize, k: usize) -> Vec<f32> {
    let h = px.len() / 4 / w;
    let mean = |x: usize, y: usize, c: usize| (0..k * k).map(|i| px[((y * k + i / k) * w + x * k + i % k) * 4 + c] as f32).sum::<f32>();
    let all = (0..h / k).flat_map(|y| (0..w / k).map(move |x| (x, y)));
    all.flat_map(|(x, y)| (0..3).map(move |c| (x, y, c))).map(|(x, y, c)| mean(x, y, c) / (k * k) as f32).collect()
}

/// A morph cut on a real recording, to look at: `FOOTAGE=file AT="4.5,0.7 7,2" cargo test morph_on_footage -- --ignored --nocapture`
/// cuts at 4.5 s and leaves 0.7 s out. shots/morph-*.png has six moments, above the same with a dissolve, and how far each place was
/// trusted: red is good, green something else, blue has no place on the other side. `NEXT` is another file for the second side.
#[test]
#[ignore]
fn morph_on_footage() {
    let gpu = Gpu::headless().unwrap();
    let f = PathBuf::from(std::env::var("FOOTAGE").unwrap());
    let other = std::env::var("NEXT").map_or(f.clone(), PathBuf::from);
    let m = crate::media::probe(&f).unwrap();
    let size = (m.w.min(1280), (m.h * m.w.min(1280) / m.w).next_multiple_of(2));
    let (fps, name) = (Fps::nearest(m.fps), std::env::var("NAME").unwrap_or("real".into()));
    let mut r = Renderer::new(gpu.clone());
    for (i, one) in std::env::var("AT").unwrap().split(' ').enumerate() {
        let (at, gone) = one.split_once(',').unwrap();
        let [at, gone] = [at, gone].map(|v| (v.parse::<f64>().unwrap() * fps.f64()) as i64);
        for key in ["to_dissolve", MORPH] {
            let mut p = Project { w: m.w, h: m.h, fps, ..Default::default() };
            put(&mut p, 0, &f, 0, 30, at - 30);
            let b = put(&mut p, 0, &other, 30, 30, at + gone);
            p.clip_mut(b).unwrap().trans = Some(Trans::new(key, 12));
            let begin = used()[0];
            let mut all: Vec<Vec<u8>> = [1, 3, 5, 6, 8, 10].map(|k| shot(&mut r, &p, 24 + k, size)).into();
            let took = (used()[0] - begin) * 1000.0 / 6.0;
            if key == MORPH {
                let map = r.fits.values().next().unwrap()[1].clone();
                let (w, h) = (map.width(), map.height());
                let mine = std::mem::replace(&mut r.target, map);
                let map = r.grab(false).read(&gpu).unwrap();
                r.target = mine;
                let at = |x: u32, y: u32| ((y * h / size.1 * w + x * w / size.0) * 4) as usize;
                all.push((0..size.0 * size.1).flat_map(|i| map[at(i % size.0, i / size.0)..][..4].to_vec()).collect());
                println!("measured {name}{i}: fits {:.2}, {took:.0} ms of processor a picture", r.morph_fit(&p, b).unwrap());
            }
            sheet(&format!("morph-{name}{i}-{key}"), &all, size);
        }
    }
}

fn sheet(name: &str, frames: &[Vec<u8>], (w, h): (u32, u32)) {
    let tmp = std::env::temp_dir().join(format!("rustcut-{name}-{}", std::process::id()));
    std::fs::write(&tmp, frames.concat()).unwrap();
    let (size, tile) = (format!("{w}x{h}"), format!("tile=2x{}:padding=4", frames.len().div_ceil(2)));
    let from = ["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &size, "-i", tmp.to_str().unwrap()];
    std::fs::create_dir_all("shots").unwrap();
    make(&[&from[..], &["-vf", &tile, "-frames:v", "1", "-pix_fmt", "rgb24"]].concat(), &PathBuf::from(format!("shots/{name}.png")));
    std::fs::remove_file(tmp).unwrap();
}
