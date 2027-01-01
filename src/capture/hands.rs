//! Notes what the mouse and the keyboard do while the screen is recorded, by looking 200 times a second. Nothing hooks into other
//! programs, and nothing looks unless somebody switched it on. Of the keys only those are noted that may be shown: letters of a
//! text never, unless "All keys" is chosen, so that no password gets into a video or a file.
use crate::audio::wall;
use crate::capture::{Combo, Screen};
use crate::model::{Hands, Press, Tap};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::thread::JoinHandle;
use std::time::Duration;

/// what somebody wants to have noted
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Watch {
    pub mouse: bool,
    pub keys: bool,
    /// what is typed too
    pub all: bool,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) struct Mods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub system: bool,
    /// the right Alt, which types signs on most keyboards
    pub graph: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Name {
    Special(&'static str),
    /// what stands on the key
    Sign(char),
    /// a digit at the right of the keyboard, with Alt they type signs by their numbers
    Pad(char),
}

/// a key that went down
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Key {
    pub name: Name,
    /// what it types now, with the other keys that are held
    pub types: Option<char>,
}

/// how everything is at one moment
#[derive(Clone, Copy)]
pub(super) struct Look {
    /// where the mouse is in the picture, 0 to 1
    pub spot: [f32; 2],
    pub button: bool,
    pub down: [bool; 256],
    pub mods: Mods,
}

/// What may be noted of a key, and whether it is part of a text. None: it is, and nobody asked for texts.
// stays English
pub(super) fn told(key: Key, m: Mods, all: bool) -> Option<(String, bool)> {
    // Windows holds Ctrl down by itself with the right Alt
    let ctrl = m.ctrl && !m.graph;
    let with = |alt: bool, shift: bool, name: &str| {
        let system = if cfg!(windows) { "Win" } else { "Super" };
        let held = [(ctrl, "Ctrl"), (alt, "Alt"), (m.system, system), (shift, "Shift")];
        held.iter().filter(|h| h.0).map(|h| h.1).chain([name]).collect::<Vec<_>>().join("+")
    };
    let sign = match key.name {
        Name::Special(name) => return Some((with(m.alt || m.graph, m.shift, name), false)),
        Name::Sign(c) | Name::Pad(c) => c,
    };
    let by_number = matches!(key.name, Name::Pad(_)) && m.alt && !ctrl;
    let text = m.graph || by_number || ctrl && m.alt && key.types.is_some() || !(ctrl || m.alt || m.system);
    if !text {
        let name = if sign == ' ' { "Space".into() } else { sign.to_uppercase().to_string() };
        return Some((with(m.alt, m.shift, &name), false));
    }
    key.types.filter(|_| all).map(|c| (c.into(), true))
}

/// Puts looks together to notes.
pub(super) struct Notes {
    watch: Watch,
    hands: Hands,
    was: Option<Look>,
    /// when it was, with the one before
    at: f64,
    /// keys that are held and where they are in the notes
    held: Vec<(u8, usize)>,
}

fn secs(t: f64) -> f32 {
    ((t * 1000.0).round() / 1000.0) as f32
}

impl Notes {
    pub fn new(watch: Watch) -> Notes {
        Notes { watch, hands: Hands::default(), was: None, at: 0.0, held: vec![] }
    }

    /// `t` is the second of the file. What is held at the first look was pressed before, and is not noted.
    pub fn look(&mut self, t: f64, now: Look, name: &dyn Fn(u8) -> Option<Key>) {
        let spot = now.spot.map(|v| (v.clamp(-9.0, 9.0) * 10000.0).round() / 10000.0);
        let place = |t: f64, s: [f32; 2]| [secs(t), s[0], s[1]];
        let h = &mut self.hands;
        let Some(was) = self.was.replace(Look { spot, ..now }) else {
            if self.watch.mouse {
                h.mouse.push(place(t, spot));
            }
            self.at = t;
            return;
        };
        let now = self.was.as_ref().unwrap();
        if self.watch.mouse {
            if was.spot != spot {
                // it stood still until just now
                if h.mouse.last().is_some_and(|m| m[0] < secs(self.at)) {
                    h.mouse.push(place(self.at, was.spot));
                }
                h.mouse.push(place(t, spot));
            }
            match (was.button, now.button) {
                (false, true) => h.clicks.push(Tap { at: secs(t), len: 0.0, spot }),
                (true, _) => h.clicks.last_mut().into_iter().for_each(|c| c.len = secs(t - c.at as f64)),
                _ => {}
            }
        }
        if self.watch.keys {
            self.held.retain(|&(code, n)| {
                h.keys[n].len = secs(t - h.keys[n].at as f64);
                now.down[code as usize]
            });
            for code in (0..=255u8).filter(|c| now.down[*c as usize] && !was.down[*c as usize]) {
                if let Some((key, typed)) = name(code).and_then(|k| told(k, now.mods, self.watch.all)) {
                    self.held.push((code, h.keys.len()));
                    h.keys.push(Press { at: secs(t), len: 0.0, key, typed });
                }
            }
        }
        self.at = t;
    }

    /// The notes of a recording that ended at second `to`. What ended it is no part of it: a click on "Stop" when `clicked`, or the
    /// key for that.
    pub fn done(mut self, to: f64, clicked: bool, key: Option<Combo>) -> Hands {
        let h = &mut self.hands;
        if let Some(was) = self.was.filter(|_| self.watch.mouse) {
            h.mouse.push([secs(self.at), was.spot[0], was.spot[1]]);
        }
        let late = |at: f32| at as f64 > to - 1.0;
        if clicked && h.clicks.last().is_some_and(|c| late(c.at)) {
            h.clicks.pop();
        }
        if let Some(name) = key.map(|k| k.name()) {
            h.keys.retain(|k| !(late(k.at) && k.key == name));
        }
        h.thin();
        self.hands
    }
}

/// Looks until it is told to end.
pub(super) struct Watcher {
    end: Arc<AtomicBool>,
    job: JoinHandle<Result<Notes, String>>,
}

impl Watcher {
    /// `zero` is the second on the clock of the system that is the first of the file.
    pub fn start(watch: Watch, screen: Screen, zero: f64) -> Watcher {
        let end = Arc::new(AtomicBool::new(false));
        let over = end.clone();
        let job = std::thread::spawn(move || {
            let mut notes = Notes::new(watch);
            let mut eyes = None;
            let told = screen.cast.clone().filter(|_| crate::capture::asks());
            if told.is_none() {
                eyes = Some(Eyes::open(screen.clone(), watch.keys)?);
            }
            while !over.load(Relaxed) {
                let look = match (&told, &mut eyes) {
                    // all there is: the place of the mouse, which comes beside the pictures
                    (Some(cast), _) => {
                        cast.spot(&screen).map(|spot| Look { spot, button: false, down: [false; 256], mods: Mods::default() })
                    }
                    (_, eyes) => eyes.as_mut().and_then(|e| e.look()),
                };
                let t = wall() - zero;
                if let Some(look) = look {
                    notes.look(t, look, &|code| eyes.as_ref().and_then(|e| e.key(code)));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok(notes)
        });
        Watcher { end, job }
    }

    pub fn done(self, to: f64, clicked: bool, key: Option<Combo>) -> Result<Hands, String> {
        self.end.store(true, Relaxed);
        let notes = self.job.join().map_err(|_| String::new()).and_then(|r| r);
        notes.map(|n| n.done(to, clicked, key)).map_err(|e| tf!("The mouse and keys couldn't be recorded. {e}"))
    }
}

use system::Eyes;

#[cfg(windows)]
mod system {
    use super::*;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetCursorPos(at: *mut [i32; 2]) -> i32;
        fn GetAsyncKeyState(key: i32) -> i16;
        fn GetKeyState(key: i32) -> i16;
        fn GetForegroundWindow() -> isize;
        fn GetWindowThreadProcessId(window: isize, process: *mut u32) -> u32;
        fn GetKeyboardLayout(thread: u32) -> isize;
        fn MapVirtualKeyExW(code: u32, how: u32, layout: isize) -> u32;
        fn ToUnicodeEx(key: u32, scan: u32, state: *const [u8; 256], out: *mut u16, most: i32, how: u32, layout: isize) -> i32;
    }
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmGetWindowAttribute(window: isize, what: u32, value: *mut u32, size: u32) -> i32;
    }

    const SHIFT: usize = 0x10;
    const CTRL: usize = 0x11;
    const ALT: usize = 0x12;
    const CAPS: i32 = 0x14;
    const RIGHT_ALT: usize = 0xA5;

    pub struct Eyes {
        screen: Screen,
        keys: bool,
        down: [bool; 256],
    }

    impl Eyes {
        pub fn open(screen: Screen, keys: bool) -> Result<Eyes, String> {
            let mut eyes = Eyes { screen, keys, down: [false; 256] };
            // what was pressed before is told once more otherwise
            eyes.look();
            Ok(eyes)
        }

        /// where the window is without its shadow, as it is recorded. One that got another size is made to fit
        fn part(&self) -> Option<([f32; 2], [f32; 2])> {
            let s = &self.screen;
            if !s.window {
                let at = [0, 1].map(|i| (s.at[i] + s.crop[i] as i32) as f32);
                return Some((at, s.seen().map(|v| v as f32)));
            }
            const WITHOUT_SHADOW: u32 = 9;
            let mut r = [0i32; 4];
            // SAFETY: a RECT is four i32, and it lives longer than the call
            let gone = unsafe { DwmGetWindowAttribute(s.handle as isize, WITHOUT_SHADOW, (&raw mut r).cast(), 16) } != 0;
            let size = [r[2] - r[0], r[3] - r[1]].map(|v| v as f32);
            if gone || size[0] < 1.0 || size[1] < 1.0 {
                return None;
            }
            let k = (0..2).map(|i| size[i] / s.size[i].max(1) as f32).fold(0.0, f32::max);
            let whole = s.size.map(|v| v as f32 * k);
            Some(([0, 1].map(|i| r[i] as f32 - (whole[i] - size[i]) / 2.0), whole))
        }

        pub fn look(&mut self) -> Option<Look> {
            let mut at = [0i32; 2];
            // SAFETY: a POINT is two i32
            let known = unsafe { GetCursorPos(&mut at) } != 0;
            // SAFETY: it takes only a number
            let state = |key: i32| unsafe { GetAsyncKeyState(key) };
            // the lowest bit: pressed and let go again since the last look
            let button = state(1) != 0 || state(2) != 0;
            let mut mods = Mods::default();
            if self.keys {
                self.down = std::array::from_fn(|k| k >= 8 && state(k as i32) != 0);
                let held = |k: usize| self.down[k];
                let graph = held(RIGHT_ALT);
                mods = Mods { ctrl: held(CTRL), alt: held(ALT) && !graph, shift: held(SHIFT), system: held(0x5B) || held(0x5C), graph };
            }
            let (from, size) = self.part().filter(|_| known)?;
            Some(Look { spot: [0, 1].map(|i| (at[i] as f32 - from[i]) / size[i]), button, down: self.down, mods })
        }

        // stays English
        pub fn key(&self, code: u8) -> Option<Key> {
            let special = |name| Some(Key { name: Name::Special(name), types: None });
            match code {
                0x08 => return special("Backspace"),
                0x09 => return special("Tab"),
                0x0D => return special("Enter"),
                0x1B => return special("Esc"),
                0x21 => return special("Page Up"),
                0x22 => return special("Page Down"),
                0x23 => return special("End"),
                0x24 => return special("Home"),
                0x25 => return special("←"),
                0x26 => return special("↑"),
                0x27 => return special("→"),
                0x28 => return special("↓"),
                0x2C => return special("Print"),
                0x2D => return special("Insert"),
                0x2E => return special("Delete"),
                0x70..=0x7B => return special(F[code as usize - 0x70]),
                0x20 | 0x30..=0x39 | 0x41..=0x5A | 0x60..=0x6F | 0xBA..=0xC0 | 0xDB..=0xDF | 0xE2 => {}
                _ => return None,
            }
            let mut state = [0u8; 256];
            for (s, down) in state.iter_mut().zip(self.down) {
                *s = if down { 0x80 } else { 0 };
            }
            let mut out = [0u16; 8];
            // SAFETY: numbers only, but for a table of 256 bytes and room for 8 signs which both live longer than the calls.
            // With 4 it changes nothing of what the user types next
            let (n, plain) = unsafe {
                state[CAPS as usize] = (GetKeyState(CAPS) & 1) as u8;
                let layout = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut()));
                let n = ToUnicodeEx(code as u32, MapVirtualKeyExW(code as u32, 0, layout), &state, out.as_mut_ptr(), 8, 4, layout);
                (n, MapVirtualKeyExW(code as u32, 2, layout))
            };
            // below zero: an accent that waits for its letter
            let typed = char::decode_utf16(out[..n.unsigned_abs().min(8) as usize].iter().copied()).next();
            let types = typed.and_then(Result::ok).filter(|c| !c.is_control());
            let name = match code {
                0x60..=0x69 => Name::Pad((b'0' + code - 0x60) as char),
                0x20 | 0x30..=0x39 | 0x41..=0x5A => Name::Sign(code as char),
                _ => Name::Sign(char::from_u32(plain & 0xFFFF).filter(|c| !c.is_control())?),
            };
            Some(Key { name, types })
        }
    }

    const F: [&str; 12] = ["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12"];
}

