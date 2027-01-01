//! Where a video is meant to go, and what that says about its format, size, frame rate and quality.
use super::choice::{BEST, Choice, Size};
use crate::export::{Format, rate_for};
use crate::model::{Fps, Project};
use crate::ui::transport::shaped;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Goal {
    YouTube,
    /// TikTok, Shorts and Reels
    Phone,
    /// Discord and others that take no larger files
    Chat,
    Best,
    /// the settings somebody has saved under this name
    Mine(String),
}

pub type Presets = BTreeMap<String, Choice>;

/// Free accounts since August 2026, Nitro Basic, Nitro. Each is counted in millions, so 1024 x 1024 fits as well.
pub const LIMITS: [u32; 3] = [20, 50, 500];
/// bits for a pixel below which x264 shows blocks in anything that moves
const ENOUGH: f64 = 0.045;

/// None when it is slow enough already. Half as fast is better than a speed that leaves out every fifth picture.
fn slower(now: Fps, most: f64) -> Option<Fps> {
    let half = now.f64() / 2.0;
    let fits = (most * 0.8..=most + 0.01).contains(&half);
    (now.f64() > most + 0.01).then(|| Fps::nearest(if fits { half } else { most }))
}

fn short(p: &Project, most: u32) -> Size {
    if p.w.min(p.h) > most { Size::Short(most) } else { Size::Project }
}

/// The largest and fastest picture that still looks good with so many bits, and the smallest when none does.
fn room(c: &Choice, p: &Project) -> (Size, Option<Fps>) {
    let secs = c.secs(p);
    let bits = rate_for(c.limit(), secs, c.sound_in(c.limit(), secs)) as f64 * 1000.0;
    // smooth and blurred is worse than sharp
    let all = [(1080, 60.0), (1080, 30.0), (720, 60.0), (720, 30.0), (480, 30.0), (360, 30.0)];
    let needs = |(size, fps): &(Size, Option<Fps>)| {
        let (w, h) = Choice { size: *size, ..Default::default() }.size_of((p.w, p.h));
        w as f64 * h as f64 * fps.unwrap_or(p.fps).f64() * ENOUGH
    };
    let all = all.map(|(s, f)| (short(p, s), slower(p.fps, f)));
    all.iter().find(|x| needs(x) <= bits).or(all.last()).copied().unwrap()
}

impl Goal {
    pub const ALL: [Goal; 4] = [Goal::YouTube, Goal::Phone, Goal::Chat, Goal::Best];

    pub fn name(&self) -> &str {
        match self {
            Goal::YouTube => t!("YouTube"),
            Goal::Phone => t!("TikTok, Shorts, Reels"),
            Goal::Chat => t!("Discord"),
            Goal::Best => t!("Highest quality"),
            Goal::Mine(name) => name,
        }
    }

    /// `c` as this goal wants it for `p`, which is the project after `Choice::turned`. What a goal knows nothing about stays.
    pub fn set(&self, c: &Choice, p: &Project, presets: &Presets) -> Choice {
        let usual = Choice {
            format: Format::H264,
            size: Size::Project,
            fps: slower(p.fps, 60.0),
            quality: 80,
            original: false,
            by_rate: false,
            by_size: false,
            sound_kbit: 256,
            mkv: false,
            tall: false,
            ..c.clone()
        };
        match self {
            Goal::YouTube => usual,
            Goal::Phone => Choice { size: short(p, 1080), tall: true, ..usual },
            Goal::Chat => {
                let c = Choice { quality: 70, sound_kbit: 128, by_size: true, ..usual };
                let (size, fps) = room(&c, p);
                Choice { size, fps, ..c }
            }
            Goal::Best => Choice { fps: None, quality: BEST, original: true, sound_kbit: 320, ..usual },
            Goal::Mine(name) => match presets.get(name) {
                Some(x) => Choice {
                    folder: c.folder.clone(),
                    marked: c.marked,
                    goal: c.goal.clone(),
                    changed: c.changed,
                    speed: c.speed,
                    ..x.clone()
                },
                None => c.clone(),
            },
        }
    }
}

