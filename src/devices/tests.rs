use super::*;
use std::collections::HashMap;
use std::sync::atomic::AtomicUsize;

fn feed() -> (Feed, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let c = calls.clone();
    let f = Feed::new(move || _ = c.fetch_add(1, SeqCst));
    f.0.front.store(true, SeqCst);
    (f, calls)
}

fn take(f: &Feed) -> Vec<News> {
    std::mem::take(&mut *f.0.news.lock().unwrap())
}
/// control and move of what was done
fn did(f: &Feed) -> Vec<(String, Move)> {
    take(f).into_iter().filter_map(|n| if let News::Did(_, c, m) = n { Some((c, m)) } else { None }).collect()
}

/// numbers that look random and are the same each time
fn dice(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    *seed >> 33
}

#[test]
fn messages_of_midi_say_what_was_done() {
    use midi::message;
    let is = |m: &[u8], name: &str, what: Move| assert_eq!(message(m), Some((name.into(), what)), "{m:02x?}");
    is(&[0x90, 36, 100], "note 1 36", Move::Down);
    is(&[0x9f, 36, 0], "note 16 36", Move::Up);
    is(&[0x80, 36, 64], "note 1 36", Move::Up);
    is(&[0xb2, 7, 127], "cc 3 7", Move::At(1.0));
    is(&[0xe0, 0x7f, 0x7f], "bend 1", Move::At(1.0));
    is(&[0xe0, 0, 0], "bend 1", Move::At(0.0));
    is(&[0xc0, 5], "program 1 5", Move::Down);
    // the clock, pressure, orders for the channel, half a message, data where a status belongs
    for none in [&[0xf8][..], &[0xfe], &[0xd0, 5], &[0xa0, 1, 2], &[0xb0, 123, 0], &[0x90, 36], &[0x90, 0x80, 1], &[36, 100], &[]] {
        assert_eq!(message(none), None, "{none:02x?}");
    }
}

#[test]
fn a_packet_is_cut_into_its_messages() {
    let cut = |b: &[u8]| {
        let mut out = vec![];
        midi::packet(b, |m| out.push(m.to_vec()));
        out
    };
    assert_eq!(cut(&[0xb0, 1, 2, 1, 3, 0xf8, 1, 4]), [[0xb0, 1, 2], [0xb0, 1, 3], [0xb0, 1, 4]]);
    assert_eq!(cut(&[0xf0, 1, 2, 3, 0xf7, 0xc0, 9]), [[0xc0, 9]]);
    assert_eq!(cut(&[0x90, 1, 0x80, 1, 2]), [[0x80, 1, 2]]);
}

#[test]
fn nothing_a_device_sends_is_too_much() {
    let (f, _) = feed();
    let (mut seed, mut wheels) = (7, HashMap::new());
    for _ in 0..20_000 {
        let bytes: Vec<u8> = (0..dice(&mut seed) % 12).map(|_| dice(&mut seed) as u8).collect();
        midi::packet(&bytes, |m| _ = midi::message(m));
        let _ = midi::message(&bytes);
        if let Some(r) = wheel::Report::read(&bytes) {
            r.tell(wheels.insert(1u64, r), &f, 1);
        }
    }
    let all = f.0.news.lock().unwrap();
    assert!(all.len() <= MOST && all.contains(&News::Lost), "{}", all.len());
    assert!(all.iter().all(|n| !matches!(n, News::Did(_, _, Move::Push(x)) if !(-1.0..=1.0).contains(x))));
}

#[test]
fn a_flood_keeps_who_came_and_went() {
    let (f, calls) = feed();
    f.came(1, Kind::Midi, "2- nanoKONTROL2 ", None);
    (0..3 * MOST).for_each(|_| f.did(1, "cc 1 1", Move::At(0.5)));
    f.gone(1);
    let all = take(&f);
    let name = "nanoKONTROL2".to_string();
    assert_eq!(all[0], News::Came(Device { id: 1, kind: Kind::Midi, name, trouble: None }));
    assert_eq!((all.iter().filter(|n| **n == News::Lost).count(), all.last()), (1, Some(&News::Gone(1))));
    // one call wakes the window, not one for each
    assert_eq!(calls.load(SeqCst), 1);
    f.0.front.store(false, SeqCst);
    f.did(1, "cc 1 1", Move::At(0.5));
    assert!(take(&f).is_empty(), "another program is in front");
    assert_eq!(tidy("\u{0}\n", Kind::Pad), "Gamepad");
    assert_eq!(tidy("X-Touch - one", Kind::Midi), "X-Touch - one");
}

