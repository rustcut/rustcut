use super::*;
use crate::media::tests::{clear, dir, make};
use crate::model::fuzz::Dice;
use std::f64::consts::TAU;
use std::path::Path;

/// Somebody talks for so many seconds, with pauses and now louder, now softer. It is no voice, but it goes up and down like one.
/// `events`: from when to when, how many dB more, and whether it is laughing.
pub fn talk(secs: usize, seed: u64, events: &[(f64, f64, f64, bool)]) -> Vec<f64> {
    let mut d = Dice::new(seed);
    let mut out = vec![0f64; secs * RATE];
    let (mut at, mut left) = (0.0, 3.0);
    while at < secs as f64 {
        let event = events.iter().find(|e| (e.0..e.1).contains(&at));
        let laughs = event.is_some_and(|e| e.3);
        let long = if laughs { 0.1 } else { 0.08 + d.below(140) as f64 / 1000.0 };
        let gain = 10f64.powf((d.below(80) as f64 / 10.0 - 4.0 + event.map_or(0.0, |e| e.2)) / 20.0) * 0.06;
        let pitch = 120.0 + d.below(60) as f64 + event.map_or(0.0, |e| e.2 * 8.0);
        // shouting has more of the high ones
        let fall = if event.is_some_and(|e| e.2 > 6.0) { 0.4 } else { 1.1 };
        let from = (at * RATE as f64) as usize;
        for i in 0..(long * RATE as f64) as usize {
            let Some(v) = out.get_mut(from + i) else { break };
            let t = i as f64 / RATE as f64;
            let shape = (t / long * TAU / 2.0).sin();
            *v += (1..20).map(|k| (TAU * pitch * k as f64 * t).sin() / (k as f64).powf(fall)).sum::<f64>() * shape * gain;
        }
        let pause = if laughs { 0.1 } else { 0.02 + d.below(90) as f64 / 1000.0 };
        at += long + pause;
        left -= long + pause;
        if left < 0.0 && event.is_none() {
            at += 0.4 + d.below(1800) as f64 / 1000.0;
            left = 1.5 + d.below(4000) as f64 / 1000.0;
        }
    }
    out
}

/// A beat and a chord without end.
pub fn music(secs: usize, gain: f64) -> Vec<f64> {
    let mut d = Dice::new(5);
    let hit = |t: f64| (-t * 18.0).exp();
    (0..secs * RATE)
        .map(|i| {
            let t = i as f64 / RATE as f64;
            let chord = [220.0, 277.2, 329.6, 880.0].iter().map(|f| (TAU * f * t).sin()).sum::<f64>() * 0.2;
            let drums = (TAU * 60.0 * t).sin() * hit(t % 0.5) + (d.below(2000) as f64 / 1000.0 - 1.0) * hit((t + 0.25) % 0.5) * 0.5;
            (chord + drums) * gain
        })
        .collect()
}

