//! Ctrl+V: what was copied last goes to the playhead, here or in any other program. Text fields read the clipboard in `keys`.
use crate::lock::Mutex;
use crate::model::*;
use crate::ui::{Action, Drop, Editor, Msg};
use arboard::ImageData;
use std::cell::Cell;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

#[cfg(test)]
mod tests;

/// more is no title any more, and drawing it takes seconds
const LETTERS: usize = 5000;

pub enum Copied {
    Nothing,
    /// clips or keyframes of this window
    Own,
    /// those of another window of rustcut
    Theirs,
    Files(Vec<PathBuf>),
    /// the path of a file on this computer, which nobody has said yes to
    Far(String),
    Text(String),
    Picture(ImageData<'static>),
    /// a picture that can not be read
    Broken,
}

// stays English
const MARK: &str = "rustcut clips ";
/// What clips and keyframes leave in the clipboard, so that it is known when something else was copied after them.
pub fn mark() -> String {
    format!("{MARK}{}", std::process::id())
}

/// The text in the clipboard, for a text field.
pub fn text() -> Option<String> {
    let text = arboard::Clipboard::new().ok()?.get_text().ok()?.replace("\r\n", "\n");
    Some(text).filter(|t| !t.is_empty())
}

/// What was copied last. Not for the thread of the window: a program that hangs answers after seconds, and a picture can be large.
pub fn look() -> Copied {
    // Windows opens the clipboard for one thread only
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap();
    let Ok(mut board) = arboard::Clipboard::new() else { return Copied::Nothing };
    let files = board.get().file_list().unwrap_or_default();
    let text = board.get_text().unwrap_or_default();
    #[cfg(target_os = "linux")]
    let picture = || {
        let png = offered("image/png").ok_or(arboard::Error::ContentNotAvailable)?;
        let p = image::load_from_memory_with_format(&png, image::ImageFormat::Png).map_err(|_| arboard::Error::ConversionFailure)?;
        let p = p.into_rgba8();
        Ok(ImageData { width: p.width() as usize, height: p.height() as usize, bytes: p.into_raw().into() })
    };
    #[cfg(not(target_os = "linux"))]
    let picture = || board.get_image();
    choose(files, text, picture)
}

/// What the owner of the clipboard gives when asked for this kind. arboard can do the same, but it takes a large picture for lost when
/// one of its pieces needs more than 10 ms.
#[cfg(target_os = "linux")]
fn offered(kind: &str) -> Option<Vec<u8>> {
    use std::time::{Duration, Instant};
    use x11rb::connection::Connection;
    use x11rb::protocol::{Event, xproto::*};
    let (x, n) = x11rb::connect(None).ok()?;
    let me = x.generate_id().ok()?;
    let look = CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE);
    x.create_window(0, me, x.setup().roots[n].root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &look).ok()?;
    let atom = |name: &str| Some(x.intern_atom(false, name.as_bytes()).ok()?.reply().ok()?.atom);
    let (pieces, place) = (atom("INCR")?, atom("RUSTCUT")?);
    x.convert_selection(me, atom("CLIPBOARD")?, atom(kind)?, place, x11rb::CURRENT_TIME).ok()?;
    x.flush().ok()?;
    let next = || {
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            match x.poll_for_event().ok()? {
                None => std::thread::sleep(Duration::from_millis(1)),
                some => return some,
            }
        }
        None
    };
    // taking a piece away asks for the next one
    let take = || x.get_property(true, me, place, AtomEnum::ANY, 0, u32::MAX / 4).ok()?.reply().ok();
    loop {
        if let Event::SelectionNotify(e) = next()? {
            if e.property == x11rb::NONE {
                return None;
            }
            break;
        }
    }
    let first = take()?;
    if first.type_ != pieces {
        return Some(first.value);
    }
    let mut all = vec![];
    loop {
        let Event::PropertyNotify(e) = next()? else { continue };
        if e.atom == place && e.state == Property::NEW_VALUE {
            let piece = take()?;
            if piece.value.is_empty() && piece.type_ != x11rb::NONE {
                return Some(all);
            }
            all.extend(piece.value);
        }
    }
}

