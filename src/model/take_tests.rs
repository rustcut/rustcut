use super::*;
use std::collections::BTreeSet;

type Seen = (i64, i64, f64, Id);

/// 100 and 101 last 20 s, 102 two seconds, 103 is a sound of 20 s. Clips are (file, second, frames), one after another.
fn film(clips: &[(Id, f64, i64)]) -> (Project, Vec<Id>) {
    let mut p = Project::default();
    for (id, dur) in [(100, 20.0), (101, 20.0), (102, 2.0), (103, 20.0)] {
        let sounds = vec![Sound { name: String::new(), channels: 2 }; 2];
        let video = id != 103;
        p.media.push(Media {
            id,
            dur,
            video,
            audio: true,
            sounds,
            w: 1920,
            h: 1080,
            fps: 30.0,
            path: format!("{id}").into(),
            ..Default::default()
        });
    }
    p.next_id = 104;
    let ids = clips.iter().map(|&(m, src_in, len)| {
        let (id, start) = (p.id(), p.tracks[0].clips.last().map_or(0, |c| c.end()));
        p.tracks[0].clips.push(Clip { src_in, ..Clip::new(id, Kind::Media(m), start, len) });
        id
    });
    let ids = ids.collect();
    (p, ids)
}

fn seen(p: &Project, t: usize) -> Vec<Seen> {
    p.tracks[t].clips.iter().map(|c| (c.start, c.len, (c.src_in * 1e6).round() / 1e6, c.media().unwrap())).collect()
}

fn together(p: &mut Project, ids: &[Id]) -> Id {
    let left = p.put_takes(&ids.iter().copied().collect()).unwrap();
    p.pack_main();
    *left.first().unwrap()
}

#[test]
fn several_tries_out_of_one_file_become_takes() {
    let (mut p, ids) = film(&[(100, 1.0, 90), (100, 5.0, 105), (100, 10.0, 60), (101, 0.0, 30)]);
    p.clip_mut(ids[0]).unwrap().anim(Param::Volume).v = 0.5;
    let before = p.clone();
    let id = together(&mut p, &ids[..3]);
    assert_eq!((id, seen(&p, 0)), (ids[0], vec![(0, 90, 1.0, 100), (90, 30, 0.0, 101)]));
    assert_eq!(step_words(&before, &p, &BTreeSet::new()), "Put 3 takes together");
    let was = p.clone();
    for (n, src) in [(1, 5.0), (2, 10.0), (0, 1.0)] {
        p.next_take(&[id].into(), 1).unwrap();
        assert_eq!((p.clip(id).unwrap().take(), seen(&p, 0)[0]), (Some(n), (0, 90, src, 100)));
        assert_eq!(p.clip(id).unwrap().get(Param::Volume, 0.0), 0.5);
    }
    assert_eq!(p, was, "once around changes nothing");
    p.next_take(&[id].into(), -1).unwrap();
    assert_eq!(p.clip(id).unwrap().take(), Some(2));
    p.choose_take(id, 1).unwrap();
    assert!(step_words(&was, &p, &BTreeSet::new()).starts_with("Chose another take"));

    // a trim is for all of them, moving the picture under the clip only for the one that is seen
    p.trim_start(id, 15, true);
    p.slip(id, 30);
    assert_eq!(seen(&p, 0)[0], (0, 75, 6.5, 100));
    p.choose_take(id, 0).unwrap();
    assert_eq!(seen(&p, 0)[0], (0, 75, 1.5, 100));
    p.choose_take(id, 1).unwrap();
    assert_eq!(seen(&p, 0)[0], (0, 75, 6.5, 100));

    // each half has its own
    let right = p.split(id, 30).unwrap();
    p.choose_take(right, 2).unwrap();
    assert_eq!(seen(&p, 0), [(0, 30, 6.5, 100), (30, 45, 11.5, 100), (75, 30, 0.0, 101)]);
}

