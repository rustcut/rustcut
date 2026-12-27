//! Rows of copies that a ticker makes, compared with the same number of clips that stand still.
use super::*;
use crate::model::*;

const CANVAS: (f32, f32) = (640.0, 360.0);
const SIDES: [Side; 4] = [Side::Left, Side::Right, Side::Up, Side::Down];

fn ticker(side: Side, gap: f32, len: i64) -> Motion {
    Motion { len, side, gap, ..Motion::new(MotionKind::Ticker, Project::default().fps) }
}
fn block(size: f32) -> Clip {
    let mut c = MATERIAL_PRESETS.iter().find(|m| m.kind == "mat_solid").unwrap().clip(Project::default().fps, 0);
    c.anim(Param::Scale).v = size;
    c.len = 300;
    c
}
fn all(c: &Clip, t: f64, natural: (f32, f32)) -> Vec<Placed> {
    let all = row_in(c, t, &c.poses(t, 0, Project::default().fps), natural, CANVAS, Way::default());
    if all.len() > 1 { all.into_iter().filter(|s| s.here).collect() } else { all }
}
/// from where to where each copy is that one can see, along `axis`
fn shown(c: &Clip, t: f64, natural: (f32, f32), axis: usize) -> Vec<[f32; 2]> {
    let ends = |s: &Placed| {
        let [a, b] = [s.u.at(0.0, 0.0)[axis], s.u.at(1.0, 1.0)[axis]];
        [a.min(b), a.max(b)]
    };
    let mut out: Vec<_> = all(c, t, natural).iter().filter(|s| s.seen()).map(ends).collect();
    out.sort_by(|a, b| a[0].total_cmp(&b[0]));
    out
}

#[test]
fn copies_fill_the_picture_and_nothing_jumps() {
    let p = Project { w: 640, h: 360, ..Default::default() };
    for natural in [(200.0, 40.0), (1500.0, 900.0), (24.0, 12.0)] {
        for (side, gap, ease) in SIDES.iter().flat_map(|s| [0.0, 0.05, 0.3, 0.8].map(|g| (*s, g, g == 0.3))) {
            let what = format!("{natural:?} {side:?} {gap}");
            let mut c = Clip::new(5, Kind::Text(TextStyle::default()), 0, 400);
            (c.anim(Param::X).v, c.anim(Param::Y).v) = (0.2, -0.1);
            let ease = if ease { Ease::InOut } else { Ease::Linear };
            c.anim_loop = vec![Motion { ease, ..ticker(side, gap, 40) }];
            let axis = (side.vec()[1] != 0.0) as usize;
            let (size, own) = ([CANVAS.0, CANVAS.1][axis], [natural.0, natural.1][axis]);
            let round = lap_of(&p, &c, &c.anim_loop[0], 0.0, natural);
            let far = round - own;
            assert!(
                (gap * size - 0.01..gap * size * 1.02 + gap * own * 0.02 + 0.01).contains(&far) || round == size / 40.0,
                "{what}: {far}"
            );
            let mut before = shown(&c, 0.0, natural, axis);
            for i in 1..=900 {
                let t = i as f64 * 0.1;
                let now = shown(&c, t, natural, axis);
                assert!(
                    now.windows(2).all(|w| (w[1][0] - w[0][0] - round).abs() < 0.1 && w[1][0] > w[0][1] - 0.1),
                    "{what} at {t}: {now:?}"
                );
                let (first, last) = (now.first().map_or(size, |a| a[0]), now.last().map_or(0.0, |a| a[1]));
                assert!(first <= far + 0.1 && last >= size - far - 0.1, "{what} at {t}: a hole, {now:?}");
                // everybody was close by a moment ago, or comes from outside
                let step = round / 40.0 * 0.1 * 1.6 + 0.1;
                for (a, b) in [(&before, &now), (&now, &before)] {
                    let lost = |a: &&[f32; 2]| a[0] > step && a[1] < size - step && !b.iter().any(|b| (b[0] - a[0]).abs() < step);
                    assert_eq!(a.iter().find(lost), None, "{what} at {t}: {before:?} {now:?}");
                }
                before = now;
            }
        }
    }
}

