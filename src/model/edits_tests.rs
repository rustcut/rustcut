use super::*;
use std::collections::BTreeSet;

const FPS: Fps = Fps { num: 30, den: 1 };

/// Three clips of a film and a song with a beat every half second, which begins 0.2 s into it.
fn start(beats: bool) -> (Project, Vec<Id>) {
    let mut p = Project { fps: FPS, ..Default::default() };
    let (film, song) = (p.id(), p.id());
    let media = Media { path: "a".into(), fps: 30.0, audio: true, ..Default::default() };
    p.media.push(Media { id: film, dur: 20.0, w: 1920, h: 1080, video: true, ..media.clone() });
    let at = (0..30).map(|i| 0.2 + i as f64 * 0.5).collect();
    p.media.push(Media { id: song, dur: 15.0, beats: Beats { at: if beats { at } else { vec![] }, bar: 4, first: 0 }, ..media });
    let ids: Vec<Id> = [(0, 90), (90, 60), (150, 120)]
        .map(|(start, len)| {
            let id = p.id();
            p.tracks[0].clips.push(Clip { src_in: 1.0 + start as f64 / 30.0, ..Clip::new(id, Kind::Media(film), start, len) });
            id
        })
        .into();
    let id = p.id();
    p.place(TrackKind::Audio, Clip::new(id, Kind::Media(song), 0, 300));
    (p, ids)
}

fn edit(key: &str) -> &'static Edit {
    Edit::find(key).unwrap()
}
fn deaf(_: Ask, _: f64) -> Option<Sounding> {
    None
}
fn value(p: &Project, id: Id, kind: &str, key: &str, t: i64) -> f32 {
    let c = p.clip(id).unwrap();
    let slot = c.effects.iter().find(|e| e.edit && e.kind == kind).unwrap().slot(key, 0).unwrap();
    p.value(c, slot, t as f64, &deaf)
}

#[test]
fn every_edit_comes_off_without_a_trace() {
    let (mut p, ids) = start(true);
    let text = p.id();
    p.place_above(Clip::new(text, Kind::Text(TextStyle::default()), 10, 100));
    let some: BTreeSet<Id> = ids.iter().copied().chain([text]).collect();
    // what somebody has done before has to be there again
    let c = p.clip_mut(ids[0]).unwrap();
    c.add_effect(EffectKind::find("glow").unwrap());
    c.add_motion(When::Loop, Motion::new(MotionKind::Float, FPS));
    c.anim(Param::Scale).key(5, 1.3);
    c.marks = [(7, 0), (45, 12), (200, 0)].map(|(t, len)| Marker { t, len, name: format!("{t}"), ..Default::default() }).into();
    p.set_speed(ids[1], 1.5);
    p.set_ramp(ids[2], Some(Ramp::new(&Ramp::ready()[0].1, p.clip(ids[2]).unwrap().part(FPS), false)));
    let before = p.clone();
    for e in Edit::ALL {
        for strength in [0.0, 0.3, 1.0, 2.0] {
            assert_eq!(p.put_edit(&some, e, strength, e.every), 4, "{}", e.key);
            assert!(p != before);
            let mut saved = p.clone();
            saved.as_saved().unwrap();
            assert!(saved.tracks == p.tracks, "{} is the same after saving", e.key);
            p.take_edit_off(&some);
            assert!(p == before, "{} at {strength} leaves something behind", e.key);
        }
    }
    // the next one takes the place of the last, also in the order of the effects
    p.put_edit(&some, edit("phonk"), 1.0, 1);
    p.clip_mut(ids[0]).unwrap().add_effect(EffectKind::find("blur").unwrap());
    p.put_edit(&some, edit("beat_zoom"), 1.0, 1);
    let kinds: Vec<_> = p.clip(ids[0]).unwrap().effects.iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(kinds, ["glow", "move", "rgb_split", "blur"]);
}

