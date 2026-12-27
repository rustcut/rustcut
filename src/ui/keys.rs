use crate::ui::Action;
use crate::ui::widgets::{self, icons};
use eframe::egui::{Context, Event, Key, KeyboardShortcut, Modifiers, Plugin, RawInput, ViewportId};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};

/// The user is giving an action a new key, so keys do nothing else.
pub static RECORDING: AtomicBool = AtomicBool::new(false);

/// "Ctrl+Shift+Z" to a shortcut and back. Empty means unbound.
pub fn parse(s: &str) -> Option<KeyboardShortcut> {
    let mut m = Modifiers::NONE;
    let mut key = None;
    for part in s.split('+').map(str::trim) {
        match part {
            "Ctrl" => m = m | Modifiers::COMMAND,
            "Shift" => m = m | Modifiers::SHIFT,
            "Alt" => m = m | Modifiers::ALT,
            k => key = Some(Key::from_name(k)?),
        }
    }
    Some(KeyboardShortcut::new(m, key?))
}

pub fn held(m: Modifiers) -> String {
    let all = [(m.command || m.ctrl, "Ctrl+"), (m.shift, "Shift+"), (m.alt, "Alt+")];
    all.iter().filter(|a| a.0).map(|a| a.1).collect()
}

pub fn write(m: Modifiers, key: Key) -> String {
    held(m) + key.name()
}

/// what the key for commands is called here
pub const CTRL: &str = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
pub const ALT: &str = if cfg!(target_os = "macos") { "Option" } else { "Alt" };

/// "Ctrl+Comma" the way it stands on the keyboard: "Ctrl+,", on a Mac with the signs of its keys. Settings keep the first form everywhere.
pub fn pretty(s: &str) -> String {
    shown(s, cfg!(target_os = "macos"))
}

/// in words, for looking it up
pub fn typed_out(s: &str) -> String {
    s.replace("Ctrl", CTRL).replace("Alt", ALT) + " " + &pretty(s)
}

fn shown(s: &str, mac: bool) -> String {
    let Some(k) = parse(s) else { return String::new() };
    let sign = match k.logical_key {
        Key::Minus => "-",
        Key::Quote => "'",
        // the others stand on the keys like that
        Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight | Key::Space => crate::lang::text_in("key", k.logical_key.name()),
        key => key.symbol_or_name(),
    };
    if !mac {
        return held(k.modifiers) + sign;
    }
    // in the order of Apple's menus
    let m = k.modifiers;
    let mut out: String =
        [(m.alt, icons::OPTION), (m.shift, icons::ARROW_FAT_UP), (m.command, icons::COMMAND)].iter().filter(|a| a.0).map(|a| a.1).collect();
    out += sign;
    out
}

/// What each action is bound to: the default, unless the user changed it.
pub fn bound(custom: &BTreeMap<Action, String>, a: Action) -> &str {
    custom.get(&a).map_or(a.info().1, |s| s.as_str())
}

/// Makes of Ctrl+C, X and V what egui wants of them. egui-winit does so too, but it knows no files, prefers the address of a picture to
/// the picture, and reads all of it before the window goes on. So here only text is read, and only for a text field.
pub struct Clipboard;

impl Plugin for Clipboard {
    fn debug_name(&self) -> &'static str {
        "clipboard"
    }
    fn input_hook(&mut self, ctx: &Context, raw: &mut RawInput) {
        // `ctx` can not say yet what is in use in a window of its own, like that of the teleprompter
        let typing = raw.viewport_id != ViewportId::ROOT || ctx.text_edit_focused();
        raw.events.iter_mut().for_each(|e| for_egui(e, typing, crate::ui::paste::text));
    }
}

fn for_egui(e: &mut Event, typing: bool, copied: impl Fn() -> Option<String>) {
    let Event::Key { key, pressed: true, modifiers: m, .. } = *e else { return };
    let is = |own, letter| key == own || m.command_only() && key == letter;
    let windows = |with, name| cfg!(windows) && with && key == name;
    if is(Key::Cut, Key::X) || windows(m.shift, Key::Delete) {
        *e = Event::Cut;
    } else if is(Key::Copy, Key::C) || windows(m.ctrl, Key::Insert) {
        *e = Event::Copy;
    } else if is(Key::Paste, Key::V) || windows(m.shift, Key::Insert) {
        if let Some(text) = typing.then(copied).flatten() {
            *e = Event::Paste(text);
        } else if key == Key::Paste {
            *e = Event::Key { key: Key::V, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND };
        }
    }
}

