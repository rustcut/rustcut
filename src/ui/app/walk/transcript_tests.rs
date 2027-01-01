//! The transcript from the click to the cut, in the whole window: the keys must reach the text and not the timeline.
use super::*;
use crate::ui::transcript::{find_word, layout};

/// ten seconds without a file: the words are known already
fn film() -> Project {
    let mut p = Project::default();
    let text = "Um, now we saw the plank. | Now we saw the plank and, um, paint it. I like it.";
    let (mut at, mut words) = (500, vec![]);
    for w in text.split(' ') {
        if w == "|" {
            at += 1600;
            continue;
        }
        words.push(Said { text: w.into(), start: at, end: at + 200, sure: if w == "plank" { 20 } else { 95 } });
        at += 300;
    }
    p.media.push(Media {
        id: 9,
        path: "talk.mp4".into(),
        name: "talk.mp4".into(),
        dur: 10.0,
        video: true,
        audio: true,
        w: 640,
        h: 360,
        fps: 30.0,
        talks: vec![Talk { words: Arc::new(words), ..Default::default() }],
        ..Default::default()
    });
    p.tracks[0].clips = vec![Clip::new(1, Kind::Media(9), 0, 300)];
    p.next_id = 20;
    p
}

fn said(w: &Walk) -> String {
    let t = w.app.ed.p.transcript();
    let words = t.words.iter().filter(|x| x.gone.is_none()).map(|x| w.app.ed.p.word(x.word).unwrap().text.clone());
    words.collect::<Vec<_>>().join(" ")
}

impl Walk {
    fn hit(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }]);
        }
        self.frame(vec![]);
    }
    fn word(&mut self, text: &str) -> Pos2 {
        self.look("the word");
        find_word(&self.app.ed, text).unwrap_or_else(|| panic!("there is no {text}"))
    }
    fn click_word(&mut self, text: &str) {
        let at = self.word(text);
        // two clicks one after the other are not a double click
        self.time += 1.0;
        self.click_at(at, PointerButton::Primary);
    }
}