#[test]
fn pulses_are_on_the_beat() {
    let (mut p, ids) = start(true);
    p.put_edit(&[ids[1]].into(), edit("beat_zoom"), 1.0, 2);
    // beats at 0.2, 0.7, 1.2 .. s, every second one: 6, 36, 66, 96, 126. The clip begins at 90
    let zoom: Vec<f32> = (0..60).map(|t| value(&p, ids[1], "move", "zoom", t)).collect();
    assert!((zoom[6] - 0.2).abs() < 1e-4 && (zoom[36] - 0.2).abs() < 1e-4, "{zoom:?}");
    assert!(zoom[5] < 0.01 && zoom[35] < 0.01 && zoom[7] < zoom[6] && zoom[21] == 0.0, "{zoom:?}");
    // the song moves, and the pulse with it
    let song = p.tracks.iter().flat_map(|t| &t.clips).find(|c| c.len == 300).unwrap().id;
    p.clip_mut(song).unwrap().start = 3;
    assert!((value(&p, ids[1], "move", "zoom", 9) - 0.2).abs() < 1e-4);

    // without beats it goes on by itself at 120 a minute, also over a cut
    let (mut p, ids) = start(false);
    p.put_edit(&[ids[0]].into(), edit("beat_zoom"), 1.0, 2);
    let whole: Vec<f32> = (0..90).map(|t| value(&p, ids[0], "move", "zoom", t)).collect();
    assert!([0, 30, 60].iter().all(|t| (whole[*t] - 0.2).abs() < 1e-4) && whole[20] == 0.0);
    let right = p.split(ids[0], 40).unwrap();
    assert!((0..50).all(|t| (value(&p, right, "move", "zoom", t) - whole[t as usize + 40]).abs() < 1e-5));
    // a value somebody made follow the beat by hand still waits for one
    let c = p.clip_mut(ids[1]).unwrap();
    let by = Source::Beat { hear: Hear::Mix, every: 1, fall: 0.4 };
    c.set_drive(Param::X.into(), Some(Drive { what: Address::Clip(Param::X), by, factor: 9.0, offset: 0.0, replace: false }));
    assert!((0..60).all(|t| p.value(p.clip(ids[1]).unwrap(), Param::X, t as f64, &deaf) == 0.0));
}

#[test]
fn moments_have_their_keys_on_beats() {
    let (mut p, ids) = start(true);
    p.put_edit(&ids.iter().copied().collect(), edit("heavy_hit"), 1.0, 4);
    // every fourth beat: 6, 66, 126, 186, 246
    for (id, at) in [(ids[0], vec![66]), (ids[1], vec![126]), (ids[2], vec![186, 246])] {
        let c = p.clip(id).unwrap();
        let light = c.effects.iter().find(|e| e.kind == "colour").unwrap();
        let keys = &light.values["exposure"][0].keys;
        let top: Vec<i64> = keys.iter().filter(|k| k.v > 3.0).map(|k| k.t + c.start).collect();
        assert_eq!(top, at);
        // it nearly stands still right before, and is quick after
        for h in at {
            let h = h - c.start;
            let (before, after) = (c.rate(h as f64 - 5.0, FPS), c.rate(h as f64 + 3.0, FPS));
            assert!(before < 0.2 && after > 1.0, "{before} {after}");
        }
        assert!(c.keys_in_order());
    }
    // no beat in the clip: the middle
    let (mut p, ids) = start(false);
    p.put_edit(&[ids[2]].into(), edit("heavy_hit"), 1.0, 4);
    assert!((value(&p, ids[2], "colour", "exposure", 60) - 3.2).abs() < 1e-4);
}

impl Clip {
    fn keys_in_order(&self) -> bool {
        self.anims().all(|a| a.keys.windows(2).all(|w| w[0].t < w[1].t))
    }
}

