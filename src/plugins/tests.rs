use super::test_plugin::{DELAY, FILE, LATER};
use super::*;
use crate::audio::tests::Studio;
use crate::audio::{CHUNK, Frame, Mixer};
use crate::model::*;
use std::sync::atomic::AtomicBool;

#[test]
#[ignore = "a process of its own, for the tests of plugins"]
fn the_other_side_of_a_plugin() {
    other_side();
}
pub fn other_side() {
    if let Some(file) = std::env::var_os("RUSTCUT_TEST_PLUGIN") {
        let look = std::env::var("RUSTCUT_TEST_LOOK").is_ok_and(|l| l == "true");
        _ = if look { super::look(file.as_ref()) } else { run(file.as_ref()) };
    }
}

/// One of them as an effect. Every test has a process of its own, or one that crashes would be seen in others.
pub fn plugin(test: &str, id: &str) -> Plugin {
    // the same ids are in all files here, what is behind the space is only for this list
    let whole = format!("clap:{id} {test}");
    know(&whole, &Path::new(FILE).join(test), false);
    named(whole, id)
}
fn vst3(test: &str, id: &str) -> Plugin {
    let whole = format!("vst3:{} {test}", test_vst3::id(id));
    know(&whole, &Path::new(FILE).join(test).with_extension("vst3"), false);
    named(whole, id)
}
fn vst2(test: &str, id: &str) -> Plugin {
    let file = Path::new(FILE).join(test).with_extension("vst");
    let own = look_into(&file).unwrap().into_iter().find(|a| a.name.to_lowercase() == id).unwrap().id;
    // the same ids are in all files here, what is behind the space is only for this list
    let whole = format!("{own} {test}");
    know(&whole, &file, false);
    named(whole, id)
}
fn named(whole: String, id: &str) -> Plugin {
    let p = Plugin::new(&whole, id, "rustcut");
    allow_plugin(&p, None);
    p
}
fn set(gain: f32) -> Option<PluginState> {
    PluginState::new(gain.to_le_bytes().to_vec())
}

/// A second of noise with this on its track.
fn studio(name: &str, effects: &[Plugin]) -> Studio {
    let mut s = Studio::new(name);
    let m = s.media(3.0, |i| ((i * 0.7).sin() + (i * 0.013).sin()) * 0.4);
    s.clip(0, m, 0, 90, 0);
    s.p.tracks[0].effects = effects.iter().map(|p| Effect::new(Fx::Plugin(*p))).collect();
    s.bank.wait_all(&s.p, &AtomicBool::new(false)).unwrap();
    s
}
fn mix(m: &mut Mixer, s: &Studio, from: i64, n: usize, block: usize) -> Vec<Frame> {
    let mut out = vec![[0f32; 2]; n];
    for (i, b) in out.chunks_mut(block).enumerate() {
        m.mix(&s.p, &s.bank, from + (i * block) as i64, 1, b);
    }
    out
}
fn most(a: &[Frame], b: &[Frame], k: f32) -> f32 {
    a.iter().zip(b).flat_map(|(a, b)| [a[0] - b[0] * k, a[1] - b[1] * k]).fold(0.0, |m, v| m.max(v.abs()))
}

#[test]
fn a_plugin_is_heard_and_its_delay_is_taken_out() {
    let plain = studio("plugin-plain", &[]);
    let dry = mix(&mut Mixer::new(None), &plain, 4800, 48000, 1024);
    assert!(dry.iter().any(|v| v[0].abs() > 0.3));
    let of = |id| plugin("heard", id);
    let late = |delay| Plugin { delay, ..of("late") };
    let all: [(&[Plugin], f32); 6] = [
        (&[of("half")], 0.5),
        (&[of("mono")], 0.5),
        (&[late(DELAY as u32)], 0.5),
        // the project thinks it is even later
        (&[late(3000)], 0.5),
        (&[of("half"), late(DELAY as u32)], 0.25),
        (&[late(DELAY as u32), of("half"), late(DELAY as u32)], 0.125),
    ];
    for (i, (effects, k)) in all.into_iter().enumerate() {
        let s = studio("plugin-heard", effects);
        for block in [1024, 700, 48000] {
            let wet = mix(&mut Mixer::new(None), &s, 4800, 48000, block);
            let off = most(&wet, &dry, k);
            assert!(off < 1e-6, "{i}, {block}: {off}, {:?}", failed());
        }
        assert_eq!(failed(), None);
    }
}

#[test]
fn a_jump_forgets_what_was_before() {
    let of = Plugin { delay: DELAY as u32, ..plugin("jump", "late") };
    let (s, plain) = (studio("plugin-jump", &[of]), studio("plugin-jump-plain", &[]));
    // only a player takes one that was used before, and it does not wait until it is loaded
    ready(of).unwrap();
    hurry(Duration::from_secs(10));
    let mut m = Mixer::new(None);
    mix(&mut m, &s, 0, 20000, 1024);
    for from in [60000, 0, 30000] {
        hurry(Duration::from_secs(10));
        let wet = mix(&mut m, &s, from, 9000, 1024);
        let dry = mix(&mut Mixer::new(None), &plain, from, 9000, 1024);
        assert!(most(&wet, &dry, 0.5) < 1e-6, "{from}");
    }
}

#[test]
fn what_crashes_or_hangs_takes_only_itself_with_it() {
    for (id, says) in [("crash", "has crashed"), ("broken", "didn't start"), ("hang", "has stopped responding")] {
        let test = format!("alone-{id}");
        let s = studio(&test, &[plugin(&test, "half"), plugin(&test, id)]);
        // an export stops with a sentence
        mix(&mut Mixer::new(None), &s, 0, 48000, 48000);
        let why = failed().unwrap_or_default();
        assert!(why.contains(says), "{id}: {why}");
        // a player goes on without it
        let mut m = Mixer::new(None);
        let begin = Instant::now();
        let mut out = vec![];
        for i in 0..46 {
            hurry(Duration::from_millis(5));
            out.extend(mix(&mut m, &s, i * 1024, 1024, 1024));
        }
        HURRY.set(None);
        assert!(begin.elapsed() < Duration::from_secs(10), "{id}: {:?}", begin.elapsed());
        assert!(out.iter().skip(20000).any(|v| v[0].abs() > 0.3), "{id}");
        assert_eq!(failed(), None);
    }
    let said = ALL.lock().unwrap().news.clone();
    assert!(said.iter().any(|n| n.contains("alone-crash") && n.contains("was restarted")), "{said:?}");
    // after the second time only somebody can say that it is worth another try
    let s = studio("alone-again", &[plugin("alone-crash", "crash")]);
    (0..2).for_each(|_| _ = mix(&mut Mixer::new(None), &s, 0, 48000, 48000));
    assert!(failed().is_some());
    again(&s.p);
    let e = &s.p.tracks[0].effects[0];
    assert_eq!(trouble(e), Some(No::Off));
    let (text, id) = ALL.lock().unwrap().offers.iter().find(|o| o.0.contains("alone-crash")).cloned().unwrap();
    assert!(text.contains("try it again") && id.contains("alone-crash"), "{text} {id}");
    try_again(&id);
    assert_eq!(trouble(e), None);
}

/// Plays for so long as a player does it, one block after the other in its time.
fn play(m: &mut Mixer, s: &Studio, from: i64, secs: f32) -> Vec<Frame> {
    let begin = Instant::now();
    let mut out = vec![];
    for i in 0..(secs * 48000.0 / 1024.0) as u64 {
        std::thread::sleep((begin + Duration::from_micros(i * 21333)).saturating_duration_since(Instant::now()));
        hurry(Duration::from_millis(5));
        out.extend(mix(m, s, from + i as i64 * 1024, 1024, 1024));
    }
    HURRY.set(None);
    out
}
/// seconds from the first to the last chunk with the plugin in it
fn stutters(out: &[Frame], dry: &[Frame]) -> f32 {
    let loud = |i: &usize| dry[i * CHUNK..][..CHUNK].iter().any(|v| v[0].abs() > 0.1);
    let has = |i: &usize| most(&out[i * CHUNK..][..CHUNK], &dry[i * CHUNK..], 1.0) > 0.02;
    let mut all = (0..out.len() / CHUNK).filter(loud).filter(has);
    let first = all.next().unwrap_or(0);
    (all.last().unwrap_or(first) - first) as f32 * CHUNK as f32 / 48000.0
}