#[test]
fn words_are_cut_in_the_window() {
    const ALL: &str = "Um, now we saw the plank. Now we saw the plank and, um, paint it. I like it.";
    for code in ["en", "ru"] {
        for size in [vec2(1600.0, 900.0), vec2(1280.0, 720.0)] {
            let mut w = Walk::new(film(), size);
            w.app.ed.settings.language = code.into();
            w.app.ed.speak();
            w.app.ed.sel = [1].into();
            w.hit(Key::T, Modifiers::ALT);
            w.look("transcript");
            assert!(w.app.space.is_in_front(Panel::Transcript));

            // a click goes there, Shift and the arrows select, Delete cuts these words and not the selected clip
            w.click_word("paint");
            assert_eq!(w.app.ed.head(), (13 * 300 + 500 + 1600) * 30 / 1000);
            w.hit(Key::ArrowRight, Modifiers::SHIFT);
            w.hit(Key::Delete, Modifiers::NONE);
            assert_eq!(said(&w), ALL.replace("paint it. ", ""));
            assert_eq!((w.app.ed.p.tracks[0].clips.len(), w.app.ed.steps().1), (2, 1), "one step");
            assert_eq!(w.app.ed.steps().0.last().unwrap().contains("paint it."), true);
            let before = w.app.ed.p.end();
            // the cursor is where the words were: the next one goes, then the one before
            w.hit(Key::Delete, Modifiers::NONE);
            assert_eq!(said(&w), ALL.replace("paint it. I ", ""));
            w.hit(Key::Backspace, Modifiers::NONE);
            assert_eq!(said(&w), ALL.replace("um, paint it. I ", ""));
            assert!(w.app.ed.p.end() < before);
            w.hit(Key::Z, Modifiers::COMMAND);
            w.hit(Key::Z, Modifiers::COMMAND);
            w.hit(Key::Z, Modifiers::COMMAND);
            assert_eq!((said(&w), w.app.ed.p.tracks[0].clips.len(), w.app.ed.can_undo()), (ALL.into(), 1, false));

            // with the mouse, and back with a click on what is crossed out
            let (a, b) = (w.word("Now"), w.word("and,"));
            w.go(a);
            let button =
                |pos, pressed| vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }];
            w.frame(button(a, true));
            w.go(a.lerp(b, 0.5));
            w.go(b);
            w.frame(button(b, false));
            w.look("selected");
            w.click(t!("Cut out"));
            w.look("cut");
            assert_eq!(said(&w), "Um, now we saw the plank. um, paint it. I like it.");
            w.click_word("Now");
            assert_eq!((said(&w), w.app.ed.p.tracks[0].clips.len()), (ALL.into(), 1));

            // a word that was misheard
            let at = w.word("saw");
            w.time += 1.0;
            w.click_at(at, PointerButton::Primary);
            w.click_at(at, PointerButton::Primary);
            w.look("typing");
            assert!(w.ctx.text_edit_focused());
            w.frame(vec![Event::Text("sawed".into())]);
            w.hit(Key::Enter, Modifiers::NONE);
            w.look("typed");
            assert_eq!((said(&w), w.app.ed.p.tracks[0].clips.len()), (ALL.replacen("saw", "sawed", 1), 1));
            w.app.ed.undo();

            // a beep over a word, and away again
            let beeps = |w: &Walk| w.app.ed.p.media[0].hidden(0, Channel::Both).len();
            w.click_word("paint");
            w.look("a word");
            w.click(t!("Beep"));
            w.look("beeped");
            assert_eq!((beeps(&w), said(&w)), (1, ALL.into()));
            w.click(t!("Remove beep"));
            w.look("not any more");
            assert_eq!(beeps(&w), 0);
            w.app.ed.act(Action::Beep);
            w.look("by its command");
            assert_eq!(beeps(&w), 1);
            (0..3).for_each(|_| w.app.ed.undo());

            // cleaning up: everything is marked first, and one of it is kept
            w.click(crate::lang::text_in("transcript", "Clean up"));
            w.look("clean up");
            let places =
                |w: &Walk| (1..9).find(|n| w.find(&if *n == 1 { t!("Cut 1 place").into() } else { tf!("Cut {n} places") }).is_some());
            assert_eq!(
                places(&w),
                Some(3),
                "the sentence and two um. The file is missing, so nobody knows whether the pause is quiet: {:?}",
                w.now
            );
            w.click_word("um,");
            w.look("one is kept");
            assert_eq!(places(&w), Some(2));
            w.click_word("like");
            w.look("one more");
            assert_eq!(places(&w), Some(3));
            w.click(&tf!("Cut {n} places", n = 3));
            w.look("cleaned");
            assert_eq!(said(&w), "Now we saw the plank and, um, paint it. I it.");
            assert_eq!(w.app.ed.steps().1, w.app.ed.steps().0.len() - 1);
            w.app.ed.undo();
            assert_eq!(said(&w), ALL);
            if code == "ru" {
                let ours = ["saw", "plank", "talk", "paint", "transcript"];
                let left: Vec<_> = w.english.keys().filter(|t| !ours.iter().any(|o| t.contains(o))).collect();
                assert!(left.is_empty(), "{left:?}");
            }
            let cut: Vec<_> = w.cut.iter().filter(|c| !c.0.contains("talk.mp4")).collect();
            assert!(cut.is_empty(), "{cut:?}");
        }
    }
}

#[test]
fn delete_never_reaches_the_timeline() {
    let button = |pos, button, pressed| Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE };
    let fresh = || {
        let mut w = Walk::new(film(), vec2(1600.0, 900.0));
        w.app.ed.sel = [1].into();
        w.hit(Key::T, Modifiers::ALT);
        w.look("transcript");
        w
    };
    let count = |w: &Walk| (said(w).split(' ').count(), w.app.ed.p.tracks[0].clips.len());
    let all = count(&fresh());
    // pressed and let go in one picture
    let mut w = fresh();
    let at = w.word("paint");
    w.frame(vec![Event::PointerMoved(at)]);
    w.frame(vec![button(at, PointerButton::Primary, true), button(at, PointerButton::Primary, false)]);
    w.hit(Key::Delete, Modifiers::NONE);
    assert_eq!((count(&w), said(&w).contains("paint")), ((all.0 - 1, 2), false));
    // while the menu of a word is open
    let mut w = fresh();
    let at = w.word("paint");
    w.click_at(at, PointerButton::Secondary);
    w.look("menu of a word");
    assert!(w.find(t!("Correct the word")).is_some());
    w.hit(Key::Delete, Modifiers::NONE);
    assert_eq!((count(&w), said(&w).contains("paint")), ((all.0 - 1, 2), false));
    w.look("after it");
    assert!(w.find(t!("Correct the word")).is_none());
    // and right after something was chosen in it
    let at = w.word("like");
    w.click_at(at, PointerButton::Secondary);
    w.look("menu of a word");
    w.click(t!("Cut out"));
    w.hit(Key::Delete, Modifiers::NONE);
    assert!(count(&w).1 >= 2, "the clips are still there");
    // below the text there is no word, and nothing is chosen
    let mut w = fresh();
    let below = w.word("like") + vec2(0.0, 150.0);
    w.click_at(below, PointerButton::Primary);
    assert_eq!(w.app.ed.head(), 0);
    w.hit(Key::Delete, Modifiers::NONE);
    w.hit(Key::Backspace, Modifiers::NONE);
    assert_eq!(count(&w), all);
}

