use super::*;
use crate::audio::Bank;
use crate::media::tests::{clear, counter, dir, make};
use crate::model::fuzz::{Dice, Seeds, start, step};
use crate::render::Gpu;

fn renderer() -> Renderer {
    Renderer::new(Gpu::headless().unwrap())
}

fn read(p: &Project, to: Program) -> (Cuts, BTreeMap<Lost, Vec<String>>) {
    let mut r = renderer();
    let mut c = Cutting::new(to, &mut r);
    c.read(p, "Film");
    (c.cuts, c.lost)
}

fn write(p: &Project, to: Program) -> String {
    let cuts = read(p, to).0;
    match to {
        Program::Edl => edl::write(&cuts).into_iter().map(|l| l.1).collect(),
        Program::FinalCut => fcpxml::write(&cuts),
        to => xmeml::write(&cuts, to),
    }
}

/// what stands in every tag of this name, in order
fn all<'a>(text: &'a str, tag: &str) -> Vec<&'a str> {
    let open = format!("<{tag}>");
    text.split(&open).skip(1).map(|t| t.split("</").next().unwrap()).collect()
}

/// the values of an attribute in every tag of this name
fn with<'a>(text: &'a str, tag: &str, name: &str) -> Vec<&'a str> {
    let (open, name) = (format!("<{tag} "), format!(" {name}=\""));
    let tags = text.split(&open).skip(1).map(|t| t.split('>').next().unwrap());
    tags.filter_map(|t| t.split(&name).nth(1).or(t.strip_prefix(&name[1..])).map(|v| v.split('"').next().unwrap())).collect()
}

/// random edits of files that are not there
fn random(seed: u64, rates: usize) -> Project {
    let (mut p, mut d) = (start(), Dice::new(seed));
    p.media.iter_mut().for_each(|m| m.path = format!("/films/{}.mp4", m.id).into());
    p.set_fps(Fps::usual()[d.below(rates)]);
    (0..40).for_each(|_| _ = step(&mut p, &mut d));
    p
}

const fn fps(num: u32, den: u32) -> Fps {
    Fps { num, den }
}

/// a film with one file of this rate, a minute long
fn film(line: Fps, file: Fps) -> (Project, Id) {
    let mut p = Project { fps: line, magnetic: false, linked: false, ..Default::default() };
    let id = p.id();
    let sounds = vec![Sound { name: String::new(), channels: 2 }];
    let more = Media { video: true, audio: true, sounds, ..Default::default() };
    p.media.push(Media { id, path: "/films/a.mp4".into(), name: "a.mp4".into(), dur: 60.0, w: 1920, h: 1080, fps: file.f64(), ..more });
    (p, id)
}

fn put(p: &mut Project, track: usize, media: Id, start: i64, len: i64, src_in: f64) -> Id {
    let id = p.id();
    p.tracks[track].clips.push(Clip { src_in, ..Clip::new(id, Kind::Media(media), start, len) });
    id
}

#[test]
fn a_clock_that_drops_leaves_out_numbers_and_no_frames() {
    for (n, text) in [
        (0, "00:00:00;00"),
        (1799, "00:00:59;29"),
        (1800, "00:01:00;02"),
        (17981, "00:09:59;29"),
        (17982, "00:10:00;00"),
        (107_892, "01:00:00;00"),
    ] {
        assert_eq!(clock(n, 30, true), text);
    }
    assert_eq!((clock(3599, 60, true), clock(3600, 60, true)), ("00:00:59;59".into(), "00:01:00;04".into()));
    assert_eq!(clock(90_000 + 12, 25, false), "01:00:00:12");
}

