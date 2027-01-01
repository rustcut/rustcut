//! Which sounds suit a transition, an edit or an animation: when it is at its fastest or hits, what kind of sound that wants, and how
//! well one that was measured (audio/made.rs) fits. Names say more than numbers, so both count.
use crate::model::*;
use std::collections::BTreeSet;

/// a kind of sound that goes with something in the picture
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Wants {
    /// something flies by
    Whoosh,
    /// something lands
    Hit,
    /// it grows until the moment, and ends there
    Riser,
    /// something small: a letter, a button, a pop
    Click,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Happens {
    Turn,
    Edit,
    Title,
    /// the clip begins
    Cut,
}

/// A moment of a clip that a sound could go with.
#[derive(Clone, PartialEq, Debug)]
pub struct Suited {
    pub what: Happens,
    /// what rustcut calls it, for a cut nothing
    pub name: &'static str,
    /// the frame of the timeline the loudest part of a sound belongs to
    pub at: i64,
    /// the best first
    pub wants: Vec<Wants>,
    /// frames from `at` on for something that happens letter by letter
    pub letters: Vec<i64>,
}

/// What was measured of a sound.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Traits {
    pub secs: f64,
    /// second of its loudest moment, and the last one that is nearly as loud: a riser is over there
    pub peak: f64,
    pub end: f64,
    /// seconds it takes to get there from a tenth of it, and back
    pub rise: f64,
    pub fall: f64,
    /// 0 for a tone to 1 for noise
    pub noise: f32,
    /// the loudest 0.4 s in LUFS, and the highest sample in dB
    pub loud: f32,
    pub top: f32,
}

// stays English, file names are searched for these
const NAMES: [(Wants, &[&str]); 4] = [
    (
        Wants::Whoosh,
        &[
            "whoosh",
            "woosh",
            "swoosh",
            "swish",
            "whip",
            "swipe",
            "flyby",
            "fly by",
            "sweep",
            "air",
            "вжух",
            "свист",
            "взмах",
            "пролет",
            "пролёт",
        ],
    ),
    (
        Wants::Hit,
        &["hit", "impact", "boom", "slam", "punch", "thud", "bang", "smash", "kick", "drop", "stomp", "braam", "удар", "бум", "взрыв"],
    ),
    (
        Wants::Riser,
        &["riser", "rise", "rising", "build", "uplift", "tension", "reverse", "suction", "нараст", "райзер", "подъем", "подъём"],
    ),
    (
        Wants::Click,
        &["click", "tick", "tap", "key", "typ", "pop", "button", "snap", "blip", "switch", "shutter", "клик", "щелч", "кнопк", "клавиш"],
    ),
];
// stays English
const OTHERS: [&str; 12] = ["voice", "loop", "ambien", "music", "song", "speech", "talk", "melody", "голос", "музык", "песн", "запись"];

