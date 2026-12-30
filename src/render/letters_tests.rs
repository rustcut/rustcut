//! Letters that change while a text comes in: what one sees must not jump, flicker or shake.
use super::*;
use crate::model::*;

const FPS: Fps = Fps { num: 30, den: 1 };

fn text(words: &str, m: Motion, len: i64) -> Clip {
    let style = TextStyle { text: words.into(), size: 120.0, ..Default::default() };
    let mut c = Clip::new(4, Kind::Text(style), 0, len);
    if MotionKind::LOOP.contains(&m.kind) {
        c.anim_loop.push(m)
    } else {
        c.anim_in.push(m)
    }
    c
}

#[test]
fn mixed_up_signs_keep_every_letter_in_its_place() {
    let mut t = Text::default();
    for words in ["Winter illusion 2027", "Жёлтый щит, 100 %", "Να είσαι καλά"] {
        let c = text(words, Motion { len: 45, ..Motion::new(MotionKind::Scramble, FPS) }, 90);
        let s = c.style(0.0).unwrap();
        let rest = t.letters(&s, 1920, 1080);
        let light = |l: &Letters| l.frame.data[..(l.frame.w * l.frame.h * 4) as usize].chunks(4).map(|p| p[3] as u64).sum::<u64>() as f32;
        let (mut last, mut most, mut others) = (light(&rest), 0f32, 0);
        for f in 0..45 {
            let now = t.letters(&c.scrambled(&s, f as f64, 0, FPS), 1920, 1080);
            assert_eq!((now.frame.w, now.frame.h, &now.names), (rest.frame.w, rest.frame.h, &rest.names), "{words} at {f}");
            let wide = |b: &[f32; 4]| (b[2] - b[0]) * rest.frame.w as f32;
            for (a, b) in now.boxes.iter().zip(&rest.boxes).filter(|b| b.1[0] < b.1[2]) {
                let off = ((a[0] + a[2]) - (b[0] + b[2])).abs() / 2.0 * rest.frame.w as f32;
                assert!(
                    off < 14.0 && (wide(a) - wide(b)).abs() < 48.0,
                    "{words} at {f}: a letter is {off} away, {} for {}",
                    wide(a),
                    wide(b)
                );
            }
            let now = light(&now);
            if f > 0 {
                most = most.max((now - last).abs() / last);
            }
            (last, others) = (now, others + (now != light(&rest)) as usize);
        }
        println!("{words}: from one picture to the next the light changes by {:.1} %", most * 100.0);
        assert!(most < 0.12 && others > 30, "{words}: {most}, {others} pictures with other signs");
    }
}

#[test]
fn mixed_up_signs_stay_on_a_circle_and_in_a_column() {
    let mut t = Text::default();
    for (flow, bend) in [(Flow::Across, 0.8), (Flow::Down, 0.0), (Flow::Turned, 0.0)] {
        let c = text("Winter illusion", Motion { len: 45, ..Motion::new(MotionKind::Scramble, FPS) }, 90);
        let s = TextStyle { flow, bend, ..c.style(0.0).unwrap().into_owned() };
        let rest = t.letters(&s, 1920, 1080);
        let mids = |l: &Letters| -> Vec<[f32; 2]> {
            let of = |b: &[f32; 4]| [(b[0] + b[2]) / 2.0 * l.frame.w as f32, (b[1] + b[3]) / 2.0 * l.frame.h as f32];
            l.boxes.iter().map(of).collect()
        };
        let mut others = 0;
        for f in (0..45).step_by(4) {
            let now = t.letters(&c.scrambled(&s, f as f64, 0, FPS), 1920, 1080);
            assert_eq!((now.frame.w, now.frame.h, &now.turns), (rest.frame.w, rest.frame.h, &rest.turns), "{flow:?} at {f}");
            for (a, b) in mids(&now).iter().zip(mids(&rest)).filter(|x| x.1[0].is_finite() && x.1[0].abs() < 1e5) {
                assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 45.0, "{flow:?} at {f}: {a:?} {b:?}");
            }
            others += (now.frame.data != rest.frame.data) as usize;
        }
        assert!(others > 5, "{flow:?} {others}");
    }
}

