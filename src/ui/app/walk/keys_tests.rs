//! Sequences, keys of one panel and buttons of the mouse, in the window.
use super::*;
use crate::ui::keys::More;

fn window(more: &[(Action, Option<Panel>, &str)]) -> Walk {
    let mut w = Walk::new(Project::default(), vec2(1600.0, 900.0));
    w.app.ed.settings.language = "en".into();
    w.app.ed.speak();
    w.app.ed.settings.more_keys = more.iter().map(|m| More { action: m.0, panel: m.1, key: m.2.into() }).collect();
    w.frame(vec![]);
    w
}

#[test]
fn the_second_stroke_runs_it_and_the_first_says_so() {
    let mut w = window(&[(Action::Snap, None, "G, M"), (Action::Magnetic, None, "G, Extra1")]);
    let (snap, magnetic) = (w.app.ed.snap, w.app.ed.p.magnetic);
    w.key(Key::G);
    assert!(w.find("G, then").is_some() && w.app.ed.snap == snap, "{:?}", w.now);
    w.key(Key::M);
    assert!(w.app.ed.snap != snap && w.find("G, then").is_none());
    assert!(w.app.ed.p.markers.is_empty(), "M has done its own thing too");
    w.key(Key::G);
    w.click_at(pos2(800.0, 300.0), PointerButton::Extra1);
    assert!(w.app.ed.p.magnetic != magnetic);

    // Escape ends it and leaves the window alone
    w.app.ed.show_settings = true;
    (0..3).for_each(|_| w.frame(vec![]));
    w.key(Key::G);
    w.key(Key::Escape);
    assert!(w.app.ed.strokes.is_none() && w.app.ed.show_settings);
}

#[test]
fn typing_begins_no_sequence() {
    let mut w = window(&[(Action::Snap, None, "G, M")]);
    w.app.ed.show_settings = true;
    (0..3).for_each(|_| w.frame(vec![]));
    let (snap, field) = (w.app.ed.snap, w.find("Search").unwrap());
    w.click_at(field, PointerButton::Primary);
    assert!(w.ctx.text_edit_focused());
    w.key(Key::G);
    assert!(w.app.ed.strokes.is_none());
    w.key(Key::M);
    assert!(w.app.ed.snap == snap);
}

#[test]
fn the_panel_that_was_clicked_has_its_own_key() {
    let mut w = window(&[(Action::Snap, Some(Panel::Timeline), "M"), (Action::Snap, Some(Panel::Library), "Middle")]);
    let snap = w.app.ed.snap;
    w.click_at(pos2(800.0, 870.0), PointerButton::Primary);
    assert_eq!(
        (w.app.ed.in_use(), w.app.ed.key(Action::Snap), w.app.ed.key(Action::Marker)),
        (vec![Panel::Timeline], "M".into(), "".into())
    );
    w.key(Key::M);
    assert!(w.app.ed.snap != snap && w.app.ed.p.markers.is_empty());
    w.click_at(pos2(200.0, 480.0), PointerButton::Middle);
    assert_eq!((w.app.ed.snap, w.app.ed.in_use()), (snap, vec![Panel::Library]));
    w.key(Key::M);
    assert_eq!((w.app.ed.snap, w.app.ed.p.markers.len()), (snap, 1));
}