impl Wants {
    /// A word that finds such sounds at freesound.org.
    // stays English, most sounds there have English names
    pub fn word(self) -> &'static str {
        match self {
            Wants::Whoosh => "whoosh",
            Wants::Hit => "impact hit",
            Wants::Riser => "riser",
            Wants::Click => "click",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Wants::Whoosh => "Whoosh",
            Wants::Hit => "Hit",
            Wants::Riser => "Riser",
            Wants::Click => "Click",
        }
    }
    /// How loud it belongs, in LUFS, in a video as loud as they usually are.
    fn level(self) -> f32 {
        match self {
            Wants::Whoosh => -20.0,
            Wants::Hit => -15.0,
            Wants::Riser => -19.0,
            Wants::Click => -25.0,
        }
    }
    /// dB to bring a sound there, never so much that it is cut off at the top
    pub fn gain(self, t: &Traits) -> f32 {
        if !t.loud.is_finite() || !t.top.is_finite() {
            return 0.0;
        }
        (self.level() - t.loud).min(-1.0 - t.top).clamp(-40.0, 24.0)
    }
    /// The second of a sound that belongs to the moment.
    pub fn moment(self, t: &Traits) -> f64 {
        if self == Wants::Riser { t.end } else { t.peak }
    }
    /// How well a sound suits by how it goes, 0 to 1.
    fn shape(self, t: &Traits) -> f32 {
        let within = |v: f64, lo: f64, hi: f64| {
            if v < lo {
                (v / lo) as f32
            } else if v > hi {
                (hi / v) as f32
            } else {
                1.0
            }
        };
        let long = |lo: f64, hi: f64| within(t.secs, lo, hi).powi(2);
        match self {
            Wants::Whoosh => {
                long(0.2, 2.5) * within(t.rise, 0.07, 1.2) * within(t.fall, 0.07, 1.5) * (0.4 + 0.6 * (t.noise * 2.0).min(1.0))
            }
            Wants::Hit => long(0.15, 5.0) * within(t.rise, 0.0, 0.05) * within(t.fall, 0.06, 4.0),
            Wants::Riser => {
                long(0.8, 12.0) * within(t.rise / t.secs.max(0.01), 0.5, 1.0).powi(2) * within(t.end / t.secs.max(0.01), 0.6, 1.0)
            }
            Wants::Click => long(0.004, 0.35) * within(t.rise, 0.0, 0.03) * within(t.fall, 0.0, 0.2),
        }
    }
    /// How well a sound with this name suits, 0 to 1. Below `FITS` it does not.
    pub fn fits(self, name: &str, t: &Traits) -> f32 {
        let name = name.to_lowercase();
        // not inside of another word, "hit" is in "white"
        let has = |w: &str| name.match_indices(w).any(|(i, _)| !name[..i].ends_with(char::is_alphabetic));
        let named = |k: Wants| NAMES.iter().any(|(n, all)| *n == k && all.iter().any(|w| has(w)));
        let other = NAMES.iter().any(|(k, _)| *k != self && named(*k)) || OTHERS.iter().any(|w| has(w));
        let shape = self.shape(t);
        match (named(self), other) {
            (true, _) => 0.35 * shape + 0.65 * shape.sqrt().min(1.0),
            (_, true) => shape * 0.4,
            _ => shape * 0.8,
        }
    }
}
pub const FITS: f32 = 0.5;

impl Motion {
    /// When it is at its fastest or lands, as a part of its length, and what that wants to hear.
    fn wants(&self) -> Option<(f64, Vec<Wants>)> {
        use MotionKind::*;
        use Wants::*;
        Some(match self.kind {
            Slam | Drop | Kick | Hop => (0.35, vec![Hit, Whoosh, Riser]),
            LettersSlam => (0.45, vec![Hit, Click, Whoosh]),
            Typewriter | Cursor | Scramble | Counter | LettersPop | LettersBounce | LettersFlip => (0.0, vec![Click, Whoosh]),
            Pop | Elastic | Overshoot | StepsIn | Steps | SwitchOn => (0.3, vec![Click, Whoosh, Hit]),
            Glitch | LettersGlitch | Flicker | Shake | Quake => (0.1, vec![Hit, Click, Whoosh]),
            Slide | Whip | Spin | Roll | Rush | Whirl | Tumble | FlyIn | ZoomIn | ZoomOut | Flip | Rise | LettersRise => {
                (0.12, vec![Whoosh, Hit, Riser])
            }
            Swing | Door | Hang | LettersHang | LettersGather | LettersBlur | Stretch | Unfold | Wipe | Curtain | Iris | Blinds => {
                (0.3, vec![Whoosh, Hit])
            }
            _ => return None,
        })
    }
    /// Frames after its start at which another letter is there.
    fn letters(&self, text: &str) -> Vec<i64> {
        let signs: Vec<char> = text.chars().filter(|c| *c != '\n').collect();
        let n = signs.len() as f32;
        let when = |i: usize| {
            let there = |k: &i64| self.ease.at(*k as f32 / self.len.max(1) as f32) * (n + 0.5) > i as f32 + 0.5;
            (0..=self.len).find(there).unwrap_or(self.len)
        };
        let all: BTreeSet<i64> = (0..signs.len()).filter(|i| !signs[*i].is_whitespace()).map(when).collect();
        all.into_iter().collect()
    }
}