#[test]
fn what_is_too_slow_is_off_while_playing_and_there_in_an_export() {
    let mut s = long("plugin-slow", plugin("slow", "slow"));
    let dry = whole_of(&s);
    let of = *s.p.tracks[0].effects[0].plugin().unwrap();
    let said = |what: &str| ALL.lock().unwrap().news.iter().filter(|n| n.contains("slow ") && n.contains(what)).count();
    let slow = |s: &Studio| trouble(&s.p.tracks[0].effects[0]) == Some(No::Slow);
    // it is given up for a while three times, and then for good
    for i in 1..=3 {
        again(&s.p);
        let out = play(&mut Mixer::new(None), &s, 0, 4.2);
        // under one second where nothing else runs, all four of them if it were never given up
        assert!(stutters(&out, &dry) < 3.0, "{i}: {} s", stutters(&out, &dry));
        assert!(slow(&s));
        assert_eq!((said("next time you press Play"), said("three times")), (i.min(2), i / 3));
    }
    again(&s.p);
    assert!(slow(&s) && stutters(&play(&mut Mixer::new(None), &s, 0, 0.5), &dry) == 0.0);
    // another setting may be one it is fast with, and somebody may know better
    let as_before = s.p.tracks[0].effects[0].clone();
    s.p.tracks[0].effects[0].turn(gain(), 0.25, 0);
    assert!(!slow(&s));
    s.p.tracks[0].effects[0] = as_before;
    assert!(slow(&s));
    try_again(&of.of.id);
    assert!(!slow(&s));
    let wet = mix(&mut Mixer::new(None), &s, 0, 9000, 9000);
    assert!(most(&wet, &dry[..9000], 0.5) < 1e-6 && failed().is_none());
}

#[test]
fn what_is_slow_after_a_change_stays_on() {
    let mut s = long("plugin-thinks", plugin("thinks", "thinks"));
    let dry = whole_of(&s);
    s.p.tracks[0].effects[0].turn(gain(), 0.5, 0);
    let mut m = Mixer::new(None);
    let blocks = |secs: f32| (secs * 48000.0 / 1024.0) as i64 * 1024;
    play(&mut m, &s, 0, 1.5);
    // it is busy with the first one when the second comes, and for so long that it never sees that chunk
    s.p.tracks[0].effects[0].turn(gain(), 0.4, 0);
    play(&mut m, &s, blocks(1.5), 0.3);
    s.p.tracks[0].effects[0].turn(gain(), 0.25, 0);
    let from = blocks(1.5) + blocks(0.3);
    let out = play(&mut m, &s, from, 4.0);
    let secs = heard(&out, &dry[from as usize..], 0.25);
    assert!(secs > 0.1, "it is heard again, {secs} s, {}", story(&s, &out, &dry[from as usize..]));
}

#[test]
fn what_was_slow_once_is_there_with_the_next_play() {
    let s = long("plugin-tired", plugin("tired", "tired"));
    let dry = whole_of(&s);
    let out = play(&mut Mixer::new(None), &s, 0, 4.6);
    assert_eq!(trouble(&s.p.tracks[0].effects[0]), Some(No::Slow), "{}", story(&s, &out, &dry));
    again(&s.p);
    let secs = heard(&play(&mut Mixer::new(None), &s, 0, 3.0), &dry, 0.5);
    assert!(secs > 0.1, "{secs} s");
}

/// Seconds of the longest piece that is like this. A busy computer leaves out some chunks here and there.
fn heard(out: &[Frame], dry: &[Frame], k: f32) -> f32 {
    let is = |i: usize| most(&out[i * CHUNK..][..CHUNK], &dry[i * CHUNK..], k) < 1e-6;
    let (longest, _) = (0..out.len() / CHUNK).fold((0, 0), |(most, n), i| if is(i) { (most.max(n + 1), n + 1) } else { (most, 0) });
    (longest * CHUNK) as f32 / 48000.0
}

/// What there is to know when it was not: how the chunks sounded, how many of them came in time, and what is said about it.
fn story(s: &Studio, out: &[Frame], dry: &[Frame]) -> String {
    fn runs<T: PartialEq + std::fmt::Debug>(all: impl Iterator<Item = T>) -> String {
        let all: Vec<T> = all.collect();
        all.chunk_by(|a, b| a == b).map(|r| format!("{}x{:?} ", r.len(), r[0])).collect()
    }
    let is = |i: usize| [0.25, 0.5, 1.0].into_iter().find(|k| most(&out[i * CHUNK..][..CHUNK], &dry[i * CHUNK..], *k) < 1e-6);
    let came = crate::audio::plugin::COUNTED.take();
    let e = &s.p.tracks[0].effects[0];
    format!("gain {}\n(came, quiet) {}\n{:?}", runs((0..out.len() / CHUNK).map(is)), runs(came.into_iter()), trouble(e))
}

/// six seconds with this on the track
fn long(name: &str, of: Plugin) -> Studio {
    let mut s = Studio::new(name);
    let m = s.media(6.0, |i| ((i * 0.7).sin() + (i * 0.013).sin()) * 0.4);
    s.clip(0, m, 0, 180, 0);
    s.p.tracks[0].effects = vec![Effect::new(Fx::Plugin(of))];
    s.bank.wait_all(&s.p, &AtomicBool::new(false)).unwrap();
    s
}
/// and what it is without that
fn whole_of(s: &Studio) -> Vec<Frame> {
    let mut p = s.p.clone();
    p.tracks[0].effects.clear();
    let mut out = vec![[0f32; 2]; 288_000];
    Mixer::new(None).mix(&p, &s.bank, 0, 1, &mut out);
    out
}

#[test]
fn a_project_names_an_id_and_never_a_file() {
    let mut s = studio("plugin-saved", &[Plugin { delay: 77, ..plugin("saved", "half") }]);
    let text = s.p.text().unwrap();
    assert!(text.contains("clap:half saved") && !text.contains(FILE), "{text}");
    assert_eq!(serde_json::from_str::<serde_json::Value>(&text).unwrap()["version"], PLUG_OR_TICKER);
    assert_eq!(Project::read(&text, "a").unwrap().tracks[0].effects, s.p.tracks[0].effects);

    // whatever a stranger writes there is looked up and never opened
    for id in ["/usr/lib/evil.clap", "clap:../../evil", "", "clap:not.here"] {
        s.p.tracks[0].effects = vec![Effect::new(Fx::Plugin(Plugin::new(id, "Evil", "")))];
        mix(&mut Mixer::new(None), &s, 0, 2000, 2000);
        assert_eq!(failed().unwrap(), "The plugin Evil isn't installed here");
        s.p.allow_plugins();
        mix(&mut Mixer::new(None), &s, 0, 2000, 2000);
        assert_eq!(failed().unwrap(), "The plugin Evil isn't installed here");
        assert!(!ALL.lock().unwrap().running.keys().any(|f| f.0.to_string_lossy().contains("evil")));
    }
    let huge = text.replace("\"delay\":77", "\"delay\":4000000000");
    let Fx::Plugin(p) = Project::read(&huge, "a").unwrap().tracks[0].effects[0].fx else { panic!() };
    assert_eq!(p.delay, 480000);
}

#[test]
fn processes_end_when_nobody_needs_them() {
    let s = studio("plugin-ends", &[plugin("ends", "half")]);
    let file = Path::new(FILE).join("ends");
    let there = || ALL.lock().unwrap().running.get(&(file.clone(), 0)).and_then(Weak::upgrade).is_some();
    mix(&mut Mixer::new(None), &s, 0, 5000, 1024);
    assert!(there(), "it idles for the next jump");
    let old: Vec<_> = ALL.lock().unwrap().idle.extract_if(.., |i| i.0.process.file == file).collect();
    let memory = old[0].0.shared.path().to_path_buf();
    assert_eq!(memory.is_file(), cfg!(windows), "its name is only needed until the other side has opened it");
    drop(old);
    // the thread that listens to it may just have it in its hand
    assert!((0..200).any(|_| !there() && !memory.exists() || (std::thread::sleep(Duration::from_millis(10)), false).1));
    assert_eq!(CHUNK, 256);
}

