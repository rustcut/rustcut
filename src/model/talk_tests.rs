use super::*;
use std::collections::BTreeSet;
use std::sync::Arc;

/// words of 300 ms with 100 ms between them from second one on, "|" is a pause of two seconds more
fn talk(text: &str) -> Talk {
    let mut at = 1000;
    let mut words = vec![];
    for w in text.split_whitespace() {
        if w == "|" {
            at += 2000;
            continue;
        }
        words.push(Said { text: w.into(), start: at, end: at + 300, sure: 90 });
        at += 400;
    }
    Talk { words: Arc::new(words), ..Default::default() }
}

/// a film of a minute in which that is said, at 30 frames a second: word n from frame 30 + 12 n to 39 + 12 n
fn film(text: &str) -> Project {
    let mut p = Project::default();
    p.media.push(Media {
        id: 100,
        dur: 60.0,
        video: true,
        audio: true,
        w: 64,
        h: 36,
        fps: 30.0,
        talks: vec![talk(text)],
        ..Default::default()
    });
    p.media.push(Media { id: 101, dur: 300.0, audio: true, name: "song.mp3".into(), ..Default::default() });
    p.next_id = 200;
    p.tracks[0].clips.push(Clip::new(1, Kind::Media(100), 0, 1800));
    p
}
fn quiet(_: &Clip, _: f64) -> Option<f32> {
    None
}
fn text(p: &Project, t: &Transcript, gone: bool) -> String {
    let words = t.words.iter().filter(|w| w.gone.is_some() == gone);
    words.map(|w| p.word(w.word).unwrap().text.as_str()).collect::<Vec<_>>().join(" ")
}
fn heard(p: &Project) -> String {
    text(p, &p.transcript(), false)
}
fn gone(p: &Project) -> String {
    text(p, &p.transcript(), true)
}
/// the words that are cut in the window: marked, then Delete
fn cut(p: &mut Project, words: &str) -> Vec<(i64, i64)> {
    let t = p.transcript();
    let is = |i: usize| words.split(' ').any(|w| p.word(t.words[i].word).unwrap().text == w);
    let cuts = t.without(p, &is, true, &quiet);
    p.cut_out(&cuts);
    p.check().unwrap();
    cuts
}
fn back(p: &mut Project, words: &str) {
    let t = p.transcript();
    let said = p.clone();
    let is = |i: usize| t.words[i].gone.is_some() && words.split(' ').any(|w| said.word(t.words[i].word).unwrap().text == w);
    p.bring_back(&t, &is);
    p.check().unwrap();
}
fn spans(p: &Project, t: usize) -> Vec<(i64, i64)> {
    p.tracks[t].clips.iter().map(|c| (c.start, c.end())).collect()
}

