use super::*;
use crate::media::tests::{clear, dir, make};
use std::collections::BTreeMap;
use std::path::Path;

/// Something like a scene: a fine pattern that is no grid, and a few balls that go around. `go`: how the camera goes, `balls`: how fast.
fn scene(seed: usize, go: (&str, &str), balls: f64) -> String {
    let wave = |a: f64, b: f64, c: f64| format!("sin((X+{x})*{a:.3}+(Y+{y})*{b:.3}+{c:.1})", x = go.0, y = go.1);
    let s = seed as f64;
    let ground = format!(
        "90+{a:.0}*{}*{}+26*{}+22*{}",
        wave(0.013 + s * 0.003, 0.021, s),
        wave(0.017, -0.011 - s * 0.002, s * 2.0),
        wave(0.9, 0.5, s),
        wave(-0.31, 0.77, s * 3.0),
        a = 30.0 + s
    );
    let ball = format!("lt(hypot(X-320-200*sin(T*{balls}+{s}),Y-180-90*cos(T*{balls}*1.3)),46)");
    format!("geq=lum='if({ball},225,{ground})':cb=128+{}:cr=128-{}", seed * 9 % 50, seed * 5 % 40)
}

/// Parts of so many seconds one after the other in one file, each a source of its own.
fn film(parts: &[(f64, String)], rate: u32, to: &Path) {
    let raw = to.with_extension("yuv");
    let mut all = vec![];
    for (secs, what) in parts {
        let graph = format!("color=gray:s=640x360:r={rate}:d={secs},format=yuv420p,{what},format=yuv420p");
        make(&["-f", "lavfi", "-i", &graph, "-f", "rawvideo"], &raw);
        all.extend(std::fs::read(&raw).unwrap());
        std::fs::remove_file(&raw).unwrap();
    }
    std::fs::write(&raw, all).unwrap();
    make(&["-f", "rawvideo", "-pix_fmt", "yuv420p", "-s", "640x360", "-r", &rate.to_string(), "-i", raw.to_str().unwrap()], to);
    std::fs::remove_file(&raw).unwrap();
}

const HAND: (&str, &str) = ("26*sin(T*19)+19*sin(T*31+1)", "22*sin(T*23+2)+14*sin(T*37)");
const REST: (&str, &str) = ("0", "0");
const PAN: (&str, &str) = ("60*T", "0");