#[test]
fn a_file_says_what_is_in_it() {
    let all = look_into(&Path::new(FILE).join("look")).unwrap();
    assert_eq!(all.len(), 19);
    assert_eq!(all[2], About { id: "clap:late".into(), name: "Test".into(), maker: "rustcut".into() });
    assert!(look_into(Path::new("/not/there.clap")).is_err());
    let e = ready(plugin("ready", "late")).unwrap();
    assert_eq!((e.plugin().unwrap().delay, e.state), (DELAY as u32, set(0.5)));
    assert!(ready(plugin("ready", "huge")).unwrap_err().contains("larger than 16 MB"));
    assert!(ready(plugin("ready", "broken")).unwrap_err().contains("didn't start"));

    // an export finds out by itself how late they are
    let mut s = studio("plugin-settle", &[plugin("settle", "late")]);
    s.p.tracks[0].clips[0].sound_effects.push(Effect::new(Fx::Plugin(plugin("settle", "late"))));
    assert!(settle(&mut s.p, (0, 90), true).is_empty());
    let late = |e: &Effect| matches!(e.fx, Fx::Plugin(p) if p.delay == DELAY as u32);
    assert!(late(&s.p.tracks[0].effects[0]) && late(&s.p.tracks[0].clips[0].sound_effects[0]));
}

/// The way a person exports, to a file and back.
#[test]
fn a_whole_export_has_the_plugin_or_says_why_not() {
    use crate::audio::By;
    use crate::export::Format;
    use crate::export::tests::go;
    let test = "plugin-export";
    let plain = studio(&format!("{test}-plain"), &[]);
    let sound = |p: &Path| {
        let text = crate::media::ffmpeg()
            .args(["-v", "error", "-i"])
            .arg(p)
            .args(["-f", "f32le", "-ac", "2", "pipe:1"])
            .stdout(Stdio::piped())
            .output();
        bytemuck::pod_collect_to_vec::<u8, Frame>(&text.unwrap().stdout)
    };
    let export = |s: &Studio, name: &str| go(&s.p, &s.dir.join(name), |x| x.format = Format::Wav);
    let dry = sound(&export(&plain, "plain.wav").unwrap());
    assert!(dry.len() > 70_000 && dry.iter().any(|v| v[0].abs() > 0.3), "{} {:?}", dry.len(), dry.get(5000));

    // it does not know yet how late it is
    let mut s = studio(test, &[plugin(test, "late"), plugin(test, "half")]);
    let wet = sound(&export(&s, "wet.wav").unwrap());
    assert_eq!(wet.len(), dry.len());
    assert!(most(&wet, &dry, 0.25) < 1e-4, "{}", most(&wet, &dry, 0.25));
    // the same in a video, and on the clip
    s.p.tracks[0].clips[0].sound_effects = std::mem::take(&mut s.p.tracks[0].effects);
    let video = sound(&go(&s.p, &s.dir.join("wet.mp4"), |_| ()).unwrap());
    assert!(most(&video[4800..60000], &dry[4800..60000], 0.25) < 0.02);
    let stems = go(&s.p, &s.dir.join("stems"), |x| (x.format, x.stems) = (Format::Wav, Some(By::Track))).unwrap();
    let one = std::fs::read_dir(stems).unwrap().next().unwrap().unwrap().path();
    assert!(most(&sound(&one), &dry, 0.25) < 1e-4);

    // what fails leaves no file, and the one that was there before
    for (id, says) in [("crash", "has crashed"), ("hang", "has stopped responding"), ("broken", "didn't start")] {
        s.p.tracks[0].clips[0].sound_effects = vec![Effect::new(Fx::Plugin(plugin(&format!("{test}-{id}"), id)))];
        let out = s.dir.join("old.wav");
        std::fs::write(&out, "before").unwrap();
        let why = export(&s, "old.wav").unwrap_err();
        assert!(why.contains(says), "{id}: {why}");
        assert_eq!(std::fs::read(&out).unwrap(), b"before");
        let why = go(&s.p, &s.dir.join("stems2"), |x| (x.format, x.stems) = (Format::Wav, Some(By::Track))).unwrap_err();
        assert!(why.contains("crashed") || why.contains(says), "{id}: {why}");
        assert!(!s.dir.join("stems2").exists());
    }
    let left: Vec<_> = std::fs::read_dir(&s.dir).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
    assert!(!left.iter().any(|n| n.starts_with('.')), "{left:?}");
}

/// A plugin inside of a compound clip is mixed by the bank and not by the export.
#[test]
fn a_plugin_in_a_compound_clip_is_heard_or_the_export_stops() {
    use crate::export::Format;
    use crate::export::tests::go;
    for (id, k) in [("late", Some(0.5)), ("crash", None)] {
        let test = format!("plugin-inside-{id}");
        let mut s = studio(&test, &[plugin(&test, id)]);
        let clips = s.p.tracks[0].clips.iter().map(|c| c.id).collect();
        let effects = std::mem::take(&mut s.p.tracks[0].effects);
        s.p.tracks[0].clips[0].sound_effects = effects;
        s.p.make_compound(&clips).unwrap();
        let out = go(&s.p, &s.dir.join("out.wav"), |x| x.format = Format::Wav);
        match k {
            Some(_) => assert!(out.is_ok(), "{out:?}"),
            None => assert!(out.as_ref().is_err_and(|e| e.contains("crashed")), "{out:?}"),
        }
    }
}

#[test]
fn a_plugin_is_set_as_the_project_says() {
    let of = plugin("state", "half");
    let mut s = studio("plugin-state", &[of, of]);
    let dry = mix(&mut Mixer::new(None), &studio("plugin-state-plain", &[]), 0, 30000, 1024);
    for (gain, e) in [0.25, 0.75].into_iter().zip(&mut s.p.tracks[0].effects) {
        e.state = set(gain);
    }
    s.p.allow_plugins();
    let wet = mix(&mut Mixer::new(None), &s, 0, 30000, 1024);
    assert!(most(&wet, &dry, 0.25 * 0.75) < 1e-6 && failed().is_none());

    // turned while it plays: from some chunk on it is the new one, and nothing is lost in between
    let mut m = Mixer::new(None);
    mix(&mut m, &s, 0, 10240, 1024);
    s.p.tracks[0].effects[1].state = set(-1.0);
    s.p.allow_plugins();
    let wet = mix(&mut m, &s, 10240, 10240, 1024);
    assert!(most(&wet[4096..], &dry[14336..], -0.25) < 1e-6 && failed().is_none());

    // what it does not take, and what the file did not have
    s.p.tracks[0].effects[1].state = PluginState::new(vec![1, 2, 3]);
    s.p.allow_plugins();
    mix(&mut Mixer::new(None), &s, 0, 2000, 2000);
    assert!(failed().unwrap().contains("doesn't accept its saved"));
    s.p.tracks[0].effects[1].state = serde_json::from_str("5").unwrap();
    mix(&mut Mixer::new(None), &s, 0, 2000, 2000);
    assert!(failed().unwrap().contains("settings are missing"));
}

#[test]
fn a_state_of_a_stranger_waits_for_a_yes() {
    let of = plugin("strange", "half");
    let mut s = studio("plugin-strange", &[of]);
    let dry = mix(&mut Mixer::new(None), &studio("plugin-strange-plain", &[]), 0, 9000, 1024);
    s.p.tracks[0].effects[0].state = set(0.125);
    assert_eq!(s.p.strange_plugins().len(), 1);
    assert_eq!(trouble(&Effect { state: set(0.125), ..Effect::new(Fx::Plugin(of)) }), Some(No::Stranger));

    // an export stops, a player goes on without it, and nobody has started anything
    let out = s.dir.join("a.wav");
    let why = crate::export::tests::go(&s.p, &out, |x| x.format = crate::export::Format::Wav).unwrap_err();
    assert!(why.contains("is waiting for your yes"), "{why}");
    hurry(Duration::from_secs(5));
    let mut m = Mixer::new(None);
    assert!(most(&mix(&mut m, &s, 0, 9000, 1024), &dry, 1.0) < 1e-6);
    assert!(!ALL.lock().unwrap().running.contains_key(&(Path::new(FILE).join("strange"), 0)));

    // the yes counts at once, also while it plays
    s.p.allow_plugins();
    let mut wet = vec![];
    for i in 0..60 {
        hurry(Duration::from_secs(5));
        wet = mix(&mut m, &s, 9000 + i * 1024, 1024, 1024);
        std::thread::sleep(Duration::from_millis(20));
    }
    HURRY.set(None);
    let dry = mix(&mut Mixer::new(None), &studio("plugin-strange-plain2", &[]), 9000 + 59 * 1024, 1024, 1024);
    assert!(most(&wet, &dry, 0.125) < 1e-6);
}

fn gain() -> &'static Value {
    plugin_value(7, "Gain", [-4.0, 4.0, 0.5], 0.0)
}