impl Choice {
    /// When the window opens: which goal is it. What an older rustcut has left becomes one only when nobody had changed it.
    pub fn recall(&mut self, presets: &Presets) {
        if let Some(Goal::Mine(name)) = &self.goal
            && !presets.contains_key(name)
        {
            self.goal = None;
        }
        if self.goal.is_none() {
            let now = self.kept();
            let mine = presets.iter().find(|x| x.1.kept() == now).map(|x| Goal::Mine(x.0.clone()));
            self.goal = mine.or((now == Choice::default()).then_some(Goal::YouTube));
            self.changed = false;
        }
    }

    /// Without what belongs to one export or one computer, as it is saved under a name.
    pub fn kept(&self) -> Choice {
        Choice { folder: Default::default(), marked: false, goal: None, changed: false, speed: 0.0, ..self.clone() }
    }

    /// Follow the goal to another project or length, unless somebody has changed something by hand.
    pub fn follow(&mut self, p: &Project, presets: &Presets) {
        if let Some(goal) = self.goal.clone().filter(|_| !self.changed) {
            *self = goal.set(self, p, presets);
        }
    }

    /// After the settings were drawn: is this still what the goal said?
    pub fn compare(&mut self, p: &Project, presets: &Presets) {
        self.changed = self.goal.as_ref().is_some_and(|g| g.set(self, p, presets) != *self);
    }

    pub fn choose(&mut self, goal: Goal, p: &Project, presets: &Presets) {
        (self.goal, self.changed) = (Some(goal), false);
        self.follow(p, presets);
    }