#[test]
fn the_wheel_counts_around_and_the_ring_has_seven_steps() {
    let (f, _) = feed();
    let r = |ring: i8, jog, low, high| wheel::Report::read(&[ring as u8, jog, 0, low, high]).unwrap();
    let all = [r(0, 254, 0, 0), r(0, 1, 0, 0), r(0, 255, 0, 0), r(-7, 255, 0x10, 0), r(0, 255, 0, 1)];
    for (i, now) in all.iter().enumerate() {
        now.tell(i.checked_sub(1).map(|i| all[i]), &f, 1);
    }
    let is = |c: &str, m| (c.to_string(), m);
    let want = [
        is("wheel ring", Move::Push(0.0)),
        is("wheel jog", Move::Turn(3.0)),
        is("wheel jog", Move::Turn(-2.0)),
        is("wheel ring", Move::Push(-1.0)),
        is("wheel button 5", Move::Down),
        is("wheel ring", Move::Push(0.0)),
        is("wheel button 5", Move::Up),
        is("wheel button 9", Move::Down),
    ];
    assert_eq!(did(&f), want);
    assert_eq!(wheel::Report::read(&[1, 2]), None);
}

/// What is told when the left stick goes through these places.
fn pushes(all: &[f32]) -> Vec<f32> {
    let (f, _) = feed();
    let mut told = None;
    for at in all {
        pad::Look { buttons: vec![], sticks: vec![*at] }.tell(&mut told, &f, 1);
    }
    did(&f).iter().map(|d| if let Move::Push(x) = d.1 { x } else { panic!("{d:?}") }).collect()
}

#[test]
fn a_stick_that_trembles_says_nothing() {
    let one = 2.0 / 255.0;
    assert_eq!(pushes(&[0.0, one, -one, 2.0 * one, 0.09, 0.0, 0.099, 0.11, 0.095]), [0.0]);
    // on the edge it does not go in and out, and its middle is told once
    assert_eq!(pushes(&[0.02, 0.5, 0.11, 0.095, 0.105, 0.11, 0.0, 0.13]), [0.0, 0.5, 0.11, 0.0, 0.13]);
    assert_eq!(pushes(&[0.7, 0.7 + one, 0.7, 0.7 + one]), [0.7], "a hand that holds it still");
    // slower than any step that counts, it still gets there
    let slow: Vec<f32> = (0..=1000).map(|i| i as f32 / 1000.0).collect();
    let told = pushes(&slow);
    assert!(told.windows(2).all(|w| w[1] - w[0] < 0.13) && *told.last().unwrap() > 0.985, "{told:?}");
    assert_eq!(pushes(&[0.0, f32::NAN, 7.0]), [0.0, 1.0]);
}

#[test]
fn a_gamepad_that_windows_only_counts() {
    let mut on = [false; 14];
    on[1] = true;
    let sony = pad::by_number(true, &on, 2, &[0.5, 0.0, 1.0, 0.0, 0.0, 0.5]).unwrap();
    assert_eq!(sony.sticks, [0.0, 1.0, 1.0, 0.0], "up is more");
    let down = |l: &pad::Look| l.buttons.iter().enumerate().filter(|b| *b.1).map(|b| pad::button(b.0)).collect::<Vec<_>>();
    assert_eq!(down(&sony), ["pad south", "pad up", "pad right"]);
    let other = pad::by_number(false, &on, 0, &[0.5, 1.0]).unwrap();
    assert_eq!((down(&other), other.sticks.len(), pad::stick(5)), (vec!["pad button 2".into()], 6, "pad axis 2".into()));
    // the program has lost the keyboard, nobody pushes all of them
    assert_eq!(pad::by_number(true, &on, 0, &[0.0; 6]), None);
    assert!(pad::by_number(false, &on, 0, &[]).is_some());
    assert!(pad::by_number(true, &[], 99, &[0.5]).is_some());
}