#[test]
fn values_are_turned_and_have_keys() {
    let of = plugin("values", "half");
    let mut s = studio("plugin-values", &[of, Plugin { delay: DELAY as u32, ..plugin("values", "late") }]);
    let dry = mix(&mut Mixer::new(None), &studio("plugin-values-plain", &[]), 0, 48000, 1024);
    assert!(s.p.tracks[0].effects[0].turn(gain(), 2.0, 0));
    let wet = mix(&mut Mixer::new(None), &s, 0, 48000, 48000);
    assert!(most(&wet, &dry, 1.0) < 1e-6 && failed().is_none());

    // from 0 to 1 in the first half second, each chunk has the value of its place although the plugin behind it is late
    let e = &mut s.p.tracks[0].effects[0];
    let a = e.line("7").unwrap();
    a.key(0, 0.0);
    a.key(s.p.fps.frame_of_sample(24000), 1.0);
    a.keys.iter_mut().for_each(|k| k.ease = Ease::Linear);
    let e = s.p.tracks[0].effects[0].clone();
    let right: Vec<Frame> = dry
        .chunks(CHUNK)
        .enumerate()
        .flat_map(|(i, c)| {
            let v = e.turned_at((i * CHUNK) as f64 / SR as f64 * s.p.fps.f64())[0].1;
            c.iter().map(move |x| x.map(|x| x * v * 0.5))
        })
        .collect();
    let wet = mix(&mut Mixer::new(None), &s, 0, 48000, 48000);
    assert!(most(&wet, &right, 1.0) < 1e-5, "{}", most(&wet, &right, 1.0));
    // the player has the same, also after a jump back
    ready(of).unwrap();
    ready(plugin("values", "late")).unwrap();
    let mut m = Mixer::new(None);
    for from in [0, 20480, 5120] {
        hurry(Duration::from_secs(10));
        let wet = mix(&mut m, &s, from, 10240, 10240);
        let off = most(&wet[2048..], &right[from as usize + 2048..], 1.0);
        assert!(off < 1e-5, "{from}: {off}");
    }

    // let go of it: it is as it was before anybody touched it
    let e = &mut s.p.tracks[0].effects[0];
    (e.lines, e.turned) = Default::default();
    hurry(Duration::from_secs(10));
    mix(&mut m, &s, 15360, 10240, 1024);
    std::thread::sleep(Duration::from_millis(500));
    hurry(Duration::from_secs(10));
    let wet = mix(&mut m, &s, 25600, 10240, 1024);
    HURRY.set(None);
    assert!(most(&wet[4096..], &dry[29696..], 0.25) < 1e-6);
}

#[test]
fn a_plugin_says_what_can_be_turned() {
    let of = plugin("says", "half");
    let plug = desk(&of, None).unwrap();
    let soon = |f: &dyn Fn() -> bool| (0..500).any(|_| f() || (std::thread::sleep(Duration::from_millis(10)), false).1);
    assert!(soon(&|| plug.list().is_some()));
    let all = plug.list().unwrap();
    assert_eq!(
        all.iter().map(|p| (p.of.key, p.of.name, p.of.step, p.now, &*p.part)).collect::<Vec<_>>(),
        [("7", "Gain", 0.0, 0.5, "All/Of it"), ("9", "Mode", 1.0, 0.0, "All/Of it")]
    );
    assert!(std::ptr::eq(all[0].of, gain()));
    assert!(soon(&|| plug.words(7, -1.5).is_some_and(|w| w == "7 is -1.50")));

    // a project has what it needs to show them without the plugin
    let mut s = studio("plugin-says", &[of]);
    let e = &mut s.p.tracks[0].effects[0];
    e.turn(gain(), 99.0, 0);
    e.turn(all[1].of, 3.0, 0);
    e.line("9").unwrap().key(10, 2.0);
    let e = e.clone();
    let text = s.p.text().unwrap();
    let q = Project::read(&text, "a").unwrap();
    assert_eq!((&q.tracks[0].effects[0], e.turned[0].v), (&e, 4.0));
    assert_eq!(q.tracks[0].lane_name(&q, Lane::Fx(0, 1)), "half: Mode");
    assert_eq!(q.tracks[0].value(Lane::Fx(0, 1), 10.0), 2.0);
    // and a stranger can not write what is no number, or more than there is room for
    let bad = text.replace("\"v\":4.0", "\"v\":null").replace("\"max\":4.0", "\"max\":-1e39");
    assert_ne!(bad, text);
    if let Ok(q) = Project::read(&bad, "a") {
        assert!(q.tracks[0].effects[0].turned.iter().all(|t| t.v.is_finite() && t.of.min < t.of.max));
    }
    let mut e = Effect::new(Fx::Plugin(of));
    assert!((0..255).all(|i| e.turn(plugin_value(i, "x", [0.0, 1.0, 0.0], 0.0), 1.0, 0)));
    assert!(!e.turn(plugin_value(255, "x", [0.0, 1.0, 0.0], 0.0), 1.0, 0));
}

/// Many answer when rustcut turns a value: with the same, a rounded or an older one, or that all of it is another one now.
#[test]
fn what_a_plugin_answers_does_not_win_over_what_was_turned() {
    for name in ["same", "rounded", "old", "dirty", "changed", "all"] {
        let of = vst3("answers", name);
        let plug = desk(&of, None).unwrap();
        for v in [0.2, 0.4, 0.62] {
            let k = plug.hand(&[[0.5; 2]; CHUNK], &[(7, v)]);
            plug.take(k).unwrap();
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(400));
        let (out, _) = plug.take(plug.hand(&[[0.5; 2]; CHUNK], &[])).unwrap();
        assert_eq!(out[0], [0.31; 2], "{name}: it is heard as it was turned last");
        let hand = plug.hand.lock().unwrap();
        assert!(hand.turned.is_empty() && hand.state.is_none(), "{name}: {:?}, no step back of its own", hand.turned);
    }
}

/// What somebody turns in the window of a plugin gets into the project, and the one that plays is not told what it has said itself.
#[test]
fn what_a_hand_does_in_a_window_is_kept() {
    let of = plugin("hand", "hand");
    let mut s = studio("plugin-hand", &[of, of]);
    let dry = mix(&mut Mixer::new(None), &studio("plugin-hand-plain", &[]), 0, 48000, 1024);
    s.p.tracks[0].effects.iter_mut().for_each(|e| e.state = set(0.5));
    s.p.allow_plugins();
    let soon = |f: &mut dyn FnMut() -> bool| (0..500).any(|_| f() || (std::thread::sleep(Duration::from_millis(10)), false).1);
    let both = [0, 1].map(|i| desk(&of, s.p.tracks[0].effects[i].state.as_ref()).unwrap());
    assert!(soon(&mut || both.iter().all(|b| b.state().is_ok())));
    drop(both);
    let mut m = Mixer::new(None);
    // both are turned after forty chunks
    let mut play = |s: &Studio, from: usize, k: f32| {
        hurry(Duration::from_secs(10));
        let wet = mix(&mut m, s, from as i64, 3072, 1024);
        most(&wet[2048..], &dry[from + 2048..from + 3072], k) < 1e-6
    };
    assert!(play(&s, 0, 0.25));
    // the second one of two that are alike
    let seat = (Whose::Strip(0), 1);
    let e = s.p.tracks[0].effects[1].clone();
    let mut w = show(&of, e.state.as_ref(), seat, "a title").unwrap();
    let mut why = None;
    assert!(soon(&mut || (why = w.is_open().err(), why.is_some()).1));
    assert!(why.unwrap().contains("no window"));
    // what is told something is not there for a moment, and too often would be too slow
    let there = |w: &Window| w.plug.process.plugs.lock().unwrap().values().filter_map(Weak::upgrade).all(|p| p.state().is_ok());
    assert!(soon(&mut || there(&w) && play(&s, 3072, 0.0625)));
    // whoever saves now does not wait until the hand has been calm for a while
    w.catch_up();
    let news = w.news();
    let (turned, state) = news.unwrap();
    assert_eq!((turned, state.as_ref()), (vec![(7, 0.25)], set(0.25).as_ref()));
    assert!(w.value(7).is_some_and(|v| v.name == "Gain") && w.news().is_none());

    s.p.tracks[0].effects[1].state = state;
    s.p.tracks[0].effects[0].state = set(1.0);
    s.p.allow_plugins();
    assert!(soon(&mut || there(&w) && play(&s, 9216, 0.25)));
    assert!(w.plug.said.lock().unwrap().is_empty());
    // a step back is a state it has to be told, and a jump finds the one in the window
    s.p.tracks[0].effects[1] = e;
    assert!(soon(&mut || there(&w) && play(&s, 30000, 0.5)));
    let same = |p: &Arc<Plug>| *p.seat.lock().unwrap() == Some(seat);
    assert_eq!(w.plug.process.plugs.lock().unwrap().values().filter_map(Weak::upgrade).filter(same).count(), 1);
    drop(m);
    w.tell(set(0.125).as_ref(), &[(7, 0.0625)]);
    assert!(soon(&mut || w.plug.saved() == Ok(set(0.0625))));
    HURRY.set(None);
}