fn choose(mut files: Vec<PathBuf>, text: String, picture: impl FnOnce() -> Result<ImageData<'static>, arboard::Error>) -> Copied {
    if let Some(who) = text.strip_prefix(MARK).and_then(|id| id.parse::<u32>().ok()) {
        return if who == std::process::id() { Copied::Own } else { Copied::Theirs };
    }
    // the address of another computer is no path on Linux, and would be looked for beside the program
    files.retain(|f| f.is_absolute());
    if !files.is_empty() {
        return Copied::Files(files);
    }
    let one = text.trim();
    if let Some(path) = named(one) {
        if !away::free(&path) {
            return away::computer(&path).map_or(Copied::Text(text.clone()), Copied::Far);
        }
        if path.is_file() {
            return Copied::Files(vec![path]);
        }
    }
    // a browser puts the address of a picture beside it. Other text comes first: a table program adds a picture of its cells
    let address = !one.contains(char::is_whitespace) && (one.contains("://") || one.starts_with("data:"));
    if one.is_empty() || address {
        match picture() {
            Ok(mut p) => {
                // Windows leaves the transparency of a screenshot at nothing
                if p.bytes.chunks_exact(4).all(|c| c[3] == 0) {
                    p.bytes.to_mut().chunks_exact_mut(4).for_each(|c| c[3] = 255);
                }
                return Copied::Picture(p);
            }
            Err(arboard::Error::ContentNotAvailable) => {}
            Err(_) if one.is_empty() => return Copied::Broken,
            Err(_) => {}
        }
    }
    if one.is_empty() { Copied::Nothing } else { Copied::Text(text) }
}

/// The path that a text is, as the explorer copies it with quotes and others as an address. It need not exist.
fn named(text: &str) -> Option<PathBuf> {
    let text = ['"', '\''].iter().find_map(|q| text.strip_prefix(*q)?.strip_suffix(*q)).unwrap_or(text);
    if text.contains('\n') {
        return None;
    }
    let path = match text.get(..7).filter(|s| s.eq_ignore_ascii_case("file://")) {
        Some(_) => match decoded(&text[7..])?.split_once('/')? {
            ("" | "localhost", path) if cfg!(windows) => path.into(),
            ("" | "localhost", path) => format!("/{path}"),
            (host, path) => format!(r"\\{host}\{path}"),
        },
        None => text.into(),
    };
    // another computer, a folder of it and a file. Two strokes alone are more often a joke
    let far = path.split(['\\', '/']).filter(|s| !s.is_empty()).count() > 2;
    let whole = if path.starts_with(r"\\") { far } else { Path::new(&path).is_absolute() };
    whole.then(|| path.into())
}

/// "a%20b" to "a b"
fn decoded(text: &str) -> Option<String> {
    let (mut out, mut rest) = (vec![], text.as_bytes());
    while let [c, more @ ..] = rest {
        let sign = more.get(..2).and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        (rest, _) = match sign.filter(|_| *c == b'%') {
            Some(sign) => (&more[2..], out.push(sign)),
            None => (more, out.push(*c)),
        };
    }
    String::from_utf8(out).ok()
}

/// "2026-12-27 14.05.33", the time on the clock of the wall
pub(super) fn moment() -> String {
    #[cfg(windows)]
    let [year, month, day, hour, minute, second] = {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetLocalTime(time: *mut [u16; 8]);
        }
        let mut t = [0; 8];
        // SAFETY: a SYSTEMTIME is eight u16
        unsafe { GetLocalTime(&mut t) };
        [t[0], t[1], t[3], t[4], t[5], t[6]].map(i32::from)
    };
    #[cfg(unix)]
    let [year, month, day, hour, minute, second] = {
        // SAFETY: all zeros are a valid tm, and both pointers live as long as the calls
        let t = unsafe {
            let (now, mut t) = (libc::time(std::ptr::null_mut()), std::mem::zeroed());
            libc::localtime_r(&now, &mut t);
            t
        };
        [t.tm_year + 1900, t.tm_mon + 1, t.tm_mday, t.tm_hour, t.tm_min, t.tm_sec]
    };
    format!("{year}-{month:02}-{day:02} {hour:02}.{minute:02}.{second:02}")
}

fn encode(p: &ImageData, to: &mut impl Write) -> std::io::Result<()> {
    use image::{ExtendedColorType, ImageEncoder, ImageError, codecs::png::PngEncoder};
    let mut out = std::io::BufWriter::new(to);
    let done = PngEncoder::new(&mut out).write_image(&p.bytes, p.width as u32, p.height as u32, ExtendedColorType::Rgba8);
    done.map_err(|e| if let ImageError::IoError(e) = e { e } else { std::io::Error::other(e) })?;
    out.flush()
}