#[cfg(all(unix, not(target_os = "macos")))]
mod system {
    use super::*;
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::ConnectionExt as _;
    use x11rb::rust_connection::RustConnection;
    use xkeysym::Keysym;

    pub struct Eyes {
        x: RustConnection,
        /// the window that is recorded, or all of the desktop
        of: u32,
        from: [f32; 2],
        size: [f32; 2],
        keys: bool,
        /// what each key gives: the first and the second layout, each without and with Shift
        signs: Vec<[u32; 4]>,
        now: Look,
        caps: bool,
        layout: usize,
    }

    impl Eyes {
        pub fn open(s: Screen, keys: bool) -> Result<Eyes, String> {
            let ask = || -> Result<Eyes, Box<dyn std::error::Error>> {
                let (x, n) = x11rb::connect(None)?;
                let mut signs = vec![[0; 4]; 256];
                if keys {
                    let (first, last) = (x.setup().min_keycode, x.setup().max_keycode);
                    let map = x.get_keyboard_mapping(first, last - first + 1)?.reply()?;
                    for (i, row) in map.keysyms.chunks(map.keysyms_per_keycode.max(1) as usize).enumerate() {
                        signs[(first as usize + i).min(255)] = std::array::from_fn(|k| row.get(k).copied().unwrap_or(0));
                    }
                }
                let of = if s.window { s.handle as u32 } else { x.setup().roots[n].root };
                let from = [0, 1].map(|i| if s.window { 0.0 } else { (s.at[i] + s.crop[i] as i32) as f32 });
                let now = Look { spot: [0.0; 2], button: false, down: [false; 256], mods: Mods::default() };
                Ok(Eyes { x, of, from, size: s.seen().map(|v| v.max(1) as f32), keys, signs, now, caps: false, layout: 0 })
            };
            ask().map_err(|e| e.to_string())
        }

