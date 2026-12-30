//! Words that go to another place, against a plain list of what every track has at every frame.
use super::cutout_tests::*;
use super::fuzz::{Dice, Seeds};
use super::*;

/// Moves these words right before or `after` the word `to`. False when they are there already.
fn shift(p: &mut Project, words: &str, to: &str, after: bool) -> Result<bool, &'static str> {
    let t = p.transcript();
    let at = |w: &str| t.words.iter().position(|x| said(p, x) == w).unwrap_or_else(|| panic!("nobody says {w}"));
    let chosen: Vec<usize> = words.split(' ').map(at).collect();
    match t.to_move(p, &|i| chosen.contains(&i), (at(to), after), &deaf)? {
        Some(parts) => change(p, |p| p.change_places(parts)).map(|_| true),
        None => Ok(false),
    }
}
/// a list with two neighbouring parts of it in the other order
fn turned(all: &[Seen], [lo, mid, hi]: [i64; 3]) -> Vec<Seen> {
    let order = (0..lo).chain(mid..hi).chain(lo..mid).chain(hi..(all.len() as i64).max(hi));
    let mut out: Vec<Seen> = order.map(|i| all.get(i as usize).copied().flatten()).collect();
    while out.last().is_some_and(|x| x.is_none()) {
        out.pop();
    }
    out
}

#[test]
fn a_sentence_goes_to_another_place_and_back() {
    let mut p = show(&[]);
    let id = p.tracks[0].clips[0].id;
    p.detach_audio(id);
    let was = p.clone();
    for (to, after, order) in [
        ("five", false, "one four two three five six"),
        ("six", true, "one four five six two three"),
        ("one", false, "two three one four five six"),
    ] {
        let mut p = was.clone();
        assert_eq!(shift(&mut p, "two three", to, after), Ok(true));
        assert_eq!((heard(&p, false), p.end()), (order.into(), 600), "nothing gets longer");
        assert_eq!(film(&p, 0), film(&p, 1), "picture and sound go together");
        assert!(p.bin.is_none());
        assert_eq!(shift(&mut p, "two three", "one", true), Ok(true));
        assert_eq!((all(&p), spans(&p, 0)), (all(&was), vec![(0, 600)]), "back at its place it is one clip again");
    }
    let mut p = was.clone();
    for (to, after) in [("one", true), ("four", false), ("two", false), ("three", true)] {
        assert_eq!(shift(&mut p, "two three", to, after), Ok(false), "{to} {after}: it is there already");
    }
    assert_eq!(p, was);
}

#[test]
fn what_lies_over_a_sentence_goes_along_and_music_goes_on() {
    // the words are at 30, 90, 150, 210, 270 and 330
    let mut p = show(&[]);
    let song = file(&mut p, 100.0, false, vec![]);
    let bed = clip(&mut p, 1, song, 0, 600, 3.0);
    let fx = p.add_track(TrackKind::Audio);
    let bell = clip(&mut p, fx, song, 91, 8, 50.0);
    let t = over(&mut p, &[(20, 60), (88, 112), (145, 175), (175, 400)]);
    let ids: Vec<Id> = p.tracks[t].clips.iter().map(|c| c.id).collect();
    let s = subtitles(&mut p, &[(25, 110, "one two"), (145, 200, "three"), (205, 290, "four five")]);
    let mark = |t: i64, name: &str| Marker { t, name: name.into(), ..Default::default() };
    p.markers = vec![mark(92, "a"), mark(215, "b")];
    assert_eq!(shift(&mut p, "two", "five", false), Ok(true));
    assert_eq!(heard(&p, false), "one three four two five six");
    let told = p.transcript();
    let now = |word: &str| told.words.iter().find(|w| said(&p, w) == word).unwrap().from as i64;
    let (on, back) = (now("two") - 90, 150 - now("three"));
    let start = |id: Id| p.clip(id).unwrap().start;
    assert_eq!([start(bed), start(bell)], [0, 91 + on]);
    assert_eq!(ids.iter().map(|id| start(*id)).collect::<Vec<_>>(), [20, 88 + on, 145 - back, 175]);
    assert_eq!(p.clip(ids[1]).unwrap().len, 24);
    let s = lines(&p, p.tracks.iter().position(|t| t.captions).unwrap_or(s));
    assert_eq!(s.iter().map(|l| &l.2[..]).collect::<Vec<_>>(), ["one", "three", "four", "two", "five"]);
    assert_eq!(p.markers.iter().map(|m| (&m.name[..], m.t)).collect::<Vec<_>>(), [("b", 215 - back), ("a", 92 + on)]);
}

#[test]
fn words_cut_out_before_go_along_and_can_come_back() {
    let mut p = show(&[]);
    cut(&mut p, "three");
    assert_eq!(shift(&mut p, "two four", "six", true), Ok(true));
    assert_eq!((heard(&p, false), heard(&p, true)), ("one five six two four".into(), "three".into()));
    back(&mut p, "three");
    assert_eq!((heard(&p, false), p.end()), ("one five six two three four".into(), 600));
    assert_eq!(p.bin, None);
}

