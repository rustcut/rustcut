//! Adding a sound to a transition, from the details to the timeline, in the whole window.
use super::*;
use crate::audio::{MADE_SOUNDS, traits, write_to};
use std::time::{Duration, Instant};

fn until(w: &mut Walk, what: &str) {
    let start = Instant::now();
    while !w.now.iter().any(|n| n.0.contains(what)) {
        assert!(start.elapsed().as_secs() < 90, "there is no {what}: {:?}", w.now.iter().map(|n| &n.0).collect::<Vec<_>>());
        std::thread::sleep(Duration::from_millis(20));
        w.look("fitting");
    }
}

#[test]
fn a_sound_for_a_transition_is_heard_and_stays() {
    let d = dir("fittingwalk");
    let f = d.join("a.mp4");
    make(&["-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=8,format=yuv420p"], &f);
    let mut p = Project { magnetic: false, ..Default::default() };
    p.media.push(Media { id: 50, ..crate::media::probe(&f).unwrap() });
    // one of somebody's own, and something that is no effect
    write_to(&MADE_SOUNDS[0].samples(), &d.join("my swoosh.wav")).unwrap();
    make(&["-f", "lavfi", "-i", "sine=440:d=9"], &d.join("tone.wav"));
    for (id, name) in [(51, "my swoosh.wav"), (52, "tone.wav")] {
        p.media.push(Media { id, ..crate::media::probe(&d.join(name)).unwrap() });
    }
    for id in [1, 2] {
        p.tracks[0].clips.push(Clip { src_in: 2.0, muted: true, ..Clip::new(id, Kind::Media(50), (id as i64 - 1) * 90, 90) });
    }
    p.tracks[0].clips[1].trans = Some(Trans::new("to_push", 20));
    p.next_id = 60;
    for size in [vec2(1600.0, 900.0), vec2(1100.0, 650.0)] {
        let mut w = Walk::new(p.clone(), size);
        w.app.ed.settings.language = "en".into();
        w.app.ed.speak();
        w.app.ed.path = Some(d.join("p.rustcut"));
        w.app.ed.sel = [2].into();
        w.app.ed.act(Action::FitSound);
        until(&mut w, "Deep whoosh");
        until(&mut w, "In this project");
        // the last ones are those of the window, the library lies under it
        let place = |w: &Walk, name: &str| w.now.iter().rfind(|n| n.0 == name).map(|n| n.1).unwrap();
        let own = place(&w, "my swoosh.wav");
        assert!(own.top() < place(&w, "Whoosh").top());
        assert_eq!(w.now.iter().filter(|n| n.0 == "In this project").count(), 1, "the tone is no whoosh");

        // heard with the picture, and nothing changes
        w.click_at(own.left_center() - vec2(104.0, -8.0), PointerButton::Primary);
        let start = Instant::now();
        while w.app.ed.rate == 0.0 {
            assert!(start.elapsed().as_secs() < 60, "it never plays");
            std::thread::sleep(Duration::from_millis(10));
            w.look("playing");
        }
        let heard = w.app.ed.heard();
        let base = w.app.ed.p.clone();
        assert!(heard.tracks.iter().flat_map(|t| &t.clips).count() == 3 && base.tracks.iter().flat_map(|t| &t.clips).count() == 2);
        assert_eq!(w.app.ed.steps().1, 0);

        w.click_at(place(&w, "my swoosh.wav").center(), PointerButton::Primary);
        until(&mut w, "its loudest moment");
        assert_eq!(w.app.ed.rate, 0.0);
        let q = w.app.ed.p.clone();
        let c = q.tracks.iter().filter(|t| t.kind == TrackKind::Audio).flat_map(|t| &t.clips).next().unwrap();
        let t = traits(&MADE_SOUNDS[0].samples()).unwrap();
        let peak = c.start as f64 + c.frame_at(t.peak, q.fps).unwrap();
        let at = q.moments(2)[0].at;
        assert!((peak - at as f64).abs() < 1e-6 && (at - 90).abs() < 3, "{peak} {at}");
        assert!(c.group.is_some() && c.group == q.clip(2).unwrap().group && q.media.len() == 3);
        assert_eq!((q.clip(1).unwrap(), w.app.ed.steps().1), (p.clip(1).unwrap(), 1));
        w.app.ed.act(Action::Undo);
        assert!(w.app.ed.p.tracks == p.tracks);

        // one of ours is copied to the project
        w.app.ed.act(Action::FitSound);
        w.look("again");
        w.click_at(place(&w, "Hit").center(), PointerButton::Primary);
        until(&mut w, "Deep hit");
        w.click_at(place(&w, "Deep hit").center(), PointerButton::Primary);
        let start = Instant::now();
        while w.app.ed.p.media.len() == 3 {
            assert!(start.elapsed().as_secs() < 60, "it never comes");
            std::thread::sleep(Duration::from_millis(10));
            w.look("coming");
        }
        let m = w.app.ed.p.media.last().unwrap().clone();
        assert!(m.path == d.join("Sounds/Deep hit.wav") && m.path.exists(), "{:?}", m.path);
    }
    clear(&d);
}
