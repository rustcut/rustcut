use super::*;

/// Three words of a low voice with 100 ms of nearly nothing between them. The times that were written down are off by up to 60 ms.
fn speech(s: &mut Studio) -> Id {
    // each swells and dies away in 10 ms
    let on = |t: f32| {
        [(0.52, 0.86), (0.96, 1.40), (1.50, 1.90)].map(|r| ((t - r.0).min(r.1 - t) * 100.0).clamp(0.0, 1.0)).into_iter().sum::<f32>()
    };
    let m = s.media(3.0, |i| (0.004 + 0.5 * on(i / SR as f32)) * (TAU * 130.0 * i / SR as f32 + 0.7).sin());
    let said = |text: &str, start, end| Said { text: text.into(), start, end, sure: 90 };
    let words = vec![said("one", 500, 800), said("two", 900, 1420), said("three", 1520, 1900)];
    s.p.media.iter_mut().filter(|o| o.id == m).for_each(|o| o.talks = vec![Talk { words: Arc::new(words.clone()), ..Default::default() }]);
    m
}

#[test]
fn a_word_goes_without_a_click_and_without_a_letter_of_the_next() {
    for fps in [24, 30, 60] {
        let mut s = Studio::new("wordcut");
        s.p.fps = Fps { num: fps, den: 1 };
        let m = speech(&mut s);
        s.clip(0, m, 0, 3 * fps as i64, 0);
        s.mix(0, 100, 100);
        let t = s.p.transcript();
        let cuts = t.without(&s.p, &|i| i == 1, true, &|c, k| level(&s.p, &s.bank, c, k));
        let (a, b) = cuts[0];
        let secs = |f: i64| s.p.fps.secs(f);
        println!("{fps} fps: cut from {:.3} to {:.3} s", secs(a), secs(b));
        assert!((0.86..=0.96).contains(&secs(a)) && (1.40..=1.50).contains(&secs(b)), "{} {}", secs(a), secs(b));
        for f in [a, b] {
            assert!(level(&s.p, &s.bank, &s.p.tracks[0].clips[0], f as f64).unwrap() < -45.0, "it is cut where it is quiet");
        }
        s.p.cut_out(&cuts);
        let out = s.mix(0, 2 * SR as usize, 1024);
        let steepest = 0.504 * TAU * 130.0 / SR as f32;
        assert!(jump(&out) < steepest * 1.05, "{} instead of {steepest}", jump(&out));
        let words = rms(&out[(0.55 * SR as f32) as usize..(0.85 * SR as f32) as usize])[0];
        near(words, 0.5 / 2f32.sqrt(), 0.01);
    }
}

#[test]
fn a_cut_in_the_middle_of_a_wave_does_not_click() {
    let mut s = Studio::new("wavecut");
    let m = s.media(4.0, |i| 0.8 * (TAU * 100.0 * i / SR as f32).sin());
    s.clip(0, m, 0, 30, 0);
    let c = s.clip(0, m, 30, 30, 0);
    (c.src_in, c.seam) = (2.0025, Seam::Soft); // from 0 straight to the top of a wave
    let slope = 0.8 * TAU * 100.0 / SR as f32;
    let out = s.mix(0, 2 * SR as usize, 512);
    assert!(jump(&out) < slope + 0.8 / 100.0, "{} instead of {slope}", jump(&out));
    // it is as short as nobody hears: 5 ms later all is there
    near(peak(&out[SR as usize + 240..SR as usize + 1200]), 0.8, 1e-3);
    // a clip that is only cut in two sounds as before, at every speed, backwards and by keyframes
    for (speed, back, keys) in [(1.0, false, false), (1.5, false, false), (1.0, true, false), (1.0, false, true)] {
        s.p.tracks[0].clips.clear();
        let id = s.clip(0, m, 0, 60, 0).id;
        s.p.set_speed(id, speed);
        s.p.clip_mut(id).unwrap().reverse = back;
        if keys {
            s.p.remap(id);
        }
        let whole = s.mix(0, SR as usize, 512);
        s.p.split(id, 17);
        let two = s.mix(0, SR as usize, 512);
        let off = whole.iter().zip(&two).map(|(a, b)| (a[0] - b[0]).abs()).fold(0.0, f32::max);
        assert!(off < 1e-3, "{speed} {back} {keys}: {off}");
    }
}

#[test]
fn a_loop_of_whole_waves_has_no_holes() {
    // 100 Hz, and each clip begins at the same place of a wave as the one before it ends: only the words of a transcript get a fade
    let mut s = Studio::new("loops");
    let wave = |i: f32| 0.8 * (TAU * 100.0 * i / SR as f32 + 1.0).sin();
    let m = s.media(4.0, wave);
    for k in 0..4 {
        s.clip(0, m, k * 15, 15, 30);
    }
    let out = s.mix(0, 2 * SR as usize, 512);
    let first = |i: i64| wave((SR + i % (SR / 2)) as f32);
    for i in EDGE_OF_A_CLIP..2 * SR - EDGE_OF_A_CLIP {
        near(out[i as usize][0], first(i), 1e-4);
    }
}
const EDGE_OF_A_CLIP: i64 = 128;
