use crate::audio::By;
use crate::export::*;
use crate::lock::Mutex;
use crate::model::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};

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
    /// bytes the finished video may have. It is made once more, with fewer bits, when it has more
    pub most: Option<u64>,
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
            most: None,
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

/// A small copy of a picture that was just encoded, RGB.
pub struct Small {
    pub size: [usize; 2],
    pub rgb: Vec<u8>,
}

impl Progress {
    /// Keeps a small copy of this picture when somebody looks and the last one was taken by then.
    pub(super) fn show(&self, f: &[u8], (w, h): (usize, usize), nv12: bool) {
        if !self.watched.load(Relaxed) || self.seen.lock().unwrap().is_some() {
            return;
        }
        let step = (w.max(h) / 480).max(1);
        let size = [w / step, h / step];
        let mut rgb = Vec::with_capacity(size[0] * size[1] * 3);
        for (y, x) in (0..size[1]).flat_map(|y| (0..size[0]).map(move |x| (y * step, x * step))) {
            if !nv12 {
                rgb.extend(&f[(y * w + x) * 4..][..3]);
                continue;
            }
            let all = (0..step * step).map(|i| f[(y + i / step) * w + x + i % step] as u32).sum::<u32>();
            let light = (all as f32 / (step * step) as f32 - 16.0) * 255.0 / 219.0;
            let [u, v] = [0, 1].map(|i| (f[w * h + y / 2 * w + x / 2 * 2 + i] as f32 - 128.0) * 255.0 / 224.0);
            rgb.extend([light + 1.5748 * v, light - 0.1873 * u - 0.4681 * v, light + 1.8556 * u].map(|c| c.round() as u8));
        }
        *self.seen.lock().unwrap() = Some(Small { size, rgb });
    }
    pub fn note(&self, text: impl Into<String>) {
        self.notes.lock().unwrap().push(text.into());
    }
}

#[derive(Default)]
pub struct Progress {
    pub done: AtomicI64,
    pub total: AtomicI64,
    pub stop: Arc<AtomicBool>,
    /// somebody looks at the pictures while they are made, see `seen`
    pub watched: AtomicBool,
    pub seen: Mutex<Option<Small>>,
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