/// The key that an event stands for, named by where it sits: Shift+/ and not Shift+?
pub fn typed(e: &Event, now: Modifiers) -> Option<(Modifiers, Key)> {
    Some(match e {
        // egui turns the clipboard keys into events of their own, on Windows also Shift+Delete and Shift+Insert
        Event::Copy => (Modifiers::COMMAND, Key::C),
        Event::Cut if now.shift => (now, Key::Delete),
        Event::Cut => (Modifiers::COMMAND, Key::X),
        Event::Paste(_) | Event::PasteImage(_) if now.shift => (now, Key::Insert),
        Event::Paste(_) | Event::PasteImage(_) => (Modifiers::COMMAND, Key::V),
        Event::Key {
            key:
                Key::ShiftLeft
                | Key::ShiftRight
                | Key::ControlLeft
                | Key::ControlRight
                | Key::AltLeft
                | Key::AltRight
                | Key::SuperLeft
                | Key::SuperRight,
            ..
        } => return None, // only half a shortcut
        Event::Key { key, pressed: true, modifiers, .. } => {
            let key = match key {
                Key::Plus => Key::Equals,
                // the big key on a Mac says "delete", and a small keyboard has no other
                Key::Backspace if cfg!(target_os = "macos") => Key::Delete,
                Key::Colon if modifiers.shift => Key::Semicolon,
                Key::Questionmark if modifiers.shift => Key::Slash,
                Key::Pipe if modifiers.shift => Key::Backslash,
                Key::Exclamationmark if modifiers.shift => Key::Num1,
                Key::OpenCurlyBracket if modifiers.shift => Key::OpenBracket,
                Key::CloseCurlyBracket if modifiers.shift => Key::CloseBracket,
                k => *k,
            };
            (*modifiers, key)
        }
        _ => return None,
    })
}

/// What a key does. One that somebody chose goes before the defaults, which can be new and use the same key.
fn on_key(custom: &BTreeMap<Action, String>, key: &str) -> Vec<Action> {
    let mut all: Vec<Action> = Action::ALL.iter().copied().filter(|&a| bound(custom, a) == key).collect();
    if all.iter().any(|a| custom.contains_key(a)) {
        all.retain(|a| custom.contains_key(a));
    }
    all
}

/// Holding the key does these again and again. The others would flicker, or race up to 8x.
fn repeats(a: Action) -> bool {
    use Action::*;
    matches!(a, StepBack | StepForward | JumpBack | JumpForward | PrevCut | NextCut | Undo | Redo | ZoomIn | ZoomOut)
}