#[test]
fn words_of_somebody_else_are_shown_before_they_go() {
    let mut p = film();
    let words = Arc::new(vec![Said { text: "never".into(), start: 1000, end: 1400, sure: 90 }]);
    let guest =
        Media { id: 10, video: false, path: "guest.wav".into(), talks: vec![Talk { words, ..Default::default() }], ..p.media[0].clone() };
    p.media.push(guest);
    p.tracks[1].clips = vec![Clip::new(2, Kind::Media(10), 0, 300)];
    let mut w = Walk::new(p, vec2(1600.0, 900.0));
    w.hit(Key::T, Modifiers::ALT);
    w.look("transcript");
    let red = |w: &Walk| w.now.iter().any(|n| n.0.contains(t!("and 1 of someone else")));
    w.click_word("paint");
    w.look("nobody else");
    assert!(!red(&w));
    w.click_word("we");
    w.look("somebody else");
    assert!(red(&w), "{:?}", w.now);
    // cleaning up leaves out what somebody else speaks over
    w.click(crate::lang::text_in("transcript", "Clean up"));
    w.look("clean up");
    assert!(!red(&w));
}

#[test]
fn three_hours_of_text_are_laid_out_once() {
    let mut p = crate::model::talk_tests::long();
    (p.media[0].path, p.media[0].name) = ("talk.mp4".into(), "talk.mp4".into());
    let mut w = Walk::new(p, vec2(1600.0, 900.0));
    let frames = |w: &mut Walk| {
        let start = std::time::Instant::now();
        for i in 0..60 {
            w.app.ed.seek(i * 1000);
            w.go(pos2(100.0 + i as f32, 200.0 + i as f32));
        }
        start.elapsed() / 60
    };
    let without = frames(&mut w);
    let start = std::time::Instant::now();
    w.hit(Key::T, Modifiers::ALT);
    let first = start.elapsed();
    let was = layout(&w.app.ed);
    assert!(was != 0);
    println!("{first:?} to open it, {:?} for a picture after that, {without:?} without it", frames(&mut w));
    assert_eq!(layout(&w.app.ed), was, "nothing has changed");
    w.app.ed.edit().tracks[0].volume = 0.5;
    let start = std::time::Instant::now();
    w.look("another project");
    println!("{:?} after a change", start.elapsed());
    assert!(layout(&w.app.ed) != 0);
}

#[test]
fn a_sentence_is_dragged_to_another_place() {
    const ALL: &str = "Um, now we saw the plank. Now we saw the plank and, um, paint it. I like it.";
    const NEW: &str = "I like it. Um, now we saw the plank. Now we saw the plank and, um, paint it.";
    let button = |pos, pressed| vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }];
    let mut w = Walk::new(film(), vec2(1600.0, 900.0));
    w.hit(Key::T, Modifiers::ALT);
    let choose = |w: &mut Walk| {
        w.click_word("I");
        w.hit(Key::ArrowRight, Modifiers::SHIFT);
        w.hit(Key::ArrowRight, Modifiers::SHIFT);
        w.word("like")
    };
    let drag = |w: &mut Walk, from: Pos2, to: Pos2| {
        w.time += 1.0;
        w.go(from);
        w.frame(button(from, true));
        w.go(from.lerp(to, 0.5));
        w.go(to);
    };
    let from = choose(&mut w);
    let to = w.word("Um,") - vec2(4.0, 0.0);
    drag(&mut w, from, to);
    w.hit(Key::Escape, Modifiers::NONE);
    w.frame(button(to, false));
    w.look("given up");
    assert_eq!((said(&w), w.app.ed.can_undo()), (ALL.into(), false));

    drag(&mut w, from, to);
    w.frame(button(to, false));
    w.look("moved");
    assert_eq!((said(&w), w.app.ed.steps().1, w.app.ed.p.end()), (NEW.into(), 1, 300));
    // it is still selected, so this takes it and not what is there now
    w.hit(Key::Delete, Modifiers::NONE);
    assert_eq!(said(&w), NEW.replace("I like it. ", ""));
    w.app.ed.undo();
    w.app.ed.undo();
    assert_eq!((said(&w), w.app.ed.p.tracks[0].clips.len()), (ALL.into(), 1));

    choose(&mut w);
    w.frame(vec![Event::Cut]);
    w.look("cut");
    assert_eq!(said(&w), ALL.replace(" I like it.", ""));
    w.click_word("Um,");
    w.frame(vec![Event::Paste("I like it.".into())]);
    w.look("pasted");
    assert_eq!((said(&w), w.app.ed.p.end()), (NEW.into(), 300));
    w.app.ed.undo();
    assert_eq!(said(&w), ALL.replace(" I like it.", ""));
    // and once more somewhere else
    w.click_word("Now");
    w.frame(vec![Event::Paste("I like it.".into())]);
    w.look("pasted again");
    assert_eq!(said(&w), "Um, now we saw the plank. I like it. Now we saw the plank and, um, paint it.");
    assert_eq!(w.app.ed.p.tracks.iter().filter(|t| !t.clips.is_empty()).count(), 1, "it is no title");
}

