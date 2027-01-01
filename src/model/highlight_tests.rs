use super::*;

/// Ten minutes of quiet with something loud at each of these seconds.
fn lively(at: &[f64]) -> Lively {
    let n = 6000;
    let loud = |i: usize| {
        let t = i as f64 * MOMENT;
        // a breath every four seconds
        let rest = if t % 4.0 > 3.5 { -45.0 } else { -25.0 };
        if at.iter().any(|a| (*a..a + 2.0).contains(&t)) { -8.0 } else { rest }
    };
    let ear = Ear { loud: (0..n).map(loud).collect(), voice: vec![-60.0; n], bursts: vec![0.0; n] };
    Lively { from: 0.0, to: 600.0, ears: vec![ear], moves: vec![] }
}

fn words(all: &[(&str, f64, f64)]) -> Vec<Talk> {
    let said = all.iter().map(|w| Said { text: w.0.into(), start: (w.1 * 1000.0) as i64, end: (w.2 * 1000.0) as i64, sure: 90 });
    vec![Talk { words: std::sync::Arc::new(said.collect()), ..Default::default() }]
}

fn recording() -> Project {
    let mut p = Project { fps: Fps { num: 30, den: 1 }, next_id: 2, ..Default::default() };
    let sounds = vec![Sound { name: String::new(), channels: 2 }; 2];
    p.media.push(Media {
        id: 1,
        name: "stream.mp4".into(),
        dur: 600.0,
        w: 1920,
        h: 1080,
        fps: 30.0,
        video: true,
        audio: true,
        sounds,
        ..Default::default()
    });
    p
}

#[test]
fn a_suggestion_begins_and_ends_where_it_is_quiet() {
    let heat = Heat::new(&lively(&[100.0, 300.0, 305.0]), &Media::default());
    let found = heat.pick(10, 30.0);
    assert_eq!(found.len(), 2, "two that belong together are one: {found:?}");
    for h in &found {
        // the breaths are from 3.5 to 4 of every four seconds
        assert!(h.from % 4.0 > 3.4 && h.to % 4.0 > 3.4, "{h:?}");
        assert!(h.peak - h.from > 5.0 && h.to - h.peak > 3.0 && h.to - h.from <= 30.0, "{h:?}");
        assert_eq!(h.why, [Reason::Loud]);
    }
    // what is asked for more often or shorter is not less good
    assert_eq!(heat.pick(1, 30.0)[..], found[..1]);
    assert!((3..=4).contains(&heat.pick(10, 7.0).len()));
    assert!(heat.pick(0, 30.0).is_empty() && Heat::default().pick(5, 30.0).is_empty());
}

/// Many moments everywhere, of every length: whatever is asked for, the rules hold.
#[test]
fn random_moments_never_overlap() {
    for seed in super::fuzz::Seeds::new(60) {
        let mut d = super::fuzz::Dice::new(seed);
        let long = 1 + d.below(4000);
        let mut v = vec![-25f32; long];
        for _ in 0..d.below(40) {
            let (at, n) = (d.below(long), 1 + d.below(200));
            v[at..(at + n).min(long)].fill(-25.0 + d.below(25) as f32);
        }
        let from = d.below(1000) as f64 / 7.0;
        let to = from + long as f64 * MOMENT;
        let ear = Ear { voice: v.clone(), bursts: vec![], loud: v };
        let heat = Heat::new(&Lively { from, to, ears: vec![ear], moves: vec![] }, &Media::default());
        let secs = [0.5, 7.0, 15.0, 30.0, 60.0, 1000.0][d.below(6)];
        let mut all = heat.pick(50, secs);
        all.sort_by(|a, b| a.from.total_cmp(&b.from));
        assert!(all.iter().all(|h| from <= h.from && h.from < h.to && h.to <= to + 1e-6 && h.to - h.from <= secs + 1e-6), "{all:?}");
        assert!(all.iter().all(|h| h.from <= h.peak && h.peak <= h.to), "{secs} {all:?}");
        assert!(all.windows(2).all(|w| w[0].to <= w[1].from), "{all:?}");
    }
}

#[test]
fn no_word_is_cut_and_calls_count() {
    // somebody talks all the time, one word a second with hardly a gap, a sentence ends every ten
    let mut all: Vec<(String, f64, f64)> =
        (0..599).map(|i| (format!("word{}", if i % 10 == 9 { "." } else { "" }), i as f64 + 0.03, i as f64 + 1.0)).collect();
    all[400].0 = "way!".into();
    all[399].0 = "no".into();
    let list: Vec<(&str, f64, f64)> = all.iter().map(|w| (w.0.as_str(), w.1, w.2)).collect();
    let m = Media { talks: words(&list), ..Default::default() };
    let flat = Lively { ears: vec![Ear { loud: vec![-20.0; 6000], voice: vec![-30.0; 6000], bursts: vec![0.0; 6000] }], ..lively(&[]) };
    let found = Heat::new(&flat, &m).pick(5, 30.0);
    assert_eq!(found.len(), 1, "{found:?}");
    let h = &found[0];
    assert!(h.from < 399.0 && h.to > 401.0);
    assert!(
        list.iter().all(|w| h.from <= w.1 + 1e-6 || h.from >= w.2 - 1e-6) && list.iter().all(|w| h.to <= w.1 + 1e-6 || h.to >= w.2 - 1e-6),
        "{h:?}"
    );
    let Reason::Words(said) = &h.why[0] else { panic!("{h:?}") };
    assert!(said.ends_with("no way!") || said == "way!", "{said}");
    // a model that calls everything out says nothing by that
    let loud: Vec<(&str, f64, f64)> = list.iter().map(|w| ("hey!", w.1, w.2)).collect();
    assert_eq!(Heat::new(&flat, &Media { talks: words(&loud), ..Default::default() }).pick(5, 30.0), []);
}

