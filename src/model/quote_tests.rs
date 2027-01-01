use super::*;
use std::ops::Range;
use std::sync::Arc;
use std::time::Instant;

/// words of 300 ms with 100 ms between them from second one on, "|" is a pause of two seconds more
fn talk(text: &str) -> Talk {
    let (mut at, mut words) = (1000, vec![]);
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
fn file(id: Id, text: &str) -> Media {
    Media { id, dur: 60.0, video: true, audio: true, fps: 30.0, talks: vec![talk(text)], ..Default::default() }
}
/// files 100, 101 and so on, the first is on the timeline: word n from frame 30 + 12 n
fn film(texts: &[&str]) -> Project {
    let mut p = Project { next_id: 200, ..Default::default() };
    p.media = texts.iter().enumerate().map(|(i, t)| file(100 + i as Id, t)).collect();
    p.tracks[0].clips.push(Clip::new(1, Kind::Media(100), 0, 1800));
    p
}
/// file and words of each that is found
fn hits(p: &Project, typed: &str) -> Vec<(Id, Range<usize>)> {
    AllSaid::new(p).find(typed).into_iter().map(|q| (q.media, q.words)).collect()
}
fn first(p: &Project, typed: &str) -> Quote {
    AllSaid::new(p).find(typed).remove(0)
}
fn places(p: &Project, typed: &str) -> Vec<(i64, Id)> {
    Places::new(p).of(&first(p, typed)).iter().map(|x| (x.at, x.clip)).collect()
}

#[test]
fn a_few_words_in_a_row_are_found_in_every_file() {
    let p = film(&["We went home. Then, we ate", "And then we — slept. Он ещё спал, Ёлка", "Don't go to the twenty-first floor"]);
    assert_eq!(hits(&p, "then we"), [(100, 3..5), (101, 1..3)]);
    assert_eq!(hits(&p, "HOME then"), [(100, 2..4)], "over a full stop");
    assert_eq!(hits(&p, "we slept"), [(101, 2..5)], "a dash alone is no word");
    assert_eq!(hits(&p, "еще спал елка"), [(101, 6..9)]);
    assert_eq!(hits(&p, "ЕЩЁ СП"), [(101, 6..8)]);
    assert_eq!((hits(&p, "dont go"), hits(&p, "don’t")), (vec![(102, 0..2)], vec![(102, 0..1)]));
    assert_eq!((hits(&p, "first floor"), hits(&p, "twenty-first")), (vec![(102, 4..6)], vec![(102, 4..5)]));
    for nothing in ["", " ", "?!", "ate and", "ome then", "we then", "w"] {
        assert_eq!(hits(&p, nothing), [], "{nothing}");
    }
    // the last word may be begun, but two letters have to be one
    assert_eq!((hits(&p, "th"), hits(&p, "we").len(), hits(&p, "the").len()), (vec![], 3, 3));
    assert_eq!(hits(&p, "the")[0], (102, 3..4), "the whole word comes first");
}

#[test]
fn a_sentence_is_shown_and_marked_around_the_words() {
    let p = film(&["One two. Three four five, six seven! Eight | nine ten"]);
    assert_eq!(p.quoted(&first(&p, "four five")), ["Three ", "four five,", " six seven! Eight nine ten"].map(String::from));
    assert_eq!(p.sentence_part(&first(&p, "four five")), (1.75, 3.75), "half of the 100 ms between two words");
    assert_eq!(p.sentence_part(&first(&p, "eight")), (3.75, 4.25), "and more air before a pause");
    assert_eq!(p.sentence_part(&first(&p, "one")), (0.85, 1.75));
    assert_eq!(p.sentence_part(&first(&p, "ten")).0, 6.05);
    // without any full stop
    let long = (0..200).map(|i| format!("w{i}")).collect::<Vec<_>>().join(" ");
    let p = film(&[&long]);
    let q = first(&p, "w100");
    assert_eq!(p.sentence_part(&q), (30.95, 51.75), "25 words on each side");
    let [before, hit, after] = p.quoted(&q);
    assert!(
        before.starts_with("… w") && before.chars().count() < 42 && hit == "w100" && after.starts_with(" w101"),
        "{before}|{hit}|{after}"
    );

    let mut p = film(&["what a damn mess"]);
    p.hide(&[WordId { media: 100, talk: 0, n: 2 }], true);
    assert_eq!(p.quoted(&first(&p, "damn")), ["what a ", "d***", " mess"].map(String::from));
    assert_eq!(places(&p, "a damn mess"), [(42, 1)], "a beep is on the timeline");
}

#[test]
fn it_is_known_where_that_is_on_the_timeline() {
    let mut p = film(&["one two three four five six", "seven"]);
    assert_eq!((places(&p, "three four"), places(&p, "seven")), (vec![(54, 1)], vec![]));
    p.trim_start(1, 50, true);
    assert_eq!((places(&p, "three four"), places(&p, "one two"), places(&p, "two three")), (vec![(4, 1)], vec![], vec![]));
    p.set_speed(1, 2.0);
    assert_eq!(places(&p, "four five"), [(8, 1)]);
    // again further on, and backwards after that: "four" ends first
    let mut again = Clip::new(2, Kind::Media(100), 2000, 300);
    p.tracks[0].clips.push(again.clone());
    (again.id, again.start, again.reverse) = (3, 3000, true);
    p.tracks[0].clips.push(again);
    assert_eq!(places(&p, "three four"), [(2, 1), (2054, 2), (3000 + 300 - 75, 3)]);
    p.tracks[0].mute = true;
    assert_eq!(places(&p, "three four").len(), 3);
}

#[test]
fn what_was_cut_out_is_not_on_the_timeline() {
    let mut p = film(&["one two three four five six"]);
    let t = p.transcript();
    p.cut_out(&t.without(&p, &|i| i == 2, true, &|_, _| None));
    assert_eq!((places(&p, "three"), places(&p, "two three"), places(&p, "two three four")), (vec![], vec![], vec![]));
    assert_eq!(places(&p, "one two"), [(30, 1)]);
    assert_eq!(places(&p, "four").len(), 1);
}

#[test]
fn it_is_found_through_compound_clips_and_on_other_timelines() {
    let mut p = film(&["one two three four five six"]);
    let id = p.make_compound(&[1].into()).unwrap().0;
    p.trim_start(id, 50, true);
    let main = p.open;
    assert_eq!(places(&p, "three four"), [(4, id)]);
    // cut from the compound clip, but still in it
    let inner = p.media_of(p.clip(id).unwrap()).unwrap().id;
    let there = |p: &Project, typed: &str| Places::new(p).of(&first(p, typed));
    assert_eq!(there(&p, "one two"), [Site { line: inner, at: 30, clip: 1 }]);
    let new = p.new_line();
    p.open_line(new);
    assert_eq!(there(&p, "three four"), [Site { line: main, at: 4, clip: id }], "the main one first");
}

#[test]
fn two_microphones_that_hear_the_same_are_one() {
    let mut p = film(&["one two three"]);
    p.media[0].talks.push(Talk { sound: 1, ..talk("one two three | two") });
    let find = |p: &Project| Places::new(p).once(AllSaid::new(p).find("two")).iter().map(|q| (q.talk, q.words.start)).collect::<Vec<_>>();
    assert_eq!(find(&p), [(0, 1), (1, 3)]);
    p.tracks[0].clips[0].sound = 1;
    assert_eq!(find(&p), [(1, 1), (1, 3)], "the one that is on the timeline");
}

#[test]
fn ten_hours_of_speech_are_quick() {
    let word = |i: usize| ["the", "house", "Ёлка", "and", "running,", "water.", "quite", "someone", "не", "often"][i * 7919 % 97 % 10];
    let text: Vec<String> = (0..10).map(|f| (0..10_000).map(|i| word(i + f * 13)).collect::<Vec<_>>().join(" ")).collect();
    let mut p = film(&text.iter().map(|t| t.as_str()).collect::<Vec<_>>());
    p.media.iter_mut().for_each(|m| m.dur = 5000.0);
    p.tracks[0].clips = (0..10).map(|i| Clip::new(i + 1, Kind::Media(100 + i), i as i64 * 150_000, 150_000)).collect();
    let time = |what: &str, f: &mut dyn FnMut() -> usize| {
        let start = Instant::now();
        let n = f();
        println!("{what}: {:?}, {n}", start.elapsed());
        start.elapsed().as_secs_f64()
    };
    let (mut s, mut at) = (AllSaid::default(), Places::default());
    let made = time("all words", &mut || (s = AllSaid::new(&p), 0).1);
    let placed = time("where they are", &mut || (at = Places::new(&p), 0).1);
    let mut worst: f64 = 0.0;
    for typed in ["th", "the", "the house", "someone often", "qwertyuiop", "елка"] {
        worst = worst.max(time(typed, &mut || at.once(s.find(typed)).len()));
    }
    assert!(at.of(&s.find("the")[0]).len() == 1);
    assert!(made < 3.0 && placed < 6.0 && worst < 0.5, "{made} {placed} {worst}");
}
