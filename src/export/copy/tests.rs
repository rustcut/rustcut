use super::*;
use crate::audio::Bank;
use crate::export::tests::put;
use crate::export::{Format, Progress, run};
use crate::media::tests::{cannot_make, clear, dir, make};
use crate::media::{ffmpeg, probe};
use crate::render::Gpu;
use std::path::Path;
use std::process::Stdio;

const X264: [&str; 12] =
    ["-c:v", "libx264", "-preset", "fast", "-g", "48", "-bf", "3", "-pix_fmt", "yuv420p", "-x264-params", "scenecut=0:keyint_min=48"];

/// Something that looks different in every picture, with a beep at every full second.
fn film(d: &Path, name: &str, rate: &str, frames: u32, how: &[&str]) -> PathBuf {
    let src = format!(
        "testsrc2=s=320x180:r={rate},format=yuv420p,setparams=range=limited:color_primaries=bt709:color_trc=bt709:colorspace=bt709"
    );
    let beeps = "aevalsrc='0.5*sin(6283*t)*lt(mod(t,1),0.1)':d=20:s=48000";
    let n = frames.to_string();
    let to = d.join(name);
    let sound = ["-c:a", "aac", "-shortest"];
    make(&[&["-f", "lavfi", "-i", &src, "-f", "lavfi", "-i", beeps, "-frames:v", &n], how, &sound[..]].concat(), &to);
    to
}

fn project(d: &Path, rate: &str, clips: &[(&Path, i64, i64)]) -> Project {
    let (a, b) = rate.split_once('/').unwrap_or((rate, "1"));
    let fps = Fps { num: a.parse().unwrap(), den: b.parse().unwrap() };
    let mut p = Project { w: 320, h: 180, fps, magnetic: false, ..Default::default() };
    let mut at = 0;
    for (file, src, len) in clips {
        put(&mut p, 0, file, at, *len, *src);
        at += len;
    }
    let _ = d;
    p
}

fn set(p: &Project, to: &Path) -> Settings {
    Settings { replace: true, copy: Copy::Exact, encoder: "libx264".into(), ..Settings::new(p, to.into(), Format::H264) }
}

/// Exports and gives what it had to say.
fn export(p: &Project, set: &Settings) -> Vec<String> {
    let prog = Progress::default();
    run(p, set, Gpu::headless().unwrap(), &Bank::default(), &prog);
    prog.end.lock().unwrap().take().unwrap().unwrap();
    prog.notes.lock().unwrap().clone()
}

/// every picture as it is in the file, and nothing ffmpeg has to complain about
fn pictures(file: &Path, pixels: &str) -> Vec<Vec<u8>> {
    let args = ["-map", "0:V:0", "-vf", "settb=1,setpts=N", "-fps_mode", "passthrough", "-pix_fmt", pixels, "-f", "rawvideo", "-"];
    let mut c = ffmpeg();
    let c = c.args(["-loglevel", "warning", "-xerror", "-noautorotate", "-i"]).arg(file).args(args);
    let o = c.stdout(Stdio::piped()).stderr(Stdio::piped()).output().unwrap();
    // newer ones say that they forget the notes of the file
    let said = String::from_utf8_lossy(&o.stderr).lines().filter(|l| !l.contains("Discarding stream metadata")).collect::<String>();
    assert!(o.status.success() && said.is_empty(), "{}: {said}", file.display());
    let size = 320 * 180 * 3 / 2 * if pixels.contains("10") { 2 } else { 1 };
    assert_eq!(o.stdout.len() % size, 0);
    o.stdout.chunks(size).map(|c| c.to_vec()).collect()
}

fn probed(file: &Path) -> String {
    listed(file, &AtomicBool::new(false)).unwrap().pixels.clone()
}

/// in steps of 255, also for 10 bit
fn off(a: &[u8], b: &[u8], pixels: &str) -> f64 {
    if !pixels.contains("10") {
        return apart(a, b);
    }
    let deep = |x: &[u8]| u16::from_le_bytes([x[0], x[1]]) as f64 / 4.0;
    a.chunks(2).zip(b.chunks(2)).map(|(a, b)| (deep(a) - deep(b)).abs()).sum::<f64>() / (a.len() / 2) as f64
}

fn apart(a: &[u8], b: &[u8]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / a.len() as f64
}

