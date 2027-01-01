//! Random edits with random numbers, and what has to be true after each of them. The tests with random_ in their names are short,
//! for a longer run: FUZZ_SECS=60 cargo test random_ -- --nocapture. A failure prints its seed, FUZZ_SEED repeats it.
use super::*;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// Seeds that have found something once. Every random test begins with them.
const FOUND: [u64; 8] =
    [1798831787389, 1798823566507, 1798798420247, 1798656985681, 1798767243728, 1798767271457, 1798769324466, 1798770154439];

/// The seeds of a random test: those, then the first `few`, or as many as fit into FUZZ_SECS, from FUZZ_SEED on. FUZZ_SEED alone is only that one.
/// In a long run a seed that takes minutes ends the program and is named, or nobody would know which one hangs.
pub struct Seeds {
    now: u64,
    shown: Arc<AtomicU64>,
    left: u64,
    found: std::slice::Iter<'static, u64>,
    end: Option<Instant>,
}
impl Seeds {
    pub fn new(few: u64) -> Seeds {
        let number = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok());
        let (first, secs) = (number("FUZZ_SEED"), number("FUZZ_SECS"));
        let left = if secs.is_some() { u64::MAX } else { first.map_or(few, |_| 1) };
        let shown = Arc::new(AtomicU64::new(0));
        if secs.is_some() {
            let shown = Arc::downgrade(&shown);
            std::thread::spawn(move || {
                let (mut last, mut since) = (0, Instant::now());
                while let Some(now) = shown.upgrade().map(|s| s.load(Relaxed)) {
                    if now != last {
                        (last, since) = (now, Instant::now());
                    } else if since.elapsed() > Duration::from_secs(180) {
                        eprintln!("FUZZ_SEED={now} hangs");
                        std::process::abort();
                    }
                    std::thread::sleep(Duration::from_secs(1));
                }
            });
        }
        Seeds {
            now: first.unwrap_or(1) - 1,
            shown,
            left,
            found: if first.is_some() { [].iter() } else { FOUND.iter() },
            end: secs.map(|s| Instant::now() + Duration::from_secs(s)),
        }
    }
}
impl Iterator for Seeds {
    type Item = u64;
    fn next(&mut self) -> Option<u64> {
        if self.left == 0 || self.end.is_some_and(|e| Instant::now() > e) {
            return None;
        }
        if let Some(known) = self.found.next() {
            self.shown.store(*known, Relaxed);
            return Some(*known);
        }
        (self.now, self.left) = (self.now + 1, self.left - 1);
        self.shown.store(self.now, Relaxed);
        Some(self.now)
    }
}
impl Drop for Seeds {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("FUZZ_SEED={} does it again", self.shown.load(Relaxed));
        }
    }
}

pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Dice {
        Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    /// 0 to `n`, which is not included
    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n.max(1)
    }
    pub fn yes(&mut self) -> bool {
        self.below(2) == 0
    }
    pub fn pick<T: Clone>(&mut self, all: &[T]) -> Option<T> {
        all.get(self.below(all.len())).cloned()
    }
    /// mostly close to the project, now and then far out
    pub fn frame(&mut self, end: i64) -> i64 {
        match self.below(12) {
            0 => -(self.below(100_000) as i64),
            1 => self.below(1_000_000) as i64,
            2 => 0,
            _ => self.below(end as usize + 60) as i64,
        }
    }
    fn small(&mut self) -> i64 {
        self.below(200) as i64 - 100
    }
}