/// `through` as it was before there were gaps
#[test]
fn with_a_whole_picture_between_them_it_is_as_it_was() {
    let natural = (200.0, 40.0);
    for (side, x) in SIDES.iter().flat_map(|s| [0.0, 0.3, -0.7, 0.9].map(|x| (*s, x))) {
        for ease in [Ease::Linear, Ease::InOut, Ease::Curve(Curve::Back, Dir::In), Ease::Curve(Curve::Elastic, Dir::Out)] {
            let mut c = Clip::new(5, Kind::Text(TextStyle::default()), 0, 400);
            c.anim(Param::X).v = x;
            let rest = place(&c, 0.0, &[], natural, CANVAS);
            c.anim_loop = vec![Motion { ease, ..ticker(side, 1.0, 50) }];
            let axis = (side.vec()[1] != 0.0) as usize;
            let (low, high) = (rest.at(0.0, 0.0)[axis], rest.at(1.0, 1.0)[axis]);
            let (back, forth) = (-high.max(0.0) * 1.02, ([CANVAS.0, CANVAS.1][axis] - low).max(0.0) * 1.02);
            let (out, other) = if side.vec()[axis] < 0.0 { (back, forth) } else { (forth, back) };
            for t in 0..200 {
                let mut want = rest;
                let through = ease.at((t % 50) as f32 / 50.0);
                if through != 0.0 {
                    let round = through * (out - other).abs() >= out.abs();
                    let mut by = [0.0; 2];
                    by[axis] = (through - round as u8 as f32) * (out - other);
                    want.shift(1.0, by);
                }
                let now = all(&c, t as f64, natural);
                assert_eq!(now[0].u.origin, want.origin, "{side:?} {x} {ease:?} at {t}");
                assert!(ease != Ease::Linear || now.len() == 1, "{side:?} {x} at {t}: {}", now.len());
            }
        }
    }
}

#[test]
fn one_that_grows_does_not_vanish_while_it_is_seen() {
    let natural = (200.0, 40.0);
    let mut c = Clip::new(5, Kind::Text(TextStyle::default()), 0, 400);
    c.anim_loop =
        vec![ticker(Side::Left, 1.0, 100), Motion { len: 7, strength: 2.0, ..Motion::new(MotionKind::Heartbeat, Project::default().fps) }];
    let wide = |t: f64| shown(&c, t, natural, 0).iter().map(|[a, b]| b.min(CANVAS.0) - a.max(0.0)).sum::<f32>();
    let most = (0..10000).map(|i| (wide(i as f64 * 0.01) - wide(i as f64 * 0.01 + 0.01)).abs()).fold(0.0, f32::max);
    assert!(most < 3.0, "{most} pixels come or go at once");
}

#[test]
fn who_follows_a_row_goes_with_one_of_it_from_outside_to_outside() {
    let natural = (100.0, 40.0);
    let mut c = Clip::new(5, Kind::Text(TextStyle::default()), 0, 400);
    c.anim_loop = vec![ticker(Side::Left, 0.1, 20)];
    let at = |t: i64| place(&c, t as f64, &c.poses(t as f64, 0, Project::default().fps), natural, CANVAS).corners().map(|c| c[0]);
    let mut jumps = 0;
    for t in 0..399 {
        let (a, b) = (at(t), at(t + 1));
        if (a[0] - b[0]).abs() > 20.0 {
            jumps += 1;
            assert!(a[1] <= 10.0 && b[0] >= 630.0, "at {t}: {a:?} {b:?}");
        }
    }
    assert!((2..=5).contains(&jumps), "{jumps}");
}

#[test]
fn the_one_with_the_handles_is_seen_and_comes_along() {
    let mut p = Project { w: 640, h: 360, magnetic: false, ..Default::default() };
    let mut c = block(0.1);
    c.id = 7;
    c.anim_loop = vec![ticker(Side::Right, 0.1, 30)];
    p.tracks[0].clips.push(c);
    let leads = Leads::deaf();
    for t in 0..90 {
        let mut at = |x: f32| {
            p.tracks[0].clips[0].anim(Param::X).v = x;
            placed(&p, &p.tracks[0].clips[0], t, CANVAS, &leads).at(0.5, 0.5)[0]
        };
        let (a, b) = (at(0.0), at(0.05));
        assert!((a - 320.0).abs() < 70.0 && (b - a - 32.0).abs() < 0.01, "at {t}: {a} {b}");
    }
}