    /// The project standing upright, when this is for a phone and it does not do so by itself.
    pub fn turned(&self, p: &Project) -> Option<Project> {
        if !self.tall || p.globe || p.w < p.h {
            return None;
        }
        let mut q = p.clone();
        q.stand_up(shaped(p, 9, 16), self.whole);
        Some(q)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::{Copy, estimate};
    use crate::model::{Clip, Kind, TextStyle};
    use std::path::{Path, PathBuf};

    fn film(w: u32, h: u32, fps: u32, secs: i64) -> Project {
        let fps = Fps { num: fps, den: 1 };
        let mut p = Project { w, h, fps, next_id: 5, ..Default::default() };
        p.tracks[0].clips.push(Clip::new(1, Kind::Text(TextStyle::default()), 0, secs * fps.num as i64));
        p
    }
    fn chosen(goal: Goal, p: &Project) -> (Choice, crate::export::Settings) {
        let mut c = Choice::default();
        c.choose(goal, p, &Presets::new());
        let q = c.turned(p).unwrap_or(p.clone());
        c.follow(&q, &Presets::new());
        let s = c.settings(&q, 0, PathBuf::new());
        (c, s)
    }

    #[test]
    fn what_each_goal_sets() {
        let p = film(3840, 2160, 120, 60);
        let of = |g: Goal| chosen(g, &p).1;
        let s = of(Goal::YouTube);
        assert_eq!((s.format, s.w, s.h, s.fps.f64(), s.quality, s.bitrate, s.most), (Format::H264, 3840, 2160, 60.0, 80, None, None));
        let s = of(Goal::Phone);
        assert_eq!((s.w, s.h, s.fps.f64()), (1080, 1920, 60.0));
        let s = of(Goal::Best);
        assert_eq!((s.w, s.fps.f64(), s.quality, s.copy), (3840, 120.0, BEST, Copy::Exact));
        // one that stands upright already is left alone, and nothing is made larger than it is
        let small = film(720, 1280, 30, 60);
        let (c, s) = chosen(Goal::Phone, &small);
        assert!(c.turned(&small).is_none() && (s.w, s.h, s.fps.f64()) == (720, 1280, 30.0));
    }

    #[test]
    fn a_chat_gets_what_fits() {
        for (secs, size) in [(5, (1920, 1080, 60.0)), (30, (1920, 1080, 30.0)), (60, (1280, 720, 30.0)), (240, (640, 360, 30.0))] {
            let (c, s) = chosen(Goal::Chat, &film(1920, 1080, 60, secs));
            assert_eq!((s.w, s.h, s.fps.f64()), size, "{secs} s");
            let about = estimate(&s, (secs as f64 * s.fps.f64()) as i64);
            assert!(about < 20_000_000 && s.most == Some(20_000_000) && !c.changed, "{secs} s: {about}");
            assert!(secs < 30 || about > 18_000_000, "{secs} s use the room: {about}");
        }
        let mut c = Choice { mb: 500, ..Default::default() };
        let p = film(1920, 1080, 60, 60);
        c.choose(Goal::Chat, &p, &Presets::new());
        let s = c.settings(&p, 0, PathBuf::new());
        assert_eq!((s.w, s.bitrate, s.most), (1920, None, Some(500_000_000)), "it is not blown up to the limit");
        // three hours never fit
        let (_, s) = chosen(Goal::Chat, &film(1920, 1080, 60, 3 * 3600));
        assert!(s.bitrate.unwrap() < super::super::choice::LEAST, "{s:?}");
    }

    #[test]
    fn a_change_by_hand_stays_and_a_goal_follows_its_project() {
        let (wide, long) = (film(1920, 1080, 60, 10), film(1920, 1080, 60, 200));
        let none = Presets::new();
        let (mut c, _) = chosen(Goal::Chat, &wide);
        c.follow(&long, &none);
        assert_eq!(c.size, Size::Short(480));
        c.compare(&long, &none);
        assert!(!c.changed);
        c.also.push(Format::Gif);
        c.encoder = "libx264".into();
        c.compare(&long, &none);
        assert!(!c.changed, "another file beside it or another encoder is still for a chat");
        c.size = Size::Project;
        c.compare(&long, &none);
        c.follow(&wide, &none);
        assert!(c.changed && c.size == Size::Project);
        c.size = Size::Short(480);
        c.compare(&long, &none);
        assert!(!c.changed, "it was put back by hand");
    }

    #[test]
    fn what_older_versions_saved_is_still_there() {
        let old = r#"{"format":"Hevc","also":["Gif"],"size":{"Short":1440},"fps":null,"quality":90,"original":false,"keys":false,
            "kbit":12000,"by_rate":false,"sound_kbit":320,"stereo":false,"encoder":"","folder":"/films","chapters":true,"mkv":true,
            "stems":null,"profile":""}"#;
        let mut c: Choice = serde_json::from_str(old).unwrap();
        let p = film(1920, 1080, 30, 10);
        let mut presets = Presets::new();
        c.recall(&presets);
        let was = c.clone();
        c.follow(&p, &presets);
        c.compare(&p, &presets);
        assert_eq!((c.goal.clone(), c.changed, &c), (None, false, &was), "nobody's settings change by themselves");

        presets.insert("Archive".into(), c.kept());
        c.recall(&presets);
        assert_eq!(c.goal, Some(Goal::Mine("Archive".into())));
        c.quality = 50;
        c.compare(&p, &presets);
        assert!(c.changed);
        c.choose(Goal::YouTube, &p, &presets);
        c.choose(Goal::Mine("Archive".into()), &p, &presets);
        assert_eq!((c.kept(), c.folder.as_path()), (was.kept(), Path::new("/films")));
        presets.clear();
        c.recall(&presets);
        assert_eq!((c.goal.clone(), c.quality, c.mkv), (None, 90, true), "a preset that is gone leaves its settings");

        let mut new: Choice = serde_json::from_str("{}").unwrap();
        new.recall(&presets);
        assert_eq!(new.goal, Some(Goal::YouTube));
        let back: Choice = serde_json::from_str(&serde_json::to_string(&new).unwrap()).unwrap();
        assert_eq!(back, new);
    }
}
