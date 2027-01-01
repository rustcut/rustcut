use crate::ui::widgets::{self, icons};
use crate::ui::workspace::Panel;
use crate::ui::{Action, Editor, Settings, reach};
use eframe::egui::{Context, Event, InputState, Key, KeyboardShortcut, Modifiers, Plugin, PointerButton, RawInput, ViewportId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// A key beside the one in `Settings::keys`, which older versions read: a second one, one for a single panel, two strokes ("G, M")
/// or a button of the mouse.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct More {
    pub action: Action,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<Panel>,
    pub key: String,
}

/// how long the second stroke of a sequence may take
pub const PAUSE: Duration = Duration::from_millis(1500);

/// buttons of the mouse that can be keys, as they stand in the settings
const BUTTONS: [(PointerButton, &str); 3] =
    [(PointerButton::Middle, "Middle"), (PointerButton::Extra1, "Extra1"), (PointerButton::Extra2, "Extra2")];

/// The user is giving an action a new key, so keys do nothing else.
pub static RECORDING: AtomicBool = AtomicBool::new(false);

/// "Ctrl+Shift+Z" to a shortcut and back. Empty means unbound.
pub fn parse(s: &str) -> Option<KeyboardShortcut> {
    let (m, key) = parts(s)?;
    Some(KeyboardShortcut::new(m, Key::from_name(key)?))
}

fn parts(s: &str) -> Option<(Modifiers, &str)> {
    let mut m = Modifiers::NONE;
    let mut key = None;
    for part in s.split('+').map(str::trim) {
        match part {
            "Ctrl" => m = m | Modifiers::COMMAND,
            "Shift" => m = m | Modifiers::SHIFT,
            "Alt" => m = m | Modifiers::ALT,
            k if key.is_none() => key = Some(k),
            _ => return None,
        }
    }
    Some((m, key?))
}

/// One or two strokes, of keys or buttons, the way they are saved. None when it is nothing anybody can press.
pub fn clean(s: &str) -> Option<String> {
    let strokes = s.split(", ").map(|s| {
        let (m, name) = parts(s)?;
        let button = BUTTONS.iter().find(|b| b.1 == name).map(|b| b.1);
        Some(held(m) + button.or_else(|| Key::from_name(name).map(|k| k.name()))?)
    });
    let all: Vec<String> = strokes.collect::<Option<_>>()?;
    // Escape ends a sequence
    (all.len() == 1 || all.len() == 2 && all.iter().all(|k| k != "Escape")).then(|| all.join(", "))
}