fn found(at: &[(f64, f64)]) -> Vec<Highlight> {
    at.iter().map(|a| Highlight { from: a.0, to: a.1, peak: (a.0 + a.1) / 2.0, why: vec![] }).collect()
}

fn as_it_is(_: &Project, _: &mut Clip) {}

#[test]
fn a_file_becomes_clips_in_a_row_or_timelines() {
    let all = found(&[(10.0, 20.0), (100.0, 115.0)]);
    let mut p = recording();
    let new = p.highlights_in_a_row(Looked::File(1), &all, &as_it_is);
    p.settle_lines();
    let main = &p.tracks[p.of_kind(TrackKind::Video)[0]].clips;
    let shape: Vec<(i64, i64, f64)> = main.iter().map(|c| (c.start, c.len, c.src_in)).collect();
    assert_eq!((new.len(), shape), (2, vec![(0, 300, 10.0), (300, 450, 100.0)]));
    p.check().unwrap();
    // once more, behind them
    p.highlights_in_a_row(Looked::File(1), &all[..1], &as_it_is);
    assert_eq!(p.end(), 1050);

    let mut p = recording();
    let lines = p.highlights_apart(Looked::File(1), &all, true, (1080, 1920), &as_it_is);
    let one = p.media(lines[1]).unwrap();
    assert_eq!((lines.len(), one.name.as_str(), one.dur, one.w, one.h), (2, "Highlight 2", 15.0, 1080, 1920));
    assert_eq!((p.w, p.h, p.end()), (1920, 1080, 0), "the open one stays as it is");
    p.check().unwrap();
    assert!(p.open_line(lines[0]));
    assert_eq!((p.h, p.end()), (1920, 300));
    let row = p.highlights_apart(Looked::File(1), &all, false, (1080, 1920), &as_it_is);
    assert_eq!((row.len(), p.media(row[0]).unwrap().dur, p.media(row[0]).unwrap().name.as_str()), (1, 25.0, "Highlights 1"));
}

#[test]
fn a_clip_keeps_its_speed_its_looks_and_its_sound() {
    let mut p = recording();
    let (_, c) = p.clip_from(1, 0).unwrap();
    let id = c.id;
    p.place(TrackKind::Video, c);
    p.trim_start(id, 50 * 30, true);
    p.set_speed(id, 2.0);
    p.clip_mut(id).unwrap().gain = 3.0;
    // its voice was taken off
    p.detach_audio(id);
    let was = p.clone();
    let all = found(&[(70.0, 90.0), (20.0, 40.0)]);
    let new = p.highlights_in_a_row(Looked::Clip(id), &all, &as_it_is);
    assert_eq!(new.len(), 2, "picture and sound, the second part is trimmed off");
    let clips: Vec<&Clip> = new.iter().filter_map(|id| p.clip(*id)).collect();
    for c in &clips {
        let part = c.part(p.fps);
        assert!((part.0 - 70.0).abs() < 0.1 && (part.1 - 90.0).abs() < 0.1 && c.len == 300 && c.speed == 2.0, "{part:?}");
    }
    assert!(clips[0].group == clips[1].group && clips[0].group.is_some() && clips[0].group != p.clip(id).unwrap().group);
    assert_eq!(p.clip(id), was.clip(id), "the recording is as it was");
    p.check().unwrap();

    // backwards, by keyframes, standing still
    for how in 0..3 {
        let mut q = was.clone();
        let c = q.clip_mut(id).unwrap();
        match how {
            0 => c.turn_around(),
            1 => c.anim(Param::Time).keys = vec![Key { t: 0, v: 0.0, ease: Ease::Linear }, Key { t: c.len, v: 300.0, ease: Ease::Linear }],
            _ => c.freeze = true,
        }
        let marks = q.mark_highlights(Looked::Clip(id), &[(all[0].clone(), "loud".into())], [1, 2, 3]).0;
        let apart = q.highlights_apart(Looked::Clip(id), &all, true, (1080, 1920), &as_it_is);
        assert_eq!((marks, apart.len()), if how == 2 { (0, 0) } else { (1, 1) }, "{how}");
        q.check().unwrap();
    }
}

#[test]
fn markers_go_where_the_recording_is() {
    let all: Vec<_> = found(&[(10.0, 20.0), (100.0, 115.0)]).into_iter().map(|h| (h, "loud".to_string())).collect();
    let mut p = recording();
    assert_eq!(p.mark_highlights(Looked::File(1), &all, [9, 9, 9]), (2, false));
    let parts: Vec<(&str, f64, f64)> = p.media[0].parts.iter().map(|p| (p.name.as_str(), p.from, p.to)).collect();
    assert_eq!(parts, [("Highlight 1", 10.0, 20.0), ("Highlight 2", 100.0, 115.0)]);
    let (_, c) = p.clip_from(1, 0).unwrap();
    p.place(TrackKind::Video, c);
    for _ in 0..2 {
        // the second time takes the place of the first
        assert_eq!(p.mark_highlights(Looked::File(1), &all, [9, 9, 9]), (2, true));
        assert_eq!(p.found_marks(), [("Highlight".to_string(), [9, 9, 9], 2)]);
    }
    let marks: Vec<(i64, i64)> = p.marks().iter().map(|m| (m.0, m.2.len)).collect();
    assert_eq!((marks, p.chapters(0, 18000).len()), (vec![(300, 300), (3000, 450)], 0));
}
