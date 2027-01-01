use super::*;
use crate::export::tests::put;
use crate::media::tests::{clear, counter, dir, make, proxies, proxy_file};
use crate::model::*;

#[test]
fn colours_transforms_and_transitions() {
    let d = dir("look");
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let shot = |r: &mut Renderer, p: &Project, f: i64| {
        assert!(r.draw(p, f, (p.w, p.h), true));
        let px = r.grab(false).read(&gpu).unwrap();
        move |x: usize, y: usize| [px[(y * 320 + x) * 4], px[(y * 320 + x) * 4 + 1], px[(y * 320 + x) * 4 + 2]]
    };
    let near = |a: [u8; 3], b: [u8; 3]| {
        assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 4), "{a:?} instead of {b:?}");
    };
    for (i, (args, size)) in [
        ("scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,setparams=colorspace=bt709:range=tv", "1280x720"),
        ("scale=out_color_matrix=bt601:out_range=tv,format=yuv420p,setparams=colorspace=smpte170m:range=tv", "1280x720"),
        ("scale=out_color_matrix=bt601:out_range=tv,format=yuv420p", "640x360"),
        ("scale=out_color_matrix=bt709:out_range=pc,format=yuvj420p,setparams=colorspace=bt709:range=pc", "1280x720"),
    ]
    .iter()
    .enumerate()
    {
        let f = d.join(format!("c{i}.mp4"));
        make(
            &["-f", "lavfi", "-i", &format!("color=0xC86432:s={size}:r=30:d=1,format=gbrp"), "-vf", args, "-c:v", "libx264", "-qp", "2"],
            &f,
        );
        let mut p = Project { w: 320, h: 180, ..Default::default() };
        put(&mut p, 0, &f, 0, 30, 0);
        near(shot(&mut r, &p, 3)(160, 90), [0xC8, 0x64, 0x32]);
    }
    let (red, blue) = (d.join("red.png"), d.join("blue.png"));
    make(&["-f", "lavfi", "-i", "color=red:s=320x180", "-frames:v", "1", "-pix_fmt", "rgb24"], &red);
    make(&["-f", "lavfi", "-i", "color=blue:s=320x180", "-frames:v", "1", "-pix_fmt", "rgb24"], &blue);
    const R: [u8; 3] = [255, 0, 0];
    const B: [u8; 3] = [0, 0, 255];
    const K: [u8; 3] = [0, 0, 0];
    let mut p = Project { w: 320, h: 180, ..Default::default() };
    put(&mut p, 0, &red, 0, 30, 0);
    let b = put(&mut p, 0, &blue, 30, 30, 0);
    let c = p.clip_mut(b).unwrap();
    c.anim(Param::Scale).v = 0.5;
    c.anim(Param::X).v = 0.25;
    c.anim(Param::CropL).v = 0.5;
    let s = shot(&mut r, &p, 45);
    for (x, y, want) in [(242, 90, B), (318, 90, B), (238, 90, K), (260, 43, K), (260, 47, B)] {
        near(s(x, y), want);
    }
    p.clip_mut(b).unwrap().params.clear();
    p.clip_mut(b).unwrap().off = true;
    near(shot(&mut r, &p, 45)(160, 90), K);
    p.clip_mut(b).unwrap().trans = Some(Trans::dissolve(20));
    near(shot(&mut r, &p, 31)(160, 90), K);
    p.clip_mut(b).unwrap().off = false;
    p.tracks[0].clips[0].off = true;
    near(shot(&mut r, &p, 49)(160, 90), [0, 0, 249]);
    p.tracks[0].clips[0].off = false;
    p.clip_mut(b).unwrap().trans = None;
    for (kind, way, at) in [
        ("to_wipe", 0.0, [R, B]),
        ("to_wipe", 1.0, [B, R]),
        ("to_push", 0.0, [R, B]),
        ("to_push", 1.0, [B, R]),
        ("to_dissolve", 0.0, [[128, 0, 128]; 2]),
        ("to_black", 0.0, [K; 2]),
    ] {
        p.clip_mut(b).unwrap().trans = Some(turn(kind, way, 11));
        let s = shot(&mut r, &p, 35);
        near(s(40, 90), at[0]);
        near(s(280, 90), at[1]);
    }
    let t =
        TextStyle { text: "Hey, привет".into(), size: 300.0, outline: 12.0, outline_color: [0, 255, 0, 255], ..Default::default() };
    let id = p.id();
    p.place(TrackKind::Video, Clip::new(id, Kind::Text(t), 0, 30));
    let s = shot(&mut r, &p, 5);
    let all: Vec<_> = (0..180).flat_map(|y| (0..320).map(move |x| (x, y))).map(|(x, y)| s(x, y)).collect();
    assert!(all.iter().filter(|c| **c == [255; 3]).count() > 300, "white letters");
    assert!(all.iter().filter(|c| **c == [0, 255, 0]).count() > 300, "green outline");
    crate::media::tests::clear(&d);
}

/// average difference of two pictures, the first `k` times as large as the second
pub fn far(a: &[u8], b: &[u8], w: usize, k: usize) -> f32 {
    let sum: u64 = (0..b.len())
        .filter(|i| i % 4 != 3)
        .map(|i| {
            let (x, y, c) = (i / 4 % w, i / 4 / w, i % 4);
            let block = (0..k * k).map(|n| a[((y * k + n / k) * w * k + x * k + n % k) * 4 + c] as u64).sum::<u64>();
            (block / (k * k) as u64).abs_diff(b[i] as u64)
        })
        .sum();
    sum as f32 / (b.len() as f32 * 0.75)
}

#[test]
fn animations() {
    let d = dir("anim");
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let shot = |r: &mut Renderer, p: &Project, f: i64, size: (u32, u32)| {
        assert!(r.draw(p, f, size, true));
        r.grab(false).read(&gpu).unwrap()
    };
    let (small, big) = ((640, 360), (1920, 1080));
    let back = d.join("back.png");
    make(&["-f", "lavfi", "-i", "testsrc=s=1280x720", "-frames:v", "1", "-pix_fmt", "rgb24"], &back);
    let mut p = Project { w: 1920, h: 1080, magnetic: false, ..Default::default() };
    let video = put(&mut p, 0, &back, 0, 90, 0);
    let c = p.clip_mut(video).unwrap();
    c.anim(Param::Scale).v = 0.5;
    c.anim(Param::X).v = -0.15;
    c.anim(Param::Rotation).v = 12.0;
    let style = TextStyle {
        text: "Wave, привет".into(),
        size: 180.0,
        outline: 10.0,
        shadow: 8.0,
        back: Some([200, 60, 30, 160]),
        ..Default::default()
    };
    let text = p.id();
    p.place(TrackKind::Video, Clip::new(text, Kind::Text(style), 0, 90));
    let rest = shot(&mut r, &p, 45, small);
    assert!(far(&shot(&mut r, &p, 45, big), &rest, 640, 3) < 3.0);

    for (n, kind) in MotionKind::IN.into_iter().chain(MotionKind::LOOP).enumerate() {
        let mut p = p.clone();
        let m = vec![Motion { len: 20, ..Motion::new(kind, p.fps) }];
        let round = n >= MotionKind::IN.len();
        for id in [video, text] {
            let c = p.clip_mut(id).unwrap();
            if round { c.anim_loop = m.clone() } else { (c.anim_in, c.anim_out) = (m.clone(), m.clone()) }
        }
        let a = shot(&mut r, &p, 6, small);
        if round {
            assert!(kind.whole() || kind.rounds() > 1 || shot(&mut r, &p, 26, small) == a, "{kind:?} has the same picture every round");
        } else {
            for f in [20, 69] {
                assert!(shot(&mut r, &p, f, small) == rest, "{kind:?} leaves the clip alone at frame {f}");
            }
            let first = shot(&mut r, &p, 0, small);
            // there is no number in the text
            let away = far(&first, &rest, 640, 1) > 1.0;
            assert!(away == (kind != MotionKind::Counter), "{kind:?} starts away from the finished picture");
            // with motion blur the shutter is cut short at the very start, so look at the picture after it
            let blurred = p.clip(video).unwrap().open_shutter(0.0, 0, 0.0) > 0.0;
            let (from, to) = if blurred { (1, 88) } else { (0, 89) };
            let (a, b) = (shot(&mut r, &p, from, small), shot(&mut r, &p, to, small));
            assert!(a == b || blurred && far(&a, &b, 640, 1) < 1.0, "{kind:?} ends where it began");
        }
        assert!(shot(&mut Renderer::new(gpu.clone()), &p, 6, small) == a, "{kind:?} is the same in the export");
        let apart = far(&shot(&mut r, &p, 6, big), &a, 640, 3);
        // these stand there at more than twice their size, and with them what is rounded in a small outline
        let most = if kind == MotionKind::LettersSlam { 12.0 } else { 6.0 };
        assert!(apart < most, "{kind:?} looks different at another size: {apart}");
    }
    crate::media::tests::clear(&d);
}

#[test]
fn a_picture_moves_with_a_sound() {
    let d = dir("drives");
    let gpu = Gpu::headless().unwrap();
    let song = d.join("song.wav");
    make(&["-f", "lavfi", "-i", "aevalsrc='0.8*sin(500*t)*gte(t,1)':d=3:s=48000"], &song);
    let mut p = Project::default();
    let media = p.id();
    p.media.push(Media { id: media, ..crate::media::probe(&song).unwrap() });
    let (sound, text) = (p.id(), p.id());
    p.place(TrackKind::Audio, Clip::new(sound, Kind::Media(media), 0, 90));
    let mut c = Clip::new(text, Kind::Text(TextStyle { text: "beat".into(), size: 160.0, ..Default::default() }), 0, 90);
    c.add_effect(EffectKind::find("glow").unwrap());
    let by = Source::Sound { hear: Hear::Mix, tones: Tones::Low, smooth: 0.1 };
    let louder = Drive { what: Address::Clip(Param::Scale), by, factor: 100.0, offset: 0.0, replace: false };
    c.set_drive(Param::Scale.into(), Some(louder));
    p.place_above(c);
    p.shutter = 180.0;
    let shot = |r: &mut Renderer, p: &Project, f: i64| {
        assert!(r.draw(p, f, (640, 360), true), "frame {f} waits for everything");
        r.grab(false).read(&gpu).unwrap()
    };
    let wide = |px: &[u8]| {
        let lit = |x: usize| (0..360).any(|y| px[(y * 640 + x) * 4] > 200);
        (0..640).filter(|x| lit(*x)).count() as f32
    };
    let mut r = Renderer::new(gpu.clone());
    let loud = shot(&mut r, &p, 60);
    let quiet = shot(&mut r, &p, 15);
    assert!(wide(&loud) / wide(&quiet) > 1.6, "{} and {}", wide(&loud), wide(&quiet));
    for f in [80, 2, 31] {
        shot(&mut r, &p, f);
    }
    assert!(shot(&mut r, &p, 60) == loud && shot(&mut Renderer::new(gpu.clone()), &p, 60) == loud);
    assert!(r.draw(&p, 60, (640, 360), false));
    assert!(r.grab(false).read(&gpu).unwrap() == loud, "the player shows what the export makes");
    assert!(!Renderer::new(gpu.clone()).draw(&p, 60, (640, 360), false));
    crate::media::tests::clear(&d);
}

#[test]
fn clips_that_follow() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let mut p = Project::default();
    let mut add = |kind, x: f32, y: f32| {
        let (id, t) = (p.id(), p.add_track(TrackKind::Video));
        let mut c = Clip::new(id, kind, 0, 100);
        (c.anim(Param::X).v, c.anim(Param::Y).v) = (x, y);
        p.tracks[t].clips.push(c);
        id
    };
    let text = |s: &str| Kind::Text(TextStyle { text: s.into(), size: 120.0, ..Default::default() });
    let (lead, child, last) = (add(Kind::Controller, 0.1, 0.0), add(text("ab"), 0.3, 0.1), add(text("c"), -0.2, -0.2));
    let line = |a: f32, b: f32| [(0, a), (80, b)].map(|(t, v)| Key { t, v, ease: Ease::Linear }).to_vec();
    let at = |r: &mut Renderer, p: &Project, id, t| {
        let c = p.clip(id).unwrap();
        let (n, l) = (r.natural(p, c), r.leads(p, c));
        placed(p, c, t, n, &l).corners()
    };
    let near = |a: [[f32; 2]; 4], b: [[f32; 2]; 4], what: &str| {
        let far = a.iter().zip(b).map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).fold(0.0, f32::max);
        assert!(far < 0.1, "{what}: {far} pixels off");
    };

    let c = p.clip_mut(lead).unwrap();
    c.anim(Param::X).keys = line(0.0, 0.2);
    c.anim(Param::Rotation).keys = line(10.0, 100.0);
    c.anim(Param::Scale).keys = line(0.5, 2.0);
    let alone = [child, last].map(|id| at(&mut r, &p, id, 40));
    r.follow(&mut p, child, Some(lead), 40);
    r.follow(&mut p, last, Some(child), 40);
    r.follow(&mut p, lead, Some(last), 40);
    assert!(p.clip(lead).unwrap().follow.is_none(), "that would be a circle");
    near(at(&mut r, &p, child, 40), alone[0], "following begins");
    near(at(&mut r, &p, last, 40), alone[1], "over another one");

    let anchor = |p: &Project, t: f64| [p.clip(lead).unwrap().get(Param::X, t) * 1920.0 + 960.0, 540.0];
    let mid = |c: [[f32; 2]; 4]| [(c[0][0] + c[2][0]) / 2.0, (c[0][1] + c[2][1]) / 2.0];
    let way = |a: [f32; 2], b: [f32; 2]| [b[0] - a[0], b[1] - a[1]];
    let (w0, w1) = (way(anchor(&p, 40.0), mid(alone[0])), way(anchor(&p, 80.0), mid(at(&mut r, &p, child, 80))));
    let turned = (w1[1].atan2(w1[0]) - w0[1].atan2(w0[0])).to_degrees();
    let grown = w1[0].hypot(w1[1]) / w0[0].hypot(w0[1]);
    assert!((turned - 45.0).abs() < 0.05 && (grown - 2.0 / 1.25).abs() < 1e-3, "{turned} degrees, {grown} times");

    let part = |r: &mut Renderer, place, size, turn| {
        let mut p = p.clone();
        let f = p.clip_mut(child).unwrap().follow.as_mut().unwrap();
        (f.place, f.size, f.turn) = (place, size, turn);
        at(r, &p, child, 80)
    };
    let (went, was) = (mid(part(&mut r, true, false, false)), mid(alone[0]));
    assert!((went[0] - was[0] - 0.1 * 1920.0).abs() < 0.1 && (went[1] - was[1]).abs() < 0.1, "{was:?} {went:?}");
    let grown = part(&mut r, false, true, false);
    assert!((mid(grown)[0] - was[0]).abs() < 0.1 && ((grown[1][0] - grown[0][0]) / (alone[0][1][0] - alone[0][0][0]) - 1.6).abs() < 1e-3);

    let mut q = Project::default();
    let mut add = |t: usize, start, len, x: f32| {
        let id = q.id();
        while q.tracks.len() <= t {
            q.add_track(TrackKind::Video);
        }
        let mut c = Clip::new(id, text("ab"), start, len);
        c.anim(Param::X).v = x;
        q.tracks[t].clips.push(c);
        id
    };
    let (_, comes, behind) = (add(0, 0, 60, 0.0), add(0, 60, 60, 0.0), add(2, 0, 120, 0.3));
    let c = q.clip_mut(comes).unwrap();
    c.anim(Param::X).keys = [(-20, -0.4), (80, 0.6)].map(|(t, v)| Key { t, v, ease: Ease::Linear }).into();
    c.add_motion(When::Loop, Motion::new(MotionKind::Float, Fps { num: 30, den: 1 }));
    let plain = q.clone();
    q.clip_mut(comes).unwrap().trans = Some(Trans { sits: Sits::Middle, ..Trans::new("to_push", 20) });
    assert_eq!(q.tracks[0].seen(1).0, 50);
    r.follow(&mut q, behind, Some(comes), 60);
    let apart = |r: &mut Renderer, q: &Project, t| {
        let (a, b) = (mid(at(r, q, comes, t)), mid(at(r, q, behind, t)));
        way(a, b)
    };
    let first = apart(&mut r, &q, 60);
    for t in 50..120 {
        let now = apart(&mut r, &q, t);
        assert!((now[0].hypot(now[1]) - first[0].hypot(first[1])).abs() < 0.1, "frame {t}: {first:?} {now:?}");
    }
    assert_eq!(at(&mut r, &q, behind, 10), at(&mut r, &q, behind, 30));
    let mut plain = plain;
    plain.clip_mut(behind).unwrap().follow = q.clip(behind).unwrap().follow;
    for t in 60..120 {
        near(at(&mut r, &plain, behind, t), at(&mut r, &q, behind, t), "the transition of the leader");
    }

    let whole: Vec<_> = (0..100).step_by(7).map(|t| at(&mut r, &p, last, t)).collect();
    let mut q = p.clone();
    q.split(lead, 33).unwrap();
    q.split(child, 50).unwrap();
    for (i, t) in (0..100).step_by(7).enumerate() {
        near(at(&mut r, &q, last, t), whole[i], "a cut in front");
    }
    for gone in [lead, child] {
        let mut q = p.clone();
        q.clip_mut(child).unwrap().anim(Param::X).keys = line(0.3, 0.3);
        let seen = at(&mut r, &q, last, 60);
        let before = q.clone();
        q.delete(&[gone].into(), false);
        r.orphans(&before, &mut q, 60);
        near(at(&mut r, &q, last, 60), seen, "the one in front was deleted");
        assert_eq!(q.clip(last).unwrap().follow.is_none(), gone == child);
    }

    let c = p.clip_mut(lead).unwrap();
    c.add_motion(When::Loop, Motion::new(MotionKind::Tilt, Fps { num: 30, den: 1 }));
    p.clip_mut(child).unwrap().add_effect(EffectKind::find("glow").unwrap());
    p.shutter = 180.0;
    let shot = |r: &mut Renderer, p: &Project, f: i64, size: (u32, u32)| {
        assert!(r.draw(p, f, size, true));
        r.grab(false).read(&gpu).unwrap()
    };
    let first = shot(&mut r, &p, 20, (640, 360));
    for t in [70, 3, 55] {
        shot(&mut r, &p, t, (640, 360));
    }
    assert!(shot(&mut r, &p, 20, (640, 360)) == first && shot(&mut Renderer::new(gpu.clone()), &p, 20, (640, 360)) == first);
    assert!(shot(&mut r, &p, 70, (640, 360)) != first);
}

