//! Finding highlights from the command to the clips, in the whole window.
use super::*;
use crate::media::made_up::{talk, wav};
use std::time::{Duration, Instant};

fn recording(d: &std::path::Path) -> Project {
    let (sound, film) = (d.join("a.wav"), d.join("stream.mp4"));
    wav(&sound, &talk(240, 7, &[(60.0, 63.0, 14.0, false), (170.0, 174.0, 12.0, false)]));
    let picture = "testsrc2=s=320x180:r=10:d=240,format=yuv420p";
    make(&["-f", "lavfi", "-i", picture, "-i", sound.to_str().unwrap(), "-c:a", "aac"], &film);
    let mut p = Project::default();
    p.media.push(Media { id: 5, ..crate::media::probe(&film).unwrap() });
    p.next_id = 6;
    p
}

impl Walk {
    fn until(&mut self, what: &str) {
        let start = Instant::now();
        while !self.now.iter().any(|n| n.0.contains(what)) {
            assert!(start.elapsed().as_secs() < 90, "there is no {what}: {:?}", self.now.iter().map(|n| &n.0).collect::<Vec<_>>());
            std::thread::sleep(Duration::from_millis(20));
            self.look("highlights");
        }
    }
    pub(super) fn shows(&self, what: &str) -> bool {
        self.now.iter().any(|n| n.0.contains(what))
    }
    pub(super) fn english(p: Project, size: egui::Vec2) -> Walk {
        let mut w = Walk::new(p, size);
        w.app.ed.settings.language = "en".into();
        w.app.ed.speak();
        w
    }
}

#[test]
fn highlights_from_the_command_to_the_clips() {
    let d = dir("highlightwalk");
    let p = recording(&d);
    for size in [vec2(1600.0, 900.0), vec2(1100.0, 650.0)] {
        let mut w = Walk::english(p.clone(), size);
        // the only file there is
        w.app.ed.act(Action::FindHighlights);
        w.until("2 chosen");
        w.click("One after another");
        w.look("after");
        let clips = |w: &Walk| w.app.ed.p.tracks.iter().flat_map(|t| &t.clips).cloned().collect::<Vec<_>>();
        let parts: Vec<(f64, f64)> = clips(&w).iter().map(|c| c.part(w.app.ed.p.fps)).collect();
        assert!(parts.len() == 2 && parts[0].0 < 60.0 && parts[0].1 > 63.0 && parts[1].0 < 170.0 && parts[1].1 > 174.0, "{parts:?}");
        assert!(!w.shows("2 chosen") && w.app.ed.steps().1 == 1, "the window is gone and it is one step");
        w.app.ed.act(Action::Undo);
        assert_eq!((clips(&w).len(), w.app.ed.p.media.len()), (0, 1));

        // again, without listening once more: as upright timelines
        w.app.ed.act(Action::FindHighlights);
        w.look("again");
        w.look("again");
        assert!(w.shows("2 chosen"));
        w.click("Upright 9:16");
        w.look("upright");
        w.click("A timeline each");
        w.look("after");
        let ed = &w.app.ed;
        let lines: Vec<&str> = ed.p.media.iter().filter(|m| m.is_line()).map(|m| m.name.as_str()).collect();
        assert_eq!((lines, ed.p.w, ed.p.h, clips(&w).len()), (vec!["Main", "Highlight 1", "Highlight 2"], 1080, 1920, 1));
        assert!(clips(&w)[0].get(Param::Scale, 0.0) > 3.0, "it fills the canvas");
        w.app.ed.act(Action::Undo);
        assert_eq!((w.app.ed.p.media.len(), w.app.ed.p.w, clips(&w).len()), (1, 1920, 0), "one step takes all of it back");

        // Space plays it here and not the timeline, and Escape ends both
        w.app.ed.act(Action::FindHighlights);
        w.until("2 chosen");
        w.key(Key::Space);
        let start = Instant::now();
        while !w.app.ed.highlights.plays() {
            assert!(start.elapsed().as_secs() < 60, "its sound never comes");
            std::thread::sleep(Duration::from_millis(20));
            w.look("playing");
        }
        assert_eq!(w.app.ed.rate, 0.0);
        w.key(Key::Escape);
        w.look("closed");
        assert!(!w.app.ed.highlights.plays() && !w.shows("2 chosen"));

        // its end is pulled: the mouse says where that is, above the line with the times
        w.app.ed.act(Action::FindHighlights);
        w.until("2 chosen");
        let (times, y) = w.now.iter().filter(|n| n.0.contains(" to ")).map(|n| (n.0.clone(), n.1.center())).next_back().unwrap();
        let mut ends = vec![];
        for x in (0..size.x as i32).step_by(4) {
            w.go(pos2(x as f32, y.y - 41.0));
            if w.cursor == egui::CursorIcon::ResizeHorizontal {
                ends.push(w.mouse);
            }
        }
        let end = *ends.last().expect("nothing can be pulled");
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        w.go(end);
        w.frame(vec![button(end, true)]);
        for i in 1..=10 {
            w.go(end + vec2(i as f32 * 6.0, 0.0));
        }
        w.frame(vec![button(end + vec2(60.0, 0.0), false)]);
        w.look("pulled");
        assert!(!w.shows(&times), "{times} is as it was");
        w.key(Key::Escape);
        let ed = &mut w.app.ed;
        let (kind, c) = ed.edit().clip_from(5, 0).unwrap();
        let id = c.id;
        ed.edit().place(kind, c);
        ed.edit().set_speed(id, 2.0);
        ed.sel = [id].into();
        ed.act(Action::FindHighlights);
        w.until("2 chosen");
        w.click("Only markers");
        let marks: Vec<(i64, i64)> = w.app.ed.p.clip(id).unwrap().marks.iter().map(|m| (m.t, m.len)).collect();
        let second = w.app.ed.p.fps.f64();
        assert!(marks.len() == 2 && (marks[0].0 as f64) < 30.0 * second && ((marks[0].0 + marks[0].1) as f64) > 31.5 * second, "{marks:?}");

        // the file is gone, and then the project
        w.app.ed.edit().media[0].path = d.join("none.mp4");
        w.app.ed.act(Action::FindHighlights);
        for _ in 0..50 {
            std::thread::sleep(Duration::from_millis(10));
            w.look("gone");
        }
        assert!(!w.shows("2 chosen") && !w.shows("Cancel"));
        w.app.ed.replace_project(Project::default(), None);
        w.app.ed.act(Action::FindHighlights);
        w.look("nothing there");
        assert!(w.shows("Select a long recording first"));
    }
    clear(&d);
}