#[test]
fn any_path_becomes_an_address() {
    let a = |p: &str| address(Path::new(p), "localhost");
    assert_eq!(a(r"C:\Videos\My film #1 & 100%.mp4"), "file://localhost/C%3A/Videos/My%20film%20%231%20%26%20100%25.mp4");
    assert_eq!(a("/home/me/Фильм ä.mov"), "file://localhost/home/me/%D0%A4%D0%B8%D0%BB%D1%8C%D0%BC%20%C3%A4.mov");
    assert_eq!(a(r"\\server\share\a.mov"), "file://server/share/a.mov");
    assert_eq!(address(Path::new("/Volumes/a b/c.mov"), ""), "file:///Volumes/a%20b/c.mov");
    // a backslash is a letter like any other where paths begin with a slash
    assert_eq!(a("/a\\b"), "file://localhost/a%5Cb");
}

#[test]
fn names_of_strangers_stay_names() {
    let (mut p, m) = film(fps(25, 1), fps(25, 1));
    p.media[0].name = "a\"><clipitem>&\u{1}b.mp4".into();
    put(&mut p, 0, m, 0, 10, 0.0);
    for to in [Program::Premiere, Program::FinalCut] {
        let text = write(&p, to);
        assert!(text.contains("a&quot;&gt;&lt;clipitem&gt;&amp;b.mp4") && !text.contains("\"><clipitem>"), "{text}");
    }
    p.media[0].name = "a\n001  AX V C".into();
    assert!(write(&p, Program::Edl).contains("* FROM CLIP NAME: a 001  AX V C\n"));
}

#[test]
fn cuts_arrive_to_the_frame() {
    let (mut p, m) = film(fps(25, 1), fps(50, 1));
    put(&mut p, 0, m, 0, 50, 2.02); // picture 101 of the file
    let c = put(&mut p, 0, m, 75, 25, 10.0);
    p.clip_mut(c).unwrap().speed = 2.0;
    let c = put(&mut p, 0, m, 100, 25, 20.0);
    p.clip_mut(c).unwrap().reverse = true;
    let c = put(&mut p, 0, m, 125, 50, 4.0);
    p.clip_mut(c).unwrap().freeze = true;

    let text = write(&p, Program::Premiere);
    // each clip stands there three times: its picture, left and right
    let first = |tag| all(&text, tag);
    assert_eq!(first("start")[..4], ["0", "75", "100", "125"]);
    assert_eq!(first("end")[..4], ["50", "100", "125", "175"]);
    assert_eq!(first("in")[..3], ["51", "125", "975"]);
    assert_eq!(first("out")[..3], ["101", "150", "1000"]);
    let ticks = |secs: f64| ((secs * 254_016_000_000.0).round() as i64).to_string();
    // backwards it counts from the end of the file: 21 s from the beginning are 39 s from there
    assert_eq!(first("pproTicksIn")[..3], [ticks(2.02), ticks(10.0), ticks(39.0)]);
    assert_eq!(first("pproTicksOut")[..3], [ticks(4.02), ticks(12.0), ticks(40.0)]);
    // the picture that stands still is never left: number 200, from 4 s to 4.02 s
    let held = [first("pproTicksIn")[3], first("pproTicksOut")[3]].map(|t| t.parse::<f64>().unwrap() / 254_016_000_000.0);
    assert!(held[0] > 4.0 && held[0] < held[1] && held[1] < 4.02, "{held:?}");

    // Resolve counts the pictures of the file
    let text = write(&p, Program::Resolve);
    assert_eq!(all(&text, "in")[..3], ["101", "250", "1950"]);
    assert_eq!(all(&text, "out")[..3], ["201", "300", "2000"]);
    assert!(!text.contains("ppro") && !text.contains("Premiere"));

    let text = write(&p, Program::FinalCut);
    assert_eq!(with(&text, "asset-clip", "offset"), ["0s", "3s", "4s", "5s"]);
    assert_eq!(with(&text, "asset-clip", "duration"), ["2s", "1s", "1s", "2s"]);
    assert_eq!(with(&text, "asset-clip", "start"), ["101/50s", "5s", "39s", "0s"]);
    assert_eq!(with(&text, "gap", "duration"), ["1s"]);
    assert_eq!(with(&text, "timept", "time"), ["0s", "30s", "0s", "60s", "0s", "2s"]);
    assert_eq!(with(&text, "timept", "value"), ["0s", "60s", "60s", "0s", "401/100s", "401/100s"]);

    let text = write(&p, Program::Edl);
    for line in [
        "001  A        AA/V  C        00:00:02:01 00:00:04:01 00:00:00:00 00:00:02:00\n",
        "002  A        AA/V  C        00:00:10:00 00:00:12:00 00:00:03:00 00:00:04:00\nM2   A              050.0                00:00:10:00\n",
        "003  A        AA/V  C        00:00:20:00 00:00:21:00 00:00:04:00 00:00:05:00\nM2   A              -025.0                00:00:21:00\n",
        "004  A        V     C        00:00:04:00 00:00:04:01 00:00:05:00 00:00:07:00\nM2   A              000.0                00:00:04:00\n",
    ] {
        assert!(text.contains(line), "{line}{text}");
    }
}

