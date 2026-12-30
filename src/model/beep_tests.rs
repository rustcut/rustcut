use super::*;
use std::collections::BTreeSet;
use std::sync::Arc;

/// words of 300 ms with 100 ms between them from second one on, in a film of a minute at 30 frames a second
fn film(text: &str) -> Project {
    let word = |(i, w): (usize, &str)| {
        let at = 1000 + i as i64 * 400;
        Said { text: w.into(), start: at, end: at + 300, sure: 90 }
    };
    let words = Arc::new(text.split(' ').enumerate().map(word).collect());
    let mut p = Project::default();
    let talks = vec![Talk { words, ..Default::default() }];
    let sounds = vec![Sound { name: String::new(), channels: 2 }];
    p.media.push(Media { id: 100, dur: 60.0, video: true, audio: true, w: 64, h: 36, fps: 30.0, talks, sounds, ..Default::default() });
    p.next_id = 200;
    p.tracks[0].clips.push(Clip::new(1, Kind::Media(100), 0, 1800));
    p
}
fn hide(p: &mut Project, words: &str, on: bool) {
    let t = p.transcript();
    let is = |w: &&Told| words.split(' ').any(|x| x == p.word(w.word).unwrap().text);
    let some: Vec<WordId> = t.words.iter().filter(is).map(|w| w.word).collect();
    assert!(!some.is_empty());
    p.hide(&some, on);
    p.check().unwrap();
}
fn hidden(p: &Project) -> String {
    let t = p.transcript();
    let words = t.words.iter().filter(|w| p.is_hidden(w.word)).map(|w| p.word(w.word).unwrap().text.clone());
    words.collect::<Vec<_>>().join(" ")
}
/// captions from the transcript, as the window makes them
fn captions(p: &mut Project) {
    let t = p.transcript();
    let ms = |f: f64| (f * 1000.0 / p.fps.f64()).round() as i64;
    let word = |w: &Told| Said { start: ms(w.from), end: ms(w.to), ..p.word(w.word).unwrap().clone() };
    let words: Vec<Said> = t.words.iter().filter(|w| w.gone.is_none()).map(word).collect();
    p.add_captions("Captions", captions_of(&words, Amount::Lines, 1.8), 0, &Clip::new(0, Kind::Text(TextStyle::default()), 0, 1));
}
fn shown(p: &Project) -> String {
    let clips = p.tracks.iter().filter(|t| t.captions).flat_map(|t| &t.clips);
    clips.map(|c| c.words().unwrap().replace('\n', " ")).collect::<Vec<_>>().join(" ")
}
fn found(text: &str) -> String {
    let p = film(text);
    let t = p.transcript();
    t.swears(&p).into_iter().map(|i| p.word(t.words[i].word).unwrap().text.clone()).collect::<Vec<_>>().join(" ")
}

#[test]
fn swear_words_are_found() {
    let english = "Fuck, fucking motherfucker clusterfucks shit! Shitty bullshit bitches asshole ass dickheads cunt f*cking f*** S**t WTF";
    let russian = "Блять, бля сука, сукой хуй хуйня нахуй похуй охуенно хуёвый дохуя захуярить пиздец спиздили распиздяй ёбаный ебать \
                   заебал заебись отъебись наебали выебываться долбоёб уёбок съебался разъебали переебать невъебенный еблан ублядок \
                   мудак мудила залупа манда гандон пидорас шлюха жопа говно дерьмо насрать обосрался дрочить хер херня охереть трахал";
    for list in [english, russian] {
        let list = list.split_whitespace().collect::<Vec<_>>().join(" ");
        let got = found(&list);
        let missed: Vec<_> = list.split(' ').filter(|w| !got.split(' ').any(|g| g == *w)).collect();
        assert!(missed.is_empty(), "{missed:?}");
    }
}