/// Three files of which it is known what is good: how much of what is bad gets into a cut?
#[test]
fn bad_parts_stay_out() {
    let d = dir("rough");
    let blurred = |seed| format!("{},scale=40:22:flags=area,scale=640:360:flags=bicubic", scene(seed, REST, 0.8));
    // seconds, what it is, and whether it is good
    let mut files: Vec<(Media, Vec<(f64, f64, Option<Unfit>)>)> = vec![];
    for i in 0..3 {
        let all = [
            (4.0, scene(i, REST, 1.0 + i as f64 * 0.3), None),
            (3.0, "geq=lum=3:cb=128:cr=128".to_string(), Some(Unfit::Dark)),
            (4.0, scene(i + 20, PAN, 0.5), None),
            (3.0, blurred(i + 40), Some(Unfit::Blurred)),
            (3.0, scene(i + 60, HAND, 0.5), Some(Unfit::Shaky)),
            (4.0, scene(i + 80, REST, 1.5), None),
            (3.0, scene(i + 100, REST, 0.0), Some(Unfit::Still)),
        ];
        let f = d.join(format!("{i}.mp4"));
        film(&all.iter().map(|p| (p.0, p.1.clone())).collect::<Vec<_>>(), [24, 30, 25][i], &f);
        let places = (0..all.len())
            .map(|k| (all[..k].iter().map(|p| p.0).sum::<f64>(), all[k].0, all[k].2))
            .map(|(a, l, x)| (a, a + l, x))
            .collect();
        files.push((Media { id: i as Id + 1, ..probe(&f).unwrap() }, places));
    }
    let media: Vec<Media> = files.iter().map(|f| f.0.clone()).collect();
    let seen = survey(&media, &|_| true);
    for (f, s) in files.iter().zip(&seen) {
        for p in &f.1 {
            let step = s.as_ref().unwrap().parts[0].step;
            let g: Vec<&Glance> = s.as_ref().unwrap().parts[0]
                .glances
                .iter()
                .skip((p.0 / step) as usize + 2)
                .take(((p.1 - p.0) / step) as usize - 3)
                .collect();
            let m = |v: &dyn Fn(&Glance) -> f32| g.iter().map(|g| v(g)).sum::<f32>() / g.len() as f32;
            println!(
                "{} {:4.1} {:?}: light {:.2} spread {:.2} sharp {:.2} moves {:.3} camera {:.3}",
                f.0.name,
                p.0,
                p.2,
                m(&|g| g.light),
                m(&|g| g.spread),
                m(&|g| g.sharp.unwrap_or(-1.0)),
                m(&|g| g.moves),
                m(&|g| g.camera.map_or(9.0, |c| c[0].abs() + c[1].abs()))
            );
        }
        println!("cuts {:?}", s.as_ref().unwrap().parts[0].cuts);
    }
    let mut p = Project { media: media.clone(), next_id: 99, ..Default::default() };
    let all: Vec<(Id, std::sync::Arc<Footage>)> = media.iter().zip(seen).map(|(m, s)| (m.id, std::sync::Arc::new(s.unwrap()))).collect();
    let (mut shots, mut bad) = (0, BTreeMap::new());
    for mood in [Mood::Calm, Mood::Lively, Mood::Hard] {
        for seed in 0..3 {
            let told = p.rough_cut(&all, None, &Wish { secs: Some(20.0), mood, seed, ..Default::default() }).unwrap();
            println!("{told:?}");
            let mut q = p.clone();
            q.open_line(told.line);
            for c in &q.tracks[0].clips {
                let (a, b) = c.part(q.fps);
                shots += 1;
                let (_, places) = &files[c.media().unwrap() as usize - 1];
                // a frame of something else is seen, so one is counted
                let over = |x: &&(f64, f64, Option<Unfit>)| a < x.1 - 0.01 && b > x.0 + 0.01;
                let touched: Vec<_> = places.iter().filter(over).collect();
                if touched.len() != 1 || touched[0].2.is_some() {
                    println!("{a:.2} to {b:.2} of {:?}: {touched:?}", c.media());
                    *bad.entry(touched.iter().filter_map(|t| t.2).next()).or_insert(0) += 1;
                }
            }
            assert!(told.secs > 17.0);
        }
    }
    println!("{shots} shots, bad: {bad:?}");
    assert!(bad.is_empty() && shots > 60);
    clear(&d);
}

#[test]
fn much_footage_is_looked_at_in_parts() {
    let m = |dur: f64| Media { dur, w: 3840, h: 2160, fps: 60.0, video: true, ..Default::default() };
    assert_eq!(parts(&m(5000.0), 0.5), [(0.0, 5000.0)]);
    assert_eq!(parts(&m(9.0), 0.1), [(0.0, 9.0)]);
    let some = parts(&m(3600.0), 0.05);
    assert_eq!(some.len(), 23);
    assert!(some[0].0 > 50.0 && some[22].1 < 3550.0 && some.windows(2).all(|w| (w[1].0 - w[0].0 - 3600.0 / 23.0).abs() < 1e-6));
}

#[test]
fn photos_broken_files_and_a_no() {
    let d = dir("roughodd");
    let (a, b, c) = (d.join("a.png"), d.join("b.mp4"), d.join("c.mp4"));
    make(&["-f", "lavfi", "-i", "testsrc2=s=800x600,format=rgb24", "-frames:v", "1"], &a);
    make(&["-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=4,format=yuv420p"], &b);
    make(&["-f", "lavfi", "-i", "testsrc2=s=360x640:r=30:d=4,format=yuv420p"], &c);
    let mut all: Vec<Media> = [&a, &b, &c].iter().map(|f| probe(f).unwrap()).collect();
    std::fs::write(&c, "nothing").unwrap();
    all.push(Media { path: d.join("gone.mp4"), ..all[1].clone() });
    let (top, seen) = (Mutex::new(0f32), survey(&all, &|_| true));
    assert_eq!(seen.iter().map(|s| s.as_ref().map(|s| s.parts[0].glances.len())).collect::<Vec<_>>(), [Some(1), Some(40), None, None]);
    survey(&all[..2], &|x| {
        let mut t = top.lock().unwrap();
        *t = t.max(x);
        true
    });
    assert!(*top.lock().unwrap() > 0.99);
    assert!(survey(&all[..2], &|_| false).iter().flatten().flat_map(|f| &f.parts).all(|p| p.glances.len() <= 10));
    clear(&d);
}

