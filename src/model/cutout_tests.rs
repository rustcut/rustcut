//! Cutting words and bringing them back among all other edits, against a plain list of which moment of which file every track
//! has at every frame.
use super::fuzz::{Dice, Seeds};
use super::*;
use std::collections::BTreeSet;
use std::sync::Arc;

const FPS: Fps = Fps { num: 30, den: 1 };
fn deaf(_: &Clip, _: f64) -> Option<f32> {
    None
}
/// `word` of 0.3 s from each of these seconds on
fn talk(at: &[(&str, f64)]) -> Vec<Talk> {
    let ms = |s: f64| (s * 1000.0).round() as i64;
    let words = at.iter().map(|(w, s)| Said { text: w.to_string(), start: ms(*s), end: ms(*s) + 300, sure: 90 }).collect();
    vec![Talk { words: Arc::new(words), ..Default::default() }]
}
fn file(p: &mut Project, dur: f64, video: bool, talks: Vec<Talk>) -> Id {
    let id = p.id();
    p.media.push(Media {
        id,
        path: format!("{id}").into(),
        name: format!("{id}"),
        dur,
        video,
        audio: true,
        w: 64,
        h: 36,
        fps: 30.0,
        talks,
        ..Default::default()
    });
    id
}
fn clip(p: &mut Project, t: usize, media: Id, start: i64, len: i64, from: f64) -> Id {
    let id = p.id();
    p.tracks[t].clips.push(Clip { src_in: from, ..Clip::new(id, Kind::Media(media), start, len) });
    p.tracks[t].sort();
    id
}
/// what the editor does after every change
fn settle(p: &mut Project, before: &Project) {
    p.keep_a_main();
    p.pack_main();
    p.follow_main(before);
    p.settle_lines();
    p.as_saved().unwrap();
}
fn change<T>(p: &mut Project, f: impl FnOnce(&mut Project) -> T) -> T {
    let before = p.clone();
    let r = f(p);
    settle(p, &before);
    r
}
fn said(p: &Project, w: &Told) -> String {
    p.word(w.word).unwrap().text.clone()
}
fn cut(p: &mut Project, words: &str) {
    let t = p.transcript();
    let is = |i: usize| t.words[i].gone.is_none() && words.split(' ').any(|w| said(p, &t.words[i]) == w);
    let cuts = t.without(p, &is, true, &deaf);
    assert!(!cuts.is_empty(), "nobody says {words}");
    change(p, |p| p.cut_out(&cuts));
}
fn back(p: &mut Project, words: &str) {
    let t = p.transcript();
    let is: Vec<bool> = t.words.iter().map(|w| w.gone.is_some() && words.split(' ').any(|x| said(p, w) == x)).collect();
    change(p, |p| p.bring_back(&t, &|i| is[i]));
}
fn heard(p: &Project, gone: bool) -> String {
    let t = p.transcript();
    t.words.iter().filter(|w| w.gone.is_some() == gone).map(|w| said(p, w)).collect::<Vec<_>>().join(" ")
}
fn spans(p: &Project, t: usize) -> Vec<(i64, i64)> {
    p.tracks[t].clips.iter().map(|c| (c.start, c.end())).collect()
}

/// a picture of a track: which file, which of its cameras, and which of its moments in thousandths, None for nothing
type Seen = Option<(Id, Id, i64)>;
fn film(p: &Project, t: usize) -> Vec<Seen> {
    let track = &p.tracks[t];
    let mut out = vec![None; track.clips.last().map_or(0, |c| c.end()) as usize];
    for c in &track.clips {
        for k in 0..c.len {
            out[(c.start + k) as usize] =
                Some((c.media().unwrap_or(0), c.camera.unwrap_or(0), (c.source_at(k as f64, p.fps) * 1000.0).round() as i64));
        }
    }
    out
}
/// The same moment but for rounding.
fn alike(a: &[Seen], b: &[Seen]) -> Result<(), String> {
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().flatten(), b.get(i).copied().flatten());
        let same = match (x, y) {
            (Some(x), Some(y)) => (x.0, x.1) == (y.0, y.1) && (x.2 - y.2).abs() <= 1,
            (x, y) => x == y,
        };
        if !same {
            return Err(format!("frame {i}: {x:?} should be {y:?}"));
        }
    }
    Ok(())
}
fn all(p: &Project) -> Vec<Vec<Seen>> {
    (0..p.tracks.len()).map(|t| film(p, t)).collect()
}
#[track_caller]
fn same(p: &Project, was: &[Vec<Seen>]) {
    for (t, (a, b)) in all(p).iter().zip(was).enumerate() {
        alike(a, b).unwrap_or_else(|e| panic!("track {t}: {e}"));
    }
}

