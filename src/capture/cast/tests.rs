use super::*;
use crate::audio::{Bank, Player};
use crate::capture::tests::{plan, slow};
use crate::capture::*;
use crate::media::tests::{clear, dir};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

fn screen(size: [u32; 2]) -> Screen {
    Screen { size, ..Default::default() }
}

/// a picture of one grey
fn grey(c: &Cast, size: [usize; 2], v: u8) {
    c.picture(size, |p| p.fill(v));
}

#[test]
fn a_window_that_changes_its_size_stays_in_the_picture() {
    assert_eq!(place([100, 50], [100, 50]), (1.0, [0, 0]));
    assert_eq!(place([200, 50], [100, 50]), (0.5, [0, 12]));
    assert_eq!(place([50, 20], [100, 50]), (1.0, [25, 15]), "a smaller one is not blown up");
    let at = |p: &[u8], w: usize, x: usize, y: usize| p[(y * w + x) * 4];
    let small = fit(&[200; 50 * 20 * 4], [50, 20], [100, 50]);
    assert_eq!([(24, 25), (25, 15), (74, 34), (75, 34), (25, 14)].map(|(x, y)| at(&small, 100, x, y)), [0, 200, 200, 0, 0]);
    // stripes of one pixel become their mean
    let lines: Vec<u8> = (0..200 * 100).flat_map(|i| [if i % 2 == 0 { 0 } else { 100 }; 4]).collect();
    let half = fit(&lines, [200, 100], [100, 50]);
    assert!(half.chunks_exact(4).all(|p| p[..3] == [50; 3]));
    // nothing breaks on strange sizes
    for (from, to) in [([1, 1], [320, 180]), ([7, 3000], [320, 180]), ([3000, 1], [64, 64]), ([321, 181], [320, 180])] {
        assert_eq!(fit(&vec![9; from[0] * from[1] * 4], from, to).len(), to[0] * to[1] * 4);
    }
}

