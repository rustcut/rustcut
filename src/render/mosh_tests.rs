use super::tests::far;
use super::*;
use crate::export::tests::put;
use crate::media::tests::{clear, dir, make};
use crate::model::*;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const W: usize = 640;
const H: usize = 360;
const SIZE: (u32, u32) = (W as u32, H as u32);

struct Stage {
    gpu: Gpu,
    r: Renderer,
    p: Project,
}

impl Stage {
    fn new() -> Stage {
        let gpu = Gpu::headless().unwrap();
        Stage { r: Renderer::new(gpu.clone()), gpu, p: Project { w: SIZE.0, h: SIZE.1, ..Default::default() } }
    }
    fn of(&mut self, p: &Project, f: i64) -> Vec<u8> {
        assert!(self.r.draw(p, f, SIZE, true) && !self.r.looking);
        self.r.grab(false).read(&self.gpu).unwrap()
    }
    fn shot(&mut self, f: i64) -> Vec<u8> {
        let p = self.p.clone();
        self.of(&p, f)
    }
    /// by somebody who has drawn nothing before
    fn anew(&mut self, f: i64) -> Vec<u8> {
        let mut r = Renderer::new(self.gpu.clone());
        assert!(r.draw(&self.p, f, SIZE, true));
        r.grab(false).read(&self.gpu).unwrap()
    }
}

fn set(c: &mut Clip, effect: Id, values: &[(&str, f32)]) {
    for (key, v) in values {
        let slot = c.effect(effect).unwrap().slot(key, 0).unwrap();
        c.anim_mut(slot).unwrap().v = *v;
    }
}

/// clouds that go `by` pixels to the right and down with every picture, two seconds long
fn film(d: &Path, by: [i32; 2]) -> PathBuf {
    let (still, f) = (d.join("clouds.png"), d.join(format!("film{}x{}.mp4", by[0], by[1])));
    if !still.exists() {
        // a field of random greys, each 13 pixels wide, and ffmpeg makes hills of them
        let dice = |i: u32| (i.wrapping_mul(747_796_405).wrapping_add(2_891_336_453) ^ (i >> 7)).wrapping_mul(277_803_737) >> 24;
        let raw = d.join("clouds.raw");
        std::fs::write(&raw, (0..100 * 72).map(|i| dice(i) as u8).collect::<Vec<_>>()).unwrap();
        let from = ["-f", "rawvideo", "-pix_fmt", "gray", "-s", "100x72", "-i", raw.to_str().unwrap()];
        make(&[&from[..], &["-vf", "scale=1300:936:flags=bicubic,format=rgb24", "-frames:v", "1"]].concat(), &still);
    }
    let crop = format!("crop=640:360:x='600-n*{}':y='300-n*{}',format=yuv420p", by[0], by[1]);
    let from = ["-loop", "1", "-r", "30", "-t", "2", "-i", still.to_str().unwrap(), "-vf", &crop];
    make(&[&from[..], &["-c:v", "libx264", "-qp", "4"]].concat(), &f);
    f
}

/// How far from the left and from the top a red picture goes that began at 200 across and 150 down. Where the grey film shows something
/// that was nowhere before it is not red.
fn edges(s: &[u8]) -> [f32; 2] {
    let red = |x: usize, y: usize| s[(y * W + x) * 4] > 127 && s[(y * W + x) * 4 + 1] < 60;
    [(0..W).rposition(|x| !red(x, 320)).map_or(0, |x| x + 1) as f32, (0..H).rposition(|y| !red(560, y)).map_or(0, |y| y + 1) as f32]
}