#[test]
fn picture_and_sound_come_back_together_at_the_ends_of_a_file() {
    for (word, at) in [("um", 0.1), ("bye", 19.6)] {
        let mut p = Project { fps: FPS, ..Default::default() };
        let m = file(&mut p, 20.0, true, talk(&[(word, at), ("we", 5.0), ("go", 6.0)]));
        let id = clip(&mut p, 0, m, 0, 600, 0.0);
        p.detach_audio(id);
        let was = all(&p);
        cut(&mut p, word);
        assert_eq!((spans(&p, 0).len(), heard(&p, true)), (1, word.to_string()));
        back(&mut p, word);
        same(&p, &was);
        assert_eq!((spans(&p, 0), spans(&p, 1)), (vec![(0, 600)], vec![(0, 600)]));
        assert_eq!(p.bin, None);
    }
}

#[test]
fn two_cameras_over_one_microphone_stay_in_step() {
    for magnetic in [true, false] {
        let mut p = Project { fps: FPS, magnetic, ..Default::default() };
        let mic = file(&mut p, 60.0, false, talk(&[("one", 2.0), ("two", 3.0), ("three", 3.4), ("four", 6.0)]));
        let (a, b) = (file(&mut p, 60.0, true, vec![]), file(&mut p, 60.0, true, vec![]));
        clip(&mut p, 0, a, 0, 101, 0.0);
        clip(&mut p, 0, b, 101, 600, 11.0);
        clip(&mut p, 1, mic, 0, 701, 0.0);
        let was = all(&p);
        cut(&mut p, "two three");
        assert_eq!(spans(&p, 0).len(), 2);
        assert_ne!(all(&p), was);
        back(&mut p, "two three");
        same(&p, &was);
        assert_eq!((p.tracks[0].clips.len(), p.tracks[1].clips.len()), (2, 1), "only the cut that was there before is left");
        // one of the two only: the picture goes on as it would have
        cut(&mut p, "two three");
        back(&mut p, "three");
        cut(&mut p, "three");
        back(&mut p, "two three");
        same(&p, &was);
    }
}

/// a multicam clip with two cameras, the first one speaks
fn cameras(words: &[(&str, f64)]) -> (Project, Id, [Id; 2]) {
    let mut p = Project { fps: FPS, ..Default::default() };
    let (a, b) = (file(&mut p, 60.0, true, talk(words)), file(&mut p, 60.0, true, talk(words)));
    let shot = |p: &mut Project, m: Id| {
        let (_, clip) = p.clip_from(m, 0).unwrap();
        Shot { clip, at: 0.0, drift: 0.0, good: 1.0 }
    };
    let shots = vec![shot(&mut p, a), shot(&mut p, b)];
    let m = p.make_multicam(&shots).unwrap();
    let (_, c) = p.clip_from(m, 0).unwrap();
    let id = c.id;
    p.tracks[0].clips.push(c);
    let cams = p.cameras(p.media(m).unwrap());
    p.clip_mut(id).unwrap().camera = Some(cams[0].track);
    (p, id, [cams[0].track, cams[1].track])
}

#[test]
fn camera_switches_stay_when_words_come_back() {
    let (mut p, id, cams) = cameras(&[("one", 1.0), ("two", 13.8), ("three", 20.0)]);
    let new = p.split(id, 320).unwrap();
    p.clip_mut(new).unwrap().camera = Some(cams[1]);
    let was = all(&p);
    cut(&mut p, "two");
    back(&mut p, "two");
    same(&p, &was);
    assert_eq!(spans(&p, 0), [(0, 320), (320, 1800)]);
    // the switch lies inside of what goes
    let (mut p, id, cams) = cameras(&[("one", 1.0), ("two", 10.6), ("three", 20.0)]);
    let new = p.split(id, 322).unwrap();
    p.clip_mut(new).unwrap().camera = Some(cams[1]);
    let was = all(&p);
    cut(&mut p, "two");
    back(&mut p, "two");
    same(&p, &was);
    assert_eq!(spans(&p, 0), [(0, 322), (322, 1800)]);
}

