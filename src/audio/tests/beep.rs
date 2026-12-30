//! Hidden words: the voice is gone, a tone of 1 kHz is there, and only there.
use super::*;

/// what the tone has to be for a voice of 0.4: 3 dB below it
const TONE: f32 = 0.4 * std::f32::consts::FRAC_1_SQRT_2;

/// how high a tone of this frequency is in the sound
fn height(v: &[Frame], freq: f32) -> f32 {
    let sum = |f: fn(f32) -> f32| v.iter().enumerate().map(|(i, x)| x[0] * f(TAU * freq * i as f32 / SR as f32)).sum::<f32>();
    2.0 * sum(f32::sin).hypot(sum(f32::cos)) / v.len() as f32
}
/// Three seconds of a voice at 0.4, each with another tone: 200, 300 and 500 Hz. The second in the middle is the word.
fn voice(s: &mut Studio) -> Id {
    s.media(3.0, |i| 0.4 * (TAU * [200.0, 300.0, 500.0][(i as usize / SR as usize).min(2)] * i / SR as f32).sin())
}
fn hide(s: &mut Studio, m: Id, on: bool) {
    let said = |text: &str, n: i64| Said { text: text.into(), start: n * 1000, end: n * 1000 + 1000, sure: 90 };
    let media = s.p.media.iter_mut().find(|o| o.id == m).unwrap();
    if media.talks.is_empty() {
        media.talks.push(Talk { words: Arc::new(vec![said("oh", 0), said("shit", 1), said("sorry", 2)]), ..Default::default() });
    }
    s.p.hide(&[WordId { media: m, talk: 0, n: 1 }], on);
}
fn secs(v: &[Frame], from: f32, to: f32) -> &[Frame] {
    &v[(from * SR as f32) as usize..(to * SR as f32) as usize]
}
fn apart(a: &[Frame], b: &[Frame]) -> f32 {
    a.iter().zip(b).map(|(a, b)| (a[0] - b[0]).abs()).fold(0.0, f32::max)
}

#[test]
fn a_tone_instead_of_the_word_and_nothing_else_changes() {
    #[derive(PartialEq)]
    enum With {
        Nothing,
        Tape,
        Keys,
        Cleaning,
    }
    use With::*;
    for (name, speed, reverse, with) in [
        ("plain", 1.0, false, Nothing),
        ("backwards", 1.0, true, Nothing),
        ("twice as fast", 2.0, false, Nothing),
        ("twice as fast and backwards", 2.0, true, Nothing),
        ("half as fast", 0.5, false, Nothing),
        ("like a tape", 2.0, false, Tape),
        ("by keyframes", 1.0, false, Keys),
        ("cleaned", 1.0, false, Cleaning),
    ] {
        let mut s = Studio::new("beep");
        let m = voice(&mut s);
        let id = s.clip(0, m, 0, 90, 0).id;
        s.p.set_speed(id, speed);
        let c = s.p.clip_mut(id).unwrap();
        (c.reverse, c.tape) = (reverse, with == Tape);
        match with {
            Cleaning => c.sound_effects.push(effect(Fx::Isolate(Isolate::default()))),
            Keys => s.p.remap(id),
            _ => {}
        }
        let speed = speed as f32;
        let n = (3.0 / speed * SR as f32) as usize;
        let before = s.mix(0, n, 512);
        hide(&mut s, m, true);
        let after = s.mix(0, n, 512);
        let (a, b) = (1.0 / speed, 2.0 / speed);
        let word = secs(&after, a, b);
        let left = [200.0, 300.0, 500.0].map(|f| height(word, f)).into_iter().fold(0.0, f32::max);
        println!("{name}: tone {:.4}, {left:.5} of the voice is left", height(word, 1000.0));
        near(height(word, 1000.0), TONE, 0.01);
        assert!(left < 0.003);
        for (from, to) in [(a, a + 0.02), (b - 0.02, b)] {
            near(height(secs(&after, from, to), 1000.0), TONE, 0.02);
        }
        if with == Cleaning {
            continue;
        }
        // the fade takes 5 ms of the file, and at another speed the sound is made of pieces that lie up to 13 ms beside their place
        let kept = speed != 1.0 && with != Tape;
        let room = 0.0055 / speed + if kept { 0.033 } else { 0.0 };
        for (from, to) in [(0.0, a - room), (b + room, 3.0 / speed)] {
            let off = apart(secs(&before, from, to), secs(&after, from, to));
            assert!(off < 1e-6, "a neighbour is {off} off");
        }
        assert!(jump(&after) < 0.06, "no click: {}", jump(&after));
        if !kept {
            // a seek lands anywhere
            let at = (a * SR as f32) as usize + 1234;
            assert!(apart(&s.mix(at as i64, 5000, 77), &after[at..]) < 1e-4);
        }
        hide(&mut s, m, false);
        assert_eq!(apart(&s.mix(0, n, 512), &before), 0.0);
    }
}