#[test]
fn midi_is_open_only_in_front_and_when_it_is_wanted() {
    let (f, _) = feed();
    let is = |front: bool, music: bool| {
        f.0.front.store(front, SeqCst);
        f.0.music.store(music, SeqCst);
        f.music()
    };
    assert_eq!([is(true, true), is(true, false), is(false, true)], [true, false, false]);
    f.0.over.store(true, SeqCst);
    assert!(!is(true, true));
}

#[cfg(target_os = "linux")]
mod on_linux {
    use super::*;
    use crate::devices::linux::{Files, Has, Range, Reader, bits};
    use crate::media::tests::{clear, dir};
    use std::io::Write;

    fn has(name: &str, keys: &str, wheels: &str, axes: &str) -> Has {
        Has { name: name.into(), keys: bits(keys), wheels: bits(wheels), axes: bits(axes), ..Default::default() }
    }
    /// as an Xbox 360 gamepad stands in /sys
    fn xbox() -> Has {
        Has { vendor: 0x045e, ..has("Microsoft X-Box 360 pad", "7cdb000000000000 0 0 0 0", "0", "3003f") }
    }
    fn range(axis: u16) -> Option<Range> {
        Some(match axis {
            2 | 5 => (0, 255, 0),
            0x10 | 0x11 => (-1, 1, 0),
            _ => (-32768, 32767, 0),
        })
    }
    const WHOLE: (u16, u16, i32) = (0, 0, 0);

    #[test]
    fn the_events_of_a_gamepad() {
        let (f, _) = feed();
        let has = xbox();
        assert_eq!(has.kind(), Some(Kind::Pad));
        let mut r = Reader::new(&has, range);
        let mut go = |all: &[(u16, u16, i32)]| {
            all.iter().chain([&WHOLE]).for_each(|e| assert!(r.event(*e, &f, 1)));
            did(&f)
        };
        let is = |c: &str, m| (c.to_string(), m);
        let sticks = go(&[]);
        assert!(sticks.len() == 4 && sticks.iter().all(|s| matches!(s.1, Move::Push(x) if x.abs() < 0.001)), "{sticks:?}");
        // the kernel calls X what Microsoft does, and gives it the number of the north
        assert_eq!(go(&[(1, 0x133, 1)]), [is("pad west", Move::Down)]);
        assert_eq!(go(&[(1, 0x133, 2)]), [], "held");
        assert_eq!(go(&[(1, 0x133, 0), (1, 0x130, 1)]), [is("pad south", Move::Down), is("pad west", Move::Up)]);
        assert_eq!(go(&[(3, 1, -32768)]), [is("pad ly", Move::Push(1.0))], "up is more");
        assert_eq!(go(&[(3, 2, 100)]), []);
        assert_eq!(go(&[(3, 2, 140)]), [is("pad l2", Move::Down)]);
        assert_eq!(go(&[(3, 2, 110)]), [], "it does not flutter");
        assert_eq!(go(&[(3, 2, 0), (3, 0x10, -1)]), [is("pad l2", Move::Up), is("pad left", Move::Down)]);
        assert_eq!(go(&[(3, 0x10, 1)]), [is("pad left", Move::Up), is("pad right", Move::Down)]);
        // the button that opens Steam
        assert_eq!(go(&[(1, 0x13c, 1)]), []);
        assert!(!r.event((0, 3, 0), &f, 1), "some are missing");
    }

    #[test]
    fn which_files_are_devices_for_hands() {
        // PlayStation: the gamepad, its motion sensors and its touchpad
        assert_eq!(has("Wireless Controller", "7fdb000000000000 0 0 0 0", "0", "3003f").kind(), Some(Kind::Pad));
        assert_eq!(has("Wireless Controller Motion Sensors", "0", "0", "3f").kind(), None);
        assert_eq!(has("Wireless Controller Touchpad", "2420 10000 0 0 0 0", "0", "260800000000003").kind(), None);
        assert_eq!(has("keyboard", "402000000 3803078f800d001 feffffdfffefffff fffffffffffffffe", "0", "0").kind(), None);
        assert_eq!(has("mouse", "ff0000 0 0 0 0", "943", "0").kind(), None);
        assert_eq!(has("PowerMate", "1 0 0 0 0", "80", "0").kind(), Some(Kind::Wheel));
        assert_eq!(Has { vendor: 0x0b33, ..has("Contour Design ShuttleXpress", "1f0 0 0 0 0", "180", "0") }.kind(), Some(Kind::Wheel));
        // a mouse of the same maker
        assert_eq!(Has { vendor: 0x0b33, ..has("Contour Design RollerMouse", "ff0000 0 0 0 0", "943", "0") }.kind(), None);
        assert_eq!(bits("1 zz"), [0, 1]);
    }

