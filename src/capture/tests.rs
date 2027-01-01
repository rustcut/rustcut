use super::*;
use crate::audio::{Bank, Frame};
use crate::media::tests::{clear, dir};
use std::process::Command;

pub(super) fn slow(lens: Lens) -> Shoot {
    let encode = ["-c:v:0", "libx264", "-preset", "ultrafast", "-crf", "12"].map(String::from).to_vec();
    Shoot { lens, fps: 30, cursor: true, encode, pixels: "yuv420p" }
}

pub(super) fn plan(dir: PathBuf, mic: Option<Tape>) -> Plan {
    Plan {
        dir,
        screen: None,
        part: [0.0, 0.0, 1.0, 1.0],
        webcam: None,
        mic,
        computer: false,
        fps: 30,
        cursor: true,
        watch: None,
        countdown: Duration::from_millis(500),
        key: None,
    }
}

#[test]
fn picture_and_sound_have_the_same_clock() {
    let d = dir("together");
    let tape = Tape::fake(44100, true);
    let (on, stop, state) = (Arc::new(AtomicBool::new(true)), AtomicBool::new(false), Mutex::<State>::default());
    let (go, me) = (on.clone(), tape.clone());
    let speak = std::thread::spawn(move || {
        let (start, mut n) = (wall(), 0i64);
        while go.load(Relaxed) {
            let block: Vec<Frame> = (0..1024).map(|i| [((start + (n + i) as f64 / 44100.0) % 1.0) as f32; 2]).collect();
            n += 1024;
            let ready = start + n as f64 / 44100.0;
            std::thread::sleep(Duration::from_secs_f64((ready - wall()).max(0.0)));
            // the time the sound card says, not now: this thread wakes up late when busy
            me.heard(&block, ready - 1024.0 / 44100.0);
        }
    });
    let taken = std::thread::scope(|s| {
        s.spawn(|| {
            let begin = Instant::now();
            while state.lock().unwrap().since.is_none() && begin.elapsed().as_secs() < 30 {
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(Duration::from_secs(4));
            stop.store(true, Relaxed);
        });
        let shoots = vec![(Role::Screen, slow(Lens::Clock)), (Role::Webcam, slow(Lens::Clock))];
        record(plan(d.clone(), Some(tape)), shoots, &Player::new(Bank::default()), &state, &stop, &|| ())
    });
    on.store(false, Relaxed);
    speak.join().unwrap();
    let t = taken.unwrap().unwrap();
    println!("{:?}", t.parts.iter().map(|p| (p.media.dur, p.src)).collect::<Vec<_>>());
    assert_eq!((t.parts.len(), &t.trouble), (3, &vec![]));
    assert!(t.secs > 3.6 && t.secs < 6.0);
    let voice = &t.parts[2];
    assert!(t.parts[..2].iter().all(|f| (f.media.fps, f.media.matrix.as_str()) == (30.0, "bt709")));
    for p in &t.parts {
        assert!(p.src >= 0.49 && p.media.dur >= p.src + t.secs, "{p:?} is too short");
    }
    let bank = Bank::default();
    let m = Media { id: 1, ..voice.media.clone() };
    let pcm = bank.sound(&Project::default(), &m, &Clip::new(1, Kind::Media(1), 0, 10), true).unwrap();
    for film in &t.parts[..2] {
        let mut off = vec![];
        for k in 0..12 {
            let at = ((film.src + k as f64 * 0.31) * 30.0).ceil() / 30.0 - film.src;
            let mut c = Command::new("ffmpeg");
            c.args(["-v", "error", "-ss", &format!("{:.6}", film.src + at - 0.005), "-i"]).arg(&film.media.path);
            c.args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "yuv420p", "-"]);
            let y = *c.output().unwrap().stdout.get(500).expect("ffmpeg read no picture") as f64;
            let seen = ((y - 16.0) / 219.0 * 255.0 - 16.0) / 200.0;
            let heard = pcm.samples()[((voice.src + at) * 48000.0) as usize][0] as f64;
            let d = (seen - heard + 1.5).rem_euclid(1.0) - 0.5;
            if !(0.03..0.97).contains(&heard) || !(0.03..0.97).contains(&seen) {
                continue;
            }
            off.push(d * 1000.0);
        }
        println!("pictures against sound in ms: {off:.0?}");
        let middle = |v: &[f64]| {
            let mut v = v.to_vec();
            v.sort_by(f64::total_cmp);
            v[v.len() / 2]
        };
        assert!(off.len() > 6);
        // a jump at the start moves all of the first ones by more than a picture, a machine that stalls only some
        let (all, start) = (middle(&off), off[..3].iter().copied().min_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap());
        assert!(all.abs() < 21.0 && (start - all).abs() < 34.0, "{off:?}");
    }
    clear(&d);
}