#[test]
fn a_corrected_word_is_always_written_like_that() {
    let mut p = film();
    let cue = Cue { start: 0, end: 2000, text: "we saw\nthe plank, yes".into(), said: vec![] };
    let like = Clip::new(0, Kind::Text(TextStyle::default()), 0, 1);
    p.add_captions("Captions", vec![cue], 0, &like);
    let mut w = Walk::new(p, vec2(1600.0, 900.0));
    let caption = |w: &Walk| w.app.ed.p.captions("Captions")[0].text.clone();
    w.hit(Key::T, Modifiers::ALT);
    let at = w.word("plank");
    w.time += 1.0;
    w.click_at(at, PointerButton::Primary);
    w.click_at(at, PointerButton::Primary);
    w.look("typing");
    w.frame(vec![Event::Text("Planck".into())]);
    w.hit(Key::Enter, Modifiers::NONE);
    w.look("typed");
    assert!(said(&w).contains("the plank. Now we saw the Planck and"), "{}", said(&w));
    w.click(t!("Always write it like this"));
    w.look("everywhere");
    assert!(said(&w).contains("the Planck. Now we saw the Planck and"), "{}", said(&w));
    assert_eq!(caption(&w), "we saw\nthe Planck, yes");
    assert_eq!(w.app.ed.settings.words, "plank = Planck");
    assert!(w.find(t!("Always write it like this")).is_none());
    w.app.ed.undo();
    assert!(said(&w).contains("the plank. Now we saw the Planck and"), "one step for all of them");
    assert_eq!(caption(&w), "we saw\nthe plank, yes");
}

#[test]
fn jumps_are_hidden_with_one_switch() {
    for (code, wide) in [("en", 1600.0), ("ru", 1600.0), ("ru", 1100.0)] {
        let mut w = Walk::new(film(), vec2(wide, 800.0));
        w.app.ed.settings.language = code.into();
        w.app.ed.speak();
        w.hit(Key::T, Modifiers::ALT);
        w.look("transcript");
        let hide = t!("Hide the jumps");
        assert!(w.find(hide).is_none(), "nothing jumps yet");
        let morphs = |w: &Walk| {
            let clips = w.app.ed.p.tracks[0].clips.iter();
            clips.map(|c| c.trans.as_ref().is_some_and(|t| t.morphs() && t.len == 12)).collect::<Vec<_>>()
        };
        w.click_word("and,");
        w.hit(Key::Delete, Modifiers::NONE);
        w.click_word("I");
        w.look("the cuts are there");
        assert_eq!(morphs(&w), [false, false]);
        w.app.ed.transcript = Default::default();
        w.look("nothing is chosen");
        let steps = w.app.ed.steps().1;
        w.click(hide);
        w.look("hidden");
        assert_eq!((morphs(&w), w.app.ed.steps().1), (vec![false, true], steps + 1), "one step");
        // the next one is hidden in the step that cuts it
        w.click_word("like");
        w.hit(Key::Delete, Modifiers::NONE);
        assert_eq!((morphs(&w), w.app.ed.steps().1), (vec![false, true, true], steps + 2));
        // and is gone with it, and the clip is whole again when its word comes back
        w.click_word("like");
        w.look("back");
        assert_eq!(morphs(&w), [false, true]);
        w.app.ed.undo();
        w.app.ed.undo();
        assert_eq!(morphs(&w), [false, true]);
        w.app.ed.undo();
        assert_eq!((morphs(&w), w.app.ed.p.hide_jumps), (vec![false, false], false));
        w.app.ed.redo();
        w.app.ed.transcript = Default::default();
        w.look("once more");
        w.click(hide);
        w.look("they jump again");
        assert_eq!((morphs(&w), w.app.ed.p.hide_jumps), (vec![false, false], false));

        // one of them by its command
        w.app.ed.sel = w.app.ed.p.tracks[0].clips.iter().map(|c| c.id).collect();
        w.app.ed.act(Action::HideJump);
        w.look("by the command");
        assert_eq!((morphs(&w), w.app.ed.p.hide_jumps), (vec![false, true], false));
    }
}