#[test]
fn another_speed_shows_the_same_part_in_the_same_time() {
    for reverse in [false, true] {
        for speed in [1.0, 2.0] {
            let (mut p, ids) = start(true);
            p.set_speed(ids[2], speed);
            p.clip_mut(ids[2]).unwrap().reverse = reverse;
            let before = p.clip(ids[2]).unwrap().clone();
            for e in ["velocity", "heavy_hit", "highlight"] {
                p.put_edit(&[ids[2]].into(), edit(e), 1.0, 4);
                let c = p.clip(ids[2]).unwrap();
                let (was, is) = (before.part(FPS), c.part(FPS));
                assert!(c.len == before.len && (was.0 - is.0).abs() < 1e-3 && (was.1 - is.1).abs() < 0.02, "{e} {was:?} {is:?}");
                assert_eq!(c.between, Between::Flow);
                let rates: Vec<f64> = (1..c.len - 1).map(|t| c.rate(t as f64, FPS).abs() / speed).collect();
                let low = rates.iter().fold(9.0, |a: f64, b| a.min(*b));
                assert!(low < 0.35 && rates.iter().any(|r| *r > 1.3), "{e} {low}");
            }
            p.take_edit_off(&[ids[2]].into());
            assert_eq!(*p.clip(ids[2]).unwrap(), before);
        }
    }
}

#[test]
fn an_edit_comes_off_what_was_cut_and_stretched_since() {
    let (mut p, ids) = start(true);
    p.put_edit(&[ids[2]].into(), edit("velocity"), 1.0, 4);
    let right = p.split(ids[2], 200).unwrap();
    p.set_speed(right, 2.0);
    for id in [ids[2], right] {
        assert!(p.clip(id).unwrap().edit.is_some());
        p.take_edit_off(&[id].into());
    }
    // what a clip without an edit shows that was cut there
    let (a, b) = (p.clip(ids[2]).unwrap(), p.clip(right).unwrap());
    assert!((a.src_in - 6.0).abs() < 1e-6 && a.speed == 1.0 && a.ramp.is_none() && a.len == 50);
    assert!((b.src_in - (6.0 + 50.0 / 30.0)).abs() < 0.05 && b.speed == 2.0 && b.len == 35, "{} {}", b.src_in, b.speed);
    assert!(a.effects.is_empty() && b.effects.is_empty() && b.drives.is_empty());
    fuzz::sound(&p).unwrap();
}

#[test]
fn a_sound_that_was_separated_stays_in_step() {
    let (mut p, ids) = start(true);
    p.detach_audio(ids[2]);
    let before = p.clone();
    p.put_edit(&[ids[2]].into(), edit("velocity"), 1.0, 4);
    let c = p.clip(ids[2]).unwrap();
    let twin = p.of_kind(TrackKind::Audio).iter().flat_map(|t| &p.tracks[*t].clips).find(|o| o.kind == c.kind).unwrap();
    assert!(twin.ramp == c.ramp && twin.ramp.is_some() && twin.effects.is_empty());
    p.change_edit(&[ids[2]].into(), |w| w.strength = 0.5);
    p.take_edit_off(&[ids[2]].into());
    assert!(p == before);
}

#[test]
fn edits_go_on_anything() {
    for size in [(1920, 1080), (1080, 1920), (1080, 1080)] {
        let (mut p, ids) = start(true);
        (p.w, p.h) = size;
        p.magnetic = false;
        let c = p.clip_mut(ids[1]).unwrap();
        c.len = 1;
        let (photo, still) = (p.id(), p.id());
        p.media.push(Media { id: photo, still: true, video: true, w: 800, h: 600, path: "p".into(), ..Default::default() });
        p.place_above(Clip::new(still, Kind::Media(photo), 0, 150));
        p.clip_mut(ids[0]).unwrap().freeze = true;
        p.remap(ids[2]);
        let some: BTreeSet<Id> = ids.iter().copied().chain([still]).collect();
        let before = p.clone();
        for e in Edit::ALL {
            p.put_edit(&some, e, 1.0, e.every);
            assert!([ids[0], ids[1], ids[2], still].iter().all(|id| p.clip(*id).unwrap().ramp.is_none()), "{}", e.key);
            assert!(p.tracks.iter().flat_map(|t| &t.clips).all(|c| c.keys_in_order()), "{}", e.key);
            fuzz::sound(&p).unwrap();
            p.take_edit_off(&some);
            assert!(p == before, "{}", e.key);
        }
        // a locked track stays as it is
        p.tracks[0].lock = true;
        assert_eq!(p.put_edit(&[ids[0]].into(), edit("phonk"), 1.0, 1), 0);
    }
}

