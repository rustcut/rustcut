//! Wayland shows its screen to nobody. The desktop portal asks the user which screen or window a program may see, and hands out a door
//! to PipeWire where the pictures arrive. A word that it gives back opens the same one again without a question.
//! https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.ScreenCast.html
use super::bus::{Arg, Bus, DBUS, HOME, Is, Message, SILENT, Value};
use super::{Cast, pipewire};
use crate::capture::Screen;
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::time::Duration;

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PLACE: &str = "/org/freedesktop/portal/desktop";
const CAST: &str = "org.freedesktop.portal.ScreenCast";
// stays English
const MODES: &str = "AvailableCursorModes";
// stays English
const SESSION: &str = "CreateSession";

const MONITOR: u32 = 1;
const WINDOW: u32 = 2;
/// how the mouse gets into the picture
const HIDDEN: u32 = 1;
const PAINTED: u32 = 2;
/// it comes beside the picture, with its place
const APART: u32 = 4;

/// Runs this program on Wayland? Then it only sees what the desktop hands out.
pub fn wayland() -> bool {
    let has = |k: &str| std::env::var(k).unwrap_or_default();
    has("XDG_SESSION_TYPE") == "wayland" || !has("WAYLAND_DISPLAY").is_empty()
}

fn nobody(e: String) -> String {
    if e == SILENT {
        return t!("Your desktop did not answer when rustcut asked for the screen. Log in again and try it once more.").into();
    }
    eprintln!("{e}");
    t!(
        "This desktop has nothing that lets programs record the screen. Install xdg-desktop-portal and the part of it for your desktop, like xdg-desktop-portal-gnome, xdg-desktop-portal-kde or xdg-desktop-portal-wlr, then log in again."
    )
    .into()
}

fn property(bus: &mut Bus, name: &str, go: &dyn Fn() -> bool) -> Result<u32, String> {
    // stays English
    let m = bus.call([PORTAL, PLACE, "org.freedesktop.DBus.Properties", "Get"], &[Arg::Text(CAST), Arg::Text(name)], go)?;
    Ok(m.body.first().and_then(Value::number).unwrap_or(0) as u32)
}

/// Is there everything it takes? Shows nothing on the screen. True when the desktop says where the mouse is.
pub fn there() -> Result<bool, String> {
    pipewire::there()?;
    let mut bus = Bus::open().map_err(nobody)?;
    Ok(property(&mut bus, MODES, &|| true).map_err(nobody)? & APART != 0)
}

/// What the desktop agreed to.
#[derive(Debug)]
pub struct Door {
    pub pipewire: OwnedFd,
    pub node: u32,
    pub window: bool,
    /// opens the same again, empty when the desktop does not remember it
    pub word: String,
    /// where it says that it is over
    session: String,
}

fn refused() -> String {
    t!("Your desktop did not allow the recording of the screen.").into()
}

fn failed(said: String) -> String {
    tf!("The screen could not be recorded: {said}")
}

