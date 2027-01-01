use super::fuzz::{Dice, Seeds};
use super::*;
use std::collections::BTreeSet;
use std::sync::Arc;

fn glance(lively: f32, like: u8) -> Glance {
    let sign = std::array::from_fn(|i| like.wrapping_mul(37).wrapping_add((i as u8).wrapping_mul(like | 1)));
    Glance { light: 0.5, spread: 0.2, sharp: Some(0.8), camera: Some([0.0; 2]), moves: lively * 0.05, at: [[16; 16]; 2], sign }
}

/// A file of one shot that looks like nothing else, this lively at each second. `bad`: from when to when it has which flaw.
fn film(secs: f64, like: u8, lively: &dyn Fn(f64) -> f32, bad: &[(f64, f64, Unfit)]) -> Footage {
    let one = |i: usize| {
        let t = i as f64 * GLANCE;
        let mut g = glance(lively(t), like);
        match bad.iter().find(|b| (b.0 - 1e-6..b.1 - 1e-6).contains(&t)).map(|b| b.2) {
            Some(Unfit::Dark) => (g.light, g.spread) = (0.01, 0.01),
            Some(Unfit::Blurred) => g.sharp = Some(0.1),
            Some(Unfit::Shaky) => g.camera = Some([if i.is_multiple_of(2) { 0.03 } else { -0.03 }, 0.0]),
            Some(Unfit::Still) => g.moves = 0.0,
            _ => {}
        }
        g
    };
    Footage {
        parts: vec![Stretch {
            from: 0.0,
            to: secs,
            step: GLANCE,
            glances: (0..(secs / GLANCE).round() as usize).map(one).collect(),
            cuts: vec![],
        }],
    }
}

/// 120 beats a minute in bars of four, quiet until beat `lets_go`.
pub fn tune(beats: usize, lets_go: usize) -> Tune {
    let at: Vec<f64> = (0..beats).map(|i| 0.013 + i as f64 * 0.5).collect();
    let n = (beats as f64 * 0.5 / GLANCE) as usize;
    let go = at.get(lets_go).copied().unwrap_or(f64::MAX);
    let db = |i: usize, a: f32, b: f32| if i as f64 * GLANCE + 0.05 < go { a } else { b };
    Tune {
        beats: Beats { at, bar: 4, first: 0 },
        loud: (0..n).map(|i| db(i, -26.0, -10.0)).collect(),
        low: (0..n).map(|i| db(i, -50.0, -14.0)).collect(),
    }
}

fn media(id: Id, dur: f64) -> Media {
    Media {
        id,
        name: format!("{id}.mp4"),
        path: format!("{id}.mp4").into(),
        dur,
        w: 1920,
        h: 1080,
        fps: 30.0,
        video: true,
        audio: true,
        ..Default::default()
    }
}

/// So many files and a song of 64 s, which has the number 1.
fn project(files: &[f64]) -> Project {
    let mut p = Project::default();
    p.media.push(Media { id: 1, name: "song.mp3".into(), path: "song.mp3".into(), dur: 64.0, audio: true, ..Default::default() });
    p.media.extend(files.iter().enumerate().map(|(i, d)| media(i as Id + 2, *d)));
    p.next_id = files.len() as Id + 2;
    p
}

fn open(p: &Project, told: &MadeOf) -> Project {
    let mut p = p.clone();
    assert!(p.open_line(told.line));
    p
}