#[test]
fn several_clips_go_different_ways() {
    let (mut p, ids) = start(true);
    p.put_edit(&ids.iter().copied().collect(), edit("photo_move"), 1.0, 1);
    let kinds: Vec<MotionKind> = ids.iter().map(|id| p.clip(*id).unwrap().anim_loop[0].kind).collect();
    assert_eq!(kinds, [MotionKind::SlowIn, MotionKind::Pan, MotionKind::SlowOut]);
    // and keep it when the strength changes
    p.change_edit(&[ids[1]].into(), |w| w.strength = 2.0);
    assert_eq!(p.clip(ids[1]).unwrap().anim_loop[0].kind, MotionKind::Pan);
    assert_eq!(p.clip(ids[1]).unwrap().edit.as_ref().unwrap().strength, 2.0);
}

#[test]
fn what_an_edit_needs_is_in_the_file() {
    let (mut p, ids) = start(true);
    let version = |p: &Project| p.for_a_file().unwrap().0.version;
    assert!(version(&p) < EDITS);
    p.put_edit(&[ids[0]].into(), edit("velocity"), 1.0, 4);
    assert_eq!(version(&p), EDITS);
    let back = Project::read(&p.text().unwrap(), "p").unwrap();
    assert!(back.tracks == p.tracks);
    p.take_edit_off(&[ids[0]].into());
    assert!(version(&p) < EDITS);
    p.clip_mut(ids[0]).unwrap().add_motion(When::In, Motion::new(MotionKind::Blinds, FPS));
    assert_eq!(version(&p), EDITS);
}

/// Every number in the table has to be one that the effect knows, or nothing would say so.
#[test]
fn edits_are_found_and_differ() {
    let found = |w: &str| Edit::found(w).map(|e| e.key).collect::<Vec<_>>();
    for word in ["edit", "amv", "phonk", "montage", "velocity", "beat", "whip", "ken burns", "flash"] {
        assert!(!found(word).is_empty(), "{word}");
    }
    assert_eq!(found("phonk drift"), ["phonk"]);
    let keys: BTreeSet<&str> = Edit::ALL.iter().map(|e| e.key).collect();
    assert_eq!(keys.len(), Edit::ALL.len());
}

#[test]
fn headbanging_changes_sides_with_every_beat() {
    let (mut p, ids) = start(true);
    p.clip_mut(ids[0]).unwrap().add_motion(When::Loop, Motion { beat: 1, ..Motion::new(MotionKind::Kick, FPS) });
    p.clip_mut(ids[0]).unwrap().add_motion(When::Loop, Motion { beat: 1, ..Motion::new(MotionKind::StepsIn, FPS) });
    let c = p.clip(ids[0]).unwrap();
    let at = |t: i64| p.live(c, t as f64, &deaf).poses(t as f64, 0, FPS);
    let turns: Vec<f32> = [6, 21, 36, 51].iter().map(|t| at(*t)[0].turn).collect();
    assert!(turns.windows(2).all(|w| w[0] * w[1] < 0.0), "{turns:?}");
    let sizes: Vec<f32> = [18, 33, 48, 63].iter().map(|t| at(*t)[1].scale[0]).collect();
    let steps = sizes.windows(2).filter(|w| w[1] > w[0] + 0.1).count();
    assert_eq!(steps, 3 - (sizes[0] > sizes[3]) as usize, "{sizes:?}");
}

#[test]
fn nothing_flashes_more_than_three_times_a_second() {
    for bpm in [70.0, 120.0, 175.0, 190.0, 240.0] {
        let p = Project { tempo: Tempo { bpm, from: 0.0 }, ..Default::default() };
        for e in Edit::ALL.iter().filter(|e| e.goes == Goes::Beat) {
            assert!(bpm / 60.0 / p.usual_every(e) as f32 <= 3.0, "{} at {bpm}", e.key);
        }
    }
}