#[test]
fn nothing_goes_between_two_words_that_are_far_apart() {
    let mut p = Project { fps: FPS, ..Default::default() };
    let (a, b) = (file(&mut p, 20.0, true, talk(&[("one", 1.0), ("um", 9.0)])), file(&mut p, 20.0, true, vec![]));
    let c = file(&mut p, 20.0, true, talk(&[("um", 0.5), ("two", 2.0), ("um", 3.0), ("um", 14.0)]));
    clip(&mut p, 0, a, 0, 300, 0.0);
    clip(&mut p, 0, b, 300, 300, 0.0);
    clip(&mut p, 0, c, 600, 600, 0.0);
    let t = p.transcript();
    let um = |i: usize| said(&p, &t.words[i]) == "um";
    let level = |_: &Clip, k: f64| Some(if (k as i64 / 7) % 2 == 0 { -20.0 } else { -23.0 });
    for (by_hand, level) in [(false, &deaf as Level), (true, &deaf), (true, &level)] {
        let cuts = t.without(&p, &um, by_hand, level);
        assert_eq!(cuts.len(), 4, "{cuts:?}");
        assert!(cuts.iter().all(|c| c.1 - c.0 < 45), "{cuts:?}");
    }
    // a silence between two sentences somebody has chosen goes with them, a short pause always does
    let silent = |c: &Clip, k: f64| {
        let at = c.source_at(k, FPS);
        Some(if (3.0..3.3).contains(&at) || (14.0..14.3).contains(&at) || (2.0..2.3).contains(&at) { -20.0 } else { -80.0 })
    };
    let last = |i: usize| t.words[i].from > 680.0;
    assert_eq!(t.without(&p, &last, true, &silent).len(), 1);
    assert_eq!(t.without(&p, &last, false, &silent).len(), 2);
}

#[test]
fn fillers_look_for_other_voices() {
    let mut p = Project { fps: FPS, ..Default::default() };
    let words = [("we", 1.0), ("must", 1.4), ("never", 1.8), ("ever", 2.2), ("sell", 2.6), ("it", 3.0), ("um", 6.0), ("okay", 7.0)];
    let a = file(&mut p, 20.0, false, talk(&words));
    let b = file(&mut p, 20.0, false, talk(&[("hm", 1.9), ("um", 6.02), ("yes", 9.0)]));
    let t = p.add_track(TrackKind::Audio);
    clip(&mut p, 1, a, 0, 600, 0.0);
    clip(&mut p, t, b, 0, 600, 0.0);
    let t = p.transcript();
    let finds: Vec<_> = t.finds(&p).iter().map(|f| (said(&p, &t.words[f.words[0]]), f.over)).collect();
    assert!(finds.contains(&("hm".into(), true)), "{finds:?}");
    let hm = t.words.iter().position(|w| said(&p, w) == "hm").unwrap();
    let others = |i: usize| {
        let cuts = t.without(&p, &|k| k == i, true, &deaf);
        t.others(&p, &cuts, &|k| k == i).into_iter().map(|i| said(&p, &t.words[i])).collect::<Vec<_>>()
    };
    assert_eq!(others(hm), ["never"]);
    // the same voice in the other microphone is nobody else
    let um = t.words.iter().position(|w| said(&p, w) == "um").unwrap();
    assert_eq!(others(um), Vec::<String>::new());
}

#[test]
fn a_pause_nobody_can_hear_is_not_chosen() {
    let mut p = Project { fps: FPS, ..Default::default() };
    let m = file(&mut p, 20.0, true, talk(&[("one", 1.0), ("two", 5.0)]));
    clip(&mut p, 0, m, 0, 600, 0.0);
    let t = p.transcript();
    assert!(!t.pauses(&p, &|_| false, 1.0, &deaf)[0].quiet);
    // known at the words, but not in between
    let half = |_: &Clip, k: f64| (!(50.0..140.0).contains(&k)).then_some(-20.0);
    assert!(!t.pauses(&p, &|_| false, 1.0, &half)[0].quiet);
}

#[test]
fn very_short_words_come_back_with_the_others() {
    let mut p = Project { fps: FPS, ..Default::default() };
    let mut t = talk(&[("one", 1.0), ("two", 1.5), ("a", 1.8), ("three", 1.9), ("four", 2.5)]);
    let words = Arc::make_mut(&mut t[0].words);
    (words[2].start, words[2].end) = (1801, 1802);
    let m = file(&mut p, 20.0, true, t);
    clip(&mut p, 0, m, 0, 600, 0.0);
    let was = all(&p);
    cut(&mut p, "two a three");
    assert_eq!(heard(&p, true), "two a three");
    back(&mut p, "two a three");
    assert_eq!(heard(&p, true), "");
    same(&p, &was);
    for some in ["a", "two three", "two a", "a three"] {
        cut(&mut p, "two a three");
        back(&mut p, some);
        assert_eq!(heard(&p, true).split(' ').count(), 3 - some.split(' ').count(), "{some}: {}", heard(&p, true));
        back(&mut p, "two a three");
        same(&p, &was);
    }
}