pub fn start() -> Project {
    let mut p = Project::default();
    let tracks = |n: usize| (0..n).map(|i| Sound { name: format!("{i}"), channels: 2 }).collect::<Vec<_>>();
    for (dur, video, still, sounds) in
        [(10.0, true, false, 1), (0.21, true, false, 0), (3.337, true, false, 3), (0.0, true, true, 0), (61.7, false, false, 1)]
    {
        let id = p.id();
        let name = format!("{dur}");
        p.media.push(Media {
            id,
            name,
            dur,
            w: 64,
            h: 36,
            fps: 30.0,
            video,
            still,
            audio: sounds > 0,
            sounds: tracks(sounds),
            ..Default::default()
        });
    }
    let id = p.id();
    let at = [[-0.1, -0.1], [0.1, -0.1], [0.1, 0.1], [-0.1, 0.1]];
    let trail = std::sync::Arc::new(Trail { fps: p.fps, first: 2, spots: vec![Sight { at, sure: 1.0 }; 100] });
    let word = |i: i64| Said { text: format!("word{i}"), start: 200 + i * 450, end: 500 + i * 450, sure: 90 };
    p.media[0].talks.push(Talk { words: std::sync::Arc::new((0..20).map(word).collect()), ..Default::default() });
    let mouse = (0..20).map(|i| [i as f32 * 0.5, (i % 7) as f32 / 5.0 - 0.1, (i % 3) as f32 / 2.0]).collect();
    let clicks = (0..6).map(|i| Tap { at: 0.3 + i as f32 * 1.7, len: 0.2, spot: [i as f32 / 5.0, 0.5] }).collect();
    let keys = (0..6).map(|i| Press { at: i as f32 * 1.5, len: 0.1, key: ["Ctrl+S", "a"][i % 2].into(), typed: i % 2 == 1 }).collect();
    p.media[0].hands = Some(Arc::new(Hands { mouse, clicks, keys }));
    p.media[0].traces.push(Trace { id, name: "Thing".into(), flat: false, smooth: 0.2, hand: [2].into(), trail });
    p
}