fn whole(s: &Studio) -> Vec<Frame> {
    mix(&mut Mixer::new(None), s, 0, 48000, 1024)
}
fn later(s: &mut Studio, delay: u32) {
    let Fx::Plugin(p) = &mut s.p.tracks[0].effects[0].fx else { panic!() };
    p.delay = delay;
}

/// Many plugins only say how late they are once they run with the values they have.
#[test]
fn an_export_is_in_sync_with_a_plugin_that_gets_later() {
    let dry = whole(&studio("plugin-later-plain", &[]));
    let of = plugin("later", "later");
    let mut s = studio("plugin-later", &[of]);
    let delay = |s: &Studio| s.p.tracks[0].effects[0].plugin().unwrap().delay;
    let right = |s: &mut Studio, late: u32| {
        assert!(settle(&mut s.p, (0, 90), true).is_empty());
        assert_eq!(delay(s), late);
        let (a, b) = (whole(s), whole(s));
        assert_eq!(failed(), None);
        assert_eq!(most(&a, &b, 1.0), 0.0);
        a
    };
    let off = |a: &[Frame]| most(a, &dry, 0.5);
    assert_eq!(ready(of).unwrap().plugin().unwrap().delay, 200);
    assert!(off(&right(&mut s, 200)) < 1e-6);
    s.p.tracks[0].effects[0].turn(gain(), 2.0, 0);
    assert!(off(&right(&mut s, LATER as u32)) < 1e-6);
    s.p.tracks[0].effects[0].turned.clear();
    s.p.tracks[0].effects[0].state = set(2.0);
    s.p.allow_plugins();
    assert!(off(&right(&mut s, LATER as u32)) < 1e-6);

    // half way through: in sync before and after, only the change itself is heard
    let e = &mut s.p.tracks[0].effects[0];
    e.state = set(0.5);
    e.turn(gain(), 0.5, 0);
    let a = e.line("7").unwrap();
    [(0, 0.5), (14, 0.5), (15, 2.0)].iter().for_each(|(t, v)| a.key(*t, *v));
    s.p.allow_plugins();
    let wet = right(&mut s, LATER as u32);
    assert!(most(&wet[..20000], &dry[..20000], 0.5) < 1e-6 && most(&wet[32000..], &dry[32000..], 0.5) < 1e-6);
    // nobody has foreseen it
    later(&mut s, 200);
    whole(&s);
    assert!(failed().unwrap().contains("changed its delay"));

    // the player says so, and goes on
    later(&mut s, 200);
    ready(of).unwrap();
    let mut m = Mixer::new(None);
    hurry(Duration::from_secs(10));
    s.p.tracks[0].effects[0].state = set(2.0);
    (s.p.tracks[0].effects[0].turned, s.p.tracks[0].effects[0].lines) = Default::default();
    s.p.allow_plugins();
    let told = (0..50).find_map(|i| {
        hurry(Duration::from_secs(10));
        mix(&mut m, &s, i * 4096, 4096, 1024);
        std::thread::sleep(Duration::from_millis(20));
        super::later().into_iter().find(|l| l.1.0 == of.of.id)
    });
    HURRY.set(None);
    let (seat, (_, state), delay) = told.unwrap();
    assert_eq!((seat, state, delay), ((Whose::Strip(0), 0), set(2.0).map(|s| s.id()), LATER as u32));
}

#[test]
fn one_that_reports_errors_stops_an_export_and_is_told_once() {
    let of = plugin("errs", "errs");
    let s = studio("plugin-errs", &[of]);
    let out = s.dir.join("a.wav");
    let why = crate::export::tests::go(&s.p, &out, |x| x.format = crate::export::Format::Wav).unwrap_err();
    assert!(why.contains("reports an error") && why.contains("Switch the effect off"), "{why}");
    assert!(!out.exists());

    let bad = PluginState::new(vec![1, 2, 3]);
    for (test, id, state) in
        [("told-errs", "errs", None), ("told-half", "half", bad), ("told-broken", "broken", None), ("gone", "late", None)]
    {
        // under a name of its own, other tests have plugins that fail too
        let of = Plugin::new(&plugin(test, id).of.id, test, "rustcut");
        let mut s = studio(test, &[of]);
        s.p.tracks[0].effects[0].state = state.clone();
        s.p.allow_plugins();
        let about = [format!("{test}: "), format!("The plugin {test} isn't installed")];
        let said = || ALL.lock().unwrap().news.iter().filter(|n| about.iter().any(|a| n.starts_with(a))).count();
        let before = said();
        let mut m = Mixer::new(None);
        let there = (0..400).any(|i| {
            hurry(Duration::from_millis(5));
            mix(&mut m, &s, i * 1024 % 48000, 1024, 1024);
            std::thread::sleep(Duration::from_millis(10));
            matches!(trouble(&Effect { state: state.clone(), ..Effect::new(Fx::Plugin(of)) }), Some(No::Broken(_) | No::Missing))
                && said() > before
        });
        (0..300).for_each(|i| {
            hurry(Duration::from_millis(5));
            mix(&mut m, &s, i * 1024 % 48000, 1024, 1024);
        });
        HURRY.set(None);
        assert!(there, "{id}");
        assert_eq!(said(), before + 1, "{id}");
        assert!(ALL.lock().unwrap().idle.iter().filter(|x| x.0.id == of.of.id).count() < 2, "{id} is started again and again");
    }
}

/// Four that hang before the first sound, and somebody who does not want to wait for them.
#[test]
fn an_export_can_be_stopped_while_plugins_hang() {
    use crate::export::*;
    let s = studio("plugin-stuck", &[plugin("stuck", "stuck"); 4]);
    let out = s.dir.join("a.wav");
    let set = Settings { replace: true, ..Settings::new(&s.p, out.clone(), Format::Wav) };
    let prog = Progress::default();
    let begin = Instant::now();
    std::thread::scope(|x| {
        x.spawn(|| {
            std::thread::sleep(Duration::from_millis(1500));
            prog.stop.store(true, SeqCst);
        });
        run(&s.p, &set, crate::render::Gpu::headless().unwrap(), &crate::audio::Bank::default(), &prog);
    });
    assert_eq!(prog.end.lock().unwrap().take().unwrap(), Err(CANCELLED.into()));
    assert!(begin.elapsed() < Duration::from_secs(6) && !out.exists(), "{:?}", begin.elapsed());
}

#[test]
fn a_clip_has_its_plugin_from_its_first_sample_on() {
    let mut s = studio("plugin-ahead", &[]);
    let e = Effect::new(Fx::Plugin(plugin("ahead", "heavy")));
    let clip = |s: &mut Studio, start: i64, effects: Vec<Effect>| {
        let id = s.p.id();
        let c = Clip { start, len: 15, id, sound_effects: effects, ..s.p.tracks[0].clips[0].clone() };
        s.p.tracks[0].clips.push(c);
    };
    clip(&mut s, 90, vec![e.clone()]);
    clip(&mut s, 105, vec![e.clone()]);
    clip(&mut s, 120, vec![e]);
    s.p.tracks[0].clips.remove(0);
    s.p.tracks[0].clips.iter_mut().for_each(|c| c.start -= 45);
    let right = mix(&mut Mixer::new(None), &s, 0, 144_000, 1024);
    // as the player does it, in real time
    let mut m = Mixer::new(None);
    let begin = Instant::now();
    let mut wet = vec![];
    for i in 0..140 {
        std::thread::sleep((begin + Duration::from_micros(i as u64 * 21333)).saturating_duration_since(Instant::now()));
        expect(crate::audio::coming(&s.p, i * 1024, 96_000, false), false);
        hurry(Duration::from_secs(1));
        wet.extend(mix(&mut m, &s, i * 1024, 1024, 1024));
    }
    HURRY.set(None);
    let first = wet.iter().zip(&right).position(|(a, b)| (a[0] - b[0]).abs() > 1e-5);
    assert_eq!(first, None, "of {}", wet.len());
    let process = ALL.lock().unwrap().running[&(Path::new(FILE).join("ahead"), 0)].upgrade().unwrap();
    let started = process.plugs.lock().unwrap().values().filter_map(Weak::upgrade).filter(|p| !p.offline).count();
    assert_eq!(started, 3, "one for each clip");
}