#[test]
fn the_tone_goes_by_the_clip_and_music_goes_on() {
    let mut s = Studio::new("beepvolume");
    let m = voice(&mut s);
    s.clip(0, m, 0, 90, 0);
    s.tone(1, 700.0, 0.1);
    hide(&mut s, m, true);
    let tone = |s: &Studio, want: f32| {
        let all = s.mix(0, 3 * SR as usize, 512);
        near(height(secs(&all, 1.0, 2.0), 700.0), 0.1, 0.002);
        near(height(secs(&all, 1.0, 2.0), 1000.0), want, 0.002);
    };
    tone(&s, TONE);
    s.p.tracks[0].clips[0].anim(Param::Volume).v = 0.5;
    tone(&s, TONE / 2.0);
    s.p.tracks[0].volume = 0.5;
    tone(&s, TONE / 4.0);
    s.p.tracks[0].clips[0].set_gain(6.0206);
    tone(&s, TONE / 2.0);
    s.p.tracks[0].mute = true;
    tone(&s, 0.0);
    s.p.tracks[0].mute = false;
    s.p.tracks[0].clips[0].muted = true;
    tone(&s, 0.0);
}

#[test]
fn compound_clips_stems_and_playing_backwards() {
    let mut s = Studio::new("beepnested");
    let m = voice(&mut s);
    let id = s.clip(0, m, 0, 90, 0).id;
    s.tone(1, 700.0, 0.1);
    let check = |v: &[Frame]| {
        near(height(secs(v, 1.0, 2.0), 1000.0), TONE, 0.01);
        assert!(height(secs(v, 1.0, 2.0), 300.0) < 0.002);
        near(height(secs(v, 0.1, 0.9), 200.0), 0.4, 0.01);
    };
    // what was mixed before must not be heard again
    let (line, _) = s.p.make_compound(&[id].into()).unwrap();
    s.p.settle_lines();
    near(height(secs(&s.mix(0, 3 * SR as usize, 512), 1.0, 2.0), 300.0), 0.4, 0.01);
    hide(&mut s, m, true);
    check(&s.mix(0, 3 * SR as usize, 512));
    s.p.take_apart(&[line].into());

    let all = stems(&s.p, By::Track);
    let mut out = vec![vec![0f32; 6 * SR as usize]; all.len()];
    s.bank.wait_all(&s.p, &AtomicBool::new(false)).unwrap();
    Splitter::new(&s.p, &all, By::Track, 1.0).mix(&s.p, &s.bank, 0, &mut out, 2).unwrap();
    let stem = out.iter().map(|v| bytemuck::cast_slice::<f32, Frame>(v)).find(|v| height(secs(v, 1.0, 2.0), 700.0) < 0.01);
    check(stem.unwrap());

    let mut back = vec![[0f32; 2]; 3 * SR as usize];
    Mixer::new(None).mix(&s.p, &s.bank, 3 * SR - 1, -1, &mut back);
    back.reverse();
    check(&back);

    // what a track sounds like with its effects is kept too
    let mine = |t: &Track| t.clips.iter().any(|c| c.kind == Kind::Media(m));
    let t = s.p.tracks.iter().position(mine).unwrap();
    s.p.tracks[t].effects = vec![effect(Fx::Isolate(Isolate::default()))];
    let tone = |s: &Studio| {
        let alone = s.bank.alone(&s.p, t, true).ok().flatten().unwrap();
        height(secs(alone.samples(), 1.0, 2.0), 1000.0)
    };
    near(tone(&s), TONE, 0.01);
    hide(&mut s, m, false);
    near(tone(&s), 0.0, 0.01);
}