/// everything a rough cut promises, whatever went in
fn sound(p: &Project, told: &MadeOf) {
    let clips = &p.tracks[p.of_kind(TrackKind::Video)[0]].clips;
    assert_eq!((clips.len(), clips[0].start), (told.shots, 0));
    assert!(clips.windows(2).all(|w| w[0].end() == w[1].start), "no gap");
    let beats = p.beat_frames(&BTreeSet::new(), 1);
    if told.beat {
        let far = clips[1..].iter().map(|c| beats.iter().map(|b| (b - c.start).abs()).min().unwrap()).max().unwrap_or(0);
        assert_eq!(far, 0, "a cut beside its beat");
    }
    let mut used: Vec<(Id, f64, f64)> = clips
        .iter()
        .filter(|c| !p.media_of(c).unwrap().still)
        .map(|c| (c.media().unwrap(), c.part(p.fps)))
        .map(|(m, p)| (m, p.0, p.1))
        .collect();
    used.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    assert!(used.windows(2).all(|w| w[0].0 != w[1].0 || w[0].2 <= w[1].1 + 1e-6), "a moment twice: {used:?}");
    for c in clips {
        let m = p.media_of(c).unwrap();
        let (a, b) = c.part(p.fps);
        assert!(m.still || a >= -1e-6 && b <= m.dur + 0.04, "{a} {b} of {}", m.dur);
    }
}

#[test]
fn the_moment_a_song_lets_go_is_found() {
    assert_eq!(tune(128, 64).drop(), Some(64));
    assert_eq!(tune(128, 32).drop(), Some(32));
    assert_eq!(tune(128, 999).drop(), None);
    assert_eq!(Tune::default().drop(), None);
}

#[test]
fn good_parts_on_every_beat_and_the_best_on_the_drop() {
    let mut p = project(&[60.0; 8]);
    let before = p.clone();
    let bad = [(4.0, 7.0, Unfit::Dark), (13.0, 15.0, Unfit::Blurred), (16.0, 19.0, Unfit::Shaky), (20.0, 24.0, Unfit::Still)];
    // file 6 has the liveliest moment of all from second 7.5 to 9.5
    let all: Vec<(Id, Arc<Footage>)> = (0..8u8)
        .map(|i| {
            let much =
                move |t: f64| if i == 4 && (7.5..9.5).contains(&t) { 3.0 } else { 0.2 + 0.1 * ((t * 0.7 + i as f64).sin() as f32 + 1.0) };
            (i as Id + 2, Arc::new(film(60.0, i + 1, &much, &bad)))
        })
        .collect();
    let t = tune(128, 64);
    for (mood, secs, least) in
        [(Mood::Calm, 30.0, 4), (Mood::Lively, 30.0, 9), (Mood::Hard, 30.0, 18), (Mood::Hard, 15.0, 9), (Mood::Lively, 60.0, 20)]
    {
        let mut cuts = vec![];
        for seed in 0..5 {
            let wish = Wish { secs: Some(secs), mood, seed, ..Default::default() };
            let told = p.rough_cut(&all, Some((1, &t)), &wish).unwrap();
            let q = open(&p, &told);
            sound(&q, &told);
            let clips = &q.tracks[0].clips;
            println!(
                "{mood:?} {secs} s, {seed}: {} shots, {:.1} s, {:?}",
                told.shots,
                told.secs,
                clips.iter().map(|c| c.len).collect::<Vec<_>>()
            );
            assert!(told.secs <= secs && told.secs > secs - 2.1 && told.shots >= least && !told.short);
            assert!(clips.windows(2).all(|w| w[0].media() != w[1].media()), "two of one file beside each other");
            // not one picture of a bad part
            for c in clips {
                let (a, b) = c.part(q.fps);
                assert!(bad.iter().all(|x| b <= x.0 + 1e-6 || a >= x.1 - 1e-6), "{a} to {b}");
            }
            let drop = (told.drop.unwrap() * 30.0).round() as i64;
            let c = clips.iter().find(|c| c.start == drop).expect("a cut where it lets go");
            assert!(c.media() == Some(6) && c.part(q.fps).0 < 9.5 && c.part(q.fps).1 > 7.5, "{:?}", c.part(q.fps));
            let pace = |loud: bool| {
                let some: Vec<i64> = clips.iter().filter(|c| (c.start >= drop) == loud).map(|c| c.len).collect();
                some.iter().sum::<i64>() as f64 / some.len() as f64
            };
            assert!(mood == Mood::Calm || pace(true) < pace(false), "{} {}", pace(true), pace(false));
            cuts.push(clips.iter().map(|c| (c.media(), (c.src_in * 10.0) as i64)).collect::<BTreeSet<_>>());
        }
        for i in 1..5 {
            let same = cuts[0].intersection(&cuts[i]).count();
            assert!(same * 2 < cuts[0].len().max(4), "another one is another one: {same} of {}", cuts[0].len());
        }
    }
    // the same wish is the same cut, and the open timeline is as it was
    assert_eq!((&p.tracks, p.w, p.h), (&before.tracks, before.w, before.h));
    let told = p.rough_cut(&all, None, &Wish { secs: Some(15.0), ..Default::default() }).unwrap();
    assert_eq!(told.left, [(Unfit::Dark, 8), (Unfit::Blurred, 8), (Unfit::Shaky, 8), (Unfit::Still, 8)].into());
    p.check().unwrap();
}