/// Exactly these pictures of these files, in this order. Gives how many are the same to the last bit.
fn same(out: &Path, want: &[(&Path, i64, i64)], pixels: &str) -> usize {
    let got = pictures(out, pixels);
    let files: Vec<&Path> = want.iter().map(|w| w.0).collect();
    let source: Vec<Vec<Vec<u8>>> = files.iter().map(|f| pictures(f, pixels)).collect();
    let all: Vec<(usize, usize)> = want.iter().enumerate().flat_map(|(n, w)| (w.1..w.1 + w.2).map(move |i| (n, i as usize))).collect();
    assert_eq!(got.len(), all.len(), "as many pictures as on the timeline");
    let mut equal = 0;
    for (k, (got, (n, i))) in got.iter().zip(all).enumerate() {
        let here = off(got, &source[n][i], pixels);
        equal += (got == &source[n][i]) as usize;
        assert!(here < 1.5, "picture {k} is {here:.2} from picture {i} of its file");
        for j in [i.wrapping_sub(1), i + 1] {
            assert!(source[n].get(j).is_none_or(|o| off(got, o, pixels) > here), "picture {k} is picture {j} and not {i}");
        }
    }
    equal
}

/// the second at which each beep begins
fn beeps(file: &Path) -> Vec<f64> {
    // by the times in the file, as a player does it: what lies before 0 is the run-up of the encoder
    let args = ["-map", "0:a:0", "-af", "aresample=async=1:first_pts=0", "-f", "s16le", "-ac", "1", "-ar", "48000", "-"];
    let pcm = ffmpeg().args(["-copyts", "-i"]).arg(file).args(args).stdout(Stdio::piped()).output().unwrap().stdout;
    let pcm: Vec<i16> = bytemuck::cast_slice(&pcm).to_vec();
    let (mut all, mut quiet) = (vec![], 9999);
    for (i, s) in pcm.iter().enumerate() {
        if s.unsigned_abs() > 3000 {
            if quiet > 4800 {
                all.push(i as f64 / 48000.0);
            }
            quiet = 0;
        } else {
            quiet += 1;
        }
    }
    all
}

fn planned(p: &Project, s: &Settings) -> Plan {
    plan(p, s, &AtomicBool::new(false)).map_err(|w| w.text).unwrap()
}
fn refused(p: &Project, s: &Settings) -> Why {
    plan(p, s, &AtomicBool::new(false)).err().expect("it can be copied")
}

#[test]
fn cuts_anywhere_keep_the_pictures() {
    let d = dir("copy");
    let hevc = |how: &'static str| ["-c:v", "libx265", "-preset", "fast", "-pix_fmt", "yuv420p", "-x265-params", how];
    let closed = hevc("log-level=error:keyint=48:min-keyint=48:scenecut=0:open-gop=0:bframes=3");
    let open = hevc("log-level=error:keyint=48:min-keyint=48:scenecut=0:open-gop=1:bframes=4");
    for (name, rate, how) in [
        ("a.mp4", "30", &X264[..]),
        ("b.mkv", "60000/1001", &X264[..]),
        ("c.mov", "25", &[&closed[..], &["-tag:v", "hvc1"]].concat()),
        ("d.mkv", "30", &open[..]),
        ("e.ts", "30", &X264[..]),
        ("f.ts", "30", &open[..]),
    ] {
        if name.ends_with("ts")
            && cannot_make(&["-f", "lavfi", "-i", "testsrc2=s=64x64:d=0.1,format=yuv420p", "-c:v", "libx264"], &d.join("x.ts")).is_some()
        {
            continue;
        }
        let src = film(&d, name, rate, 200, how);
        // on a key frame, between two, a single one, one file twice and backwards in it, up to the end
        let cuts = [(&*src, 48, 30), (&*src, 10, 75), (&*src, 133, 1), (&*src, 5, 20), (&*src, 101, 99)];
        let p = project(&d, rate, &cuts);
        for to in if name == "a.mp4" { &["o.mp4", "o.mkv"][..] } else { &["o.mp4"] } {
            let out = d.join(format!("{name}.{to}"));
            let s = set(&p, &out);
            let plan = planned(&p, &s);
            assert_eq!((plan.pictures, plan.codec == "hevc"), (225, how[1] == "libx265"), "{name}");
            assert!(plan.anew < 120, "{name}: {} of 225 encoded", plan.anew);
            assert_eq!(export(&p, &s), Vec::<String>::new(), "{name}");
            // sound that starts first can push the pictures of a file back by a whole one
            let late = (listed(&src, &AtomicBool::new(false)).unwrap().time(0) * p.fps.f64()).round() as i64;
            let equal = same(&out, &cuts.map(|c| (c.0, c.1 - late, c.2)), "yuv420p");
            assert!(equal >= plan.pictures - plan.anew, "{name} to {to}: {equal} are the same, {} encoded", plan.anew);
            let m = probe(&out).unwrap();
            assert!((m.dur - p.fps.secs(225)).abs() < 0.03 && (m.fps - p.fps.f64()).abs() < 0.01, "{name}: {} s, {} fps", m.dur, m.fps);
            if how[1] == "libx265" || to.ends_with("mkv") {
                continue;
            }
            let usual = d.join("usual.mp4");
            export(&p, &Settings { copy: Copy::No, quality: 90, path: usual.clone(), ..s });
            let (ours, usual) = (pictures(&out, "yuv420p"), pictures(&usual, "yuv420p"));
            for (k, u) in usual.iter().enumerate() {
                let off = apart(&ours[k], u);
                let near = [k.wrapping_sub(1), k + 1].into_iter().filter_map(|j| ours.get(j));
                assert!(off < 5.0 && near.map(|o| apart(o, u)).all(|o| o > off), "{name}: picture {k} is not that of an ordinary export");
            }
        }
    }
    clear(&d);
}