#[test]
fn animations_as_keys() {
    let natural = (1200.0, 700.0);
    let mut baked = 0;
    for kind in MotionKind::IN.into_iter().chain(MotionKind::LOOP) {
        let round = MotionKind::LOOP.contains(&kind);
        for when in if round { &[When::Loop][..] } else { &[When::In, When::Out] } {
            let mut p = Project::default();
            let mut c = Clip::new(5, Kind::Text(TextStyle::default()), 0, 90);
            *c.moves_mut(*when) = vec![Motion { done: 7, wait: 5, ..Motion::new(kind, p.fps) }];
            c.anim(Param::Rotation).v = 20.0;
            c.anim(Param::AnchorX).v = 0.4;
            c.anim(Param::X).keys = vec![Key { t: 0, v: 0.0, ease: Ease::Linear }, Key { t: 80, v: 0.1, ease: Ease::Linear }];
            p.tracks[0].clips.push(c.clone());
            let Some(k) = bake(&p, &c, *when, 0, natural) else { continue };
            baked += 1;
            assert!(When::ALL.iter().all(|w| k.moves(*w).is_empty()));
            let half = if round { 0.0 } else { 0.5 };
            for t in 0..90 {
                let a = place(&c, t as f64, &c.poses(t as f64 - half, 0, p.fps), natural, (1920.0, 1080.0));
                let b = place(&k, t as f64, &[], natural, (1920.0, 1080.0));
                for (a, b) in a.corners().iter().zip(b.corners()) {
                    assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 9.0, "{kind:?} {when:?} frame {t}: {a:?} {b:?}");
                }
                assert!((a.more[0] - b.more[0]).abs() < 0.03, "{kind:?} {when:?} opacity at {t}");
            }
        }
    }
    assert_eq!(baked, 15 * 2 + 18);
    let p = Project::default();
    let mut c = Clip::new(5, Kind::Text(TextStyle::default()), 0, 90);
    (c.anim_in, c.anim_out) = (vec![Motion::new(MotionKind::Slide, p.fps)], vec![Motion::new(MotionKind::Slide, p.fps)]);
    let k = bake(&p, &c, When::In, 0, natural).unwrap();
    assert_eq!(k.params[&Param::X].keys.len(), 2);
    assert_eq!(bake(&p, &k, When::Out, 0, natural).unwrap().params[&Param::X].keys.len(), 4);
}

/// Out on one side and in again on the other one, at the same speed all the way, also when it does not stand in the middle.
#[test]
fn a_ticker_goes_out_and_comes_in_on_the_other_side() {
    let (canvas, natural) = ((640.0, 360.0), (200.0, 40.0));
    let fps = Project::default().fps;
    for side in [Side::Left, Side::Right, Side::Up, Side::Down] {
        let mut c = Clip::new(5, Kind::Text(TextStyle::default()), 0, 400);
        c.anim(Param::X).v = 0.2;
        c.anim_loop = vec![Motion { len: 100, side, ..Motion::new(MotionKind::Ticker, fps) }];
        let axis = (side.vec()[1] != 0.0) as usize;
        let at = |t: i64| {
            let u = place(&c, t as f64, &c.poses(t as f64, 0, fps), natural, canvas);
            let (a, b) = (u.at(0.0, 0.0), u.at(1.0, 1.0));
            [[a[0], b[0]], [a[1], b[1]]][axis]
        };
        let steps: Vec<f32> = (0..100).map(|t| (at(t + 1)[0] - at(t)[0]) * side.vec()[axis]).collect();
        let back: Vec<usize> = (0..100).filter(|t| steps[*t] < 0.0).collect();
        assert_eq!(back.len(), 1, "{side:?}: {steps:?}");
        let speed = steps[0];
        assert!(speed > 1.0 && steps.iter().enumerate().all(|(t, s)| t == back[0] || (s - speed).abs() < 0.01), "{side:?}: {steps:?}");
        let size = [canvas.0, canvas.1][axis];
        let gone = |[a, b]: [f32; 2]| (b - speed).min(size - a - speed) < 0.0;
        assert!(gone(at(back[0] as i64)) && gone(at(back[0] as i64 + 1)), "{side:?}: nobody sees it jump");
        assert_eq!(at(0), at(100));
    }
}

#[test]
fn what_lies_outside_stays_there_without_a_ticker() {
    let (fps, natural, canvas) = (Project::default().fps, (200.0, 100.0), (640.0, 360.0));
    let right = |c: &Clip, t: i64| place(c, t as f64, &c.poses(t as f64, 0, fps), natural, canvas).at(1.0, 1.0)[0];
    let mut c = Clip::new(5, Kind::Text(TextStyle::default()), 0, 200);
    c.anim(Param::X).v = -0.7;
    c.anim_loop = vec![Motion { len: 100, ..Motion::new(MotionKind::Pulse, fps) }];
    assert!((0..100).all(|t| right(&c, t) < 0.0));
    // easing that goes back a little before it starts
    c.anim(Param::X).v = -0.6;
    let ease = Ease::Curve(Curve::Back, Dir::In);
    c.anim_loop = vec![Motion { len: 100, side: Side::Left, ease, ..Motion::new(MotionKind::Ticker, fps) }];
    let jumps = (0..100).filter(|t| (right(&c, t + 1) - right(&c, *t)).abs() > 300.0).count();
    assert_eq!(jumps, 1);
}

#[test]
fn proxies_look_like_the_source() {
    let d = dir("proxylook");
    let gpu = Gpu::headless().unwrap();
    // only filters that are in our own small ffmpeg, Windows is tested with that
    let bar = |every: u32| format!("'191*mod(floor(X*8/W/{every}),2)'");
    let bars = |size: &str| format!("color=s={size}:r=30:d=0.5,format=gbrp,geq=r={}:g={}:b={}", bar(1), bar(2), bar(4));
    let x264 = ["-c:v", "libx264", "-qp", "4"];
    let hd = "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,setparams=colorspace=bt709:range=tv";
    let sd = "scale=out_color_matrix=bt601:out_range=tv,format=yuv420p";
    let full = "scale=out_color_matrix=bt709:out_range=pc,format=yuvj420p,setparams=colorspace=bt709:range=pc";
    let hdr = "scale=out_color_matrix=bt2020:out_range=tv,format=yuv420p10le,setparams=colorspace=bt2020nc:color_primaries=bt2020:color_trc=smpte2084:range=tv";
    for (name, size, vf) in
        [("hd.mp4", "1280x720", hd), ("sd.mp4", "640x360", sd), ("full.mp4", "1280x720", full), ("hdr.mp4", "1280x720", hdr)]
    {
        // our own x264 has no 10 bit
        let codec: &[&str] = if name == "hdr.mp4" { &["-c:v", "libsvtav1", "-crf", "8"] } else { &x264 };
        make(&[&["-f", "lavfi", "-i", &bars(size), "-vf", vf], codec].concat(), &d.join(name));
    }
    let hd = d.join("hd.mp4").to_string_lossy().into_owned();
    make(&["-display_rotation", "90", "-i", &hd, "-c", "copy"], &d.join("turned.mp4"));

    for name in ["hd.mp4", "sd.mp4", "full.mp4", "hdr.mp4", "turned.mp4"] {
        let mut p = Project { w: 320, h: 180, ..Default::default() };
        if name == "turned.mp4" {
            (p.w, p.h) = (180, 320);
        }
        put(&mut p, 0, &d.join(name), 0, 10, 0);
        let m = p.media[0].clone();
        assert_eq!((m.hdr, m.h > m.w), (name == "hdr.mp4", name == "turned.mp4"), "{name}");
        if name != "turned.mp4" {
            let small = &crate::media::reel(&m, 0.0, 12.0)[0];
            let mut r = Renderer::new(gpu.clone());
            assert!(r.draw(&p, 1, (320, 180), true));
            let real = r.grab(false).read(&gpu).unwrap();
            for x in (20..320).step_by(40) {
                let i = (90 * 320 + x) * 4;
                assert!(
                    real[i..i + 3].iter().zip(&small.data[i..]).all(|(a, b)| a.abs_diff(*b) <= 6),
                    "{name} at {x}: {:?}",
                    &small.data[i..i + 3]
                );
            }
        }
        let mut r = Renderer::new(gpu.clone());
        r.pool.use_proxies(&proxies(&p.media), false);
        let [real, small] = [true, false].map(|wait| {
            r.pool.step = if wait { 0 } else { -1 };
            while !r.draw(&p, 5, (p.w, p.h), wait) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            r.grab(false).read(&gpu).unwrap()
        });
        assert!(real != small, "{name}: this is no proxy");
        assert!(real.iter().any(|v| *v < 60) && real.iter().enumerate().any(|(i, v)| i % 4 < 3 && *v > 100), "{name}: nothing to see");
        let at = |px: &[u8], x: usize, y: usize| [0, 1, 2].map(|i| px[(y * p.w as usize + x) * 4 + i]);
        let mut spots = 0;
        for (x, y) in (4..p.w as usize - 4).step_by(7).flat_map(|x| (4..p.h as usize - 4).step_by(7).map(move |y| (x, y))) {
            let a = at(&real, x, y);
            // the encoder leaves a step or two of noise in even areas
            let flat = |(dx, dy): (i32, i32)| {
                let o = at(&real, (x as i32 + dx) as usize, (y as i32 + dy) as usize);
                o.iter().zip(a).all(|(o, a)| o.abs_diff(a) <= 2)
            };
            if [(-4, 0), (4, 0), (0, -4), (0, 4)].into_iter().all(flat) {
                let b = at(&small, x, y);
                assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 5), "{name} at {x},{y}: {b:?} instead of {a:?}");
                spots += 1;
            }
        }
        assert!(spots > 300, "{name}: {spots}");
        std::fs::remove_file(proxy_file(&m)).unwrap();
    }
    clear(&d);
}

/// what a blend mode does to one pixel, below and top from 0 to 1. Not shared with the shader.
fn mixed(mode: Blend, b: [f32; 3], s: [f32; 3]) -> [f32; 3] {
    let each = |f: &dyn Fn(f32, f32) -> f32| [0, 1, 2].map(|i| f(b[i], s[i]).clamp(0.0, 1.0));
    let lum = |c: [f32; 3]| 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
    let top = |c: [f32; 3]| c[0].max(c[1]).max(c[2]);
    let low = |c: [f32; 3]| c[0].min(c[1]).min(c[2]);
    let set_lum = |c: [f32; 3], l: f32| {
        let c = c.map(|x| x + l - lum(c));
        let (n, x) = (low(c), top(c));
        let c = if n < 0.0 { c.map(|v| l + (v - l) * l / (l - n)) } else { c };
        if x > 1.0 { c.map(|v| l + (v - l) * (1.0 - l) / (x - l)) } else { c }
    };
    let set_sat = |c: [f32; 3], s: f32| if top(c) > low(c) { c.map(|v| (v - low(c)) / (top(c) - low(c)) * s) } else { [0.0; 3] };
    let burn = |b: f32, s: f32| if b >= 1.0 { 1.0 } else { 1.0 - ((1.0 - b) / s).min(1.0) };
    let dodge = |b: f32, s: f32| if b <= 0.0 { 0.0 } else { (b / (1.0 - s)).min(1.0) };
    let screen = |b: f32, s: f32| 1.0 - (1.0 - b) * (1.0 - s);
    let hard = |b: f32, s: f32| if s <= 0.5 { b * 2.0 * s } else { screen(b, 2.0 * s - 1.0) };
    match mode {
        Blend::Normal => s,
        Blend::Darken => each(&f32::min),
        Blend::Multiply => each(&|b, s| b * s),
        Blend::ColourBurn => each(&burn),
        Blend::LinearBurn => each(&|b, s| b + s - 1.0),
        Blend::Lighten => each(&f32::max),
        Blend::Screen => each(&screen),
        Blend::ColourDodge => each(&dodge),
        Blend::Add => each(&|b, s| b + s),
        Blend::Overlay => each(&|b, s| hard(s, b)),
        Blend::HardLight => each(&hard),
        Blend::SoftLight => each(&|b, s| {
            let d = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() };
            if s <= 0.5 { b - (1.0 - 2.0 * s) * b * (1.0 - b) } else { b + (2.0 * s - 1.0) * (d - b) }
        }),
        Blend::VividLight => each(&|b, s| if s <= 0.5 { burn(b, 2.0 * s) } else { dodge(b, 2.0 * s - 1.0) }),
        Blend::LinearLight => each(&|b, s| b + 2.0 * s - 1.0),
        Blend::PinLight => each(&|b, s| if s <= 0.5 { b.min(2.0 * s) } else { b.max(2.0 * s - 1.0) }),
        Blend::HardMix => each(&|b, s| (b + s >= 1.0) as u8 as f32),
        Blend::Difference => each(&|b, s| (b - s).abs()),
        Blend::Exclusion => each(&|b, s| b + s - 2.0 * b * s),
        Blend::Subtract => each(&|b, s| b - s),
        Blend::Divide => each(&|b, s| if s > 0.0 { b / s } else { (b > 0.0) as u8 as f32 }),
        Blend::Hue => set_lum(set_sat(s, top(b) - low(b)), lum(b)),
        Blend::Saturation => set_lum(set_sat(b, top(s) - low(s)), lum(b)),
        Blend::Colour => set_lum(s, lum(b)),
        Blend::Luminosity => set_lum(b, lum(s)),
    }
}