#[test]
fn what_does_not_work_leaves_nothing_behind() {
    let d = dir("nothing");
    let go = |shoot, stop: bool| {
        record(
            plan(d.clone(), None),
            vec![(Role::Screen, shoot)],
            &Player::new(Bank::default()),
            &Default::default(),
            &AtomicBool::new(stop),
            &|| (),
        )
    };
    let e = go(slow(Lens::Broken), false).unwrap_err();
    assert!(e.starts_with("The screen could not be recorded: ") && e.len() > 45, "{e}");
    assert!(go(slow(Lens::Clock), true).unwrap().is_none());
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
    clear(&d);
}

#[test]
fn keys_that_can_be_heard_everywhere() {
    let c = Combo::read("Ctrl+Shift+R").unwrap();
    assert_eq!((c.ctrl, c.shift, c.alt), (true, true, false));
    assert!(Combo::read("F9").is_some() && Combo::read("Alt+7").is_some());
    for no in ["", "R", "Shift+R", "F13", "Ctrl+Space", "Ctrl+"] {
        assert_eq!(Combo::read(no), None, "{no}");
    }
}

#[cfg(windows)]
#[test]
fn the_recorder_ends_with_us() {
    let args = ["-v", "error", "-nostdin", "-re", "-f", "lavfi", "-i", "color=black", "-f", "null", "-"];
    let mut child = crate::media::ffmpeg().args(args).spawn().unwrap();
    let tied = together(&child);
    let _ = child.kill().and_then(|_| child.wait());
    assert!(tied);
}

#[test]
fn the_disk_has_room() {
    let free = free_space(&std::env::temp_dir().join("not/there")).unwrap();
    println!("{} MB free", free >> 20);
    assert!(free > 1 << 20 && free < 1 << 55);
}

#[test]
fn a_crash_loses_only_the_last_second() {
    let d = dir("crash");
    let [film, voice] = free_names(&d, [("Screen", "mkv"), ("Voice", "wav")]).unwrap();
    let zero = wall();
    let f = slow(Lens::Clock).film(&film, zero, &|| true).unwrap();
    let rec = Tape::fake(48000, true);
    let rec = (rec.record_into(voice.clone(), Some(zero)).unwrap(), rec);
    for k in 0..400 {
        rec.1.heard(&[[0.25; 2]; 480], zero + k as f64 / 100.0);
        std::thread::sleep(Duration::from_secs_f64((zero + k as f64 / 100.0 - wall()).max(0.0)));
    }
    f.crash();
    std::thread::sleep(Duration::from_millis(300));
    let t = rescue(&[film, voice]).unwrap();
    println!("{:?}", t.parts.iter().map(|p| (p.role, p.media.dur, &p.media.name)).collect::<Vec<_>>());
    assert_eq!((t.parts.len(), t.parts[0].media.name.as_str(), t.parts[1].media.name.as_str()), (2, "Screen 1.mkv", "Voice 1.wav"));
    assert!(t.trouble.is_empty() && t.parts[0].role == Role::Screen && t.parts[1].role == Role::Voice);
    assert!((2.0..4.3).contains(&t.parts[0].media.dur) && (3.9..4.1).contains(&t.parts[1].media.dur));
    clear(&d);
}