#[test]
fn a_crossfade_has_its_pictures_on_both_sides() {
    let (mut p, m) = film(fps(25, 1), fps(25, 1));
    put(&mut p, 0, m, 0, 50, 4.0);
    let b = put(&mut p, 0, m, 50, 50, 20.0);
    p.clip_mut(b).unwrap().trans = Some(Trans::new("to_dissolve", 10));
    let text = write(&p, Program::Premiere);
    assert_eq!((&all(&text, "start")[..3], &all(&text, "end")[..3]), (&["0", "45", "-1"][..], &["-1", "55", "100"][..]));
    assert_eq!((&all(&text, "in")[..2], &all(&text, "out")[..2]), (&["100", "495"][..], &["155", "550"][..]));
    assert_eq!(all(&text, "alignment")[0], "center");

    // one that begins at its cut is in the middle of a later one in Final Cut, and looks the same
    p.clip_mut(b).unwrap().trans.as_mut().unwrap().sits = Sits::After;
    let text = write(&p, Program::Resolve);
    assert_eq!((all(&text, "alignment")[0], all(&text, "in")[1]), ("start", "500"));
    let text = write(&p, Program::FinalCut);
    assert_eq!(with(&text, "asset-clip", "duration"), ["11/5s", "9/5s"]);
    assert_eq!(with(&text, "asset-clip", "start"), ["4s", "101/5s"]);
    assert_eq!((with(&text, "transition", "offset"), with(&text, "transition", "duration")), (vec!["2s"], vec!["2/5s"]));
    let text = write(&p, Program::Edl);
    assert!(text.contains("002  A        AA/V  C        00:00:06:00 00:00:06:00 00:00:02:00 00:00:02:00\n002  A        AA/V  D    010 00:00:20:00 00:00:22:00 00:00:02:00 00:00:04:00\n"), "{text}");

    // the file of the first one ends 4 frames behind its cut
    p.tracks[0].clips[0].src_in = 60.0 - 2.0 - 0.16;
    let (cuts, lost) = read(&p, Program::Premiere);
    assert_eq!(cuts.lines[0].video[0].items[1].turn, (0, 4));
    assert_eq!(lost[&Lost::Short], ["a.mp4"]);
}

