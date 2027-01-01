//! Footage is found by words, from the switch to the timeline, in the whole window. The network of the tests knows colours.
use super::*;
use crate::media::coloured::{film, forget_seen};
use std::time::{Duration, Instant};

impl Walk {
    fn stay(&mut self, what: &str, mut is: impl FnMut(&Walk) -> bool) {
        let start = Instant::now();
        while !is(self) {
            assert!(start.elapsed().as_secs() < 60, "{what}: {:?}", self.now.iter().map(|n| &n.0).collect::<Vec<_>>());
            std::thread::sleep(Duration::from_millis(20));
            self.look("footage");
        }
    }
    fn drag(&mut self, from: Pos2, to: Pos2) {
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        self.go(from);
        self.frame(vec![button(from, true)]);
        (1..=10).for_each(|i| self.go(from + (to - from) * i as f32 / 10.0));
        self.frame(vec![button(to, false)]);
        self.look("dropped");
    }
}

#[test]
fn footage_is_found_by_words_from_the_switch_to_the_timeline() {
    let d = dir("footagewalk");
    let mut p = Project::default();
    for (id, name, colours) in [(5, "one.mp4", &["red", "green", "blue"][..]), (6, "two.mp4", &["green", "red"])] {
        p.media.push(Media { id, ..film(&d.join(name), colours) });
    }
    p.next_id = 7;
    for size in [vec2(1600.0, 900.0), vec2(1100.0, 650.0)] {
        let mut w = Walk::english(p.clone(), size);
        // the search offers it, with the words that were typed
        w.app.ed.act(Action::Search);
        w.look("search");
        w.frame(vec![Event::Text("something blue".into())]);
        w.look("search");
        w.click("Find moments by describing what is seen in them");
        w.look("set up");
        assert!(w.shows("Nothing of your footage leaves this computer") && w.app.ed.search.is_none());
        w.app.ed.settings.footage = true;
        w.stay("no answer", |w| w.shows("The closest there is"));
        w.stay("not done", |w| !w.shows("Looking through"));

        // a click opens it with its part marked
        let card = |w: &Walk, time: &str| w.find(time).unwrap_or_else(|| panic!("no {time}: {:?}", w.now)) - vec2(0.0, 50.0);
        w.stay("blue is not first", |w| w.find("0:06").is_some());
        let at = card(&w, "0:06");
        w.click_at(at, PointerButton::Primary);
        w.look("source");
        let (from, to) = w.app.ed.viewer.marks();
        assert_eq!((w.app.ed.source, from.map(f64::round), to.map(f64::round)), (Some(5), Some(6.0), Some(9.0)));
        assert!(w.app.ed.p.duration() == 0, "looking changes nothing");

        // and it is pulled to the timeline, which one undo takes back
        w.drag(at, pos2(size.x * 0.5, size.y * 0.85));
        let clips: Vec<Clip> = w.app.ed.p.tracks.iter().flat_map(|t| &t.clips).cloned().collect();
        assert_eq!((clips.len(), clips[0].part(w.app.ed.p.fps).0.round()), (1, 6.0), "{clips:?}");
        w.app.ed.act(Action::Undo);
        assert_eq!(w.app.ed.p.duration(), 0);

        // more like it: the other blue one does not exist, so it is some other colour and not itself
        w.app.ed.more_like(5, 1.0);
        w.stay("nothing like it", |w| w.shows("Like this picture") && w.find("0:03").is_some());
        assert_eq!(w.app.ed.footage_files()[0], "two.mp4", "the other red one comes first");

        // now that it is on, the search shows moments by itself
        w.app.ed.act(Action::Search);
        w.look("search");
        w.frame(vec![Event::Text("green please".into())]);
        w.stay("not in the search", |w| w.shows("Seen in your files, the closest there is") && w.shows(" to 0:0"));
        w.key(Key::Enter);
        w.look("source");
        assert!(w.app.ed.search.is_none() && w.app.ed.source.is_some());

        w.app.ed.settings.footage = false;
        w.app.ed.find_footage(None);
        w.look("off");
        assert!(w.shows("Nothing of your footage leaves this computer"));
    }
    p.media.iter().for_each(forget_seen);
    clear(&d);
}