#[test]
fn the_old_picture_goes_as_far_as_the_new_one_moves() {
    let d = dir("moshturn");
    let mut s = Stage::new();
    let old = d.join("old.png");
    let edge = "color=black:s=640x360,format=gbrp,geq=r='255*gte(X,200)*gte(Y,150)':g=0:b=0";
    make(&["-f", "lavfi", "-i", edge, "-frames:v", "1", "-pix_fmt", "rgb24"], &old);
    put(&mut s.p, 0, &old, 0, 30, 0);
    let new = put(&mut s.p, 0, &film(&d, [6, 2]), 30, 60, 0);
    s.p.clip_mut(new).unwrap().trans = Some(Trans { sits: Sits::After, ..Trans::new(TO_MOSH, 40) });
    set(s.p.clip_mut(new).unwrap(), TRANS, &[("through", 0.0), ("heal", 0.0)]);
    for n in [0, 1, 7, 20, 30] {
        let got = edges(&s.shot(30 + n));
        let want = [200.0 + 6.0 * n as f32, 150.0 + 2.0 * n as f32];
        assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() <= 2.0), "after {n} pictures {got:?}, not {want:?}");
    }
    // half as far, and not at all
    for (push, far) in [(0.5, 60.0), (0.0, 0.0)] {
        set(s.p.clip_mut(new).unwrap(), TRANS, &[("push", push)]);
        let got = edges(&s.shot(50))[0];
        assert!((got - 200.0 - far).abs() <= 2.0, "{push}: {got}");
    }
    set(s.p.clip_mut(new).unwrap(), TRANS, &[("push", 1.0), ("through", 0.5), ("heal", 0.3)]);

    // playing, jumping there, and somebody who begins there see the same
    let played: Vec<Vec<u8>> = (30..71).map(|f| s.shot(f)).collect();
    for f in [64, 31, 55, 69] {
        assert!(s.shot(f) == played[f as usize - 30], "jumped to {f}");
    }
    assert!(s.anew(61) == played[31], "begun at 61");
    // and the player, as soon as it knows all
    let begin = Instant::now();
    let p = s.p.clone();
    let mut r = Renderer::new(s.gpu.clone());
    r.pool.keep = 64 << 20;
    while !r.draw(&p, 61, SIZE, false) || r.looking {
        assert!(begin.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(r.grab(false).read(&s.gpu).unwrap() == played[31], "in the player");
    // what the clip skips at its start moves nothing
    let mut q = s.p.clone();
    q.clip_mut(new).unwrap().src_in = 0.8;
    set(q.clip_mut(new).unwrap(), TRANS, &[("through", 0.0), ("heal", 0.0)]);
    assert!((edges(&s.of(&q, 50))[0] - 320.0).abs() <= 2.0);
    // and the finished file
    let out = crate::export::tests::go(&p, &d.join("out.mp4"), |_| ()).unwrap();
    let mut done = Project { w: SIZE.0, h: SIZE.1, ..Default::default() };
    put(&mut done, 0, &out, 0, 90, 0);
    let off = far(&s.of(&done, 61), &played[31], W, 1);
    assert!(off < 3.0, "exported: {off}");
    // it begins as the old one and ends as the new one
    let mut plain = s.p.clone();
    plain.clip_mut(new).unwrap().trans = None;
    assert!(far(&played[0], &s.of(&plain, 29), W, 1) < 1.0);
    assert!(s.of(&plain, 70) == played[40]);

    // a clip that goes by itself drags too, here one that is zoomed from the left upper corner
    let c = plain.clip_mut(new).unwrap();
    c.kind = Kind::Media(plain_picture(&mut s.p, &d));
    plain.media = s.p.media.clone();
    let c = plain.clip_mut(new).unwrap();
    c.trans = s.p.clip(new).unwrap().trans.clone();
    set(c, TRANS, &[("through", 0.0), ("heal", 0.0)]);
    c.anim(Param::X).keys = vec![Key { t: 0, v: 0.0, ease: Ease::Linear }, Key { t: 40, v: 0.25, ease: Ease::Linear }];
    let got = edges(&s.of(&plain, 50));
    assert!((got[0] - 280.0).abs() <= 2.0 && (got[1] - 150.0).abs() <= 1.0, "{got:?}");
    clear(&d);
}

/// a photo in the project, in which nothing moves
fn plain_picture(p: &mut Project, d: &Path) -> Id {
    let m = crate::media::probe(&d.join("clouds.png")).unwrap();
    let id = p.id();
    p.media.push(Media { id, ..m });
    id
}

#[test]
fn a_moment_repeats_its_movement() {
    let d = dir("moshbloom");
    let mut s = Stage::new();
    let id = put(&mut s.p, 0, &film(&d, [4, -2]), 0, 60, 0);
    let plain: Vec<Vec<u8>> = (0..60).map(|f| s.shot(f)).collect();
    let e = s.p.clip_mut(id).unwrap().add_effect(EffectKind::find(MOSH).unwrap());
    set(s.p.clip_mut(id).unwrap(), e, &[("push", 1.0), ("start", 0.3), ("every", 0.0), ("hold", 0.7), ("heal", 0.4)]);
    for f in [0, 5, 8, 42, 59] {
        assert!(s.shot(f) == plain[f as usize], "nothing happens at {f}");
    }
    // the picture of frame 9 goes along with the film, and as far again as that went in its first step
    let inner = |v: &[u8]| -> Vec<u8> { (60..300).flat_map(|y| v[(y * W + 260) * 4..(y * W + 600) * 4].to_vec()).collect() };
    for n in [1, 10, 19] {
        let got = s.shot(9 + n);
        let off = |dx: i64, dy: i64| -> u64 {
            let all = (60..250).step_by(3).flat_map(|y| (280..600).step_by(3).map(move |x| (y, x)));
            all.map(|(y, x)| got[(y * W + x) * 4].abs_diff(plain[9][(((y as i64 + dy) * W as i64 + x as i64 + dx) * 4) as usize]) as u64)
                .sum()
        };
        let (dx, dy) = (-3..=3).flat_map(|a| (-3..=3).map(move |b| (-8 * n + a, 4 * n + b))).min_by_key(|(x, y)| off(*x, *y)).unwrap();
        // a tenth of a pixel for each
        assert!((dx + 8 * n).abs() <= 1 + n / 20 && (dy - 4 * n).abs() <= 1 + n / 20, "{n}: {dx} {dy}");
        assert!(n < 10 || far(&inner(&got), &inner(&plain[9 + n as usize]), 340, 1) > 10.0, "the film is not there yet");
    }
    set(s.p.clip_mut(id).unwrap(), e, &[("push", 0.0)]);
    let off = far(&inner(&s.shot(30)), &inner(&plain[30]), 340, 1);
    assert!(off < 4.0, "what moves as it should looks as it should: {off}");
    set(s.p.clip_mut(id).unwrap(), e, &[("push", 2.0)]);

    // the same in the second half of a clip that was cut, in a compound clip, and at another size
    let whole: Vec<Vec<u8>> = [27, 36].map(|f| s.shot(f)).into();
    let mut p = s.p.clone();
    p.split(id, 18).unwrap();
    assert!(s.of(&p, 27) == whole[0] && s.of(&p, 36) == whole[1]);
    let mut p = s.p.clone();
    p.make_compound(&[id].into()).unwrap();
    assert!(far(&s.of(&p, 27), &whole[0], W, 1) < 0.6);
    // the movement inside of a compound clip is found too
    let mut p = s.p.clone();
    p.clip_mut(id).unwrap().effects.clear();
    let (outer, _) = p.make_compound(&[id].into()).unwrap();
    let c = p.clip_mut(outer).unwrap();
    c.effects = s.p.clip(id).unwrap().effects.clone();
    let got = s.of(&p, 27);
    let off = far(&inner(&got), &inner(&whole[0]), 340, 1);
    assert!(off < 3.0, "around a compound clip: {off}");

    // without strength not a single bit changes, and blocks come back one after the other
    set(s.p.clip_mut(id).unwrap(), e, &[("amount", 0.0)]);
    assert!(s.shot(30) == plain[30]);
    set(s.p.clip_mut(id).unwrap(), e, &[("amount", 1.0)]);
    let off: Vec<f32> = [28, 32, 36, 40].map(|f| far(&s.shot(f), &plain[f as usize], W, 1)).into();
    assert!(off.windows(2).all(|w| w[1] < w[0]) && off[3] < off[0] * 0.4, "{off:?}");
    clear(&d);
}

/// Not a test, pictures: `FOOTAGE="a.mp4 b.mp4" cargo test moshes_on_footage -- --ignored`, then shots/mosh-cut.png has the transition, in
/// the lower row a file whose key frame was taken out, and shots/mosh-effect.png the effect on the second one. `SET="push=2 size=0.05"`
#[test]
#[ignore]
fn moshes_on_footage() {
    let files: Vec<PathBuf> = std::env::var("FOOTAGE").unwrap().split(' ').map(PathBuf::from).collect();
    let values = std::env::var("SET").unwrap_or_default();
    let values: Vec<(&str, f32)> = values.split(' ').filter_map(|w| w.split_once('=')).map(|(k, v)| (k, v.parse().unwrap())).collect();
    let d = dir("moshreal");
    let size = (960u32, 540u32);
    let mut s = Stage::new();
    (s.p.w, s.p.h, s.p.fps) = (size.0, size.1, Fps { num: 24, den: 1 });
    const CUT: i64 = 24;
    put(&mut s.p, 0, &files[0], 0, CUT, 0);
    let new = put(&mut s.p, 0, &files[1], CUT, 72, 0);
    let mut draw = |p: &Project, at: &[i64], raw: &mut Vec<u8>| {
        for f in at {
            assert!(s.r.draw(p, *f, size, true));
            raw.extend(s.r.grab(false).read(&s.gpu).unwrap());
        }
    };
    let at = [1, 6, 14, 26, 40, 56].map(|n| CUT + n);
    // a real one: everything after the first key frame is only what changed
    let (one, broken) = (d.join("one.avi"), d.join("broken.avi"));
    let filter = "[0]trim=end_frame=24,setpts=PTS-STARTPTS,scale=960:540,setsar=1,fps=24[a];[1]trim=end_frame=72,setpts=PTS-STARTPTS,scale=960:540,setsar=1,fps=24[b];[a][b]concat";
    let run = |args: &[&str], out: &Path| {
        let done = std::process::Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).arg(out).status().unwrap();
        assert!(done.success());
    };
    let names = [files[0].to_str().unwrap(), files[1].to_str().unwrap()];
    let first = [
        "-i",
        names[0],
        "-i",
        names[1],
        "-filter_complex",
        filter,
        "-c:v",
        "mpeg4",
        "-q:v",
        "3",
        "-g",
        "999",
        "-bf",
        "0",
        "-sc_threshold",
        "1000000000",
    ];
    run(&[&first[..], &["-force_key_frames", "expr:eq(n,24)"]].concat(), &one);
    run(&["-i", one.to_str().unwrap(), "-c", "copy", "-bsf:v", "noise=drop=gt(n\\,0)*key"], &broken);
    let mut p = Project { w: size.0, h: size.1, fps: s.p.fps, ..Default::default() };
    put(&mut p, 0, &broken, 0, 90, 0);
    let mut raw = vec![];
    let mut q = s.p.clone();
    q.clip_mut(new).unwrap().trans = Some(Trans { sits: Sits::After, ..Trans::new(TO_MOSH, 72) });
    for (k, v) in &values {
        if q.clip(new).unwrap().trans.as_ref().unwrap().look.slot(k, 0).is_some() {
            set(q.clip_mut(new).unwrap(), TRANS, &[(k, *v)]);
        }
    }
    draw(&q, &at, &mut raw);
    // one picture was taken out
    draw(&p, &at.map(|f| f - 1), &mut raw);
    let mut effect = vec![];
    let mut q = s.p.clone();
    let c = q.clip_mut(new).unwrap();
    let e = c.add_effect(EffectKind::find(MOSH).unwrap());
    for (k, v) in &values {
        if c.effects[0].slot(k, 0).is_some() {
            set(c, e, &[(k, *v)]);
        }
    }
    draw(&q, &[2, 8, 16, 26, 32, 38].map(|n| CUT + n), &mut effect);
    std::fs::create_dir_all("shots").unwrap();
    for (name, raw, rows) in [("mosh-cut", raw, 4), ("mosh-effect", effect, 2)] {
        let file = d.join("x.raw");
        std::fs::write(&file, raw).unwrap();
        run(
            &[
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgba",
                "-s",
                "960x540",
                "-i",
                file.to_str().unwrap(),
                "-vf",
                &format!("scale=640:-2,tile=3x{rows}:padding=4"),
                "-frames:v",
                "1",
            ],
            &PathBuf::from(format!("shots/{name}.png")),
        );
    }
    clear(&d);
}