#[test]
fn a_row_slides_in_and_out_as_a_whole() {
    let natural = (100.0, 40.0);
    for side in SIDES {
        let mut c = Clip::new(5, Kind::Text(TextStyle::default()), 0, 100);
        let fps = Project::default().fps;
        c.anim_loop = vec![ticker(Side::Left, 0.05, 30)];
        c.anim_in = vec![Motion { len: 20, side, ease: Ease::Linear, ..Motion::new(MotionKind::Slide, fps) }];
        let on = |t: f64| shown(&c, t, natural, 0).len();
        assert!(on(-0.5) == 0 && on(10.0) > 0 && on(20.0) >= 4, "{side:?}: {} {} {}", on(-0.5), on(10.0), on(20.0));
    }
}

struct Two {
    gpu: Gpu,
    r: Renderer,
}

impl Two {
    fn shot(&mut self, p: &Project, f: i64) -> Vec<u8> {
        assert!(self.r.draw(p, f, (p.w, p.h), true));
        self.r.grab(false).read(&self.gpu).unwrap()
    }
    /// `c` with a ticker on `p` looks like one clip for each copy
    fn same(&mut self, what: &str, p: &Project, c: Clip, m: Motion) {
        let axis = (m.side.vec()[1] != 0.0) as usize;
        let canvas = (p.w as f32, p.h as f32);
        let size = [canvas.0, canvas.1][axis];
        for t in [0, 13, 29] {
            let mut one = p.clone();
            let mut row = c.clone();
            row.id = one.id();
            row.anim_loop.push(m.clone());
            let id = row.id;
            let i = one.add_track(TrackKind::Video);
            one.tracks[i].clips.push(row);
            let mut many = p.clone();
            let natural = self.r.natural(&one, one.clip(id).unwrap());
            let round = lap_of(p, &c, &m, 0.0, natural);
            // around in 360° more of them would come by once more
            let some = if p.globe { 0..=(size / round).round() as i64 - 1 } else { -9..=9 };
            for n in some {
                let mut still = c.clone();
                still.id = many.id();
                still.seed = id;
                let param = [Param::X, Param::Y][axis];
                let x = |t: i64| c.get(param, 0.0) + (n as f32 + t as f32 / m.len as f32 * m.side.vec()[axis]) * round / size;
                let key = |t: i64| Key { t, v: x(t), ease: Ease::Linear };
                still.anim(param).keys = vec![key(0), key(299)];
                let i = many.add_track(TrackKind::Video);
                many.tracks[i].clips.push(still);
            }
            let (a, b) = (self.shot(&one, t), self.shot(&many, t));
            let off = a.iter().zip(&b).filter(|(a, b)| a.abs_diff(**b) > 6).count();
            if std::env::var_os("SHEET").is_some() {
                for (px, name) in [(&a, "row"), (&b, "many")] {
                    let raw = std::env::temp_dir().join(format!("rustcut-row-{name}"));
                    std::fs::write(&raw, px).unwrap();
                    let out = format!("shots/{name}-{}-{t}.png", what.replace(' ', "-"));
                    let from = ["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{}x{}", p.w, p.h), "-i", raw.to_str().unwrap()];
                    crate::media::tests::make(&from, std::path::Path::new(&out));
                    std::fs::remove_file(raw).unwrap();
                }
            }
            let drawn = a.chunks(4).filter(|c| c[..3] != a[..3]).count();
            assert!(off < 300 && drawn > 1500, "{what} at {t}: {off} values are different, {drawn} pixels drawn");
        }
    }
}