        fn ask(&mut self) -> Option<()> {
            let p = self.x.query_pointer(self.of).ok()?;
            let down = if self.keys { Some(self.x.query_keymap().ok()?) } else { None };
            let p = p.reply().ok()?;
            let at = [p.win_x as f32, p.win_y as f32];
            self.now.spot = [0, 1].map(|i| (at[i] - self.from[i]) / self.size[i]);
            let mask = u16::from(p.mask);
            const BUTTONS: u16 = 0x0500;
            (self.now.button, self.caps, self.layout) = (mask & BUTTONS != 0, mask & 2 != 0, (mask >> 13 & 3).min(1) as usize);
            if let Some(d) = down {
                let d = d.reply().ok()?.keys;
                self.now.down = std::array::from_fn(|k| d[k / 8] >> (k % 8) & 1 != 0);
                let held = |all: &[u32]| (0..256).any(|k| self.now.down[k] && self.signs[k].iter().any(|s| all.contains(s)));
                self.now.mods = Mods {
                    shift: held(&[0xffe1, 0xffe2]),
                    ctrl: held(&[0xffe3, 0xffe4]),
                    alt: held(&[0xffe9, 0xffe7]),
                    system: held(&[0xffeb, 0xffec]),
                    graph: held(&[0xffea, 0xffe8, 0xfe03, 0xff7e]),
                };
            }
            Some(())
        }

