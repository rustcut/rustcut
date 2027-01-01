//! The export window with the mouse, from the button at the top to the file.
use super::*;
use crate::media::probe;
use std::path::Path;
use std::time::{Duration, Instant};

/// A wide video with a title, a second of it marked when asked.
fn wide(d: &Path, marked: bool) -> Project {
    let f = d.join("wide.mp4");
    make(&["-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=2,format=yuv420p", "-f", "lavfi", "-i", "sine=440:d=2"], &f);
    let mut p = Project { w: 320, h: 180, range: marked.then_some((10, 40)), ..Default::default() };
    crate::export::tests::put(&mut p, 0, &f, 0, 60, 0);
    let text = Kind::Text(TextStyle { text: "привет".into(), ..Default::default() });
    let id = p.id();
    p.place_above(Clip::new(id, text, 0, 30));
    p
}

impl Walk {
    fn export(p: Project, size: egui::Vec2, language: &str, folder: &Path) -> Walk {
        let mut w = Walk::new(p, size);
        w.app.ed.settings.language = language.into();
        w.app.ed.settings.export.folder = folder.into();
        w.app.ed.speak();
        w.look("before");
        w
    }
    /// The button in the top bar says the same and lies behind the window.
    fn press_export(&mut self) {
        let at = self.now.iter().filter(|n| n.0 == t!("Export")).map(|n| n.1.center()).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
        self.click_at(at, PointerButton::Primary);
    }
    fn wait_for(&mut self, what: &str) {
        let start = Instant::now();
        while !self.now.iter().any(|n| n.0.starts_with(what)) {
            assert!(start.elapsed().as_secs() < 90, "there is no {what}: {:?}", self.now.iter().map(|n| &n.0).collect::<Vec<_>>());
            std::thread::sleep(Duration::from_millis(20));
            self.look("export, waiting");
        }
    }
}

#[test]
fn two_clicks_to_a_video_for_youtube() {
    let d = dir("walk-export");
    let mut w = Walk::export(wide(&d, false), vec2(1600.0, 900.0), "en", &d);
    w.click("Export");
    w.press_export();
    assert!(w.app.ed.export.running(), "{:?}", w.now);
    w.wait_for("Your export is ready");
    let m = probe(&d.join("My video.mp4")).unwrap();
    assert_eq!((m.w, m.h, m.dur.round(), m.vcodec.as_str()), (320, 180, 2.0, "h264"));

    // once more, and now for a phone: it stands upright without a change to the project
    let before = w.app.ed.p.clone();
    w.click("Export again");
    w.click("TikTok, Shorts, Reels");
    w.look("export, phone");
    w.click("Show all of it");
    w.press_export();
    w.look("export, the name is taken");
    w.click("Keep both");
    w.wait_for("Your export is ready");
    let m = probe(&d.join("My video 2.mp4")).unwrap();
    assert_eq!((m.w, m.h), (180, 320));
    assert!(Arc::ptr_eq(&before, &w.app.ed.p));

    w.click("Export again");
    w.look("export");
    w.click("Adjust it by hand");
    w.look("upright");
    let p = &w.app.ed.p;
    assert!((p.w, p.h) == (180, 320) && !w.app.ed.show_export && w.app.ed.steps().1 == 1, "{} x {}", p.w, p.h);
    assert_eq!(p.tracks[0].clips[0].effects.len(), 1, "with what was chosen in the window");
    drop(w);
    clear(&d);
}

#[test]
fn a_marked_part_and_a_goal_that_is_changed() {
    let d = dir("walk-export-part");
    let mut w = Walk::export(wide(&d, true), vec2(1100.0, 650.0), "en", &d);
    w.click("Export");
    w.click("Marked range, 0:00 to 0:01");
    w.click("All settings");
    w.look("export, settings");
    assert!(w.find("Discord").is_none(), "the settings need the room");
    // further down, where one has to scroll to
    w.app.ed.settings.export.also = vec![crate::export::Format::Gif];
    w.look("export, settings");
    assert!(w.find("YouTube").is_some(), "another file beside it changes nothing: {:?}", w.now);
    w.click("Best");
    w.look("export, settings");
    assert!(w.find("YouTube, changed").is_some(), "{:?}", w.now);
    w.click("Reset");
    w.look("export, settings");
    assert!(w.find("YouTube").is_some() && w.app.ed.settings.export.quality == 80);
    w.press_export();
    w.wait_for("Both exports are ready");
    let long = |name: &str| (probe(&d.join(name)).unwrap().dur * 10.0).round();
    assert_eq!((long("My video.mp4"), long("My video.gif")), (10.0, 10.0));
    drop(w);
    clear(&d);
}

/// In every language, in the smallest window: nothing is cut off, and the button can be reached.
#[test]
fn the_export_window_fits_in_every_language() {
    let d = dir("walk-export-words");
    let mut wrong = vec![];
    for l in &lang::ALL {
        let mut w = Walk::export(wide(&d, true), vec2(1100.0, 650.0), l.code, &d);
        // what lies behind the window
        let was: BTreeSet<String> = w.cut.keys().cloned().collect();
        w.app.ed.act(Action::Export);
        w.look("export");
        for goal in ["TikTok, Shorts, Reels", "Discord", t!("Highest quality"), "YouTube"] {
            w.click(goal);
            w.look(&format!("export, {goal}"));
            let low = w.now.iter().filter(|n| n.0 == t!("Export")).map(|n| n.1.bottom()).fold(0.0, f32::max);
            if !(500.0..640.0).contains(&low) {
                wrong.push(format!("{}: the button is at {low} with {goal}", l.code));
            }
        }
        w.click(t!("All settings"));
        w.look("export, settings");
        for e in ["h264_nvenc", "h264_amf", "h264_qsv", "h264_vaapi", "h264_videotoolbox", "libx264"] {
            let words = tf!("Automatic: {}", t!(crate::export::encoder_name(e)));
            let wide = w.ctx.fonts_mut(|f| f.layout_no_wrap(words.clone(), theme::BODY, theme::TEXT)).size().x;
            if wide > 270.0 {
                wrong.push(format!("{}: {words} is {wide} wide", l.code));
            }
        }
        let cut = w.cut.iter().filter(|c| !was.contains(c.0) && !c.0.contains(d.to_str().unwrap()));
        wrong.extend(cut.map(|c| format!("{}: {c:?}", l.code)));
    }
    clear(&d);
    assert!(wrong.is_empty(), "{wrong:#?}");
}