#[cfg(windows)]
#[test]
fn the_screen_of_windows() {
    use std::io::Write;
    let say = |s: String| _ = std::io::stderr().write_all(format!("SCREEN {s}\n").as_bytes());
    let d = dir("windows");
    let mut pad = Command::new("notepad").spawn().ok();
    std::thread::sleep(Duration::from_secs(4));
    let mut all = screens().unwrap();
    all.truncate(1);
    all.push(all[0].clone().part([0.25, 0.25, 0.75, 0.5]));
    let open = windows();
    say(format!("{all:?}, windows {:?}", open.iter().map(|w| (&w.name, w.size)).collect::<Vec<_>>()));
    all.extend(open.into_iter().find(|w| w.name.contains("Notepad")));
    let mut good = 0;
    for (n, screen) in all.into_iter().enumerate() {
        let (window, size) = (screen.window, screen.seen());
        let shoot = Shoot { lens: Lens::Screen(screen), ..slow(Lens::Clock) };
        for (i, (name, way)) in shoot.ways().iter().enumerate() {
            let path = d.join(format!("{n} {i}.mkv"));
            let begin = Instant::now();
            match shoot.start(way, &path, wall(), &|| true) {
                Err(e) => say(format!("{n} {name} failed: {e}")),
                Ok(mut f) => {
                    let first = begin.elapsed();
                    std::thread::sleep(Duration::from_secs(2));
                    let (count, seen) = (f.pictures(), f.picture());
                    f.end();
                    let m = probe(&path).unwrap();
                    let bright = seen.iter().map(|v| *v as u64).sum::<u64>() / seen.len() as u64;
                    let what = format!("{}x{} of {size:?}, {} fps, {:.2} s, mean {bright}", m.w, m.h, m.fps, m.dur);
                    say(format!("{n} {name} works: first after {first:.1?}, {count} small ones, {what}"));
                    assert!(window || [m.w, m.h] == size);
                    assert!(m.dur > 1.5 && count >= 8, "{name}: {} s and {count} pictures", m.dur);
                    good += 1;
                }
            }
        }
    }
    let _ = pad.as_mut().map(|p| p.kill());
    let mut key = Listener::new(Combo::read("Ctrl+Shift+F11").unwrap());
    say(format!("a key everywhere: {}", key.works() && !key.pressed()));
    assert!(good > 0);
    clear(&d);
}

#[test]
fn a_window_counts_for_the_screen_it_begins_on() {
    use super::screens::screen_of;
    // the one of a laptop in the middle, one above, one to the left, and in the list as macOS gives them
    let all = [[0.0, 0.0, 1440.0, 900.0], [0.0, -1080.0, 1920.0, 1080.0], [-1920.0, 0.0, 1920.0, 1080.0]];
    let on = |x: f64, y: f64| screen_of([x, y, 800.0, 600.0], &all);
    assert_eq!((on(100.0, 100.0), on(100.0, -900.0), on(-1800.0, 100.0)), (Some(0), Some(1), Some(2)));
    // the corners and edges they share belong to the one that begins there
    assert_eq!((on(0.0, 0.0), on(-1.0, 0.0), on(0.0, -1.0), on(-1920.0, 0.0)), (Some(0), Some(2), Some(1), Some(2)));
    assert_eq!((on(1440.0, 10.0), on(10.0, 900.0), on(1920.0, -1080.0)), (Some(0), Some(0), Some(1)), "the outermost edges");
    // on two at once its corner decides, and beside all of them what shows most
    assert_eq!((on(-10.0, 100.0), on(1400.0, -20.0)), (Some(2), Some(1)));
    assert_eq!((on(-100.0, -100.0), on(1500.0, -50.0), on(5000.0, 5000.0)), (Some(0), Some(1), None));
    assert_eq!(screen_of([0.0; 4], &[]), None);
}

#[test]
fn a_part_of_a_screen() {
    let s = Screen { at: [1920, 0], size: [2560, 1440], ..Default::default() };
    assert_eq!((s.clone().seen(), s.clone().part([0.0, 0.0, 1.0, 1.0]).crop), ([2560, 1440], [0; 4]));
    let p = s.clone().part([0.25, 0.5, 0.75, 1.0]);
    assert_eq!((p.crop, p.seen()), ([640, 720, 640, 0], [1280, 720]));
    assert_eq!(s.clone().part([0.5, 0.5, 0.5, 0.5]).seen(), [64, 64]);
    assert_eq!(s.clone().part([0.999, 0.999, 3.0, 3.0]).crop, [2496, 1376, 0, 0]);
    let odd = Screen { size: [1367, 769], ..Default::default() };
    assert_eq!(odd.seen(), [1366, 768]);
}