/// A small project can say that it has hundreds of plugins, each ten seconds late. Room for that is only made for those that play.
#[test]
fn plugins_that_do_not_play_need_no_room() {
    let late = |p: Plugin| Plugin { delay: 480_000, ..p };
    let (gone, strange) = (Plugin::new("clap:not.here.room", "Gone", "x"), plugin("room", "half"));
    let mut s = studio("plugin-room", &[late(gone); 16]);
    s.p.tracks[0].effects.extend(vec![Effect { state: set(0.3), ..Effect::new(Fx::Plugin(late(strange))) }; 16]);
    let p = Project::read(&s.p.text().unwrap(), "a").unwrap();
    let late = |p: &Project| crate::audio::chain_late(&p.tracks[0].effects);
    assert_eq!(late(&p), 16 * AHEAD, "only those that wait for a yes have a place");
    // once it is there it has all the room it asks for
    know("clap:not.here.room", Path::new("nowhere"), false);
    s.p.tracks[0].effects.truncate(1);
    assert_eq!(late(&s.p), AHEAD + 1875);
}

#[test]
fn only_what_is_heard_can_stop_an_export() {
    use crate::export::Format::*;
    use crate::export::tests::go;
    let gone = Plugin::new("clap:not.here.heard", "Gone", "x");
    allow_plugin(&gone, None);
    let mut s = studio("plugin-unheard", &[]);
    let t = s.p.add_track(TrackKind::Audio);
    s.p.tracks[t].effects = vec![Effect::new(Fx::Plugin(gone))];
    let of = |p: &Project, format| go(p, &s.dir.join("a").with_extension(format!("{format:?}")), |x| x.format = format).err();
    assert_eq!(of(&s.p, Wav), None, "an empty track");
    let mut q = s.p.clone();
    q.tracks[t].effects.clear();
    q.tracks[0].effects = vec![Effect::new(Fx::Plugin(gone))];
    assert_eq!((of(&q, Png), of(&q, Gif)), (None, None));
    assert!(of(&q, Wav).unwrap().contains("isn't installed here. Switch the effect off"));
    // a group gets it from the track
    let to = q.add_bus("G");
    let e = std::mem::take(&mut q.tracks[0].effects);
    q.buses[0].effects = e;
    assert_eq!(of(&q, Wav), None);
    let feed = Feed { to, level: Anim { v: 1.0, ..Default::default() }, pre: false };
    q.tracks[0].sends.push(feed);
    assert!(of(&q, Wav).is_some());
    let mut m = s.p.clone();
    m.tracks[0].effects = vec![Effect::new(Fx::Plugin(gone))];
    m.tracks[0].clips[0].start += 30;
    let c = Clip { start: 0, len: 20, ..m.tracks[0].clips[0].clone() };
    m.tracks[t].effects.clear();
    m.tracks[t].clips = vec![Clip { id: m.id(), ..c }];
    let part = |x: &mut crate::export::Settings| (x.format, x.range) = (Wav, Some((0, 20)));
    assert!(go(&m, &s.dir.join("part.wav"), part).is_ok(), "it comes after the part");
}

#[test]
fn a_compound_clip_is_heard_without_a_plugin_and_with_it_after_the_yes() {
    let test = "inside-strange";
    let mut s = studio(test, &[plugin(test, "half")]);
    let clips = s.p.tracks[0].clips.iter().map(|c| c.id).collect();
    let mut effects = std::mem::take(&mut s.p.tracks[0].effects);
    effects[0].state = set(0.25);
    s.p.tracks[0].clips[0].sound_effects = effects;
    let dry = whole(&studio("inside-strange-plain", &[]));
    s.p.make_compound(&clips).unwrap();
    let stop = AtomicBool::new(false);
    s.bank.wait_all(&s.p, &stop).unwrap();
    assert!(most(&whole(&s), &dry, 1.0) < 1e-6);
    assert!(s.bank.wait_whole(&s.p, &stop).err().unwrap().contains("is waiting for your yes"));
    s.p.allow_plugins();
    s.bank.forget_failures(false);
    s.bank.wait_whole(&s.p, &stop).unwrap();
    assert!(most(&whole(&s), &dry, 0.25) < 1e-6);
}

#[cfg(unix)]
#[test]
fn a_process_ends_whatever_the_plugin_does_at_the_end() {
    // SAFETY: with 0 it only asks whether there is such a process
    let there = |pid: u32| unsafe { libc::kill(pid as i32, 0) } == 0;
    let soon = |f: &dyn Fn() -> bool| (0..200).any(|_| f() || (std::thread::sleep(Duration::from_millis(10)), false).1);
    let plug = loaded(&plugin("stays", "stays"), None, true).unwrap();
    let pid = plug.process.pid.load(SeqCst);
    assert!(there(pid));
    let arc = plug.0.clone();
    drop(plug);
    ALL.lock().unwrap().idle.retain(|i| !Arc::ptr_eq(&i.0, &arc));
    drop(arc);
    assert!(soon(&|| !there(pid)), "it waits for the end code of the plugin");
    let begin = Instant::now();
    ends(Command::new("sleep").arg("60").spawn().unwrap());
    assert!(begin.elapsed() < ENDS * 2);
}

#[test]
fn playing_after_an_export_is_not_done_as_in_an_export() {
    let of = plugin("render", "offline");
    let mut s = studio("plugin-render", &[of]);
    let dry = whole(&studio("plugin-render-plain", &[]));
    assert!(settle(&mut s.p, (0, 90), true).is_empty());
    assert!(most(&whole(&s), &dry, 0.125) < 1e-6);
    let mut m = Mixer::new(None);
    let soon = (0..100).any(|_| {
        hurry(Duration::from_secs(10));
        let wet = mix(&mut m, &s, 7, 9000, 9000);
        std::thread::sleep(Duration::from_millis(20));
        most(&wet[4096..], &dry[4103..9007], 0.5) < 1e-6
    });
    HURRY.set(None);
    assert!(soon);
}

/// The other standard, with all that differs in it.
#[test]
fn a_vst3_plugin_does_the_same() {
    let all = look_into(&Path::new(FILE).join("look.vst3")).unwrap();
    assert_eq!(
        all[..2].iter().map(|a| (&*a.id, &*a.name, &*a.maker)).collect::<Vec<_>>(),
        [("vst3:01010101010101010101010101010101", "Half", "rustcut"), ("vst3:02020202020202020202020202020202", "Late", "rustcut")]
    );
    let test = "three";
    let e = ready(vst3(test, "late")).unwrap();
    // four bytes for the length, and only one half has something to say
    assert_eq!((e.plugin().unwrap().delay, e.state.as_ref().unwrap().bytes().unwrap()), (DELAY as u32, &[4, 0, 0, 0, 0, 0, 0, 63][..]));

    let dry = mix(&mut Mixer::new(None), &studio("plugin-three-plain", &[]), 0, 48000, 1024);
    let mut s = studio("plugin-three", &[vst3(test, "half")]);
    s.p.tracks[0].effects.extend([e, Effect::new(Fx::Plugin(plugin(test, "half")))]);
    let wet = mix(&mut Mixer::new(None), &s, 0, 48000, 1024);
    assert!(most(&wet, &dry, 0.125) < 1e-6 && failed().is_none());

    let gain = plugin_value(7, "Gain", [0.0, 1.0, 0.5], 0.0);
    s.p.tracks[0].effects[0].turn(gain, 1.0, 0);
    s.p.tracks[0].effects[1].state = PluginState::new([&4u32.to_le_bytes()[..], &0.25f32.to_le_bytes()].concat());
    s.p.allow_plugins();
    let wet = mix(&mut Mixer::new(None), &s, 0, 48000, 1024);
    assert!(most(&wet, &dry, 0.125) < 1e-6 && failed().is_none());
    // a player that jumps
    hurry(Duration::from_secs(10));
    s.p.tracks[0].effects.iter().for_each(|e| drop(desk(e.plugin().unwrap(), e.state.as_ref()).unwrap()));
    std::thread::sleep(Duration::from_millis(1500));
    let mut m = Mixer::new(None);
    for from in [20480, 5120] {
        hurry(Duration::from_secs(10));
        let wet = mix(&mut m, &s, from, 9000, 1024);
        assert!(most(&wet, &dry[from as usize..], 0.125) < 1e-6, "{from}");
    }
    HURRY.set(None);

    let plug = desk(&vst3(test, "half"), None).unwrap();
    let soon = |f: &dyn Fn() -> bool| (0..500).any(|_| f() || (std::thread::sleep(Duration::from_millis(10)), false).1);
    assert!(soon(&|| plug.list().is_some()));
    assert!(std::ptr::eq(plug.list().unwrap()[0].of, gain) && plug.list().unwrap()[0].now == 0.5);
    assert!(soon(&|| plug.words(7, 0.75).is_some_and(|w| w == "75 per cent")));
}