/// the button of the mouse that an event lets go. The middle one only counts where it was not dragged, that moves the view
pub fn clicked(e: &Event, i: &InputState) -> Option<String> {
    let Event::PointerButton { button, pressed: false, modifiers, .. } = e else { return None };
    let b = BUTTONS.iter().find(|b| b.0 == *button)?;
    (b.0 != PointerButton::Middle || i.pointer.button_clicked(b.0)).then(|| held(*modifiers) + b.1)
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

/// without the signs of a Mac, for where its font is not
pub fn spelled(s: &str) -> String {
    let named = |s: &str| held(parts(s).map_or(Modifiers::NONE, |p| p.0)).replace("Ctrl", CTRL).replace("Alt", ALT);
    let sign = |s: &str| parts(s).map_or(String::new(), |p| stroke(p.1, false));
    s.split(", ").map(|s| named(s) + &sign(s)).collect::<Vec<_>>().join(", ")
}

/// in words, for looking it up
pub fn typed_out(s: &str) -> String {
    s.replace("Ctrl", CTRL).replace("Alt", ALT) + " " + &pretty(s)
}

fn shown(s: &str, mac: bool) -> String {
    s.split(", ").map(|s| stroke(s, mac)).collect::<Vec<_>>().join(", ")
}

fn stroke(s: &str, mac: bool) -> String {
    let Some((m, name)) = parts(s) else { return String::new() };
    let sign = match (crate::ui::strokes::button(name), Key::from_name(name)) {
        (Some(b), _) => b,
        (_, None) => return String::new(),
        (_, Some(Key::Minus)) => "-",
        (_, Some(Key::Quote)) => "'",
        // the others stand on the keys like that
        (_, Some(k @ (Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight | Key::Space))) => {
            crate::lang::text_in("key", k.name())
        }
        (_, Some(key)) => key.symbol_or_name(),
    };
    if !mac {
        return held(m) + sign;
    }
    // in the order of Apple's menus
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

/// The keys of an action where the panels `at` are in use, the first of them most, and how much each counts: one for a panel goes
/// before one that somebody chose, and that before a default, which can be new and use the same key.
pub fn of<'a>(s: &'a Settings, a: Action, at: &[Panel]) -> impl Iterator<Item = (usize, &'a str)> + use<'a> {
    let own = |p: &Panel| s.more_keys.iter().any(|m| m.action == a && m.panel == Some(*p));
    let own = at.iter().position(own).map(|i| (at.len() - i + 2, at[i]));
    let main = own.is_none().then(|| (1 + s.keys.contains_key(&a) as usize, bound(&s.keys, a)));
    let more = s.more_keys.iter().filter(move |m| m.action == a && m.panel == own.map(|o| o.1));
    main.into_iter().chain(more.map(move |m| (own.map_or(2, |o| o.0), &*m.key))).filter(|k| !k.1.is_empty())
}

/// What a stroke does, and what can follow it: the second stroke and its action.
pub fn meant<'a>(s: &'a Settings, at: &[Panel], stroke: &str) -> (Vec<Action>, Vec<(&'a str, Action)>) {
    let (mut single, mut leads) = (vec![], vec![]);
    for &a in Action::ALL {
        for (rank, key) in of(s, a, at) {
            if key == stroke {
                single.push((rank, a));
            } else if let Some(second) = key.strip_prefix(stroke).and_then(|k| k.strip_prefix(", ")) {
                leads.push((rank, second, a));
            }
        }
    }
    let best = single.iter().map(|k| k.0).max().unwrap_or(0);
    let first = |l: &(usize, &str, Action)| l.0 >= best && leads.iter().all(|o| o.1 != l.1 || o.0 <= l.0);
    let after = leads.iter().filter(|l| first(l)).map(|l| (l.1, l.2)).collect();
    (single.into_iter().filter(|k| k.0 == best).map(|k| k.1).collect(), after)
}

/// the first key that does it there, empty when none does
pub fn key_of<'a>(s: &'a Settings, a: Action, at: &[Panel]) -> &'a str {
    let does = |k: &&str| match k.split_once(", ") {
        Some((first, second)) => meant(s, at, first).1.contains(&(second, a)),
        None => meant(s, at, k).0.contains(&a),
    };
    of(s, a, at).map(|k| k.1).find(does).unwrap_or("")
}

/// the first stroke of a sequence was pressed
#[derive(Clone, Debug)]
pub struct Wait {
    pub first: String,
    pub at: Vec<Panel>,
    since: Instant,
    /// what the stroke does when nothing follows
    pub own: Vec<Action>,
}

#[derive(PartialEq, Debug)]
pub enum Did {
    Act(Vec<Action>),
    /// a sequence that nothing has
    Nothing(String),
}

/// One more stroke at the time `now`.
pub fn press(wait: &mut Option<Wait>, s: &Settings, at: &[Panel], stroke: &str, now: Instant) -> Did {
    let mut out = late(wait, now);
    if let Some(w) = wait.take() {
        let (_, leads) = meant(s, &w.at, &w.first);
        let then: Vec<Action> = leads.iter().filter(|l| l.0 == stroke).map(|l| l.1).collect();
        if !then.is_empty() || stroke == "Escape" {
            return Did::Act(then);
        }
        if w.own.is_empty() {
            return Did::Nothing(format!("{}, {stroke}", w.first));
        }
        out.extend(w.own);
    }
    let (own, leads) = meant(s, at, stroke);
    if leads.is_empty() {
        out.extend(own);
    } else {
        *wait = Some(Wait { first: stroke.into(), at: at.into(), since: now, own });
    }
    Did::Act(out)
}

/// What the first stroke does by itself, once the second one did not come in time.
pub fn late(wait: &mut Option<Wait>, now: Instant) -> Vec<Action> {
    wait.take_if(|w| now.saturating_duration_since(w.since) >= PAUSE).map_or(vec![], |w| w.own)
}

/// Holding the key does these again and again. The others would flicker, or race up to 8x.
pub fn repeats(a: Action) -> bool {
    use Action::*;
    matches!(
        a,
        StepBack
            | StepForward
            | JumpBack
            | JumpForward
            | PrevCut
            | NextCut
            | Undo
            | Redo
            | ZoomIn
            | ZoomOut
            | MoveBack
            | MoveForward
            | StartBack
            | StartForward
            | EndBack
            | EndForward
    )
}