#[test]
fn a_word_is_where_its_clip_is() {
    let mut p = film("one two three four five six");
    let at = |p: &Project, w: &str| -> Vec<(i64, i64)> {
        let t = p.transcript();
        let is = |t: &&Told| t.gone.is_none() && p.word(t.word).unwrap().text == w;
        t.words.iter().filter(is).map(|t| (t.from.round() as i64, t.to.round() as i64)).collect()
    };
    assert_eq!((at(&p, "one"), at(&p, "three")), (vec![(30, 39)], vec![(54, 63)]));
    p.magnetic = false;
    p.tracks[0].clips[0].start = 100;
    assert_eq!(at(&p, "three"), [(154, 163)]);
    // cut in two, the second half comes first now
    let new = p.split(1, 100 + 52).unwrap();
    p.clip_mut(new).unwrap().start = 2000;
    assert_eq!((at(&p, "two"), at(&p, "three")), (vec![(142, 151)], vec![(2002, 2011)]));
    assert_eq!(heard(&p), "one two three four five six");
    p.set_speed(new, 2.0);
    assert_eq!((at(&p, "three"), at(&p, "four")), (vec![(2001, 2006)], vec![(2007, 2012)]));
    p.set_speed(new, 1.0);
    // backwards it is said the other way round
    p.set_ramp(1, None);
    let c = p.clip_mut(1).unwrap();
    c.turn_around();
    let len = c.len;
    assert_eq!(at(&p, "one"), [(100 + len - 39, 100 + len - 30)]);
    assert_eq!(heard(&p), "two one three four five six");

    // a curve, keyframes of the time, a frame that is held, and the same piece twice
    let mut p = film("one two three four five six");
    p.set_ramp(1, Some(Ramp::new(&vec![(0.0, 2.0, Ease::Linear), (1.0, 2.0, Ease::Linear)], (0.0, 60.0), false)));
    assert_eq!(at(&p, "three")[0].0, 27);
    p.remap(1);
    assert_eq!(at(&p, "three")[0].0, 27);
    let mut p = film("one two three four five six");
    let c = Clip { start: 1800, id: 7, ..p.clip(1).unwrap().clone() };
    p.tracks[0].clips.push(c);
    assert_eq!(at(&p, "three"), [(54, 63), (1854, 1863)]);
    p.clip_mut(1).unwrap().muted = true;
    assert_eq!(at(&p, "three"), [(1854, 1863)]);
    p.clip_mut(7).unwrap().freeze = true;
    assert_eq!(heard(&p), "");
    // another file in its place says something else
    let mut p = film("one two three");
    p.media.push(Media { id: 102, dur: 60.0, talks: vec![talk("another film")], ..p.media[0].clone() });
    p.replace(&[1].into(), 102, false).unwrap();
    assert_eq!(heard(&p), "another film");
}

#[test]
fn words_are_heard_through_compound_clips() {
    let mut p = film("one two three four five six");
    p.trim_start(1, 50, true);
    p.trim_end(1, 100, true);
    let id = p.make_compound(&[1].into()).unwrap().0;
    p.set_speed(id, 0.5);
    let t = p.transcript();
    assert_eq!(text(&p, &t, false), "three four five six");
    assert_eq!((t.words[0].from.round(), t.words[0].to.round(), t.words[0].clip), (8.0, 26.0, id));
    cut(&mut p, "four five");
    assert_eq!((heard(&p), gone(&p)), ("three six".into(), "four five".into()));
    assert!(p.tracks[0].clips.iter().all(|c| p.media_of(c).unwrap().is_line()), "the compound clip is cut, not what is in it");
    back(&mut p, "four five");
    assert_eq!((heard(&p), p.tracks[0].clips.len()), ("three four five six".into(), 1));
}

#[test]
fn a_cut_goes_into_the_quietest_place() {
    let p = film("one two three four | five six");
    let t = p.transcript();
    let find = |words: &[usize], level: Level| t.without(&p, &|i| words.contains(&i), true, level);
    // 100 ms are three frames: without a sound it is the middle of them
    assert_eq!(find(&[1], &quiet), [(40, 52)]);
    assert_eq!(find(&[1, 2], &quiet), [(40, 64)]);
    assert_eq!(find(&[0, 2], &quiet), [(21, 40), (52, 64)]);
    // the next word begins earlier than its time says, and the one before rings on
    let level = |_: &Clip, k: f64| Some(if k == 42.0 || k == 51.0 { -50.0 } else { -12.0 });
    assert_eq!(find(&[1], &level), [(42, 51)]);
    // a long pause stays, but for the little beside the word
    assert_eq!(find(&[3], &quiet), [(64, 84)]);
    assert_eq!(find(&[4], &quiet), [(129, 148)]);
    // the end of the film goes with the last word only as far
    assert_eq!(find(&[5], &quiet), [(148, 168)]);

    // four times as fast a word is only two frames long, and never less than one is taken out
    let mut p = film("one two three");
    p.set_speed(1, 20.0);
    let t = p.transcript();
    for i in 0..3 {
        let c = t.without(&p, &|k| k == i, true, &quiet);
        assert!(c.len() == 1 && c[0].1 > c[0].0, "{c:?}");
    }
}