#[test]
fn a_short_take_makes_the_clip_shorter_only_while_it_is_seen() {
    let (mut p, ids) = film(&[(100, 1.0, 90), (101, 18.5, 45), (102, 0.5, 45), (101, 0.0, 30)]);
    let id = together(&mut p, &ids[..3]);
    let first = p.clone();
    // enough in the file, when it begins earlier
    p.choose_take(id, 1).unwrap();
    assert_eq!(seen(&p, 0), [(0, 90, 17.0, 101), (90, 30, 0.0, 101)]);
    // not enough at all
    p.choose_take(id, 2).unwrap();
    assert_eq!(seen(&p, 0), [(0, 60, 0.0, 102), (60, 30, 0.0, 101)]);
    p.choose_take(id, 0).unwrap();
    assert_eq!(seen(&p, 0), seen(&first, 0));
    // somebody made it shorter since, then it stays so
    p.choose_take(id, 2).unwrap();
    p.trim_end(id, 50, true);
    p.choose_take(id, 0).unwrap();
    assert_eq!(seen(&p, 0)[0], (0, 50, 1.0, 100));

    // backwards and twice as fast it has one second
    let mut p = first;
    (p.clip_mut(id).unwrap().speed, p.clip_mut(id).unwrap().reverse) = (2.0, true);
    p.choose_take(id, 2).unwrap();
    assert_eq!(seen(&p, 0)[0], (0, 30, 0.0, 102));
    p.choose_take(id, 0).unwrap();
    assert_eq!(seen(&p, 0)[0], (0, 90, 1.0, 100));

    // without the magnet nothing is pushed away
    p.magnetic = false;
    (p.clip_mut(id).unwrap().speed, p.clip_mut(id).unwrap().reverse) = (1.0, false);
    p.choose_take(id, 2).unwrap();
    p.tracks[0].clips[1].start = 70;
    p.choose_take(id, 0).unwrap();
    assert_eq!(seen(&p, 0), [(0, 70, 1.0, 100), (70, 30, 0.0, 101)]);
}

#[test]
fn clips_above_each_other_and_their_sound_go_together() {
    let (mut p, ids) = film(&[(100, 1.0, 90), (101, 4.0, 60)]);
    ids.iter().for_each(|id| p.detach_audio(*id));
    let both = p.clone();
    let lanes = |p: &Project| (seen(p, 0), seen(p, 1));
    assert_eq!(p.put_takes(&ids.iter().copied().collect()).unwrap().len(), 2);
    p.choose_take(ids[0], 1).unwrap();
    assert_eq!(lanes(&p), (vec![(0, 90, 4.0, 101)], vec![(0, 90, 4.0, 101)]));
    // from the sound it is the same, and only one step when both are selected
    let all = p.with_groups(&[ids[0]].into());
    p.next_take(&all, 1).unwrap();
    assert_eq!(lanes(&p), (vec![(0, 90, 1.0, 100)], vec![(0, 90, 1.0, 100)]));
    p.tracks[1].lock = true;
    assert!(p.choose_take(ids[0], 1).is_err() && seen(&p, 0)[0].3 == 100);
    p.tracks[1].lock = false;
    let out = p.spread_takes(&all);
    assert_eq!((out.len(), lanes(&p)), (4, lanes(&both)));
    let group = |p: &Project, t: usize, i: usize| p.tracks[t].clips[i].group;
    assert!(group(&p, 0, 1).is_some() && group(&p, 0, 1) == group(&p, 1, 1) && group(&p, 0, 0) != group(&p, 0, 1));

    // the first one still has its sound in it
    let mut p = both.clone();
    p.tracks[1].clips.remove(0);
    assert!(p.put_takes(&ids.iter().copied().collect()).unwrap_err().contains("Detach"));

    let (mut p, ids) = film(&[(100, 1.0, 90)]);
    let over = Clip { src_in: 7.0, ..Clip::new(200, Kind::Media(101), 0, 60) };
    p.next_id = 201;
    p.place_on_top(over);
    let id = together(&mut p, &[200, ids[0]]);
    assert_eq!((id, p.tracks[1].clips.len(), p.clip(id).unwrap().takes.len()), (ids[0], 0, 2));
}