#[test]
fn only_what_is_grouped_goes_along() {
    let mut p = Project { fps: FPS, ..Default::default() };
    let m = file(&mut p, 20.0, true, talk(&[("one", 1.0), ("two", 5.0), ("three", 8.0)]));
    let song = file(&mut p, 60.0, false, vec![]);
    let v = clip(&mut p, 0, m, 0, 600, 0.0);
    clip(&mut p, 1, song, 0, 400, 0.0);
    let jingle = clip(&mut p, 1, song, 450, 60, 30.0);
    let far = clip(&mut p, 1, song, 520, 100, 40.0);
    let g = p.id();
    [v, jingle].iter().for_each(|id| p.clip_mut(*id).unwrap().group = Some(g));
    p.linked = false;
    let was = all(&p);
    cut(&mut p, "two");
    let cut_len = 600 - p.tracks[0].clips.last().unwrap().end();
    assert_eq!(
        spans(&p, 1),
        [(0, 400), (450 - cut_len, 510 - cut_len), (520, 620)],
        "the music plays on, the jingle goes with the picture"
    );
    assert!(p.clip(far).is_some());
    back(&mut p, "two");
    same(&p, &was);
}

#[test]
fn a_track_that_lost_all_of_its_words_still_goes_along() {
    let mut p = Project { fps: FPS, ..Default::default() };
    let m = file(&mut p, 20.0, true, talk(&[("one", 1.0), ("two", 5.0), ("three", 9.0)]));
    let (guest, bell) = (file(&mut p, 1.0, false, talk(&[("hm", 0.3)])), file(&mut p, 5.0, false, vec![]));
    clip(&mut p, 0, m, 0, 600, 0.0);
    clip(&mut p, 1, guest, 90, 30, 0.0);
    clip(&mut p, 1, bell, 400, 60, 0.0);
    p.linked = false;
    let was = all(&p);
    cut(&mut p, "hm");
    assert_eq!(spans(&p, 1), [(370, 430)]);
    cut(&mut p, "two");
    let gone = 600 - p.tracks[0].clips.last().unwrap().end();
    assert_eq!(spans(&p, 1), [(400 - gone, 460 - gone)]);
    back(&mut p, "hm two");
    same(&p, &was);
}

#[test]
fn a_microphone_that_is_off_keeps_its_place() {
    let mut p = Project { fps: FPS, ..Default::default() };
    let m = file(&mut p, 20.0, true, talk(&[("one", 1.0), ("two", 5.0)]));
    let mic = file(&mut p, 20.0, false, talk(&[("one", 1.0), ("two", 5.0)]));
    clip(&mut p, 0, m, 0, 600, 0.0);
    clip(&mut p, 1, mic, 0, 600, 0.0);
    p.tracks[1].mute = true;
    cut(&mut p, "two");
    assert_eq!(spans(&p, 0), spans(&p, 1));
}

#[test]
fn what_came_back_looks_like_the_rest_by_now() {
    let mut p = Project { fps: FPS, ..Default::default() };
    let m = file(&mut p, 20.0, true, talk(&[("one", 1.0), ("two", 5.0), ("three", 8.0)]));
    clip(&mut p, 0, m, 0, 600, 0.0);
    cut(&mut p, "two");
    change(&mut p, |p| p.tracks[0].clips.iter_mut().for_each(|c| _ = c.add_effect(EffectKind::find("glow").unwrap())));
    back(&mut p, "two");
    let c = &p.tracks[0].clips;
    assert!(c.len() <= 2 && c.iter().all(|c| c.effects.len() == 1), "{} clips", c.len());
    assert_eq!(c.iter().map(|c| c.len).sum::<i64>(), 600);
}