/// Actions whose keys were pressed since the last frame.
pub fn pressed(ed: &mut Editor, ctx: &Context) -> Vec<Action> {
    if RECORDING.load(Ordering::Relaxed) || ctx.memory(|m| m.top_modal_layer().is_some()) {
        ed.strokes = None;
        return vec![];
    }
    // while typing only what can not be meant for the text
    use Action::*;
    let (typing, focused) = (ctx.text_edit_focused(), ctx.memory(|m| m.focused().is_some()));
    let allowed = |a: Action, m: Modifiers| {
        !typing
            || matches!(a, NextPart | PrevPart)
            || (m.command || m.ctrl) && matches!(a, New | Open | Save | SaveAs | Import | Export | Settings | Search)
    };
    let (at, now, holds) = (ed.in_use(), Instant::now(), reach::holds(ctx));
    let mut wait = ed.strokes.take();
    let mut out = late(&mut wait, now);
    // the Escape that ends a sequence closes no window
    let taken = wait.is_none() && widgets::escape(ctx);
    let (s, mut nothing, mut before) = (&ed.settings, None, String::new());
    ctx.input_mut(|i| {
        // with the stop key held down, the play keys go one frame at a time
        let slow = of(s, Stop, &at).any(|k| parse(k.1).is_some_and(|k| i.key_down(k.logical_key)));
        let slowly = |a| match a {
            PlayForward if slow => StepForward,
            PlayBack if slow => StepBack,
            a => a,
        };
        let mut events = std::mem::take(&mut i.events);
        events.retain(|e| {
            if let Event::PointerButton { button: PointerButton::Primary | PointerButton::Secondary, pressed: true, .. } = e {
                out.extend(wait.take().into_iter().flat_map(|w| w.own));
            }
            let (m, name) = match (typed(e, i.modifiers), clicked(e, i)) {
                (Some((m, key)), _) => (m, write(m, key)),
                (_, Some(name)) => (i.modifiers, name),
                _ => return !(wait.is_some() && matches!(e, Event::Text(_))),
            };
            if taken && name == "Escape" || holds(&name) {
                return true;
            }
            // else it would play and press the button that has the keyboard
            let plays = name == "Space" && focused && !typing && !meant(s, &at, &name).0.is_empty();
            // a clipboard key can arrive twice, as a key and as an event
            let twice = name == before && matches!(&*name, "Ctrl+C" | "Ctrl+X" | "Ctrl+V");
            before = name.clone();
            if twice {
                return true;
            }
            if typing {
                wait = None;
                out.extend(meant(s, &at, &name).0.into_iter().filter(|&a| allowed(a, m)));
                return true;
            }
            if matches!(e, Event::Key { repeat: true, .. }) {
                if wait.is_none() {
                    let (own, leads) = meant(s, &at, &name);
                    out.extend(own.into_iter().map(slowly).filter(|a| leads.is_empty() && repeats(*a)));
                }
                return wait.is_none() && !plays;
            }
            let waited = wait.is_some();
            match press(&mut wait, s, &at, &name, now) {
                Did::Act(all) => out.extend(all.into_iter().map(slowly)),
                Did::Nothing(keys) => nothing = Some(keys),
            }
            !waited && wait.is_none() && !plays
        });
        i.events = events;
    });
    if let Some(w) = &wait {
        ctx.request_repaint_after(PAUSE.saturating_sub(now.saturating_duration_since(w.since)));
    }
    ed.strokes = wait;
    super::strokes::hint(ed, ctx, nothing);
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
        let on_key = |s: &Settings, k| meant(s, &[], k).0;
        let mut s = Settings::default();
        assert_eq!(on_key(&s, "1"), [Action::Camera1]);
        s.keys.insert(Action::Split, "1".into());
        assert_eq!((on_key(&s, "1"), on_key(&s, "2")), (vec![Action::Split], vec![Action::Camera2]));
        assert_eq!((key_of(&s, Action::Camera1, &[]), key_of(&s, Action::Split, &[])), ("", "1"));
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

    fn with(more: &[(Action, Option<Panel>, &str)]) -> Settings {
        let more_keys = more.iter().map(|m| More { action: m.0, panel: m.1, key: m.2.into() }).collect();
        let mut s = Settings::default();
        s.more_keys = more_keys;
        s
    }

    #[test]
    fn strokes_are_saved_in_one_way() {
        for k in ["G, M", "Ctrl+K, S", "Extra1", "Ctrl+Shift+Middle", "Comma, Comma", "Extra2, Alt+Left"] {
            assert_eq!(clean(k).as_deref(), Some(k));
        }
        assert_eq!(clean("Shift+Ctrl+Z").as_deref(), Some("Ctrl+Shift+Z"));
        for k in ["", "G,M", "G, ", "G, M, S", "G, Escape", "Extra3", "Ctrl", "A+B"] {
            assert_eq!(clean(k), None, "{k}");
        }
        assert_eq!(["Ctrl+K, Comma", "Ctrl+Extra1", "G, nonsense"].map(|k| shown(k, false)), ["Ctrl+K, ,", "Ctrl+Mouse back", "G, "]);
    }

    #[test]
    fn a_second_stroke_has_a_second_and_a_half() {
        use Action::*;
        let s = with(&[(Marker, None, "Ctrl+K, S"), (Split, None, "Ctrl+K, M"), (Save, None, "Extra1")]);
        let (t, mut w) = (Instant::now(), None);
        let ms = |n| t + Duration::from_millis(n);
        let act = |a: &[Action]| Did::Act(a.to_vec());
        assert_eq!(press(&mut w, &s, &[], "Extra1", t), act(&[Save]));
        assert_eq!(press(&mut w, &s, &[], "Ctrl+K", t), act(&[]));
        assert_eq!(press(&mut w, &s, &[], "S", ms(1499)), act(&[Marker]));
        assert!(w.is_none());
        // too late, the second stroke is one of its own
        let alone = meant(&s, &[], "1").0;
        press(&mut w, &s, &[], "Ctrl+K", t);
        assert!(late(&mut w, ms(1499)).is_empty() && w.is_some());
        assert_eq!(press(&mut w, &s, &[], "1", ms(1500)), Did::Act(alone));
        // Escape and a stroke that leads nowhere end it, and do nothing else
        press(&mut w, &s, &[], "Ctrl+K", t);
        assert_eq!((press(&mut w, &s, &[], "Escape", ms(10)), w.is_none()), (act(&[]), true));
        press(&mut w, &s, &[], "Ctrl+K", t);
        assert_eq!((press(&mut w, &s, &[], "1", ms(10)), w.is_none()), (Did::Nothing("Ctrl+K, 1".into()), true));
    }

    #[test]
    fn a_key_that_also_begins_a_sequence_is_not_lost() {
        use Action::*;
        let mut s = with(&[(Marker, None, "G, M")]);
        s.keys.insert(Group, "G".into());
        let (t, mut w) = (Instant::now(), None);
        assert_eq!(press(&mut w, &s, &[], "G", t), Did::Act(vec![]));
        assert_eq!(late(&mut w, t + PAUSE), [Group]);
        press(&mut w, &s, &[], "G", t);
        assert_eq!(press(&mut w, &s, &[], "M", t), Did::Act(vec![Marker]));
        // it was meant alone, and so is what comes after it
        press(&mut w, &s, &[], "G", t);
        assert_eq!(press(&mut w, &s, &[], "1", t), Did::Act(vec![Group, Camera1]));
    }

    #[test]
    fn a_panel_has_keys_of_its_own() {
        use Action::*;
        let (time, source) = (Panel::Timeline, Panel::Source);
        let s = with(&[(Split, Some(time), "1"), (Marker, Some(source), "1"), (Marker, None, "Q, Q"), (Undo, Some(time), "Q")]);
        let does = |at: &[Panel], k| meant(&s, at, k).0;
        assert_eq!(does(&[], "1"), [Camera1]);
        assert_eq!((does(&[time], "1"), does(&[source], "1")), (vec![Split], vec![Marker]));
        assert_eq!(does(&[time, source], "1"), [Split]);
        // another key there, not one more
        assert!(does(&[time], Split.info().1).is_empty());
        assert_eq!(does(&[source], Split.info().1), [Split]);
        // a key for the panel does not wait for a sequence from elsewhere
        assert!(meant(&s, &[time], "Q").1.is_empty());
        assert_eq!(meant(&s, &[], "Q").1, [("Q", Marker)]);
        assert_eq!((key_of(&s, Split, &[time]), key_of(&s, Camera1, &[time]), key_of(&s, Camera1, &[])), ("1", "", "1"));
    }
}