#[test]
fn what_belongs_together_is_cut_together() {
    let mut p = film("one two three four five six");
    p.detach_audio(1);
    let song = p.add_track(TrackKind::Audio);
    p.tracks[song].clips.push(Clip::new(50, Kind::Media(101), 0, 3000));
    let title = |id: Id, start: i64| Clip::new(id, Kind::Text(TextStyle::default()), start, 20);
    let over = p.add_track(TrackKind::Video);
    p.tracks[over].clips = vec![title(51, 10), title(52, 600)];
    let locked = p.add_track(TrackKind::Video);
    p.tracks[locked].clips = vec![title(53, 600)];
    p.tracks[locked].lock = true;
    let before = p.clone();
    assert_eq!(cut(&mut p, "two four"), [(40, 52), (64, 76)]);
    let two = vec![(0, 40), (40, 52), (52, 1776)];
    assert_eq!((spans(&p, 0), spans(&p, 1)), (two.clone(), two), "picture and sound have the same cuts");
    assert_eq!(spans(&p, song), [(0, 3000)], "the music plays on");
    assert_eq!((spans(&p, over), spans(&p, locked)), (vec![(10, 30), (576, 596)], vec![(600, 620)]));
    for (a, b) in p.tracks[0].clips.iter().zip(&p.tracks[1].clips) {
        assert!((a.src_in - b.src_in).abs() < 1e-9 && a.group == b.group && a.group.is_some());
    }
    assert_eq!((heard(&p), gone(&p)), ("one three five six".into(), "two four".into()));

    // all of it back is the film as it was, but for new numbers of groups
    back(&mut p, "two four");
    let bare = |p: &Project| {
        let mut all: Vec<Clip> = p.tracks.iter().flat_map(|t| t.clips.clone()).collect();
        all.iter_mut().for_each(|c| c.group = None);
        all
    };
    assert_eq!(bare(&p), bare(&before));

    // a voice on a track for sound cuts the picture over it, and the other voice too
    let mut p = film("");
    p.media.push(Media { id: 102, dur: 60.0, audio: true, talks: vec![talk("one two three")], ..Default::default() });
    p.media.push(Media { id: 103, dur: 60.0, audio: true, talks: vec![talk("| | hello there")], ..Default::default() });
    p.tracks[1].clips.push(Clip::new(60, Kind::Media(102), 0, 1800));
    let t = p.add_track(TrackKind::Audio);
    p.tracks[t].clips.push(Clip::new(61, Kind::Media(103), 0, 1800));
    cut(&mut p, "two");
    let two = vec![(0, 40), (40, 1788)];
    assert_eq!((spans(&p, 0), spans(&p, 1), spans(&p, t)), (two.clone(), two.clone(), two));
    // a track that is locked stays
    p.tracks[0].lock = true;
    cut(&mut p, "hello");
    assert_eq!((p.tracks[0].clips.len(), p.tracks[1].clips.len()), (2, 3));
}

#[test]
fn single_words_come_back() {
    let mut p = film("one two three four five six");
    cut(&mut p, "two three four five");
    assert_eq!((heard(&p), gone(&p)), ("one six".into(), "two three four five".into()));
    back(&mut p, "three four");
    assert_eq!((heard(&p), gone(&p)), ("one three four six".into(), "two five".into()));
    back(&mut p, "two");
    assert_eq!((heard(&p), p.tracks[0].clips.len()), ("one two three four six".into(), 2), "no cut is left where nothing is missing");
    back(&mut p, "five");
    assert_eq!((spans(&p, 0), gone(&p)), (vec![(0, 1800)], String::new()));

    // the first and the last words, also where the clip was trimmed by hand. What that took is no word that was cut out
    cut(&mut p, "one two six");
    assert_eq!(heard(&p), "three four five");
    p.trim_end(1, 0, true);
    back(&mut p, "two one");
    assert!(heard(&p).starts_with("one two") && gone(&p) == "six", "{}, {}", heard(&p), gone(&p));

    // backwards and faster it is the same
    let mut p = film("one two three four five six");
    p.set_speed(1, 1.5);
    p.clip_mut(1).unwrap().turn_around();
    let was = spans(&p, 0);
    cut(&mut p, "three four");
    assert_eq!((heard(&p), gone(&p)), ("six five two one".into(), "four three".into()));
    back(&mut p, "four three");
    assert_eq!((heard(&p), spans(&p, 0)), ("six five four three two one".into(), was));
}

