//! Typing on a text in the player, with the mouse and the keys.
use super::*;

const SIZE: egui::Vec2 = vec2(1600.0, 900.0);

/// A text in the middle of the canvas, selected, and the four corners of its picture.
fn window(change: impl FnOnce(&mut Clip)) -> Walk {
    let mut c = Clip::new(1, Kind::Text(TextStyle { text: "Hello world".into(), ..Default::default() }), 0, 300);
    change(&mut c);
    let mut p = Project::default();
    p.place_above(c);
    p.next_id = 20;
    let mut w = Walk::new(p, SIZE);
    w.app.ed.settings.language = "en".into();
    w.app.ed.speak();
    w.look("a text");
    w
}

impl Walk {
    fn says(&self) -> String {
        self.app.ed.p.clip(1).unwrap().words().unwrap().to_string()
    }
    fn write(&mut self, text: &str) {
        self.frame(vec![Event::Text(text.into())]);
        self.frame(vec![]);
    }
    fn with(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }]);
        }
    }
    /// The place in the window of a part of the text's picture, from 0 to 1.
    fn on(&mut self, x: f32, y: f32) -> Pos2 {
        let p = self.app.ed.p.clone();
        let c = p.clip(1).unwrap();
        let size: egui::Vec2 = self.app.ed.renderer.natural(&p, c).into();
        let canvas = crate::ui::tutorial::find(&self.ctx, "picture").unwrap();
        let get = |a| c.get(a, 0.0);
        let k = canvas.width() / p.w as f32 * get(Param::Scale);
        let from = size * vec2(x - 0.5, y - 0.5) * k;
        let turn = egui::emath::Rot2::from_angle(get(Param::Rotation).to_radians());
        canvas.min + canvas.size() * vec2(0.5 + get(Param::X), 0.5 + get(Param::Y)) + turn * from
    }
    fn tap(&mut self, at: Pos2) {
        self.click_at(at, PointerButton::Primary);
        (0..12).for_each(|_| self.frame(vec![]));
    }
}

#[test]
fn a_text_is_typed_in_the_player() {
    let mut w = window(|_| {});
    let end = w.on(0.97, 0.3);
    w.tap(end);
    assert!(w.app.ed.typing.is_none() && w.app.ed.sel.len() == 1, "the first click selects");
    w.tap(end);
    assert!(w.app.ed.typing.is_some() && w.ctx.text_edit_focused());
    w.write("!");
    w.write("!");
    assert_eq!(w.says(), "Hello world!!");
    w.key(Key::ArrowLeft);
    w.key(Key::Backspace);
    w.write("?");
    assert_eq!(w.says(), "Hello world?!");
    assert!(w.find("Hello world?!").is_some(), "the field in Details says the same: {:?}", w.now);
    let ctrl = Modifiers { ctrl: true, command: true, ..Default::default() };
    w.with(Key::A, ctrl);
    w.frame(vec![Event::Paste("New".into())]);
    w.frame(vec![]);
    assert_eq!(w.says(), "New");
    w.key(Key::Escape);
    assert!(w.app.ed.typing.is_none() && w.app.ed.sel.len() == 1 && !w.ctx.text_edit_focused());
    w.app.ed.act(Action::Undo);
    assert_eq!((w.says(), w.app.ed.can_undo()), ("Hello world".into(), false), "one step for all of it");
}

#[test]
fn the_mouse_finds_the_letters_of_a_turned_text() {
    for (turn, scale) in [(0.0, 1.0), (90.0, 1.0), (-30.0, 1.6), (180.0, 0.7)] {
        let mut w = window(|c| {
            for (p, v) in [(Param::Rotation, turn), (Param::Scale, scale), (Param::X, 0.05)] {
                c.anim(p).v = v;
            }
        });
        let end = w.on(0.97, 0.3);
        (0..2).for_each(|_| w.click_at(end, PointerButton::Primary));
        w.look("a word");
        w.write("you");
        assert_eq!(w.says(), "Hello you", "{turn} degrees");
        (0..12).for_each(|_| w.frame(vec![]));
        let begin = w.on(0.03, 0.3);
        w.tap(begin);
        w.write(">");
        assert_eq!(w.says(), ">Hello you", "{turn} degrees");
    }
}

