//! A rough cut from an empty timeline to one that is kept, in the whole window.
use super::*;
use std::time::{Duration, Instant};

fn until(w: &mut Walk, what: &str) {
    let start = Instant::now();
    while !w.now.iter().any(|n| n.0.contains(what)) {
        assert!(start.elapsed().as_secs() < 120, "there is no {what}: {:?}", w.now.iter().map(|n| &n.0).collect::<Vec<_>>());
        std::thread::sleep(Duration::from_millis(20));
        w.look("rough cut");
    }
}

#[test]
fn a_rough_cut_from_the_empty_player_to_the_one_that_is_kept() {
    let d = dir("roughwalk");
    let mut p = Project::default();
    for i in 0..3 {
        let f = d.join(format!("{i}.mp4"));
        let source = ["testsrc2", "mandelbrot", "testsrc"][i];
        make(&["-f", "lavfi", "-i", &format!("{source}=s=640x360:r=30,trim=end={},format=yuv420p", 8 + i), "-g", "15"], &f);
        p.media.push(Media { id: 10 + i as Id, ..crate::media::probe(&f).unwrap() });
    }
    // two beats a second, loud from second 6 on
    let f = d.join("song.wav");
    let hit = "aevalsrc='(0.1+0.7*gte(t,6))*sin(377*t)*exp(-14*mod(t,0.5))':d=20:s=48000";
    make(&["-f", "lavfi", "-i", hit], &f);
    p.media.push(Media { id: 20, ..crate::media::probe(&f).unwrap() });
    p.next_id = 30;
    for size in [vec2(1600.0, 900.0), vec2(1100.0, 650.0)] {
        let mut w = Walk::new(p.clone(), size);
        w.app.ed.settings.language = "en".into();
        w.app.ed.speak();
        w.look("empty");
        w.click("Make a rough cut");
        until(&mut w, "Mood");
        w.click("Hard");
        w.look("chosen");
        w.click("15 s");
        w.look("chosen");
        // the one of the window, the other one is behind it
        let at = w.now.iter().filter(|n| n.0 == "Make a rough cut").map(|n| n.1.center()).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
        w.click_at(at, PointerButton::Primary);
        until(&mut w, "Another one");
        let lines = |w: &Walk| w.app.ed.p.media.iter().filter(|m| m.is_line()).map(|m| m.name.clone()).collect::<Vec<_>>();
        assert_eq!(lines(&w), ["Main", "Rough cut 1"]);
        assert_eq!(w.app.ed.steps().1, 1, "one step");
        let q = w.app.ed.p.clone();
        let beats = q.beat_frames(&Default::default(), 1);
        let clips = &q.tracks[0].clips;
        assert!(clips.len() > 5 && clips[1..].iter().all(|c| beats.contains(&c.start)), "{beats:?}");

        w.click("Another one");
        until(&mut w, "Keep only this one");
        assert_eq!(lines(&w), ["Main", "Rough cut 1", "Rough cut 2"]);
        assert!(w.app.ed.p.tracks[0].clips != *clips);
        w.click("1");
        w.look("the first one");
        assert!(w.app.ed.p.tracks[0].clips == *clips);
        w.click("Keep only this one");
        w.look("kept");
        assert_eq!(lines(&w), ["Main", "Rough cut 1"]);
        for _ in 0..3 {
            w.app.ed.act(Action::Undo);
            w.look("undone");
        }
        assert!(w.app.ed.p.media.len() == 4 && w.app.ed.p.media[3].beats.at.is_empty(), "{:?}", lines(&w));
    }
    clear(&d);
}