    #[test]
    fn the_kernel_leaves_out_the_ring_when_it_is_back() {
        let (f, _) = feed();
        let has = Has { vendor: 0x0b33, ..has("ShuttleXpress", "1f0 0 0 0 0", "180", "0") };
        let mut r = Reader::new(&has, |_| None);
        let mut go = |all: &[(u16, u16, i32)]| {
            all.iter().chain([&WHOLE]).for_each(|e| assert!(r.event(*e, &f, 1)));
            did(&f)
        };
        let is = |c: &str, m| (c.to_string(), m);
        assert_eq!(go(&[(2, 7, 40), (2, 8, 7)]), [is("wheel ring", Move::Push(1.0))]);
        assert_eq!(go(&[(2, 7, 41)]), [is("wheel ring", Move::Push(0.0)), is("wheel jog", Move::Turn(1.0))]);
        assert_eq!(go(&[(2, 7, 41), (1, 0x104, 1)]), [is("wheel button 5", Move::Down)]);
        assert_eq!(go(&[(2, 7, 255), (1, 0x104, 0)]), [is("wheel jog", Move::Turn(-42.0)), is("wheel button 5", Move::Up)]);
    }

    /// It was out and in again with the same name while nobody listened.
    #[test]
    fn a_gamepad_that_came_back_is_heard() {
        let d = dir("devices");
        let (dev, about) = (d.join("dev"), d.join("sys/event7/device"));
        [&dev, &about.join("capabilities")].iter().for_each(|d| std::fs::create_dir_all(d).unwrap());
        std::fs::write(about.join("name"), "Gamepad 1\n").unwrap();
        std::fs::write(about.join("capabilities/key"), "7cdb000000000000 0 0 0 0").unwrap();
        // both ends open, or reading would say that it is gone
        let plug = || {
            let path = dev.join("event7");
            let name = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
            // SAFETY: the path ends with a zero and lives longer than the call
            assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
            std::fs::File::options().read(true).write(true).open(path).unwrap()
        };
        let press = |mut f: &std::fs::File, value: i32| {
            for (kind, code, value) in [(1u16, 0x130u16, value), (0, 0, 0)] {
                let mut e = vec![0; size_of::<libc::input_event>() - 8];
                e.extend(kind.to_ne_bytes().into_iter().chain(code.to_ne_bytes()).chain(value.to_ne_bytes()));
                f.write_all(&e).unwrap();
            }
        };
        let id = |n: &News| if let News::Came(d) = n { d.id } else { panic!("{n:?}") };
        let south = |id, m| News::Did(id, "pad south".into(), m);
        let only_south = |all: Vec<News>| all.into_iter().filter(|n| !matches!(n, News::Did(_, _, Move::Push(_)))).collect::<Vec<_>>();

        let (f, _) = feed();
        let mut files = Files::new(&dev, d.join("sys"));
        let pad = plug();
        files.look(&f, "event7");
        let first = id(&only_south(take(&f))[0]);
        press(&pad, 1);
        files.read(&f, |_| true);
        assert_eq!(only_south(take(&f)), [south(first, Move::Down)]);
        press(&pad, 0);
        files.again(&f);
        assert_eq!(only_south(take(&f)), [], "what was done for another program");

        std::fs::remove_file(dev.join("event7")).unwrap();
        let back = plug();
        drop(pad);
        files.look(&f, "event7");
        files.again(&f);
        let news = only_south(take(&f));
        assert_eq!((news.len(), &news[0]), (2, &News::Gone(first)));
        press(&back, 1);
        files.read(&f, |_| true);
        assert_eq!(only_south(take(&f)), [south(id(&news[1]), Move::Down)]);

        // and gone for good while it is read
        std::fs::remove_file(dev.join("event7")).unwrap();
        drop(back);
        files.read(&f, |_| true);
        assert_eq!(take(&f), [News::Gone(id(&news[1]))]);
        clear(&d);
    }