#[test]
fn captions_lose_the_words_too() {
    let mut p = film("one two three four five six");
    let like = Clip::new(0, Kind::Text(TextStyle::default()), 0, 1);
    let words = &p.media[0].talks[0].words;
    let cue = |r: std::ops::Range<usize>| {
        let said = words[r].to_vec();
        let text = said.iter().map(|w| &w.text[..]).collect::<Vec<_>>().join(" ");
        Cue { start: said[0].start, end: said.last().unwrap().end + 100, text, said }
    };
    let cues = vec![cue(0..3), cue(3..4), cue(4..6)];
    p.add_captions("Captions", cues, 0, &like);
    let t = p.tracks.iter().position(|t| t.captions).unwrap();
    let lines = |p: &Project| p.tracks[t].clips.iter().map(|c| (c.start, c.end(), c.words().unwrap().to_string())).collect::<Vec<_>>();
    cut(&mut p, "two four");
    assert_eq!(lines(&p), [(30, 52, "one three".to_string()), (54, 78, "five six".into())]);
    let c = &p.tracks[t].clips[1];
    assert_eq!(c.spoken().iter().map(|w| c.start + w.t).collect::<Vec<_>>(), [54, 66], "they are lit in time");
}

#[test]
fn only_the_text_of_a_word_is_corrected() {
    let mut p = film("one tow three");
    let t = p.transcript();
    p.correct(t.words[1].word, "  two\nmore ");
    p.correct(t.words[0].word, "  ");
    p.correct(WordId { n: 99, ..t.words[0].word }, "x");
    assert_eq!((heard(&p), p.transcript()), ("one two more three".into(), t));
    assert_eq!(p.media[0].talks[0].words[1].sure, 100);
}

#[test]
fn the_history_says_which_words() {
    let mut p = film("one two three four five six");
    let was = p.clone();
    cut(&mut p, "two three");
    assert_eq!(step_words(&was, &p, &BTreeSet::new()), "Cut out “two three”");
    let was = p.clone();
    back(&mut p, "two three");
    assert_eq!(step_words(&was, &p, &BTreeSet::new()), "Brought back “two three”");
    let was = p.clone();
    p.correct(p.transcript().words[0].word, "won");
    assert_eq!(step_words(&was, &p, &BTreeSet::new()), "Corrected a word");
    let was = p.clone();
    p.split(1, 45);
    assert!(step_words(&was, &p, &BTreeSet::new()).starts_with("Split"));
}

#[test]
fn words_do_not_go_along_in_a_template() {
    let mut p = film("one two three");
    p.split(1, 45);
    let (q, _) = p.as_template(&[1].into());
    assert!(q.media.iter().any(|m| m.id == 100) && q.media.iter().all(|m| m.talks.is_empty()));
}