/// Has the portal ended since somebody asked? Then nobody answers any more, even if another one has taken its place.
fn gone(bus: &mut Bus) -> Result<bool, String> {
    // stays English
    while let Some(m) = bus.signal(HOME, "NameOwnerChanged", Duration::ZERO).map_err(failed)? {
        // its name, who had it, and who has it now: nobody before means that it has only just started
        if m.body.first().and_then(Value::text) == Some(PORTAL) && m.body.get(1).and_then(Value::text).is_some_and(|w| !w.is_empty()) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// One question of the portal: the answer comes as a signal, when the user has made up his mind.
fn ask(bus: &mut Bus, member: &str, args: Vec<Arg>, more: Vec<(&str, Is)>, go: &dyn Fn() -> bool) -> Result<Value, String> {
    // stays English
    let handle = format!("rustcut_{}", member.to_lowercase());
    let options = more.into_iter().chain([("handle_token", Is::Text(&handle))]).collect();
    let args: Vec<Arg> = args.into_iter().chain([Arg::Options(options)]).collect();
    let begun = bus.call([PORTAL, PLACE, CAST, member], &args, go).map_err(failed)?;
    let place = begun.body.first().and_then(Value::text).unwrap_or_default().to_string();
    // stays English
    let answer = |bus: &mut Bus| bus.signal(&place, "Response", Duration::from_millis(100)).map_err(failed);
    while go() {
        let Some(Message { body, .. }) = answer(bus)? else {
            if gone(bus)? {
                return Err(nobody(SILENT.into()));
            }
            continue;
        };
        return match (body.first().and_then(Value::number), body.into_iter().nth(1)) {
            (Some(0), Some(v)) => Ok(v),
            (Some(1), _) => Err(t!("Nothing was chosen.").into()),
            _ => Err(refused()),
        };
    }
    // the desktop takes its question back when the connection closes
    Err(String::new())
}

/// Let the user choose, or open what he chose the last time when `word` still counts. Waits for him.
pub fn knock(bus: &mut Bus, word: &str, cursor: bool, watch: bool, go: &dyn Fn() -> bool) -> Result<Door, String> {
    let modes = property(bus, MODES, go).map_err(nobody)?;
    // stays English
    let kinds = property(bus, "AvailableSourceTypes", go).map_err(nobody)?;
    let wanted = [
        "type='signal',sender='org.freedesktop.portal.Desktop'",
        "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.freedesktop.portal.Desktop'",
    ];
    for what in wanted {
        // stays English
        bus.call([DBUS, HOME, DBUS, "AddMatch"], &[Arg::Text(what)], go).map_err(failed)?;
    }

    let made = ask(bus, SESSION, vec![], vec![("session_handle_token", Is::Text("rustcut"))], go)?;
    let session = made.get("session_handle").and_then(Value::text).unwrap_or_default().to_string();
    let mouse = [(APART, watch), (PAINTED, cursor), (HIDDEN, true)].into_iter().find(|(m, wanted)| *wanted && modes & m != 0);
    let mut wanted = vec![("types", Is::Number((kinds & (MONITOR | WINDOW)).max(MONITOR))), ("persist_mode", Is::Number(2))];
    wanted.extend(mouse.map(|(m, _)| ("cursor_mode", Is::Number(m))));
    // the portal refuses everything when it does not look like one of its own
    if word.len() == 36 && word.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        wanted.push(("restore_token", Is::Text(word)));
    }
    // stays English
    ask(bus, "SelectSources", vec![Arg::Path(&session)], wanted, go)?;
    // stays English
    let got = ask(bus, "Start", vec![Arg::Path(&session), Arg::Text("")], vec![], go)?;
    let first = got.get("streams").and_then(|s| s.list().first()).map(Value::list).unwrap_or_default();
    let [node, about, ..] = first else { return Err(refused()) };
    // stays English
    let door = bus.call([PORTAL, PLACE, CAST, "OpenPipeWireRemote"], &[Arg::Path(&session), Arg::Options(vec![])], go).map_err(failed)?;
    Ok(Door {
        pipewire: door.files.into_iter().next().ok_or_else(refused)?,
        node: node.number().unwrap_or(0) as u32,
        window: about.get("source_type").and_then(Value::number) == Some(WINDOW as i64),
        word: got.get("restore_token").and_then(Value::text).unwrap_or_default().into(),
        session,
    })
}

/// The screen or window the user chooses, with its pictures coming in. Waits for him, and for the first picture.
pub fn open(word: &str, fps: u32, cursor: bool, watch: bool, go: &dyn Fn() -> bool) -> Result<Screen, String> {
    pipewire::there()?;
    let mut bus = Bus::open().map_err(nobody)?;
    let door = knock(&mut bus, word, cursor, watch, go)?;
    let cast = Arc::<Cast>::default();
    let stream = pipewire::Stream::open(door.pipewire, door.node, fps, Arc::downgrade(&cast))?;
    let (weak, session) = (Arc::downgrade(&cast), door.session);
    // the connection has to stay, the desktop ends everything with it
    std::thread::spawn(move || {
        while weak.strong_count() > 0 {
            // stays English
            let closed = bus.signal(&session, "Closed", Duration::from_millis(100));
            match closed {
                Ok(None) => continue,
                _ => weak.upgrade().iter().for_each(|c| c.close(ended())),
            }
            break;
        }
        while weak.strong_count() > 0 {
            std::thread::sleep(Duration::from_millis(100));
        }
        drop(stream);
    });
    let size = cast.first(Duration::from_secs(8), go)?;
    Ok(Screen { name: door.word, window: door.window, size, cast: Some(cast), ..Default::default() })
}

pub(super) fn ended() -> String {
    t!("The window was closed or the sharing was stopped, so the recording ended there. Everything up to then is saved.").into()
}
