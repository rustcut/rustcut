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
    let whole = format!("clap:{test}.{id}");
    know(&whole, id, &Path::new(FILE).join(test));
    Plugin::new(&whole, id, "rustcut")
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
    for (id, says) in [("crash", "has crashed"), ("broken", "did not start"), ("hang", "does not answer")] {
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
    assert!(said.iter().any(|n| n.contains("alone-crash") && n.contains("started again")), "{said:?}");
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
    assert!(text.contains("clap:saved.half") && !text.contains(FILE), "{text}");
    assert_eq!(serde_json::from_str::<serde_json::Value>(&text).unwrap()["version"], PLUGS);
    assert_eq!(Project::read(&text, "a").unwrap().tracks[0].effects, s.p.tracks[0].effects);

    // whatever a stranger writes there is looked up and never opened
    for id in ["/usr/lib/evil.clap", "clap:../../evil", "", "clap:not.here"] {
        s.p.tracks[0].effects = vec![Effect::new(Fx::Plugin(Plugin::new(id, "Evil", "")))];
        mix(&mut Mixer::new(None), &s, 0, 2000, 2000);
        assert_eq!(failed().unwrap(), "The plugin Evil is not installed here");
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
    assert_eq!(all.len(), 7);
    assert_eq!(all[1], About { id: "late".into(), name: "Test".into(), maker: "rustcut".into() });
    assert!(look_into(Path::new("/not/there.clap")).is_err());
    assert_eq!(ready(plugin("ready", "late")).unwrap().delay, DELAY as u32);
    assert!(ready(plugin("ready", "broken")).unwrap_err().contains("did not start"));

    // an export finds out by itself how late they are
    let mut s = studio("plugin-settle", &[plugin("settle", "late")]);
    s.p.tracks[0].clips[0].sound_effects.push(Effect::new(Fx::Plugin(plugin("settle", "late"))));
    settle(&mut s.p).unwrap();
    let late = |e: &Effect| matches!(e.fx, Fx::Plugin(p) if p.delay == DELAY as u32);
    assert!(late(&s.p.tracks[0].effects[0]) && late(&s.p.tracks[0].clips[0].sound_effects[0]));
}

/// `RUSTCUT_CLAP=file.clap cargo test a_real_plugin -- --ignored --nocapture`
#[test]
#[ignore = "needs a plugin of somebody else"]
fn a_real_plugin() {
    let file = PathBuf::from(std::env::var("RUSTCUT_CLAP").unwrap());
    let plain = studio("plugin-real-plain", &[]);
    let dry = mix(&mut Mixer::new(None), &plain, 0, 48000, 48000);
    for a in look_into(&file).unwrap() {
        know(&a.id, &a.id, &file);
        let p = match ready(Plugin::new(&a.id, &a.name, &a.maker)) {
            Ok(p) => p,
            Err(e) => {
                println!("{}: {e}", a.name);
                continue;
            }
        };
        let s = studio("plugin-real", &[p]);
        let begin = Instant::now();
        let wet = mix(&mut Mixer::new(None), &s, 0, 48000, 48000);
        let took = begin.elapsed();
        let again = mix(&mut Mixer::new(None), &s, 0, 48000, 1024);
        let loud = |v: &[Frame]| v.iter().fold(0f32, |m, v| m.max(v[0].abs()).max(v[1].abs()));
        println!(
            "{} by {}: {} samples late, {took:?} for a second, loud {:.2} from {:.2}, differs by {:.3}, twice the same within {:.6}, {:?}",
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