#[test]
fn takes_come_back_as_the_clips_they_were() {
    let (mut p, ids) = film(&[(100, 1.0, 90), (100, 5.0, 105), (102, 0.5, 45), (101, 0.0, 30)]);
    let was = seen(&p, 0);
    let before = p.clone();
    let id = together(&mut p, &ids[..3]);
    let one = p.clone();
    p.spread_takes(&[id].into());
    p.pack_main();
    assert_eq!(seen(&p, 0), was);
    assert!(p.tracks[0].clips.iter().all(|c| c.takes.is_empty()));
    assert!(step_words(&one, &p, &BTreeSet::new()).starts_with("Took the takes of"));
    // no room behind it: what is there stays, the others go above
    let mut p = one;
    p.magnetic = false;
    p.spread_takes(&[id].into());
    assert_eq!(seen(&p, 0), [was[0], (90, 30, 0.0, 101)]);
    assert_eq!(seen(&p, p.of_kind(TrackKind::Video)[1]), [(90, 105, 5.0, 100), (195, 45, 0.5, 102)]);
    // takes of takes are all takes of one place
    let mut p = before;
    let a = together(&mut p, &ids[..2]);
    p.choose_take(a, 1).unwrap();
    let id = together(&mut p, &[a, ids[2]]);
    assert_eq!((p.clip(id).unwrap().takes.len(), p.clip(id).unwrap().take()), (3, Some(1)));
    p.choose_take(id, 0).unwrap();
    assert_eq!(seen(&p, 0)[0], (0, 90, 1.0, 100));
}

#[test]
fn what_belongs_to_a_take_goes_with_it() {
    let (mut p, ids) = film(&[(100, 1.0, 90), (101, 5.0, 90)]);
    let repair = Repair { area: Area::Box([1.0, 100.0], [2.0, 200.0]), cure: Cure::Remove };
    let c = p.clip_mut(ids[0]).unwrap();
    (c.sound, c.repairs, c.fade_in) = (1, vec![repair.clone()], 10);
    let id = together(&mut p, &ids);
    let has = |p: &Project| (p.clip(id).unwrap().sound, p.clip(id).unwrap().repairs.len(), p.clip(id).unwrap().fade_in);
    assert_eq!(has(&p), (1, 1, 10));
    p.choose_take(id, 1).unwrap();
    assert_eq!(has(&p), (0, 0, 10));
    p.choose_take(id, 0).unwrap();
    assert_eq!(has(&p), (1, 1, 10));
}

#[test]
fn a_file_of_an_unseen_take_is_used() {
    let (mut p, ids) = film(&[(100, 1.0, 90), (102, 0.0, 60), (101, 5.0, 90)]);
    assert!(p.for_a_file().unwrap().0.version < TAKES);
    let id = together(&mut p, &ids);
    p.choose_take(id, 1).unwrap();
    let (file, text) = p.for_a_file().unwrap();
    assert_eq!(file.version, TAKES);
    assert_eq!(Project::read(&text, "x").unwrap().clip(id), p.clip(id));
    assert_eq!(crate::collect::only_used(&p).media.len(), 3);
    assert_eq!((p.uses(101), p.only_users(102)), (1, 0));
    // the clip shows what is left, as long as it was
    p.remove_media(102);
    assert_eq!((seen(&p, 0), p.clip(id).unwrap().takes.len()), (vec![(0, 90, 1.0, 100)], 2));
    assert_eq!(p.replace_everywhere(101, 103).is_ok(), false, "a sound is no picture");
    p.media.push(Media { id: 300, ..p.media(101).unwrap().clone() });
    p.replace_everywhere(101, 300).unwrap();
    p.choose_take(id, 1).unwrap();
    assert_eq!(seen(&p, 0), [(0, 90, 5.0, 300)]);
    p.replace(&[id].into(), 100, true).unwrap();
    p.next_take(&[id].into(), 1).unwrap();
    assert_eq!(seen(&p, 0), [(0, 90, 1.0, 100)]);
    p.remove_media(300);
    p.remove_media(100);
    assert!(p.tracks[0].clips.is_empty());
}

#[test]
fn not_everything_can_be_a_take() {
    let (mut p, ids) = film(&[(100, 1.0, 90)]);
    assert!(p.put_takes(&ids.iter().copied().collect()).unwrap_err().contains("two or more"));
    p.next_id = 210;
    p.place(TrackKind::Audio, Clip::new(200, Kind::Media(103), 0, 60));
    p.place_on_top(Clip::new(201, Kind::Text(TextStyle::default()), 0, 60));
    for other in [200, 201] {
        let before = p.clone();
        assert!(p.put_takes(&[ids[0], other].into()).is_err() && p == before);
    }
    assert!(p.next_take(&[ids[0]].into(), 1).is_err());
}
