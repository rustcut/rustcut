//! Tests look at the colour of a picture and need no download. With RUSTCUT_FIND=file the real network looks.
use super::net;
use crate::media::people::net::Crew;
use crate::media::{probe, tests::make};
use crate::model::Media;
use std::path::Path;
#[cfg(test)]
use {
    super::*,
    crate::media::tests::{clear, dir},
};

pub enum Net {
    Real(net::Net),
    Colours,
}

static LOOKS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(super) fn load() -> Option<Net> {
    match std::env::var_os("RUSTCUT_FIND") {
        Some(f) => net::Net::new(std::fs::read(f).ok()?).map(Net::Real),
        None => Some(Net::Colours),
    }
}

impl Net {
    pub(super) fn see(&self, crew: &Crew, rgb: &[u8]) -> Vec<f32> {
        let Net::Real(n) = self else {
            LOOKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let mut v = vec![0f32; net::DEEP];
            rgb.iter().enumerate().for_each(|(i, c)| v[i % 3] += *c as f32);
            return v;
        };
        n.see(crew, rgb)
    }
    pub(super) fn say(&self, crew: &Crew, text: &str) -> Vec<f32> {
        let Net::Real(n) = self else {
            let mut v = vec![0f32; net::DEEP];
            ["red", "green", "blue"].iter().enumerate().for_each(|(i, c)| v[i] = text.contains(c) as u8 as f32);
            v[3] = 0.01;
            return v;
        };
        n.say(crew, text)
    }
}

