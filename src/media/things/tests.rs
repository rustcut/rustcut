//! Tests take bright things for the one that was clicked on, and need no download.
use super::net::{Found, MASK, Net, SIDE};
use super::*;
use crate::media::tests::{clear, dir, make};
use std::time::Instant;

/// What is as bright as the place somebody clicked on belongs to it, and is followed by that.
pub struct Bright;
pub struct Sight(Vec<u8>);
pub struct Memory;
pub fn model() -> Option<Vec<u8>> {
    Some(vec![])
}

impl Bright {
    pub fn new(_: &[u8], _: usize) -> Option<Bright> {
        Some(Bright)
    }
    pub fn see(&self, rgb: &[u8]) -> Sight {
        let k = SIDE / MASK;
        Sight((0..MASK * MASK).map(|i| rgb[((i / MASK * k + k / 2) * SIDE + i % MASK * k + k / 2) * 3]).collect())
    }
    fn found(&self, s: &Sight) -> Found {
        let mask: Vec<f32> = s.0.iter().map(|v| (*v as f32 - 128.0) / 10.0).collect();
        let there = mask.iter().filter(|v| **v > 0.0).count() as f32 - 20.0;
        Found { mask, there, short: vec![] }
    }
    pub fn click(&self, s: &Sight, _: &[([f32; 2], bool)]) -> Found {
        self.found(s)
    }
    pub fn remember(&self, _: &Sight, _: &Found) -> Memory {
        Memory
    }
    pub fn follow(&self, s: &Sight, _: &mut Memory) -> Found {
        self.found(s)
    }
}

fn media(f: &Path) -> Media {
    crate::media::probe(f).unwrap()
}
fn click(secs: f64) -> Click {
    Click { secs, at: [0.5; 2], yes: true }
}
fn known(m: &Media, clicks: &[Click]) -> Vec<bool> {
    let spec = look_at(m);
    let s = shop();
    let mut out = vec![];
    for (key, .., (low, high)) in ways(&spec, clicks) {
        let way = &s.ways.as_ref().unwrap()[&key];
        out.extend((low..=high.min(49)).map(|k| way.at.contains_key(&k)));
    }
    out
}

/// A bright box that goes to the right for two seconds, 25 pictures a second.
fn film(d: &Path) -> PathBuf {
    let f = d.join("box.mp4");
    let vf = "color=black:s=320x180:r=25:d=2,format=gray,geq=lum='235*between(X,20+4*N,59+4*N)*between(Y,60,119)'";
    make(&["-f", "lavfi", "-i", vf, "-c:v", "libx264", "-qp", "4", "-pix_fmt", "yuv420p"], &f);
    f
}
/// how far left and right it reaches, in pixels
fn sides(r: &Rings) -> [f32; 2] {
    let x = || r.iter().flatten().map(|p| (p[0] + 0.5) * 320.0);
    [x().fold(f32::MAX, f32::min), x().fold(f32::MIN, f32::max)]
}

#[test]
fn a_thing_is_followed_both_ways_and_only_where_it_is_used() {
    let d = dir("things");
    let m = media(&film(&d));
    let clicks = [click(0.8)];
    let w = |part| Wanted { media: &m, clicks: clicks.to_vec(), part, now: None };
    assert!(thing_at(&m, &clicks, 0.8).is_none());
    things_finish(&w((0.4, 1.2)), |_| true);
    let done: Vec<usize> = known(&m, &clicks).iter().enumerate().filter(|k| *k.1).map(|k| k.0).collect();
    assert_eq!(done, (10..=30).collect::<Vec<_>>());
    assert_eq!((thing_going(&w((0.4, 1.2))).done, thing_going(&w((0.0, 1.9))).all), (21, 48));
    things_finish(&w((0.0, 9.0)), |_| true);
    let g = thing_going(&w((0.0, 9.0)));
    assert_eq!((g.done, g.all, g.nobody, g.failed), (50, 50, false, None));
    for k in 0..50 {
        let r = thing_at(&m, &clicks, k as f64 / 25.0).unwrap();
        let [a, b] = sides(&r);
        let left = 20.0 + 4.0 * k as f32;
        assert!(r.len() == 1 && (a - left).abs() < 1.5 && (b - left - 40.0).abs() < 1.5, "picture {k}: {a} to {b}");
    }
    // a click on another picture only changes what comes after it, and everything is there again after a restart
    let two = [click(0.8), click(1.2)];
    things_finish(&Wanted { clicks: two.to_vec(), ..w((0.0, 1.0)) }, |_| true);
    assert_eq!(known(&m, &two).iter().filter(|k| **k).count(), 30, "the pictures before the second click");
    let again = || {
        forget_things(&m.path);
        assert!(thing_at(&m, &clicks, 0.0).is_none());
        things_open(&w((0.0, 9.0)));
        thing_going(&w((0.0, 9.0))).done
    };
    let file = |harm: &dyn Fn(&mut File)| {
        let key = ways(&look_at(&m), &clicks)[0].0;
        harm(shop().ways.as_mut().unwrap().get_mut(&key).unwrap().file.as_mut().unwrap())
    };
    assert_eq!((again(), thing_going(&w((0.0, 9.0))).all), (50, 50));
    // half a picture at its end, twice, and then one that is no such file any more
    for _ in 0..2 {
        file(&|f| f.write_all(&[5, 0]).unwrap());
        assert_eq!(again(), 50);
    }
    file(&|f| f.set_len(4).unwrap());
    assert_eq!(again(), 0);
    things_finish(&w((0.0, 9.0)), |_| true);
    assert_eq!(again(), 50);
    clear(&d);
}