#[test]
fn blend_modes() {
    let d = dir("blend");
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let mut shot = |p: &Project| {
        assert!(r.draw(p, 3, (p.w, p.h), true));
        r.grab(false).read(&gpu).unwrap()
    };
    let (a, b) = (d.join("a.png"), d.join("b.png"));
    let picture = |f: &std::path::Path, rgb: &str| {
        let filter = format!("color=black:s=128x72,format=rgb24,geq={rgb}");
        make(&["-f", "lavfi", "-i", &filter, "-frames:v", "1", "-pix_fmt", "rgb24"], f);
    };
    picture(&a, "r='X*2':g='Y*3.55':b='255-X*2'");
    picture(&b, "r='mod(X*13+Y*7,256)':g='mod(X*5+Y*29,256)':b='mod(X*3+Y*41,256)'");
    let mut p = Project { w: 128, h: 72, magnetic: false, ..Default::default() };
    put(&mut p, 0, &a, 0, 30, 0);
    let below = shot(&p);
    let mut q = Project { w: 128, h: 72, magnetic: false, ..Default::default() };
    put(&mut q, 0, &b, 0, 30, 0);
    let top = shot(&q);
    p.add_track(TrackKind::Video);
    let t = p.tracks.len() - 1;
    let id = put(&mut p, t, &b, 0, 30, 0);
    let all: Vec<Blend> = Blend::GROUPS.iter().flat_map(|g| g.iter().map(|b| b.0)).collect();
    assert_eq!(all.len(), 24);
    for mode in all {
        for opacity in [1.0, 0.4] {
            let c = p.clip_mut(id).unwrap();
            c.blend = mode;
            c.anim(Param::Opacity).v = opacity;
            let got = shot(&p);
            for i in (0..got.len()).step_by(4) {
                let of = |v: &[u8]| [0, 1, 2].map(|k| v[i + k] as f32 / 255.0);
                let (b, s) = (of(&below), of(&top));
                let strong = |c: [f32; 3]| c.iter().copied().fold(0.0, f32::max) - c.iter().copied().fold(1.0, f32::min);
                let off = if mode == Blend::Hue { 2.0 + 1.5 * strong(b) / strong(s).max(0.003) } else { 2.0 };
                let near = [-0.5, 0.0, 0.5].map(|d| mixed(mode, b, s.map(|x| (x + d / 255.0).clamp(0.0, 1.0))));
                for k in 0..3 {
                    let to = |x: f32| (b[k] + (x - b[k]) * opacity) * 255.0;
                    let (low, high) = near.iter().fold((f32::MAX, f32::MIN), |r, n| (r.0.min(to(n[k])), r.1.max(to(n[k]))));
                    let got = got[i + k] as f32;
                    assert!(got > low - off && got < high + off, "{mode:?} at {opacity}: {b:?} and {s:?} made {got}, not {low} to {high}");
                }
            }
        }
    }
    crate::media::tests::clear(&d);
}

/// a picture over the whole canvas, and a text on top
fn scene(d: &std::path::Path) -> (Project, [Id; 2]) {
    let back = d.join("back.png");
    make(
        &["-f", "lavfi", "-i", "testsrc2=s=1920x1080", "-vf", "scale=160:90,scale=1920:1080", "-frames:v", "1", "-pix_fmt", "rgb24"],
        &back,
    );
    let mut p = Project { w: 1920, h: 1080, magnetic: false, ..Default::default() };
    let video = put(&mut p, 0, &back, 0, 60, 0);
    let text = p.id();
    let style = TextStyle { text: "Effects".into(), size: 260.0, ..Default::default() };
    p.place(TrackKind::Video, Clip::new(text, Kind::Text(style), 0, 60));
    (p, [video, text])
}

#[test]
fn effects_1() {
    effects(0);
}
#[test]
fn effects_2() {
    effects(1);
}
#[test]
fn effects_3() {
    effects(2);
}
fn effects(part: usize) {
    let d = dir(&format!("effects{part}"));
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let shot = |r: &mut Renderer, p: &Project, f: i64, size: (u32, u32)| {
        assert!(r.draw(p, f, size, true));
        r.grab(false).read(&gpu).unwrap()
    };
    let (small, big) = ((640, 360), (1920, 1080));
    let (mut p, [back, text]) = scene(&d);
    let mut c = Clip { id: p.id(), flip_h: true, ..p.clip(back).unwrap().clone() };
    c.anim(Param::Scale).v = 0.6;
    c.anim(Param::Y).v = -0.1;
    let ids = [c.id, text];
    p.place(TrackKind::Video, c);
    p.tracks.swap(2, 3);
    let calm = shot(&mut r, &p, 9, small);
    let begun = shot(&mut r, &p, 1, small);
    let mut wrong = vec![];
    for kind in EffectKind::all().skip(part).step_by(3) {
        // what strikes with the first frame can be over at the ninth
        let (at, rest) = if kind.values.iter().any(|v| v.key == "hits") { (1, &begun) } else { (9, &calm) };
        if let Err(e) = r.chain.load(&gpu, kind) {
            panic!("{}: {e}", kind.key);
        }
        for id in ids {
            if kind.group == "Remove background" && id == text {
                continue;
            }
            let mut p = p.clone();
            let c = p.clip_mut(id).unwrap();
            c.add_effect(kind);
            grade_tests::touch(&mut c.effects[0]);
            let a = shot(&mut r, &p, at, small);
            let moved = far(&a, rest, 640, 1);
            let still = kind.looks_back() || kind.knows_footage() || kind.finds_people() || kind.key == MOSH;
            assert!(moved > 0.02 || id == text || still, "{} does nothing: {moved}", kind.key);
            assert!(shot(&mut r, &p, at, small) == a, "{} is different every time", kind.key);
            let apart = far(&shot(&mut r, &p, at, big), &a, 640, 3);
            println!("{} at another size: {apart:.2}", kind.key);
            if apart >= 5.0 {
                wrong.push(format!("{} looks different at another size: {apart}", kind.key));
            }
            let mix = p.clip(id).unwrap().effects[0].slot("mix", 0).unwrap();
            p.clip_mut(id).unwrap().anim_mut(mix).unwrap().v = 0.5;
            let half = shot(&mut r, &p, at, small);
            let half = far(&half, rest, 640, 1);
            if (half - moved / 2.0).abs() >= moved * 0.1 + 0.1 {
                wrong.push(format!("{} at half: {half} of {moved}", kind.key));
            }
            p.clip_mut(id).unwrap().anim_mut(mix).unwrap().v = 0.0;
            assert!(shot(&mut r, &p, at, small) == *rest, "{} at 0", kind.key);
            let c = p.clip_mut(id).unwrap();
            c.anim_mut(mix).unwrap().v = 1.0;
            c.effects[0].off = true;
            assert!(shot(&mut r, &p, at, small) == *rest, "{} switched off", kind.key);
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    crate::media::tests::clear(&d);
}

#[test]
fn effect_stacks() {
    let d = dir("stacks");
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let size = (640, 360);
    let shot = |r: &mut Renderer, p: &Project, f: i64| {
        assert!(r.draw(p, f, size, true));
        r.grab(false).read(&gpu).unwrap()
    };
    let px = |v: &[u8], x: usize, y: usize| [0, 1, 2].map(|i| v[(y * 640 + x) * 4 + i]);
    let (p, [video, text]) = scene(&d);
    let find = |k: &str| EffectKind::find(k).unwrap();
    let with = |id: Id, kinds: &[&str]| {
        let mut p = p.clone();
        kinds.iter().for_each(|k| _ = p.clip_mut(id).unwrap().add_effect(find(k)));
        p
    };
    let plain = shot(&mut r, &p, 9);
    assert_eq!(r.chain.shelf.len(), 0, "without effects nothing goes a longer way");

    // the order counts
    let a = shot(&mut r, &with(video, &["pixelate", "blur"]), 9);
    let b = shot(&mut r, &with(video, &["blur", "pixelate"]), 9);
    assert!(far(&a, &b, 640, 1) > 1.0);

    let mut q = with(video, &["vignette"]);
    let c = q.clip_mut(video).unwrap();
    let e = c.effects[0].clone();
    for (key, v) in [("amount", 1.0), ("size", 0.0), ("soft", 0.0)] {
        c.anim_mut(e.slot(key, 0).unwrap()).unwrap().v = v;
    }
    for (s, (from, to)) in e.slot("colour", 0).unwrap().parts().into_iter().zip([(1.0, 0.0), (0.0, 0.0), (0.0, 1.0), (1.0, 1.0)]) {
        c.anim_mut(s).unwrap().keys = vec![Key { t: 0, v: from, ease: Ease::Linear }, Key { t: 20, v: to, ease: Ease::Linear }];
    }
    for (t, want) in [(0, [255, 0, 0]), (10, [128, 0, 128]), (20, [0, 0, 255])] {
        let got = px(&shot(&mut r, &q, t), 5, 5);
        assert!(got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 2), "{got:?} at {t}");
    }

    // crop comes before effects: the pixels next to the cut do not know what was there.
    let mut q = with(video, &["blur"]);
    q.tracks.pop();
    q.clip_mut(video).unwrap().anim(Param::CropL).v = 0.5;
    let s = shot(&mut r, &q, 9);
    assert_eq!(px(&s, 317, 100), [0; 3]);
    assert!(px(&s, 321, 100).iter().map(|x| *x as u32).sum::<u32>() > 60);

    let mut q = with(text, &["outline", "shadow"]);
    q.clip_mut(text).unwrap().anim(Param::Rotation).v = 30.0;
    assert!(far(&shot(&mut r, &q, 9), &plain, 640, 1) > 2.0);

    let q = with(video, &["grain"]);
    let mut cut = q.clone();
    cut.split(video, 20).unwrap();
    for f in [10, 20, 33] {
        assert!(shot(&mut r, &q, f) == shot(&mut r, &cut, f), "grain jumps at the cut, frame {f}");
    }
    assert!(shot(&mut r, &q, 10) != shot(&mut r, &q, 11), "grain moves");

    let mut q = with(text, &["glow"]);
    let fps = q.fps;
    let c = q.clip_mut(text).unwrap();
    (c.blend, c.anim_in) = (Blend::Screen, vec![Motion::new(MotionKind::LettersGather, fps)]);
    assert!(far(&shot(&mut r, &q, 9), &plain, 640, 1) > 0.5);

    let half = |c: &mut Clip, of: Id| {
        let at = c.add_mask(of, Form::Half, [16.0 / 9.0, 1.0]).unwrap();
        let angle = c.mask(at).unwrap().slot(of, "angle", 0).unwrap();
        c.anim_mut(angle).unwrap().v = 90.0;
    };
    let mut q = p.clone();
    q.tracks.pop();
    let whole = shot(&mut r, &q, 9);
    let c = q.clip_mut(video).unwrap();
    half(c, 0);
    let s = shot(&mut r, &q, 9);
    assert_eq!((px(&s, 100, 100), px(&s, 319, 100)), ([0; 3], [0; 3]));
    let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 1);
    assert!((320..640).all(|x| near(px(&s, x, 100), px(&whole, x, 100))));
    let c = q.clip_mut(video).unwrap();
    c.masks.clear();
    let id = c.add_effect(find("pixelate"));
    let all = shot(&mut r, &q, 9);
    half(q.clip_mut(video).unwrap(), id);
    let s = shot(&mut r, &q, 9);
    assert!((0..360).all(|y| near(px(&s, 20, y), px(&whole, 20, y)) && near(px(&s, 620, y), px(&all, 620, y))));

    let c = q.clip(video).unwrap().clone();
    q.clip_mut(video).unwrap().effects.clear();
    shot(&mut r, &q, 9);
    let scene = Scene {
        rect: [0.0, 0.0, 1.0, 1.0],
        all: [0.0, 0.0, 1.0, 1.0],
        unit: 360.0,
        solid: true,
        time: 0.0,
        frame: 0,
        seed: 1,
        clip: video,
        turn: [1.0; 4],
    };
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    let (target, masks) = (r.target.clone(), Masks::new());
    let out = r.chain.run(&gpu, &mut enc, &target, &c.effects_at(9.0), scene, &masks).unwrap();
    gpu.submit(enc);
    assert_eq!((out.width(), out.height()), size);
    r.chain.shelf.give(out);

    let mut q = with(video, &["blur", "glow", "shadow"]);
    let a = q.clip_mut(video).unwrap().anim(Param::Scale);
    a.keys = vec![Key { t: 0, v: 0.1, ease: Ease::Linear }, Key { t: 59, v: 6.0, ease: Ease::Linear }];
    let most = (0..60)
        .map(|f| {
            shot(&mut r, &q, f);
            r.chain.shelf.len()
        })
        .max();
    assert!(most < Some(80), "{most:?} textures");
    for _ in 0..10 {
        shot(&mut r, &p, 9);
    }
    assert_eq!(r.chain.shelf.len(), 0);
    crate::media::tests::clear(&d);
}

/// Draws every effect as it is when added, to look at: `SHEET=photo.jpg cargo test sheet -- --ignored`, then shots/effects-*.png.
/// `ONLY="outline width=0.03 side=2"` draws one of them, with these values.
#[test]
#[ignore]
fn sheet_of_effects() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let photo = std::path::PathBuf::from(std::env::var("SHEET").expect("SHEET=a picture or video"));
    let only = std::env::var("ONLY").ok();
    let mut p = Project { w: 1920, h: 1080, magnetic: false, ..Default::default() };
    p.tracks.clear();
    (0..3).for_each(|_| _ = p.add_track(TrackKind::Video));
    put(&mut p, 0, &photo, 0, 60, 0);
    let small = put(&mut p, 1, &photo, 0, 60, 0);
    let style = TextStyle { text: "Night drive".into(), size: 190.0, ..Default::default() };
    let text = p.id();
    p.tracks[2].clips.push(Clip::new(text, Kind::Text(style), 0, 60));
    let c = p.clip_mut(small).unwrap();
    c.anim(Param::Scale).v = 0.45;
    (c.anim(Param::X).v, c.anim(Param::Y).v) = (0.22, -0.2);
    c.anim(Param::Rotation).v = 6.0;
    p.clip_mut(text).unwrap().anim(Param::Y).v = 0.25;
    let ids: Vec<Id> = p.tracks.iter().map(|t| t.clips[0].id).collect();

    let mut shots: Vec<(String, Project)> = vec![("nothing".into(), p.clone())];
    for k in EffectKind::all().filter(|k| only.as_ref().is_none_or(|o| o.split(' ').next() == Some(k.key))) {
        let mut a = p.clone();
        a.tracks.truncate(1);
        let mut b = p.clone();
        a.clip_mut(ids[0]).unwrap().add_effect(k);
        ids[1..].iter().for_each(|id| _ = b.clip_mut(*id).unwrap().add_effect(k));
        for c in a.tracks.iter_mut().chain(&mut b.tracks).flat_map(|t| &mut t.clips).filter(|c| !c.effects.is_empty()) {
            for (key, v) in only.iter().flat_map(|o| o.split(' ')).filter_map(|s| s.split_once('=')) {
                let slot = c.effects[0].slot(key, 0).unwrap();
                c.anim_mut(slot).unwrap().v = v.parse().unwrap();
            }
        }
        shots.extend([(k.key.to_string(), a), (format!("{} b", k.key), b)]);
    }
    let size = (960, 540);
    std::fs::create_dir_all("shots").unwrap();
    for (name, p) in shots {
        assert!(r.draw(&p, 9, size, true));
        let raw = std::env::temp_dir().join(format!("rustcut-sheet-{}", std::process::id()));
        std::fs::write(&raw, r.grab(false).read(&gpu).unwrap()).unwrap();
        let file = std::path::PathBuf::from(format!("shots/effects-{}.png", name.replace(' ', "-")));
        make(&["-f", "rawvideo", "-pix_fmt", "rgba", "-s", "960x540", "-i", raw.to_str().unwrap(), "-pix_fmt", "rgb24"], &file);
        std::fs::remove_file(raw).unwrap();
    }
}

