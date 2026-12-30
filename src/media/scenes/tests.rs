use super::*;
use crate::media::tests::{clear, dir, make};
use std::path::{Path, PathBuf};

/// Pictures full of things that nobody has seen before, `seed` says which. `x` and `y` are where they are looked at.
fn world(seed: u32, x: &str, y: &str) -> String {
    let s = seed as f64;
    let (a, b, c) = (11.0 + s * 7.0 % 13.0, 17.0 + s * 5.0 % 11.0, 23.0 + s * 3.0 % 17.0);
    format!("(110+35*sin(({x})/{a}+{s})*cos(({y})/{b})+30*gt(sin(({x})/{c}+({y})/{a}+{s}),0.3)+20*sin(({y})/{a}-({x})/{b}))")
}

/// A film of shots with their numbers of frames, 30 a second. Gives the frames where they begin, without the first.
fn film(d: &Path, name: &str, shots: &[(i64, String)], more: &[&str]) -> (PathBuf, Vec<i64>) {
    let mut starts = vec![0];
    shots.iter().for_each(|s| starts.push(starts[starts.len() - 1] + s.0));
    let all = shots.iter().zip(&starts[1..]).rev().fold("0".into(), |rest, (s, end)| format!("if(lt(N,{end}),{},{rest})", s.1));
    let src = format!("color=black:s=320x180:r=30:d=1000,format=yuv420p,geq=lum='{all}':cb=128:cr=128");
    let f = d.join(name);
    let end = starts.pop().unwrap().to_string();
    let args = ["-f", "lavfi", "-i", &src, "-frames:v", &end, "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "20", "-g", "50"];
    make(&[&args[..], more].concat(), &f);
    (f, starts.split_off(1))
}

/// looks at the whole file, gives numbers of frames
fn found(f: &Path) -> Vec<i64> {
    let m = probe(f).unwrap();
    let all = scene_changes(&m, (0.0, m.dur), |_| true).unwrap();
    all.iter().map(|t| (t * 30.0).round() as i64).collect()
}

#[test]
fn only_real_changes_of_shot_are_found() {
    let d = dir("scenes");
    let dark = |w: String| format!("(18+({w})/14)");
    let slow = |seed| world(seed, "X+N/3", "Y");
    // frame N of the film, so these count from the beginning of all
    let flash = |w: String, a: i64, n: i64| format!("if(between(N,{a},{}),235,{w})", a + n - 1);
    let shots = [
        (40, slow(1)),
        (35, dark(slow(2))),
        (35, dark(slow(3))),
        // a tenth of the picture in every frame, with a camera flash
        (50, flash(world(4, "X+N*32", "Y+N*3"), 135, 2)),
        // a lamp that flickers
        (40, format!("clip({}*(0.75+0.5*mod(N*7,5)/4),16,235)", world(5, "X", "Y+N/2"))),
        // slowly closer, with one white picture
        (40, flash(world(6, "(X-160)/(1+(N-200)/60)", "(Y-90)/(1+(N-200)/60)"), 215, 1)),
        // in a hand that shakes
        (40, world(7, "X+14*sin(N*2.1)", "Y+11*sin(N*2.9)")),
        (30, "16".into()),
        // the light of a flash goes slowly, in a picture where nothing moves
        (60, format!("clip({}+if(between(N,340,346),230-32*(N-340),0),16,235)", world(8, "X", "Y"))),
        (30, slow(9)),
    ];
    let (f, cuts) = film(&d, "all.mp4", &shots, &[]);
    assert_eq!(found(&f), cuts);
    clear(&d);
}

/// Whatever a clip does with its file, a piece begins with the first picture of its shot.
#[test]
fn cuts_are_exact_to_the_frame() {
    let d = dir("scenecuts");
    // each shot has a patch of its own grey in the corner
    let shot = |i: u32| (31 + i as i64, format!("if(lt(X,60)*lt(Y,60),{},{})", 40 + i * 25, world(i, "X+N", "Y")));
    let shots: Vec<_> = (0..7).map(shot).collect();
    let phone = "settb=AVTB,setpts='PTS+mod(N*7,5)*700',select='not(eq(mod(n,7),3))*not(between(n,100,110))'";
    let phone = ["-vf", phone, "-fps_mode", "vfr", "-enc_time_base", "1/90000", "-video_track_timescale", "90000"];
    let files = [film(&d, "even.mp4", &shots, &[]).0, film(&d, "phone.mp4", &shots, &phone).0];
    type Change = (&'static str, fn(&mut Project, Id));
    let changes: [Change; 6] = [
        ("as it is", |_, _| ()),
        ("twice as fast", |p, id| p.set_speed(id, 2.0)),
        ("slow", |p, id| p.set_speed(id, 0.7)),
        ("backwards", |p, id| p.clip_mut(id).unwrap().turn_around()),
        ("fast and backwards", |p, id| {
            p.set_speed(id, 1.7);
            p.clip_mut(id).unwrap().turn_around();
        }),
        ("later", |p, id| {
            p.trim_start(id, 13, false);
            p.clip_mut(id).unwrap().src_in += 0.0123;
        }),
    ];
    for f in &files {
        for (name, change) in &changes {
            for fps in [Fps { num: 25, den: 1 }, Fps { num: 60000, den: 1001 }] {
                let mut p = Project { fps, magnetic: false, ..Default::default() };
                let id = crate::export::tests::put(&mut p, 0, f, 7, (7.0 * fps.f64()) as i64, 0);
                change(&mut p, id);
                let (c, m) = (p.clip(id).unwrap().clone(), p.media[0].clone());
                let changes = scene_changes(&m, c.part(fps), |_| true).unwrap();
                assert_eq!((changes.len(), p.cut_at_scenes(id, &changes)), (6, 6), "{name} at {fps:?} of {f:?}");
                // what the whole clip shows, always read forwards: the way back is the same pictures from the end
                let spec = Spec { reverse: None, ..crate::render::pick(&p, &c, &m, (320, 180), 0, 320).spec };
                let mut pool = Pool::default();
                let mut seen: Vec<i64> = (0..c.len)
                    .map(|k| {
                        let f = pool.get(1, &spec, k, true).0.unwrap();
                        ((f.data[(20 * f.w + 20) as usize] as f64 - 40.0) / 25.0).round() as i64
                    })
                    .collect();
                if c.reverse {
                    seen.reverse();
                }
                let starts: Vec<i64> = (1..c.len).filter(|k| seen[*k as usize] != seen[*k as usize - 1]).map(|k| c.start + k).collect();
                assert_eq!(p.tracks[0].clips[1..].iter().map(|c| c.start).collect::<Vec<_>>(), starts, "{name} at {fps:?} of {f:?}");
            }
        }
    }
    clear(&d);
}

/// How quick it is and what it finds in a real film: RUSTCUT_FOOTAGE=file, CUTS="1.2 3.4" are the seconds where they are.
#[test]
#[ignore]
fn scenes_in_footage() {
    let m = probe(Path::new(&std::env::var("RUSTCUT_FOOTAGE").unwrap())).unwrap();
    let start = std::time::Instant::now();
    let all = scene_changes(&m, (0.0, m.dur), |_| true).unwrap();
    println!("{} changes in {:.1} s of {}x{}, took {:.2} s", all.len(), m.dur, m.w, m.h, start.elapsed().as_secs_f64());
    println!("{all:.3?}");
    let Ok(cuts) = std::env::var("CUTS") else { return };
    let cuts: Vec<f64> = cuts.split_whitespace().map(|c| c.parse().unwrap()).collect();
    let near = |a: f64, all: &[f64]| all.iter().any(|b| (a - b).abs() < 0.5 / m.fps);
    println!("missed {:.3?}", cuts.iter().filter(|c| !near(**c, &all)).collect::<Vec<_>>());
    println!("wrong {:.3?}", all.iter().filter(|c| !near(**c, &cuts)).collect::<Vec<_>>());
}