/// What `feed` has written: one entry for each picture
struct Sink(Arc<Mutex<Vec<Vec<u8>>>>);
impl Write for Sink {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().push(b.to_vec());
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn every_picture_has_the_size_of_the_first_and_the_last_one_arrives() {
    let (c, out) = (Arc::<Cast>::default(), Arc::default());
    grey(&c, [64, 48], 10);
    assert_eq!(c.first(Duration::from_secs(1), &|| true), Ok([64, 48]));
    let s = screen([64, 48]).part([0.0, 0.0, 1.0, 1.0]);
    let (from, mut to) = (c.clone(), Sink(Arc::clone(&out)));
    let job = std::thread::spawn(move || from.feed(&mut to, &s, true, 60));
    let count = |out: &Mutex<Vec<Vec<u8>>>| out.lock().unwrap().len();
    let wait = |n: usize| {
        let begin = Instant::now();
        while count(&out) < n && begin.elapsed().as_secs() < 20 {
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    wait(3); // it stands still, and goes on all the same
    grey(&c, [128, 96], 80);
    wait(4);
    c.mouse(Some([64, 48]), Some(Arrow { size: [2, 2], hot: [0, 0], pixels: vec![255; 16] }));
    wait(5);
    grey(&c, [32, 24], 90);
    c.end();
    job.join().unwrap();
    let all = out.lock().unwrap();
    assert!(all.len() >= 5 && all.iter().all(|p| p.len() == 64 * 48 * 4));
    let at = |p: &[u8], x: usize, y: usize| p[(y * 64 + x) * 4];
    assert_eq!(at(&all[0], 0, 0), 10);
    assert!(all.iter().any(|p| at(p, 0, 0) == 80 && at(p, 32, 24) == 255), "the mouse goes along with a larger window");
    let last = all.last().unwrap();
    assert_eq!((at(last, 32, 20), at(last, 2, 2)), (90, 0), "the last one is there, with black around it");
}

#[test]
fn the_mouse_is_painted_where_it_points() {
    let mut p = vec![100; 8 * 8 * 4];
    // half of the picture shines through
    let a = Arrow { size: [2, 1], hot: [1, 0], pixels: vec![50, 60, 70, 128, 0, 0, 0, 0] };
    paint(&a, [3, 4], 1.0, &mut p, [8, 8]);
    let at = |p: &[u8], x: usize, y: usize| p[(y * 8 + x) * 4..][..3].to_vec();
    assert_eq!((at(&p, 2, 4), at(&p, 3, 4)), (vec![99, 109, 119], vec![100; 3]));
    // over the edge, and without a look
    paint(&a, [0, 7], 1.0, &mut p, [8, 8]);
    paint(&a, [-50, 900], 2.0, &mut p, [8, 8]);
    paint(&Arrow::default(), [1, 1], 1.0, &mut p, [8, 8]);
    let c = Cast::default();
    grey(&c, [200, 100], 0);
    let half = screen([200, 100]).part([0.5, 0.0, 1.0, 1.0]);
    assert_eq!(c.spot(&half), None);
    c.mouse(Some([150, 25]), None);
    assert_eq!((c.spot(&half), c.spot(&screen([200, 100]))), (Some([0.5, 0.25]), Some([0.75, 0.25])));
}

/// A recording of a cast like those of the system, `during` runs while it goes on. Gives what was made and how long that took.
fn recorded(name: &str, during: impl FnOnce(&Cast) + Send) -> (Result<Option<Taken>, String>, Duration) {
    let d = dir(name);
    let c = Arc::<Cast>::default();
    grey(&c, [320, 240], 60);
    let s = Screen { cast: Some(c.clone()), ..screen([320, 240]) };
    let (state, stop, begin) = (Mutex::<State>::default(), AtomicBool::new(false), Instant::now());
    let t = std::thread::scope(|scope| {
        scope.spawn(|| {
            while state.lock().unwrap().since.is_none() && begin.elapsed().as_secs() < 30 {
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(Duration::from_secs(1));
            during(&c);
            std::thread::sleep(Duration::from_secs(1));
            stop.store(true, Relaxed);
        });
        let shoots = vec![(Role::Screen, slow(Lens::Screen(s)))];
        record(plan(d.clone(), None), shoots, &Player::new(Bank::default()), &state, &stop, &|| ())
    });
    clear(&d);
    (t, begin.elapsed())
}

#[test]
fn a_still_screen_is_recorded_to_its_end() {
    let (t, _) = recorded("caststill", |_| ());
    let t = t.unwrap().unwrap();
    let m = &t.parts[0].media;
    println!("{} s of {}", m.dur, t.secs);
    assert_eq!(([m.w, m.h], m.fps, &t.trouble), ([320, 240], 30.0, &vec![]));
    assert!(t.secs > 1.6 && m.dur + 0.1 >= t.parts[0].src + t.secs, "{} {t:?}", m.dur);
}

#[test]
fn a_window_that_is_closed_ends_it_and_nothing_is_lost() {
    let (t, _) = recorded("castclosed", |c| {
        c.close("it was closed".into());
        c.close("and something else".into());
    });
    let t = t.unwrap().unwrap();
    println!("{} s of {}", t.parts[0].media.dur, t.secs);
    assert_eq!((t.note.as_deref(), t.trouble.len()), (Some("it was closed"), 0));
    assert!((0.6..1.7).contains(&t.secs) && t.parts[0].media.dur + 0.1 >= t.parts[0].src + t.secs);
}

#[test]
fn nobody_waits_for_ever_for_the_first_picture() {
    let c = Cast::default();
    let begin = Instant::now();
    assert!(c.first(Duration::from_millis(100), &|| true).unwrap_err().ends_with("no picture arrived"));
    c.first(Duration::from_secs(60), &|| false).unwrap_err();
    c.close("it was closed".into());
    assert_eq!(c.first(Duration::from_secs(60), &|| true).unwrap_err(), "The screen could not be recorded: it was closed");
    assert!(begin.elapsed().as_secs() < 10);
}

#[cfg(target_os = "linux")]
mod wayland {
    use super::super::bus::*;
    use super::super::pipewire::{convert, cursor, read, upright, wanted};
    use super::super::portal::{Door, knock};
    use std::io::{Read, Write};
    use std::os::fd::AsRawFd;
    use std::os::unix::net::UnixStream;

    #[test]
    fn what_pipewire_is_asked_for_and_says() {
        let w = wanted(60);
        assert_eq!((w.len() % 2, w[0] as usize + 8), (0, w.len() * 4), "eight bytes each, and as long as it says");
        assert_eq!(read(&w), Some((8, [1920, 1080])), "the first of each choice");
        // as PipeWire gives it back: one of each
        let agreed = [64 + 8, 15, 0x40003, 4, 1, 0, 4, 3, 2, 0, 0x20001, 0, 4, 3, 12, 0, 0x20003, 0, 8, 10, 2560, 1440];
        assert_eq!(read(&agreed), Some((12, [2560, 1440])));
        for n in 0..agreed.len() {
            read(&agreed[..n]);
        }
    }

    #[test]
    fn pixels_of_every_kind_become_ours() {
        let mut out = [0; 8];
        // two pixels in a line of 12 bytes, twice
        let line: Vec<u8> = (1..=24).collect();
        assert!(convert(&line, 12, 8, [1, 2], &mut out));
        assert_eq!(out, [1, 2, 3, 4, 13, 14, 15, 16]);
        assert!(convert(&line, 12, 7, [1, 2], &mut out));
        assert_eq!(out, [3, 2, 1, 4, 15, 14, 13, 16]);
        assert!(convert(&line, 12, 15, [2, 1], &mut out));
        assert_eq!((out[..3].to_vec(), out[4..7].to_vec()), (vec![3, 2, 1], vec![6, 5, 4]));
        assert!(
            !convert(&line, 12, 8, [1, 3], &mut out)
                && !convert(&line, 3, 8, [1, 1], &mut out)
                && !convert(&line, 12, 99, [1, 1], &mut out)
        );
    }

    #[test]
    fn a_turned_screen_is_seen_upright() {
        // 1 2 3
        // 4 5 6, and what goes to a screen that is turned or mirrored like that
        let px = |v: &[u8]| v.iter().flat_map(|v| [*v; 4]).collect::<Vec<u8>>();
        let sent: [(u32, [usize; 2], [u8; 6]); 8] = [
            (0, [3, 2], [1, 2, 3, 4, 5, 6]),
            (1, [2, 3], [3, 6, 2, 5, 1, 4]),
            (2, [3, 2], [6, 5, 4, 3, 2, 1]),
            (3, [2, 3], [4, 1, 5, 2, 6, 3]),
            (4, [3, 2], [3, 2, 1, 6, 5, 4]),
            (5, [2, 3], [1, 4, 2, 5, 3, 6]),
            (6, [3, 2], [4, 5, 6, 1, 2, 3]),
            (7, [2, 3], [6, 3, 5, 2, 4, 1]),
        ];
        for (how, size, lying) in sent {
            let mut out = vec![0; 24];
            upright(&px(&lying), size, how, &mut out);
            assert_eq!(out, px(&[1, 2, 3, 4, 5, 6]), "{how}");
        }
    }

    #[test]
    fn the_mouse_that_comes_beside_the_picture() {
        let words = |w: &[i32]| w.iter().flat_map(|v| v.to_ne_bytes()).collect::<Vec<u8>>();
        assert_eq!(cursor(&words(&[0; 7])), Some((None, None)));
        assert_eq!(cursor(&words(&[1, 0, 30, 40, 0, 0, 0])), Some((Some([30, 40]), None)), "it looks as before");
        let mut m = words(&[1, 0, 30, 40, 1, 2, 28, 11, 1, 1, 4, 20]);
        m.extend([10, 20, 30, 255]);
        let (at, look) = cursor(&m).unwrap();
        let look = look.unwrap();
        assert_eq!((at, look.size, look.hot, look.pixels), (Some([30, 40]), [1, 1], [1, 2], vec![30, 20, 10, 255]));
        for n in 0..m.len() {
            cursor(&m[..n]);
        }
    }

    #[test]
    fn words_on_the_bus() {
        let options = vec![("types", Is::Number(3)), ("handle_token", Is::Text("пять"))];
        let (kinds, body) = written(&[Arg::Path("/s"), Arg::Text("t"), Arg::Options(options)]);
        let whole = packed(1, 7, &[(1, "/a"), (3, "Go"), (6, "x.y")], &[], &kinds, &body);
        let (m, n) = unpacked(&whole).unwrap().unwrap();
        assert_eq!((n, m.kind, m.serial, m.path.as_str(), m.member.as_str()), (whole.len(), 1, 7, "/a", "Go"));
        assert_eq!((m.body[0].text(), m.body[1].text()), (Some("/s"), Some("t")));
        assert_eq!(
            (m.body[2].get("types").and_then(Value::number), m.body[2].get("handle_token").and_then(Value::text)),
            (Some(3), Some("пять"))
        );
        for n in 0..whole.len() {
            assert!(unpacked(&whole[..n]).unwrap().is_none(), "{n}");
        }
        // whatever else arrives must not end rustcut
        for i in 16..whole.len() {
            let mut bad = whole.clone();
            bad[i] ^= 0xff;
            let _ = unpacked(&bad);
        }
    }

    #[derive(Clone, Copy, PartialEq)]
    enum End {
        Says(u32),
        Silent,
        /// the portal ends while its question is open
        Dies,
    }

    /// Plays the desktop: answers the calls of `knock` at the other end of a wire. `end` is how the question ends. There is no portal at all without `portal`.
    fn desktop(portal: bool, end: End, word: &'static str) -> (UnixStream, std::thread::JoinHandle<Vec<Message>>) {
        let (ours, mut his) = UnixStream::pair().unwrap();
        let job = std::thread::spawn(move || {
            let (mut read, mut calls) = (vec![], vec![]);
            let mut buf = [0; 4096];
            let more = |read: &mut Vec<u8>, his: &mut UnixStream, buf: &mut [u8]| match his.read(buf) {
                Ok(n) if n > 0 => {
                    read.extend(&buf[..n]);
                    true
                }
                _ => false,
            };
            for answer in ["OK 1234\r\n", "AGREE_UNIX_FD\r\n"] {
                while !read.ends_with(b"\r\n") {
                    assert!(more(&mut read, &mut his, &mut buf));
                }
                read.clear();
                his.write_all(answer.as_bytes()).unwrap();
            }
            while !read.starts_with(b"BEGIN\r\n") || read.len() < 7 {
                assert!(more(&mut read, &mut his, &mut buf));
            }
            read.drain(..7);
            let mut serial = 100;
            loop {
                while let Some((m, n)) = unpacked(&read).unwrap() {
                    read.drain(..n);
                    serial += 2;
                    let (place, mut out, mut file) = (format!("/request/{}", m.member), vec![], None);
                    let kinds = match m.member.as_str() {
                        "AddMatch" => "",
                        "Hello" => {
                            text(&mut out, ":1.7");
                            "s"
                        }
                        "Get" => {
                            kind(&mut out, "u");
                            number(&mut out, 7);
                            "v"
                        }
                        "OpenPipeWireRemote" => {
                            file = Some(std::fs::File::open("/dev/null").unwrap());
                            number(&mut out, 0);
                            "h"
                        }
                        _ => {
                            text(&mut out, &place);
                            "o"
                        }
                    };
                    let none = [(4, "org.freedesktop.DBus.Error.UnknownMethod")];
                    let missing = !portal && !["Hello", "AddMatch"].contains(&m.member.as_str());
                    let (k, fields) = if missing { (3, &none[..]) } else { (2, &[][..]) };
                    let (kinds, out) = if missing { ("", vec![]) } else { (kinds, out) };
                    let counts = [(5, m.serial), (9, 1)];
                    let answer_now = packed(k, serial, fields, &counts[..1 + file.is_some() as usize], kinds, &out);
                    // another signal arrives with the same read as the file, which is not for it
                    let other =
                        if file.is_some() { packed(4, serial + 1, &[(1, "/other"), (3, "Response")], &[], "", &[]) } else { vec![] };
                    send(&his, &[other, answer_now].concat(), file.as_ref());
                    if end == End::Dies && m.member == "Start" {
                        let mut out = vec![];
                        ["org.freedesktop.portal.Desktop", ":1.5", ""].iter().for_each(|t| text(&mut out, t));
                        send(&his, &packed(4, serial + 1, &[(1, HOME), (3, "NameOwnerChanged")], &[], "sss", &out), None);
                    }
                    let code = match m.member.as_str() {
                        "CreateSession" | "SelectSources" => Some(0),
                        "Start" => match end {
                            End::Says(n) => Some(n),
                            _ => None,
                        },
                        _ => None,
                    };
                    if let Some(code) = code {
                        let mut out = vec![];
                        number(&mut out, code);
                        list(&mut out, |out| answer(out, &m.member, word));
                        send(&his, &packed(4, serial + 1, &[(1, &place), (3, "Response")], &[], "ua{sv}", &out), None);
                    }
                    calls.push(m);
                }
                if !more(&mut read, &mut his, &mut buf) {
                    return calls;
                }
            }
        });
        (ours, job)
    }

    /// what the portal says at the end of a question
    fn answer(out: &mut Vec<u8>, member: &str, word: &str) {
        if member == "CreateSession" {
            text(out, "session_handle");
            kind(out, "s");
            text(out, "/session");
        }
        if member == "Start" {
            text(out, "streams");
            kind(out, "a(ua{sv})");
            list(out, |out| {
                number(out, 42);
                list(out, |out| {
                    text(out, "position");
                    kind(out, "(ii)");
                    pad(out, 8);
                    number(out, 0);
                    number(out, 0);
                    pad(out, 8);
                    text(out, "source_type");
                    kind(out, "u");
                    number(out, 2);
                });
            });
            if !word.is_empty() {
                pad(out, 8);
                text(out, "restore_token");
                kind(out, "s");
                text(out, word);
            }
        }
    }

    fn send(to: &UnixStream, bytes: &[u8], file: Option<&std::fs::File>) {
        let Some(file) = file else { return (&*to).write_all(bytes).unwrap() };
        let mut part = libc::iovec { iov_base: bytes.as_ptr() as *mut _, iov_len: bytes.len() };
        let mut extra = [0u64; 4];
        // SAFETY: everything in the head lives longer than the call, and there is room for one file
        unsafe {
            let mut head: libc::msghdr = std::mem::zeroed();
            (head.msg_iov, head.msg_iovlen) = (&mut part, 1);
            (head.msg_control, head.msg_controllen) = (extra.as_mut_ptr().cast(), libc::CMSG_SPACE(4) as _);
            let c = libc::CMSG_FIRSTHDR(&head);
            ((*c).cmsg_level, (*c).cmsg_type, (*c).cmsg_len) = (libc::SOL_SOCKET, libc::SCM_RIGHTS, libc::CMSG_LEN(4) as _);
            libc::CMSG_DATA(c).cast::<i32>().write_unaligned(file.as_raw_fd());
            assert_eq!(libc::sendmsg(to.as_raw_fd(), &head, 0), bytes.len() as isize);
        }
    }

    fn asked(portal: bool, end: End, word: &'static str, last: &str, go: &dyn Fn() -> bool) -> (Result<Door, String>, Vec<Message>) {
        let (wire, job) = desktop(portal, end, word);
        let mut bus = Bus::greet(wire).unwrap();
        let door = knock(&mut bus, last, true, true, go);
        drop(bus);
        (door, job.join().unwrap())
    }

    const WORD: &str = "7b32962b-6c13-4424-8098-1045f9a31c68";

    #[test]
    fn the_desktop_is_asked_and_remembers() {
        let (door, calls) = asked(true, End::Says(0), WORD, "", &|| true);
        let door = door.unwrap();
        assert_eq!((door.node, door.window, door.word.as_str()), (42, true, WORD));
        assert_eq!(door.pipewire.as_raw_fd().signum(), 1);
        let of = |calls: &[Message], name: &str, key: &str| {
            let m = calls.iter().find(|c| c.member == name).unwrap();
            m.body.last().unwrap().get(key).cloned()
        };
        // screens and windows, the mouse beside the picture, and to be remembered
        let n = |k: &str| of(&calls, "SelectSources", k).and_then(|v| v.number());
        assert_eq!((n("types"), n("cursor_mode"), n("persist_mode")), (Some(3), Some(4), Some(2)));
        assert_eq!(of(&calls, "SelectSources", "restore_token"), None);
        let (_, calls) = asked(true, End::Says(0), "", WORD, &|| true);
        assert_eq!(of(&calls, "SelectSources", "restore_token").and_then(|v| v.text().map(String::from)).as_deref(), Some(WORD));
        // the name of a screen from a time without Wayland would make the portal refuse everything
        let (door, calls) = asked(true, End::Says(0), "", "eDP-1", &|| true);
        assert_eq!((door.unwrap().word.as_str(), of(&calls, "SelectSources", "restore_token")), ("", None));
    }

    #[test]
    fn whoever_says_no_hears_why_nothing_happened() {
        assert_eq!(asked(true, End::Says(1), "", "", &|| true).0.unwrap_err(), "Nothing was chosen.");
        assert_eq!(asked(true, End::Says(2), "", "", &|| true).0.unwrap_err(), "Your desktop did not allow the recording of the screen.");
        assert!(asked(false, End::Silent, "", "", &|| true).0.unwrap_err().contains("Install xdg-desktop-portal"));
        let begin = std::time::Instant::now();
        assert!(asked(true, End::Dies, "", "", &|| begin.elapsed().as_secs() < 20).0.unwrap_err().contains("did not answer"));
        assert!(begin.elapsed().as_secs() < 10);
        // he lets the question stand and presses stop in rustcut
        let begin = std::time::Instant::now();
        asked(true, End::Silent, "", "", &|| begin.elapsed().as_millis() < 500).0.unwrap_err();
        assert!(begin.elapsed().as_secs() < 10);
    }
}