#[test]
fn place_size_and_loudness_arrive_with_their_keys() {
    let (mut p, m) = film(fps(25, 1), fps(25, 1));
    (p.media[0].w, p.media[0].h) = (3840, 2160);
    let id = put(&mut p, 0, m, 0, 100, 1.0);
    let c = p.clip_mut(id).unwrap();
    c.anim(Param::X).v = 0.25;
    c.anim(Param::Y).v = -0.1;
    c.anim(Param::Rotation).v = 30.0;
    c.anim(Param::Opacity).v = 0.5;
    c.gain = -6.0;
    let text = write(&p, Program::Premiere);
    // half a pixel of the canvas for each of the file. 480 pixels to the right are an eighth of its 3840
    for (tag, v) in [("scale", "50"), ("rotation", "30"), ("opacity", "50"), ("level", "0.501187")] {
        let after = text.split(&format!("<parameterid>{tag}</parameterid>")).nth(1).unwrap();
        assert_eq!(all(after, "value")[0].parse::<f32>().unwrap(), v.parse::<f32>().unwrap(), "{tag}");
    }
    assert_eq!((all(&text, "horiz")[0], all(&text, "vert")[0]), ("0.125", "-0.05"));
    let text = write(&p, Program::FinalCut);
    assert_eq!(with(&text, "adjust-transform", "position"), ["44.44445 10"]);
    assert_eq!((with(&text, "adjust-transform", "scale"), with(&text, "adjust-transform", "rotation")), (vec!["1 1"], vec!["-30"]));
    assert_eq!((with(&text, "adjust-blend", "amount"), with(&text, "adjust-volume", "amount")), (vec!["0.5"], vec!["-6dB"]));

    let c = p.clip_mut(id).unwrap();
    c.anim(Param::X).keys = vec![Key { t: 10, v: 0.0, ease: Ease::Linear }, Key { t: 60, v: 0.5, ease: Ease::Linear }];
    (c.fade_in, c.gain) = (20, 0.0);
    let text = write(&p, Program::Premiere);
    let after = text.split("<parameterid>center</parameterid>").nth(1).unwrap().split("</parameter>").next().unwrap();
    assert_eq!(all(after, "when"), ["25", "35", "85", "124"]);
    assert_eq!(all(after, "horiz"), ["0", "0", "0", "0.25", "0.25"]);
    let after = text.split("<parameterid>level</parameterid>").nth(1).unwrap().split("</parameter>").next().unwrap();
    assert_eq!((all(after, "when"), &all(after, "value")[1..]), (vec!["25", "45", "125"], &["0", "1", "1"][..]));
    let text = write(&p, Program::FinalCut);
    let after = text.split("<param name=\"position\">").nth(1).unwrap().split("</param>").next().unwrap();
    assert_eq!(with(after, "keyframe", "time"), ["1s", "7/5s", "17/5s", "124/25s"]);
}

#[test]
fn what_stays_here_is_said_before() {
    let (mut p, m) = film(fps(30, 1), fps(30, 1));
    let a = put(&mut p, 0, m, 0, 60, 0.0);
    p.clip_mut(a).unwrap().add_effect(EffectKind::find("blur").unwrap());
    p.clip_mut(a).unwrap().name = "Blurred".into();
    let id = p.id();
    p.place_above(Clip::new(id, Kind::Adjust, 0, 60));
    let id = p.id();
    p.place_above(Clip::new(id, Kind::Text(TextStyle { text: "Hello".into(), ..Default::default() }), 0, 60));
    let (cuts, lost) = read(&p, Program::Premiere);
    assert_eq!(
        lost,
        [
            (Lost::Effects, vec!["Blurred".into()]),
            (Lost::Adjust, vec!["Adjustment layer".into()]),
            (Lost::Missing, vec!["a.mp4".to_string()])
        ]
        .into()
    );
    assert!(matches!(&cuts.lines[0].video[2].items[0].what, What::Text(s) if s.text == "Hello"));
    // it keeps its place under its name, switched off
    let text = write(&p, Program::Premiere);
    assert!(text.contains("<value>Adjustment layer</value>"));
    assert_eq!(read(&p, Program::Edl).1[&Lost::Title], ["Hello"]);
    p.clip_mut(a).unwrap().effects.clear();
    assert!(!read(&p, Program::FinalCut).1.contains_key(&Lost::Effects));
}