fn samples(file: &Path) -> Vec<f32> {
    let all = crate::export::tests::decode(file, &["-map", "0:a:0", "-f", "f32le", "-ac", "1", "-ar", "48000"]);
    bytemuck::cast_slice(&all).to_vec()
}

#[test]
fn the_sound_is_mixed_and_stays_in_step() {
    let d = dir("copysound");
    let (src, song) = (film(&d, "a.mp4", "30", 200, &X264), d.join("song.wav"));
    make(&["-f", "lavfi", "-i", "aevalsrc='0.05*sin(1500*t)':d=9:s=48000"], &song);
    let mut p = project(&d, "30", &[(&src, 20, 40), (&src, 75, 50), (&src, 130, 60)]);
    let quiet = p.tracks[0].clips[1].id;
    p.clip_mut(quiet).unwrap().anim(Param::Volume).v = 0.5;
    put(&mut p, 1, &song, 0, 150, 0);
    for ext in ["mp4", "mkv"] {
        let (out, usual) = (d.join(format!("o.{ext}")), d.join(format!("usual.{ext}")));
        let s = set(&p, &out);
        assert_eq!(export(&p, &s), Vec::<String>::new());
        export(&p, &Settings { copy: Copy::No, path: usual.clone(), ..s });
        let (a, b) = (samples(&out), samples(&usual));
        // an encoder fills its last packet up, and older ffmpegs leave that in an MKV
        assert!(a.len().abs_diff(5 * 48000) < 2048 && a.len() == b.len(), "{} and {}", a.len(), b.len());
        let off = a.iter().zip(&b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(off < 1e-3, "the same sound as in an ordinary export, {off}");
        // a beep at every full second of the file: 1 s is picture 30, 3 s picture 90, 5 s picture 150
        for (got, want) in beeps(&out).iter().zip([10.0, 55.0, 85.0, 110.0, 140.0].map(|f| f / 30.0)) {
            assert!((got - want).abs() < 0.001, "{got} instead of {want}");
        }
        let starts = |f: &Path| {
            let mut c = crate::media::tool("ffprobe");
            let c = c.args(["-v", "error", "-show_entries", "stream=start_time", "-of", "csv=p=0"]).arg(f).stdout(Stdio::piped());
            String::from_utf8(c.output().unwrap().stdout).unwrap()
        };
        assert_eq!(starts(&out), starts(&usual));
        assert_eq!(beeps(&out).len(), 5);
    }
    clear(&d);
}

#[test]
fn a_rate_that_changes_keeps_its_times() {
    let d = dir("copyvfr");
    // about 30 a second, never evenly, and a hole of four pictures
    let src = d.join("a.mp4");
    let uneven = "testsrc2=s=320x180:r=30,format=yuv420p,settb=1/90000,setpts='3000*(N+4*gt(N,99))+900*mod(N,3)'";
    let more = ["-fps_mode", "passthrough", "-enc_time_base", "1:90000", "-video_track_timescale", "90000", "-frames:v", "196"];
    make(&[&["-f", "lavfi", "-i", uneven], &more[..], &X264].concat(), &src);
    let mut p = project(&d, "30", &[(&src, 20, 100), (&src, 130, 31)]);
    p.tracks[0].clips[0].src_in += 0.004;
    let out = d.join("o.mp4");
    let s = set(&p, &out);
    assert_eq!(export(&p, &s), Vec::<String>::new());
    let look = |f: &Path| listed(f, &AtomicBool::new(false)).unwrap();
    let (a, o) = (look(&src), look(&out));
    // the first clip has pictures 20 to 115, then 116 is at 120 thirds of a second and a bit
    let first = a.picture_at(20.0 / 30.0 + 0.004);
    let second = a.picture_at(130.0 / 30.0);
    let n = o.shown.len();
    let of = |k: usize, cut: usize| if k < cut { first + k } else { second + k - cut };
    let cut = (0..n).find(|k| o.time(*k) > 100.0 / 30.0 - 0.0005).unwrap();
    for k in 1..n {
        let want = if k < cut { a.time(first + k) - 20.0 / 30.0 - 0.004 } else { a.time(of(k, cut)) - 130.0 / 30.0 + 100.0 / 30.0 };
        let want = if k == cut { 100.0 / 30.0 } else { want };
        assert!((o.time(k) - want).abs() < 0.0002, "picture {k} is shown at {} and not at {want}", o.time(k));
    }
    let (got, source) = (pictures(&out, "yuv420p"), pictures(&src, "yuv420p"));
    assert!((n as i64 - 127).abs() < 3, "{n}");
    for (k, g) in got.iter().enumerate() {
        assert!(apart(g, &source[of(k, cut)]) < 1.5, "picture {k}");
    }
    // at a rate that is not its own it would have to leave some out
    let p = project(&d, "60", &[(&src, 20, 100)]);
    assert!(refused(&p, &set(&p, &out)).text.contains("frames per second"));
    clear(&d);
}

#[test]
fn rotation_depth_and_colours_stay() {
    let d = dir("copyturn");
    let (flat, src) = (film(&d, "flat.mp4", "30", 120, &X264), d.join("a.mov"));
    let r = ffmpeg().args(["-display_rotation", "90", "-i"]).arg(&flat).args(["-c", "copy"]).arg(&src).status().unwrap();
    assert!(r.success());
    let mut p = project(&d, "30", &[(&src, 11, 90)]);
    assert!(why_not(&p, &set(&p, &src)).unwrap().text.contains("180 x 320"));
    (p.w, p.h) = (180, 320);
    let out = d.join("o.mp4");
    export(&p, &set(&p, &out));
    same(&out, &[(&src, 11, 90)], "yuv420p");
    let look = |f: &Path| listed(f, &AtomicBool::new(false)).unwrap().says("rotation").to_string();
    assert!(!look(&src).is_empty());
    assert_eq!(look(&out), look(&src));
    let both = project(&d, "30", &[(&src, 11, 30), (&flat, 11, 30)]);
    let both = Project { w: 180, h: 320, ..both };
    assert!(why_not(&both, &set(&both, &out)).is_some());

    let hdr = d.join("hdr.mp4");
    let src = "testsrc2=s=320x180:r=30,format=yuv420p10le,setparams=range=limited:color_primaries=bt2020:color_trc=arib-std-b67:colorspace=bt2020nc";
    let how = ["-pix_fmt", "yuv420p10le", "-x265-params", "log-level=error:keyint=48", "-tag:v", "hvc1", "-color_trc", "arib-std-b67"];
    let colours = ["-color_primaries", "bt2020", "-colorspace", "bt2020nc", "-color_range", "tv", "-frames:v", "120"];
    if cannot_make(&[&["-f", "lavfi", "-i", src, "-c:v", "libx265"], &how[..], &colours].concat(), &hdr).is_none()
        && probed(&hdr) == "yuv420p10le"
    {
        let p = project(&d, "30", &[(&hdr, 11, 90)]);
        let plan = planned(&p, &set(&p, &out));
        assert!(plan.hdr && plan.anew > 0);
        assert_eq!(export(&p, &set(&p, &out)), Vec::<String>::new());
        same(&out, &[(&hdr, 11, 90)], "yuv420p10le");
        let look = |f: &Path| said(&listed(f, &AtomicBool::new(false)).unwrap());
        assert_eq!(look(&out), "yuv420p10le tv bt2020nc arib-std-b67 bt2020");
    }
    clear(&d);
}

#[test]
fn other_codecs_are_cut_at_their_key_frames() {
    let d = dir("copykeys");
    let av1 = ["-c:v", "libsvtav1", "-preset", "10", "-g", "30", "-svtav1-params", "lp=2"];
    let src = film(&d, "a.mp4", "30", 120, &av1);
    let out = d.join("o.mp4");
    let p = project(&d, "30", &[(&src, 30, 40), (&src, 60, 33)]);
    let plan = planned(&p, &set(&p, &out));
    assert_eq!((plan.anew, plan.pictures), (0, 73));
    assert_eq!(export(&p, &set(&p, &out)), Vec::<String>::new());
    assert_eq!(same(&out, &[(&src, 30, 40), (&src, 60, 33)], "yuv420p"), 73);

    let mut p = project(&d, "30", &[(&src, 34, 20), (&src, 70, 20)]);
    let song = put(&mut p, 1, &src, 25, 10, 0);
    let why = refused(&p, &set(&p, &out));
    assert_eq!((why.at, why.off), (Some(0), Some(10.0 / 30.0)), "{}", why.text);
    let s = Settings { copy: Copy::Keys, ..set(&p, &out) };
    let (moved, _) = on_keys(&p, &s, &AtomicBool::new(false)).unwrap();
    assert_eq!(moved.clip(song).unwrap().start, 25 + 4 + 10, "what comes later makes room");
    assert!(export(&p, &s)[0].contains("0.3 s"));
    assert_eq!(same(&out, &[(&src, 30, 24), (&src, 60, 30)], "yuv420p"), 54);
    // a range inside of a clip moves, the clip does not
    let p = project(&d, "30", &[(&src, 50, 50)]);
    let s = Settings { range: Some((20, 40)), ..s };
    export(&p, &s);
    assert_eq!(same(&out, &[(&src, 60, 30)], "yuv420p"), 30);

    let pro = d.join("a.mov");
    film(&d, "a.mov", "30", 40, &["-c:v", "prores_ks", "-profile:v", "0"]);
    let (p, out) = (project(&d, "30", &[(&pro, 7, 11), (&pro, 20, 1)]), d.join("o.mov"));
    assert!(refused(&p, &set(&p, &d.join("o.mp4"))).text.contains("PRORES"));
    assert_eq!(export(&p, &set(&p, &out)), Vec::<String>::new());
    assert_eq!(probe(&out).unwrap().vcodec, "prores");
    let all = |f: &Path| crate::export::tests::decode(f, &["-map", "0:v", "-pix_fmt", "yuv422p10le", "-f", "rawvideo"]);
    let (got, source, size) = (all(&out), all(&pro), 320 * 180 * 4);
    assert_eq!(got, [&source[7 * size..18 * size], &source[20 * size..21 * size]].concat());
    clear(&d);
}

#[test]
fn many_pieces_of_files_that_were_encoded_differently() {
    let d = dir("copymany");
    let other = ["-c:v", "libx264", "-preset", "veryfast", "-g", "20", "-bf", "0", "-profile:v", "main", "-pix_fmt", "yuv420p"];
    let hrd = [
        "-c:v",
        "libx264",
        "-g",
        "15",
        "-pix_fmt",
        "yuv420p",
        "-b:v",
        "300k",
        "-maxrate",
        "300k",
        "-bufsize",
        "300k",
        "-x264-params",
        "nal-hrd=cbr:cabac=0",
    ];
    let (a, b, c) = (film(&d, "a.mp4", "30", 120, &X264), film(&d, "b.mkv", "30", 120, &other), film(&d, "c.mp4", "30", 120, &hrd));
    let late = (listed(&b, &AtomicBool::new(false)).unwrap().time(0) * 30.0).round() as i64;
    let mut cuts: Vec<(&Path, i64, i64)> = vec![];
    for i in 0..18 {
        cuts.extend([(&*a, 90 - i, 1 + i), (&*b, i * 3 + late, 30), (&*c, 44 - i, 28)]);
    }
    let p = project(&d, "30", &cuts);
    let (out, n) = (d.join("o.mp4"), cuts.iter().map(|c| c.2).sum::<i64>() as usize);
    let plan = planned(&p, &set(&p, &out));
    assert_eq!(plan.pictures, n);
    assert_eq!(export(&p, &set(&p, &out)), Vec::<String>::new());
    let want: Vec<_> = cuts.iter().map(|c| if c.0 == &*b { (c.0, c.1 - late, c.2) } else { *c }).collect();
    assert!(same(&out, &want, "yuv420p") >= n - plan.anew);
    clear(&d);
}

#[test]
fn what_is_changed_is_not_copied_and_says_why() {
    let d = dir("copywhy");
    let src = film(&d, "a.mp4", "30", 100, &X264);
    let p = project(&d, "30", &[(&src, 0, 40), (&src, 50, 40)]);
    let s = set(&p, &d.join("o.mp4"));
    assert_eq!(why_not(&p, &s), None);
    let second = p.tracks[0].clips[1].id;
    let with = |f: &dyn Fn(&mut Project)| {
        let mut q = p.clone();
        f(&mut q);
        let why = why_not(&q, &s).expect("it was changed");
        (why.text, why.at)
    };
    let clip = |f: &dyn Fn(&mut Clip)| with(&|q| f(q.clip_mut(second).unwrap()));
    let of = |text: &str, at: i64| (text.to_string(), Some(at));
    assert_eq!(
        clip(&|c| c.effects.push(VisualEffect::new(9, EffectKind::find("blur").unwrap()))),
        of("The clip at 0:01 has an effect.", 40)
    );
    assert_eq!(clip(&|c| c.anim(Param::X).v = 0.1), of("The clip at 0:01 was moved, scaled, turned or cropped.", 40));
    assert_eq!(clip(&|c| c.speed = 1.5), of("The clip at 0:01 doesn't play at its usual speed.", 40));
    assert_eq!(clip(&|c| c.fade_out = 5), of("The clip at 0:01 fades or is see-through.", 40));
    assert_eq!(clip(&|c| c.start += 3), of("There is a gap at 0:01.", 40));
    let text = |q: &mut Project| {
        let (id, t) = (q.id(), q.add_track(TrackKind::Video));
        q.tracks[t].clips.push(Clip::new(id, Kind::Text(TextStyle::default()), 65, 10));
    };
    assert_eq!(with(&text), of("There is text over the video at 0:02.", 65));
    assert_eq!(with(&|q| q.media[0].treat.combed = true).1, Some(0));
    assert_eq!(with(&|q| q.media[0].treat.turn = 1).1, Some(0));
    // what nobody sees
    let mut q = p.clone();
    text(&mut q);
    assert_eq!(why_not(&q, &Settings { range: Some((10, 60)), ..s.clone() }), None, "not in this part");
    q.tracks.last_mut().unwrap().hide = true;
    let c = q.clip_mut(second).unwrap();
    (c.gain, c.name, c.muted) = (3.0, "x".into(), true);
    c.anim(Param::Volume).v = 0.3;
    assert_eq!(why_not(&q, &s), None);
    for other in [
        Settings { w: 640, h: 360, ..s.clone() },
        Settings { fps: Fps { num: 25, den: 1 }, ..s.clone() },
        Settings { mark: true, ..s.clone() },
    ] {
        assert!(why_not(&p, &other).is_some());
    }
    // it is a video all the same
    let mut q = p.clone();
    q.clip_mut(second).unwrap().flip_h = true;
    let said = export(&q, &s);
    assert_eq!(said, ["The pictures were encoded and not copied. The clip at 0:01 was moved, scaled, turned or cropped."]);
    assert_eq!(pictures(&s.path, "yuv420p").len(), 80);
    clear(&d);
}

#[test]
fn a_wrong_copy_is_never_handed_out() {
    let d = dir("copybad");
    let src = film(&d, "a.mp4", "30", 200, &X264);
    let p = project(&d, "30", &[(&src, 20, 100), (&src, 10, 60)]);
    let (out, other) = (d.join("o.mp4"), d.join("other.mp4"));
    let s = set(&p, &out);
    let (plan, prog) = (planned(&p, &s), Progress::default());
    export(&p, &s);
    assert_eq!(plan.check(&out, &prog), Ok(()));
    // all of them too late for the sound
    let mut c = ffmpeg();
    c.args(["-itsoffset", "0.2", "-i"]).arg(&out).arg("-i").arg(&out).args(["-map", "0:v", "-map", "1:a", "-c", "copy"]).arg(&other);
    assert!(c.status().unwrap().success());
    assert!(plan.check(&other, &prog).unwrap_err().starts_with("the first picture"));
    // one picture less, and one at another time
    let shorter = project(&d, "30", &[(&src, 20, 100), (&src, 10, 59)]);
    export(&shorter, &set(&shorter, &other));
    assert!(plan.check(&other, &prog).is_err());
    // a piece that can not be decoded
    let mut file = std::fs::read(&out).unwrap();
    let l = listed(&out, &AtomicBool::new(false)).unwrap();
    let mut bytes = l.read(&mut l.open().unwrap(), 105).unwrap();
    let at = file.windows(bytes.len()).position(|w| w == bytes).unwrap();
    bytes.iter_mut().skip(8).for_each(|b| *b = !*b);
    file[at..at + bytes.len()].copy_from_slice(&bytes);
    std::fs::write(&other, file).unwrap();
    assert!(plan.check(&other, &prog).is_err());

    // the same in the source: it is encoded as usual, and says so
    let mut file = std::fs::read(&src).unwrap();
    let l = listed(&src, &AtomicBool::new(false)).unwrap();
    let hurt = l.read(&mut l.open().unwrap(), 49).unwrap();
    let at = file.windows(hurt.len()).position(|w| w == hurt).unwrap();
    file[at] = 0x7f;
    std::fs::write(&src, file).unwrap();
    let said = export(&p, &s);
    assert!(said[0].starts_with("The pictures were encoded and not copied."), "{said:?}");
    assert!(std::fs::read_dir(&d).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().contains("part")), "nothing is left");
    clear(&d);
}