impl Project {
    /// Everything about a clip that a sound could go with: its transition, its edit, how it comes in, and at least its cut.
    pub fn moments(&self, id: Id) -> Vec<Suited> {
        use Wants::*;
        let Some((t, i)) = self.find(id) else { return vec![] };
        let (track, c) = (&self.tracks[t], &self.tracks[t].clips[i]);
        let mut out = vec![];
        if track.kind != TrackKind::Video || c.unseen() {
            return out;
        }
        let one = |what, name, at: i64, wants| Suited { what, name, at: at.max(0), wants, letters: vec![] };
        if let Some(turn) = c.trans.as_ref().filter(|_| !c.off) {
            let (before, after) = track.around(i);
            // where it is at its fastest
            let speed = |k: i64| turn.at((k as f32 + 1.0) / 40.0) - turn.at(k as f32 / 40.0);
            let fastest = (0..40).map(|k| (k, speed(k))).filter(|s| s.1 > 0.0).collect::<Vec<_>>();
            let sum: f32 = fastest.iter().map(|s| s.1 * s.1).sum();
            let middle = fastest.iter().map(|s| (s.0 as f32 + 0.5) / 40.0 * s.1 * s.1).sum::<f32>() / sum.max(1e-9);
            let at = c.start - before + ((before + after) as f32 * if sum > 0.0 { middle } else { 0.5 }).round() as i64;
            let look = &turn.kind().look;
            let wants = match (look.key, look.group) {
                ("to_shake" | "to_bounce" | "to_shatter" | "to_flash" | "to_strobe" | "to_blink", _) => vec![Hit, Whoosh, Riser],
                (_, "Glitch") => vec![Hit, Click, Whoosh],
                _ => vec![Whoosh, Hit, Riser],
            };
            out.push(one(Happens::Turn, look.name, at, wants));
        }
        if let Some((e, w)) = c.edit.as_ref().and_then(|w| Some((w.edit()?, w))) {
            let hit = || c.start + self.hits(c, w.every).first().copied().unwrap_or(0);
            let known = match e.key {
                "build_up" => Some((hit(), vec![Riser, Hit, Whoosh])),
                "velocity" => Some((hit(), vec![Whoosh, Hit, Riser])),
                _ if matches!(e.goes, Goes::Moment | Goes::Beat) => Some((hit(), vec![Hit, Whoosh, Riser])),
                "smooth_zoom" | "smooth_slide" | "smooth_spin" | "photo_move" => Some((c.start, vec![Whoosh, Hit])),
                _ => None,
            };
            // that of a title slams when it comes in, and not with the beat
            let known = known.filter(|_| e.key != "slam");
            out.extend(known.map(|(at, wants)| one(Happens::Edit, e.name, at, wants)));
        }
        for m in &c.anim_in {
            let Some((part, wants)) = m.wants() else { continue };
            let from = c.start + m.wait;
            let mut new = one(Happens::Title, m.kind.info().name, from + (part * m.len as f64).round() as i64, wants);
            if let (Some(text), Some(Click), true) = (c.words(), new.wants.first(), part == 0.0) {
                let all = m.letters(text);
                new.at = from + all.first().copied().unwrap_or(0);
                new.letters = all.iter().map(|k| k - all[0]).collect();
            }
            out.push(new);
        }
        if out.iter().all(|m| m.what != Happens::Turn) {
            out.push(one(Happens::Cut, "", c.start, vec![Whoosh, Hit, Riser, Click]));
        }
        out
    }