#[test]
fn paragraphs_end_at_pauses_and_with_the_speaker() {
    let mut p = film("one two | three four");
    let parts = |p: &Project| {
        let t = p.transcript();
        let one = |r: &std::ops::Range<usize>| {
            let words = t.words[r.clone()].iter().map(|w| p.word(w.word).unwrap().text.clone());
            (t.words[r.start].track, words.collect::<Vec<_>>().join(" "))
        };
        t.parts.iter().map(one).collect::<Vec<_>>()
    };
    assert_eq!(parts(&p), [(0, "one two".to_string()), (0, "three four".into())]);
    p.cut_out(&[(66, 100)]);
    assert_eq!(parts(&p).len(), 2, "a pause that was shortened still ends a paragraph");
    p = film("one two | three four");
    p.media.push(Media { id: 103, dur: 60.0, audio: true, talks: vec![talk("| hello")], ..Default::default() });
    p.tracks[1].clips.push(Clip::new(61, Kind::Media(103), 0, 1800));
    p.media[1].talks = vec![talk("never")];
    assert_eq!(parts(&p), [(0, "one two".to_string()), (1, "hello".into()), (0, "three four".into())]);
    // another recording right behind it
    let mut p = film("one two");
    p.media.push(Media { id: 102, talks: vec![talk("three")], ..p.media[0].clone() });
    p.trim_end(1, 52, true);
    p.tracks[0].clips.push(Clip { src_in: 1.0, ..Clip::new(7, Kind::Media(102), 52, 30) });
    assert_eq!(parts(&p), [(0, "one two".to_string()), (0, "three".into())]);
    let p = film(&"We go on and on. ".repeat(28));
    let all = parts(&p);
    assert!(all.len() == 3 && all.iter().all(|p| p.1.ends_with("on.")), "{all:?}");
}

#[test]
fn fillers_are_found_in_every_language() {
    let find = |text: &str| {
        let p = film(text);
        let t = p.transcript();
        let words = |f: &Find| f.words.iter().map(|i| p.word(t.words[*i].word).unwrap().text.clone()).collect::<Vec<_>>().join(" ");
        t.finds(&p).iter().map(|f| (f.why, words(f))).collect::<Vec<_>>()
    };
    let is = |why, w: &str| (why, w.to_string());
    use Why::*;
    assert_eq!(
        find("Um, the film is, you know, about the, uh, city that I like."),
        [is(Filler, "Um,"), is(Maybe, "you know,"), is(Filler, "uh,"), is(Maybe, "like.")]
    );
    assert_eq!(
        find("Эээ, ну вот, я как бы не знаю, что это, эм, такое"),
        [is(Filler, "Эээ,"), is(Maybe, "ну"), is(Maybe, "вот,"), is(Maybe, "как бы"), is(Filler, "эм,")]
    );
    // "er" and "um" are ordinary words of German
    assert_eq!(find("Und dann ist er um die Ecke, ähm, das war nicht der Plan"), [is(Filler, "ähm,")]);
    assert_eq!(find(""), []);
}

