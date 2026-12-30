use super::*;
use crate::audio::Pcm;
use crate::media::tests::{clear, dir};
use crate::model::SR;

/// stands in for a voice: a tone, a tenth of a second for each letter, with silence around it
pub const ID: &str = "test";

pub fn voice(lang: &str) -> Voice {
    Voice { id: ID.into(), name: format!("Test {lang}"), lang: lang.into() }
}

pub fn say(text: &str, speed: f32, to: &Path) -> Result<(), String> {
    const RATE: usize = 16000;
    if text.contains("fail") {
        return Err("it failed".into());
    }
    let n = (text.chars().count() as f32 * 0.1 / speed * RATE as f32) as usize;
    let tone = (0..n).map(|i| ((i as f32 * 440.0 / RATE as f32 * std::f32::consts::TAU).sin() * 8000.0) as i16);
    let quiet = std::iter::repeat_n(0, RATE / 2);
    write_wav(&quiet.clone().chain(tone).chain(quiet).collect::<Vec<_>>(), RATE as u32, to)
}

fn sound(path: &Path) -> Pcm {
    decode(path, Heard::plain(), 2, &[]).unwrap()
}

#[test]
fn silence_around_a_voice_is_left_out() {
    let d = dir("voice");
    let f = read(&voice("en"), "ten or so.", 1.0, 0.0, &d).unwrap();
    let s = sound(&f);
    let secs = s.samples().len() as f64 / SR as f64;
    assert!((1.0..1.12).contains(&secs), "{secs}");
    assert!((s.loudest(0..1000) - 8000.0 / 32768.0).abs() < 0.01, "as loud as it was made");
    let e = read(&voice("en"), " ... \n", 1.0, 0.0, &d).unwrap_err();
    assert_eq!(e, "There is nothing to read in this text");
    assert_eq!(read(&voice("en"), "fail", 1.0, 0.0, &d).unwrap_err(), "it failed");
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
    drop(s);
    clear(&d);
}

/// how often a voice swings in a second, from the shift at which its sound is most like itself, in the middle of what is loud
fn height(s: &Pcm) -> f64 {
    let x: Vec<f32> = s.samples().iter().map(|f| f[0]).collect();
    let wide = SR as usize / 10;
    let mut all: Vec<usize> = (0..(x.len() - 2 * wide) / wide)
        .map(|k| &x[k * wide..(k + 2) * wide])
        .filter(|p| p.iter().fold(0f32, |a, v| a.max(v.abs())) > 0.1)
        .filter_map(|p| {
            let like = |lag: usize| (0..wide).step_by(4).map(|i| (p[i] * p[i + lag]) as f64).sum::<f64>();
            (SR as usize / 400..SR as usize / 60).max_by(|a, b| like(*a).total_cmp(&like(*b)))
        })
        .collect();
    all.sort();
    SR as f64 / all[all.len() / 2] as f64
}

/// into the log at GitHub, also when all is well
fn tell(s: String) {
    let _ = std::io::Write::write_all(&mut std::io::stderr(), format!("{s}\n").as_bytes());
}

/// With a real voice of this computer. Without one there is nothing to try.
#[test]
fn a_real_voice_speaks() {
    let all = all();
    tell(format!("VOICES {}: {:?}", all.len(), all.iter().take(40).map(|v| (&v.name, &v.lang)).collect::<Vec<_>>()));
    let Some(v) = all.iter().find(|v| v.code() == "en") else { return };
    let d = dir("realvoice");
    let text = "Hello, this is a voice that reads a text on this computer.";
    let secs = |s: &Pcm| s.samples().len() as f64 / SR as f64;
    let make = |text: &str, speed, pitch| sound(&read(v, text, speed, pitch, &d).unwrap());
    let plain = make(text, 1.0, 0.0);
    tell(format!("VOICE {}: {:.2} s, {:.0} Hz, peak {:.2}", v.id, secs(&plain), height(&plain), plain.loudest(0..100_000)));
    assert!((1.8..7.0).contains(&secs(&plain)), "{}", secs(&plain));
    assert!(plain.loudest(0..100_000) > 0.05);
    let (fast, slow) = (make(text, 1.5, 0.0), make(text, 0.7, 0.0));
    tell(format!("VOICE quick {:.2} s, slow {:.2} s", secs(&fast), secs(&slow)));
    // those of a Mac do not get much slower than they like
    let slower = if cfg!(target_os = "macos") { 1.05 } else { 1.15 };
    assert!(secs(&fast) < secs(&plain) * 0.85 && secs(&slow) > secs(&plain) * slower);
    let (high, low) = (height(&make(text, 1.0, 4.0)), height(&make(text, 1.0, -4.0)));
    tell(format!("VOICE high {high:.0} Hz, low {low:.0} Hz"));
    // a compact voice of a Mac may not know how
    assert!(cfg!(target_os = "macos") || high > low * 1.2);

    // None of these may be a command: all of the words are read, so it takes about as long as plain ones.
    let words = "one two three four five six seven eight";
    let long = secs(&make(words, 1.0, 0.0));
    for odd in [
        "<silence msec=\"9000\"/> one two three four five six seven eight",
        "[[slnc 9000]] one two three four five six seven eight",
        "[[one]] two three four [[volm 0]] five six seven eight",
        "-o /tmp/x `one` $(two) \"three\" four; five | six & seven > eight",
    ] {
        let t = secs(&make(odd, 1.0, 0.0));
        tell(format!("VOICE {t:.2} s, plain {long:.2} s: {odd}"));
        assert!(t > long * 0.8 && t < long + 8.0, "{odd}: {t} {long}");
    }
    if let Some(ru) = all.iter().find(|v| v.code() == "ru") {
        let s = sound(&read(ru, "Привет, это голос, который читает текст.", 1.0, 0.0, &d).unwrap());
        tell(format!("VOICE {}: {:.2} s", ru.id, secs(&s)));
        assert!((1.3..7.0).contains(&secs(&s)), "{}", secs(&s));
    }
    let strange = Voice { id: "-v;rm".into(), name: "Nobody".into(), lang: "en".into() };
    assert!(read(&strange, "hello", 1.0, 0.0, &d).unwrap_err().contains("not on this computer"));
    drop((plain, fast, slow));
    clear(&d);
}