#[test]
fn files_that_begin_late_end_early_or_have_one_key_frame() {
    let d = dir("copyends");
    // its sound starts first and is longer: the first picture stands longer, and so does the last one
    let (even, src) = (film(&d, "a.mp4", "60000/1001", 100, &X264), d.join("a.mkv"));
    let [pictures, sound] = [["-itsoffset", "0.034", "-i"], ["-itsoffset", "0", "-i"]];
    let mut c = ffmpeg();
    c.args(pictures).arg(&even).args(sound).arg(&even).args(["-map", "0:v", "-map", "1:a", "-c", "copy"]).arg(&src);
    assert!(c.status().unwrap().success());
    let look = |f: &Path| listed(f, &AtomicBool::new(false)).unwrap();
    let late = (look(&src).time(0) * 59.94).round() as i64;
    assert!((1..5).contains(&late), "{late}");
    let p = project(&d, "60000/1001", &[(&src, 0, 110), (&src, 50, 20)]);
    let out = d.join("o.mp4");
    assert_eq!(export(&p, &set(&p, &out)), Vec::<String>::new());
    let o = look(&out);
    let frames = |n: usize| (o.time(n) * 60000.0 / 1001.0).round() as i64;
    assert_eq!((o.shown.len(), frames(0), frames(1), frames(99), frames(100)), (120, 0, late + 1, 99 + late, 110));
    same(&out, &[(&src, 0, 100), (&src, 50 - late, 20)], "yuv420p");

    let open = ["-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "30", "-bf", "3", "-x264-params", "open-gop=1:scenecut=0"];
    let src = film(&d, "b.mp4", "30", 150, &open);
    let p = project(&d, "30", &[(&src, 0, 100), (&src, 95, 20)]);
    let plan = planned(&p, &set(&p, &out));
    assert!((20..30).contains(&plan.anew), "only the first picture is one where H.264 can begin: {}", plan.anew);
    assert_eq!(export(&p, &set(&p, &out)), Vec::<String>::new());
    same(&out, &[(&src, 0, 100), (&src, 95, 20)], "yuv420p");
    let p = project(&d, "30", &[(&src, 20, 100)]);
    assert!(refused(&p, &set(&p, &out)).text.starts_with("Nearly everything"));
    clear(&d);
}

#[test]
fn cancel_does_not_wait_for_ffmpeg() {
    let prog = Progress::default();
    let start = std::time::Instant::now();
    std::thread::scope(|s| {
        s.spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(300));
            prog.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        });
        let mut c = ffmpeg();
        c.args(["-re", "-f", "lavfi", "-i", "color=black:s=16x16:d=60", "-f", "rawvideo", "pipe:1"]);
        assert_eq!(make::heard(c, &prog).map(|o| o.0.len()), Err(crate::export::CANCELLED.to_string()));
    });
    assert!(start.elapsed().as_secs() < 20);
}