/// Actions whose keys were pressed since the last frame.
pub fn pressed(ctx: &Context, custom: &BTreeMap<Action, String>) -> Vec<Action> {
    if RECORDING.load(Ordering::Relaxed) || ctx.memory(|m| m.top_modal_layer().is_some()) {
        return vec![];
    }
    // while typing only what can not be meant for the text
    use Action::*;
    let typing = ctx.text_edit_focused();
    let allowed = |a: Action, m: Modifiers| {
        !typing || (m.command || m.ctrl) && matches!(a, New | Open | Save | SaveAs | Import | Export | Settings | Search)
    };
    let mut out = vec![];
    let taken = widgets::escape(ctx);
    ctx.input(|i| {
        // with the stop key held down, the play keys go one frame at a time
        let slow = parse(bound(custom, Stop)).is_some_and(|k| i.key_down(k.logical_key));
        for e in &i.events {
            let Some((m, key)) = typed(e, i.modifiers) else { continue };
            if taken && (m, key) == (Modifiers::NONE, Key::Escape) {
                continue;
            }
            let again = matches!(e, Event::Key { repeat: true, .. });
            let name = write(m, key);
            let hit = on_key(custom, &name).into_iter().filter(|&a| allowed(a, m));
            let hit = hit.map(|a| match a {
                PlayForward if slow => StepForward,
                PlayBack if slow => StepBack,
                a => a,
            });
            out.extend(hit.filter(|a| !again || repeats(*a)));
        }
    });
    // a clipboard key can arrive twice, as a key and as an event. Other repeats are real presses
    out.dedup_by(|a, b| a == b && matches!(a, Copy | Cut | Paste));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_unique() {
        let mut seen = BTreeMap::new();
        for a in Action::ALL {
            let k = a.info().1;
            if k.is_empty() {
                continue;
            }
            let s = parse(k).unwrap_or_else(|| panic!("{a:?}: {k}"));
            assert_eq!(write(s.modifiers, s.logical_key), k);
            if let Some(other) = seen.insert(k, a) {
                panic!("{a:?} and {other:?} both use {k}");
            }
        }
    }

    #[test]
    fn a_key_of_ones_own_goes_before_a_new_default() {
        assert_eq!(on_key(&BTreeMap::new(), "1"), [Action::Camera1]);
        let own = BTreeMap::from([(Action::Split, "1".to_string())]);
        assert_eq!((on_key(&own, "1"), on_key(&own, "2")), (vec![Action::Split], vec![Action::Camera2]));
    }

    #[test]
    fn keys_are_named_by_their_place() {
        let key = |key, modifiers| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        let name = |e: &Event, m| typed(e, m).map(|(m, k)| write(m, k)).unwrap();
        assert_eq!(name(&key(Key::OpenCurlyBracket, Modifiers::SHIFT), Modifiers::SHIFT), "Shift+OpenBracket");
        assert_eq!(name(&key(Key::Plus, Modifiers::CTRL), Modifiers::CTRL), "Ctrl+Equals");
        assert!(typed(&key(Key::ControlLeft, Modifiers::CTRL), Modifiers::CTRL).is_none());
        // Shift+Delete arrives as a cut on Windows
        assert_eq!(name(&Event::Cut, Modifiers::SHIFT), "Shift+Delete");
        assert_eq!(name(&Event::Cut, Modifiers::CTRL), "Ctrl+X");
        let keys = ["Ctrl+Comma", "Up", "", "Ctrl+Shift+Alt+Z"];
        assert_eq!(keys.map(|k| shown(k, false)), ["Ctrl+,", "Up", "", "Ctrl+Shift+Alt+Z"]);
        let (cmd, shift, option) = (icons::COMMAND, icons::ARROW_FAT_UP, icons::OPTION);
        assert_eq!(keys.map(|k| shown(k, true)), [format!("{cmd},"), "Up".into(), String::new(), format!("{option}{shift}{cmd}Z")]);
    }

    #[test]
    fn only_a_text_field_has_the_clipboard_read() {
        let key = |key, modifiers| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        let ctrl = Modifiers { ctrl: true, command: true, ..Default::default() };
        let now = |mut e: Event, typing, copied: Option<&str>| {
            for_egui(&mut e, typing, || copied.map(String::from));
            e
        };
        assert_eq!(now(key(Key::C, ctrl), false, None), Event::Copy);
        assert_eq!(now(key(Key::X, ctrl), true, None), Event::Cut);
        assert_eq!(now(key(Key::V, ctrl), true, Some("a")), Event::Paste("a".into()));
        // a picture is nothing for a field, and without a field the key is a command
        for (typing, copied) in [(true, None), (false, Some("a"))] {
            assert_eq!(now(key(Key::V, ctrl), typing, copied), key(Key::V, ctrl));
        }
        let paste = now(key(Key::Paste, Modifiers::NONE), false, None);
        assert_eq!(typed(&paste, Modifiers::NONE).map(|(m, k)| write(m, k)).unwrap(), "Ctrl+V");
        for (k, m) in [(Key::V, Modifiers::NONE), (Key::V, ctrl | Modifiers::ALT), (Key::C, ctrl | Modifiers::SHIFT)] {
            assert_eq!(now(key(k, m), true, Some("a")), key(k, m));
        }
    }

    #[test]
    fn signs_of_a_mac_can_be_drawn() {
        let ctx = Context::default();
        crate::ui::theme::apply(&ctx);
        ctx.run_ui(Default::default(), |_| ()).textures_delta.clear();
        assert!(ctx.fonts_mut(|f| f.has_glyphs(&crate::ui::theme::BODY, &shown("Ctrl+Shift+Alt+Z", true))));
    }
}