pub fn wav(path: &Path, v: &[f64]) {
    let raw = path.with_extension("raw");
    let bytes: Vec<u8> = v.iter().flat_map(|v| ((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).collect();
    std::fs::write(&raw, bytes).unwrap();
    make(&["-f", "s16le", "-ar", &RATE.to_string(), "-ac", "1", "-i", raw.to_str().unwrap()], path);
    std::fs::remove_file(raw).unwrap();
}

fn add(a: &[f64], b: &[f64]) -> Vec<f64> {
    a.iter().zip(b).map(|(a, b)| a + b).collect()
}

fn heat(m: &Media) -> Heat {
    Heat::new(&liveliness(m, (0.0, m.dur), &|_| true).unwrap(), m)
}

/// how many of the events are in a suggestion, and how many suggestions have none
fn hits(found: &[Highlight], events: &[(f64, f64)]) -> (usize, usize) {
    let has = |h: &Highlight, e: &(f64, f64)| h.from < e.0 && h.to > e.1;
    for h in found {
        println!(
            "{:7.1} to {:7.1}, {:7.1} {:?} {}",
            h.from,
            h.to,
            h.peak,
            h.why,
            if events.iter().any(|e| has(h, e)) { "" } else { "FALSE" }
        );
    }
    (events.iter().filter(|e| found.iter().any(|h| has(h, e))).count(), found.iter().filter(|h| !events.iter().any(|e| has(h, e))).count())
}

#[test]
fn shouts_and_laughs_in_an_hour_are_found() {
    let d = dir("highlights");
    let events = [
        (300.0, 302.0, 14.0, false),
        (905.0, 909.0, 12.0, false),
        (1500.0, 1501.5, 16.0, false),
        (2210.0, 2213.0, 3.0, true),
        (3000.0, 3030.0, 11.0, false),
        (3400.0, 3403.0, 10.0, false),
    ];
    let voice = talk(3600, 1, &events);
    let places: Vec<(f64, f64)> = events.iter().map(|e| (e.0, e.1)).collect();
    for (name, sound) in [("talk", voice.clone()), ("game", add(&voice, &music(3600, 0.08)))] {
        let f = d.join(format!("{name}.wav"));
        wav(&f, &sound);
        let m = probe(&f).unwrap();
        let heat = heat(&m);
        for (many, secs) in [(6, 30.0), (6, 60.0), (6, 15.0), (20, 30.0)] {
            println!("{name}, {many} of {secs} s");
            let found = heat.pick(many, secs);
            // half a minute of shouting does not fit into less
            let whole = places.iter().copied().filter(|e| e.1 - e.0 < secs / 2.0);
            // laughing that is no louder than the game drowns in it
            let whole: Vec<(f64, f64)> = whole.filter(|e| name == "talk" || e.0 != 2210.0).collect();
            let (hit, wrong) = hits(&found, &whole);
            println!("found {hit} of {}", whole.len());
            assert!(found.iter().all(|h| h.to - h.from <= secs + 1e-6 && h.to - h.from > secs * 0.6 && h.from < h.peak && h.peak < h.to));
            assert!(found.iter().enumerate().all(|(i, a)| found[i + 1..].iter().all(|b| a.to <= b.from || b.to <= a.from)));
            assert!(found.iter().any(|h| h.from < 3030.0 && h.to > 3000.0), "the long one");
            assert!(hit == whole.len() && wrong <= 1, "{name} {many} {secs}: {hit}, {wrong}");
        }
    }
    clear(&d);
}

#[test]
fn what_is_loud_all_the_time_is_no_highlight() {
    let d = dir("steady");
    let noise = |n: usize| {
        let mut d = Dice::new(9);
        (0..n * RATE).map(|_| d.below(2000) as f64 / 2000.0 - 0.5).collect::<Vec<f64>>()
    };
    let quiet_then_loud: Vec<f64> =
        add(&talk(900, 3, &[]), &music(900, 0.02)).iter().enumerate().map(|(i, v)| if i > 400 * RATE { v * 6.0 } else { *v }).collect();
    for (name, sound, most) in [
        ("music", music(900, 0.5), 0),
        ("noise", noise(900), 0),
        ("tone", (0..900 * RATE).map(|i| (i as f64 * 0.3).sin() * 0.9).collect(), 0),
        ("silence", vec![0.0; 900 * RATE], 0),
        ("talking", talk(900, 2, &[]), 2),
        ("a louder half", quiet_then_loud, 2),
    ] {
        let f = d.join("a.wav");
        wav(&f, &sound);
        let found = heat(&probe(&f).unwrap()).pick(20, 30.0);
        println!("{name}: {}", found.len());
        hits(&found, &[]);
        assert!(found.len() <= most, "{name}: {found:?}");
    }
    clear(&d);
}

#[test]
fn a_video_without_sound_goes_by_its_picture() {
    let d = dir("moves");
    let f = d.join("a.mp4");
    // something walks through all the time, and twice everything changes
    let film = "color=black:s=128x72:r=10:d=1200,format=yuv420p,geq=lum='if(between(T,400,410)+between(T,900,904),mod(N*97,211),if(lt(abs(X-mod(T*30,128)),4),220,60))':cb=128:cr=128";
    make(&["-f", "lavfi", "-i", film, "-g", "20", "-pix_fmt", "yuv420p"], &f);
    let m = probe(&f).unwrap();
    let all = liveliness(&m, (0.0, m.dur), &|_| true).unwrap();
    assert!(all.ears.is_empty() && all.moves.len() > 11000, "{}", all.moves.len());
    // the same file as if it was one of hours, by its key frames
    let long = Media { fps: 1e9, ..m.clone() };
    for m in [&m, &long] {
        let found = heat(m).pick(5, 30.0);
        assert_eq!(hits(&found, &[(400.0, 410.0), (900.0, 904.0)]), (2, 0));
        assert!(found.iter().all(|h| h.why == [Reason::Moves]));
    }
    // only a part of it is asked for
    let part = Heat::new(&liveliness(&m, (700.0, 1000.0), &|_| true).unwrap(), &m).pick(5, 15.0);
    assert!(part.len() == 1 && (895.0..905.0).contains(&part[0].peak), "{part:?}");
    clear(&d);
}

#[test]
fn several_tracks_short_ones_and_what_can_not_be_read() {
    let d = dir("oddlight");
    let (a, b, f) = (d.join("game.wav"), d.join("voice.wav"), d.join("both.mkv"));
    wav(&a, &music(600, 0.5));
    wav(&b, &talk(600, 4, &[(250.0, 253.0, 14.0, false)]).iter().map(|v| v * 0.3).collect::<Vec<_>>());
    // the voice has a track of its own, a game is louder
    make(&["-i", a.to_str().unwrap(), "-i", b.to_str().unwrap(), "-map", "0:a", "-map", "1:a", "-c:a", "flac"], &f);
    let m = probe(&f).unwrap();
    assert_eq!(m.sounds.len(), 2);
    let found = heat(&m).pick(5, 30.0);
    assert!(hits(&found, &[(250.0, 253.0)]).0 == 1 && found.len() < 4);
    // somebody stops it
    let t = std::time::Instant::now();
    liveliness(&m, (0.0, m.dur), &|x| x < 0.01).unwrap();
    println!("stopped after {:?}", t.elapsed());
    // shorter than what was asked for
    let f = d.join("short.wav");
    wav(&f, &talk(20, 4, &[(12.0, 15.0, 14.0, false)]));
    let found = heat(&probe(&f).unwrap()).pick(5, 60.0);
    assert!(found.len() == 1 && found[0].from == 0.0 && (19.0..20.1).contains(&found[0].to), "{found:?}");
    assert_eq!(heat(&probe(&f).unwrap()).pick(5, 15.0).len(), 1);
    // it is gone, or is no video at all
    let m = probe(&f).unwrap();
    std::fs::write(&f, "nothing").unwrap();
    assert!(liveliness(&m, (0.0, m.dur), &|_| true).is_err());
    std::fs::remove_file(&f).unwrap();
    assert!(liveliness(&m, (0.0, m.dur), &|_| true).is_err());
    clear(&d);
}

/// RUSTCUT_FOOTAGE=file cargo test highlights_in_footage -- --ignored --nocapture: how long it takes and what it finds.
#[test]
#[ignore]
fn highlights_in_footage() {
    let m = probe(Path::new(&std::env::var("RUSTCUT_FOOTAGE").unwrap())).unwrap();
    let t = std::time::Instant::now();
    let all = liveliness(&m, (0.0, m.dur), &|_| true).unwrap();
    println!("{:.0} s of {} sounds in {:?}", m.dur, all.ears.len(), t.elapsed());
    let t = std::time::Instant::now();
    let heat = Heat::new(&all, &m);
    println!("compared in {:?}", t.elapsed());
    let t = std::time::Instant::now();
    hits(&heat.pick(20, 30.0), &[]);
    println!("chosen in {:?}", t.elapsed());
    let memory = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    println!("{}", memory.lines().find(|l| l.starts_with("VmHWM")).unwrap_or(""));
}

/// HOURS=8 OUT=~/some.wav cargo test a_long_recording -- --ignored: a voice over a game, with a shout every ten minutes or so.
#[test]
#[ignore]
fn a_long_recording() {
    let secs = (std::env::var("HOURS").unwrap().parse::<f64>().unwrap() * 3600.0) as usize;
    let events: Vec<(f64, f64, f64, bool)> = (0..secs / 600)
        .map(|i| (i as f64 * 600.0 + 200.0 + (i * 137 % 300) as f64, [2.0, 4.0, 9.0][i % 3], i))
        .map(|(t, long, i)| (t, t + long, 10.0 + (i % 4) as f64 * 2.0, false))
        .collect();
    println!("{:?}", events.iter().map(|e| e.0).collect::<Vec<_>>());
    wav(Path::new(&std::env::var("OUT").unwrap()), &add(&talk(secs, 7, &events), &music(secs, 0.06)));
}