#[test]
fn what_is_said_is_not_cut_in_two() {
    let mut p = project(&[40.0, 40.0]);
    let word = |t: f64, text: &str| Said { text: text.into(), start: (t * 1000.0) as i64, end: (t * 1000.0) as i64 + 380, sure: 90 };
    // sentences of 2.3 s, one second apart
    let words: Vec<Said> = (0..11)
        .flat_map(|s| (0..6).map(move |w| (s, w)))
        .map(|(s, w)| word(1.0 + s as f64 * 3.3 + w as f64 * 0.4, if w == 5 { "end." } else { "word" }))
        .collect();
    let said: Vec<(f64, f64)> = words.chunks(6).map(|w| (w[0].start as f64 / 1000.0, w[5].end as f64 / 1000.0)).collect();
    p.media[1].talks = vec![Talk { words: Arc::new(words), ..Default::default() }];
    let all: Vec<(Id, Arc<Footage>)> = [2u8, 3].map(|i| (i as Id, Arc::new(film(40.0, i, &|t| 0.3 + 0.1 * (t.sin() as f32), &[])))).into();
    for (mood, own) in
        [(Mood::Calm, OwnSound::Keep), (Mood::Lively, OwnSound::Keep), (Mood::Hard, OwnSound::Keep), (Mood::Hard, OwnSound::Quiet)]
    {
        let told = p.rough_cut(&all, Some((1, &tune(128, 64))), &Wish { secs: Some(30.0), mood, own, ..Default::default() }).unwrap();
        let q = open(&p, &told);
        sound(&q, &told);
        let parts: Vec<(f64, f64)> = q.tracks[0].clips.iter().filter(|c| c.media() == Some(2)).map(|c| c.part(q.fps)).collect();
        let inside = |s: &(f64, f64), p: &(f64, f64)| s.0 >= p.0 - 0.05 && s.1 <= p.1 + 0.05;
        for s in &said {
            assert!(parts.iter().all(|p| p.1 <= s.0 + 0.05 || p.0 >= s.1 - 0.05 || inside(s, p)), "{s:?} is cut by {parts:?}");
        }
        let whole = said.iter().filter(|s| parts.iter().any(|p| inside(s, p))).count();
        println!("{mood:?} {own:?}: {whole} sentences");
        assert!(own != OwnSound::Keep || whole >= 2);
        assert_eq!(q.tracks[1].duck.by.is_empty(), own != OwnSound::Keep);
    }
}

