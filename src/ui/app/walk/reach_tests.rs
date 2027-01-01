//! The whole window without a mouse.
use super::*;
use crate::ui::reach;

fn film() -> Project {
    let mut p = Project { magnetic: false, ..Default::default() };
    p.next_id = 20;
    let text = |id, start, len| Clip::new(id, Kind::Text(TextStyle { text: format!("clip {id}"), ..Default::default() }), start, len);
    p.tracks[0].clips = vec![text(1, 0, 60), text(2, 60, 60), text(3, 150, 60)];
    let t = p.add_track(TrackKind::Video);
    p.tracks[t].clips = vec![text(4, 100, 60)];
    p
}

fn window() -> Walk {
    let mut w = Walk::new(film(), vec2(1600.0, 900.0));
    w.app.ed.settings.language = "en".into();
    w.app.ed.speak();
    w.look("start");
    w
}

impl Walk {
    fn stroke(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }]);
        }
        (0..3).for_each(|_| self.frame(vec![]));
    }
    /// where the thing with the keyboard is
    fn at(&self) -> Option<Rect> {
        let id = self.ctx.memory(|m| m.focused())?;
        self.ctx.viewport(|v| v.prev_pass.widgets.get(id).map(|w| w.rect))
    }
    fn said(&self) -> String {
        let id = self.ctx.memory(|m| m.focused());
        id.and_then(|id| self.labels.get(&id.accesskit_id()).cloned()).unwrap_or_default()
    }
}

const CTRL: Modifiers = Modifiers { ctrl: true, command: true, alt: false, shift: false, mac_cmd: false };
const CTRL_SHIFT: Modifiers = Modifiers { shift: true, ..CTRL };

#[test]
fn nothing_changes_for_who_uses_no_keyboard() {
    let mut w = window();
    w.click_at(pos2(800.0, 870.0), PointerButton::Primary);
    w.stroke(Key::ArrowRight, Modifiers::NONE);
    assert_eq!((w.app.ed.head(), w.said()), (1, String::new()));
    w.stroke(Key::ArrowDown, Modifiers::NONE);
    assert_eq!(w.app.ed.head(), 60);
    w.stroke(Key::Space, Modifiers::NONE);
    assert_eq!(w.app.ed.rate, 1.0);
    w.stroke(Key::Space, Modifiers::NONE);
    assert!(w.app.ed.rate == 0.0 && !reach::on(&w.ctx));
}

#[test]
fn tab_goes_everywhere_and_comes_back() {
    let mut w = window();
    let (mut seen, mut names) = (vec![], vec![]);
    for _ in 0..200 {
        w.stroke(Key::Tab, Modifiers::NONE);
        let at = w.ctx.memory(|m| m.focused()).expect("the keyboard is somewhere");
        assert!(reach::on(&w.ctx), "{names:?}");
        if seen.contains(&at) {
            break;
        }
        assert!(!w.said().is_empty(), "no name at {:?} after {names:?}", w.at());
        names.push(w.said());
        seen.push(at);
    }
    println!("{names:#?}");
    assert!((15..90).contains(&names.len()), "{} stops", names.len());
    assert_eq!(w.ctx.memory(|m| m.focused()), Some(seen[0]), "round and round");
    for part in ["File", "Media", "Play or pause", "Select", "clip 1"] {
        assert!(names.iter().any(|n| n.contains(part)), "{part} is missing: {names:#?}");
    }
    w.stroke(Key::Tab, Modifiers::SHIFT);
    assert_eq!(w.said(), names[names.len() - 1]);
}

#[test]
fn arrows_go_from_clip_to_clip_and_escape_gives_them_back() {
    let mut w = window();
    for _ in 0..9 {
        w.stroke(Key::F6, Modifiers::NONE);
        if w.said().starts_with("clip") {
            break;
        }
    }
    assert!(w.said().starts_with("clip 1, Text, Video 1, starts at 0:00"), "{}", w.said());
    w.stroke(Key::ArrowRight, Modifiers::NONE);
    assert_eq!((w.said().get(..6), w.app.ed.sel.clone(), w.app.ed.head()), (Some("clip 2"), [2].into(), 0));
    w.stroke(Key::ArrowUp, Modifiers::NONE);
    assert_eq!(w.app.ed.sel, [4].into());
    w.stroke(Key::ArrowDown, Modifiers::NONE);
    assert_eq!(w.app.ed.sel, [2].into(), "back to the one that lies under it");
    w.stroke(Key::ArrowRight, Modifiers::NONE);
    w.stroke(Key::ArrowRight, Modifiers::NONE);
    assert_eq!(w.app.ed.sel, [3].into(), "there is no next one");
    w.stroke(Key::Enter, Modifiers::NONE);
    assert_eq!(w.app.ed.head(), 150);
    w.stroke(Key::Enter, Modifiers::SHIFT);
    assert!(w.app.ed.sel.is_empty());
    w.stroke(Key::Enter, Modifiers::SHIFT);
    w.stroke(Key::ArrowLeft, Modifiers::NONE);
    w.stroke(Key::Enter, Modifiers::SHIFT);
    assert_eq!(w.app.ed.sel, [2, 3].into(), "two of them");
    // Escape leaves the clips, the next one the selection
    w.stroke(Key::Escape, Modifiers::NONE);
    assert!(!reach::on(&w.ctx) && w.app.ed.sel == [2, 3].into());
    w.stroke(Key::ArrowLeft, Modifiers::NONE);
    assert_eq!(w.app.ed.head(), 149);
    w.stroke(Key::Escape, Modifiers::NONE);
    assert!(w.app.ed.sel.is_empty());
}