#[test]
fn lines_around_a_mask() {
    let put = |f: &dyn Fn(f32, f32) -> f32| {
        rings(&(0..MASK * MASK).map(|i| f((i % MASK) as f32 + 0.5, (i / MASK) as f32 + 0.5)).collect::<Vec<_>>())
    };
    // a ring from 30 to 60, exact to a part of a place
    let all = put(&|x, y| 15.0 - ((x - 128.0).hypot(y - 100.0) - 45.0).abs());
    assert_eq!(all.len(), 2);
    for r in &all {
        let far: Vec<f32> = r.iter().map(|p| ((p[0] + 0.5) * 256.0 - 128.0).hypot((p[1] + 0.5) * 256.0 - 100.0)).collect();
        let want = if far[0] > 45.0 { 60.0 } else { 30.0 };
        assert!(far.iter().all(|f| (f - want).abs() < 0.1), "{far:?}");
    }
    assert!(within_rings(&all, [45.0 / 256.0, 100.0 / 256.0 - 0.5]) && !within_rings(&all, [0.0, 100.0 / 256.0 - 0.5]));
    // where the thing goes on beyond the picture the line is outside
    let all = put(&|x, _| 40.5 - x);
    assert!(
        all.len() == 1 && all[0].iter().any(|p| p[0] < -0.5) && all[0].iter().any(|p| p[1] < -0.5) && all[0].iter().any(|p| p[1] > 0.5)
    );
    assert!(put(&|_, _| -1.0).is_empty());
    // two that touch at a corner, and a speck
    let all = put(&|x, y| {
        if (x < 100.0 && y < 100.0) || (x > 100.0 && y > 100.0 && x < 200.0) || (x as i32, y as i32) == (240, 10) { 1.0 } else { -1.0 }
    });
    assert_eq!(all.len(), 2);
    let back = unpacked(&packed(&all)).unwrap();
    assert!(all.iter().flatten().flatten().zip(back.iter().flatten().flatten()).all(|(a, b)| (a - b).abs() < 2e-5));
    assert!(unpacked(&[9, 0, 0, 0, 1]).is_none());
}

/// THINGS=folder cargo test --release same_as_its_authors -- --ignored --nocapture
/// The folder has `edgetam.pt` and what the network of its authors made of some pictures, see tools/things.py.
#[test]
#[ignore]
fn same_as_its_authors() {
    let d = std::path::PathBuf::from(std::env::var("THINGS").unwrap());
    let numbers = |name: String| -> Vec<f32> {
        std::fs::read(d.join(name)).unwrap().as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
    };
    let start = Instant::now();
    let threads = std::env::var("THREADS").map_or(4, |t| t.parse().unwrap());
    let net = Net::new(&std::fs::read(d.join("edgetam.pt")).unwrap(), threads).unwrap();
    println!("read in {:.2?}", start.elapsed());
    let mut memory = None;
    for i in 0.. {
        let Ok(rgb) = std::fs::read(d.join(format!("{i}.rgb"))) else { break };
        let start = Instant::now();
        let sight = net.see(&rgb);
        let seen = start.elapsed();
        let start = Instant::now();
        let found = match &mut memory {
            None => net.click(&sight, &[([0.476, 0.6], true)]),
            Some(m) => net.follow(&sight, m),
        };
        let decided = start.elapsed();
        if memory.is_none() {
            memory = Some(net.remember(&sight, &found));
        }
        let right = numbers(format!("{i}.mask"));
        let off = found.mask.iter().zip(&right).map(|(a, b)| (a - b).abs()).sum::<f32>() / right.len() as f32;
        let (both, any) = found
            .mask
            .iter()
            .zip(&right)
            .fold((0, 0), |(b, a), (x, y)| (b + (*x > 0.0 && *y > 0.0) as u32, a + (*x > 0.0 || *y > 0.0) as u32));
        println!(
            "{i}: seen in {seen:.2?}, decided in {decided:.2?}, there {:.2}, off by {off:.4}, overlap {:.4}",
            found.there,
            both as f32 / any as f32
        );
        assert!(both as f32 > 0.98 * any as f32);
    }
}