/// RUSTCUT_FOOTAGE="files" SONG=file MOOD=calm SECS=30 SEED=1 TALL=1 cargo test rough_cut_of_footage -- --ignored --nocapture: how long it
/// takes, and the cut as shots/rough.mp4. Without a mood only how long.
#[test]
#[ignore]
fn rough_cut_of_footage() {
    use crate::audio::{Bank, Onsets, find_beats, tune_of};
    let var = |n: &str| std::env::var(n).ok();
    let files = var("RUSTCUT_FOOTAGE").unwrap();
    let files: Vec<Media> = files.split_whitespace().zip(1..).map(|(f, id)| Media { id, ..probe(Path::new(f)).unwrap() }).collect();
    let secs: f64 = files.iter().map(|m| m.dur).sum();
    let t = std::time::Instant::now();
    let seen = survey(&files, &|_| true);
    let looked: f64 = seen.iter().flatten().flat_map(|f| &f.parts).map(|p| p.to - p.from).sum();
    println!("{} files, {secs:.0} s, looked at {looked:.0} s in {:?}", files.len(), t.elapsed());
    let memory = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    println!("{}", memory.lines().find(|l| l.starts_with("VmHWM")).unwrap_or(""));
    let Some(mood) = var("MOOD") else { return };
    let all: Vec<_> = files.iter().zip(seen).filter_map(|(m, s)| Some((m.id, std::sync::Arc::new(s?)))).collect();
    let mut p = Project { media: files, next_id: 1000, ..Default::default() };
    let tune = var("SONG").map(|f| {
        p.media.push(Media { id: 999, ..probe(Path::new(&f)).unwrap() });
        let m = p.media(999).unwrap();
        let pcm = Bank::default().sound(&p, m, &Clip::new(0, Kind::Media(999), 0, 1), true).unwrap();
        let tune = tune_of(pcm.samples(), find_beats(&Onsets::new(pcm.samples())).unwrap().0);
        println!("{:?} beats a minute, lets go at {:?}", tune.beats.bpm(), tune.drop().map(|d| tune.beats.at[d]));
        tune
    });
    if let Some(to) = var("SAVE") {
        let p = Project { media: p.media.iter().map(|m| Media { beats: Default::default(), ..m.clone() }).collect(), ..p.clone() };
        p.save(Path::new(&to)).unwrap();
    }
    let wish = Wish {
        secs: var("SECS").map(|s| s.parse().unwrap()),
        seed: var("SEED").map_or(0, |s| s.parse().unwrap()),
        tall: var("TALL").is_some(),
        mood: [Mood::Calm, Mood::Lively, Mood::Hard][["calm", "lively", "hard"].iter().position(|m| *m == mood).unwrap()],
        ..Default::default()
    };
    let t = std::time::Instant::now();
    let told = p.rough_cut(&all, tune.as_ref().map(|t| (999, t)), &wish).unwrap();
    println!("{told:?} in {:?}", t.elapsed());
    p.open_line(told.line);
    for c in &p.tracks[0].clips {
        let (a, b) = c.part(p.fps);
        let trans = c.trans.as_ref().map_or("", |t| &t.look.kind);
        println!(
            "{:6.2} {:5.2} s: file {} {a:.2} to {b:.2} {trans} {}",
            p.fps.secs(c.start),
            p.fps.secs(c.len),
            c.media().unwrap(),
            c.edit.as_ref().map_or("", |e| &e.key)
        );
    }
    crate::export::tests::go(&p, Path::new("shots/rough.mp4"), |s| {
        (s.w, s.h) = if wish.tall { (270, 480) } else { (480, p.h * 480 / p.w / 2 * 2) }
    })
    .unwrap();
}