/// Up is where the top of a word is, wherever it stands.
#[test]
fn words_bounce_away_from_a_circle() {
    let mut t = Text::default();
    let words = "one two six ten";
    for (flow, bend) in [(Flow::Across, 0.9), (Flow::Across, -0.9), (Flow::Turned, 0.0), (Flow::Down, 0.0)] {
        let l = t.letters(&TextStyle { text: words.into(), flow, bend, ..Default::default() }, 1920, 1080);
        let all = letters::units(words, &l.names, &l.boxes, &l.turns);
        let c = text(words, Motion { len: 60, each: Each::Word, ..Motion::new(MotionKind::LettersBounce, FPS) }, 90);
        let size = (l.frame.w as f32, l.frame.h as f32);
        let u = place(&c, 0.0, &[], size, (1920.0, 1080.0));
        for n in [0, 4, 8, 12] {
            let unit = all[n][1];
            // a moment at which it is still high up and has its own form
            let poses = [(Pose { shift: [0.0, -1.0], ..Pose::REST }, unit)];
            let (a, b) = (u.at(0.5, 0.5), u.letter(n, l.boxes[n], &poses, size, l.size).at(0.5, 0.5));
            let way = [(b[0] - a[0]) / l.size, (b[1] - a[1]) / l.size];
            let hoped = [unit.lies.sin(), -unit.lies.cos()];
            assert!((way[0] - hoped[0]).hypot(way[1] - hoped[1]) < 0.01, "{flow:?} {bend} {n}: {way:?} {hoped:?}");
        }
        let lies: Vec<f32> = [0, 4, 8, 12].map(|n| all[n][1].lies).to_vec();
        match flow {
            Flow::Down => assert_eq!(lies, [0.0; 4]),
            Flow::Turned => assert!(lies.iter().all(|l| (l - std::f32::consts::FRAC_PI_2).abs() < 1e-4)),
            Flow::Across => assert!(lies.is_sorted_by(|a, b| (a < b) == (bend > 0.0)) && lies[0].abs() > 1.5, "{lies:?}"),
        }
        // the whole line stands upright on its circle
        assert!(flow != Flow::Across || all[0][2].lies.abs() < 0.05);
    }
}

#[test]
fn a_number_that_counts_stands_still() {
    let mut t = Text::default();
    let c = text("1,250 people", Motion { len: 60, ease: Ease::Linear, from: 9999.0, ..Motion::new(MotionKind::Counter, FPS) }, 90);
    let mut last = None;
    for f in 0..90 {
        let s = c.style(f as f64).unwrap();
        let l = t.letters(&s, 1920, 1080);
        let p = l.names.iter().position(|n| n.1 == 6).unwrap();
        let at = [l.frame.w as f32, l.frame.h as f32, l.boxes[p][0] * l.frame.w as f32];
        let was = *last.get_or_insert(at);
        assert!(at.iter().zip(was).all(|(a, b)| (a - b).abs() < 0.01), "{} is {at:?}, it was {was:?}", s.text);
    }
}

#[test]
fn words_and_lines_move_as_one() {
    let mut t = Text::default();
    let words = "Two words\n\nand a line";
    let l = t.letters(&TextStyle { text: words.into(), ..Default::default() }, 1920, 1080);
    let all = letters::units(words, &l.names, &l.boxes, &l.turns);
    let of = |k: usize| all.iter().map(|u| u[k].nth).collect::<Vec<_>>();
    // a space belongs to the word before it
    assert_eq!(of(1), [0, 0, 0, 0, 1, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 4, 4, 4, 4]);
    assert_eq!((of(2)[8], of(2)[9], all[0].map(|u| u.of)), (0, 1, [19, 5, 2]));
    let c = |each: Each| text(words, Motion { len: 30, each, ..Motion::new(MotionKind::LettersGather, FPS) }, 90);
    let u = place(&c(Each::Word), 0.0, &[], (l.frame.w as f32, l.frame.h as f32), (1920.0, 1080.0));
    for (each, same) in [(Each::Letter, 1), (Each::Word, 4), (Each::Line, 9)] {
        let c = c(each);
        // where the first letters have gone to, all of one unit by the same way and turned around the same middle
        let mats: Vec<[[f32; 2]; 3]> = (0..9)
            .map(|i| u.letter(i, l.boxes[i], &c.letter(4.0, 0, FPS, &all[i]), (l.frame.w as f32, l.frame.h as f32), l.size))
            .map(|u| [u.at(0.0, 0.0), u.at(1.0, 0.0), u.at(0.0, 1.0)])
            .collect();
        assert_eq!(mats.iter().take_while(|m| **m == mats[0]).count(), same, "{each:?}");
    }
    // however few there are, the last one is there when the time is over and not long before
    for (n, each) in [(1, Each::Line), (2, Each::Word), (7, Each::Word)] {
        let c = c(each);
        let me = |nth| [Unit { nth, of: n, area: [0.0, 0.0, 1.0, 1.0], lies: 0.0 }; 3];
        assert!(c.letter(28.0, 0, FPS, &me(n - 1))[0].0 != Pose::REST && c.letter(30.0, 0, FPS, &me(n - 1))[0].0 == Pose::REST);
    }
}