#[test]
fn what_is_cut_out_is_saved_and_in_order() {
    let mut p = Project { fps: FPS, ..Default::default() };
    let m = file(&mut p, 20.0, true, talk(&[("one", 1.0), ("two", 5.0), ("three", 8.0)]));
    clip(&mut p, 0, m, 0, 600, 0.0);
    let was = all(&p);
    cut(&mut p, "two");
    let d = crate::media::tests::dir("bin");
    let f = d.join("a.rustcut");
    p.save(&f).unwrap();
    let mut q = Project::load(&f).unwrap();
    assert_eq!((&q.tracks, &q.bin), (&p.tracks, &p.bin));
    back(&mut q, "two");
    same(&q, &was);
    crate::media::tests::clear(&d);
    // another frame rate in between, and in a compound clip that is taken apart again
    let mut q = p.clone();
    q.set_fps(Fps { num: 60, den: 1 });
    back(&mut q, "two");
    assert_eq!((spans(&q, 0), heard(&q, false)), (vec![(0, 1200)], "one two three".into()));
    let ids: BTreeSet<Id> = p.tracks[0].clips.iter().map(|c| c.id).collect();
    let mut q = p.clone();
    let (id, _) = q.make_compound(&ids).unwrap();
    q.take_apart(&[id].into());
    assert_eq!(heard(&q, true), "two");
    back(&mut q, "two");
    same(&q, &was);
    // a file nobody needs any more takes its words along
    p.remove_media(m);
    p.as_saved().unwrap();
    assert!(p.transcript().words.is_empty());
    // from a stranger
    let mut q = q.clone();
    cut(&mut q, "two");
    let c = &mut q.tracks[0].clips[1];
    c.cut_before = vec![(i64::MIN, i64::MAX), (i64::MAX, 1), (3, -1), (0, 5)];
    q.check().unwrap();
    assert_eq!(q.tracks[0].clips[1].cut_before, [(0, 5)]);
    q.bin = None;
    q.check().unwrap();
    assert!(q.tracks[0].clips[1].cut_before.is_empty());
}

/// two cameras in one clip and two files on the main track, a microphone, a second voice, and music with one clip that is grouped
fn studio(d: &mut Dice) -> Project {
    let mut at = 0.3;
    let mut words = vec![];
    while at < 38.0 {
        words.push((["we", "um", "go", "there", "a"][d.below(5)], at));
        at += 0.32 + [0.0, 0.02, 0.1, 0.4, 1.8][d.below(5)];
    }
    let (mut p, id, cams) = cameras(&[]);
    p.set_fps([FPS, Fps { num: 24, den: 1 }, Fps { num: 60000, den: 1001 }][d.below(3)]);
    let f = |s: f64| (s * p.fps.f64()) as i64;
    let (second, all) = (f(1.0), f(40.0));
    p.magnetic = d.yes();
    p.linked = d.yes();
    let (a, mic) = (file(&mut p, 60.0, true, vec![]), file(&mut p, 40.0, false, talk(&words)));
    let guest: Vec<(&str, f64)> = words.iter().step_by(7).map(|w| ("hm", w.1 + 0.2)).collect();
    let (guest, song) = (file(&mut p, 39.0, false, talk(&guest)), file(&mut p, 90.0, false, vec![]));
    p.trim_end(id, all / 2, false);
    clip(&mut p, 0, a, all / 2, all / 2, 7.0);
    for _ in 0..4 {
        let at = d.below(all as usize / 2) as i64;
        let on = p.tracks[0].at(at).map(|i| p.tracks[0].clips[i].id);
        if let Some(new) = on.and_then(|id| p.split(id, at)) {
            p.clip_mut(new).unwrap().camera = Some(cams[d.below(2)]);
        }
    }
    clip(&mut p, 1, mic, 0, all, 0.0);
    let t = p.add_track(TrackKind::Audio);
    clip(&mut p, t, guest, 0, all - second, 0.0);
    let t = p.add_track(TrackKind::Audio);
    clip(&mut p, t, song, 0, all / 2, 0.0);
    let jingle = clip(&mut p, t, song, all / 2 + 5, second, 50.0);
    if d.yes() {
        let (g, main) = (p.id(), p.tracks[0].clips.last().unwrap().id);
        [jingle, main].iter().for_each(|id| p.clip_mut(*id).unwrap().group = Some(g));
    }
    p
}

/// both states for a message
fn list(a: &Project, b: &Project) -> String {
    let one = |p: &Project| {
        let clip = |c: &Clip| format!("{}..{} of {:?} group {:?}", c.start, c.end(), c.media(), c.group);
        let track = |t: &Track| format!("  {} {}: {:?}", t.name, t.id, t.clips.iter().map(clip).collect::<Vec<_>>());
        p.tracks.iter().map(track).collect::<Vec<_>>().join("\n")
    };
    format!("\n{}\nthen\n{}", one(a), one(b))
}

