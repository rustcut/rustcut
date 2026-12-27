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

            // cleaning up: everything is marked first, and one of it is kept
            w.click(crate::lang::text_in("transcript", "Clean up"));
            w.look("clean up");
            let places =
                |w: &Walk| (1..9).find(|n| w.find(&if *n == 1 { t!("Cut 1 place").into() } else { tf!("Cut {n} places") }).is_some());
            assert_eq!(places(&w), Some(4), "the sentence, the pause after it, and two um: {:?}", w.now);
            w.click_word("um,");
            w.look("one is kept");
            assert_eq!(places(&w), Some(3));
            w.click_word("like");
            w.look("one more");
            assert_eq!(places(&w), Some(4));
            w.click(&tf!("Cut {n} places", n = 4));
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
fn three_hours_of_text_are_laid_out_once() {
    let mut p = crate::model::talk_tests::long();
    p.media[0].path = "talk.mp4".into();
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