    /// Another program was in front, and the wheel was turned there.
    #[test]
    fn a_wheel_does_not_jump_when_the_window_comes_back() {
        let (f, _) = feed();
        let has = Has { vendor: 0x0b33, ..has("ShuttleXpress", "1f0 0 0 0 0", "180", "0") };
        let mut r = Reader::new(&has, |_| None);
        r.begin(&f, 1);
        for jog in [40, 41] {
            [(2, 7, jog), WHOLE].iter().for_each(|e| _ = r.event(*e, &f, 1));
        }
        r.again(|_| None);
        r.begin(&f, 1);
        for jog in [90, 91] {
            [(2, 7, jog), WHOLE].iter().for_each(|e| _ = r.event(*e, &f, 1));
        }
        let turns: Vec<Move> = did(&f).into_iter().filter(|d| d.0 == "wheel jog").map(|d| d.1).collect();
        assert_eq!(turns, [Move::Turn(1.0), Move::Turn(1.0)]);
    }

    #[test]
    fn any_event_is_survived() {
        let (f, _) = feed();
        let mut seed = 3;
        let wheel = Has { vendor: 0x0b33, ..has("ShuttleXpress", "1f0 0 0 0 0", "180", "0") };
        for has in [xbox(), has("stick", "fff00000000 0 0 0 0", "0", "ff"), has("PowerMate", "1 0 0 0 0", "80", "0"), wheel] {
            let odd = |n: u16| [Some((5, 5, 5)), Some((i32::MIN, i32::MAX, 0)), Some((0, 1, i32::MAX)), None][n as usize % 4];
            let mut r = Reader::new(&has, odd);
            for _ in 0..20_000 {
                let code = [dice(&mut seed) as u16 % 0x30, dice(&mut seed) as u16 % 0x300][dice(&mut seed) as usize % 2];
                let value = [dice(&mut seed) as i32 % 3, (dice(&mut seed) as i32).wrapping_mul(3)][dice(&mut seed) as usize % 2];
                r.event((dice(&mut seed) as u16 % 4, code, value), &f, 1);
            }
            assert!(did(&f).iter().all(|d| !matches!(d.1, Move::Push(x) if !(-1.0..=1.0).contains(&x))));
        }
    }
}

/// With the real devices of this computer, whatever they are: on and off again, and the threads end. Not on a Mac, which wants the
/// thread of the window for it.
#[cfg(not(target_os = "macos"))]
#[test]
fn it_can_be_switched_on_and_off() {
    for _ in 0..3 {
        let mut d = Devices::open(|| ());
        for (front, music) in [(true, true), (false, true), (true, false), (true, true)] {
            d.listen(front, music);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        let weak = Arc::downgrade(&d.inner);
        println!("{:?}", d.take());
        drop(d);
        let began = std::time::Instant::now();
        while weak.strong_count() > 0 {
            assert!(began.elapsed().as_secs() < 20, "the thread still listens");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

#[test]
fn lines_of_the_pretended_ones() {
    let (f, _) = feed();
    let mut wheels = HashMap::new();
    for l in [
        "came 4 midi nano KONTROL",
        "midi 4 b0 07 7f",
        "wheel 2 0 5 0",
        "wheel 2 0 6 0",
        "pad 3 south 1",
        "pad 3 lx -0.5",
        "gone 4",
        "what",
        "pad x",
    ] {
        pretend::line(&f, l, &mut wheels);
    }
    let all = take(&f);
    assert!(matches!(&all[0], News::Came(d) if d.name == "nano KONTROL" && d.id == 4));
    let did = |id, c: &str, m| News::Did(id, c.into(), m);
    let want = [
        did(4, "cc 1 7", Move::At(1.0)),
        did(2, "wheel ring", Move::Push(0.0)),
        did(2, "wheel jog", Move::Turn(1.0)),
        did(3, "pad south", Move::Down),
        did(3, "pad lx", Move::Push(-0.5)),
        News::Gone(4),
    ];
    assert_eq!(all[1..], want);
}