#[test]
fn credits_roll_by_whole_pixels() {
    for (h, len, canvas) in [(2620.0, 600, 1080), (400.0, 45, 1080), (19_500.0, 1800, 1080), (3001.0, 777, 1920), (90.0, 3000, 720)] {
        let mut p = Project { w: 1920, h: canvas, magnetic: false, ..Default::default() };
        let id = p.id();
        let mut c = text("Credits", Motion::new(MotionKind::Credits, FPS), len);
        (c.id, c.anim_loop[0]) = (id, c.fitted(c.anim_loop[0].clone()));
        c.anim(Param::Y).v = 0.1;
        p.place_above(c);
        // from where to where it is on a canvas that is `k` times as large
        let at = |p: &Project, f: i64, k: f32| {
            let c = p.tracks.iter().find_map(|t| Some(&t.clips[t.at(f)?])).unwrap();
            let t = (f - c.start) as f64;
            let size = (p.w as f32 * k, p.h as f32 * k);
            let u = row_in(c, t, &c.poses(t, 0, p.fps), (900.0 * k, h * k), size, Way { px: k, ..Default::default() })[0].u;
            [u.at(0.0, 0.0)[1] / k, u.at(0.0, 1.0)[1] / k]
        };
        let all: Vec<[f32; 2]> = (0..len).map(|f| at(&p, f, 1.0)).collect();
        assert_eq!(all[0][0], canvas as f32, "it begins right below the picture");
        // so slow that it only moves in every so manieth frame
        let every = all.iter().position(|a| a[0] != all[0][0]).unwrap();
        let step = all[0][0] - all[every][0];
        assert!(step == step.round() && (every == 1 || step == 1.0), "{step} pixels in {every} frames");
        assert!(all.windows(every + 1).all(|w| (w[0][0] - w[every][0] - step).abs() < 0.01), "always the same way");
        let gone = all.iter().position(|a| a[1] <= step).unwrap_or(all.len() - 1) as f32;
        println!("{h} high in {len} frames: {step} pixels in {every}, gone after {gone}");
        assert!(all[all.len() - 1][1] <= step + 0.01, "and is gone at the end, {:?}", all.last());
        assert!(gone > len as f32 * 0.5, "no faster than it has to be");
        assert!((0..len).step_by(7).all(|f| (at(&p, f, 0.37)[0] - all[f as usize][0]).abs() < 0.05), "a small preview shows the same");
        // a cut changes nothing
        let new = p.split(id, len / 3).unwrap();
        assert!((0..len).all(|f| at(&p, f, 1.0) == all[f as usize]) && p.clip(new).unwrap().anim_loop[0].done == len / 3);
    }
}

/// Three hundred lines, folded on the graphics card: every picture is the one before it, moved by the same whole number of pixels.
#[test]
fn credits_do_not_shake() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    r.text.most = 2048;
    let lines: Vec<String> = (0..100).map(|i| format!("Role {i}: Somebody {i}")).collect();
    let mut p = Project { w: 640, h: 360, magnetic: false, ..Default::default() };
    let mut c = text(&lines.join("\n"), Motion::new(MotionKind::Credits, FPS), 2000);
    c.anim_loop[0].len = c.len;
    if let Kind::Text(s) = &mut c.kind {
        s.size = 66.0;
        s.set_as_credits();
    }
    assert_eq!(c.words().unwrap().lines().count(), 299);
    let natural = r.natural(&p, &c);
    let (far, step) = roll_of(&p, &c, &c.anim_loop[0], 0.0, natural);
    p.place_above(c);
    println!("{far} pixels, {step} a frame");
    assert!(far > 7000.0 && step == 4.0);
    let start = std::time::Instant::now();
    let mut shot = |f: i64| {
        assert!(r.draw(&p, f, (640, 360), true));
        r.grab(false).read(&gpu).unwrap()
    };
    let row = 640 * 4;
    let mut ink = 0;
    for f in [60, 400, 507, 508, 1000, 1700] {
        let (a, b) = (shot(f), shot(f + 1));
        ink += a.chunks(4).filter(|p| p[0] > 200).count();
        let off = a[4 * row..].iter().zip(&b[..b.len() - 4 * row]).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(off <= 2, "from {f} to the next one something else changes, by {off}");
    }
    println!("{ink} bright pixels, {:?} for twelve pictures", start.elapsed());
    assert!(ink > 10_000);
    let empty = |px: Vec<u8>| px.chunks(4).all(|p| p[0] < 5);
    assert!(empty(shot(0)) && empty(shot(1999)), "it comes from outside and goes there");
}

/// What a mixed up text costs is not kept.
#[test]
fn a_text_that_changes_in_every_picture_is_kept_once() {
    let mut r = Renderer::new(Gpu::headless().unwrap());
    let mut p = Project { w: 640, h: 360, magnetic: false, ..Default::default() };
    let mut c = text("Winter 1,250", Motion { len: 60, ..Motion::new(MotionKind::Scramble, FPS) }, 90);
    c.anim_in.push(Motion { len: 60, ..Motion::new(MotionKind::Counter, FPS) });
    p.place_above(c);
    let mut first = vec![];
    for f in 0..60 {
        r.draw(&p, f, (640, 360), true);
        assert!(r.kept_texts() <= 2, "{} at {f}", r.kept_texts());
        if f == 20 {
            first = r.grab(false).read(&r.gpu.clone()).unwrap();
        }
    }
    let mut again = Renderer::new(Gpu::headless().unwrap());
    again.draw(&p, 20, (640, 360), true);
    assert!(again.grab(false).read(&again.gpu.clone()).unwrap() == first, "an export begins anywhere and finds the same signs");
}