/// which clips are cut together, worked out here once more: the main track, those with words, and what is grouped with them
fn goes_along(p: &Project, t: usize, c: &Clip) -> bool {
    let words = |t: &Track| {
        t.clips
            .iter()
            .any(|c| p.sounds(c) && p.media_of(c).is_some_and(|m| !m.is_line() && !m.talks.is_empty() && !m.talks[0].words.is_empty()))
    };
    let main = p.of_kind(TrackKind::Video)[0];
    let had = |t: &Track| t.id != 0 && p.bin.iter().flat_map(|b| &b.0.tracks).any(|b| b.id == t.id && words(b));
    let whole = |t: usize| (t == main || words(&p.tracks[t]) || had(&p.tracks[t])) && !p.tracks[t].lock;
    let grouped =
        || (0..p.tracks.len()).filter(|t| whole(*t)).flat_map(|t| &p.tracks[t].clips).any(|o| o.group.is_some() && o.group == c.group);
    !p.tracks[t].lock && (whole(t) || grouped())
}
fn whole(p: &Project, t: usize) -> bool {
    t < 3 && p.tracks[t].clips.iter().all(|c| goes_along(p, t, c)) && !p.tracks[t].clips.is_empty()
}
/// The moments of the music that are heard because they are grouped with a picture, at every frame, on whatever track.
fn grouped(p: &Project) -> Vec<Vec<i64>> {
    let mut out: Vec<Vec<i64>> = vec![];
    for (t, c) in p.tracks.iter().enumerate().flat_map(|(t, tr)| tr.clips.iter().map(move |c| (t, c))) {
        if goes_along(p, t, c) && p.media_of(c).is_some_and(|m| m.dur == 90.0) {
            out.resize(out.len().max(c.end() as usize), vec![]);
            (0..c.len).for_each(|k| out[(c.start + k) as usize].push((c.source_at(k as f64, p.fps) * 100.0).round() as i64));
        }
    }
    out.iter_mut().for_each(|f| f.sort());
    while out.last().is_some_and(|f| f.is_empty()) {
        out.pop();
    }
    out
}
fn close(a: &[Vec<i64>], b: &[Vec<i64>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 1))
}