/// Three seconds of each colour, with something dark in it.
pub fn film(to: &Path, colours: &[&str]) -> Media {
    let yuv =
        |c: &str| ["red", "green", "blue"].iter().position(|k| *k == c).map(|i| [[81, 90, 240], [145, 54, 34], [41, 240, 110]][i]).unwrap();
    let plane = |i: usize| {
        let of = |(n, c): (usize, &&str)| format!("{}*between(T,{},{}.99)", yuv(c)[i], n * 3, n * 3 + 2);
        colours.iter().enumerate().map(of).collect::<Vec<_>>().join("+")
    };
    let dark = "between(X,40,119)*between(Y,40,119)";
    let long = colours.len() * 3;
    let vf = format!(
        "color=black:s=320x180:r=25:d={long},format=yuv444p,geq=lum='if({dark},16,{})':cb='{}':cr='{}',format=yuv420p",
        plane(0),
        plane(1),
        plane(2)
    );
    let args = ["-f", "lavfi", "-i", &vf, "-c:v", "libx264", "-g", "250"];
    make(&args, to);
    probe(to).unwrap()
}
#[cfg(test)]
fn finish(all: &[&Media]) -> LookedThrough {
    let begin = Instant::now();
    loop {
        footage_wanted(all, false);
        let g = footage_going();
        if g.done + g.failed.len() == g.files {
            return g;
        }
        assert!(begin.elapsed().as_secs() < 60, "{g:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}
/// take it out of the cache, before it is deleted itself
pub fn forget_seen(m: &Media) {
    let _ = super::Film::name(m).map(std::fs::remove_file);
}
/// name and seconds. A picture that no other one needs is not decoded, so the first one of a shot may be a quarter of a second late.
#[cfg(test)]
fn ask(words: &str) -> Vec<(String, f64, f64)> {
    let name = |m: &Moment| m.path.file_name().unwrap().to_string_lossy().into_owned();
    footage_find(&Sought::Words(words.into())).unwrap().iter().map(|m| (name(m), m.from.round(), m.to.round())).collect()
}

#[test]
fn looked_through_once_and_found_by_words() {
    let d = dir("find");
    let (a, b) = (film(&d.join("a.mp4"), &["red", "green", "blue"]), film(&d.join("b.mp4"), &["blue", "red"]));
    let photo = d.join("c.png");
    make(&["-i", a.path.to_str().unwrap(), "-ss", "4", "-frames:v", "1"], &photo);
    let photo = probe(&photo).unwrap();
    let gone = Media { path: d.join("gone.mp4"), name: "gone.mp4".into(), ..a.clone() };
    let sound = Media { video: false, path: d.join("x.wav"), ..a.clone() };

    // nothing is looked at while something plays
    footage_wanted(&[&a], true);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!((footage_going().done, footage_going().resting), (0, true));

    let all = [&a, &b, &photo, &gone, &sound];
    let g = finish(&all);
    assert_eq!((g.files, g.done, g.failed), (4, 3, vec!["gone.mp4".to_string()]));
    assert_eq!(g.left.map(|l| l.round()), Some(0.0));
    // which of the two with the same colour comes first is a matter of rounding
    let first_two = |words| {
        let mut two = ask(words)[..2].to_vec();
        two.sort_by(|a, b| a.0.cmp(&b.0));
        two
    };
    let green = first_two("something green");
    assert_eq!((&green[0], &green[1].0[..]), (&("a.mp4".into(), 3.0, 6.0), "c.png"));
    let red = first_two("red");
    assert_eq!(red, [("a.mp4".into(), 0.0, 3.0), ("b.mp4".into(), 3.0, 6.0)]);

    // like second 7 of the first film, which is blue, and not itself
    let like = footage_find(&Sought::Like(Box::new(a.clone()), 7.0)).unwrap();
    assert_eq!((&like[0].path, like[0].from, like[0].to.round()), (&b.path, 0.0, 3.0));
    assert!(!like.iter().any(|m| m.path == a.path && m.to > 7.0));

    // another start of the program, and the folder has another name: it is all there
    let moved = d.join("moved");
    std::fs::create_dir(&moved).unwrap();
    std::fs::rename(&a.path, moved.join("a.mp4")).unwrap();
    let a = Media { path: moved.join("a.mp4"), ..a };
    footage_wanted(&[], false);
    let looks = LOOKS.load(std::sync::atomic::Ordering::Relaxed);
    finish(&[&a]);
    assert_eq!((LOOKS.load(std::sync::atomic::Ordering::Relaxed), ask("green").len()), (looks, 3));

    // it breaks off in the middle of a write
    let cached = Film::name(&a).unwrap();
    let whole = std::fs::read(&cached).unwrap();
    footage_wanted(&[], false);
    std::fs::write(&cached, &whole[..whole.len() - 1000]).unwrap();
    finish(&[&a]);
    assert_eq!(ask("blue")[0], ("a.mp4".into(), 6.0, 9.0));
    assert_eq!(std::fs::read(&cached).unwrap().len(), whole.len());

    // another film under the same name
    forget_seen(&a);
    film(&a.path, &["green"]);
    forget(&a.path);
    finish(&[&a]);
    assert_eq!(ask("blue"), [("a.mp4".into(), 0.0, 3.0)]);
    footage_wanted(&[], false);
    [&a, &b, &photo].into_iter().for_each(forget_seen);
    clear(&d);
}

/// RUSTCUT_FIND=model RUSTCUT_FOOTAGE=film, ASK="one;other" for what to look for, in a release build: how quick it is, and the best
/// pictures of each question in shots/find-*.png
#[test]
#[ignore]
fn look_through_footage() {
    let m = probe(Path::new(&std::env::var("RUSTCUT_FOOTAGE").unwrap())).unwrap();
    if std::env::var_os("KEEP").is_none() {
        let _ = Film::name(&m).map(std::fs::remove_file);
    }
    println!("keys {:?}, {} threads", key_gap(&m), threads());
    let begin = Instant::now();
    loop {
        footage_wanted(&[&m], false);
        if footage_going().done + footage_going().failed.len() == 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let pieces = shop().film(&m.path).unwrap().pieces.clone();
    println!("{:.0} s of film in {:.1} s, {} looks, {:?}", m.dur, begin.elapsed().as_secs_f64(), pieces.len(), footage_going());
    let mut near: Vec<f32> = pieces.windows(2).map(|p| p[0].like(&p[1])).collect();
    near.sort_by(f32::total_cmp);
    println!("neighbours alike: {:?}", (0..=10).map(|i| near[i * (near.len() - 1) / 10]).collect::<Vec<_>>());
    for (i, q) in std::env::var("ASK").unwrap_or_default().split(';').filter(|q| !q.is_empty()).enumerate() {
        let begin = Instant::now();
        let like = q.strip_prefix('@').and_then(|q| q.parse().ok()).map(|at| Sought::Like(Box::new(m.clone()), at));
        let found = footage_find(&like.unwrap_or(Sought::Words(q.into()))).unwrap();
        println!("{q}, {:?}: {:?}", begin.elapsed(), found.iter().map(|f| (f.from, f.to, f.at)).collect::<Vec<_>>());
        let d = dir("find-sheet");
        for (k, f) in found.iter().take(8).enumerate() {
            let p = thumb(&m, f.at, (320, 180)).unwrap();
            std::fs::write(d.join(format!("{k}.rgba")), p.data).unwrap();
        }
        let all: Vec<u8> = (0..8).flat_map(|k| std::fs::read(d.join(format!("{k}.rgba"))).unwrap_or(vec![0; 320 * 180 * 4])).collect();
        std::fs::write(d.join("all"), all).unwrap();
        let mut c = ffmpeg();
        c.args(["-f", "rawvideo", "-pix_fmt", "rgba", "-s", "320x180", "-i"]).arg(d.join("all"));
        c.args(["-vf", "tile=4x2", "-frames:v", "1"]).arg(format!("shots/find-{i:02}.png")).status().unwrap();
        clear(&d);
    }
}