#[test]
fn every_sound_keeps_its_channels() {
    let (mut p, m) = film(fps(25, 1), fps(25, 1));
    p.media[0].sounds = [2, 1, 6].map(|channels| Sound { name: String::new(), channels }).into();
    let a = put(&mut p, 0, m, 0, 50, 0.0);
    p.clip_mut(a).unwrap().side = Channel::Right;
    let b = put(&mut p, 1, m, 0, 25, 0.0);
    p.clip_mut(b).unwrap().sound = 1;
    let c = put(&mut p, 1, m, 25, 25, 0.0);
    p.clip_mut(c).unwrap().sound = 2;
    let text = write(&p, Program::Premiere);
    // the picture, its one channel, and a track for each of 5.1, where a single channel comes out of both sides
    assert_eq!(text.matches("<track ").count(), 8);
    assert!(text.contains("premiereTrackType=\"5.1\"") && text.contains("premiereTrackType=\"Mono\""));
    let sources: Vec<&str> = text.split("<sourcetrack>").skip(1).map(|t| all(t, "trackindex")[0]).collect();
    assert_eq!(sources, ["2", "3", "4", "3", "5", "6", "7", "8", "9"]);
    let text = write(&p, Program::FinalCut);
    // what hangs on a clip stands before its own sounds
    let all_others = "4, 5, 6, 7, 8, 9";
    let sources = ["3", "1, 2", all_others, all_others, "1, 2", "3", "2", "1", "3", all_others];
    assert_eq!(with(&text, "audio-channel-source", "srcCh"), sources);
    assert_eq!(with(&text, "audio-channel-source", "active").len(), 7);
    assert_eq!(with(&text, "asset-clip", "srcEnable"), ["audio", "audio"]);
}

#[test]
fn a_compound_clip_is_a_timeline_in_the_timeline() {
    let (mut p, m) = film(fps(25, 1), fps(25, 1));
    let a = put(&mut p, 0, m, 0, 50, 3.0);
    let b = put(&mut p, 0, m, 50, 50, 10.0);
    p.make_compound(&[a, b].into()).unwrap();
    let text = write(&p, Program::Premiere);
    assert_eq!(with(&text, "sequence", "id"), ["sequence-2", "sequence-1", "sequence-1", "sequence-1"]);
    assert_eq!(all(&text, "duration").iter().filter(|d| **d == "100").count() > 3, true);
    let text = write(&p, Program::FinalCut);
    assert_eq!((with(&text, "ref-clip", "ref"), with(&text, "ref-clip", "duration")), (vec!["m1"], vec!["4s"]));
    assert_eq!(with(&text, "asset-clip", "start"), ["3s", "10s"]);
}

#[test]
fn files_keep_the_time_their_clock_shows() {
    let d = dir("exchange-clock");
    let file = d.join("Клип #1.mp4");
    let from = counter("30000/1001", 90);
    make(&from.iter().map(|s| s.as_str()).chain(["-timecode", "10:00:00;00"]).collect::<Vec<_>>(), &file);
    let mut p = Project { fps: fps(30000, 1001), magnetic: false, ..Default::default() };
    let id = p.id();
    p.media.push(Media { id, ..crate::media::probe(&file).unwrap() });
    put(&mut p, 0, id, 0, 30, 1001.0 * 30.0 / 30000.0);
    let text = write(&p, Program::Premiere);
    assert_eq!(all(&text, "string"), ["00;00;00;00", "10;00;00;00"]);
    assert_eq!((all(&text, "frame")[1], all(&text, "in")[0]), ("1078920", "30"));
    let text = write(&p, Program::FinalCut);
    // frames since midnight, and its own 30 on top
    assert_eq!((with(&text, "asset", "start"), with(&text, "asset-clip", "start")), (vec!["8999991/250s"], vec!["7200193/200s"]));
    assert!(write(&p, Program::Edl).contains("10:00:01;00 10:00:02;00 00:00:00;00 00:00:01;00"));
    clear(&d);
}