#[test]
fn a_sentence_said_again_goes_the_first_time() {
    let find = |text: &str| {
        let p = film(text);
        let t = p.transcript();
        let all = t.finds(&p).into_iter().filter(|f| f.why == Why::Twice).flat_map(|f| f.words);
        all.map(|i| p.word(t.words[i].word).unwrap().text.clone()).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(find("Hi. Today we build a boat. | Today we build a boat. It is fun."), "Today we build a boat.");
    // broken off, with a word more, and three times
    assert_eq!(find("Hi. So today we are | So today we are going to build a boat"), "So today we are");
    assert_eq!(find("Hi. Today we um build a boat | today we build a small boat and swim"), "Today we um build a boat");
    assert_eq!(
        find("Now we take the hammer. Now we take the hammer. Now we take the hammer. Good."),
        "Now we take the hammer. Now we take the hammer."
    );
    // these are meant
    assert_eq!(find("I came, I saw, I won. No no no. It is very very good, and it is very cheap."), "");
}

#[test]
fn pauses_are_shortened_and_not_taken_away() {
    let p = film("one two | three um | four");
    let t = p.transcript();
    let none = |_: usize| false;
    let all = t.pauses(&p, &none, 1.0, &quiet);
    assert_eq!(all.iter().map(|x| (x.after, x.before, (x.secs * 10.0).round())).collect::<Vec<_>>(), [(1, 2, 21.0), (3, 4, 21.0)]);
    // 2.1 s become half a second: 15 frames, half of them at each side
    let (a, b) = t.shorten(&p, &all[0], 0.5, &quiet).unwrap();
    assert_eq!((a, b, 63 - (b - a)), (58, 106, 15));
    // a word that goes too makes one pause of two
    let one = t.pauses(&p, &|i| i == 3, 1.0, &quiet);
    assert_eq!((one.len(), one[1].after, one[1].before, (one[1].secs * 10.0).round()), (2, 2, 4, 25.0));
    let first = t.pauses(&p, &|i| i < 2, 1.0, &quiet);
    assert_eq!((first[0].after, first[0].before), (1, 2), "the film does not begin with the pause behind what went");
    // laughter is no silence
    let level = |_: &Clip, k: f64| {
        Some(if (80.0..90.0).contains(&k) || (180.0..190.0).contains(&k) {
            -20.0
        } else if (70.0..110.0).contains(&k) {
            -60.0
        } else {
            -18.0
        })
    };
    assert!(!t.pauses(&p, &none, 1.0, &level)[0].quiet);
    let level = |_: &Clip, k: f64| Some(if (54.0..112.0).contains(&k) { -60.0 } else { -18.0 });
    assert_eq!(t.pauses(&p, &none, 1.0, &level).iter().map(|x| x.quiet).collect::<Vec<_>>(), [true, false]);
    // somebody else speaks meanwhile
    let mut p = p;
    p.media.push(Media { id: 103, dur: 60.0, audio: true, talks: vec![talk("| hello")], ..Default::default() });
    p.tracks[1].clips.push(Clip::new(61, Kind::Media(103), 0, 1800));
    let t = p.transcript();
    assert_eq!(t.pauses(&p, &none, 1.0, &quiet).iter().filter(|x| x.secs > 2.0).count(), 1);
}

#[test]
fn a_transition_stays_when_the_first_word_goes() {
    let mut p = film("one two three");
    let mut c = Clip { start: 1800, id: 7, ..p.clip(1).unwrap().clone() };
    c.src_in = 0.95;
    c.trans = Some(Trans::dissolve(10));
    p.tracks[0].clips.push(c);
    let t = p.transcript();
    let i = t.words.iter().position(|w| w.clip == 7).unwrap();
    let cuts = t.without(&p, &|k| k == i, true, &quiet);
    p.cut_out(&cuts);
    assert_eq!(p.tracks[0].clips.len(), 2);
    assert!(p.tracks[0].clips[1].trans.is_some() && p.tracks[0].clips[1].start == 1800);
}

#[test]
fn jumps_are_hidden_until_the_words_are_back() {
    let mut p = film("one two um three four um five six");
    let was = p.clone();
    cut(&mut p, "um");
    let jumps = p.word_jumps();
    assert_eq!((jumps.len(), p.tracks[0].clips.len()), (2, 3));
    assert_eq!(p.morph(&jumps, &Trans::new(MORPH, 12)), jumps);
    // what was cut out is there to play on under both
    assert!((1..3).all(|i| p.tracks[0].around(i) == (6, 6) && p.missing(&p.tracks[0], i) == (0, 0)));
    // the word behind a cut goes too, and the cut stays hidden
    cut(&mut p, "three");
    assert_eq!(p.word_jumps().len(), 2);
    assert!(p.tracks[0].clips[1..].iter().all(|c| c.trans.as_ref().unwrap().morphs()));
    back(&mut p, "um three");
    assert_eq!(p.tracks[0].clips.len(), 1, "a transition keeps the pieces apart");
    assert_eq!((heard(&p), spans(&p, 0)), (heard(&was), spans(&was, 0)));
}

#[test]
fn words_of_files_are_saved_and_limited() {
    let mut p = film("one two");
    let d = crate::media::tests::dir("talks");
    let f = d.join("a.rustcut");
    p.save(&f).unwrap();
    let file = std::fs::read_to_string(&f).unwrap();
    assert!(file.contains(r#""words":[["one",1000,1300,90],["two",1400,1700,90]]"#), "{file}");
    assert!(file.contains(&format!(r#""version":{HEARD}"#)));
    assert_eq!(Project::load(&f).unwrap().media, p.media);
    std::fs::remove_dir_all(d).unwrap();

    let odd = |start, end| Said { text: "x".into(), start, end, sure: 255 };
    let words = vec![odd(i64::MAX, i64::MIN), odd(i64::MIN, i64::MAX), Said { text: "x".repeat(1000), ..odd(0, 1) }];
    p.media[0].talks = vec![Talk { words: Arc::new(words), ..Default::default() }; 100];
    p.check().unwrap();
    let t = &p.media[0].talks;
    assert_eq!((t.len(), t[0].words.len()), (1, 2));
    assert!(t[0].words.iter().all(|w| w.start < w.end && w.sure <= 100) && t[0].words[0].start == 0);
    p.transcript();
}

/// A recording of three hours with 27 000 words
pub fn long() -> Project {
    let mut p = film("");
    p.media[0].dur = 11_000.0;
    let word =
        |i: i64| Said { text: if i % 5 == 4 { "um".into() } else { format!("word{i}") }, start: i * 400, end: i * 400 + 300, sure: 90 };
    p.media[0].talks = vec![Talk { words: Arc::new((0..27_000).map(word).collect()), ..Default::default() }];
    p.tracks[0].clips[0].len = 11_000 * 30;
    p
}

#[test]
fn three_hours_with_thousands_of_cuts() {
    let mut p = long();
    let start = std::time::Instant::now();
    let t = p.transcript();
    let read = start.elapsed();
    assert_eq!(t.words.len(), 27_000);
    let finds = t.finds(&p);
    let out: BTreeSet<usize> = finds.iter().filter(|f| f.why == Why::Filler).flat_map(|f| f.words.clone()).collect();
    assert_eq!(out.len(), 5400);
    let cuts = t.without(&p, &|i| out.contains(&i), true, &quiet);
    p.cut_out(&cuts);
    println!("read in {read:?}, all of it {:?}", start.elapsed());
    assert!(start.elapsed().as_secs() < 10);
    let again = std::time::Instant::now();
    let t = p.transcript();
    println!("read again in {:?}", again.elapsed());
    assert_eq!((t.words.iter().filter(|w| w.gone.is_none()).count(), t.words.len()), (21_600, 27_000));
    let start = std::time::Instant::now();
    p.bring_back(&t, &|_| true);
    println!("all of it back in {:?}", start.elapsed());
    assert!(start.elapsed().as_secs() < 5);
    assert_eq!((p.tracks[0].clips.len(), p.end()), (1, 330_000));
}

#[test]
fn a_word_said_hundreds_of_times() {
    for word in ["you ", "young "] {
        let p = film(&word.repeat(140));
        let mut p = p.clone();
        let words = (0..800).map(|i| Said { text: word.trim().into(), start: i * 60, end: i * 60 + 50, sure: 90 }).collect();
        p.media[0].talks = vec![Talk { words: Arc::new(words), ..Default::default() }];
        let start = std::time::Instant::now();
        p.transcript().finds(&p);
        println!("{word}: {:?}", start.elapsed());
        assert!(start.elapsed().as_millis() < 1500);
    }
}

#[test]
fn a_word_over_a_cut_goes_as_a_whole() {
    let mut p = film("one two three four");
    p.split(1, 47); // in the middle of "two"
    cut(&mut p, "two");
    assert_eq!((heard(&p), spans(&p, 0).len()), ("one three four".into(), 2));
    assert_eq!(p.end(), 1788);
}