#[test]
fn what_falls_out_is_said_at_once() {
    let d = dir("fallsout");
    let tape = Tape::fake(48000, true);
    let (stop, state) = (AtomicBool::new(false), Mutex::<State>::default());
    let said = |state: &Mutex<State>| state.lock().unwrap().trouble.clone();
    let taken = std::thread::scope(|s| {
        s.spawn(|| {
            let begin = Instant::now();
            while state.lock().unwrap().since.is_none() && begin.elapsed().as_secs() < 30 {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(said(&state).is_empty());
            tape.unplug();
            while said(&state).is_empty() && begin.elapsed().as_secs() < 40 {
                std::thread::sleep(Duration::from_millis(5));
            }
            let heard = said(&state);
            stop.store(true, Relaxed);
            assert_eq!(heard, [(Role::Voice, "gone".to_string())]);
        });
        let shoots = vec![(Role::Screen, slow(Lens::Clock))];
        record(plan(d.clone(), Some(tape.clone())), shoots, &Player::new(Bank::default()), &state, &stop, &|| ())
    });
    assert!(taken.unwrap().unwrap().trouble.contains(&"gone".to_string()));
    clear(&d);
}

#[test]
fn a_shorter_copy_does_not_replace_a_recording() {
    let d = dir("aslong");
    let film = |name: &str, secs: &str| {
        let f = d.join(name);
        crate::media::tests::make(&["-f", "lavfi", "-i", &format!("color=red:s=64x36:r=30:d={secs}"), "-pix_fmt", "yuv420p"], &f);
        f
    };
    let (long, same, short) = (film("a.mkv", "3"), film("b.mkv", "3"), film("c.mkv", "2"));
    assert!(as_long(&same, &long) && !as_long(&short, &long) && !as_long(&d.join("none.mkv"), &long));
    clear(&d);
}

mod notes {
    use super::super::hands::{self, Key, Look, Mods, Name, Notes, told};
    use super::*;

    fn sign(c: char, types: Option<char>) -> Key {
        Key { name: Name::Sign(c), types }
    }

    #[test]
    fn what_is_typed_is_never_noted() {
        let none = Mods::default();
        let (ctrl, shift, alt) = (Mods { ctrl: true, ..none }, Mods { shift: true, ..none }, Mods { alt: true, ..none });
        let (graph, both) = (Mods { graph: true, ctrl: true, alt: true, ..none }, Mods { ctrl: true, alt: true, ..none });
        let said = |k: Key, m: Mods, all: bool| told(k, m, all).map(|t| t.0);
        let a = sign('A', Some('a'));
        // a letter, one with Shift, one typed with the right Alt, with Ctrl and Alt instead, and by its number
        let pad = Key { name: Name::Pad('7'), types: None };
        for (k, m) in
            [(a, none), (sign('A', Some('A')), shift), (sign('Q', Some('@')), graph), (sign('Q', Some('@')), both), (pad, alt), (a, graph)]
        {
            assert_eq!(said(k, m, false), None, "{k:?} {m:?}");
        }
        assert_eq!(said(sign(' ', Some(' ')), none, false), None);
        assert_eq!(said(sign('s', None), ctrl, false).unwrap(), "Ctrl+S");
        assert_eq!(said(sign('s', None), Mods { shift: true, ..both }, false).unwrap(), "Ctrl+Alt+Shift+S");
        assert_eq!(said(sign(' ', None), ctrl, false).unwrap(), "Ctrl+Space");
        assert_eq!(said(Key { name: Name::Special("Enter"), types: None }, none, false).unwrap(), "Enter");
        assert_eq!(said(Key { name: Name::Special("Tab"), types: None }, shift, false).unwrap(), "Shift+Tab");
        assert_eq!(said(a, Mods { system: true, ..none }, false).unwrap(), if cfg!(windows) { "Win+A" } else { "Super+A" });
        // only when somebody wants it
        assert_eq!(told(sign('Q', Some('@')), graph, true), Some(("@".into(), true)));
        assert_eq!(told(a, none, true), Some(("a".into(), true)));
    }

    /// 1 is Ctrl, 2 the letter S, 3 Enter, 4 the letter P
    fn key(code: u8) -> Option<Key> {
        match code {
            2 => Some(sign('S', Some('s'))),
            3 => Some(Key { name: Name::Special("Enter"), types: None }),
            4 => Some(sign('P', Some('p'))),
            _ => None,
        }
    }

    fn look(x: f32, button: bool, held: &[u8]) -> Look {
        let mut down = [false; 256];
        held.iter().for_each(|k| down[*k as usize] = true);
        Look { spot: [x, 0.5], button, down, mods: Mods { ctrl: held.contains(&1), ..Default::default() } }
    }

    #[test]
    fn looks_become_notes() {
        let every = Watch { mouse: true, keys: true, all: false };
        let go = |w: Watch, clicked: bool, key_of: Option<&str>| {
            let mut n = Notes::new(w);
            // Enter and the button are held since before it began
            n.look(1.0, look(0.1, true, &[3]), &key);
            n.look(1.1, look(0.1, false, &[]), &key);
            n.look(3.0, look(0.1, false, &[1]), &key);
            n.look(3.1, look(0.5, true, &[1, 2]), &key);
            n.look(3.2, look(0.5, true, &[1, 2]), &key);
            n.look(3.3, look(0.5, false, &[1]), &key);
            n.look(4.0, look(0.5, false, &[4]), &key);
            n.look(5.0, look(0.5, false, &[3]), &key);
            n.look(5.1, look(0.5, false, &[]), &key);
            n.look(9.0, look(0.9, true, &[1, 2]), &key);
            n.done(9.2, clicked, key_of.and_then(Combo::read))
        };
        let h = go(every, true, Some("Ctrl+S"));
        assert_eq!(h.clicks, [Tap { at: 3.1, len: 0.2, spot: [0.5, 0.5] }]);
        let keys: Vec<_> = h.keys.iter().map(|k| (k.at, k.len, k.key.as_str())).collect();
        assert_eq!(keys, [(3.1, 0.2, "Ctrl+S"), (5.0, 0.1, "Enter")]);
        // it stands still until it moves
        assert_eq!(h.mouse[..3], [[1.0, 0.1, 0.5], [3.0, 0.1, 0.5], [3.1, 0.5, 0.5]]);
        let h = go(every, false, None);
        assert_eq!((h.clicks.len(), h.keys.len()), (2, 3));
        // nothing but what was asked for
        let h = go(Watch { keys: false, ..every }, false, None);
        assert!(h.keys.is_empty() && h.clicks.len() == 2);
        let h = go(Watch { mouse: false, ..every }, false, None);
        assert!(h.mouse.is_empty() && h.clicks.is_empty() && h.keys.len() == 3);
    }

    /// The mouse jumps from side to side on a real X server, and the picture and the notes have to say so at the same time:
    /// xvfb-run -a -s "-screen 0 640x360x24" cargo test notes_are_in_step -- --ignored --nocapture
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore]
    fn notes_are_in_step() {
        let d = dir("instep");
        let x = |args: &str| assert!(Command::new("xdotool").args(args.split(' ')).status().unwrap().success());
        x("mousemove 100 180");
        let screen = screens().unwrap().remove(0);
        let (stop, state) = (AtomicBool::new(false), Mutex::<State>::default());
        let taken = std::thread::scope(|s| {
            s.spawn(|| {
                while state.lock().unwrap().since.is_none() {
                    std::thread::sleep(Duration::from_millis(5));
                }
                std::thread::sleep(Duration::from_millis(700));
                for n in 0..20 {
                    x(["mousemove 500 180", "mousemove 100 180"][n % 2]);
                    std::thread::sleep(Duration::from_millis(311));
                }
                // as quick as a finger is
                x("mousedown 1 sleep 0.06 mouseup 1");
                x("key --delay 60 ctrl+shift+s");
                x("type --delay 60 secret");
                std::thread::sleep(Duration::from_millis(1500));
                stop.store(true, Relaxed);
            });
            let watch = Some(Watch { mouse: true, keys: true, all: false });
            let plan = Plan { screen: Some(screen.clone()), watch, fps: 60, ..plan(d.clone(), None) };
            let shoot = Shoot { fps: 60, ..slow(Lens::Screen(screen.clone())) };
            record(plan, vec![(Role::Screen, shoot)], &Player::new(Bank::default()), &state, &stop, &|| ())
        });
        let t = taken.unwrap().unwrap();
        let hands = t.parts[0].media.hands.clone().unwrap();
        println!("{:?} {:?}", hands.clicks, hands.keys);
        let mut c = Command::new("ffmpeg");
        c.args(["-v", "error", "-i"]).arg(&t.parts[0].media.path).args(["-f", "rawvideo", "-pix_fmt", "gray", "-"]);
        let all = c.output().unwrap().stdout;
        // on which side something stands out
        let side = |f: &[u8]| {
            let at = |x: usize| {
                (150..210).flat_map(|y| &f[y * 640 + x - 30..y * 640 + x + 30]).fold((255, 0), |r, v| (r.0.min(*v), r.1.max(*v)))
            };
            let (a, b) = (at(100), at(500));
            b.1 - b.0 > a.1 - a.0
        };
        let sides: Vec<bool> = all.chunks_exact(640 * 360).map(side).collect();
        let seen: Vec<f64> = (1..sides.len()).filter(|i| sides[*i] != sides[i - 1]).map(|i| i as f64 / 60.0).collect();
        let noted: Vec<f64> = hands.mouse.windows(2).filter(|w| (w[0][1] - w[1][1]).abs() > 0.2).map(|w| w[1][0] as f64).collect();
        println!("{} jumps seen, {} noted", seen.len(), noted.len());
        let mut off: Vec<f64> = seen.iter().zip(&noted).map(|(s, n)| (s - n) * 1000.0).collect();
        println!("the picture is later by ms: {off:.0?}");
        off.sort_by(f64::total_cmp);
        println!("in the middle {:.1} ms", off[off.len() / 2]);
        assert!(seen.len() == 20 && noted.len() == 20 && off[10].abs() < 34.0);
        assert_eq!(hands.clicks.len(), 1);
        assert_eq!(hands.keys.iter().map(|k| k.key.as_str()).collect::<Vec<_>>(), ["Ctrl+Shift+S"]);
        clear(&d);
    }

    /// Run it as the one above. It needs xmessage.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore]
    fn a_window_that_moves_and_a_part_of_the_screen() {
        let x = |args: &str| {
            let out = Command::new("xdotool").args(args.split(' ')).output().unwrap();
            String::from_utf8(out.stdout).unwrap().trim().to_string()
        };
        let mut other = Command::new("xmessage").args(["-geometry", "200x100+50+40", "hello"]).spawn().unwrap();
        std::thread::sleep(Duration::from_secs(2));
        let window = windows().into_iter().find(|w| w.name.contains("xmessage")).unwrap();
        let part = screens().unwrap().remove(0).part([0.25, 0.5, 0.75, 1.0]);
        let go = |screen: Screen, steps: &[&str]| {
            let w = hands::Watcher::start(Watch { mouse: true, ..Default::default() }, screen, wall());
            std::thread::sleep(Duration::from_millis(600));
            for s in steps {
                x(s);
                std::thread::sleep(Duration::from_millis(100));
                x("mousedown 1 sleep 0.06 mouseup 1");
                std::thread::sleep(Duration::from_millis(100));
            }
            let h = w.done(f64::MAX, false, None).unwrap();
            h.clicks.iter().map(|c| c.spot).collect::<Vec<_>>()
        };
        let moved = format!("windowmove --sync {} 250 140 mousemove 300 165", window.handle);
        let seen = (go(window.clone(), &["mousemove 100 65", &moved]), go(part.clone(), &["mousemove 320 270", "mousemove 100 100"]));
        let _ = other.kill().and_then(|_| other.wait());
        println!("{window:?} {part:?} {seen:?}");
        // its frame is a pixel wide and not recorded
        assert_eq!(seen.0, [[0.245, 0.24]; 2]);
        // the second one is outside
        assert_eq!(seen.1, [[0.5, 0.5], [-0.1875, -0.4444]]);
    }
}