#[test]
fn shapes_photos_and_what_is_there_twice() {
    let mut p = project(&[20.0; 5]);
    (p.media[2].w, p.media[2].h) = (1080, 1920);
    (p.media[3].w, p.media[3].h) = (1440, 1080);
    // number 6 is a copy of number 5
    let mut all: Vec<(Id, Arc<Footage>)> =
        [1u8, 2, 3, 4, 4].iter().zip(2..).map(|(like, id)| (id, Arc::new(film(20.0, *like, &|_| 0.5, &[])))).collect();
    for g in &mut Arc::make_mut(&mut all[0].1).parts[0].glances {
        // one on the left, and a little more on the right
        g.at[0] = [0, 0, 110, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 145, 0, 0];
    }
    let told = p.rough_cut(&all, None, &Wish { secs: Some(60.0), tall: true, own: OwnSound::Mute, ..Default::default() }).unwrap();
    assert_eq!(told.left, [(Unfit::Twice, 1)].into());
    let q = open(&p, &told);
    assert_eq!((q.w, q.h), (1080, 1920));
    let of = |id: Id| q.tracks[0].clips.iter().find(|c| c.media() == Some(id)).unwrap();
    assert!((of(2).get(Param::Scale, 0.0) - 3.1605).abs() < 0.001 && of(2).muted);
    // all of the one on the right is seen, and not the nothing between the two
    let x = 0.5 - of(2).get(Param::X, 0.0) / 3.1605;
    assert!(x - 0.5 / 3.1605 < 13.0 / 16.0 && x + 0.5 / 3.1605 > 14.0 / 16.0, "{x}");
    assert_eq!(of(3).get(Param::Scale, 0.0), 1.0);
    let told = p.rough_cut(&all, None, &Wish { secs: Some(60.0), ..Default::default() }).unwrap();
    let wide = open(&p, &told);
    let of = |id: Id| wide.tracks[0].clips.iter().find(|c| c.media() == Some(id)).unwrap();
    assert!(of(3).effects.iter().any(|e| e.kind == "backdrop") && of(4).get(Param::Scale, 0.0) > 1.3);

    // photos only: each once, moving, and no longer than one likes to look
    let mut p = project(&[0.0; 9]);
    p.media[1..].iter_mut().for_each(|m| (m.still, m.audio) = (true, false));
    let all: Vec<(Id, Arc<Footage>)> = (0..9u8).map(|i| (i as Id + 2, Arc::new(film(0.1, i + 1, &|_| 0.0, &[])))).collect();
    let told = p.rough_cut(&all, Some((1, &tune(128, 64))), &Wish { secs: None, mood: Mood::Calm, ..Default::default() }).unwrap();
    let q = open(&p, &told);
    sound(&q, &told);
    let clips = &q.tracks[0].clips;
    println!("{:?}", clips.iter().map(|c| c.len).collect::<Vec<_>>());
    assert_eq!((clips.len(), clips.iter().map(|c| c.media()).collect::<BTreeSet<_>>().len()), (9, 9));
    assert!(clips.iter().all(|c| c.len <= 180 && c.edit.as_ref().is_some_and(|e| e.key == "photo_move")));
}

#[test]
fn little_footage_and_odd_songs() {
    let good = |secs: f64, like: u8| Arc::new(film(secs, like, &|t| 0.4 + 0.2 * t.sin() as f32, &[]));
    let t = tune(128, 64);
    let wish = |secs| Wish { secs, ..Default::default() };
    // one file
    let mut p = project(&[90.0]);
    let told = p.rough_cut(&[(2, good(90.0, 1))], Some((1, &t)), &wish(Some(30.0))).unwrap();
    sound(&open(&p, &told), &told);
    assert!(told.secs > 27.0 && told.drop.is_some());
    // it is over before: shorter, and nothing twice
    let mut p = project(&[5.0, 4.0]);
    let all = [(2, good(5.0, 1)), (3, good(4.0, 2))];
    let told = p.rough_cut(&all, Some((1, &t)), &wish(Some(60.0))).unwrap();
    sound(&open(&p, &told), &told);
    assert!(told.short && (4.0..9.0).contains(&told.secs), "{}", told.secs);
    // no song, no length
    let told = p.rough_cut(&all, None, &wish(None)).unwrap();
    assert!(!told.short && !told.beat && (4.0..9.0).contains(&told.secs));
    // no beat in the song
    let quiet = Tune { beats: Beats::default(), ..t.clone() };
    let told = p.rough_cut(&all, Some((1, &quiet)), &wish(None)).unwrap();
    assert!(!told.beat && told.secs > 4.0);
    // shorter than a beat, black, or nothing at all
    let mut p = project(&[0.2, 0.3]);
    assert!(p.rough_cut(&[(2, good(0.2, 1)), (3, good(0.3, 2))], Some((1, &t)), &wish(None)).is_err());
    let mut p = project(&[9.0]);
    assert!(p.rough_cut(&[(2, Arc::new(film(9.0, 1, &|_| 1.0, &[(0.0, 9.0, Unfit::Dark)])))], None, &wish(None)).is_err());
    assert!(p.rough_cut(&[], None, &wish(None)).is_err() && p.media.len() == 2);
    // everything is blurred, and that is better than nothing
    let told = p.rough_cut(&[(2, Arc::new(film(9.0, 1, &|_| 1.0, &[(0.0, 9.0, Unfit::Blurred)])))], None, &wish(None)).unwrap();
    assert!(told.secs > 5.0 && told.left[&Unfit::Blurred] == 1);
}