/// The oldest standard: what it can do, and what plugins of that time do wrong.
#[test]
fn a_vst2_plugin_does_the_same() {
    let names =
        |file: &str| look_into(&Path::new(FILE).join(file)).unwrap().into_iter().map(|a| (a.id, a.name, a.maker)).collect::<Vec<_>>();
    let shell = names("look.vst");
    assert_eq!(shell.iter().map(|a| (&*a.1, &*a.2)).collect::<Vec<_>>(), [("Half", "Müller"), ("Late", "Müller")]);
    assert!(shell[0].0.starts_with("vst2:48616C66-") && shell[1].0.starts_with("vst2:4C617465-"));
    assert_eq!(names("alone.vst"), shell[..1], "the same one in another file");
    assert_eq!(names("synth.vst"), []);

    let test = "two";
    let e = ready(vst2(test, "late")).unwrap();
    assert_eq!((e.plugin().unwrap().delay, e.state.as_ref().unwrap().bytes().unwrap()), (DELAY as u32, &[b'b', 0, 0, 0, 63][..]));
    let half = ready(vst2(test, "half")).unwrap();
    assert_eq!(half.state.as_ref().unwrap().bytes().unwrap(), [b'v', 0, 0, 0, 0, 0, 0, 0, 63]);
    let dry = whole(&studio("plugin-two-plain", &[]));
    let mut s = studio("plugin-two", &[]);
    s.p.tracks[0].effects = vec![e, half];
    let wet = whole(&s);
    assert!(most(&wet, &dry, 0.25) < 1e-6 && failed().is_none());

    let plug = desk(s.p.tracks[0].effects[1].plugin().unwrap(), None).unwrap();
    let soon = |f: &dyn Fn() -> bool| (0..500).any(|_| f() || (std::thread::sleep(Duration::from_millis(10)), false).1);
    assert!(soon(&|| plug.list().is_some()));
    let list = plug.list().unwrap();
    assert_eq!(list.iter().map(|p| (p.of.key, p.of.name, p.now)).collect::<Vec<_>>(), [("1", "Gain", 0.5)]);
    assert!(soon(&|| plug.words(1, 0.75).is_some_and(|w| w == "75 %")));
    assert_eq!(plug.saved().unwrap().unwrap().bytes().unwrap()[5..], 0.5f32.to_le_bytes(), "it is set as before");

    // values with keys, a state, and one that jumps
    let effects = &mut s.p.tracks[0].effects;
    effects[1].turn(list[0].of, 1.0, 0);
    effects[0].state = PluginState::new([&b"b"[..], &0.25f32.to_le_bytes()].concat());
    s.p.allow_plugins();
    assert!(most(&whole(&s), &dry, 0.25) < 1e-6 && failed().is_none());
    s.p.tracks[0].effects.iter().for_each(|e| drop(desk(e.plugin().unwrap(), e.state.as_ref()).unwrap()));
    std::thread::sleep(Duration::from_millis(1500));
    let mut m = Mixer::new(None);
    for from in [20480, 5120] {
        hurry(Duration::from_secs(10));
        let wet = mix(&mut m, &s, from, 9000, 1024);
        assert!(most(&wet, &dry[from as usize..], 0.25) < 1e-6, "{from}");
    }
    HURRY.set(None);
}

/// One that does something wrong, see test_vst2.rs.
fn wrong(what: &str) -> Plugin {
    let test = format!("wrong-{what}");
    vst2(&test, "half")
}
/// what an export makes of it, and the sound before that
fn with(e: Effect, name: &str) -> (Vec<Frame>, Vec<Frame>) {
    let mut s = studio(name, &[]);
    let dry = whole(&s);
    s.p.tracks[0].effects = vec![e];
    (whole(&s), dry)
}

#[test]
fn a_vst2_plugin_that_wants_more_channels_has_room_for_them() {
    let e = ready(wrong("grows")).unwrap();
    let (wet, dry) = with(e, "plugin-grows");
    assert_eq!(failed(), None);
    assert!(most(&wet, &dry, 0.5) < 1e-6);
    assert!(!ALL.lock().unwrap().news.iter().any(|n| n.contains("wrong-grows")));
}

#[test]
fn a_vst2_plugin_may_get_its_number_late() {
    let (wet, dry) = with(ready(wrong("number")).unwrap(), "plugin-number");
    assert!(most(&wet, &dry, 0.5) < 1e-6 && failed().is_none());
}

/// Its delay is another one each time it is switched off and on, so it is started again before the first chunk.
#[test]
fn nothing_is_lost_when_a_plugin_is_started_again_at_the_beginning() {
    let e = ready(wrong("switches")).unwrap();
    assert_eq!(e.plugin().unwrap().delay, DELAY as u32);
    for _ in 0..3 {
        let (wet, dry) = with(e.clone(), "plugin-switches");
        assert!(most(&wet, &dry, 0.5) < 1e-6 && failed().is_none());
    }
}

/// Each of these gives back the beat and the tempo it was told.
#[test]
fn a_plugin_knows_on_which_beat_of_the_timeline_it_is() {
    let of = |p: Plugin| Effect::new(Fx::Plugin(p));
    for e in [of(plugin("clock", "clock")), of(vst3("clock", "clock")), ready(wrong("clock")).unwrap()] {
        for on_clip in [false, true] {
            let mut s = studio("plugin-clock", &[]);
            s.p.tempo = Tempo { bpm: 90.0, from: 0.5 };
            s.p.tracks[0].clips[0].start = 15;
            let e = vec![e.clone()];
            if on_clip {
                s.p.tracks[0].clips[0].sound_effects = e
            } else {
                s.p.tracks[0].effects = e
            }
            let out = whole(&s);
            for k in [120, 121, 180] {
                let [beat, bpm] = out[k * CHUNK + 100];
                let want = ((k * CHUNK) as f32 / 48000.0 - 0.5) * 1.5;
                assert!((beat * 100.0 - want).abs() < 0.002 && (bpm * 1000.0 - 90.0).abs() < 0.01, "{on_clip} {k}: {beat} {want} {bpm}");
            }
            assert_eq!(failed(), None);
        }
    }
}

#[test]
fn nobody_waits_hours_for_a_plugin() {
    let why = ready(wrong("late")).unwrap_err();
    assert!(why.contains("10 seconds"), "{why}");
}

#[test]
fn a_vst2_plugin_with_one_channel_that_is_there_once_gets_both_sides() {
    let (wet, dry) = with(ready(wrong("mono")).unwrap(), "plugin-once");
    let sum: Vec<Frame> = dry.iter().map(|v| [(v[0] + v[1]) * 0.5; 2]).collect();
    assert!(most(&wet, &sum, 0.5) < 1e-6 && failed().is_none());
}

/// Whoever reports a sentence has to report the right one, or nobody finds out what it was.
#[test]
fn every_cause_has_a_sentence_of_its_own() {
    let look = |name: &str| look_into(&Path::new(FILE).join(name)).unwrap_err();
    let start = |p: Plugin, state: Option<&[u8]>| {
        let state = state.and_then(|s| PluginState::new(s.to_vec()));
        allow_plugin(&p, state.as_ref());
        loaded(&p, state.as_ref(), false).err().expect("it does not start").says("X")
    };
    let half = vst2("causes", "half");
    let other = |id: &str, file: &str| {
        know(id, &Path::new(FILE).join(file), false);
        named(id.into(), "x")
    };
    let all = [
        ("(VSTPluginMain)", look("wrong-null.vst")),
        ("isn't a VST2 plugin", look("wrong-magic.vst")),
        ("too many channels", ready(wrong("many")).unwrap_err()),
        ("(init)", ready(plugin("causes", "broken")).unwrap_err()),
        ("isn't in its file", start(other("clap:other", "causes"), None)),
        ("isn't in its file", start(other("vst3:other", "causes.vst3"), None)),
        ("isn't in its file", start(other("vst2:48616C66-0000000000000000", "causes.vst"), None)),
        ("another version", start(half, Some(b"bany"))),
        ("another version", start(half, Some(&[&b"v"[..], &[0; 12]].concat()))),
        ("are damaged", start(half, Some(b"what"))),
        ("are damaged", start(vst3("causes", "half"), Some(b"no"))),
        ("doesn't accept its saved", start(vst3("causes", "half"), Some(&[1, 0, 0, 0, 7]))),
    ];
    for (says, why) in all {
        assert!(why.contains(says), "{says}: {why}");
    }
    // it asks for more than anybody has while it plays
    with(ready(wrong("bursts")).unwrap(), "plugin-bursts");
    let why = failed().unwrap();
    assert!(why.contains("too many channels"), "{why}");
    // the program that should run it is not one
    let p = Process::start(Path::new(FILE)).unwrap();
    p.died(Err(std::io::ErrorKind::PermissionDenied.into()));
    assert!(ALL.lock().unwrap().news.iter().any(|n| n.contains("couldn't be started")));
}