/// On the machines at GitHub it depends on them whether the screen may be recorded, the log says so.
#[cfg(target_os = "macos")]
#[test]
fn the_screen_of_a_mac() {
    let say = |s: String| println!("SCREEN {s}");
    if refused() {
        let why = screens().unwrap_err();
        say(format!("is not allowed here: {why}"));
        return assert!(why.contains("Privacy & Security") && windows().is_empty());
    }
    let d = dir("mac");
    let mut all = screens().unwrap();
    say(format!("{all:?}, windows {:?}", windows().iter().map(|w| (&w.name, w.size)).collect::<Vec<_>>()));
    all.truncate(1);
    all.push(all[0].clone().part([0.25, 0.25, 0.75, 0.5]));
    all.extend(windows().into_iter().next());
    for (n, screen) in all.into_iter().enumerate() {
        let begin = Instant::now();
        let s = cast::open(screen.clone(), 30, true, true, &|| true).unwrap();
        say(format!("{n} the first picture after {:.1?}, {:?} of {:?}", begin.elapsed(), s.size, screen.size));
        assert_eq!(s.size, screen.size);
        let place = cast::mac::place(&s);
        let mut f = Shoot { lens: Lens::Screen(s), ..slow(Lens::Clock) }.film(&d.join(format!("{n}.mkv")), wall(), &|| true).unwrap();
        std::thread::sleep(Duration::from_secs(2));
        let bright = f.picture().iter().map(|v| *v as u64).sum::<u64>() / f.picture().len() as u64;
        f.end();
        let m = probe(&f.path).unwrap();
        say(format!("{n} {}x{}, {:.2} s, mean {bright}, at {place:?}, the mouse {:?}", m.w, m.h, m.dur, cast::mac::mouse()));
        assert!([m.w, m.h] == screen.seen() && m.dur > 1.5 && place.is_some());
    }
    clear(&d);
}