#[test]
fn harmless_words_that_look_like_them_are_not() {
    let english = "class classic assassin assume pass Scunthorpe cocktail peacock cockpit Dickens shiitake mishit Yamashita therapist \
                   analysis title Titanic document circumstance Hancock pricked arsenal grape Pissarro niggardly sluice bass ship sheet duck \
                   count country button 2*3 Harshit";
    let russian = "застрахуй страхует страхуя психует плохую сухую глухую тихую лихую ветхую художник похудеть худо Сухуми выхухоль \
                   употреблять потреблять оскорблять углублять рублят сабля бляшка бляха блин дубль хлебал хлебать колебания колебался дебаты \
                   погребальный требует небо тебе себе себя мебель лебедь ребёнок ребята учёба вебинар веб гребля серебро щебень \
                   служебный сук сукно суккулент команда командир мандарин мандат мудрый мудрец педикюр Херсон херувим трахея \
                   посрамить сравнить страна проспать дрожать Гондурас гондола факт факел факультет шлюз жопорожец говор";
    for list in [english, &russian.replace("жопорожец ", "")] {
        assert_eq!(found(&list.split_whitespace().collect::<Vec<_>>().join(" ")), "");
    }
    assert_eq!(found("das ist ein dick und nicht ein fuck mit der ass"), "fuck", "in German only what is no word there");
}

#[test]
fn what_is_hidden_is_hidden_in_every_clip() {
    let mut p = film("what the fuck is this");
    p.split(1, 100);
    p.move_clips(&[p.tracks[0].clips[1].id].into(), 40, TrackKind::Video, 0);
    hide(&mut p, "fuck", true);
    assert_eq!(hidden(&p), "fuck");
    assert_eq!(p.media[0].hidden(0, Channel::Both), [(1800, 2100)]);
    // one side of it plays that too, another sound of the file does not
    assert_eq!((p.media[0].hidden(0, Channel::Left).len(), p.media[0].hidden(1, Channel::Both).len()), (1, 0));
    p.media[0].talks[0].side = Channel::Left;
    assert_eq!((p.media[0].hidden(0, Channel::Right).len(), p.media[0].hidden(0, Channel::Both).len()), (0, 1));
    p.media[0].talks[0].side = Channel::Both;
    hide(&mut p, "the", true);
    assert_eq!(p.media[0].hidden(0, Channel::Both), [(1400, 1700), (1800, 2100)]);
    hide(&mut p, "fuck", false);
    assert_eq!(hidden(&p), "the");
    hide(&mut p, "the", false);
    assert_eq!(p.media, film("what the fuck is this").media, "nothing is left of it");
}

#[test]
fn another_microphone_hears_it_too() {
    let mut p = film("what the fuck is this");
    let mut other = Media { id: 101, video: false, ..p.media[0].clone() };
    Arc::make_mut(&mut other.talks[0].words).iter_mut().for_each(|w| (w.start, w.end) = (w.start + 120, w.end + 90));
    p.media.push(other);
    p.tracks[1].clips.push(Clip::new(2, Kind::Media(101), 0, 1800));
    let t = p.transcript();
    let one = t.words.iter().find(|w| w.word.media == 100 && p.word(w.word).unwrap().text == "fuck").unwrap().word;
    p.hide(&[one], true);
    assert_eq!(hidden(&p), "fuck fuck");
    p.hide(&[one], false);
    assert_eq!(hidden(&p), "");
}

#[test]
fn captions_show_stars_and_get_their_words_back() {
    let text = "Well, what the Fuck, is this shit. I say fuck you all the time.";
    let mut p = film(text);
    captions(&mut p);
    let before = p.clone();
    assert_eq!(shown(&p), text);
    hide(&mut p, "Fuck, shit.", true);
    assert_eq!(shown(&p), "Well, what the F***, is this s***. I say fuck you all the time.");
    assert!(p.captions("Captions")[0].text.contains("F***, is"), "files say what one sees");
    hide(&mut p, "Fuck, shit.", false);
    assert_eq!(p.tracks, before.tracks);

    // those that are made later
    let mut p = film(text);
    hide(&mut p, "fuck", true);
    captions(&mut p);
    assert_eq!(shown(&p), text.replace("fuck", "f***"));
    hide(&mut p, "fuck", false);
    assert_eq!(shown(&p), text);

    // a word that was corrected comes back as it was corrected, also when it is as long as another
    let id = p.tracks.iter().find(|t| t.captions).unwrap().clips[0].id;
    p.clip_mut(id).unwrap().write("Well, what the Frigging is this shit.".into());
    hide(&mut p, "Fuck,", true);
    assert!(shown(&p).starts_with("Well, what the F******* is this shit."), "{}", shown(&p));
    hide(&mut p, "Fuck,", false);
    assert!(shown(&p).starts_with("Well, what the Frigging is this shit."), "{}", shown(&p));

    // captions that somebody typed: only the same word, and in another language none
    for (typed, stars) in [("so what the FUCK is it", "so what the F*** is it"), ("was zum Teufel ist das", "was zum Teufel ist das")] {
        let mut p = film("what the fuck is this");
        let cue = Cue { start: 900, end: 3200, text: typed.into(), said: vec![] };
        p.add_captions("Captions", vec![cue], 0, &Clip::new(0, Kind::Text(TextStyle::default()), 0, 1));
        hide(&mut p, "fuck", true);
        assert_eq!(shown(&p), stars);
        hide(&mut p, "fuck", false);
        assert_eq!(shown(&p).to_lowercase(), typed.to_lowercase());
    }
}

