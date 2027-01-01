//! What the export window shows and remembers between runs: format, size, rate, sound and where the file goes.
use crate::audio::{By, stems};
use crate::export::{Copy, Format, Settings};
use crate::model::{Fps, Project};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Size {
    Project,
    /// the shorter side, the other one follows the shape of the project
    Short(u32),
    Exact(u32, u32),
}

/// What the export window shows, kept for the next time. The defaults have to be right for nearly everyone.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub format: Format,
    /// the same again in these, see `others`
    pub also: Vec<Format>,
    pub size: Size,
    /// None: as the project
    pub fps: Option<Fps>,
    pub quality: u32,
    /// the pictures as they are in the files, when that works, and not encoded
    pub original: bool,
    /// for that clips may begin at a key frame before their cut
    pub keys: bool,
    pub kbit: u32,
    /// use `kbit` and not `quality`
    pub by_rate: bool,
    pub sound_kbit: u32,
    pub stereo: bool,
    /// empty: the fastest that works
    pub encoder: String,
    pub folder: PathBuf,
    pub chapters: bool,
    /// a video as MKV and not as MP4
    pub mkv: bool,
    /// sound in several files
    pub stems: Option<By>,
    /// how much a format for editing keeps, one of `PROFILES`
    pub profile: String,
    /// only the marked range, never remembered: next time it would cut off a video by surprise
    #[serde(skip)]
    pub marked: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Choice {
            format: Format::H264,
            also: vec![],
            size: Size::Project,
            fps: None,
            quality: GOOD,
            original: false,
            keys: false,
            kbit: 12_000,
            by_rate: false,
            sound_kbit: 256,
            stereo: false,
            encoder: String::new(),
            folder: PathBuf::new(),
            chapters: false,
            mkv: false,
            stems: None,
            profile: String::new(),
            marked: false,
        }
    }
}

pub const SMALL: u32 = 45;
pub const GOOD: u32 = 70;
pub const BEST: u32 = 90;

pub fn quality_words(q: u32) -> &'static str {
    match q {
        0..25 => "blocky, tiny file",
        25..50 => "fine for chats",
        50..65 => "good for the web",
        65..80 => "very good",
        80..95 => "nearly perfect, large file",
        _ => "perfect to the eye, huge file",
    }
}

/// a frame rate typed by hand, 23.976 and its friends become the exact fractions
pub fn exact_fps(x: f64) -> Fps {
    let x = x.clamp(1.0, 480.0);
    let usual = Fps::nearest(x);
    if (usual.f64() - x).abs() < 0.006 { usual } else { Fps { num: (x * 1000.0).round() as u32, den: 1000 } }
}