/// By hand in a session with Wayland and a portal: `cargo test the_screen_of_wayland -- --ignored --nocapture`. `RUSTCUT_SHOW` keeps
/// what it recorded in that folder.
#[cfg(target_os = "linux")]
#[test]
#[ignore]
fn the_screen_of_wayland() {
    assert!(asks(), "this is no Wayland");
    println!("{:?} {:?}", screens().unwrap(), can());
    let d = std::env::var_os("RUSTCUT_SHOW").map_or_else(|| dir("wayland"), PathBuf::from);
    let (first, small) = choose(true, &AtomicBool::new(false)).unwrap();
    println!("chosen {first:?}, mean of the picture {}", small.iter().map(|v| *v as u64).sum::<u64>() / small.len() as u64);
    let session = Session::default();
    let other = session.clone();
    std::thread::spawn(move || {
        while other.state().since.is_none() {
            std::thread::sleep(Duration::from_millis(10));
        }
        // whoever wants to try what the desktop does to it takes his time
        std::thread::sleep(Duration::from_secs(std::env::var("RUSTCUT_SECS").map_or(4, |s| s.parse().unwrap())));
        other.stop();
    });
    let screen = Some(first.clone());
    let plan = Plan { screen, watch: Some(Watch { mouse: true, keys: false, all: false }), ..plan(d, None) };
    let begin = Instant::now();
    let t = session.run(plan, &Player::new(Bank::default()), &|| ()).unwrap().unwrap();
    println!("{:.1?} {:?} {:?}", begin.elapsed(), t, session.state().chosen);
    let m = &t.parts[0].media;
    assert!(m.dur + 0.1 >= t.secs && [m.w, m.h] == first.seen());
}
