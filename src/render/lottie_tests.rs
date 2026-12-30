//! A Lottie on the timeline: at every frame it has to show its very moment, in the player and in an export.
use super::*;
use crate::export::tests::{go, put};
use crate::media::tests::{clear, dir};
use crate::model::*;
use std::path::Path;

/// A white square of 20 that goes from 20 to 180 in two seconds, 200 x 100 at 30 frames a second.
const SQUARE: &str = r#"{"fr":30,"ip":0,"op":60,"w":200,"h":100,"layers":[{"ty":4,"ip":0,"op":60,"st":0,
    "ks":{"p":{"a":1,"k":[{"t":0,"s":[20,50],"i":{"x":1,"y":1},"o":{"x":0,"y":0}},{"t":60,"s":[180,50]}]}},
    "shapes":[{"ty":"rc","p":{"a":0,"k":[0,0]},"s":{"a":0,"k":[20,20]},"r":{"a":0,"k":0}},{"ty":"fl","c":{"a":0,"k":[1,1,1]},"o":{"a":0,"k":100}}]}]}"#;

/// the middle of what is bright, and how many pixels of a row are neither black nor white, both in units of the file
fn square(r: &mut Renderer, p: &Project, frame: i64) -> (f64, f64) {
    assert!(r.draw(p, frame, (p.w, p.h), true));
    let rgba = r.grab(false).read(&r.gpu).unwrap();
    let row = &rgba[(p.h / 2 * p.w * 4) as usize..][..p.w as usize * 4];
    let (mut sum, mut at, mut soft) = (0.0, 0.0, 0.0);
    for (x, v) in row.chunks(4).map(|p| p[0] as f64 / 255.0).enumerate() {
        (sum, at) = (sum + v, at + v * (x as f64 + 0.5));
        soft += (0.02..0.98).contains(&v) as u8 as f64;
    }
    (at / sum * 200.0 / p.w as f64, soft)
}

#[test]
fn a_lottie_shows_its_very_moment() {
    let d = dir("lottie time");
    let f = d.join("square.json");
    std::fs::write(&f, SQUARE).unwrap();
    let mut r = Renderer::new(Gpu::headless().unwrap());
    let place = |secs: f64| 20.0 + secs.rem_euclid(2.0) * 80.0;
    for fps in [Fps { num: 25, den: 1 }, Fps { num: 60, den: 1 }, Fps { num: 24000, den: 1001 }] {
        let mut p = Project { w: 400, h: 200, fps, ..Default::default() };
        let id = put(&mut p, 0, &f, 0, 400, 7);
        for (speed, back) in [(1.0, false), (0.3, false), (2.5, true)] {
            let c = p.clip_mut(id).unwrap();
            (c.speed, c.reverse) = (speed, back);
            // it goes round, also in the middle of a frame of the file
            for frame in [0, 1, 2, 31, 77, 150, 151, 399] {
                let want = place(p.clip(id).unwrap().source_at(frame as f64, fps));
                let is = square(&mut r, &p, frame).0;
                assert!((is - want).abs() < 0.3, "{fps:?} {speed} {back} frame {frame}: {is} instead of {want}");
            }
        }
    }
    drop(r);
    clear(&d);
}

#[test]
fn a_lottie_is_sharp_at_any_size_and_the_same_in_an_export() {
    let d = dir("lottie export");
    let f = d.join("square.json");
    std::fs::write(&f, SQUARE).unwrap();
    let mut r = Renderer::new(Gpu::headless().unwrap());
    let mut p = Project { w: 1600, h: 800, ..Default::default() };
    let id = put(&mut p, 0, &f, 0, 90, 0);
    for (frame, scale) in [(3, 1.0), (30, 1.7), (31, 2.0)] {
        p.clip_mut(id).unwrap().anim(Param::Scale).v = scale;
        let soft = square(&mut r, &p, frame).1;
        assert!(soft <= 4.0, "{soft} soft pixels at {scale}");
    }
    p.clip_mut(id).unwrap().anim(Param::Scale).v = 1.0;
    let film = go(&p, &d.join("out.mp4"), |_| {}).unwrap();
    let mut q = Project { w: p.w, h: p.h, fps: p.fps, ..Default::default() };
    put(&mut q, 0, &film, 0, 90, 0);
    for frame in [0, 17, 59, 60, 89] {
        let (a, b) = (square(&mut r, &p, frame).0, square(&mut r, &q, frame).0);
        assert!((a - b).abs() < 0.2, "frame {frame}: {a} and {b}");
    }
    // the small pictures of the library and the timeline are drawn too, and nothing else is asked of it
    let m = p.media[0].clone();
    assert!((m.w, m.h, m.fps, m.dur, m.loops, m.alpha, m.still) == (200, 100, 30.0, 2.0, true, true, false));
    assert_eq!(crate::media::thumbs(&m).unwrap().frames.len(), 2);
    assert_eq!(crate::media::reel(&m, 0.0, 12.0).len(), 24);
    assert!(crate::media::thumb(&m, 1.0, (100, 50)).unwrap().data[(25 * 100 + 50) * 4 + 3] == 255);
    assert!(p.film_of(&p.tracks[0].clips[0]).is_none());
    // a word processor also writes .json
    std::fs::write(d.join("no.json"), "{\"a\": 1}").unwrap();
    assert!(crate::media::probe(&d.join("no.json")).unwrap_err().starts_with("no.json: "));
    assert!(crate::media::probe(Path::new("nothing.lottie")).is_err());
    drop(r);
    clear(&d);
}