#[test]
fn what_can_not_go_along_becomes_a_file() {
    let d = dir("exchange-bake");
    let file = d.join("a & b.mp4");
    let from = ["-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=4", "-f", "lavfi", "-i", "sine=d=4:r=48000"];
    make(&[&from[..], &["-pix_fmt", "yuv420p", "-c:v", "libx264", "-c:a", "aac"]].concat(), &file);
    let mut p = Project { w: 320, h: 180, fps: fps(25, 1), magnetic: false, linked: false, ..Default::default() };
    let id = p.id();
    p.media.push(Media { id, ..crate::media::probe(&file).unwrap() });
    put(&mut p, 0, id, 0, 25, 0.0);
    let b = put(&mut p, 0, id, 25, 25, 2.0);
    let c = p.clip_mut(b).unwrap();
    c.trans = Some(Trans::new("to_dissolve", 10));
    c.add_effect(EffectKind::find("blur").unwrap());
    c.anim(Param::Scale).v = 0.5;
    c.anim(Param::Pan).v = -1.0;
    let gpu = Gpu::headless().unwrap();
    let wish = Wish { to: Program::Premiere, name: "Film".into(), folder: d.clone(), collect: true, bake: true, titles: false };
    let seen = preview(&p, &wish, &mut renderer());
    assert_eq!((seen.lost.clone(), seen.bakes, seen.clips), (vec![], 1, 2));
    let off = Wish { bake: false, ..wish.clone() };
    assert_eq!(
        preview(&p, &off, &mut renderer()).lost,
        [(Lost::Effects, vec!["a & b.mp4".to_string()]), (Lost::Pan, vec!["a & b.mp4".to_string()])]
    );

    let out = send(&p, &wish, gpu.clone(), &Bank::default(), &Progress::default()).unwrap();
    let home = out.parent().unwrap();
    assert!(out.ends_with("Film/Film.xml") && home.join("Media/a & b.mp4").is_file() && home.join("Film.rustcut").is_file());
    let text = std::fs::read_to_string(&out).unwrap();
    assert_eq!(all(&text, "pathurl").len(), 3, "{text}");
    for url in all(&text, "pathurl") {
        assert!(url.contains("/Film/Media/a%20%26%20b.mp4") || url.contains("/Film/Clips/a%20%26%20b.mp4%20"), "{url}");
    }
    // its picture, and the crossfade begins 5 frames before the clip
    let film = crate::media::probe(&home.join("Clips/a & b.mp4 001.mov")).unwrap();
    assert_eq!((film.w, film.h, film.alpha, (film.dur * 25.0).round()), (320, 180, true, 30.0));
    assert_eq!(
        (&all(&text, "start")[..3], &all(&text, "in")[..2], &all(&text, "out")[..2]),
        (&["0", "20", "-1"][..], &["0", "0"][..], &["30", "30"][..])
    );
    // it is smaller in the file already, and only its left side is heard there
    assert!(!text.contains("<name>Basic Motion</name>") && !text.contains("<name>Blur"));
    let sound = crate::media::probe(&home.join("Clips/a & b.mp4 002.wav")).unwrap();
    assert_eq!((sound.video, sound.audio, (sound.dur * 25.0).round()), (false, true, 30.0));

    // nobody's files are touched, and a stop leaves nothing
    let again =
        send(&p, &Wish { collect: false, bake: false, ..wish.clone() }, gpu.clone(), &Bank::default(), &Progress::default()).unwrap();
    assert_eq!(again, d.join("Film.xml"));
    let on = Progress::default();
    on.stop();
    let list = || std::fs::read_dir(&d).unwrap().count();
    let before = list();
    assert_eq!(send(&p, &wish, gpu, &Bank::default(), &on).unwrap_err(), crate::export::CANCELLED);
    assert_eq!(list(), before);
    clear(&d);
}

/// What the writers wrote goes back into frames and seconds, and has to be what the project says.
#[test]
fn random_projects_arrive_as_they_are() {
    for seed in Seeds::new(12) {
        let p = random(seed, 11);
        for to in Program::ALL.map(|a| a.0) {
            let (cuts, _) = read(&p, to);
            let line = cuts.lines.last().unwrap();
            let q = p.ended().unwrap_or(p.clone());
            let clips = q.tracks.iter().filter(|t| !t.captions).flat_map(|t| t.clips.iter().map(move |c| (c, t.kind == TrackKind::Audio)));
            for (c, sound) in clips.filter(|(c, _)| !c.unseen()) {
                let media = q.media_of(c);
                let silent = c.muted || c.freeze;
                if media.is_some_and(|m| !m.video && !m.still && (silent || !m.audio)) && !sound || sound && media.is_none_or(|m| !m.audio)
                {
                    continue;
                }
                let off = c.off || sound && silent;
                let found = line.video.iter().chain(&line.audio).flat_map(|r| &r.items).any(|i| {
                    let same = (i.start, i.len, i.off) == (c.start, c.len, off) && i.name == q.called(c);
                    let moving = media.is_some_and(|m| !m.still && !m.is_line()) && !c.freeze;
                    let near = |k: i64| (i.source(k, q.fps) - c.moment(k as f64, q.fps)).abs() < 1.0 / 30.0 + 0.003;
                    same && (!moving || near(0) && near(c.len))
                });
                let close: Vec<_> = line.video.iter().chain(&line.audio).flat_map(|r| &r.items).filter(|i| i.start == c.start).collect();
                assert!(
                    found,
                    "{to:?}: {} at {} for {} is not there, speed {} from {}, but {close:?}",
                    q.called(c),
                    c.start,
                    c.len,
                    c.speed,
                    c.src_in
                );
            }
        }
    }
}