/// one random edit, its name is for the message when it goes wrong
pub fn step(p: &mut Project, d: &mut Dice) -> String {
    let clips: Vec<Id> = p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
    let media: Vec<Id> = p.media.iter().map(|m| m.id).collect();
    let end = p.duration();
    let (at, m) = (d.frame(end), d.pick(&media).unwrap());
    let id = d.pick(&clips).unwrap_or(0);
    let some: BTreeSet<Id> = (0..d.below(4)).filter_map(|_| d.pick(&clips)).chain([id]).collect();
    let kind = if d.yes() { TrackKind::Video } else { TrackKind::Audio };
    let ripple = d.yes();
    let near = p.clip(id).map_or(0, |c| if d.yes() { c.start } else { c.end() }) + d.small();
    let edge = if d.yes() { near } else { at };
    let what = d.below(78);
    let few = d.small();
    let other = d.pick(&clips).and_then(|id| p.clip(id)).map_or(0, |c| c.family());
    let speed = [0.01, 0.1, 0.37, 1.0, 1.5, 8.0, 100.0, 1000.0][d.below(8)];
    let free = p.of_kind(TrackKind::Video).into_iter().chain(p.of_kind(TrackKind::Audio)).find(|&t| !p.tracks[t].lock);
    match what {
        0 => p.trim_start(id, edge, ripple),
        1 => p.trim_end(id, edge, ripple),
        2 => p.roll(id, edge),
        3 => p.slip(id, few),
        4 => p.slide(id, few),
        5 | 6 => _ = p.split(id, near),
        7 => p.set_speed(id, speed),
        8 => p.stretch(id, d.yes(), edge, ripple),
        9 => p.detach_audio(id),
        10 => p.separate_sounds(id),
        11 => p.separate_sides(id),
        12 => _ = p.freeze(id, near, 1 + d.below(90) as i64),
        13 => p.delete(&some, ripple),
        14..=16 => p.move_clips(&p.with_groups(&some), if d.yes() { few } else { at - near }, kind, d.below(5) as i32 - 2),
        17 | 18 => {
            if let Some((kind, c)) = p.clip_from(m, at.max(0)) {
                match (d.below(4), free.filter(|&t| p.tracks[t].kind == kind)) {
                    (0, Some(t)) => p.insert(t, c),
                    (1, Some(t)) => p.overwrite(t, c),
                    (2, _) => {
                        _ = p.drop_in(kind, c, d.below(4), at.max(0), [Landing::Fit, Landing::Insert, Landing::Overwrite][d.below(3)])
                    }
                    _ => p.place(kind, c),
                }
            }
        }
        19 => {
            let id = p.id();
            let len = 1 + d.below(200) as i64;
            if d.yes() {
                p.place_above(Clip::new(id, Kind::Text(TextStyle::default()), at.max(0), len));
            } else {
                p.place_on_top(Clip::new(id, Kind::Adjust, at.max(0), len));
            }
            let c = MATERIAL_PRESETS[d.below(MATERIAL_PRESETS.len())].clip(p.fps, end - at);
            let c = Clip { id: p.id(), start: at.max(0), ..c };
            if d.yes() {
                p.place_on_top(c)
            } else {
                _ = p.place_ground(c)
            }
            let c = SHAPE_PRESETS[d.below(SHAPE_PRESETS.len())].clip(p.fps);
            let c = Clip { id: p.id(), start: at.max(0), ..c };
            p.place_above(c);
        }
        20..=22 => {
            let secs = |d: &mut Dice| d.yes().then(|| d.below(1200) as f64 / 100.0);
            let marks = (secs(d), secs(d));
            let take = [Take::Both, Take::Picture, Take::Sound][d.below(3)];
            let how = [Put::Insert, Put::Overwrite, Put::End][d.below(3)];
            p.put(m, marks, take, how, at.max(0));
        }
        23 => p.set_fps(Fps::usual()[d.below(11)]),
        24 => _ = p.replace(&some, m, d.yes()),
        25 => p.range = Some((at.max(0), at.max(0) + 1 + d.below(500) as i64)),
        26 => p.magnetic = !p.magnetic,
        27 => p.linked = !p.linked,
        28 if d.yes() => {
            let t = d.below(p.tracks.len());
            p.tracks[t].lock = !p.tracks[t].lock && d.yes();
        }
        28 if other != 0 && p.can_follow(id, other) => {
            let thing = p.media.iter().flat_map(|m| &m.traces).map(|t| t.id).next().filter(|_| d.yes());
            let f = Follow { size: d.yes(), turn: d.yes(), trace: thing, ..Follow::all(other) };
            p.clip_mut(id).unwrap().follow = Some(f);
        }
        29 => {
            let g = d.yes().then(|| p.id());
            some.iter().for_each(|id| p.clip_mut(*id).into_iter().for_each(|c| c.group = g));
        }
        30 => {
            let m = Marker { t: at.max(0), len: d.below(50) as i64, ..Default::default() };
            if let Some(c) = p.clip_mut(id) { c.marks.push(m) } else { p.markers.push(m) }
        }
        31 => _ = p.cut_at_beats(&some, 1 + d.below(8)),
        32 => _ = p.place_on_beats(&some, 1 + d.below(8)),
        62 => {
            let at: Vec<f64> = (0..d.below(60)).map(|i| i as f64 * 0.37).collect();
            _ = p.put_found(id, "Kick", [9; 3], &at);
            _ = if d.yes() { p.cut_at_marks(&some, None) } else { p.place_on_marks(&some, Some("Kick")) };
        }
        63 => {
            let mut all: Vec<Id> = p.openings().iter().map(|c| c.id).collect();
            if all.len() < 3 {
                p.clip_mut(id).into_iter().for_each(|c| c.opening = Some(Opening { stand: media[3], pace: 1.0, again: false }));
                all.push(id);
            }
            let (a, b) = (d.pick(&all).unwrap(), d.pick(&all).unwrap());
            _ = if d.yes() { p.fill(a, m) } else { p.swap_openings(a, b) };
        }
        // pieces are found in the file, so they are always inside it
        33 if p.clip(id).and_then(|c| p.media_of(c)).is_some_and(|m| !m.video && m.dur > 3.0) => {
            _ = p.refit(id, &[[0.0, 0.2], [1.0, 3.0]], d.yes().then_some(2.0))
        }
        34 | 35 => {
            let sounds: Vec<Id> = p.media.iter().filter(|m| m.audio && !m.video).map(|m| m.id).collect();
            let t = p.of_kind(TrackKind::Audio);
            let from = d.below(300) as f64 / 100.0;
            _ = p.add_take(d.pick(&t), sounds[0], from, (at.max(0), 1 + d.below(300) as i64), d.yes());
        }
        38 => {
            let ready = Ramp::ready();
            let part = p.clip(id).map_or((0.0, 1.0), |c| c.part(p.fps));
            p.set_ramp(id, d.yes().then(|| Ramp::new(&ready[d.below(ready.len())].1, part, d.yes())));
        }
        39 => p.start_ramp(id),
        40 => p.remap(id),
        41 => some.iter().for_each(|id| p.clip_mut(*id).into_iter().for_each(|c| c.off = !c.off)),
        42 => _ = p.take_out((at.max(0), at.max(0) + 1 + d.below(300) as i64), d.yes()),
        43 => _ = p.close_gaps(d.below(p.tracks.len())),
        44 => _ = p.close_all_gaps(),
        57 => p.end_sound(p.ends().0.max(1)),
        66 | 67 => {
            let told = p.transcript();
            let some: Vec<bool> = told.words.iter().map(|_| d.below(4) == 0).collect();
            let level = |_: &Clip, k: f64| Some((k * 0.7).sin() as f32 * 30.0);
            if what == 66 {
                let cuts = told.without(p, &|i| some[i], d.yes(), &level);
                p.cut_out(&cuts);
            } else {
                p.bring_back(&told, &|i| some[i]);
            }
        }
        68 => {
            let words: Vec<WordId> = p.transcript().words.iter().filter(|_| d.below(4) == 0).map(|w| w.word).collect();
            p.hide(&words, d.yes());
        }
        69 => {
            let told = p.transcript();
            if !told.words.is_empty() {
                let (from, to) = (d.below(told.words.len()), d.below(told.words.len()));
                let chosen = from..from + 1 + d.below(5);
                if let Ok(Some(parts)) = told.to_move(p, &|i| chosen.contains(&i), (to, d.yes()), &|_, _| None) {
                    _ = p.change_places(parts);
                }
            }
        }
        58 | 59 => {
            let like = Clip::new(0, Kind::Text(TextStyle::default()), 0, 1);
            let cue = |d: &mut Dice| {
                let start = d.below(20_000) as i64;
                Cue { start, end: start + d.below(3000) as i64, text: "some words to read".into(), said: vec![] }
            };
            let cues = (0..d.below(12)).map(|_| cue(d)).collect();
            if d.yes() {
                p.add_captions("Captions", cues, at.max(0), &like);
            } else {
                p.add_caption("Captions", at.max(0), &like);
            }
        }
        60 => {
            let words: Vec<Id> = p.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.words().is_some()).map(|c| c.id).collect();
            let how = if d.yes() { SplitAt::Letter(d.below(4)) } else { SplitAt::Frame(edge) };
            let one = d.pick(&words).unwrap_or(id);
            _ = p.split_caption(one, if p.clip(one).is_some_and(|c| c.len > 1) { how } else { SplitAt::Frame(0) });
            _ = p.join_captions(&(0..2).filter_map(|_| d.pick(&words)).collect());
            if let Some(Clip { kind: Kind::Text(s), .. }) = d.pick(&words).and_then(|w| p.clip_mut(w)) {
                let (from, to) = (d.below(s.text.len() + 1), d.below(s.text.len() + 1));
                s.change_part(&(from..to), |o| (o.size, o.italic) = (Some(1.5), Some(from % 2 == 0)));
                s.write(["words to read", "some more words", "жук some 👋🏽", ""][d.below(4)].into());
            }
            if let Some(look) = d.pick(&words).and_then(|w| p.look_of(w)) {
                if let Some(Clip { kind: Kind::Text(s), .. }) = p.clip_mut(one) {
                    s.flow = [Flow::Across, Flow::Down, Flow::Turned][d.below(3)];
                    s.behind = d.pick(&[Behind::BOX, Behind::LINES, Behind::BUBBLE]).unwrap();
                    s.bend = d.below(201) as f32 / 100.0 - 1.0;
                }
                p.put_look(&words.iter().copied().filter(|_| d.yes()).collect(), &look, d.yes());
            }
        }
        61 => _ = p.shift_captions(&some, few),
        64 => {
            let files: Vec<Id> = p.media.iter().filter(|m| !m.is_line() && !m.still).map(|m| m.id).collect();
            let mut shots = vec![];
            let some_files: Vec<Id> = (0..1 + d.below(4)).filter_map(|_| d.pick(&files)).collect();
            for m in some_files {
                let Some((_, clip)) = p.clip_from(m, 0) else { continue };
                shots.push(Shot { clip, at: d.below(90) as f64 * 0.37, drift: d.below(400) as f64 - 200.0, good: d.below(3) as f32 });
            }
            let made = p.make_multicam(&shots);
            if let Some(id) = made.and_then(|m| p.multicam_instead(m, &some)) {
                p.fill_with_cameras(id);
            }
        }
        65 => {
            let films: Vec<Id> = p.tracks.iter().flat_map(|t| &t.clips).filter(|c| p.camera_of(c).is_some()).map(|c| c.id).collect();
            if let Some((id, m)) = d.pick(&films).and_then(|id| Some((id, p.clip(id)?.media()?))) {
                let cams = p.cameras(p.media(m).unwrap());
                let on = d.pick(&cams).unwrap().track;
                match d.below(4) {
                    0 => p.hear_camera(m, on),
                    1 => _ = p.show_cameras(&films.into_iter().collect(), &[(0.0, d.below(3)), (few.abs() as f64 / 9.0, d.below(3))]),
                    how => _ = p.choose_camera(id, on, d.yes().then_some(at), how == 2),
                }
            }
        }
        45 => {
            let sound = p.media.iter().find(|m| m.audio && !m.video && m.dur > 3.0).map(|m| m.id);
            let from = at.max(0);
            let mut all = p.holes(&some.iter().copied().collect(), from);
            all.extend(p.hole(d.below(p.tracks.len()), (from, from + 1 + d.below(40) as i64)));
            if let (Some(h), Some(m)) = (d.pick(&all.into_iter().filter(|h| h.to - h.from < 60).collect::<Vec<_>>()), sound) {
                p.fill_hole(&h, m);
            }
        }
        50 => _ = p.make_compound(&p.with_groups(&some)),
        51 => _ = p.take_apart(&some),
        52 | 53 => _ = p.open_line(if d.yes() { m } else { p.main_line() }),
        54 => _ = p.make_independent(&some),
        55 => match d.below(3) {
            0 => _ = p.new_line(),
            1 if p.media(m).is_some_and(|m| m.is_line()) => p.remove_media(m),
            _ => _ = p.copy_line(m),
        },
        56 => {
            let ids = p.for_space(&some, at.max(0));
            _ = p.put_in_space(&SPACE_PRESETS[d.below(SPACE_PRESETS.len())], &ids, at.max(0), 0.3);
            if d.yes() {
                let on = d.yes();
                p.go_around(on, if on { (3840, 1920) } else { (1920, 1080) });
            }
            some.iter().filter(|_| d.yes()).for_each(|id| p.clip_mut(*id).into_iter().for_each(|c| c.look_around(true)));
            let look = &SOLID_PRESETS[d.below(SOLID_PRESETS.len())];
            ids.iter().filter(|_| d.yes()).for_each(|id| p.clip_mut(*id).into_iter().for_each(|c| look.put(c)));
        }
        70 => {
            let folders: Vec<Id> = p.folders.iter().map(|f| f.id).chain([0]).collect();
            let (f, into) = (d.pick(&folders).unwrap(), d.pick(&folders).unwrap());
            match d.below(4) {
                0 => _ = p.add_folder("Shots", f),
                1 => p.remove_folder(f),
                2 if p.folder_fits(f, into) => p.folders.iter_mut().filter(|x| x.id == f).for_each(|x| x.inside = into),
                _ => p.media.iter_mut().filter(|x| x.id == m).for_each(|m| (m.filed.folder, m.filed.stars) = (f, 3)),
            }
        }
        71 => p.aid(id, Aid::ALL[d.below(3)], d.below(3) > 0, 1.2 + d.below(18) as f32 / 10.0),
        72 => {
            let from = d.below(70) as f64 / 7.0;
            let part = |from: f64, long: f64| Highlight { from, to: from + long, peak: from + long / 2.0, why: vec![] };
            let all = [part(from, 1.0 + few.abs() as f64 / 20.0), part(from + 7.0, 2.0)];
            let of = if d.yes() { Looked::File(m) } else { Looked::Clip(id) };
            let halved = |p: &Project, c: &mut Clip| c.anim(Param::Scale).v = p.h as f32 / 2160.0;
            match d.below(3) {
                0 => _ = p.mark_highlights(of, &all.map(|h| (h, String::new())), [1, 2, 3]),
                1 => _ = p.highlights_in_a_row(of, &all, &halved),
                _ => _ = p.highlights_apart(of, &all, d.yes(), if d.yes() { (1080, 1920) } else { (p.w, p.h) }, &halved),
            }
        }
        36 => match d.below(4) {
            0 => _ = p.next_take(&some, if d.yes() { 1 } else { -1 }),
            1 => _ = p.put_takes(&some),
            2 => _ = p.spread_takes(&some),
            _ => _ = p.choose_take(id, d.below(4)),
        },
        37 => p.drop_take(id, d.below(4)),
        75 => super::rough_tests::rough_edit(p, m, d),
        76 => {
            let moment = d.pick(&p.moments(id)).map_or(at.max(0), |m| m.at);
            _ = p.add_fitting(m, d.below(300) as f64 / 100.0, moment, few as f32 / 10.0, id);
        }
        74 => _ = p.move_cuts_to_beats(&some, 1 + d.below(8)),
        73 => match d.below(3) {
            0 => _ = p.take_edit_off(&some),
            1 => p.change_edit(&some, |w| (w.strength, w.every) = (2.0 - w.strength * 0.7, w.every * 2)),
            _ => {
                let e = d.pick(&Edit::ALL.iter().collect::<Vec<_>>()).unwrap();
                p.put_edit(&some, e, d.below(21) as f32 / 10.0, 1 + d.below(8) as u8);
            }
        },
        77 => {
            let guide = if d.yes() { Guide::Track { track: d.below(9) as Id, seen: d.yes() } } else { Guide::File(m) };
            let key = if d.yes() { DISPLACE } else { MOSH };
            if let Some(c) = p.clip_mut(id) {
                c.add_effect(EffectKind::find(key).unwrap());
                c.effects.iter_mut().last().unwrap().guide = Some(guide).filter(|_| d.yes());
            }
        }
        _ => {
            if let Some(c) = p.clip_mut(id) {
                match d.below(11) {
                    0 => c.turn_around(),
                    1 => c.flip(d.yes()),
                    2 => {
                        let kind = TransKind::all().nth(d.below(TransKind::all().count())).unwrap();
                        let t = Trans::new(kind.look.key, 1 + d.below(60) as i64);
                        c.trans = Some(Trans { sits: Sits::ALL[d.below(3)].0, ..t });
                    }
                    6 => _ = c.add_mask(0, Form::ALL[d.below(6)].0, [1.6, 1.0]),
                    7 => {
                        // draw on a mask, or give it keys
                        let at = (0, 1 + d.below(3) as Id);
                        let (t, v) = (d.below(300) as i64, d.below(100) as f32 / 100.0 - 0.5);
                        let n = c.mask(at).map_or(0, |m| m.path.len());
                        if let Some(m) = c.mask_mut(at) {
                            match (m.shape == Form::Path, d.yes()) {
                                (true, true) => m.path.push([v, -v, 0.0, v, 0.0, 0.0].map(|v| Anim { v, ..Default::default() })),
                                (true, false) if n > 2 && m.open => m.close([1.6, 1.0]),
                                (true, false) if n > 0 => m.split_at(d.below(n), 0.3),
                                _ => m.anims_mut().for_each(|a| a.key(t, v)),
                            }
                        }
                    }
                    10 => {
                        let by = [
                            Source::Beat { hear: Hear::Mix, every: 2, fall: 0.3 },
                            Source::Formula("value + time".into()),
                            Source::Marks { name: "Kick".into(), fall: 0.3 },
                            Source::Value(other, Address::Clip(Param::X)),
                        ];
                        c.set_drive(
                            Param::X.into(),
                            d.pick(&by).map(|by| Drive { what: Address::Clip(Param::X), by, factor: 1.0, offset: 0.0, replace: false }),
                        );
                    }
                    8 if d.yes() => c.orient = !c.orient,
                    9 => c.matte = d.yes().then(|| Matte { track: d.below(9) as Id, luma: d.yes(), invert: d.yes() }),
                    8 => c.timing = if d.yes() { c.ends() } else { Timing::Stretch },
                    3 => (c.fade_in, c.fade_out) = (d.below(99) as i64, d.below(99) as i64),
                    4 => {
                        let when = [When::In, When::Out, When::Loop][d.below(3)];
                        let all: &[MotionKind] = if when == When::Loop { &MotionKind::LOOP } else { &MotionKind::IN };
                        let listen = d.yes().then(|| Listen { level: d.yes(), ..Default::default() });
                        c.add_motion(
                            when,
                            Motion {
                                listen,
                                each: Each::ALL[d.below(3)].0,
                                from: d.below(99) as f64,
                                ..Motion::new(all[d.below(all.len())], Fps { num: 30, den: 1 })
                            },
                        );
                    }
                    _ => {
                        let all = [Param::X, Param::Scale, Param::Width, Param::Rotation, Param::CropL, Param::Opacity, Param::Volume];
                        let (k, v) = (d.pick(&all).unwrap(), d.below(400) as f32 / 100.0 - 1.0);
                        c.anim(k).key(d.below(300) as i64, v);
                    }
                }
            }
        }
    }
    format!("{what}: clip {id} of {some:?}, frame {at}, edge {edge}, by {few}, file {m}, speed {speed}, ripple {ripple}, {kind:?}")
}

