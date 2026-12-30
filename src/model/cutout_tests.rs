//! Cutting words and bringing them back among all other edits, against a plain list of which moment of which file every track
//! has at every frame.
use super::fuzz::{Dice, Seeds};
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub(super) const FPS: Fps = Fps { num: 30, den: 1 };
pub(super) fn deaf(_: &Clip, _: f64) -> Option<f32> {
    None
}
/// `word` of 0.3 s from each of these seconds on
pub(super) fn talk(at: &[(&str, f64)]) -> Vec<Talk> {
    let ms = |s: f64| (s * 1000.0).round() as i64;
    let words = at.iter().map(|(w, s)| Said { text: w.to_string(), start: ms(*s), end: ms(*s) + 300, sure: 90 }).collect();
    vec![Talk { words: Arc::new(words), ..Default::default() }]
}
pub(super) fn file(p: &mut Project, dur: f64, video: bool, talks: Vec<Talk>) -> Id {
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
pub(super) fn clip(p: &mut Project, t: usize, media: Id, start: i64, len: i64, from: f64) -> Id {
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
    p.keep_cuts(before);
    p.settle_lines();
    // `as_saved`, but with the reason
    assert_eq!(p.too_many(), None);
    p.check().unwrap();
}
pub(super) fn change<T>(p: &mut Project, f: impl FnOnce(&mut Project) -> T) -> T {
    let before = p.clone();
    let r = f(p);
    settle(p, &before);
    r
}
pub(super) fn said(p: &Project, w: &Told) -> String {
    p.word(w.word).unwrap().text.clone()
}
pub(super) fn cut(p: &mut Project, words: &str) {
    let t = p.transcript();
    let is = |i: usize| t.words[i].gone.is_none() && words.split(' ').any(|w| said(p, &t.words[i]) == w);
    let cuts = t.without(p, &is, true, &deaf);
    assert!(!cuts.is_empty(), "nobody says {words}");
    change(p, |p| p.cut_out(&cuts));
}
pub(super) fn back(p: &mut Project, words: &str) {
    let t = p.transcript();
    let is: Vec<bool> = t.words.iter().map(|w| w.gone.is_some() && words.split(' ').any(|x| said(p, w) == x)).collect();
    change(p, |p| p.bring_back(&t, &|i| is[i]));
}
pub(super) fn heard(p: &Project, gone: bool) -> String {
    let t = p.transcript();
    t.words.iter().filter(|w| w.gone.is_some() == gone).map(|w| said(p, w)).collect::<Vec<_>>().join(" ")
}
pub(super) fn spans(p: &Project, t: usize) -> Vec<(i64, i64)> {
    p.tracks[t].clips.iter().map(|c| (c.start, c.end())).collect()
}

/// a picture of a track: which file, which of its cameras, and which of its moments in thousandths, None for nothing
pub(super) type Seen = Option<(Id, Id, i64)>;
pub(super) fn film(p: &Project, t: usize) -> Vec<Seen> {
    let track = &p.tracks[t];
    let mut out = vec![None; track.clips.last().map_or(0, |c| c.end()) as usize];
    for c in track.clips.iter().filter(|c| c.id != 0) {
        for k in 0..c.len {
            out[(c.start + k) as usize] =
                Some((c.media().unwrap_or(0), c.camera.unwrap_or(0), (c.source_at(k as f64, p.fps) * 1000.0).round() as i64));
        }
    }
    out
}
/// The same moment but for rounding.
pub(super) fn alike(a: &[Seen], b: &[Seen]) -> Result<(), String> {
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
pub(super) fn all(p: &Project) -> Vec<Vec<Seen>> {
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
fn a_word_right_at_a_cut_is_only_after_it() {
    let mut p = Project { fps: Fps { num: 24, den: 1 }, ..Default::default() };
    let m = file(&mut p, 60.0, false, talk(&[("hm", 14.6)]));
    clip(&mut p, 1, m, 0, 34, 13.0 + 1.0 / 3.0);
    assert_eq!(p.transcript().words.len(), 0);
    let second = clip(&mut p, 1, m, 34, 60, 14.75);
    assert_eq!(p.transcript().words.iter().map(|w| w.clip).collect::<Vec<_>>(), [second]);
}

#[test]
fn what_was_cut_from_a_track_that_is_gone_is_not_mixed_with_others() {
    let mut p = show(&[]);
    cut(&mut p, "two");
    let bin = p.bin.clone().unwrap().0.tracks.clone();
    p.join_bin(bin.clone(), Default::default());
    let now = &p.bin.as_ref().unwrap().0.tracks;
    assert_eq!(now.len(), 2 * bin.len());
    assert!(now.iter().all(|t| t.clips.windows(2).all(|w| w[0].end() <= w[1].start)));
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
    let (guest, bell) = (file(&mut p, 1.0, false, talk(&[("hm", 0.4)])), file(&mut p, 5.0, false, vec![]));
    clip(&mut p, 0, m, 0, 600, 0.0);
    clip(&mut p, 1, guest, 90, 21, 0.2);
    clip(&mut p, 1, bell, 400, 60, 0.0);
    p.linked = false;
    let was = all(&p);
    cut(&mut p, "hm");
    assert_eq!(spans(&p, 1), [(379, 439)]);
    cut(&mut p, "two");
    let gone = 600 - p.tracks[0].clips.last().unwrap().end();
    assert_eq!(spans(&p, 1), [(400 - gone, 460 - gone)], "it has no words any more, but it goes along");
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
    // what went on behind its cut still does, and a cut of which no frame is left is none
    let signs = |p: &Project| -> Vec<bool> {
        p.bin.iter().flat_map(|b| &b.0.tracks).flat_map(|t| &t.clips).map(|c| c.cut_after == [(0, 1)]).collect()
    };
    let mut q = p.clone();
    q.tracks[0].clips[0].cut_after = vec![(2, 1)];
    q.set_fps(Fps { num: 10, den: 1 });
    assert!(signs(&p).contains(&true) && signs(&q) == signs(&p) && q.tracks[0].clips[0].cut_after.is_empty());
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

/// "one" to "six" every two seconds, on the main track and with a second microphone if there are words for it
pub(super) fn show(second: &[(&str, f64)]) -> Project {
    let mut p = Project { fps: FPS, ..Default::default() };
    let words = [("one", 1.0), ("two", 3.0), ("three", 5.0), ("four", 7.0), ("five", 9.0), ("six", 11.0)];
    let m = file(&mut p, 20.0, true, talk(&words));
    clip(&mut p, 0, m, 0, 600, 0.0);
    if !second.is_empty() {
        let mic = file(&mut p, 20.0, false, talk(second));
        clip(&mut p, 1, mic, 0, 600, 0.0);
    }
    p
}

#[test]
fn an_edit_beside_a_cut_leaves_its_words_there() {
    type Do = fn(&mut Project, i64);
    let edits: [(&str, Do); 5] = [
        ("the first frames behind it", |p, at| _ = p.take_out((at, at + 5), true)),
        ("the clip behind it", |p, _| p.delete(&[p.tracks[0].clips[1].id].into(), true)),
        ("the clip before it", |p, _| p.delete(&[p.tracks[0].clips[0].id].into(), true)),
        ("a cut in the clip before it", |p, at| _ = p.split(p.tracks[0].clips[0].id, at - 9)),
        ("all but the last clip", |p, _| p.delete(&p.tracks[0].clips[..2].iter().map(|c| c.id).collect(), true)),
    ];
    for (what, f) in edits {
        let mut p = show(&[]);
        change(&mut p, |p| _ = p.split(p.tracks[0].clips[0].id, 400));
        cut(&mut p, "two");
        let at = p.tracks[0].clips[0].end();
        change(&mut p, |p| f(p, at));
        assert_eq!(heard(&p, true), "two", "{what}");
        let was = p.end();
        back(&mut p, "two");
        assert_eq!((heard(&p, true), heard(&p, false).contains("two")), (String::new(), true), "{what}");
        assert!(p.end() > was + 9, "{what}");
        assert_eq!(p.bin, None, "{what}");
    }
}

#[test]
fn parts_a_stranger_repeats_do_not_stop_anybody() {
    let mut p = show(&[]);
    cut(&mut p, "two");
    let long = p.bin.as_ref().unwrap().0.range.unwrap().1;
    for c in &mut p.tracks[0].clips {
        (c.cut_before, c.cut_after) = (vec![(0, long); 100_000], vec![(0, long); 100_000]);
    }
    p.check().unwrap();
    let c = &p.tracks[0].clips;
    assert!(c.iter().all(|c| c.cut_before.iter().chain(&c.cut_after).map(|x| x.1).sum::<i64>() <= long));
    assert_eq!(heard(&p, true), "two two");
}

#[test]
fn one_word_of_three_comes_back_with_the_looks_of_today() {
    let both = [Param::Volume, Param::Opacity];
    let look = |c: &mut Clip, v: f32| both.iter().for_each(|p| _ = c.params.insert(*p, Anim { v, ..Default::default() }));
    let looks = |c: &Clip| both.map(|p| c.get(p, 0.0));
    let mut p = show(&[]);
    ["two", "three", "four"].into_iter().for_each(|w| cut(&mut p, w));
    change(&mut p, |p| p.tracks[0].clips.iter_mut().for_each(|c| look(c, 0.3)));
    for word in ["three", "two", "four"] {
        back(&mut p, word);
        assert!(p.tracks[0].clips.iter().all(|c| looks(c) == [0.3; 2]), "{word}");
    }
    assert_eq!(spans(&p, 0), [(0, 600)]);
    // all of them at once
    cut(&mut p, "two three four");
    change(&mut p, |p| p.tracks[0].clips.iter_mut().for_each(|c| look(c, 0.7)));
    back(&mut p, "three");
    assert!(p.tracks[0].clips.iter().all(|c| looks(c) == [0.7; 2]));
}

#[test]
fn only_what_was_cut_makes_room_again() {
    let mut p = show(&[("yes", 2.0), ("no", 8.0)]);
    p.tracks[0].lock = true;
    let was = all(&p);
    cut(&mut p, "yes");
    assert_eq!(film(&p, 0), was[0]);
    p.tracks[0].lock = false;
    back(&mut p, "yes");
    same(&p, &was);
    assert_eq!((spans(&p, 0), spans(&p, 1)), (vec![(0, 600)], vec![(0, 600)]));
    // this one was not known to have words when something was cut
    let mut p = show(&[("yes", 2.0), ("no", 8.0)]);
    let mic = p.tracks[1].clips[0].media().unwrap();
    let heard_later = std::mem::take(&mut p.media.iter_mut().find(|m| m.id == mic).unwrap().talks);
    p.linked = false;
    let was = all(&p);
    cut(&mut p, "two");
    p.media.iter_mut().find(|m| m.id == mic).unwrap().talks = heard_later;
    back(&mut p, "two");
    same(&p, &was);
}

#[test]
fn a_microphone_that_was_thrown_away_stays_away() {
    for track in [false, true] {
        let mut p = show(&[("yes", 3.1), ("no", 8.0)]);
        cut(&mut p, "two");
        assert_eq!(heard(&p, true), "two yes");
        change(&mut p, |p| {
            if track {
                p.tracks.remove(1);
            } else {
                p.delete(&p.tracks[1].clips.iter().map(|c| c.id).collect(), false);
            }
        });
        assert_eq!(heard(&p, true), "two", "nobody can bring it back, so it is not offered");
        back(&mut p, "two");
        assert!(p.tracks.iter().skip(1).all(|t| t.clips.is_empty()));
        assert_eq!((heard(&p, false), p.bin.is_none()), ("one two three four five six".into(), true));
    }
}

#[test]
fn words_come_back_whoever_knows_of_them() {
    // the first microphone remembers the cut, the word belongs to the second
    for turn in [(|t: &mut Track| t.lock = true) as fn(&mut Track), |t| t.mute = true] {
        let mut p = show(&[("yes", 2.0), ("no", 8.0)]);
        let was = all(&p);
        cut(&mut p, "yes");
        let knows = p.tracks.iter().position(|t| t.clips.iter().any(|c| !c.cut_before.is_empty() || !c.cut_after.is_empty())).unwrap();
        turn(&mut p.tracks[knows]);
        assert_eq!(heard(&p, true), "yes");
        back(&mut p, "yes");
        assert_eq!(heard(&p, false).split(' ').filter(|w| *w == "yes").count(), 1);
        assert_eq!(film(&p, 1), was[1]);
    }
}

#[test]
fn a_word_comes_back_whole_with_what_others_said_over_it() {
    let mut p = show(&[("yes", 3.1), ("no", 8.0)]);
    let was = all(&p);
    cut(&mut p, "two");
    let at = p.tracks[1].clips[0].end();
    back(&mut p, "yes");
    let yes = p.transcript().words.iter().find(|w| said(&p, w) == "yes").unwrap().clone();
    assert!(yes.gone.is_none() && yes.to - yes.from > 8.9, "{yes:?} at {at}");
    back(&mut p, "two yes");
    same(&p, &was);
    assert_eq!(p.bin, None);
    // one after the other they come back one by one
    let mut p = show(&[("yes", 3.8), ("no", 8.0)]);
    cut(&mut p, "two yes");
    back(&mut p, "yes");
    assert_eq!(heard(&p, true), "two");
}

/// pictures without sound, each from where to where, on a new track over the talk
pub(super) fn over(p: &mut Project, spans: &[(i64, i64)]) -> usize {
    let t = p.add_track(TrackKind::Video);
    let m = file(p, 100.0, true, vec![]);
    p.media.iter_mut().find(|x| x.id == m).unwrap().audio = false;
    spans.iter().for_each(|(a, b)| _ = clip(p, t, m, *a, b - a, *a as f64 / 30.0));
    t
}

#[test]
fn words_that_come_back_make_no_picture_longer_than_its_file() {
    // also one that lies among captions
    for captions in [false, true] {
        let mut p = show(&[]);
        let t = over(&mut p, &[(50, 400), (400, 500)]);
        p.tracks[t].captions = captions;
        cut(&mut p, "two");
        cut(&mut p, "four");
        let c = &mut p.tracks[t].clips[0];
        let len = c.len;
        assert!(len < 350, "it made way: {len}");
        // somebody chooses the end of its file since
        c.src_in = 100.0 - len as f64 / 30.0;
        back(&mut p, "two four");
        let now = p.tracks[t].clips[0].len;
        assert!(p.end() == 600 && (len..=len + 1).contains(&now), "{captions}: {len} to {now}");
    }
}

#[test]
fn more_can_be_cut_at_another_frame_rate() {
    // a piece of one frame is the last thing in the bin, and there is no whole frame of it any more
    let mut p = show(&[]);
    p.split(p.tracks[0].clips[0].id, 71);
    p.split(p.tracks[0].clips[1].id, 72);
    change(&mut p, |p| p.cut_out(&[(60, 72)]));
    change(&mut p, |p| p.set_fps(Fps { num: 10, den: 1 }));
    let end = p.end();
    change(&mut p, |p| p.cut_out(&[(100, 110)]));
    assert_eq!(p.end(), end - 10);
    let told = p.transcript();
    change(&mut p, |p| p.bring_back(&told, &|_| true));
}

#[test]
fn nothing_goes_back_to_before_the_first_frame() {
    use super::{cut_bin::NOBODY, cutout::Belongs, make_way::*};
    let step = Back { cut: (0, 60), shut: vec![], at: (0, 0), from: (0, 0), long: (60, 60) };
    // the words it lay over have moved to the front since: to a track that was taken, on its own, and beside another one
    for (away, kind, want) in [
        (true, Sort::Picture, vec![(0, 40)]),
        (false, Sort::Picture, vec![(50, 40), (0, 40)]),
        (false, Sort::Picture, vec![(16, 40), (0, 40)]),
        (false, Sort::Caption, vec![(0, 19), (19, 40)]),
    ] {
        let mut p = show(&[]);
        let t = over(&mut p, &[if away { (50, 90) } else { want.iter().map(|w| (w.0, w.0 + w.1)).max().unwrap() }]);
        let own = Belongs { whole: [0].into(), groups: Default::default() };
        let mut lanes = p.lanes_beside(&own);
        let row = lanes.iter_mut().find(|l| l.t == t).unwrap();
        if away {
            (row.seats[0].start, row.seats[0].away) = (-21, Some(NOBODY));
        } else {
            row.come(Clip { start: -21, ..Clip::new(900, Kind::Text(TextStyle::default()), 0, 40) }, kind, &step, FPS);
        }
        p.sit_down(lanes, &own);
        let all: Vec<_> = p.tracks.iter().skip(2).flat_map(|t| &t.clips).map(|c| (c.start, c.len)).collect();
        let sorted = |mut v: Vec<(i64, i64)>| (v.sort(), v).1;
        assert_eq!(sorted(all), sorted(want));
        p.check().unwrap();
    }
}

#[test]
fn a_clip_pulled_over_the_cut_does_not_say_it_twice() {
    for (after, by) in [(false, 12), (true, 12), (false, 400), (true, 400)] {
        let mut p = show(&[]);
        cut(&mut p, "two");
        let (at, n) = (p.tracks[0].clips[0].end(), 600 - p.end());
        // the first one ends later, or the second one begins earlier
        change(&mut p, |p| {
            let (a, b) = (p.tracks[0].clips[0].id, p.tracks[0].clips[1].id);
            if after { p.trim_start(b, at - by.min(n), true) } else { p.trim_end(a, at + by.min(n), true) }
        });
        assert_eq!(p.end(), 600 - n + by.min(n), "{after} {by}");
        back(&mut p, "two");
        assert_eq!(film(&p, 0).len(), 600, "{after} {by}");
        assert_eq!(heard(&p, false), "one two three four five six");
        let all: Vec<i64> = film(&p, 0).iter().map(|s| s.unwrap().2).collect();
        assert!(all.windows(2).all(|w| (30..=36).contains(&(w[1] - w[0]))), "{after} {by}: every picture once");
    }
}

#[test]
fn what_nobody_misses_any_more_leaves_the_bin() {
    let mut p = show(&[("yes", 3.1), ("no", 8.0)]);
    over(&mut p, &[(60, 130), (130, 200)]);
    cut(&mut p, "five");
    let size = |p: &Project| serde_json::to_string(p).unwrap().len();
    let mut sizes = vec![];
    for _ in 0..50 {
        cut(&mut p, "two");
        back(&mut p, "two yes");
        sizes.push(size(&p));
    }
    assert!(sizes[49] < sizes[1] + 100, "{sizes:?}");
    back(&mut p, "five");
    assert_eq!(p.bin, None);
}

#[test]
fn pictures_over_a_cut_are_no_shorter_than_they_have_to_be() {
    let mut p = show(&[]);
    cut(&mut p, "two");
    // where the word lies
    let (a, n) = (p.tracks[0].clips[0].end(), 600 - p.end());
    let b = a + n;
    let up = |x: i64| x - n;
    let cases: [(&[(i64, i64)], &[(i64, i64)]); 8] = [
        // over it, with room behind
        (&[(a - 40, b + 10), (b + 100, b + 160)], &[(a - 40, b + 10), (up(b + 100), up(b + 160))]),
        // and without: only what the next one needs
        (&[(a - 40, b + 10), (b + 20, b + 60)], &[(a - 40, up(b + 20)), (up(b + 20), up(b + 60))]),
        // it begins in there
        (&[(a + 4, b + 50), (b + 100, b + 160)], &[(a, a + b + 50 - a - 4), (up(b + 100), up(b + 160))]),
        (&[(a + 4, b + 50), (b + 50, b + 90)], &[(a, up(b + 50)), (up(b + 50), up(b + 90))]),
        // it ends in there
        (&[(a - 40, a + 5), (b + 100, b + 160)], &[(a - 40, a + 5), (up(b + 100), up(b + 160))]),
        (&[(a - 40, a + 5), (b, b + 40)], &[(a - 40, a), (a, a + 40)]),
        // all of it lies in there
        (&[(a - 40, a - 10), (a + 2, a + 9), (b + 30, b + 60)], &[(a - 40, a - 10), (up(b + 30), up(b + 60))]),
        // one begins in there before another that does too
        (&[(a - 40, a + 5), (a + 5, b + 30), (b + 30, b + 60)], &[(a - 40, a), (a, up(b + 30)), (up(b + 30), up(b + 60))]),
    ];
    for (n, (before, after)) in cases.into_iter().enumerate() {
        let mut p = show(&[]);
        let t = over(&mut p, before);
        let was = p.tracks.clone();
        cut(&mut p, "two");
        assert_eq!(spans(&p, t), after, "case {n}");
        back(&mut p, "two");
        assert_eq!(spans(&p, t), before, "case {n}, back");
        let bare = |t: &Track| t.clips.iter().map(|c| (c.id, c.src_in, c.moved.len())).collect::<Vec<_>>();
        assert_eq!(bare(&p.tracks[t]), bare(&was[t]), "case {n}");
    }
}

#[test]
fn a_picture_and_its_own_sound_make_way_together() {
    let mut p = show(&[]);
    let t = over(&mut p, &[(60, 130), (130, 200)]);
    let bed = p.add_track(TrackKind::Audio);
    let song = file(&mut p, 100.0, false, vec![]);
    for i in 0..2 {
        let c = p.tracks[t].clips[i].clone();
        let sound = clip(&mut p, bed, song, c.start, c.len, 0.0);
        let g = p.id();
        [c.id, sound].iter().for_each(|id| p.clip_mut(*id).unwrap().group = Some(g));
    }
    let music = p.add_track(TrackKind::Audio);
    clip(&mut p, music, song, 0, 500, 10.0);
    let was = all(&p);
    cut(&mut p, "two");
    assert_eq!(spans(&p, t), spans(&p, bed));
    assert!(spans(&p, t)[0].1 < 130 && spans(&p, t)[0].1 == spans(&p, t)[1].0);
    assert_eq!(spans(&p, music), [(0, 500)]);
    back(&mut p, "two");
    same(&p, &was);
}

#[test]
fn a_picture_somebody_has_changed_since_stays() {
    let mut p = show(&[]);
    let t = over(&mut p, &[(60, 130), (130, 200), (250, 300)]);
    let was = spans(&p, t);
    cut(&mut p, "two");
    let first = p.tracks[t].clips[0].id;
    change(&mut p, |p| p.trim_end(first, 90, false));
    back(&mut p, "two");
    assert_eq!(spans(&p, t), [(60, 90), was[1], was[2]]);
    // the same with one that is locked by now
    let mut p = show(&[]);
    let t = over(&mut p, &[(60, 130), (130, 200)]);
    cut(&mut p, "two");
    let now = spans(&p, t);
    p.tracks[t].lock = true;
    back(&mut p, "two");
    assert_eq!(spans(&p, t), now);
}

/// a track of captions: from where to where, and the text, whose words are said one after the other in that time
pub(super) fn subtitles(p: &mut Project, all: &[(i64, i64, &str)]) -> usize {
    let like = Clip::new(0, Kind::Text(TextStyle::default()), 0, 1);
    let fps = p.fps.f64();
    let ms = |f: i64| (f as f64 * 1000.0 / fps).round() as i64;
    let cue = |&(a, b, text): &(i64, i64, &str)| {
        let n = text.split_whitespace().count() as i64;
        let word = |(i, w): (usize, &str)| {
            let at = |i: i64| ms(a) + ms(b - a) * i / n;
            Said { text: w.into(), start: at(i as i64), end: at(i as i64 + 1), sure: 90 }
        };
        Cue { start: ms(a), end: ms(b), text: text.into(), said: text.split_whitespace().enumerate().map(word).collect() }
    };
    p.add_captions("Captions", all.iter().map(cue).collect(), 0, &like);
    p.tracks.iter().position(|t| t.captions).unwrap()
}
pub(super) fn lines(p: &Project, t: usize) -> Vec<(i64, i64, String)> {
    p.tracks[t].clips.iter().map(|c| (c.start, c.end(), c.words().unwrap().to_string())).collect()
}

#[test]
fn words_come_back_into_their_captions() {
    let all = [(20, 160, "one\nand two then three."), (160, 230, "Four, five"), (300, 360, "six")];
    let mut p = show(&[]);
    let t = subtitles(&mut p, &all);
    let was = p.tracks[t].clone();
    let bare = |t: &Track| t.clips.iter().map(|c| (c.start, c.len, c.words().unwrap().to_string(), c.said.clone())).collect::<Vec<_>>();
    for words in ["two", "two three", "one two three four five six", "four", "six"] {
        cut(&mut p, words);
        assert_ne!(lines(&p, t), all.map(|x| (x.0, x.1, x.2.to_string())), "{words}");
        back(&mut p, words);
        assert_eq!(bare(&p.tracks[t]), bare(&was), "{words}");
    }
    // one by one, and in another order
    cut(&mut p, "two three four");
    for w in ["four", "two", "three"] {
        back(&mut p, w);
    }
    assert_eq!(
        bare(&p.tracks[t]).iter().map(|c| (c.0, c.1)).collect::<Vec<_>>(),
        bare(&was).iter().map(|c| (c.0, c.1)).collect::<Vec<_>>()
    );
    let words =
        |p: &Project| lines(p, t).iter().flat_map(|l| l.2.split_whitespace().map(String::from).collect::<Vec<_>>()).collect::<Vec<_>>();
    assert_eq!(words(&p).join(" "), "one and two then three. Four, five six");
}

#[test]
fn words_come_back_into_a_caption_corrected_since() {
    let mut p = show(&[]);
    let t = subtitles(&mut p, &[(20, 160, "one and two then three"), (300, 360, "six")]);
    cut(&mut p, "two");
    let left = lines(&p, t)[0].2.clone();
    assert!(!left.contains("two") && left.contains("three"), "{left}");
    change(&mut p, |p| {
        let c = &mut p.tracks[t].clips[0];
        c.write(left.replace("three", "THREE!"));
    });
    back(&mut p, "two");
    assert_eq!(lines(&p, t)[0], (20, 160, "one and two then THREE!".into()));
}

#[test]
fn words_come_back_into_one_half_of_a_caption() {
    for by in [-20, 0, 20] {
        let mut p = show(&[]);
        let t = subtitles(&mut p, &[(20, 160, "one and two then three")]);
        cut(&mut p, "two");
        let (id, at) = (p.tracks[t].clips[0].id, p.tracks[0].clips[0].end());
        change(&mut p, |p| _ = p.split(id, at + by));
        back(&mut p, "two");
        let count = lines(&p, t).iter().filter(|l| l.2.contains("two")).count();
        assert_eq!((p.tracks[t].clips.len(), count), (2, 1), "{by}: {:?}", lines(&p, t));
        assert_eq!((p.tracks[t].clips[0].start, p.tracks[t].clips[1].end()), (20, 160), "{by}");
    }
}

/// two cameras in one clip and two files on the main track, a microphone, a second voice, and music with one clip that is grouped
pub(super) fn studio(d: &mut Dice) -> Project {
    let mut at = 0.3;
    let mut words = vec![];
    while at < 38.0 {
        words.push((["we", "um", "go", "there", "a"][d.below(5)], at));
        at += 0.32 + [0.0, 0.02, 0.1, 0.4, 1.8][d.below(5)];
    }
    let (mut p, id, cams) = cameras(&[]);
    p.set_fps([FPS, Fps { num: 24, den: 1 }, Fps { num: 60000, den: 1001 }][d.below(3)]);
    let fps = p.fps.f64();
    let f = |s: f64| (s * fps) as i64;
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
    // pictures over the talk, some with a sound of their own
    let (over, bed) = (p.add_track(TrackKind::Video), p.add_track(TrackKind::Audio));
    let shown = file(&mut p, 90.5, true, vec![]);
    let mut at = d.below(second as usize) as i64;
    while at < all + second {
        let len = 3 + d.below(3 * second as usize) as i64;
        let c = clip(&mut p, over, shown, at, len, 2.0);
        if d.below(3) == 0 {
            let sound = clip(&mut p, bed, shown, at, len, 2.0);
            let g = p.id();
            [c, sound].iter().for_each(|id| p.clip_mut(*id).unwrap().group = Some(g));
        }
        at += len + if d.yes() { 0 } else { d.below(second as usize) as i64 };
    }
    let lines: Vec<(i64, i64, String)> =
        words.chunks(4).map(|w| (f(w[0].1), f(w[w.len() - 1].1 + 0.3), w.iter().map(|w| w.0).collect::<Vec<_>>().join(" "))).collect();
    subtitles(&mut p, &lines.iter().map(|l| (l.0, l.1, &l.2[..])).collect::<Vec<_>>());
    p
}
/// every clip of every track: from where to where, what it shows and which text it has
type Thing = (usize, i64, i64, Option<Id>, Option<Id>, String);
fn everything(p: &Project) -> Vec<Thing> {
    let clips = p.tracks.iter().enumerate().flat_map(|(t, tr)| tr.clips.iter().map(move |c| (t, c)));
    clips
        .map(|(t, c)| (t, c.start, c.end(), c.media(), c.camera, c.words().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ")))
        .collect()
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
    for seed in Seeds::new(60) {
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
                    let place_of = |p: &Project| -> BTreeMap<Id, i64> {
                        p.tracks.iter().filter(|t| t.kind == TrackKind::Video).flat_map(|t| &t.clips).map(|c| (c.id, c.start)).collect()
                    };
                    let now = place_of(&p);
                    let late = place_of(&before).into_iter().find(|(id, was)| now.get(id).is_some_and(|n| n > was));
                    assert_eq!(late, None, "{}: {ranges:?}{}", place("a picture is later than before"), list(&before, &p));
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
                        let (a, b) = (everything(&q), everything(&before));
                        let n = a.iter().zip(&b).take_while(|(a, b)| a == b).count();
                        assert_eq!((a.get(n), a.len()), (b.get(n), b.len()), "{}: {ranges:?}{}", place("not as it was"), list(&before, &p));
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
                    // with the last word of a cut comes what is missing of it at other places too, then a frame lies elsewhere
                    let others = |p: &Project, but: Option<(Id, bool)>| {
                        let clips = p.tracks.iter().flat_map(|t| &t.clips);
                        let all = clips.flat_map(|c| [((c.id, false), &c.cut_before), ((c.id, true), &c.cut_after)]);
                        let all = all.filter(|m| Some(m.0) != but).flat_map(|m| m.1.clone());
                        all.flat_map(|m| m.0..m.0 + m.1).collect::<BTreeSet<i64>>()
                    };
                    let elsewhere = !others(&before, Some((c.id, after))).is_subset(&others(&p, None));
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
                    for t in (0..before.tracks.len()).filter(|t| !elsewhere && whole(&before, *t)) {
                        // what was missing there, frame by frame
                        let own = bin.tracks.iter().position(|b| b.id == before.tracks[t].id && b.id != 0 && !b.mute && !b.hide);
                        let mut q = before.clone();
                        q.tracks = bin.tracks.clone();
                        // it makes no room for a cut it was not in
                        let cut_too =
                            |m: &&(i64, i64)| own.is_some_and(|b| bin.tracks[b].clips.iter().any(|c| c.start < m.0 + m.1 && c.end() > m.0));
                        let lost = own.map_or(vec![], |b| film(&q, b));
                        let lost: Vec<Seen> = missing
                            .iter()
                            .filter(|m| cut_too(m))
                            .flat_map(|m| m.0..m.0 + m.1)
                            .map(|f| lost.get(f as usize).copied().flatten())
                            .collect();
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
                            // what was around it has been thrown away, then a snippet does not come back alone
                            let near = at.saturating_sub(p.fps.f64() as usize + 1)..at + p.fps.f64() as usize + 1;
                            let alone = !before.tracks[t].clips.iter().any(|c| {
                                near.contains(&(c.start as usize))
                                    || near.contains(&(c.end() as usize))
                                    || c.start < at as i64 && c.end() > at as i64
                            });
                            let lost = if alone && there.iter().all(|x| x.is_none()) { there.clone() } else { lost };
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
    assert!(std::env::var("FUZZ_SEED").is_ok() || cuts_made > 150 && returns > 30 && trips > 2);
}

/// Many cuts, one around another and beside each other, taken back word by word: in the end all is as it was.
#[test]
fn cuts_go_back_in_any_order() {
    for seed in Seeds::new(40) {
        let mut d = Dice::new(seed);
        let mut p = studio(&mut d);
        let first = p.clone();
        settle(&mut p, &first);
        let was = p.clone();
        let gone = |p: &Project| p.transcript().words.iter().filter(|w| w.gone.is_some()).map(|w| w.word).collect::<BTreeSet<WordId>>();
        // the last cut first, or criss-cross
        let backwards = d.yes();
        let (mut steps, mut cuts) = (vec![], vec![]);
        for _ in 0..1 + d.below(6) {
            let (told, before) = (p.transcript(), gone(&p));
            let from = d.below(told.words.len().max(1));
            let some = from..from + 1 + d.below(5);
            let ranges = told.without(&p, &|i| some.contains(&i), true, &deaf);
            change(&mut p, |p| p.cut_out(&ranges));
            steps.push(format!("cut {ranges:?}"));
            cuts.push(gone(&p).difference(&before).copied().collect::<BTreeSet<_>>());
        }
        while !gone(&p).is_empty() {
            let told = p.transcript();
            while backwards && cuts.last().is_some_and(|c| !told.words.iter().any(|w| w.gone.is_some() && c.contains(&w.word))) {
                cuts.pop();
            }
            let may = |w: &Told| w.gone.is_some() && (!backwards || cuts.last().is_some_and(|c| c.contains(&w.word)));
            let all: Vec<Id> = (0..told.words.len()).filter(|i| may(&told.words[*i])).map(|i| i as Id).collect();
            let one = d.pick(&all).unwrap() as usize;
            let some = one..one + 1 + d.below(4);
            change(&mut p, |p| p.bring_back(&told, &|i| some.contains(&i) && may(&told.words[i])));
            steps.push(format!("back {some:?}"));
        }
        // criss-cross a caption or a picture can end up a little beside its place, but the film and the voices never
        let own = |p: &Project| everything(p).into_iter().filter(|x| backwards || x.0 < 3).collect::<Vec<Thing>>();
        let (a, b) = (own(&p), own(&was));
        let only = |a: &[Thing], b: &[Thing]| a.iter().filter(|x| !b.contains(x)).cloned().collect::<Vec<_>>();
        assert!(a == b, "seed {seed}, {backwards}: {}\nis {:?}\nwas {:?}", steps.join(", "), only(&a, &b), only(&b, &a));
        assert_eq!(p.bin, None, "seed {seed}");
        super::fuzz::sound(&p).unwrap();
    }
}

/// How long it takes with three hours of talk: cargo test three_hours -- --ignored --nocapture
#[test]
#[ignore]
fn three_hours_of_talk() {
    let n = 27_000;
    let words: Vec<(&str, f64)> = (0..n).map(|i| (["we", "um", "go", "there"][i % 4], 0.3 + i as f64 * 0.4)).collect();
    let mut p = Project { fps: FPS, ..Default::default() };
    let (a, b) = (file(&mut p, 10_810.0, true, talk(&words)), file(&mut p, 10_810.0, false, talk(&words[1..])));
    let all = 10_810 * 30;
    clip(&mut p, 0, a, 0, all, 0.0);
    clip(&mut p, 1, b, 0, all, 0.0);
    over(&mut p, &(0..5000).map(|i| (i * 64, i * 64 + 50)).collect::<Vec<_>>());
    let lines: Vec<(i64, i64, String)> =
        words.chunks(4).map(|w| ((w[0].1 * 30.0) as i64, (w[3].1 * 30.0) as i64 + 9, "we um go there".into())).collect();
    subtitles(&mut p, &lines.iter().map(|l| (l.0, l.1, &l.2[..])).collect::<Vec<_>>());
    let was = everything(&p);
    let time = |what: &str, f: &mut dyn FnMut()| {
        let t = std::time::Instant::now();
        f();
        println!("{what}: {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
    };
    let mut t = p.transcript();
    time("transcript", &mut || t = p.transcript());
    let mut cuts = vec![];
    time("where to cut every um", &mut || cuts = t.without(&p, &|i| said(&p, &t.words[i]) == "um", true, &deaf));
    println!("{} cuts", cuts.len());
    time("cut", &mut || p.cut_out(&cuts));
    let before = p.clone();
    time("keep_cuts", &mut || p.keep_cuts(&before));
    time("transcript", &mut || t = p.transcript());
    let one = t.words.iter().position(|w| w.gone.is_some()).unwrap() + 9000;
    let mut q = p.clone();
    time("one word back", &mut || q.bring_back(&t, &|i| i == one));
    time("all back", &mut || p.bring_back(&t, &|_| true));
    assert!(everything(&p) == was);
    let t = p.transcript();
    time("one sentence out", &mut || p.cut_out(&[(100_000, 100_200)]));
    drop(t);
}