        pub fn look(&mut self) -> Option<Look> {
            self.ask()?;
            Some(self.now)
        }

        pub fn key(&self, code: u8) -> Option<Key> {
            let row = self.signs[code as usize];
            if let Some(name) = row.iter().find_map(|s| special(*s)) {
                return Some(Key { name: Name::Special(name), types: None });
            }
            // without Num Lock they are arrows, and then X names those first
            let pad = row.iter().copied().find(|s| (0xffaa..=0xffb9).contains(s));
            let row = pad.map_or(row, |s| [s; 4]);
            let m = self.now.mods;
            let of = |s: u32| Keysym::from(s).key_char().filter(|c| !c.is_control());
            let at = |shift: bool| of(row[self.layout * 2 + shift as usize]).or(of(row[shift as usize]));
            let plain = at(false)?;
            let big = m.shift != (self.caps && plain.is_alphabetic());
            // a shortcut is called by the Latin letter of its key, whatever layout is on
            let name = row.iter().filter_map(|s| of(*s)).find(|c| c.is_ascii()).unwrap_or(plain);
            let types = at(big).filter(|_| !m.ctrl && !m.alt);
            Some(Key { name: if pad.is_some() { Name::Pad(name) } else { Name::Sign(name) }, types })
        }
    }

    // stays English
    fn special(sign: u32) -> Option<&'static str> {
        Some(match sign {
            0xff08 => "Backspace",
            0xff09 | 0xfe20 => "Tab",
            0xff0d | 0xff8d => "Enter",
            0xff1b => "Esc",
            0xff50 => "Home",
            0xff51 => "←",
            0xff52 => "↑",
            0xff53 => "→",
            0xff54 => "↓",
            0xff55 => "Page Up",
            0xff56 => "Page Down",
            0xff57 => "End",
            0xff61 => "Print",
            0xff63 => "Insert",
            0xffff => "Delete",
            0xffbe..=0xffc9 => F[(sign - 0xffbe) as usize],
            _ => return None,
        })
    }
    const F: [&str; 12] = ["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12"];
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;
    use crate::capture::cast::mac;
    use std::time::Instant;

    pub struct Eyes {
        screen: Screen,
        /// where that is, and when it was asked: a window can be moved, and asking 200 times a second is too much
        place: Option<[f64; 4]>,
        asked: Instant,
    }

    impl Eyes {
        pub fn open(screen: Screen, _: bool) -> Result<Eyes, String> {
            Ok(Eyes { place: mac::place(&screen), screen, asked: Instant::now() })
        }
        pub fn look(&mut self) -> Option<Look> {
            if self.asked.elapsed() > Duration::from_millis(50) {
                (self.place, self.asked) = (mac::place(&self.screen), Instant::now());
            }
            let ([left, top, w, h], (at, button), s) = (self.place?, mac::mouse()?, &self.screen);
            let part = [(at[0] - left) / w, (at[1] - top) / h];
            let spot = [0, 1].map(|i| (part[i] as f32 * s.size[i] as f32 - s.crop[i] as f32) / s.seen()[i].max(1) as f32);
            Some(Look { spot, button, down: [false; 256], mods: Mods::default() })
        }
        pub fn key(&self, _: u8) -> Option<Key> {
            None
        }
    }
}