/// After random edits: what a cut takes out is gone on all tracks that belong together and nothing else is, and all that is
/// missing at a cut comes back frame by frame as it was, wherever it is by now.
#[test]
fn cuts_and_returns_among_other_edits() {
    let (mut cuts_made, mut returns, mut trips) = (0, 0, 0);
    for seed in Seeds::new(300) {
        let mut d = Dice::new(seed);
        let mut p = studio(&mut d);
        let first = p.clone();
        settle(&mut p, &first);
        // a clip of the music that finds no room goes to another track, that is no fault
        let song = p.media.iter().find(|m| m.dur == 90.0).unwrap().id;
        let film = |p: &Project, t: usize| {
            let mut all = film(p, t);
            all.iter_mut().filter(|x| t < 3 && x.is_some_and(|x| x.0 == song)).for_each(|x| *x = None);
            while all.last().is_some_and(|x| x.is_none()) {
                all.pop();
            }
            all
        };
        // what each frame of the bin was on every track, by the number of the track
        let mut history = vec![p.clone()];
        let mut now = 0;
        for n in 0..24 {
            let before = p.clone();
            let told = p.transcript();
            let films: Vec<Vec<Seen>> = (0..p.tracks.len()).map(|t| film(&p, t)).collect();
            let place = |what: &str| format!("seed {seed}, edit {n}: {what}");
            match d.below(12) {
                0..=3 => {
                    let from = d.below(told.words.len().max(1));
                    let some: BTreeSet<usize> = if d.yes() {
                        (from..from + 1 + d.below(6)).collect()
                    } else {
                        (0..told.words.len()).filter(|_| d.below(9) == 0).collect()
                    };
                    let level = |c: &Clip, k: f64| Some((c.source_at(k, before.fps) * 9.0).sin() as f32 * 30.0 - 30.0);
                    let ranges = told.without(&p, &|i| some.contains(&i), d.yes(), &level);
                    change(&mut p, |p| p.cut_out(&ranges));
                    cuts_made += ranges.len();
                    for t in (0..before.tracks.len()).filter(|t| whole(&before, *t)) {
                        let left: Vec<Seen> = films[t]
                            .iter()
                            .enumerate()
                            .filter(|(f, _)| !ranges.iter().any(|r| (r.0..r.1).contains(&(*f as i64))))
                            .map(|x| *x.1)
                            .collect();
                        alike(&film(&p, t), &left)
                            .unwrap_or_else(|e| panic!("{}: track {t}, {e}, {ranges:?}, {}", place("cut"), list(&before, &p)));
                    }
                    let mut left: Vec<Vec<i64>> = grouped(&before)
                        .into_iter()
                        .enumerate()
                        .filter(|(f, _)| !ranges.iter().any(|r| (r.0..r.1).contains(&(*f as i64))))
                        .map(|x| x.1)
                        .collect();
                    while left.last().is_some_and(|f| f.is_empty()) {
                        left.pop();
                    }
                    assert!(close(&grouped(&p), &left), "{}: {ranges:?}{}", place("what is grouped was left behind"), list(&before, &p));
                    let after = p.transcript();
                    let left: Vec<WordId> = after.words.iter().filter(|w| w.gone.is_none()).map(|w| w.word).collect();
                    for i in some.iter().filter(|i| told.words.get(**i).is_some_and(|w| w.gone.is_none())) {
                        assert!(
                            !left.contains(&told.words[*i].word)
                                || told.words.iter().filter(|w| w.word == told.words[*i].word && w.gone.is_none()).count() > 1,
                            "{}",
                            place("a word is still there")
                        );
                    }
                    // straight back again is as if nothing had happened
                    if !ranges.is_empty() && d.below(3) == 0 && !before.transcript().words.iter().any(|w| w.gone.is_some()) {
                        let mut q = p.clone();
                        change(&mut q, |p| p.bring_back(&after, &|_| true));
                        for (t, was) in films.iter().enumerate().filter(|(t, _)| whole(&before, *t)) {
                            alike(&film(&q, t), was).unwrap_or_else(|e| panic!("{}: track {t}, {e}", place("back at once")));
                        }
                        assert!(
                            close(&grouped(&q), &grouped(&before)),
                            "{}{}",
                            place("what is grouped came back elsewhere"),
                            list(&before, &q)
                        );
                        let bare = |p: &Project| p.tracks[0].clips.iter().map(|c| (c.start, c.len, c.camera)).collect::<Vec<_>>();
                        assert_eq!(bare(&q), bare(&before), "{}", place("cuts that were not there"));
                        trips += 1;
                    }
                }
                4..=6 => {
                    let gone: Vec<usize> = (0..told.words.len()).filter(|i| told.words[*i].gone.is_some()).collect();
                    let all_of_it = d.yes();
                    let Some(one) = d.pick(&gone.iter().map(|i| *i as Id).collect::<Vec<_>>()) else { continue };
                    let cut = |i: usize| (told.words[i].clip, told.words[i].gone.map(|g| g.after));
                    let some: BTreeSet<usize> =
                        gone.iter().copied().filter(|i| cut(*i) == cut(one as usize) && (all_of_it || d.yes())).collect();
                    change(&mut p, |p| p.bring_back(&told, &|i| some.contains(&i)));
                    returns += some.len();
                    let c = before.clip(told.words[one as usize].clip).unwrap();
                    let after = told.words[one as usize].gone.unwrap().after;
                    let at = if after { c.end() } else { c.start } as usize;
                    let missing = if after { &c.cut_after } else { &c.cut_before };
                    let grown: Vec<i64> = (0..p.tracks.len())
                        .filter(|t| whole(&before, *t) && films[*t].len() > at)
                        .map(|t| film(&p, t).len() as i64 - films[t].len() as i64)
                        .collect();
                    assert!(
                        grown.windows(2).all(|w| w[0] == w[1]),
                        "{}: {grown:?}, at {at} {missing:?} {}",
                        place("tracks that belong together have come apart"),
                        list(&before, &p)
                    );
                    let bin = &before.bin.as_ref().unwrap().0;
                    for t in (0..before.tracks.len()).filter(|t| whole(&before, *t)) {
                        // what was missing there, frame by frame
                        let own = bin.tracks.iter().position(|b| b.id == before.tracks[t].id && b.id != 0);
                        let mut q = before.clone();
                        q.tracks = bin.tracks.clone();
                        let lost = own.map_or(vec![], |b| film(&q, b));
                        let lost: Vec<Seen> =
                            missing.iter().flat_map(|m| m.0..m.0 + m.1).map(|f| lost.get(f as usize).copied().flatten()).collect();
                        let is = film(&p, t);
                        // the magnet leaves no picture alone behind the end of the main track
                        if t == 0 && p.magnetic && films[0].len() < at {
                            alike(&is, &films[0]).unwrap_or_else(|e| panic!("{}: {e}", place("the end of the main track")));
                            continue;
                        }
                        let old = |r: std::ops::Range<usize>| r.map(|f| films[t].get(f).copied().flatten()).collect::<Vec<_>>();
                        alike(&is[..at.min(is.len())], &old(0..at.min(is.len()))).unwrap_or_else(|e| {
                            panic!(
                                "{}: track {t}, {e}, at {at} {missing:?} {:?}, {}",
                                place("before what came back"),
                                some,
                                list(&before, &p)
                            )
                        });
                        if all_of_it && some.len() == gone.iter().filter(|i| cut(**i) == cut(one as usize)).count() {
                            // with the magnet a hole in the main track is filled with a picture that stands still
                            let end = at + lost.len();
                            let there: Vec<Seen> = (at..end).map(|f| is.get(f).copied().flatten()).collect();
                            let filled = |a: &[Seen], b: &[Seen]| {
                                a.iter().zip(b).map(|(a, b)| if b.is_none() { None } else { *a }).collect::<Vec<_>>()
                            };
                            alike(&filled(&there, &lost), &lost).unwrap_or_else(|e| {
                                panic!("{}: track {t}, {e}, at {at} {missing:?} {:?}, {}", place("what came back"), some, list(&before, &p))
                            });
                            let rest: Vec<Seen> = (end..is.len().max(end)).map(|f| is[f]).collect();
                            alike(&rest, &old(at..films[t].len().max(at))).unwrap_or_else(|e| {
                                panic!(
                                    "{}: track {t}, {e}, at {at} {missing:?} {:?}, {}",
                                    place("behind what came back"),
                                    some,
                                    list(&before, &p)
                                )
                            });
                        }
                    }
                    let left: BTreeSet<WordId> = p.transcript().words.iter().filter(|w| w.gone.is_none()).map(|w| w.word).collect();
                    let lost: Vec<&Told> = some.iter().map(|i| &told.words[*i]).filter(|w| !left.contains(&w.word)).collect();
                    assert!(
                        lost.is_empty(),
                        "{}: {lost:?}, at {at} {missing:?} of {some:?} {:?} {}",
                        place("a word did not come back"),
                        bin.tracks
                            .iter()
                            .map(|t| (
                                t.id,
                                t.clips
                                    .iter()
                                    .filter(|c| missing.iter().any(|m| c.start < m.0 + m.1 && c.end() > m.0))
                                    .map(|c| (c.start, c.end(), c.media(), c.speed))
                                    .collect::<Vec<_>>()
                            ))
                            .collect::<Vec<_>>(),
                        list(&before, &p)
                    );
                }
                7 => {
                    // undo and redo
                    now = d.below(history.len());
                    p = history[now].clone();
                    continue;
                }
                _ => {
                    let t = d.below(p.tracks.len());
                    let ids: Vec<Id> = p.tracks[t].clips.iter().map(|c| c.id).collect();
                    let Some(id) = d.pick(&ids) else { continue };
                    let c = p.clip(id).unwrap().clone();
                    let at = c.start + d.below(c.len as usize) as i64;
                    let by = d.below(200) as i64 - 100;
                    change(&mut p, |p| match d.below(9) {
                        0 => _ = p.split(id, at),
                        1 => p.trim_start(id, at, true),
                        2 => p.trim_end(id, at, true),
                        3 => p.move_clips(&p.with_groups(&[id].into()), by, p.tracks[t].kind, 0),
                        4 => p.set_speed(id, [0.5, 1.3, 2.0][d.below(3)]),
                        5 => p.delete(&p.with_groups(&[id].into()), true),
                        6 => {
                            let cams = p.media_of(&c).map_or(vec![], |m| p.cameras(m));
                            let cam = d.pick(&cams.iter().map(|c| c.track).collect::<Vec<_>>());
                            p.clip_mut(id).unwrap().camera = cam.or(c.camera);
                        }
                        7 => p.clip_mut(id).unwrap().turn_around(),
                        _ => _ = p.take_out((at, at + 20), true),
                    });
                }
            }
            if let Err(e) = super::fuzz::sound(&p) {
                panic!("{}", place(&e));
            }
            history.truncate(now + 1);
            history.push(p.clone());
            now = history.len() - 1;
        }
    }
    println!("{cuts_made} cuts, {returns} words came back, {trips} at once");
    assert!(cuts_made > 500 && returns > 100 && trips > 10);
}
