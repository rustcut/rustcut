use crate::audio::By;
use crate::export::*;
use crate::lock::Mutex;
use crate::model::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64};

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub path: PathBuf,
    /// whether a file with this name may be overwritten, without it the new one gets a number
    pub replace: bool,
    pub format: Format,
    pub w: u32,
    pub h: u32,
    pub fps: Fps,
    /// empty picks the first that works
    pub encoder: String,
    /// 0 worst, 100 best
    pub quality: u32,
    /// kbit/s, used instead of quality when set
    pub bitrate: Option<u32>,
    /// one of `PROFILES`, for the formats that have some
    pub profile: String,
    /// kbit/s of the sound next to a picture and in mp3
    pub sound_bitrate: u32,
    pub stereo: bool,
    /// frames of the project, end not included
    pub range: Option<(i64, i64)>,
    pub chapters: bool,
    /// Names of caption tracks that players can switch on and off. They are not in the picture then.
    pub captions: Vec<String>,
    /// Sound alone, in several files: `path` is a new folder for them then.
    pub stems: Option<By>,
    /// the mark of rustcut in a corner
    pub mark: bool,
    /// Take over the pictures of the files instead of encoding them, when that is possible. They stay in their codec then.
    pub copy: Copy,
}

impl Settings {
    /// as good as nearly everyone wants it: the size and rate of the project, all of it
    pub fn new(p: &Project, path: PathBuf, format: Format) -> Settings {
        Settings {
            path,
            replace: false,
            format,
            w: p.w,
            h: p.h,
            fps: p.fps,
            encoder: String::new(),
            quality: 70,
            bitrate: None,
            profile: String::new(),
            sound_bitrate: 256,
            stereo: false,
            range: None,
            chapters: false,
            captions: vec![],
            stems: None,
            mark: false,
            copy: Copy::No,
        }
    }
    /// Does it make a folder of files? That one is always new, nothing is put into one that is there.
    pub fn folder(&self) -> bool {
        self.format == Format::Frames || matches!(self.format, Format::Wav | Format::Flac) && self.stems.is_some()
    }
    /// how deep the samples of a sound file are, None when it is compressed or no sound
    pub fn sound_bits(&self) -> Option<u32> {
        match self.format {
            // float, a single track can be louder than the mix
            Format::Wav if self.folder() => Some(32),
            Format::Wav | Format::Flac => Some(24),
            _ => None,
        }
    }
}

impl Progress {
    pub fn note(&self, text: impl Into<String>) {
        self.notes.lock().unwrap().push(text.into());
    }
}

#[derive(Default)]
pub struct Progress {
    pub done: AtomicI64,
    pub total: AtomicI64,
    pub stop: Arc<AtomicBool>,
    pub encoder: Mutex<String>,
    /// what ffmpeg said when it gave up
    pub said: Mutex<String>,
    /// what the user should know although it went well
    pub notes: Mutex<Vec<String>>,
    /// places in the video that somebody may want to look at again
    pub finds: Mutex<Vec<Flaw>>,
    /// the unfinished file is still there
    pub left: AtomicBool,
    /// what it is doing while no pictures are written
    pub stage: Mutex<&'static str>,
    /// the finished file, or what went wrong
    pub end: Mutex<Option<Result<PathBuf, String>>>,
}