/// what has to be true of every project
pub fn sound(p: &Project) -> Result<(), String> {
    one_sound(p)?;
    if p.open != 0 && !p.media(p.open).is_some_and(|m| m.is_line()) {
        return Err("the open timeline has no item".into());
    }
    for m in p.media.iter().filter(|m| m.is_line() && m.id != p.open) {
        one_sound(&p.inside(m).unwrap()).map_err(|e| format!("in {}: {e}", m.name))?;
    }
    let text = serde_json::to_string(p).unwrap();
    let mut back: Project = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if back != *p {
        return Err("comes back different from its file".into());
    }
    back.as_saved().map_err(|e| {
        let clips = p.all_tracks().flat_map(|t| &t.clips).map(|c| (c.id, c.start, c.len, c.src_in, c.speed, c.done, c.sound, c.media()));
        let media: Vec<_> = p.media.iter().map(|m| (m.id, &m.name, m.dur, m.w, m.h)).collect();
        format!("can not be opened again: it {e}\n{} is open, {media:?}\n{:?}", p.open, clips.collect::<Vec<_>>())
    })?;
    // the window has this done after every step, and then opening it changes nothing any more
    let clips = |p: &Project| p.all_tracks().flat_map(|t| t.clips.clone()).collect::<Vec<_>>();
    if let Some((a, b)) = clips(p).iter().zip(clips(&back)).find(|(a, b)| *a != b) {
        return Err(format!("opening it changes a clip:\n{a:?}\n{b:?}"));
    }
    let mut again = back.clone();
    again.as_saved()?;
    if again == back && clips(p).len() == clips(&back).len() { Ok(()) } else { Err("opening it twice is not the same".into()) }
}

