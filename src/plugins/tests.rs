use super::test_plugin::{DELAY, FILE};
use super::*;
use crate::audio::tests::Studio;
use crate::audio::{CHUNK, Frame, Mixer};
use crate::model::*;
use std::sync::atomic::AtomicBool;

#[test]
#[ignore = "a process of its own, for the tests of plugins"]
fn the_other_side() {
    if let Some(file) = std::env::var_os("RUSTCUT_TEST_PLUGIN") {
        let look = std::env::var("RUSTCUT_TEST_LOOK").is_ok_and(|l| l == "true");
        _ = if look { super::look(file.as_ref()) } else { run(file.as_ref()) };
    }
}

/// One of them as an effect. Every test has a process of its own, or one that crashes would be seen in others.
fn plugin(test: &str, id: &str) -> Plugin {
    // the same ids are in all files here, what is behind the space is only for this list
    let whole = format!("clap:{id} {test}");
    know(&whole, &Path::new(FILE).join(test));
    named(whole, id)
}
fn vst3(test: &str, id: &str) -> Plugin {
    let whole = format!("vst3:{} {test}", test_vst3::IDS[(id == "late") as usize]);
    know(&whole, &Path::new(FILE).join(test).with_extension("vst3"));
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
    let said = ALL.lock().unwrap().news.clone(); // `news` would take away those of other tests
    assert!(said.iter().any(|n| n.contains("alone-crash") && n.contains("was restarted")), "{said:?}");
}

#[test]
fn what_is_too_slow_is_off_while_playing_and_there_in_an_export() {
    let s = studio("plugin-slow", &[plugin("slow", "slow")]);
    let plain = studio("plugin-slow-plain", &[]);
    let dry = mix(&mut Mixer::new(None), &plain, 0, 72000, 1024);
    let mut m = Mixer::new(None);
    let begin = Instant::now();
    let mut out = vec![];
    for i in 0..72000 / 1024 {
        std::thread::sleep((begin + Duration::from_micros(i * 21333)).saturating_duration_since(Instant::now()));
        hurry(Duration::from_millis(5));
        out.extend(mix(&mut m, &s, i as i64 * 1024, 1024, 1024));
    }
    HURRY.set(None);
    let end = out.len() - 4096;
    assert!(most(&out[end..], &dry[end..], 1.0) < 1e-6, "the sound without it");
    let said = ALL.lock().unwrap().news.clone(); // `news` would take away those of other tests
    assert!(said.iter().any(|n| n.contains("too slow")), "{said:?}");
    let wet = mix(&mut Mixer::new(None), &s, 0, 9000, 9000);
    assert!(most(&wet, &dry[..9000], 0.5) < 1e-6 && failed().is_none());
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
        assert!(failed().unwrap().contains("is waiting for your yes"));
        s.p.allow_plugins();
        mix(&mut Mixer::new(None), &s, 0, 2000, 2000);
        assert_eq!(failed().unwrap(), "The plugin Evil isn't installed here");
        assert!(!ALL.lock().unwrap().running.keys().any(|f| f.to_string_lossy().contains("evil")));
    }
    let huge = text.replace("\"delay\":77", "\"delay\":4000000000");
    let Fx::Plugin(p) = Project::read(&huge, "a").unwrap().tracks[0].effects[0].fx else { panic!() };
    assert_eq!(p.delay, 480000);
}

#[test]
fn processes_end_when_nobody_needs_them() {
    let s = studio("plugin-ends", &[plugin("ends", "half")]);
    let file = Path::new(FILE).join("ends");
    let there = || ALL.lock().unwrap().running.get(&file).and_then(Weak::upgrade).is_some();
    mix(&mut Mixer::new(None), &s, 0, 5000, 1024);
    assert!(there(), "it idles for the next jump");
    let old: Vec<_> = ALL.lock().unwrap().idle.extract_if(.., |i| i.0.process.file == file).collect();
    let memory = old[0].0.shared.path().to_path_buf();
    assert_eq!(memory.is_file(), cfg!(windows), "its name is only needed until the other side has opened it");
    drop(old);
    assert!(!there() && !memory.exists());
    assert_eq!(CHUNK, 256);
}

#[test]
fn a_file_says_what_is_in_it() {
    let all = look_into(&Path::new(FILE).join("look")).unwrap();
    assert_eq!(all.len(), 9);
    assert_eq!(all[2], About { id: "clap:late".into(), name: "Test".into(), maker: "rustcut".into() });
    assert!(look_into(Path::new("/not/there.clap")).is_err());
    let e = ready(plugin("ready", "late")).unwrap();
    assert_eq!((e.plugin().unwrap().delay, e.state), (DELAY as u32, set(0.5)));
    assert!(ready(plugin("ready", "huge")).unwrap_err().contains("larger than 16 MB"));
    assert!(ready(plugin("ready", "broken")).unwrap_err().contains("didn't start"));

    // an export finds out by itself how late they are
    let mut s = studio("plugin-settle", &[plugin("settle", "late")]);
    s.p.tracks[0].clips[0].sound_effects.push(Effect::new(Fx::Plugin(plugin("settle", "late"))));
    settle(&mut s.p).unwrap();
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
    assert_eq!(trouble(&of, set(0.125).as_ref()), Some(No::Stranger));

    // an export stops, a player goes on without it, and nobody has started anything
    let out = s.dir.join("a.wav");
    let why = crate::export::tests::go(&s.p, &out, |x| x.format = crate::export::Format::Wav).unwrap_err();
    assert!(why.contains("is waiting for your yes"), "{why}");
    hurry(Duration::from_secs(5));
    let mut m = Mixer::new(None);
    assert!(most(&mix(&mut m, &s, 0, 9000, 1024), &dry, 1.0) < 1e-6);
    assert!(!ALL.lock().unwrap().running.contains_key(&Path::new(FILE).join("strange")));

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
    let mut news = None;
    assert!(soon(&mut || {
        w.plug.hand(&[[0.0; 2]; CHUNK], &[]);
        wake_all();
        news = w.news();
        news.is_some()
    }));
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

/// The other standard, with all that differs in it.
#[test]
fn a_vst3_plugin_does_the_same() {
    let all = look_into(&Path::new(FILE).join("look.vst3")).unwrap();
    assert_eq!(
        all.iter().map(|a| (&*a.id, &*a.name, &*a.maker)).collect::<Vec<_>>(),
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

/// `RUSTCUT_CLAP=file.clap cargo test a_real_plugin -- --ignored --nocapture`
#[test]
#[ignore = "needs a plugin of somebody else"]
fn a_real_plugin() {
    let file = PathBuf::from(std::env::var("RUSTCUT_CLAP").unwrap());
    let plain = studio("plugin-real-plain", &[]);
    let dry = mix(&mut Mixer::new(None), &plain, 0, 48000, 48000);
    for a in look_into(&file).unwrap() {
        know(&a.id, &file);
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