#[test]
fn clips_are_moved_and_trimmed_with_keys_in_one_step() {
    let mut w = window();
    let is = |w: &Walk, id| w.app.ed.p.clip(id).map(|c| (c.start, c.len)).unwrap();
    w.app.ed.sel = [3].into();
    w.frame(vec![]);
    (0..4).for_each(|_| w.stroke(Key::ArrowRight, CTRL));
    w.stroke(Key::ArrowLeft, CTRL);
    assert_eq!((is(&w, 3), w.app.ed.can_undo()), ((153, 60), false), "it is not over yet");
    (0..2).for_each(|_| w.stroke(Key::ArrowLeft, CTRL_SHIFT));
    assert_eq!(is(&w, 3), (151, 62));
    (0..5).for_each(|_| w.stroke(Key::ArrowLeft, Modifiers::SHIFT | Modifiers::ALT));
    assert_eq!(is(&w, 3), (151, 57));
    w.stroke(Key::ArrowUp, CTRL_SHIFT);
    assert_eq!(w.app.ed.p.find(3).unwrap().0, 2, "there is no room above, so it gets a track: {:?}", w.app.ed.p.find(3));
    std::thread::sleep(std::time::Duration::from_secs(1));
    w.frame(vec![]);
    let undone = std::iter::from_fn(|| {
        w.app.ed.undo();
        Some((is(&w, 3), w.app.ed.can_undo()))
    });
    assert_eq!(undone.take(4).collect::<Vec<_>>(), [((151, 57), true), ((151, 62), true), ((153, 60), true), ((150, 60), false)]);
    // the magnet lets clips change places
    w.app.ed.edit().magnetic = true;
    w.app.ed.sel = [1].into();
    w.stroke(Key::ArrowRight, CTRL);
    let order: Vec<Id> = w.app.ed.p.tracks[0].clips.iter().map(|c| c.id).collect();
    assert_eq!(order, [2, 1, 3]);
}

#[test]
fn a_window_is_entered_and_left_where_one_was() {
    let mut w = window();
    w.stroke(Key::Tab, Modifiers::NONE);
    w.stroke(Key::Tab, Modifiers::NONE);
    let before = w.ctx.memory(|m| m.focused());
    w.stroke(Key::Comma, CTRL);
    w.look("settings");
    let inside = w.said();
    assert!(w.app.ed.show_settings && !inside.is_empty() && w.ctx.memory(|m| m.focused()) != before, "{inside}");
    for _ in 0..40 {
        w.stroke(Key::Tab, Modifiers::NONE);
        assert!(w.ctx.memory(|m| m.focused()) != before, "Tab stays in the window");
    }
    let snap = w.app.ed.rate;
    w.stroke(Key::Escape, Modifiers::NONE);
    if w.app.ed.show_settings {
        // the first one left a field
        w.stroke(Key::Escape, Modifiers::NONE);
    }
    w.stroke(Key::Tab, Modifiers::NONE);
    assert!(!w.app.ed.show_settings && w.app.ed.rate == snap);
    assert!(w.ctx.memory(|m| m.focused()).is_some());
}