#[test]
fn what_ends_typing() {
    let mut w = window(|_| {});
    let middle = w.on(0.5, 0.5);
    let begin = |w: &mut Walk| {
        w.app.ed.sel = [1].into();
        w.look("selected");
        w.tap(middle);
        assert!(w.app.ed.typing.is_some());
    };
    begin(&mut w);
    w.tap(middle + vec2(0.0, 200.0));
    assert!(w.app.ed.typing.is_none() && w.app.ed.sel.is_empty());
    begin(&mut w);
    w.app.ed.act(Action::Play);
    w.look("it plays");
    assert!(w.app.ed.typing.is_none());
    w.app.ed.play(0.0);
    w.app.ed.seek(0);

    begin(&mut w);
    let ctrl = Modifiers { ctrl: true, command: true, ..Default::default() };
    w.with(Key::A, ctrl);
    w.key(Key::Backspace);
    assert_eq!((w.says(), w.app.ed.typing.is_some()), (String::new(), true));
    w.write("Again");
    w.key(Key::Enter);
    w.write("and on");
    assert_eq!(w.says(), "Again\nand on");
    w.key(Key::Escape);

    let at = w.app.ed.p.clip(1).unwrap().get(Param::X, 0.0);
    let button = |pos, pressed| vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }];
    w.go(middle);
    w.frame(button(middle, true));
    (1..=5).for_each(|i| w.go(middle + vec2(20.0 * i as f32, 0.0)));
    w.frame(button(middle + vec2(100.0, 0.0), false));
    w.look("moved");
    assert!(w.app.ed.typing.is_none() && w.app.ed.p.clip(1).unwrap().get(Param::X, 0.0) > at + 0.05);
    let mut w = window(|c| c.kind = Kind::Text(Emoji::style("🎈")));
    let middle = w.on(0.5, 0.5);
    (0..2).for_each(|_| w.tap(middle));
    assert!(w.app.ed.typing.is_none());
}

/// The tutorial has selected it already, so the first of the two clicks puts the cursor there.
#[test]
fn a_double_click_on_a_selected_text() {
    let mut w = window(|_| {});
    let end = w.on(0.97, 0.3);
    w.tap(end);
    (0..2).for_each(|_| w.click_at(end, PointerButton::Primary));
    w.write("you");
    assert_eq!(w.says(), "Hello you");
}

#[test]
fn a_wrong_word_is_corrected_with_a_right_click() {
    let mut w = window(|c| c.write("Hello bazzar and more words".into()));
    w.app.ed.sel = [1].into();
    w.look("details");
    let field = crate::ui::tutorial::find(&w.ctx, "words").unwrap();
    let on = |x: f32| field.min + vec2(x, 12.0);
    w.click_at(on(20.0), PointerButton::Secondary);
    w.look("a right word");
    assert!(w.find(t!("Add to my words")).is_none(), "no menu where nothing is wrong");
    w.click_at(on(55.0), PointerButton::Secondary);
    w.look("suggestions");
    w.click("bazar");
    assert_eq!((w.says(), w.app.ed.steps().1), ("Hello bazar and more words".into(), 1));
    w.app.ed.undo();
    w.click_at(on(55.0), PointerButton::Secondary);
    w.look("suggestions");
    w.click(t!("Add to my words"));
    w.look("added");
    assert_eq!((w.says(), &w.app.ed.settings.words[..]), ("Hello bazzar and more words".into(), "bazzar"));
    w.click_at(on(55.0), PointerButton::Secondary);
    w.look("a word of mine");
    assert!(w.find(t!("Add to my words")).is_none());
}

#[test]
fn the_mouse_finds_the_letters_of_a_round_text() {
    let mut w = window(|c| {
        let Kind::Text(s) = &mut c.kind else { return };
        (s.text, s.bend) = ("abcdefghijklmnopqrst".into(), 1.0);
    });
    let p = w.app.ed.p.clone();
    let places = w.app.ed.renderer.places(&p, p.clip(1).unwrap());
    let first = w.on(0.5, 0.03);
    w.tap(first);
    for n in [3, 9, 16] {
        let c = places[n];
        let at = w.on((c.head[0] + c.foot[0]) / 2.0, (c.head[1] + c.foot[1]) / 2.0);
        w.tap(at);
        w.write("!");
        let mut hoped = "abcdefghijklmnopqrst".to_string();
        hoped.insert(n, '!');
        assert_eq!(w.says(), hoped);
        w.with(Key::Backspace, Modifiers::NONE);
        // it has grown and shrunk again, and the cursor stays out of the next one's way
        (0..12).for_each(|_| w.frame(vec![]));
    }
}

#[test]
fn arrows_in_a_column_go_where_they_point() {
    let mut w = window(|c| {
        let Kind::Text(s) = &mut c.kind else { return };
        (s.text, s.flow) = ("ab\ncd".into(), Flow::Down);
    });
    let first = w.on(0.2, 0.02);
    w.tap(first);
    w.tap(first);
    w.with(Key::ArrowDown, Modifiers::NONE);
    w.write("1");
    assert_eq!(w.says(), "a1b\ncd");
    w.with(Key::ArrowUp, Modifiers::NONE);
    w.with(Key::ArrowRight, Modifiers::NONE);
    w.write("2");
    assert_eq!(w.says(), "a1b\nc2d");
}