#[test]
fn what_can_not_go_cleanly_stays_as_it_is() {
    // somebody else says something long over the start of "three", and something short within "four"
    let mut p = show(&[("never", 0.1), ("hm", 7.1)]);
    let words = std::sync::Arc::make_mut(&mut p.media[1].talks[0].words);
    (words[0].start, words[0].end) = (3500, 5200);
    let was = p.clone();
    assert!(shift(&mut p, "three", "six", true).is_err());
    assert_eq!(p, was);
    assert_eq!(shift(&mut p, "four", "six", true), Ok(true));
    let told = p.transcript();
    let now = |word: &str| told.words.iter().find(|w| said(&p, w) == word).unwrap().from as i64;
    assert_eq!(now("hm") - now("four"), 3, "what is said meanwhile goes along");
    for t in 0..2 {
        let mut p = was.clone();
        p.tracks[t].lock = true;
        let was = p.clone();
        assert!(shift(&mut p, "four", "six", true).is_err());
        assert_eq!(p, was);
    }
    let mut p = show(&[]);
    let song = file(&mut p, 100.0, false, vec![]);
    clip(&mut p, 1, song, 0, 500, 0.0);
    p.tracks[1].lock = true;
    assert_eq!(shift(&mut p, "four", "six", true), Ok(true), "music does not mind");
}

#[test]
fn between_two_recordings_nothing_is_cut() {
    let mut p = Project { fps: FPS, ..Default::default() };
    let a = file(&mut p, 10.0, true, talk(&[("one", 1.0), ("two", 4.0)]));
    let b = file(&mut p, 10.0, true, talk(&[("three", 3.0), ("four", 6.0)]));
    let c = file(&mut p, 10.0, true, talk(&[("five", 3.0)]));
    [a, b, c].iter().enumerate().for_each(|(i, m)| _ = clip(&mut p, 0, *m, i as i64 * 300, 300, 0.0));
    let was = p.clone();
    assert_eq!(shift(&mut p, "five", "three", false), Ok(true));
    assert_eq!(p.tracks[0].clips.iter().map(|c| c.media().unwrap()).collect::<Vec<_>>(), [a, c, b], "all of the recording");
    p = was;
    assert_eq!(shift(&mut p, "four", "three", false), Ok(true));
    let first = p.tracks[0].clips[1].len;
    assert!((60..90).contains(&first), "the silence before the first word stays where it is: {first}");
}

/// Every track that belongs to the words has the same frames as before in the new order, all others keep all they have, and words
/// that were cut out still come back.
#[test]
fn random_words_move_and_nothing_is_lost() {
    let (mut moves, mut refused) = (0, 0);
    for seed in Seeds::new(60) {
        let mut d = Dice::new(seed);
        let mut p = studio(&mut d);
        change(&mut p, |_| ());
        for n in 0..12 {
            let (before, told) = (p.clone(), p.transcript());
            let words = told.words.len();
            let (from, to) = (d.below(words), d.below(words));
            let chosen = from..from + 1 + d.below(8);
            if d.below(4) == 0 {
                let cuts = told.without(&p, &|i| chosen.contains(&i), true, &deaf);
                change(&mut p, |p| p.cut_out(&cuts));
                continue;
            }
            let parts = match told.to_move(&p, &|i| chosen.contains(&i), (to, d.yes()), &deaf) {
                Ok(Some(parts)) => parts,
                r => {
                    refused += r.is_err() as usize;
                    continue;
                }
            };
            let here = format!("seed {seed}, step {n}, {parts:?}");
            change(&mut p, |p| p.change_places(parts)).unwrap();
            moves += 1;
            for t in 0..3 {
                let (is, mut want) = (film(&p, t), turned(&film(&before, t), parts));
                if t == 0 && p.magnetic {
                    // a hole there is filled with a picture that stands still
                    want.iter_mut().zip(&is).for_each(|(w, is)| *w = w.or(*is));
                }
                alike(&is, &want).unwrap_or_else(|e| panic!("{here}: track {t}, {e}"));
            }
            // one that a cut has halved before can be heard at both ends, so once is enough
            let list = |p: &Project| {
                let mut all: Vec<(WordId, bool)> = p.transcript().words.iter().map(|w| (w.word, w.gone.is_some())).collect();
                all.sort();
                all.dedup();
                all
            };
            assert_eq!(list(&p), list(&before), "{here}: words");
            let more = |p: &Project| p.tracks.iter().skip(3).filter(|t| !t.captions).flat_map(|t| &t.clips).map(|c| c.len).sum::<i64>();
            assert_eq!(more(&p), more(&before), "{here}: pictures and music");
            let text = |p: &Project| {
                let clips = p.tracks.iter().filter(|t| t.captions).flat_map(|t| &t.clips);
                let mut all: Vec<String> = clips.flat_map(|c| c.words().unwrap().split_whitespace().map(String::from)).collect();
                all.sort();
                all
            };
            assert_eq!(text(&p), text(&before), "{here}: captions");
            super::fuzz::sound(&p).unwrap_or_else(|e| panic!("{here}: {e}"));
        }
        let told = p.transcript();
        change(&mut p, |p| p.bring_back(&told, &|_| true));
        assert!(p.transcript().words.iter().all(|w| w.gone.is_none()), "seed {seed}: all words come back");
        super::fuzz::sound(&p).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
    }
    println!("{moves} moves, {refused} refused");
    assert!(std::env::var("FUZZ_SEED").is_ok() || moves > 100);
}