#[test]
fn a_menu_is_used_with_arrows_and_the_playhead_stays() {
    let mut w = window();
    w.app.ed.seek(30);
    w.stroke(Key::Tab, Modifiers::NONE);
    assert_eq!(w.said(), "File");
    w.stroke(Key::ArrowRight, Modifiers::NONE);
    assert_eq!(w.said(), "Edit");
    w.stroke(Key::Enter, Modifiers::NONE);
    w.look("menu");
    assert!(egui::Popup::is_any_open(&w.ctx));
    let first = w.said();
    w.stroke(Key::ArrowDown, Modifiers::NONE);
    assert!(!first.is_empty() && w.said() != first, "{first} and {}", w.said());
    while w.said() != "Select" {
        w.stroke(Key::ArrowDown, Modifiers::NONE);
    }
    w.look("a menu in the menu");
    assert_eq!(w.said(), "Select", "one goes past it");
    w.stroke(Key::ArrowRight, Modifiers::NONE);
    w.look("inside");
    assert!(w.said().starts_with("Select all"));
    w.stroke(Key::ArrowLeft, Modifiers::NONE);
    assert_eq!(w.said(), "Select");
    w.stroke(Key::Escape, Modifiers::NONE);
    assert!(!egui::Popup::is_any_open(&w.ctx));
    assert_eq!((w.said(), w.app.ed.head()), ("Edit".into(), 30));
}

#[test]
fn tab_goes_on_in_the_window_that_was_clicked() {
    let mut w = window();
    w.stroke(Key::Tab, Modifiers::NONE);
    w.stroke(Key::Escape, Modifiers::NONE);
    w.stroke(Key::Comma, CTRL);
    w.look("settings");
    w.click("Playback");
    w.stroke(Key::Tab, Modifiers::NONE);
    let layer = |w: &Walk| w.ctx.memory(|m| m.focused()).and_then(|f| w.ctx.viewport(|v| v.prev_pass.widgets.order(f))).unwrap().0;
    assert_eq!(layer(&w).order, egui::Order::Middle, "{}", w.said());
}

#[test]
fn what_one_pulls_takes_arrows_and_one_undo_takes_them_back() {
    let mut w = window();
    // the page, its name stands above that of the library
    w.click("Sound");
    w.look("mixer");
    for _ in 0..90 {
        w.stroke(Key::Tab, Modifiers::NONE);
        // the field below the fader has the same name
        if w.said() == "Volume of Audio 1" && !w.ctx.text_edit_focused() {
            break;
        }
    }
    assert_eq!(w.said(), "Volume of Audio 1");
    let track = w.app.ed.p.of_kind(TrackKind::Audio)[0];
    let db = |w: &Walk| (w.app.ed.p.tracks[track].volume.log10() * 200.0).round() / 10.0;
    w.app.ed.seek(50);
    for key in [Key::ArrowUp, Key::ArrowUp, Key::ArrowDown] {
        w.stroke(key, Modifiers::NONE);
    }
    w.stroke(Key::ArrowDown, Modifiers::SHIFT);
    assert_eq!((db(&w), w.app.ed.head(), w.app.ed.can_undo()), (-4.5, 50, false));
    // the Walk counts 50 ms for each picture
    (0..20).for_each(|_| w.frame(vec![]));
    w.app.ed.undo();
    assert_eq!((db(&w), w.app.ed.can_undo()), (0.0, false));
}

#[test]
fn a_marker_is_opened_from_the_playhead() {
    let mut w = window();
    w.app.ed.edit().markers.push(Marker { t: 32, name: "chorus".into(), ..Default::default() });
    w.app.ed.seek(30);
    w.look("marker");
    for _ in 0..60 {
        w.stroke(Key::Tab, Modifiers::NONE);
        if w.said() == "Playhead" {
            break;
        }
    }
    (0..2).for_each(|_| w.stroke(Key::ArrowRight, Modifiers::NONE));
    assert_eq!(w.app.ed.head(), 32);
    w.stroke(Key::Enter, Modifiers::NONE);
    w.look("open");
    assert!(w.ctx.text_edit_focused(), "its name can be typed");
}

#[test]
fn chosen_keyframes_move_before_their_clip() {
    let mut w = window();
    let c = w.app.ed.edit().clip_mut(3).unwrap();
    c.anim(Param::X).key(10, 0.1);
    c.anim(Param::X).key(30, 0.2);
    w.app.ed.sel = [3].into();
    w.app.ed.show_panel = Some(Panel::Keyframes);
    w.look("keyframes");
    let keys = |w: &Walk| w.app.ed.p.clip(3).unwrap().params[&Param::X].keys.iter().map(|k| k.t).collect::<Vec<_>>();
    for _ in 0..90 {
        w.stroke(Key::Tab, Modifiers::NONE);
        if w.said() == "Position X" {
            break;
        }
    }
    w.stroke(Key::Enter, Modifiers::NONE);
    w.stroke(Key::ArrowRight, CTRL);
    w.stroke(Key::ArrowRight, CTRL);
    assert_eq!((keys(&w), w.app.ed.p.clip(3).unwrap().start), (vec![12, 32], 150), "{}", w.said());
}