impl Choice {
    pub fn ext(&self) -> &'static str {
        if self.mkv && self.format.video() && !self.format.editing() { "mkv" } else { self.format.ext() }
    }

    pub fn size_of(&self, (w, h): (u32, u32)) -> (u32, u32) {
        let (w, h) = match self.size {
            Size::Project => (w, h),
            Size::Exact(w, h) => (w, h),
            Size::Short(s) => {
                let k = s as f64 / w.min(h) as f64;
                ((w as f64 * k / 2.0).round() as u32 * 2, (h as f64 * k / 2.0).round() as u32 * 2)
            }
        };
        (w / 2 * 2, h / 2 * 2) // video formats only know even sizes
    }

    /// one of each kind of file, there is no use in an MP4 beside an MP4
    pub fn can_also(&self) -> impl Iterator<Item = Format> {
        let coded = |f: Format| f.video() && !f.editing();
        let same = move |a: Format, b: Format| a.ext() == b.ext() || coded(a) && coded(b);
        let own = self.format;
        [Format::H264, Format::ProRes, Format::Gif, Format::Mp3, Format::Wav, Format::Flac, Format::Png]
            .into_iter()
            .filter(move |f| !same(*f, own))
    }

    /// The other files that are wanted from the same press of the button. A GIF gets a size that one can send.
    pub fn others(&self, shape: (u32, u32)) -> Vec<Choice> {
        let of = |format| {
            let mut c = Choice {
                format,
                also: vec![],
                encoder: String::new(),
                by_rate: false,
                mkv: false,
                stems: None,
                original: false,
                ..self.clone()
            };
            if format == Format::Gif {
                let (w, h) = self.size_of(shape);
                let k = (480.0 / w.min(h).max(1) as f64).min(1.0);
                c.size = Size::Exact((w as f64 * k).round() as u32, (h as f64 * k).round() as u32);
                c.fps = Some(Fps { num: 20, den: 1 });
            }
            c
        };
        self.can_also().filter(|f| self.also.contains(f)).map(of).collect()
    }

    /// the parts the sound can be written in, None when it is one file anyway
    fn parts(&self, p: &Project) -> Option<By> {
        self.stems.filter(|by| matches!(self.format, Format::Wav | Format::Flac) && stems(p, *by).len() > 1)
    }

    /// where it goes, `name` is what somebody typed
    pub fn target(&self, p: &Project, folder: &Path, name: &str) -> PathBuf {
        if self.format == Format::Frames {
            return folder.join(tf!("{name} pictures"));
        }
        if self.parts(p).is_some() {
            return folder.join(tf!("{name} stems"));
        }
        let ext = self.ext();
        folder.join(format!("{}.{ext}", name.strip_suffix(&format!(".{ext}")).unwrap_or(name)))
    }

    /// Are the pictures to be taken over? Formats for editing have qualities of their own.
    pub fn copies(&self) -> bool {
        self.original && self.format.video() && !self.format.editing()
    }

    pub fn settings(&self, p: &Project, head: i64, path: PathBuf) -> Settings {
        let (w, h) = self.size_of((p.w, p.h));
        let range = if self.format == Format::Png { Some((head, head + 1)) } else { p.range.filter(|_| self.marked) };
        Settings {
            w,
            h,
            fps: self.fps.unwrap_or(p.fps),
            encoder: self.encoder.clone(),
            // what can not be copied should at least look like it
            quality: if self.copies() { BEST } else { self.quality },
            bitrate: (self.by_rate && !self.copies()).then_some(self.kbit),
            copy: if !self.copies() {
                Copy::No
            } else if self.keys {
                Copy::Keys
            } else {
                Copy::Exact
            },
            sound_bitrate: self.sound_kbit,
            stereo: self.stereo,
            range,
            chapters: self.chapters,
            stems: self.parts(p),
            profile: self.profile.clone(),
            ..Settings::new(p, path, self.format)
        }
    }
}

#[test]
fn one_press_and_several_files() {
    let p = Project { w: 1080, h: 1920, ..Default::default() };
    let also = vec![Format::Hevc, Format::Gif, Format::Mp3, Format::H264];
    let c = Choice { also, encoder: "libx264".into(), by_rate: true, mkv: true, ..Default::default() };
    let all: Vec<_> = c.others((p.w, p.h)).iter().map(|o| o.settings(&p, 0, o.target(&p, Path::new("a"), "b"))).collect();
    assert_eq!(all.iter().map(|s| s.path.clone()).collect::<Vec<_>>(), [Path::new("a/b.gif"), Path::new("a/b.mp3")]);
    assert_eq!((all[0].w, all[0].h, all[0].fps.num, all[0].bitrate, &all[0].encoder[..]), (480, 852, 20, None, ""));
    assert!(Choice { format: Format::Frames, ..c }.can_also().all(|f| f != Format::Png));
}

#[test]
fn the_original_is_only_for_the_video_itself() {
    let p = Project::default();
    let c = Choice { original: true, by_rate: true, also: vec![Format::Gif, Format::ProRes], quality: SMALL, ..Default::default() };
    let s = c.settings(&p, 0, PathBuf::new());
    assert_eq!((s.copy, s.quality, s.bitrate), (Copy::Exact, BEST, None));
    assert_eq!(Choice { keys: true, ..c.clone() }.settings(&p, 0, PathBuf::new()).copy, Copy::Keys);
    assert!(c.others((1920, 1080)).iter().all(|o| o.settings(&p, 0, PathBuf::new()).copy == Copy::No));
    let c = Choice { format: Format::ProRes, ..c };
    assert_eq!(c.settings(&p, 0, PathBuf::new()).copy, Copy::No);
}

#[test]
fn sizes_and_rates() {
    let c = |size| Choice { size, ..Default::default() };
    assert_eq!(c(Size::Short(720)).size_of((1080, 1920)), (720, 1280));
    assert_eq!(c(Size::Short(1080)).size_of((2560, 1097)), (2520, 1080));
    assert_eq!(c(Size::Project).size_of((1921, 1081)), (1920, 1080));
    assert_eq!(exact_fps(23.98), Fps { num: 24000, den: 1001 });
    assert_eq!(exact_fps(12.5), Fps { num: 12500, den: 1000 });
}