/// Write the picture into this folder, as a file that was not there before.
fn write(p: &ImageData, dir: &Path) -> Result<PathBuf, String> {
    let bad = |e: std::io::Error| tf!("Could not write to {}: {}", dir.display(), plain(&e));
    std::fs::create_dir_all(dir).map_err(bad)?;
    // stays English
    let name = format!("Pasted {}", moment());
    let mut n = 1;
    let (path, mut file) = loop {
        let path = dir.join(if n == 1 { format!("{name}.png") } else { format!("{name} {n}.png") });
        match std::fs::File::create_new(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            r => break (path, r.map_err(bad)?),
        }
    };
    if let Err(e) = encode(p, &mut file) {
        drop(file);
        let _ = std::fs::remove_file(&path);
        return Err(bad(e));
    }
    Ok(path)
}

/// Whether another program has copied something, as far as that is known. Asked anew each time a menu opens.
#[derive(Default)]
pub struct Elsewhere {
    /// the picture of the window in which somebody last wanted to know
    asked: Cell<Option<u64>>,
    is: Arc<AtomicBool>,
}

impl Editor {
    /// For menus. The answer can come a moment later, the window is drawn again then.
    pub(super) fn something_elsewhere(&self) -> bool {
        let now = self.ctx.cumulative_pass_nr();
        if self.elsewhere.asked.replace(Some(now)).is_none_or(|last| last + 1 < now) {
            let (is, look, ctx) = (self.elsewhere.is.clone(), self.look.clone(), self.ctx.clone());
            std::thread::spawn(move || {
                let there = is_there(&*look);
                if is.swap(there, Relaxed) != there {
                    ctx.request_repaint();
                }
            });
        }
        self.elsewhere.is.load(Relaxed)
    }

    /// Ctrl+V: what was copied last, at the playhead.
    pub(super) fn paste_latest(&mut self) {
        let (at, look) = (self.head(), self.look.clone());
        self.spawn_here(move || {
            let copied = look();
            Msg::Do(Box::new(move |ed| ed.put_copied(copied, at)))
        });
    }

    pub(super) fn put_copied(&mut self, copied: Copied, at: i64) {
        let here = Some(Drop { row: None, frame: at });
        match copied {
            Copied::Own | Copied::Nothing => {
                if self.clipboard.is_none() && self.keys.clipboard.is_empty() {
                    self.say("There's nothing to paste");
                } else if !self.keys_act(Action::Paste) {
                    self.paste(at);
                }
            }
            Copied::Theirs => self.say("Those clips were copied in another rustcut window, and they can't go from one to the other yet"),
            Copied::Files(files) => self.import(files, here),
            Copied::Far(name) => self
                .complain(tf!("This file is on the computer {name}. Drag it into the window once, then rustcut may open files from there")),
            Copied::Text(text) => {
                let text = text.replace("\r\n", "\n");
                let text: String = text.trim_end().chars().filter(|c| !c.is_control() || "\n\t".contains(*c)).collect();
                if text.chars().count() > LETTERS {
                    return self.complain(tf!("This text is too long for a clip, up to {} characters fit", LETTERS));
                }
                self.add_text(text, at);
            }
            Copied::Picture(p) => {
                self.importing += 1;
                let dir = self.beside("Pasted");
                self.spawn_here(move || {
                    let made = write(&p, &dir);
                    Msg::Do(Box::new(move |ed| {
                        ed.importing = ed.importing.saturating_sub(1);
                        match made {
                            Ok(path) => ed.import(vec![path], here),
                            Err(e) => ed.complain(e),
                        }
                    }))
                });
            }
            Copied::Broken => self.complain("The copied picture can't be read"),
        }
    }
}

/// Did anybody copy something? Windows and X11 say so without handing it out.
/// ponytail: on a Mac a picture is read whole for that, arboard has no other way
fn is_there(look: &dyn Fn() -> Copied) -> bool {
    #[cfg(all(windows, not(test)))]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn IsClipboardFormatAvailable(format: u32) -> i32;
        }
        let _ = look;
        // SAFETY: it only takes a number. These are CF_UNICODETEXT, CF_HDROP and CF_DIBV5
        [13, 15, 17].iter().any(|f| unsafe { IsClipboardFormatAvailable(*f) } != 0)
    }
    #[cfg(all(target_os = "linux", not(test)))]
    {
        let _ = look;
        offered("TARGETS").is_some()
    }
    #[cfg(any(test, not(any(windows, target_os = "linux"))))]
    !matches!(look(), Copied::Nothing)
}