#[test]
fn words_that_come_back_are_still_hidden() {
    let mut p = film("what the fuck is this shit then");
    captions(&mut p);
    let t = p.transcript();
    let cuts = t.without(&p, &|i| i == 2 || i == 3, true, &|_, _| None);
    p.cut_out(&cuts);
    p.media[0].talks[0].hidden.push((1800, 2100));
    p.bring_back(&p.transcript(), &|_| true);
    assert_eq!(shown(&p), "what the f*** is this shit then");
    assert_eq!(hidden(&p), "fuck");
}

#[test]
fn listening_again_does_not_bring_it_back() {
    let mut p = film("what the fuck is this");
    hide(&mut p, "fuck", true);
    let said = |text: &str, start, end| Said { text: text.into(), start, end, sure: 90 };
    let new = |words| {
        let mut t = Talk { words: Arc::new(words), ..Default::default() };
        t.hide_like(&p.media[0].talks[0]);
        (0..t.words.len()).filter(|n| t.hides(*n)).map(|n| t.words[n].text.clone()).collect::<Vec<_>>()
    };
    assert_eq!(new(vec![said("the", 1400, 1750), said("fucking", 1750, 2150), said("is", 2200, 2500)]), ["fucking"]);
    assert_eq!(new(vec![said("the", 1400, 1700), said("is", 2200, 2500)]), ["fuck"], "or its beep could not be taken back");
}

#[test]
fn files_with_hidden_words_are_version_14() {
    let mut p = film("oh shit");
    let d = crate::media::tests::dir("beeps");
    let f = d.join("a.rustcut");
    let file = |p: &Project| {
        p.save(&f).unwrap();
        std::fs::read_to_string(&f).unwrap()
    };
    assert!(file(&p).contains(&format!(r#""version":{HEARD}"#)) && !file(&p).contains("hidden"));
    hide(&mut p, "shit", true);
    let text = file(&p);
    assert!(text.contains(r#""version":14"#) && text.contains(r#""hidden":[[1400,1700]]"#), "{text}");
    assert_eq!(Project::load(&f).unwrap().media, p.media);
    std::fs::remove_dir_all(d).unwrap();

    p.media[0].talks[0].hidden = vec![(5, 5), (i64::MAX, 3), (900, 1000), (-4, 9), (0, i64::MAX), (10, 20)];
    p.check().unwrap();
    assert_eq!(p.media[0].talks[0].hidden, [(10, 20), (900, 1000)]);
}

#[test]
fn a_compound_clip_sounds_different_then() {
    let mut p = film("oh shit");
    let (id, _) = p.make_compound(&BTreeSet::from([1])).unwrap();
    p.settle_lines();
    let path = |p: &Project| p.media_of(p.clip(id).unwrap()).unwrap().path.clone();
    let before = path(&p);
    hide(&mut p, "shit", true);
    assert_ne!(path(&p), before);
    hide(&mut p, "shit", false);
    assert_eq!(path(&p), before);
    // and what listens to it hears the word
    hide(&mut p, "shit", true);
    p.hide_nothing();
    assert_eq!(path(&p), before);
}

#[test]
fn a_template_and_another_project_keep_it_hidden() {
    let mut p = film("oh shit");
    hide(&mut p, "shit", true);
    let mut q = film("oh shit");
    q.bring(&p, &p.tracks[0].clips[0], &mut Default::default()).unwrap();
    assert_eq!((q.media.len(), hidden(&q)), (1, "shit".into()));
    let (t, _) = p.as_template(&[].into());
    assert_eq!((t.media[0].talks[0].words.len(), t.media[0].hidden(0, Channel::Both).len()), (0, 1));
}