/// Three moments of every new effect on several files next to each other: `SHEET="a.mp4 b.mp4" AT="0 10 25" cargo test moments_of_effects
/// -- --ignored`, then shots/moments-*.png. `ONLY="shake hits=2;flash"` draws these, with values.
#[test]
#[ignore]
fn moments_of_effects() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let of = |key: &str, other: &str| std::env::var(key).unwrap_or(other.into());
    let at: Vec<i64> = of("AT", "0 10 25").split(' ').map(|f| f.parse().unwrap()).collect();
    let mut p = Project { w: 1920, h: 1080, magnetic: false, ..Default::default() };
    let files: Vec<_> = of("SHEET", "").split(' ').map(std::path::PathBuf::from).collect();
    let clips: Vec<Id> = files.iter().enumerate().map(|(i, f)| put(&mut p, 0, f, i as i64 * 60, 60, 0)).collect();
    let only = of("ONLY", "");
    let all: Vec<String> = match only.as_str() {
        "" => EffectKind::all().map(|k| k.key.to_string()).collect(),
        some => some.split(';').map(str::to_string).collect(),
    };
    let size = (of("WIDE", "640").parse().unwrap(), of("WIDE", "640").parse::<u32>().unwrap() * 9 / 16);
    std::fs::create_dir_all("shots").unwrap();
    for one in all {
        let mut p = p.clone();
        let mut raw = vec![];
        for id in &clips {
            let c = p.clip_mut(*id).unwrap();
            for part in one.split('+') {
                let mut words = part.split(' ');
                let id = c.add_effect(EffectKind::find(words.next().unwrap()).unwrap());
                for (key, v) in words.filter_map(|w| w.split_once('=')) {
                    let slot = c.effect(id).unwrap().slot(key, 0).unwrap();
                    c.anim_mut(slot).unwrap().v = v.parse().unwrap();
                }
            }
            let start = c.start;
            for f in &at {
                assert!(r.draw(&p, start + f, size, true));
                raw.extend(r.grab(false).read(&gpu).unwrap());
            }
        }
        let file = std::env::temp_dir().join(format!("rustcut-moments-{}", std::process::id()));
        std::fs::write(&file, raw).unwrap();
        let out = std::path::PathBuf::from(format!("shots/moments-{}.png", one.replace([' ', '+', '='], "-")));
        let (s, tile) = (format!("{}x{}", size.0, size.1), format!("tile={}x{}:padding=4", at.len(), clips.len()));
        make(&["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &s, "-i", file.to_str().unwrap(), "-vf", &tile, "-pix_fmt", "rgb24"], &out);
        std::fs::remove_file(file).unwrap();
    }
}

/// The Colour effect against known values.
#[test]
fn colour_in_numbers() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let data: Vec<u8> = (0..256 * 64)
        .flat_map(|i| {
            let (x, y) = ((i % 256) as u8, i / 256);
            if y < 32 { [x, (y * 8) as u8, 255 - x, 255] } else { [x, x, x, 255] }
        })
        .collect();
    let pic = std::sync::Arc::new(crate::media::Frame { w: 256, h: 64, rgba: true, data });
    let mut draw = |values: &[(&str, f32)]| {
        let mut c = Clip::new(1, Kind::Text(TextStyle::default()), 0, 1);
        let id = c.add_effect(EffectKind::find("colour").unwrap());
        for (key, v) in values {
            let slot = c.effect(id).unwrap().slot(key, 0).unwrap();
            c.anim_mut(slot).unwrap().v = *v;
        }
        r.effect_picture(std::slice::from_ref(&pic), 0, &c.effects_at(0.0), 0.0).data
    };
    let grey = |d: &[u8], x: usize| [0, 1, 2].map(|i| d[(48 * 256 + x) * 4 + i]);
    let off = draw(&[]).iter().zip(draw(&[("mix", 0.0), ("exposure", 2.0)])).map(|(a, b)| a.abs_diff(b)).max().unwrap();
    assert!(off <= 1, "as it is when added it changes something: {off}");

    let light = |v: u8| (v as f64 / 255.0).powf(2.4);
    let up = draw(&[("exposure", 1.0)]);
    for x in [60, 90, 120, 160, 190] {
        let want = x as f32 * 2f32.powf(1.0 / 2.4);
        assert!((grey(&up, x)[0] as f32 - want).abs() <= 2.0, "{x} became {} and not {want}", grey(&up, x)[0]);
    }
    let bw = draw(&[("saturation", -1.0)]);
    assert!(bw.chunks(4).all(|p| p[0] == p[1] && p[1] == p[2]));
    let turned = draw(&[("negative", 1.0)]);
    assert!((0..256).all(|x| grey(&turned, x)[0].abs_diff(255 - x as u8) <= 2));

    let [red, green, blue] = grey(&draw(&[("temperature", 0.5)]), 120).map(|v| v as i32);
    assert!(red > green + 8 && green > blue + 8, "{red} {green} {blue}");
    let l = 0.2126 * light(red as u8) + 0.7152 * light(green as u8) + 0.0722 * light(blue as u8);
    assert!((l / light(120) - 1.0).abs() < 0.05);
    let two = draw(&[("tone_dark", 1.0), ("tone_light", 1.0)]);
    let ends = [(0, [13, 64, 77]), (255, [255, 191, 115])];
    assert!(ends.iter().all(|(x, want)| grey(&two, *x).iter().zip(want).all(|(a, b)| a.abs_diff(*b) <= 2)));

    for key in ["contrast", "highlights", "shadows", "exposure", "fade", "tone_dark", "tone_light"] {
        for v in [-1.0, -0.5, 0.5, 1.0] {
            let d = draw(&[(key, v)]);
            let l: Vec<f32> =
                (0..256).map(|x| grey(&d, x)).map(|[r, g, b]| 0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32).collect();
            assert!(l.windows(2).all(|w| w[1] > w[0] - 2.1), "{key} at {v} goes back");
            assert!(l[8..].windows(2).all(|w| w[1] < w[0] + 9.0), "{key} at {v} has a step");
        }
    }

    let mut p = Project::default();
    p.tracks[0].clips.push(Clip::new(1, Kind::Text(TextStyle { size: 300.0, ..Default::default() }), 0, 60));
    let mut shot = |p: &Project| {
        assert!(r.draw(p, 3, (640, 360), true));
        r.grab(false).read(&gpu).unwrap()
    };
    let id = p.tracks[0].clips[0].add_effect(EffectKind::find("colour").unwrap());
    let before = shot(&p);
    assert!(before.chunks(4).any(|p| (60..200).contains(&p[0])), "there are soft edges");
    let c = &mut p.tracks[0].clips[0];
    for (key, v) in [("fade", 1.0), ("tone_dark", 1.0), ("contrast", 0.8), ("shadows", 1.0)] {
        let slot = c.effect(id).unwrap().slot(key, 0).unwrap();
        c.anim_mut(slot).unwrap().v = v;
    }
    let off = shot(&p).iter().zip(&before).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    assert!(off <= 2, "{off}");
}

#[test]
fn a_title_stays_as_sharp_with_an_effect() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    for (words, size) in ["Your title", "Hi", "Dunes"].into_iter().flat_map(|w| (40..320).step_by(17).map(move |s| (w, s))) {
        let mut p = Project::default();
        let style = TextStyle { text: words.into(), size: size as f32, ..Default::default() };
        p.tracks[0].clips.push(Clip::new(1, Kind::Text(style), 0, 60));
        let id = p.tracks[0].clips[0].add_effect(EffectKind::find("colour").unwrap());
        let mut shot = |p: &Project| {
            assert!(r.draw(p, 3, (640, 360), true));
            r.grab(false).read(&gpu).unwrap()
        };
        let before = shot(&p);
        let c = &mut p.tracks[0].clips[0];
        let slot = c.effect(id).unwrap().slot("contrast", 0).unwrap();
        c.anim_mut(slot).unwrap().v = 0.8;
        let off = shot(&p).iter().zip(&before).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(off <= 2, "{words} at {size}: {off}");
    }
}