/// the same for one timeline
fn one_sound(p: &Project) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    for (t, track) in p.tracks.iter().enumerate() {
        for (i, c) in track.clips.iter().enumerate() {
            let here = format!("track {t} clip {i} ({}): {}..{}", c.id, c.start, c.end());
            if !seen.insert(c.id) {
                return Err(format!("{here}: its id is used twice"));
            }
            if c.start < 0 || c.len < 1 {
                return Err(here);
            }
            if i > 0 && track.clips[i - 1].end() > c.start {
                return Err(format!("{here} is over the one before, which ends at {}", track.clips[i - 1].end()));
            }
            // a timeline can lose its picture or get shorter while clips show it
            let Some(m) = p.media_of(c).filter(|m| !m.is_line()) else { continue };
            if (track.kind == TrackKind::Video && !m.video) || (track.kind == TrackKind::Audio && !m.audio) {
                return Err(format!("{here}: a file of the wrong kind"));
            }
            // A cut can land between two frames of the source, and changing the frame rate rounds lengths.
            // The last picture stays for that moment.
            let last = p.fps.secs(c.len - 1);
            // A speed curve that keeps the length may run past the end.
            // Takes of one moment have different lengths, a short one is silent at the end.
            let keeps = c.ramp.as_ref().is_some_and(|r| r.keep);
            if !m.still
                && !c.freeze
                && !keeps
                && !c.remapped()
                && c.take().is_none_or(|n| c.takes[n].part.is_some())
                && c.len > 1
                && last > c.run_to(m.dur) + p.fps.secs(3) + 1e-6
            {
                return Err(format!(
                    "{here}: {last:.3} s long, its file has {:.3} s from {:.3} on at {}x",
                    c.run_to(m.dur),
                    c.src_in,
                    c.speed
                ));
            }
        }
    }
    let main = p.of_kind(TrackKind::Video).first().map(|&t| &p.tracks[t]).filter(|t| p.magnetic && !t.lock);
    if main.is_some_and(|t| t.clips.first().is_some_and(|c| c.start != 0) || t.clips.windows(2).any(|w| w[0].end() != w[1].start)) {
        return Err("a gap in the magnetic track".into());
    }
    Ok(())
}

#[test]
fn random_edits_leave_a_sound_project() {
    let (mut edits, mut projects) = (0, 0);
    for seed in Seeds::new(250) {
        projects += 1;
        let (mut d, mut p) = (Dice::new(seed), start());
        for n in 0..120 {
            let before = p.clone();
            let what = step(&mut p, &mut d);
            // what the editor does after every change
            if p.open == before.open || before.open == 0 || p.open == 0 {
                p.keep_a_main();
                p.pack_main();
                p.follow_main(&before);
            }
            p.settle_lines();
            if let Err(e) = sound(&p) {
                panic!("seed {seed}, edit {n}, {what}\n{e}");
            }
            edits += 1;
            // an hour that was cut at every beat is sound, but takes seconds to look through each time
            if p.duration() > 5_000_000 || p.all_tracks().any(|t| t.clips.len() > 2000) {
                break;
            }
        }
    }
    println!("{edits} edits, {projects} projects");
}