/// Files and songs of every kind: whatever comes out keeps its promises and can be saved.
#[test]
fn random_footage_makes_a_sound_cut() {
    for seed in Seeds::new(150) {
        let mut d = Dice::new(seed);
        let (p, all, t, wish) = some(&mut d);
        let mut p = p;
        let song = d.yes().then_some((1, &t));
        let Ok(told) = p.rough_cut(&all, song, &wish) else { continue };
        p.check().unwrap();
        sound(&open(&p, &told), &told);
    }
}

fn some(d: &mut Dice) -> (Project, Vec<(Id, Arc<Footage>)>, Tune, Wish) {
    let n = 1 + d.below(12);
    let secs: Vec<f64> = (0..n).map(|_| [0.2, 0.7, 3.0, 12.0, 60.0][d.below(5)] + d.below(100) as f64 / 37.0).collect();
    let mut p = project(&secs);
    p.fps = Fps::usual()[d.below(11)];
    let flaws = [Unfit::Dark, Unfit::Blurred, Unfit::Shaky, Unfit::Still];
    let all = secs.iter().enumerate().map(|(i, s)| {
        let m = &mut p.media[i + 1];
        (m.still, m.fps, m.w) = (d.below(4) == 0, [23.976, 30.0, 59.94][d.below(3)], [640, 1080, 1920, 4096][d.below(4)]);
        let bad: Vec<_> = (0..d.below(4)).map(|_| (d.below(20) as f64, flaws[d.below(4)])).map(|(a, f)| (a, a + 2.0, f)).collect();
        let mut f = film(if m.still { 0.1 } else { *s }, d.below(200) as u8, &|t| (t as f32 * 1.3).sin().abs(), &bad);
        f.parts[0].cuts = (1..d.below(5)).map(|k| k as f64 * 2.7).filter(|t| *t < s - 0.3).collect();
        (i as Id + 2, Arc::new(f))
    });
    let all = all.collect();
    let mut t = tune(8 + d.below(120), d.below(150));
    if d.below(4) == 0 {
        t.beats.at.iter_mut().for_each(|b| *b = *b * 0.61 + 3.3);
        t.beats.bar = [0, 3, 7][d.below(3)];
    }
    let wish = Wish {
        secs: [None, Some(15.0), Some(0.5), Some(60.0), Some(400.0)][d.below(5)],
        tall: d.yes(),
        mood: [Mood::Calm, Mood::Lively, Mood::Hard][d.below(3)],
        own: [OwnSound::Mute, OwnSound::Quiet, OwnSound::Keep][d.below(3)],
        seed: d.below(1000) as u64,
        allow: if d.yes() { [Unfit::Shaky, Unfit::Still].into() } else { Default::default() },
    };
    (p, all, t, wish)
}

/// for the random edits: a rough cut of a file that is in the project already
pub fn rough_edit(p: &mut Project, m: Id, d: &mut Dice) {
    let Some(secs) = p.media(m).map(|m| m.dur.min(60.0)) else { return };
    let f = Arc::new(film(secs.max(0.1), 3, &|t| (t as f32).sin().abs(), &[]));
    let (_, _, _, wish) = some(d);
    let _ = p.rough_cut(&[(m, f)], None, &wish);
}