impl Walk {
    /// the parts of the text and their colours
    fn colours(&self) -> Vec<(String, [u8; 4])> {
        let Kind::Text(s) = &self.app.ed.p.clip(1).unwrap().kind else { panic!() };
        s.parts.iter().filter_map(|p| Some((s.text[p.at.clone()].to_string(), p.own.color?))).collect()
    }
    /// clicks on the nth of the ready colours
    fn swatch(&mut self, n: usize) {
        let row = crate::ui::tutorial::find(&self.ctx, "text_colour").unwrap();
        self.click_at(row.left_center() + vec2(11.0 + 26.0 * n as f32, 0.0), PointerButton::Primary);
        self.look("a colour");
    }
}

/// high enough to have all of the details in sight
fn high_window() -> Walk {
    let mut w = window(|_| {});
    w.size.y = 1500.0;
    w.look("high");
    w
}

const YELLOW: [u8; 4] = [255, 222, 60, 255];

#[test]
fn a_word_gets_its_own_colour() {
    let mut w = high_window();
    let end = w.on(0.97, 0.3);
    w.tap(end);
    assert!(w.find(t!("Select a word to change only that one")).is_some());
    (0..2).for_each(|_| w.click_at(end, PointerButton::Primary));
    w.look("a word");
    let only = "Only for “world”";
    assert!(w.find(only).is_some(), "{:?}", w.now);
    w.swatch(2);
    assert_eq!(w.colours(), [("world".into(), YELLOW)]);
    assert!(w.app.ed.typing.is_none() && w.find(only).is_some(), "the word stays chosen");
    w.swatch(3);
    assert_eq!((w.colours().len(), w.app.ed.steps().1), (1, 2));
    w.app.ed.undo();
    assert_eq!(w.colours(), [("world".into(), YELLOW)]);

    // a click beside it lets go of the word, and then everything is meant again
    let begin = w.on(0.1, 0.3);
    w.look("again");
    w.tap(begin);
    w.key(Key::Escape);
    assert!(w.find(only).is_none() && w.app.ed.sel.len() == 1);
    w.swatch(4);
    let Kind::Text(s) = &w.app.ed.p.clip(1).unwrap().kind else { panic!() };
    assert_eq!((s.parts.len(), s.color), (0, [70, 150, 230, 255]));
}

#[test]
fn a_part_goes_with_its_word_through_the_field() {
    let mut w = high_window();
    w.app.ed.sel = [1].into();
    w.look("details");
    let field = crate::ui::tutorial::find(&w.ctx, "words").unwrap();
    let (shift, ctrl) = (Modifiers { shift: true, ..Default::default() }, Modifiers { ctrl: true, command: true, ..Default::default() });
    w.click_at(field.min + vec2(200.0, 12.0), PointerButton::Primary);
    (0..5).for_each(|_| w.with(Key::ArrowLeft, shift));
    w.swatch(2);
    assert_eq!(w.colours(), [("world".into(), YELLOW)]);
    w.click_at(field.min + vec2(200.0, 12.0), PointerButton::Primary);
    w.write("s");
    assert_eq!(w.colours(), [("worlds".into(), YELLOW)]);
    (0..30).for_each(|_| w.frame(vec![]));
    w.with(Key::Backspace, ctrl);
    assert_eq!((w.says(), w.colours()), ("Hello ".into(), vec![]));
    w.with(Key::Z, ctrl);
    assert_eq!((w.says(), w.colours()), ("Hello worlds".into(), vec![("worlds".into(), YELLOW)]), "the field gives it back");
    // everything is the same as nothing
    w.with(Key::A, ctrl);
    w.swatch(3);
    let Kind::Text(s) = &w.app.ed.p.clip(1).unwrap().kind else { panic!() };
    assert_eq!((s.parts.len(), s.color), (0, [208, 48, 44, 255]));
}

#[test]
fn a_column_keeps_its_upper_end_while_it_gets_longer() {
    for (align, y) in [(-1, 0.0), (1, 1.0)] {
        let mut w = window(|c| {
            let Kind::Text(s) = &mut c.kind else { return };
            (s.text, s.flow, s.align) = ("abc".into(), Flow::Down, align);
        });
        let middle = w.on(0.5, 0.5);
        w.tap(middle);
        w.tap(middle);
        let before = w.on(0.5, y);
        w.write("d");
        w.write("e");
        assert_eq!(w.says().len(), 5);
        let after = w.on(0.5, y);
        assert!((after - before).length() < 1.5, "{align}: {before:?} {after:?}");
        assert!((w.on(0.5, 1.0 - y) - before).length() > 60.0);
    }
}