/// Files for other readers, and what has to be in them: RUSTCUT_TIMELINES=folder cargo test for_other_readers -- --ignored
#[test]
#[ignore]
fn for_other_readers() {
    let to = PathBuf::from(std::env::var("RUSTCUT_TIMELINES").unwrap());
    let mut all = vec![];
    for (n, line) in Fps::usual().into_iter().take(8).enumerate() {
        for (k, file) in Fps::usual().into_iter().take(8).enumerate() {
            let (mut p, m) = film(line, file);
            let second = line.f64().round() as i64;
            put(&mut p, 0, m, 0, second * 2, file.secs(37));
            let c = put(&mut p, 0, m, second * 2, second * 3, file.secs(300));
            p.clip_mut(c).unwrap().trans = Some(Trans::new("to_dissolve", 10));
            let c = put(&mut p, 0, m, second * 6, second, file.secs(100));
            p.clip_mut(c).unwrap().speed = 2.0;
            let c = put(&mut p, 0, m, second * 7, second, file.secs(200));
            p.clip_mut(c).unwrap().reverse = true;
            put(&mut p, 1, m, second, second * 4, file.secs(50));
            p.markers.push(Marker { t: second * 3, name: "Here & there".into(), ..Default::default() });
            all.push((format!("rate-{n}-{k}"), p));
        }
    }
    for seed in 1..60 {
        let p = random(seed, 8);
        all.push((format!("seed-{seed}"), p.ended().unwrap_or(p)));
    }
    for (name, p) in all {
        for (program, _) in Program::ALL {
            std::fs::write(to.join(format!("{name}.{program:?}.{}", program.ext())), write(&p, program)).unwrap();
        }
        let clips = |t: &Track| {
            let clip = |c: &Clip| {
                let m = p.media_of(c);
                let moving = m.is_some_and(|m| !m.still && !m.is_line()) && !c.freeze && !c.bent();
                let ends = [0.0, c.len as f64].map(|k| c.moment(k, p.fps));
                let seen = t.kind == TrackKind::Video && m.is_none_or(|m| m.video || m.still);
                serde_json::json!({ "start": c.start, "len": c.len, "ends": ends, "moving": moving, "unseen": c.unseen(),
                    "off": c.off || t.kind == TrackKind::Audio && (c.muted || c.freeze),
                    "seen": seen, "heard": m.is_some_and(|m| m.audio) && (t.kind == TrackKind::Audio || !c.muted && !c.freeze), "name": p.called(c), "file": m.is_some_and(|m| !m.is_line()), "trans": c.trans.is_some() })
            };
            serde_json::json!({ "audio": t.kind == TrackKind::Audio, "gone": if t.kind == TrackKind::Audio { !p.hears(t) } else { t.hide }, "captions": t.captions, "under": t.under, "clips": t.clips.iter().map(clip).collect::<Vec<_>>() })
        };
        let about = serde_json::json!({ "num": p.fps.num, "den": p.fps.den, "tracks": p.tracks.iter().map(clips).collect::<Vec<_>>() });
        std::fs::write(to.join(format!("{name}.json")), about.to_string()).unwrap();
    }
}