    /// Puts a sound of the project on a sound track so that its second `peak` is at frame `at`, this loud, together with a clip: it is
    /// moved, copied and deleted along with that. Gives its number.
    pub fn add_fitting(&mut self, media: Id, peak: f64, at: i64, gain: f32, with: Id) -> Option<Id> {
        let fps = self.fps;
        // one that is there at once keeps its beginning, it is the knock one hears. The others lose less than a frame of silence
        let at_once = peak * fps.f64() < 2.0;
        let early = if at_once { 0 } else { (peak * fps.f64() + 1e-6).floor() as i64 };
        let (kind, mut c) = self.clip_from(media, (at - early).max(0))?;
        if kind != TrackKind::Audio {
            return None;
        }
        // what would be before the video begins is cut off
        c.src_in = if at_once { 0.0 } else { (peak - fps.secs(at - c.start)).max(0.0) };
        let dur = self.media(media)?.dur;
        c.len = (((dur - c.src_in) * fps.f64()).ceil() as i64).max(1);
        c.gain = gain;
        let (t, i) = self.edit(with)?;
        let group = self.tracks[t].clips[i].group.unwrap_or_else(|| self.id());
        self.tracks[t].clips[i].group = Some(group);
        c.group = Some(group);
        let id = c.id;
        // not between the pieces of a song, where it would be in the way
        let music =
            |p: &Project, t: usize| p.tracks[t].clips.iter().any(|c| p.media_of(c).is_some_and(|m| !m.beats.at.is_empty() || m.dur > 30.0));
        let free = |p: &Project, t: &usize| !p.tracks[*t].lock && p.tracks[*t].free(c.start, c.end()) && !music(p, *t);
        let track = self.of_kind(TrackKind::Audio).into_iter().find(|t| free(self, t));
        let t = track.unwrap_or_else(|| self.add_track(TrackKind::Audio));
        self.tracks[t].clips.push(c);
        self.tracks[t].sort();
        Some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film() -> Project {
        let mut p = Project { magnetic: false, ..Default::default() };
        p.media.push(Media { id: 50, dur: 20.0, w: 64, h: 36, fps: 30.0, video: true, ..Default::default() });
        p.media.push(Media { id: 51, name: "a.wav".into(), dur: 1.0, audio: true, ..Default::default() });
        for id in [1, 2] {
            p.tracks[0].clips.push(Clip { src_in: 2.0, ..Clip::new(id, Kind::Media(50), (id as i64 - 1) * 60, 60) });
        }
        p.next_id = 60;
        p
    }

    #[test]
    fn a_moment_is_where_it_is_fastest() {
        let mut p = film();
        assert_eq!(p.moments(2).iter().map(|m| (m.what, m.at)).collect::<Vec<_>>(), [(Happens::Cut, 60)]);
        p.tracks[0].clips[1].trans = Some(Trans::new("to_push", 20));
        let m = &p.moments(2)[0];
        assert!(m.what == Happens::Turn && m.wants[0] == Wants::Whoosh && (m.at - 60).abs() <= 3, "{m:?}");
        p.tracks[0].clips[1].trans.as_mut().unwrap().sits = Sits::After;
        assert!((p.moments(2)[0].at - 70).abs() <= 3, "{:?}", p.moments(2));
        p.put_edit(&[2].into(), Edit::find("build_up").unwrap(), 1.0, 8);
        let m = &p.moments(2)[1];
        assert_eq!((m.what, m.at, m.wants[0]), (Happens::Edit, 60 + p.first_moment(2).unwrap(), Wants::Riser));
        // letters come one by one, and nobody types a space
        let id = p.id();
        let mut c = Clip::new(id, Kind::Text(TextStyle { text: "a bc".into(), ..Default::default() }), 30, 90);
        c.anim_in.push(Motion { len: 45, ..Motion::new(MotionKind::Typewriter, p.fps) });
        p.place_above(c);
        let m = &p.moments(id)[0];
        assert_eq!((m.wants[0], m.letters.len(), m.letters[0]), (Wants::Click, 3, 0));
        assert!(m.at >= 30 && m.letters[2] <= 45 && m.letters[1] > 15, "{m:?}");
        assert!(p.moments(999).is_empty());
    }

    #[test]
    fn its_peak_is_on_the_moment_and_it_goes_with_the_clip() {
        let mut p = film();
        let before = p.clone();
        let heard = |p: &Project, id: Id| {
            let c = p.clip(id).unwrap();
            c.start as f64 + c.frame_at(0.4, p.fps).unwrap()
        };
        let id = p.add_fitting(51, 0.4, 60, -6.0, 2).unwrap();
        assert!((heard(&p, id) - 60.0).abs() < 1e-6);
        let c = p.clip(id).unwrap();
        assert_eq!((c.start, c.len, c.gain, c.group), (48, 30, -6.0, p.clip(2).unwrap().group));
        p.move_clips(&p.with_groups(&[2].into()), 30, TrackKind::Video, 0);
        assert!((heard(&p, id) - 90.0).abs() < 1e-6);
        // between two frames, and before the video begins
        let id = p.add_fitting(51, 0.415, 60, 0.0, 1).unwrap();
        assert!((p.clip(id).unwrap().moment(60.0 - p.clip(id).unwrap().start as f64, p.fps) - 0.415).abs() < 1e-9);
        let id = p.add_fitting(51, 0.01, 60, 0.0, 1).unwrap();
        assert_eq!((p.clip(id).unwrap().start, p.clip(id).unwrap().src_in), (60, 0.0));
        let id = p.add_fitting(51, 0.4, 3, 0.0, 1).unwrap();
        let c = p.clip(id).unwrap();
        assert!(c.start == 0 && (c.src_in - 0.3).abs() < 1e-9 && c.end() == 21);
        p.check().unwrap();
        let all = p.with_groups(&[1, 2].into());
        p.delete(&all, false);
        assert!(p.tracks.iter().all(|t| t.clips.is_empty()) && before.tracks[0].clips.len() == 2);
    }

    #[test]
    fn names_and_shapes_say_what_it_is() {
        let hit = Traits { secs: 1.0, peak: 0.02, end: 0.04, rise: 0.01, fall: 0.4, noise: 0.3, loud: -12.0, top: -1.0 };
        let whoosh = Traits { secs: 0.9, peak: 0.45, end: 0.5, rise: 0.3, fall: 0.3, noise: 0.8, ..hit };
        let riser = Traits { secs: 3.0, peak: 2.8, end: 2.9, rise: 2.2, fall: 0.05, noise: 0.5, ..hit };
        let click = Traits { secs: 0.05, peak: 0.002, end: 0.003, rise: 0.001, fall: 0.01, noise: 0.5, ..hit };
        let song = Traits { secs: 9.0, peak: 4.0, end: 8.0, rise: 0.5, fall: 0.5, noise: 0.1, ..hit };
        let all = [(Wants::Hit, hit), (Wants::Whoosh, whoosh), (Wants::Riser, riser), (Wants::Click, click)];
        for (is, t) in all {
            for (wants, _) in all {
                // a short hit and a click are alike
                let close = matches!((is, wants), (Wants::Click, Wants::Hit));
                let f = wants.fits("recording 7.wav", &t);
                assert!((f >= FITS) == (is == wants) || close, "{is:?} as {wants:?}: {f}");
            }
            assert!(is.fits("recording.wav", &song) < FITS, "{is:?}");
        }
        assert!(Wants::Hit.fits("white noise.wav", &hit) < Wants::Hit.fits("Big HIT 2.wav", &hit));
        assert!(Wants::Hit.fits("voice 3.wav", &hit) < FITS && Wants::Whoosh.fits("вжух.ogg", &whoosh) > 0.9);
        // a name alone makes no riser of a click
        assert!(Wants::Riser.fits("riser.wav", &click) < FITS);
        assert_eq!(Wants::Whoosh.gain(&whoosh), -8.0);
        assert_eq!(Wants::Hit.gain(&Traits { loud: -30.0, top: -7.0, ..hit }), 6.0);
    }
}