#[test]
fn settings_that_are_empty_or_not_said_do_not_stop_a_plugin() {
    let e = ready(wrong("empty")).unwrap();
    assert_eq!(e.state.unwrap().bytes().unwrap(), [b'v', 0, 0, 0, 0, 0, 0, 0, 63], "no bytes of its own, so its values");
    assert_eq!(ready(plugin("mute", "mute")).unwrap().state, None);
    let all = ALL.lock().unwrap().news.clone();
    assert!(all.iter().any(|n| n.contains("mute") && n.contains("couldn't save its settings")), "{all:?}");
}

#[cfg(unix)]
#[test]
fn a_program_that_a_plugin_starts_does_not_hold_the_search() {
    let begin = Instant::now();
    let p = wrong("starts");
    ready(p).unwrap();
    assert!(begin.elapsed() < Duration::from_secs(10), "{:?}", begin.elapsed());
}

#[test]
fn the_64_bit_file_of_a_plugin_goes_before_the_other() {
    let file = |name: &str| Path::new(FILE).join(name);
    let is = |name: &str| ALL.lock().unwrap().known["vst2:both"].iter().flatten().next() == Some(&file(name));
    know("vst2:both", &file("32"), true);
    assert!(is("32"));
    know("vst2:both", &file("64"), false);
    assert!(is("64"));
    know("vst2:both", &file("32"), true);
    assert!(is("64"));
    // and when it is taken away the other one is there still
    let p = Plugin::new("vst2:both", "Both", "");
    allow_plugin(&p, None);
    know("vst2:both", &file("gone"), false);
    know("vst2:both", &file("alone.vst"), true);
    assert_ne!(desk(&p, None).err(), Some(No::Missing));
}

/// a file that tools/try-windows.sh brings along, None where that was not started
#[cfg(windows)]
fn real(name: &str) -> Option<PathBuf> {
    let file = std::env::current_exe().unwrap().with_file_name(name);
    assert!(file.is_file() || std::env::var_os("RUSTCUT_NEEDS_32").is_none(), "{name} is missing");
    file.is_file().then_some(file)
}

/// The real thing: another program, other sizes of everything, and the memory between the two.
#[cfg(windows)]
#[test]
fn a_32_bit_plugin_plays_in_its_own_program() {
    let Some(file) = real("test32.dll") else { return };
    assert!(runs_bits32() && is_bits32(&file));
    let all = look_into(&file).unwrap();
    // the same as in the 64 bit one, so a project works with either
    let other = look_into(&Path::new(FILE).join("look.vst")).unwrap();
    assert_eq!(all, other);
    let effects = all.iter().map(|a| {
        know(&a.id, &file, true);
        ready(Plugin::new(&a.id, &a.name, &a.maker)).unwrap()
    });
    let mut s = studio("plugin-32", &[]);
    s.p.tracks[0].effects = effects.collect();
    assert_eq!(s.p.tracks[0].effects[1].plugin().unwrap().delay, DELAY as u32);
    let dry = whole(&studio("plugin-32-plain", &[]));
    assert!(most(&whole(&s), &dry, 0.25) < 1e-6 && failed().is_none());
    s.p.tracks[0].effects[0].turn(plugin_value(1, "Gain", [0.0, 1.0, 0.5], 0.0), 1.0, 0);
    assert!(settle(&mut s.p, (0, 90), false).is_empty());
    assert!(most(&whole(&s), &dry, 0.5) < 1e-6 && failed().is_none());
}

/// It is written in C with an interface of its own, so a mistake in ours shows.
#[cfg(windows)]
#[test]
fn a_plugin_in_c_plays_with_32_and_64_bit() {
    let mut ids = vec![];
    for name in ["small32.dll", "small64.dll"] {
        let Some(file) = real(name) else { return };
        let all = look_into(&file).unwrap();
        let [a] = &all[..] else { panic!("{all:?}") };
        ids.push(a.id.clone());
        let whole_id = format!("{} {name}", a.id);
        know(&whole_id, &file, is_bits32(&file));
        let p = Plugin::new(&whole_id, &a.name, &a.maker);
        let mut e = ready(p).unwrap();
        e.turn(plugin_value(0, "Gain", [0.0, 1.0, 0.5], 0.0), 0.25, 0);
        let (wet, dry) = with(e, name);
        assert!(most(&wet, &dry, 0.25) < 1e-6 && failed().is_none(), "{name}");
    }
    assert_eq!(ids[0], ids[1], "one plugin, whatever its name says about the file");
}

#[test]
fn only_vst2_plugins_may_be_for_32_bit() {
    let d = crate::media::tests::dir("plugin-32-kinds");
    for (name, says) in
        [("a.vst3", "when they're VST2"), ("a.clap", "when they're VST2"), ("a.dll", if cfg!(windows) { "missing" } else { "on Windows" })]
    {
        std::fs::write(d.join(name), header::tests::dll(false, &["VSTPluginMain"])).unwrap();
        let why = look_into(&d.join(name)).unwrap_err();
        // beside the tests at GitHub lies the program for the last one
        assert!(why.contains(says) || name == "a.dll" && runs_bits32(), "{name}: {why}");
    }
    crate::media::tests::clear(&d);
}

/// `RUSTCUT_CLAP=file.clap cargo test a_real_plugin -- --ignored --nocapture`
#[test]
#[ignore = "needs a plugin of somebody else"]
fn a_real_plugin() {
    let file = PathBuf::from(std::env::var("RUSTCUT_CLAP").unwrap());
    let plain = studio("plugin-real-plain", &[]);
    let dry = mix(&mut Mixer::new(None), &plain, 0, 48000, 48000);
    for a in look_into(&file).unwrap() {
        know(&a.id, &file, false);
        let e = match ready(Plugin::new(&a.id, &a.name, &a.maker)) {
            Ok(e) => e,
            Err(e) => {
                println!("{}: {e}", a.name);
                continue;
            }
        };
        let (p, kept) = (*e.plugin().unwrap(), e.state.as_ref().and_then(|s| s.bytes()).map_or(0, |b| b.len()));
        let mut s = studio("plugin-real", &[p]);
        s.p.tracks[0].effects = vec![e];
        let begin = Instant::now();
        let wet = mix(&mut Mixer::new(None), &s, 0, 48000, 48000);
        let took = begin.elapsed();
        let again = mix(&mut Mixer::new(None), &s, 0, 48000, 1024);
        let loud = |v: &[Frame]| v.iter().fold(0f32, |m, v| m.max(v[0].abs()).max(v[1].abs()));
        println!(
            "{} by {}: {} samples late, {kept} bytes of state, {took:?} for a second, loud {:.2} from {:.2}, differs by {:.3}, twice the same within {:.6}, {:?}",
            a.name,
            a.maker,
            p.delay,
            loud(&wet),
            loud(&dry),
            most(&wet, &dry, 1.0),
            most(&wet, &again, 1.0),
            failed()
        );
    }
}

/// As the slider in the settings of a track does it, with the tidying up when it is let go.
#[test]
fn a_value_on_a_track_can_be_turned_again() {
    let mut p = Project::default();
    p.tracks[0].effects = vec![Effect::new(Fx::Plugin(plugin("again", "half")))];
    assert!(p.tracks[0].effects[0].turn(gain(), 0.25, 0));
    for v in [0.75, 0.5] {
        p.tracks[0].set_value(Lane::Fx(0, 0), 0, v);
        for when in ["held", "let go"] {
            let t = &p.tracks[0];
            assert_eq!((t.value(Lane::Fx(0, 0), 0.0), t.effects[0].turned_at(0.0)[0].1), (v, v), "{when}");
            p.check().unwrap();
        }
        let file = Project::read(&p.text().unwrap(), "a file").unwrap();
        assert_eq!(file.tracks[0].effects[0].turned_at(0.0)[0].1, v);
    }
}