#[test]
fn every_copy_is_drawn_like_a_clip_of_its_own() {
    let gpu = Gpu::headless().unwrap();
    let mut s = Two { r: Renderer::new(gpu.clone()), gpu };
    let mut p = Project { w: 640, h: 360, magnetic: false, shutter: 0.0, ..Default::default() };
    p.tracks.clear();
    let left = ticker(Side::Left, 0.1, 30);
    let effect = |c: &mut Clip, key: &str| {
        c.add_effect(EffectKind::find(key).unwrap());
    };

    let mut c = block(0.2);
    c.anim(Param::Opacity).v = 0.5;
    s.same("see-through", &p, c.clone(), left.clone());
    s.same("downwards", &p, c.clone(), ticker(Side::Down, 0.1, 30));
    let mut fast = p.clone();
    fast.shutter = 180.0;
    s.same("motion blur", &fast, c.clone(), left.clone());
    c.anim(Param::Rotation).v = 30.0;
    effect(&mut c, "shadow");
    effect(&mut c, "glow");
    s.same("effects", &p, c.clone(), left.clone());
    s.same("effects and blur", &fast, c.clone(), left.clone());
    c.add_mask(0, Form::Ellipse, [1.0, 1.0]);
    s.same("a mask", &p, c, ticker(Side::Right, 0.0, 30));

    let style = TextStyle { text: "Wave".into(), size: 90.0, ..Default::default() };
    let mut words = Clip::new(0, Kind::Text(style), 0, 300);
    words.anim_loop = vec![Motion::new(MotionKind::Wave, p.fps)];
    // at this size a text is measured with the pixels it is drawn with
    (p.w, p.h, fast.w, fast.h) = (960, 540, 960, 540);
    s.same("letters", &p, words.clone(), left.clone());
    s.same("letters and blur", &fast, words, left.clone());
    (p.w, p.h) = (640, 360);

    let mut inside = p.clone();
    let i = inside.add_track(TrackKind::Video);
    inside.tracks[i].clips.push(Clip { id: 900, ..block(0.2) });
    inside.next_id = 901;
    let (id, _) = inside.make_compound(&[900].into()).unwrap();
    let mut nested = Clip { id: 0, ..inside.clip(id).unwrap().clone() };
    nested.anim(Param::Scale).v = 0.3;
    inside.tracks.clear();
    s.same("a compound clip", &inside, nested, left.clone());

    let mut around = p.clone();
    around.go_around(true, (640, 360));
    let mut flat = ShapePreset::find("Rectangle").unwrap().clip(p.fps);
    flat.len = 300;
    (flat.anim(Param::Scale).v, flat.anim(Param::X).v) = (0.5, 0.1);
    s.same("around in 360°", &around, flat, left.clone());

    let mut stage = p.clone();
    let mut wall = block(1.0);
    wall.anim(Param::Z).v = 0.3;
    wall.stand(true);
    let mut sun = Clip::stage(EffectKind::find("light_sun").unwrap(), 300);
    (sun.anim(Param::X).v, sun.anim(Param::Z).v) = (-0.5, -1.0);
    let mut camera = Clip::stage(EffectKind::find("camera").unwrap(), 300);
    camera.anim(Param::TurnY).v = 25.0;
    for c in [wall, sun, camera] {
        let id = stage.id();
        let i = stage.add_track(TrackKind::Video);
        stage.tracks[i].clips.push(Clip { id, ..c });
    }
    let mut deep = block(0.15);
    let slots = deep.picture_slots();
    slots[0].parts().into_iter().zip([1.0, 0.0, 0.0, 1.0]).for_each(|(s, v)| deep.anim_mut(s).unwrap().v = v);
    deep.stand(true);
    s.same("in space with light", &stage, deep.clone(), left.clone());
    deep.anim(Param::TurnY).v = 40.0;
    deep.thicken(true);
    s.same("thick", &stage, deep, left);
}

/// Not a test: `cargo test cost_of_a_row -- --ignored --nocapture`
#[test]
#[ignore]
fn cost_of_a_row() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    for (what, deep, shutter) in [("flat", false, 0.0), ("flat with blur", false, 180.0), ("in space", true, 0.0)] {
        for gap in [1.0, 0.05, 0.0] {
            let mut p = Project { w: 1920, h: 1080, magnetic: false, shutter, ..Default::default() };
            let mut c = Clip { id: 7, ..block(0.03) };
            c.add_effect(EffectKind::find("glow").unwrap());
            c.stand(deep);
            c.anim_loop = vec![ticker(Side::Left, gap, 30)];
            p.tracks[0].clips.push(c);
            p.next_id = 8;
            let mut run = |n: i64| {
                let from = std::time::Instant::now();
                (0..n).for_each(|f| assert!(r.draw(&p, f * 7 % 100, (1920, 1080), true)));
                r.grab(false).read(&gpu).unwrap();
                from.elapsed().as_secs_f64() * 1000.0 / n as f64
            };
            run(1);
            println!("{what}, gap {gap}: {:.1} ms", run(6));
        }
    }
}