/// A clip four times as large as the canvas has to look like the same clip on a canvas four times as large.
#[test]
fn a_clip_zoomed_in_far_stays_sharp() {
    const W: usize = 960;
    const H: usize = 540;
    let d = dir("zoomed");
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    // a fine pattern, but not so fine that a picture of half the size depends on where it begins
    let (f, raw) = (d.join("photo.png"), d.join("photo.raw"));
    let noise = |x: usize, y: usize| (((x / 4 * 7919 + y / 4 * 104729) as u32).wrapping_mul(2654435761) >> 25) as u8;
    let pixel = |i: usize| [i % (4 * W) / 30, i / (4 * W) / 17, 64].map(|c| c as u8 + noise(i % (4 * W), i / (4 * W)));
    std::fs::write(&raw, (0..16 * W * H).flat_map(pixel).collect::<Vec<u8>>()).unwrap();
    let size = format!("{}x{}", 4 * W, 4 * H);
    make(&["-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &size, "-i", raw.to_str().unwrap(), "-frames:v", "1"], &f);
    let mut p = Project { w: W as u32, h: H as u32, ..Default::default() };
    let id = put(&mut p, 0, &f, 0, 30, 0);
    let mut shot = |p: &Project, k: usize| {
        assert!(r.draw(p, 9, ((W * k) as u32, (H * k) as u32), true));
        r.grab(false).read(&gpu).unwrap()
    };
    let only = std::env::var("ONLY").unwrap_or_default();
    let mut wrong = vec![];
    let near = |k: &&'static EffectKind| if only.is_empty() { EffectNow::plain(k).reach().is_some() } else { k.key.contains(&only) };
    for (i, kind) in EffectKind::all().filter(near).enumerate() {
        let c = p.clip_mut(id).unwrap();
        // the light of a glow depends a little on where its pictures of half the size begin, and room around a mask moves that
        c.masks = if i % 2 == 1 && kind.key != "glow" { vec![Mask::new(1, Form::Star, [16.0 / 9.0, 1.0])] } else { vec![] };
        c.effects.clear();
        c.add_effect(kind);
        grade_tests::touch(&mut c.effects[0]);
        // one that looks very far needs more of the picture than there is room for
        if let Some(v) = kind.values.iter().find(|v| ["radius", "length"].contains(&v.key) && v.default[0] > 0.08) {
            c.effects[0].values.insert(v.key.into(), vec![Anim { v: 0.08, ..Default::default() }]);
        }
        if let Some(v) = kind.values.iter().find(|v| v.key == "detail" && v.length) {
            c.effects[0].values.insert(v.key.into(), vec![Anim { v: v.max, ..Default::default() }]);
        }
        c.params.clear();
        let large = shot(&p, 4);
        let c = p.clip_mut(id).unwrap();
        c.anim(Param::Scale).v = 4.0;
        // 300 and 100 pixels off the middle of the large one
        (c.anim(Param::X).v, c.anim(Param::Y).v) = (300.0 / W as f32, 100.0 / H as f32);
        let small = shot(&p, 1);
        let part = (0..H).flat_map(|y| {
            let from = ((y + H * 3 / 2 - 100) * 4 * W + W * 3 / 2 - 300) * 4;
            &large[from..from + W * 4]
        });
        let off = part.zip(&small).map(|(a, b)| a.abs_diff(*b) as f32).sum::<f32>() / small.len() as f32;
        let fine = small.windows(5).map(|w| w[0].abs_diff(w[4]) as f32).sum::<f32>() / small.len() as f32;
        println!("{}: {off:.2} off, {fine:.2} fine", kind.key);
        if off > 1.0 {
            wrong.push(kind.key);
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
    // the ones that need all of the picture are softer, and that is said
    for (key, scale, soft) in [("colour", 4.0, false), ("mirror", 4.0, true), ("mirror", 1.5, false)] {
        let c = p.clip_mut(id).unwrap();
        c.effects.clear();
        c.add_effect(EffectKind::find(key).unwrap());
        grade_tests::touch(&mut c.effects[0]);
        c.anim(Param::Scale).v = scale;
        assert!(r.draw(&p, 9, (W as u32, H as u32), true));
        assert_eq!(!r.softened.is_empty(), soft, "{key} at {scale}");
    }
    clear(&d);
}

/// Any place, size and crop: the sheet of a clip has all that is seen of it and fits on the card.
#[test]
fn random_sheets_hold_what_is_seen() {
    use super::layout::{Fits, on_canvas, sheet};
    let mut d = fuzz::Dice::new(7);
    let (mut cut, mut none) = (0, 0);
    for n in 0..300_000 {
        let canvas = [(1920.0, 1080.0), (3840.0, 2160.0), (1080.0, 1920.0), (640.0, 360.0), (96.0, 54.0)][d.below(5)];
        let mut x = |low: f32, high: f32| low + (high - low) * d.below(100_001) as f32 / 100_000.0;
        let mut c = Clip::new(1, Kind::Adjust, 0, 10);
        c.anim(Param::Scale).v = 2f32.powf(x(-4.0, 4.0));
        (c.anim(Param::Width).v, c.anim(Param::Height).v) = (x(0.2, 2.0), x(0.2, 2.0));
        (c.anim(Param::X).v, c.anim(Param::Y).v, c.anim(Param::Rotation).v) =
            (x(-2.0, 2.0), x(-2.0, 2.0), x(0.0, 90.0) * x(-1.0, 1.0).round());
        for p in [Param::CropL, Param::CropT, Param::CropR, Param::CropB] {
            // often exactly closed, or nearly
            c.anim(p).v = [0.0, 0.5, 0.4999, x(0.0, 0.6)][(x(0.0, 3.999)) as usize];
        }
        let natural = (canvas.0 * x(0.05, 1.0), canvas.1 * x(0.05, 1.0));
        let mut u = place(&c, 0.0, &[], natural, canvas);
        (u.texel[0], u.texel[1]) = (x(2.0, 6000.0), x(2.0, 6000.0));
        let scale = c.scales(0.0)[0].max(c.scales(0.0)[1]);
        let (room, far, limit) = (x(-0.2, 0.3).max(0.0), x(-0.1, 0.5).max(0.0), [8192, 16384][x(0.0, 1.999) as usize]);
        let seen = on_canvas(&[u]).map(|s| (s, far));
        let get = |seen| sheet(&u, scale, natural, Fits { room, solid: room == 0.0, seen, limit }, |u| vec![u]);
        let (all, part) = (get(None), get(seen));
        let Some(s) = part else {
            none += 1;
            continue;
        };
        assert!(s.size.0.max(s.size.1) <= limit, "{n}: {:?}", s.size);
        // so small as a whole that nothing of it would be left
        let kept = all.as_ref().map_or(0.0, |a| a.kept);
        assert!(s.kept >= kept, "{n}: {} and as a whole {kept}", s.kept);
        assert!((s.size.0 * s.size.1) as f32 <= (canvas.0 * canvas.1) * 4.1 + 1e4, "{n}: {:?} for {canvas:?}", s.size);
        assert!(s.rect.iter().chain(&s.all).all(|v| v.is_finite()), "{n}: {:?}", s.rect);
        cut += all.is_none_or(|a| a.size != s.size) as usize;
        let of = s.part();
        for i in 0..9 {
            let Some([a, b]) = u.find(canvas.0 * (i % 3) as f32 / 2.0, canvas.1 * (i / 3) as f32 / 2.0) else { continue };
            if a > u.crop[0] && a < u.crop[2] && b > u.crop[1] && b < u.crop[3] {
                let slack = [2.0 / (natural.0 * scale * s.kept), 2.0 / (natural.1 * scale * s.kept)];
                let inside = a > of[0] - slack[0] && b > of[1] - slack[1] && a < of[2] + slack[0] && b < of[3] + slack[1];
                assert!(inside, "{n}: {a} {b} is seen and not in {of:?}");
            }
        }
    }
    println!("{cut} cut, {none} with nothing in them");
    assert!(cut > 10_000 && none < 200_000);
}

/// Zooming in quickly takes few textures: those of sizes that are over stay for eight pictures.
#[test]
fn a_zoom_takes_few_textures() {
    let d = dir("zoomsizes");
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let f = d.join("back.png");
    make(&["-f", "lavfi", "-i", "testsrc2=s=1280x720", "-frames:v", "1", "-pix_fmt", "rgb24"], &f);
    let mut p = Project { w: 1280, h: 720, ..Default::default() };
    let id = put(&mut p, 0, &f, 0, 60, 0);
    let c = p.clip_mut(id).unwrap();
    for key in ["colour", "sharpen", "vignette", "glow"] {
        c.add_effect(EffectKind::find(key).unwrap());
    }
    grade_tests::touch(&mut c.effects[0]);
    c.anim(Param::Scale).keys = [(0, 1.0), (30, 10.0)].map(|(t, v)| Key { t, v, ease: Ease::Linear }).into();
    let canvas = 1280 * 720 * 8;
    let most = (0..=30)
        .map(|f| {
            assert!(r.draw(&p, f, (1280, 720), true));
            (r.chain.shelf.bytes() as f32 / canvas as f32, r.chain.shelf.len())
        })
        .fold((0.0f32, 0), |a, b| (a.0.max(b.0), a.1.max(b.1)));
    println!("{:.1} canvases in {} textures at most", most.0, most.1);
    assert!(most.0 < 20.0 && most.1 < 24, "{most:?}");
    clear(&d);
}

/// Draws every look on every file: `SHEET="a.mp4 b.jpg" cargo test sheet_of_looks -- --ignored`, then shots/look-<file>-*.png.
/// `ONLY=noir` draws one of them.
#[test]
#[ignore]
fn sheet_of_looks() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let only = std::env::var("ONLY").ok();
    let files = std::env::var("SHEET").expect("SHEET=pictures or videos");
    std::fs::create_dir_all("shots").unwrap();
    for (n, file) in files.split_whitespace().enumerate() {
        let mut p = Project { w: 1920, h: 1080, magnetic: false, ..Default::default() };
        let id = put(&mut p, 0, std::path::Path::new(file), 0, 24, 0);
        let looks = Look::ALL.iter().filter(|l| only.as_ref().is_none_or(|o| o == l.key));
        for (i, (key, what)) in [("none", vec![])].into_iter().chain(looks.map(|l| (l.key, l.effects()))).enumerate() {
            p.clip_mut(id).unwrap().effects = what;
            assert!(r.draw(&p, 12, (960, 540), true));
            let raw = std::env::temp_dir().join(format!("rustcut-look-{}", std::process::id()));
            std::fs::write(&raw, r.grab(false).read(&gpu).unwrap()).unwrap();
            let to = std::path::PathBuf::from(format!("shots/look-{n}-{i:02}-{key}.png"));
            make(&["-f", "rawvideo", "-pix_fmt", "rgba", "-s", "960x540", "-i", raw.to_str().unwrap(), "-pix_fmt", "rgb24"], &to);
            std::fs::remove_file(raw).unwrap();
        }
    }
}

#[test]
fn a_point_on_the_canvas_leads_back_to_the_picture() {
    let mut c = Clip::new(1, Kind::Text(TextStyle::default()), 0, 60);
    (c.anim(Param::Scale).v, c.anim(Param::X).v, c.anim(Param::Rotation).v) = (0.6, 0.2, 33.0);
    let tilt = Pose { tilt: [30.0, 10.0], shift: [0.1, 0.0], ..Pose::REST };
    let u = place(&c, 0.0, &[tilt], (1600.0, 900.0), (1920.0, 1080.0));
    for (x, y) in [(0.5, 0.5), (0.1, 0.9), (1.2, -0.1)] {
        let at = u.at(x, y);
        let [a, b] = u.find(at[0], at[1]).unwrap();
        assert!((a - x).abs() < 1e-3 && (b - y).abs() < 1e-3, "{x} {y} came back as {a} {b}");
    }
}

#[test]
fn cards_show_the_effect_and_leave_the_player_alone() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let mut p = Project::default();
    p.tracks[0].clips.push(Clip::new(5, Kind::Text(TextStyle { size: 400.0, ..Default::default() }), 0, 60));
    r.draw(&p, 3, (640, 360), true);
    let before = r.grab(false).read(&gpu).unwrap();
    let data = (0..64 * 36).flat_map(|i| [(i % 64 * 4) as u8, 90, 40, 255]).collect();
    let pic = std::sync::Arc::new(crate::media::Frame { w: 64, h: 36, rgba: true, data });
    assert!(r.effect_picture(std::slice::from_ref(&pic), 0, &[], 0.0).data == pic.data);
    let with = |key: &str| {
        let mut c = Clip::new(1, Kind::Text(TextStyle::default()), 0, 1);
        c.add_effect(EffectKind::find(key).unwrap());
        c.effects_at(0.0)
    };
    assert!(far(&r.effect_picture(std::slice::from_ref(&pic), 0, &with("mirror"), 0.0).data, &pic.data, 64, 1) > 10.0);
    let dark = std::sync::Arc::new(crate::media::Frame { w: 64, h: 36, rgba: true, data: vec![0; 64 * 36 * 4] });
    assert!(far(&r.effect_picture(&[dark, pic.clone(), pic.clone()], 2, &with("echo"), 0.0).data, &pic.data, 64, 1) > 10.0);
    let s = r.effect_picture(std::slice::from_ref(&pic), 0, &with("shadow"), 0.0).data;
    assert_eq!(s[..3], [115; 3]);
    assert!(r.grab(false).read(&gpu).unwrap() == before);
}

/// The counter video, and how bright each of its frames comes out at 64 x 36.
fn counted(gpu: &Gpu, f: &std::path::Path) -> Vec<f64> {
    let c = counter("30", 100);
    make(
        &c.iter()
            .map(|s| s.as_str())
            .chain(["-c:v", "libx264", "-qp", "0", "-pix_fmt", "yuv420p", "-color_range", "tv"])
            .collect::<Vec<_>>(),
        f,
    );
    let mut p = Project { w: 64, h: 36, ..Default::default() };
    put(&mut p, 0, f, 0, 100, 0);
    let mut r = Renderer::new(gpu.clone());
    let all: Vec<f64> = (0..100)
        .map(|k| {
            assert!(r.draw(&p, k, (64, 36), true));
            middle(&r.grab(false).read(gpu).unwrap())
        })
        .collect();
    assert!(all.windows(2).all(|w| w[0] <= w[1]), "{all:?}");
    all
}
fn middle(px: &[u8]) -> f64 {
    px[(18 * 64 + 32) * 4] as f64
}

/// every way to play a clip, of a film with 100 frames
fn short_paces(f: &std::path::Path) -> Vec<(&'static str, Project, Id)> {
    let mut all = crate::model::tests::paces();
    for (name, p, id) in &mut all {
        (p.w, p.h) = (64, 36);
        p.media[0] = Media { id: 100, ..crate::media::probe(f).unwrap() };
        let c = p.clip_mut(*id).unwrap();
        c.src_in = 0.5;
        c.ramp.iter_mut().flat_map(|r| &mut r.points).for_each(|p| p.at = (p.at - 20.0) / 4.0 + 0.5);
        c.params.values_mut().flat_map(|a| &mut a.keys).for_each(|k| k.v /= 2.5);
        c.len = if *name == "remap" { 300 } else { (c.run_to(3.0) * 30.0) as i64 };
    }
    all
}

#[test]
fn frames_through_ramps_are_exact() {
    let d = dir("ramps");
    let f = d.join("n.mp4");
    let gpu = Gpu::headless().unwrap();
    let count = counted(&gpu, &f);
    for (name, p, id) in short_paces(&f) {
        let c = p.clip(id).unwrap().clone();
        let mut r = Renderer::new(gpu.clone());
        for k in (0..c.len).chain([c.len / 2, 3, c.len - 1, c.len / 3]) {
            assert!(r.draw(&p, k, (64, 36), true));
            let px = r.grab(false).read(&gpu).unwrap();
            let n = middle(&px);
            let s = c.source_at(k as f64, p.fps) * 30.0;
            let right = [s, s + 0.06].iter().any(|s| n == count[(s.floor() as usize).min(99)]);
            assert!(right, "{name} reverse {} frame {k}: {n} instead of {s}", c.reverse);
            let own = p.picture_at(&c, k).unwrap();
            assert!(n == count[own.min(99) as usize], "{name} reverse {} frame {k}: {n} is not picture {own}", c.reverse);
        }
    }
    crate::media::tests::clear(&d);
}

#[test]
fn proxies_follow_ramps() {
    let d = dir("rampproxy");
    let f = d.join("n.mp4");
    let gpu = Gpu::headless().unwrap();
    let count = counted(&gpu, &f);
    for (name, mut p, id) in short_paces(&f) {
        let c = p.clip(id).unwrap().clone();
        let mut r = Renderer::new(gpu.clone());
        r.pool.use_proxies(&proxies(&p.media), true);
        (p.w, p.h) = (64, 36);
        for (step, k) in (0..c.len).step_by(17).flat_map(|k| [(1, k), (-1, k)]) {
            r.pool.step = step;
            let start = std::time::Instant::now();
            while !r.draw(&p, k, (64, 36), false) {
                assert!(start.elapsed().as_secs() < 20);
            }
            assert!(r.pool.streams.is_empty(), "this is no proxy");
            let v = middle(&r.grab(false).read(&gpu).unwrap());
            let s = (c.source_at(k as f64, p.fps) * 30.0 + 0.03) as usize;
            assert!((v - count[s.min(99)]).abs() <= 3.0, "{name} frame {k} at {step}: {v} instead of {}", count[s.min(99)]);
        }
    }
    clear(&d);
}

#[test]
fn scrubbing_a_ramp_shows_the_right_moment() {
    let d = dir("rampscrub");
    let f = d.join("n.mp4");
    let gpu = Gpu::headless().unwrap();
    let count = counted(&gpu, &f);
    for (name, mut p, id) in short_paces(&f) {
        if !["Montage", "Ramp up", "remap"].contains(&name) {
            continue;
        }
        for how in [Between::Repeat, Between::Flow] {
            p.clip_mut(id).unwrap().between = how;
            let c = p.clip(id).unwrap().clone();
            let mut r = Renderer::new(gpu.clone());
            r.pool.keep = 1 << 26;
            r.pool.use_proxies(&proxies(&p.media), false);
            let right = |r: &mut Renderer, k: i64| {
                let v = middle(&r.grab(false).read(&gpu).unwrap());
                let s = c.source_at(k as f64, p.fps) * 30.0 + 0.03;
                let (a, b) = (count[(s as usize).min(99)], count[(s as usize + 1).min(99)]);
                (a - 3.0..=if how == Between::Flow { b } else { a } + 3.0).contains(&v)
            };
            let mut last = 0;
            for k in (0..c.len).step_by(5).chain((0..c.len).rev().step_by(9)) {
                let start = std::time::Instant::now();
                loop {
                    r.draw(&p, k, (64, 36), false);
                    if right(&mut r, k) {
                        break;
                    }
                    assert!(start.elapsed().as_secs() < 5, "{name} {how:?}: frame {k} shows something else");
                }
                last = k;
            }
            let start = std::time::Instant::now();
            while !r.draw(&p, last, (64, 36), false) {
                assert!(start.elapsed().as_secs() < 20, "{name} {how:?}: the real picture never came");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let shown = r.grab(false).read(&gpu).unwrap();
            let mut e = Renderer::new(gpu.clone());
            assert!(e.draw(&p, last, (64, 36), true));
            assert!(error(&shown, &e.grab(false).read(&gpu).unwrap()) < 0.5, "{name} {how:?}: not what the export makes");
        }
    }
    clear(&d);
}

/// average difference per colour, 0 to 255
pub fn error(a: &[u8], b: &[u8]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / (a.len() as f64 * 0.75)
}

/// a picture that is computed, `at` gives red, green and blue from 0 to 1
pub fn drawn(w: u32, h: u32, at: impl Fn(f32, f32) -> [f32; 3]) -> std::sync::Arc<crate::media::Frame> {
    let px = (0..w * h).flat_map(|i| {
        let [r, g, b] = at((i % w) as f32, (i / w) as f32).map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
        [r, g, b, 255]
    });
    std::sync::Arc::new(crate::media::Frame { w, h, rgba: true, data: px.collect() })
}

/// what the passes make of two pictures
fn halfway(gpu: &Gpu, a: &std::sync::Arc<crate::media::Frame>, b: &std::sync::Arc<crate::media::Frame>, x: f32, how: Between) -> Vec<u8> {
    let passes = between::Passes::new(&gpu.device);
    let mut slot = None;
    passes.make(&gpu, &mut slot, [a, b], x, how);
    let mut r = Renderer::new(gpu.clone());
    r.target = slot.unwrap().out;
    r.grab(false).read(gpu).unwrap()
}

/// smooth hills, every place looks different
fn hills(x: f32, y: f32) -> f32 {
    0.5 + 0.2 * (x * 0.05).sin() * (y * 0.037).cos() + 0.15 * (x * 0.13 + y * 0.11).sin() + 0.1 * (x * 0.31 - y * 0.23).sin()
}

#[test]
fn flow_beats_blending() {
    let gpu = Gpu::headless().unwrap();
    let scene = |t: f32| {
        drawn(640, 360, move |x, y| {
            let (u, v) = (x - 200.0 - 50.0 * t, y - 120.0 - 14.0 * t);
            if (0.0..110.0).contains(&u) && (0.0..110.0).contains(&v) {
                let k = hills(u * 3.0 + 70.0, v * 3.0);
                [k, 0.3, 1.0 - k]
            } else {
                [hills(x + 6.0 * t, y); 3]
            }
        })
    };
    for x in [0.25, 0.5, 0.75] {
        let (a, b, truth) = (scene(0.0), scene(1.0), scene(x));
        let [blend, flow] = [Between::Blend, Between::Flow].map(|how| error(&halfway(&gpu, &a, &b, x, how), &truth.data));
        println!("at {x}: blend {blend:.2}, flow {flow:.2}");
        assert!(flow < blend * 0.35, "at {x}: flow is off by {flow}, blending by {blend}");
    }
    let bars = |t: f32| drawn(640, 360, move |x, _| [0.5 + 0.4 * ((x - 5.0 * t) * 0.2).sin(); 3]);
    let [blend, flow] = [Between::Blend, Between::Flow].map(|how| error(&halfway(&gpu, &bars(0.0), &bars(1.0), 0.5, how), &bars(0.5).data));
    // graphics drivers round differently, 0.46 to 0.54 were seen
    assert!(flow < blend * 0.6, "a pattern that repeats: {flow}, blending {blend}");
    let (a, b) = (scene(0.0), drawn(640, 360, |x, y| [0.9 - 0.3 * (y / 360.0), 0.1 + 0.1 * hills(y, x), 0.05]));
    for (x, want) in [(0.4, &a), (0.6, &b)] {
        assert!(error(&halfway(&gpu, &a, &b, x, Between::Flow), &want.data) < 0.01);
        assert!(error(&halfway(&gpu, &a, &b, x, Between::Blend), &want.data) < 0.01);
    }
}

#[test]
fn slow_motion_in_a_project() {
    let d = dir("slow");
    let gpu = Gpu::headless().unwrap();
    let f = d.join("n.mp4");
    let count = counted(&gpu, &f);
    for how in [Between::Repeat, Between::Blend, Between::Flow] {
        for reverse in [false, true] {
            let mut p = Project { w: 64, h: 36, ..Default::default() };
            let id = put(&mut p, 0, &f, 0, 120, 10);
            let c = p.clip_mut(id).unwrap();
            (c.speed, c.between, c.reverse) = (0.25, how, reverse);
            let c = c.clone();
            let mut r = Renderer::new(gpu.clone());
            for k in (0..40).chain([7, 6, 90]) {
                assert!(r.draw(&p, k, (64, 36), true));
                let px = r.grab(false).read(&gpu).unwrap();
                let s = c.source_at(k as f64, p.fps) * 30.0;
                let i = (s + 0.03).floor();
                let x = if how == Between::Repeat { 0.0 } else { (s - i).max(0.0) };
                let want = count[i as usize] * (1.0 - x) + count[i as usize + 1] * x;
                assert!((middle(&px) - want).abs() <= if x == 0.0 { 0.0 } else { 1.5 }, "{how:?} reverse {reverse} frame {k}, {s}");
            }
        }
    }
    crate::media::tests::clear(&d);
}

#[test]
fn motion_blur() {
    let d = dir("blur");
    let gpu = Gpu::headless().unwrap();
    let f = d.join("w.png");
    make(&["-f", "lavfi", "-i", "color=white:s=64x64", "-frames:v", "1", "-pix_fmt", "rgb24"], &f);
    let mut r = Renderer::new(gpu.clone());
    let mut p = Project { w: 640, h: 360, ..Default::default() };
    let id = put(&mut p, 0, &f, 0, 60, 0);
    let c = p.clip_mut(id).unwrap();
    c.anim(Param::Scale).v = 0.25;
    c.anim(Param::Rotation).v = 7.0;
    let mut shot = |p: &Project, k: i64| {
        assert!(r.draw(p, k, (640, 360), true));
        r.grab(false).read(&gpu).unwrap()
    };
    let with = |p: &Project, own: Option<f32>, all: f32| {
        let mut p = Project { shutter: all, ..p.clone() };
        p.clip_mut(id).unwrap().shutter = own;
        p
    };
    let still = shot(&p, 30);
    assert!(shot(&with(&p, Some(360.0), 0.0), 30) == still);

    let c = p.clip_mut(id).unwrap();
    c.anim(Param::Rotation).v = 0.0;
    c.anim(Param::X).keys = vec![Key { t: 25, v: -0.5, ease: Ease::Linear }, Key { t: 35, v: 0.5, ease: Ease::Linear }];
    let sharp = shot(&p, 30);
    let light = |px: &[u8]| (0..640).map(|x| px[(180 * 640 + x) * 4] as f64 / 255.0).collect::<Vec<_>>();
    let blurred = shot(&with(&p, Some(180.0), 0.0), 30);
    let (a, b) = (light(&sharp), light(&blurred));
    assert!((a.iter().sum::<f64>() - 90.0).abs() < 1.5 && (b.iter().sum::<f64>() - 90.0).abs() < 1.5, "as much light as before");
    for x in 0..640 {
        let edge = (x as f64 + 0.5 - 320.0).abs() - 45.0;
        let want = (0.5 - edge / 32.0).clamp(0.0, 1.0);
        assert!((b[x] - want).abs() < 0.05, "at {x}: {} instead of {want}", b[x]);
    }
    assert!(shot(&with(&p, None, 180.0), 30) == blurred);
    assert!(shot(&with(&p, Some(0.0), 180.0), 30) == sharp);
    assert!(shot(&with(&p, Some(180.0), 0.0), 10) == shot(&p, 10));
    crate::media::tests::clear(&d);
}

/// Leaves out every second frame of real footage and makes it again. Prints how far off that is, how long it takes,
/// and puts pictures into shots/: RUSTCUT_FOOTAGE=file cargo test flow_on_footage -- --ignored --nocapture
#[test]
#[ignore]
fn flow_on_footage() {
    let file = std::path::PathBuf::from(std::env::var("RUSTCUT_FOOTAGE").unwrap());
    let gpu = Gpu::headless().unwrap();
    let m = crate::media::probe(&file).unwrap();
    println!("measured on {}: {} x {}, {} fps", gpu.name, m.w, m.h, m.fps);
    let passes = between::Passes::new(&gpu.device);
    let secs: Vec<f64> = std::env::var("AT").unwrap_or("1,3,5".into()).split(',').map(|s| s.parse().unwrap()).collect();
    for at in secs {
        let mut p = Project { w: m.w, h: m.h, fps: Fps::nearest(m.fps), ..Default::default() };
        put(&mut p, 0, &file, 0, 9, (at * m.fps) as i64);
        let mut r = Renderer::new(gpu.clone());
        let frames: Vec<_> = (0..9)
            .map(|k| {
                assert!(r.draw(&p, k, (m.w, m.h), true));
                std::sync::Arc::new(crate::media::Frame { w: m.w, h: m.h, rgba: true, data: r.grab(false).read(&gpu).unwrap() })
            })
            .collect();
        let (mut sum, mut slot) = ([0.0; 3], None);
        for k in [0, 2, 4, 6] {
            for (i, how) in [Between::Blend, Between::Flow].into_iter().enumerate() {
                let start = std::time::Instant::now();
                passes.make(&gpu, &mut slot, [&frames[k], &frames[k + 2]], 0.5, how);
                r.target = slot.as_ref().unwrap().out.clone();
                let px = r.grab(false).read(&gpu).unwrap();
                if i == 1 {
                    sum[2] += start.elapsed().as_secs_f64() / 4.0;
                }
                sum[i] += error(&px, &frames[k + 1].data) / 4.0;
                if k == 2 {
                    for (name, data) in [(["blend", "flow"][i], &px), ("true", &frames[3].data)] {
                        let raw = std::env::temp_dir().join(format!("rustcut-time-{}.rgba", std::process::id()));
                        std::fs::write(&raw, data).unwrap();
                        let size = format!("{}x{}", m.w, m.h);
                        make(
                            &["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &size, "-i", raw.to_str().unwrap(), "-pix_fmt", "rgb24"],
                            &std::path::PathBuf::from(format!("shots/{name}-{at}.png")),
                        );
                        std::fs::remove_file(raw).unwrap();
                    }
                }
            }
        }
        println!("measured at {at} s: blend {:.2}, flow {:.2}, {:.0} ms", sum[0], sum[1], sum[2] * 1000.0);
    }
}

/// Plays speed curves as fast as the clock goes and counts what comes too late, without proxies and with them:
/// RUSTCUT_FOOTAGE=file cargo test play_ramps -- --ignored --nocapture
#[test]
#[ignore]
fn play_ramps() {
    let file = std::path::PathBuf::from(std::env::var("RUSTCUT_FOOTAGE").unwrap());
    let gpu = Gpu::headless().unwrap();
    for (name, bend) in Ramp::ready() {
        for (small, between) in [(false, Between::Repeat), (true, Between::Repeat), (true, Between::Blend)] {
            let mut p = Project { fps: Fps { num: 60, den: 1 }, ..Default::default() };
            let id = put(&mut p, 0, &file, 0, 400, 0);
            let part = p.clip(id).unwrap().part(p.fps);
            p.set_ramp(id, Some(Ramp::new(&bend, part, false)));
            let c = p.clip_mut(id).unwrap();
            c.between = between;
            let len = c.len;
            let mut r = Renderer::new(gpu.clone());
            r.pool.keep = 512 << 20;
            if small {
                r.pool.use_proxies(&proxies(&p.media), false);
            }
            while !r.draw(&p, 0, (960, 540), false) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            r.pool.step = 1;
            let (start, mut all, mut late, mut last, mut gap) = (std::time::Instant::now(), 0, 0, 0, 0);
            loop {
                let k = (start.elapsed().as_secs_f64() * 60.0) as i64;
                if k >= len {
                    break;
                }
                all += 1;
                if r.draw(&p, k, (960, 540), false) {
                    last = k
                } else {
                    late += 1
                }
                gap = gap.max(k - last);
                let _ = gpu.device.poll(eframe::wgpu::PollType::wait_indefinitely());
                let next = (k + 1) as f64 / 60.0 - start.elapsed().as_secs_f64();
                std::thread::sleep(std::time::Duration::from_secs_f64(next.max(0.0)));
            }
            println!("measured {name}, proxies {small}, {between:?}: {late} of {all} late, longest wait {gap} frames, {len} in the clip");
        }
    }
}

/// after the cut, with a direction for those that have one
fn turn(key: &str, way: f32, len: i64) -> Trans {
    let mut t = Trans { sits: Sits::After, ..Trans::new(key, len) };
    if way > 0.0 {
        t.look.values.insert("way".into(), vec![Anim { v: way, ..Default::default() }]);
    }
    t
}

#[test]
fn transitions_1() {
    transitions(0);
}
#[test]
fn transitions_2() {
    transitions(1);
}
#[test]
fn transitions_3() {
    transitions(2);
}
#[test]
fn transitions_4() {
    transitions(3);
}
fn transitions(part: usize) {
    let d = dir(&format!("turns{part}"));
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let shot = |r: &mut Renderer, p: &Project, f: i64, size: (u32, u32)| {
        assert!(r.draw(p, f, size, true));
        r.grab(false).read(&gpu).unwrap()
    };
    let (small, big) = ((640, 360), (1920, 1080));
    let (mut p, [back, text]) = scene(&d);
    p.tracks.pop();
    let other = d.join("other.png");
    make(&["-f", "lavfi", "-i", "mandelbrot=s=1280x720:start_scale=0.01", "-frames:v", "1", "-pix_fmt", "rgb24"], &other);
    let next = put(&mut p, 0, &other, 60, 60, 0);
    let mut q = Project { magnetic: false, ..p.clone() };
    q.tracks[0].clips.clear();
    for (id, start, words) in [(back, 0, "Before"), (next, 60, "After")] {
        let style = TextStyle { text: words.into(), size: 260.0, color: [230, 120, 40, 255], ..Default::default() };
        q.tracks[0].clips.push(Clip::new(id, Kind::Text(style), start, 60));
    }
    assert!(q.clip(text).is_none());
    let mut wrong = vec![];
    for (what, p, near) in [("a video", &p, 0.35), ("a text", &q, 0.85)] {
        let [old, new] = [30, 90].map(|f| shot(&mut r, p, f, small));
        let own = [(30, &old), (90, &new)].map(|(f, s)| far(&shot(&mut r, p, f, big), s, 640, 3)).into_iter().fold(0.0, f32::max);
        for kind in TransKind::all().skip(part).step_by(4) {
            let key = kind.look.key;
            if let Err(e) = r.chain.load(&gpu, &kind.look) {
                panic!("{key}: {e}");
            }
            let mut p = p.clone();
            p.clip_mut(next).unwrap().trans = Some(Trans { ease: Some(Ease::Linear), sits: Sits::Middle, ..Trans::new(key, 100) });
            let all = far(&old, &new, 640, 1);
            let [first, last] = [(10, &old), (109, &new)].map(|(f, side)| far(&shot(&mut r, &p, f, small), side, 640, 1));
            if first >= near * all || last >= near * all {
                wrong.push(format!("{key} of {what} jumps at its ends: {first} and {last} of {all}"));
            }
            assert!(shot(&mut r, &p, 9, small) == old && shot(&mut r, &p, 110, small) == new, "{key} is longer than it says");
            let there = shot(&mut r, &p, 45, small);
            assert!(far(&there, &old, 640, 1) > 0.05 * all || what == "a text", "{key} of {what} does nothing");
            assert!(shot(&mut Renderer::new(gpu.clone()), &p, 45, small) == there, "{key} is different every time");
            let apart = far(&shot(&mut r, &p, 45, big), &there, 640, 3);
            if apart >= own + 3.0 {
                wrong.push(format!("{key} of {what} looks different at another size: {apart}, and {own} without it"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(r.chain.shelf.len() < 12, "textures pile up: {}", r.chain.shelf.len());
    crate::media::tests::clear(&d);
}

/// The same frame has to come out whatever was shown before it, and in the preview as in the export.
#[test]
fn effects_through_time() {
    let d = dir("time");
    let gpu = Gpu::headless().unwrap();
    let film = d.join("film.mp4");
    make(&["-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=3", "-c:v", "libx264", "-qp", "8", "-g", "30", "-pix_fmt", "yuv420p"], &film);
    let mut p = Project { w: 320, h: 180, ..Default::default() };
    let id = put(&mut p, 0, &film, 0, 60, 10);
    let shot = |r: &mut Renderer, p: &Project, f: i64, wait: bool| {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !r.draw(p, f, (320, 180), wait) {
            assert!(!wait && std::time::Instant::now() < end, "frame {f} never gets ready");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        r.grab(false).read(&gpu).unwrap()
    };
    let plain = shot(&mut Renderer::new(gpu.clone()), &p, 40, true);
    for key in ["echo", "slit_scan", "colour_trails"] {
        let mut p = p.clone();
        p.clip_mut(id).unwrap().add_effect(EffectKind::find(key).unwrap());
        let mut r = Renderer::new(gpu.clone());
        let all: Vec<_> = (0..45).map(|f| shot(&mut r, &p, f, true)).collect();
        assert!(far(&all[40], &plain, 320, 1) > 0.5, "{key} does nothing");
        assert!(r.pool.streams.len() == 1, "{key} wants one decoder");
        let mut r = Renderer::new(gpu.clone());
        r.pool.keep = 64 << 20;
        for (f, wait) in [(40, true), (7, true), (41, false), (0, false), (22, true), (21, false)] {
            assert!(shot(&mut r, &p, f, wait) == all[f as usize], "{key} at {f} depends on what was shown before");
        }
        p.split(id, 30);
        assert!(shot(&mut Renderer::new(gpu.clone()), &p, 33, true) == all[33], "{key} after a cut");
    }
    clear(&d);
}

/// While it plays only the band of each earlier picture is drawn in which it shows, and nobody can tell.
/// How bright a picture of 320 x 180 is, with one pixel for each square of `k`. Older ffmpegs put the colours of a picture they make
/// smaller a little beside their place.
fn blocks(px: &[u8], k: usize) -> Vec<u8> {
    let light = |p: &[u8]| (54 * p[0] as usize + 183 * p[1] as usize + 19 * p[2] as usize) / 256;
    let mean = |x: usize, y: usize| {
        let sum: usize = (0..k * k).map(|n| light(&px[((y * k + n / k) * 320 + x * k + n % k) * 4..])).sum();
        (sum / (k * k)) as u8
    };
    (0..180 / k).flat_map(|y| (0..320 / k).map(move |x| (x, y))).flat_map(|(x, y)| [[mean(x, y); 3].as_slice(), &[255]].concat()).collect()
}

/// 24 echoes over twelve seconds: they look right with little memory, and no decoder begins anew for a picture.
#[test]
fn long_echoes_fit_into_the_memory() {
    let d = dir("echoes");
    let gpu = Gpu::headless().unwrap();
    let film = d.join("film.mp4");
    make(&["-f", "lavfi", "-i", "testsrc2=s=320x180:r=60:d=14", "-c:v", "libx264", "-qp", "8", "-g", "60", "-pix_fmt", "yuv420p"], &film);
    let mut p = Project { w: 320, h: 180, magnetic: false, fps: Fps { num: 60, den: 1 }, ..Default::default() };
    let id = put(&mut p, 0, &film, 0, 800, 0);
    let c = p.clip_mut(id).unwrap();
    c.add_effect(EffectKind::find("echo").unwrap());
    for (key, v) in [("copies", 24.0), ("gap", 0.5)] {
        let s = c.effects[0].slot(key, 0).unwrap();
        c.anim_mut(s).unwrap().v = v;
    }
    let mut two = p.clone();
    // as large, and other pictures of the film
    let mut above = Clip { id: two.id(), src_in: 0.505, ..Clip::new(0, p.tracks[0].clips[0].kind.clone(), 0, 800) };
    above.anim(Param::X).v = 0.5;
    two.place_on_top(above);
    let mut nested = p.clone();
    nested.make_compound(&[id].into()).unwrap();
    let whole = 320 * 180 * 3 / 2 * 721;
    let shots = |p: &Project, most: usize, to: i64| {
        let mut r = Renderer::new(gpu.clone());
        r.echoes_most = most;
        let mut opened = vec![];
        let all: Vec<Vec<u8>> = (725..to)
            .map(|f| {
                assert!(r.draw(p, f, (320, 180), true));
                let past = r.pool.past();
                let stored = r.pool.bytes + past.map_or(0, |p| p.bytes);
                assert!(stored <= most, "{stored} bytes of {most}");
                let streams = |p: &crate::media::Pool| p.streams.values().map(|s| s.opened).collect::<Vec<_>>();
                let mut now = [streams(&r.pool), past.map_or(vec![], streams)].concat();
                now.sort();
                opened.push(now);
                if f < 731 { r.grab(false).read(&gpu).unwrap() } else { vec![] }
            })
            .filter(|px: &Vec<u8>| !px.is_empty())
            .collect();
        assert!(opened[1..].windows(2).all(|w| w[0] == w[1]), "a decoder began anew: {opened:?}");
        all
    };
    // the player does not wait, and ends with the same picture
    let mut r = Renderer::new(gpu.clone());
    (r.echoes_most, r.pool.keep) = (whole / 4, 1 << 24);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while !r.draw(&p, 727, (320, 180), false) {
        assert!(std::time::Instant::now() < end, "never gets ready");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(r.grab(false).read(&gpu).unwrap() == shots(&p, whole / 4, 731)[2]);
    for (name, p) in [("one", &p), ("two", &two), ("compound", &nested)] {
        // another clip fills the store only after a while
        let right = shots(p, 1 << 30, if name == "two" { 765 } else { 731 });
        for most in [whole * 3 / 2, whole / 4, whole / 10] {
            let small = shots(p, most, 731);
            let off = |k: usize| small.iter().zip(&right).map(|(a, b)| far(&blocks(a, k), &blocks(b, k), 320 / k, 1)).fold(0.0, f32::max);
            println!("{name} in {} MB: {:.2} off, blocks {:.2}", most >> 20, off(1), off(20));
            // they are softer, and of the right moments
            assert!(off(20) < 2.0, "{name} in {most} bytes: {}", off(20));
        }
    }
    clear(&d);
}

#[test]
fn time_slices_look_the_same_in_bands() {
    let d = dir("bands");
    let gpu = Gpu::headless().unwrap();
    let film = d.join("film.mp4");
    make(&["-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=3", "-c:v", "libx264", "-qp", "8", "-pix_fmt", "yuv420p"], &film);
    let mut p = Project { w: 320, h: 180, magnetic: false, ..Default::default() };
    let id = put(&mut p, 0, &film, 0, 60, 10);
    let c = p.clip_mut(id).unwrap();
    c.add_effect(EffectKind::find("slit_scan").unwrap());
    let slot = c.effects[0].slot("kind", 0).unwrap();
    for small in [false, true] {
        for kind in 0..6 {
            let c = p.clip_mut(id).unwrap();
            c.anim_mut(slot).unwrap().v = kind as f32;
            if small {
                (c.anim(Param::Scale).v, c.anim(Param::Rotation).v, c.anim(Param::CropT).v, c.anim(Param::CropL).v) =
                    (0.6, 20.0, 0.13, 0.21);
            }
            let shot = |quick: bool| {
                let mut r = Renderer::new(gpu.clone());
                r.quick = quick;
                assert!(r.draw(&p, 40, (320, 180), true));
                r.grab(false).read(&gpu).unwrap()
            };
            let (a, b) = (shot(false), shot(true));
            let off = a.iter().zip(&b).map(|(a, b)| a.abs_diff(*b)).filter(|d| *d > 0).collect::<Vec<_>>();
            let most = off.iter().max().copied().unwrap_or(0);
            println!("kind {kind}, small {small}: {} of {} differ, by {most} at most", off.len(), a.len());
            assert!(most <= 5 && off.len() < a.len() / 50, "kind {kind}, small {small}");
        }
    }
    clear(&d);
}

/// An adjustment layer has no picture that could be pushed away: with any transition the one that goes fades out while the one
/// that comes fades in, the same as two layers above each other with these opacities.
#[test]
fn adjustment_layers_fade_in_a_transition() {
    let d = dir("adjustturn");
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let (mut p, [_, text]) = scene(&d);
    p.tracks.retain(|t| t.clips.iter().all(|c| c.id != text));
    let layer = |id, start, key: &str| {
        let mut c = Clip::new(id, Kind::Adjust, start, 30);
        c.add_effect(EffectKind::find(key).unwrap());
        c
    };
    let mut shot = |p: &Project, f: i64| {
        assert!(r.draw(p, f, (640, 360), true));
        r.grab(false).read(&gpu).unwrap()
    };
    let mut apart = p.clone();
    let t = p.add_track(TrackKind::Video);
    p.tracks[t].clips = vec![layer(900, 0, "posterise"), layer(901, 30, "vignette")];
    for (id, start, key) in [(900, 20, "posterise"), (901, 20, "vignette")] {
        let t = apart.add_track(TrackKind::Video);
        apart.tracks[t].clips = vec![Clip { len: 20, done: if id == 900 { 20 } else { -10 }, ..layer(id, start, key) }];
    }
    for key in ["to_push", "to_dissolve", "to_glitch"] {
        p.clip_mut(901).unwrap().trans = Some(Trans::new(key, 10));
        for f in [25, 29, 30, 34] {
            let x = (f as f32 - 25.0 + 0.5) / 10.0;
            apart.clip_mut(900).unwrap().anim(Param::Opacity).v = 1.0 - x;
            apart.clip_mut(901).unwrap().anim(Param::Opacity).v = x;
            let off = far(&shot(&p, f), &shot(&apart, f), 640, 1);
            assert!(off < 0.5, "{key} at {f}: {off}");
        }
    }
    let bare = shot(&Project { tracks: p.tracks[..t].to_vec(), ..p.clone() }, 10);
    for key in ["echo", BACKDROP] {
        p.tracks[t].clips = vec![layer(900, 0, key)];
        assert!(shot(&p, 10) == bare, "{key}");
    }
    crate::media::tests::clear(&d);
}

/// Six moments of every transition, to look at: `SHEET=one.mp4 NEXT=other.mp4 cargo test sheet_of_transitions -- --ignored`, then
/// shots/turn-*.png. `ONLY="to_wipe way=4 soft=0.3"` draws one of them, with these values.
#[test]
#[ignore]
fn sheet_of_transitions() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let [old, new] = ["SHEET", "NEXT"].map(|v| std::path::PathBuf::from(std::env::var(v).expect("SHEET and NEXT are two videos")));
    let only = std::env::var("ONLY").ok();
    let mut p = Project { w: 1920, h: 1080, fps: Fps { num: 24, den: 1 }, ..Default::default() };
    put(&mut p, 0, &old, 0, 24, 0);
    let id = put(&mut p, 0, &new, 24, 24, 0);
    if let Ok(guide) = std::env::var("GUIDE") {
        let media = p.id();
        p.media.push(Media { id: media, ..crate::media::probe(std::path::Path::new(&guide)).unwrap() });
    }
    std::fs::create_dir_all("shots").unwrap();
    for k in TransKind::all().filter(|k| only.as_ref().is_none_or(|o| o.split(' ').next() == Some(k.look.key))) {
        let mut t = Trans { sits: Sits::After, picture: p.media.get(2).map(|m| m.id), ..Trans::new(k.look.key, 24) };
        for (key, v) in only.iter().flat_map(|o| o.split(' ')).filter_map(|s| s.split_once('=')) {
            t.look.values.insert(key.into(), vec![Anim { v: v.parse().unwrap(), ..Default::default() }]);
        }
        p.clip_mut(id).unwrap().trans = Some(t);
        let mut raw = vec![];
        for f in [2, 6, 9, 12, 15, 20] {
            assert!(r.draw(&p, 24 + f, (640, 360), true));
            raw.extend(r.grab(false).read(&gpu).unwrap());
        }
        let tmp = std::env::temp_dir().join(format!("rustcut-turn-{}", std::process::id()));
        std::fs::write(&tmp, raw).unwrap();
        let file = std::path::PathBuf::from(format!("shots/turn-{}.png", k.look.key));
        let from = ["-f", "rawvideo", "-pix_fmt", "rgba", "-s", "640x360", "-i", tmp.to_str().unwrap()];
        make(&[&from[..], &["-vf", "tile=2x3:padding=4", "-frames:v", "1", "-pix_fmt", "rgb24"]].concat(), &file);
        std::fs::remove_file(tmp).unwrap();
    }
}

/// How long a frame takes with every effect and transition. `cargo test speed_of_looks -- --ignored --nocapture`, with
/// `ONLY="blur to_whip"` only these. Without a graphics card the numbers only say which one is slower than another.
#[test]
#[ignore]
fn speed_of_looks() {
    let d = dir("speed");
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let (mut p, [back, text]) = scene(&d);
    let next = put(&mut p, 0, &d.join("back.png"), 60, 60, 0);
    p.tracks.retain(|t| t.clips.iter().all(|c| c.id != text));
    let mut time = |p: &Project, f: i64| {
        let mut all: Vec<f64> = (0..4)
            .map(|_| {
                let start = std::time::Instant::now();
                assert!(r.draw(p, f, (1920, 1080), true));
                r.grab(false).read(&gpu).unwrap();
                start.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        all.remove(0);
        all.into_iter().fold(f64::MAX, f64::min)
    };
    let plain = time(&p, 30);
    println!("nothing: {plain:.0} ms, the others are what comes on top");
    let mut rows: Vec<(f64, String)> = vec![];
    let only = std::env::var("ONLY").unwrap_or_default();
    let wanted = |key: &str| only.is_empty() || only.split(' ').any(|k| k == key);
    let film = d.join("film.mp4");
    make(&["-f", "lavfi", "-i", "testsrc2=s=1920x1080:r=30:d=3", "-c:v", "libx264", "-qp", "12", "-pix_fmt", "yuv420p"], &film);
    let mut moving = Project { w: 1920, h: 1080, ..Default::default() };
    let clip = put(&mut moving, 0, &film, 0, 80, 0);
    let plain_film = time(&moving, 60);
    for k in EffectKind::all().filter(|k| wanted(k.key)) {
        let films = k.looks_back() || k.key == MOSH;
        let (mut p, id, plain) = if films { (moving.clone(), clip, plain_film) } else { (p.clone(), back, plain) };
        p.clip_mut(id).unwrap().add_effect(k);
        let at = if k.key == MOSH { 30 } else { 60 };
        rows.push((time(&p, if films { at } else { 30 }) - plain, k.key.into()));
    }
    for k in TransKind::all().filter(|k| wanted(k.look.key)) {
        let mut p = p.clone();
        p.clip_mut(next).unwrap().trans = Some(Trans::new(k.look.key, 24));
        rows.push((time(&p, 58) - plain, k.look.key.into()));
    }
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    rows.iter().for_each(|(ms, key)| println!("{ms:6.0} {key}"));
    crate::media::tests::clear(&d);
}

/// While playing is too much for a computer the canvas gets smaller, and the decoders must not begin anew for that.
#[test]
fn a_smaller_canvas_keeps_the_decoders() {
    let d = dir("smaller");
    let f = d.join("a.mp4");
    make(&["-f", "lavfi", "-i", "testsrc2=s=1280x720:r=30:d=3", "-c:v", "libx264", "-qp", "8", "-pix_fmt", "yuv420p"], &f);
    let mut p = Project { w: 1280, h: 720, magnetic: false, ..Default::default() };
    let a = put(&mut p, 0, &f, 0, 80, 0);
    p.clip_mut(a).unwrap().add_effect(EffectKind::find("vignette").unwrap());
    let id = p.id();
    p.place_above(Clip::new(id, Kind::Text(TextStyle { text: "Smooth".into(), size: 200.0, ..Default::default() }), 0, 80));
    let mut q = p.clone();
    q.make_compound(&p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect()).unwrap();
    let gpu = Gpu::headless().unwrap();
    for p in [&p, &q] {
        let mut r = Renderer::new(gpu.clone());
        let mut shot = |f: i64, size: (u32, u32), footage: Option<(u32, u32)>| {
            r.footage = footage;
            assert!(r.draw(p, f, size, true));
            let specs: Vec<_> = r.pool.streams.values().map(|s| (s.spec.w, s.spec.h, s.opened)).collect();
            (r.grab(false).read(&gpu).unwrap(), specs)
        };
        let (big, small) = ((1280, 720), (640, 360));
        let (sharp, begun) = shot(10, big, None);
        assert_eq!((begun.len(), begun[0].0), (1, 1280));
        let (less, same) = shot(11, small, Some(big));
        assert_eq!(same, begun, "the same decoder goes on");
        assert!(shot(10, big, None).0 == sharp, "sharp again to the bit");
        let native = shot(11, small, None).0;
        let off = less.iter().zip(&native).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / native.len() as f64;
        println!("{off:.2} away from one that was decoded small");
        assert!(less.len() == 640 * 360 * 4 && off < 3.0, "{off}");
    }
    clear(&d);
}

/// A text goes with a thing in the picture of a video, and a picture lies on its four corners.
#[test]
fn a_thing_in_the_picture_takes_others_along() {
    let mut r = Renderer::new(Gpu::headless().unwrap());
    let mut p = Project { w: 1280, h: 720, fps: Fps { num: 25, den: 1 }, magnetic: false, ..Default::default() };
    let way = |n: f32| [-0.3 + n * 0.005, -0.1 + n * 0.002];
    let spot = |n: i64| {
        let [x, y] = way(n as f32);
        let k = 0.05 + n as f32 * 0.0005;
        Sight { at: [[x - k, y - k], [x + k, y - k], [x + k, y + k], [x - k, y + k]], sure: 1.0 }
    };
    let trail = |of: &dyn Fn(i64) -> Sight| std::sync::Arc::new(Trail { fps: p.fps, first: 0, spots: (0..100).map(of).collect() });
    let lean = |n: i64| {
        let k = n as f32 * 0.001;
        Sight { at: [[-0.2, -0.2], [0.2, -0.2 + k], [0.25, 0.2 - k], [-0.2, 0.2]], sure: 1.0 }
    };
    let made = |id, flat, trail| Trace { id, name: "it".into(), flat, smooth: 0.0, hand: Default::default(), trail };
    let traces = vec![made(91, false, trail(&spot)), made(92, true, trail(&lean))];
    p.media.push(Media { id: 50, w: 1920, h: 1080, fps: 25.0, dur: 4.0, video: true, traces, ..Default::default() });
    p.media.push(Media { id: 51, w: 800, h: 400, still: true, dur: 4.0, video: true, ..Default::default() });
    p.next_id = 100;
    let (film, text, pic) = (p.id(), p.id(), p.id());
    p.place(TrackKind::Video, Clip::new(film, Kind::Media(50), 0, 100));
    p.place_above(Clip::new(text, Kind::Text(TextStyle::default()), 0, 100));
    p.place_above(Clip::new(pic, Kind::Media(51), 0, 100));
    let c = p.clip_mut(film).unwrap();
    (c.anim(Param::X).v, c.anim(Param::Scale).v, c.anim(Param::Rotation).v) = (0.05, 1.3, 20.0);
    p.clip_mut(text).unwrap().anim(Param::X).v = 0.2;
    let at = |r: &mut Renderer, p: &Project, id: Id, t: i64| {
        let c = p.clip(id).unwrap();
        let (n, leads) = (r.natural(p, c), r.leads(p, c));
        placed(p, c, t, n, &leads)
    };
    let spot_at = |r: &mut Renderer, p: &Project, [x, y]: [f32; 2], t: i64| at(r, p, film, t).at(0.5 + x, 0.5 + y);
    let near = |a: [f32; 2], b: [f32; 2], what: &str| assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 0.3, "{what}: {a:?} {b:?}");

    let was = at(&mut r, &p, text, 20).at(0.5, 0.5);
    r.follow_thing(&mut p, text, Some(film), Some(91), 20);
    near(at(&mut r, &p, text, 20).at(0.5, 0.5), was, "nothing jumps when it begins");
    assert!(!p.clip(text).unwrap().follow.unwrap().turn);
    let (then, now) = (spot_at(&mut r, &p, way(20.0), 20), spot_at(&mut r, &p, way(80.0), 80));
    let k = (0.05 + 80.0 * 0.0005) / (0.05 + 20.0 * 0.0005);
    near(at(&mut r, &p, text, 80).at(0.5, 0.5), [0, 1].map(|i| now[i] + (was[i] - then[i]) * k), "it goes along");
    let mut q = p.clone();
    q.clip_mut(text).unwrap().follow.as_mut().unwrap().size = false;
    let (large, small) = (at(&mut r, &p, text, 80), at(&mut r, &q, text, 80));
    near(small.at(0.5, 0.5), large.at(0.5, 0.5), "a text that does not grow");
    assert!((small.ax[0] / at(&mut r, &p, text, 20).ax[0] - 1.0).abs() < 1e-3);
    let whole = at(&mut r, &p, text, 80).at(0.5, 0.5);
    let mut q = p.clone();
    q.split(film, 50).unwrap();
    near(at(&mut r, &q, text, 80).at(0.5, 0.5), whole, "a cut");
    let before = q.clone();
    q.media[0].traces.clear();
    r.orphans(&before, &mut q, 80);
    assert!(q.clip(text).unwrap().follow.is_none());
    near(at(&mut r, &q, text, 80).at(0.5, 0.5), whole, "the thing is gone");

    r.follow_thing(&mut p, pic, Some(film), Some(92), 10);
    let was = at(&mut r, &p, pic, 10).corners();
    p.clip_mut(pic).unwrap().follow.as_mut().unwrap().fill = true;
    for t in [0, 60] {
        let c = at(&mut r, &p, pic, t).corners();
        for (i, c) in c.into_iter().enumerate() {
            near(c, spot_at(&mut r, &p, lean(t).at[i], t), "a corner of the screen");
        }
    }
    p.clip_mut(pic).unwrap().anim(Param::CropL).v = 0.25;
    near(at(&mut r, &p, pic, 60).corners()[3], spot_at(&mut r, &p, lean(60).at[3], 60), "a cropped picture");
    p.clip_mut(pic).unwrap().follow.as_mut().unwrap().fill = false;
    p.clip_mut(pic).unwrap().params.remove(&Param::CropL);
    for (a, b) in at(&mut r, &p, pic, 10).corners().into_iter().zip(was) {
        near(a, b, "where it was when it began");
    }
}

/// A driver whose textures with two channels stay empty would show every video in green. Then they get four, and look the same.
#[test]
fn colours_come_through_a_texture_with_four_channels() {
    let d = dir("fourchannels");
    let f = d.join("a.mp4");
    make(&["-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=1", "-c:v", "libx264", "-qp", "4", "-pix_fmt", "yuv420p"], &f);
    let mut p = Project { w: 320, h: 180, magnetic: false, ..Default::default() };
    put(&mut p, 0, &f, 0, 30, 0);
    let id = p.id();
    let mut c = Clip::new(id, Kind::Text(TextStyle { text: "four".into(), ..Default::default() }), 0, 30);
    c.anim_in = vec![Motion::new(MotionKind::LettersGather, p.fps)];
    p.place_above(c);
    let look = |four: bool| {
        let mut r = Renderer::new(Gpu::headless().unwrap());
        super::renderer::FOUR.store(four, std::sync::atomic::Ordering::Relaxed);
        assert!(r.draw(&p, 12, (320, 180), true));
        assert_eq!((r.red([102, 240]), r.red([0, 0])), (Some(true), Some(false)));
        r.draw(&p, 12, (320, 180), true);
        let px = r.grab(false).read(&r.gpu.clone()).unwrap();
        super::renderer::FOUR.store(false, std::sync::atomic::Ordering::Relaxed);
        px
    };
    assert!(look(false) == look(true));
    clear(&d);
}

/// For the message when two pictures differ: how far apart they are when the second one is moved, across and down, where they fit best.
fn best_shift(a: &[u8], b: &[u8], w: i64) -> (f32, i64, i64) {
    let h = a.len() as i64 / 4 / w;
    let at = |v: &[u8], x: i64, y: i64| if (0..w).contains(&x) && (0..h).contains(&y) { v[((y * w + x) * 4) as usize] } else { 0 };
    let apart = |dx: i64, dy: i64| {
        let all = (0..h).flat_map(|y| (0..w).map(move |x| (x, y)));
        all.map(|(x, y)| at(a, x, y).abs_diff(at(b, x + dx, y + dy)) as f32).sum::<f32>() / (w * h) as f32
    };
    let all = (-30..=30).flat_map(|dy| (-6..=6).map(move |dx| (dx, dy))).map(|(dx, dy)| (apart(dx, dy), dx, dy));
    all.min_by(|a, b| a.0.total_cmp(&b.0)).unwrap()
}

/// Credits that are higher than a texture may be: every line looks as in a short text, also where a column ends.
#[test]
fn long_credits_have_every_line() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    r.text.most = 2048;
    // the lines around `n`, with others in their place when they are further away
    let project = |lines: std::ops::Range<usize>, n: f32, change: &dyn Fn(&mut Clip)| {
        let text: Vec<String> = lines.clone().map(|i| format!("Mxg person {:03} gxM", i)).collect();
        // a text stands with its ink in the middle, and the widest line can be another one in the short text. A box of its own does not
        let s = TextStyle { text: text.join("\n"), size: 60.0, outline: 3.0, wide: Some(0.5), ..Default::default() };
        let mut p = Project { w: 640, h: 360, magnetic: false, ..Default::default() };
        let mut c = Clip::new(1, Kind::Text(s), 0, 30);
        let middle = (lines.start + lines.end) as f32 / 2.0;
        // a line is 72 of 1080 high
        c.anim(Param::Y).v = (middle - n) * 72.0 / 1080.0;
        change(&mut c);
        p.tracks[0].clips.push(c);
        p
    };
    let mut shot = |p: &Project| {
        assert!(r.draw(p, 5, (640, 360), true));
        r.grab(false).read(&gpu).unwrap()
    };
    let plain = |_: &mut Clip| {};
    let effect = |c: &mut Clip| _ = c.add_effect(EffectKind::find("sharpen").unwrap());
    let letters = |c: &mut Clip| c.add_motion(When::Loop, Motion::new(MotionKind::Wave, Fps { num: 30, den: 1 }));
    let mut seen = 0;
    for n in (10..290).step_by(7) {
        // twenty lines more on both sides than the fifteen one sees
        let (long, short) = (project(0..300, n as f32, &plain), project(n.max(20) - 20..n.max(20) + 20, n as f32, &plain));
        let (long, short) = (shot(&long), shot(&short));
        let off = far(&long, &short, 640, 1);
        assert!(off < 0.6, "line {n}: {off}, {:?}", best_shift(&long, &short, 640));
        seen += 1;
    }
    assert_eq!(seen, 40);
    // the last line in the middle, as it is, through an effect and letter by letter
    for (name, change) in [("plain", &plain as &dyn Fn(&mut Clip)), ("effect", &effect), ("letters", &letters)] {
        let lit = shot(&project(0..300, 299.0, change)).chunks(4).take(640 * 200).filter(|p| p[0] > 150).count();
        println!("{name}: {lit} bright pixels");
        assert!(lit > 3000, "{name}: {lit}");
    }
}

#[test]
fn a_long_picture_fits_on_the_graphics_card() {
    let d = dir("long");
    let f = d.join("long.png");
    make(&["-f", "lavfi", "-i", "color=white:s=64x20000", "-frames:v", "1", "-pix_fmt", "gray"], &f);
    let gpu = Gpu::headless().unwrap();
    let mut p = Project::default();
    let id = put(&mut p, 0, &f, 0, 30, 0);
    let c = p.clip_mut(id).unwrap();
    c.anim(Param::Scale).v = 16.0;
    let (c, m) = (p.clip(id).unwrap(), &p.media[0]);
    let size = |limit: u32| {
        let s = spec(&p, c, m, (1920, 1080), limit);
        (s.w, s.h)
    };
    assert_eq!((size(32768), size(16384), size(8192)), ((56, 17280), (52, 16384), (26, 8192)));
    let limit = gpu.device.limits().max_texture_dimension_2d;
    println!("limit {limit}");
    let mut r = Renderer::new(gpu.clone());
    assert!(r.draw(&p, 5, (1920, 1080), true));
    let px = r.grab(false).read(&gpu).unwrap();
    assert!(px[(540 * 1920 + 960) * 4] > 250);
    clear(&d);
}

/// A white film that fills the canvas: whatever an edit does to it, no corner may be black while the middle is not.
#[test]
fn no_edit_shows_a_black_edge() {
    let mut r = Renderer::new(Gpu::headless().unwrap());
    let white = std::sync::Arc::new(crate::media::Frame { w: 64, h: 36, rgba: true, data: vec![235; 64 * 36 * 4] });
    for (w, h, scale, small) in [(1920, 1080, 1.0, (160, 90)), (1080, 1920, 3.2, (90, 160))] {
        let mut p = Project { w, h, fps: Fps { num: 30, den: 1 }, ..Default::default() };
        p.media.push(Media { id: 1, path: "white".into(), dur: 9.0, w: 64, h: 36, fps: 12.0, video: true, ..Default::default() });
        let mut c = Clip::new(2, Kind::Media(1), 0, 60);
        c.anim(Param::Scale).v = scale;
        p.tracks[0].clips.push(c);
        p.next_id = 3;
        let plain = p.clone();
        for (e, strength) in Edit::ALL.iter().flat_map(|e| [(e, 1.0), (e, 2.0)]).filter(|e| e.0.key != "card") {
            p = plain.clone();
            p.put_edit(&[2].into(), e, strength, e.every);
            // these corners are dark on purpose
            p.clip_mut(2).unwrap().effects.retain(|e| e.kind != "vignette");
            for f in (0..60).step_by(2).chain([1, 59]) {
                let px = r.film_picture(std::slice::from_ref(&white), &p, f, small).data;
                let at = |x: u32, y: u32| px[((y * small.0 + x) * 4) as usize..][..3].iter().map(|v| *v as u32).sum::<u32>();
                let (x, y) = (small.0 - 1, small.1 - 1);
                let least = [(0, 0), (x, 0), (0, y), (x, y), (x / 2, 0), (0, y / 2), (x, y / 2), (x / 2, y)].map(|(x, y)| at(x, y));
                let (least, middle) = (least.into_iter().min().unwrap(), at(x / 2, y / 2));
                assert!(least * 8 + 24 >= middle, "{} at {strength}, {w}x{h}, frame {f}: {least} beside {middle}", e.key);
            }
        }
    }
}

/// Loops for a whole video make it as much larger as they move it.
#[test]
fn no_loop_shows_what_is_behind_a_full_picture() {
    use MotionKind::*;
    let fps = Fps { num: 30, den: 1 };
    let mut bad = vec![];
    for (w, h) in [(1920.0, 1080.0), (1080.0, 1920.0)] {
        for kind in [SlowIn, SlowOut, Pan, Beat, Kick, StepsIn, Pulse, Handheld, Walk, Quake, Drift, Orbit, Paper] {
            for strength in [0.5, 1.0, 2.0] {
                let mut most = 0f32;
                for id in 1..25 {
                    let mut c = Clip::new(id * 977, Kind::Adjust, 0, 300);
                    c.add_motion(When::Loop, Motion { strength, ..Motion::new(kind, fps) });
                    for t in 0..300 {
                        let u = place(&c, t as f64, &c.poses(t as f64, 0, fps), (w, h), (w, h));
                        for [x, y] in [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]] {
                            let at = u.find(x, y).unwrap();
                            most = at.iter().map(|v| (-v).max(v - 1.0)).fold(most, f32::max);
                        }
                    }
                }
                if most > 1e-4 {
                    bad.push(format!("{kind:?} {strength} on {w}x{h}: {most:.4}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Twelve moments of every edit, to look at: `SHEET="one.mp4 other.mp4" cargo test sheet_of_edits -- --ignored`, then
/// shots/edit-*.png. `ONLY=phonk` draws one of them, `TALL=1` in a vertical project, `STRONG=2` with another strength.
#[test]
#[ignore]
fn sheet_of_edits() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let number = |v: &str, or: f32| std::env::var(v).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let only = std::env::var("ONLY").unwrap_or_default();
    let (big, small) = if number("TALL", 0.0) > 0.0 { ((1080, 1920), (270, 480)) } else { ((1920, 1080), (480, 270)) };
    let mut p = Project { w: big.0, h: big.1, fps: Fps { num: 30, den: 1 }, ..Default::default() };
    let files = std::env::var("SHEET").expect("SHEET=two videos");
    let ids: Vec<Id> = files
        .split_whitespace()
        .enumerate()
        .map(|(i, f)| put(&mut p, 0, std::path::Path::new(f), i as i64 * 90, 90, number("FROM", 30.0) as i64))
        .collect();
    let style = TextStyle { text: "NIGHT RIDE".into(), size: 190.0, ..Default::default() };
    let text = p.id();
    p.place_above(Clip::new(text, Kind::Text(style), 0, 90));
    for id in &ids {
        // as people do with a wide video in a tall one
        p.clip_mut(*id).unwrap().anim(Param::Scale).v = if big.0 < big.1 { 3.2 } else { 1.0 };
    }
    std::fs::create_dir_all("shots").unwrap();
    for e in Edit::ALL.iter().filter(|e| only.is_empty() || only.split(' ').any(|o| o == e.key)) {
        let mut p = p.clone();
        let title = e.key == "slam";
        let on = if title { [text].into() } else { ids.iter().copied().collect() };
        if !title {
            p.tracks.retain(|t| t.clips.iter().all(|c| c.id != text));
        }
        p.put_edit(&on, e, number("STRONG", 1.0), e.every);
        let at: Vec<i64> = match e.goes {
            Goes::Beat if title => vec![0, 2, 4, 6, 7, 8, 9, 11, 14, 20, 30, 84],
            Goes::Beat => vec![29, 30, 31, 32, 33, 35, 37, 39, 41, 44, 60, 62],
            Goes::Moment => vec![28, 34, 40, 44, 45, 46, 48, 51, 55, 60, 66, 74],
            Goes::Ends => vec![78, 80, 82, 84, 86, 88, 89, 90, 91, 92, 95, 100],
            Goes::Whole => vec![0, 2, 5, 9, 14, 20, 30, 45, 60, 75, 89, 92],
        };
        let mut raw = vec![];
        for f in at {
            assert!(r.draw(&p, f, small, true));
            raw.extend(r.grab(false).read(&gpu).unwrap());
        }
        sheet(raw, small, "4x3", &format!("edit-{}", e.key));
    }
}

/// The same of every animation, on a video and on a text: `SHEET=one.mp4 cargo test sheet_of_animations -- --ignored`, `ONLY="Rush
/// Kick"` some of them, by `MotionKind`, NEW=1 those that came last.
#[test]
#[ignore]
fn sheet_of_animations() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let only = std::env::var("ONLY").unwrap_or_default();
    let new = std::env::var("NEW").is_ok();
    let fps = Fps { num: 30, den: 1 };
    let film = std::path::PathBuf::from(std::env::var("SHEET").expect("SHEET=a video"));
    std::fs::create_dir_all("shots").unwrap();
    for kind in MotionKind::IN.into_iter().chain(MotionKind::LOOP) {
        let name = format!("{kind:?}");
        if !(only.split(' ').any(|o| o == name) || only.is_empty() && (!new || kind as u8 >= MotionKind::Rush as u8)) {
            continue;
        }
        let round = MotionKind::LOOP.contains(&kind);
        let mut raw = vec![];
        for text in [false, true] {
            if kind.info().letters && !text {
                continue;
            }
            let mut p = Project { w: 1920, h: 1080, fps, ..Default::default() };
            let id = put(&mut p, 0, &film, 0, 150, 30);
            let words = p.id();
            if text {
                p.clip_mut(id).unwrap().add_effect(EffectKind::find("colour").unwrap());
                let slot = p.clip(id).unwrap().effects[0].slot("exposure", 0).unwrap();
                p.clip_mut(id).unwrap().anim_mut(slot).unwrap().v = -2.0;
                let style = TextStyle { text: "Some words that move".into(), size: 130.0, ..Default::default() };
                p.place_above(Clip::new(words, Kind::Text(style), 0, 150));
            }
            let m = Motion::new(kind, fps);
            let len = m.len * kind.rounds();
            p.clip_mut(if text { words } else { id }).unwrap().add_motion(if round { When::Loop } else { When::In }, m);
            for i in 0..8 {
                let x = i as f64 / if round { 8.0 } else { 7.5 };
                let f = if kind.whole() { i * 18 } else { ((if round { x } else { x.powf(1.5) }) * len as f64) as i64 };
                assert!(r.draw(&p, f, (480, 270), true));
                raw.extend(r.grab(false).read(&gpu).unwrap());
            }
        }
        let rows = raw.len() / (480 * 270 * 4) / 4;
        sheet(raw, (480, 270), &format!("4x{rows}"), &format!("anim-{name}"));
    }
}

/// pictures of this size next to each other
fn sheet(raw: Vec<u8>, size: (u32, u32), tiles: &str, name: &str) {
    let tmp = std::env::temp_dir().join(format!("rustcut-{name}-{}", std::process::id()));
    std::fs::write(&tmp, raw).unwrap();
    let px = format!("{}x{}", size.0, size.1);
    let from = ["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &px, "-i", tmp.to_str().unwrap()];
    let how = format!("tile={tiles}:padding=4");
    make(&[&from[..], &["-vf", &how, "-frames:v", "1", "-pix_fmt", "rgb24"]].concat(), std::path::Path::new(&format!("shots/{name}.png")));
    std::fs::remove_file(tmp).unwrap();
}
