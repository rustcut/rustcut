//! "For weak computers" in the settings: is this computer weak, and what does rustcut do less of then. Only how things are shown
//! and kept ready. Whoever writes a file or changes a project does not ask here.
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum Light {
    /// where the computer is weak
    #[default]
    Auto,
    On,
    Off,
}

/// What a computer is short of.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Short {
    /// fewer pictures are kept, and fewer programs run at a time
    pub memory: bool,
    /// Videos play from their small copies. Reading three in 1080p takes 800 MB, their copies 130.
    pub reading: bool,
    /// the processor draws: a smaller player, and nothing moves that does not have to
    pub drawing: bool,
}

const GB: u64 = 1 << 30;

impl Short {
    /// `memory` in bytes, `no_card`: the processor draws, or a card that is hardly quicker.
    pub fn of(memory: u64, no_card: bool) -> Short {
        // one with 8 GB says 7.5 to 8, and less when graphics take a part of it
        Short { memory: memory < 9 * GB, reading: no_card || memory < 5 * GB, drawing: no_card }
    }
    pub fn any(self) -> bool {
        self != Short::default()
    }
}

/// The one place that holds it. Each test has its own, they run side by side.
fn held<T>(f: impl FnOnce(&AtomicU8) -> T) -> T {
    #[cfg(not(feature = "testing"))]
    {
        static NOW: AtomicU8 = AtomicU8::new(0);
        f(&NOW)
    }
    #[cfg(feature = "testing")]
    {
        thread_local!(static NOW: AtomicU8 = const { AtomicU8::new(0) });
        NOW.with(f)
    }
}

/// The window says what this person wants, on a computer that is short of `of`. Until then, and without a window, nothing is light.
pub fn set(light: Light, of: Short) -> Short {
    let s = match light {
        Light::Auto => of,
        Light::On => Short { memory: true, reading: true, drawing: true },
        Light::Off => Short::default(),
    };
    held(|n| n.store(s.memory as u8 | (s.reading as u8) << 1 | (s.drawing as u8) << 2, Relaxed));
    s
}

pub fn now() -> Short {
    let n = held(|n| n.load(Relaxed));
    Short { memory: n & 1 > 0, reading: n & 2 > 0, drawing: n & 4 > 0 }
}

/// When the window asks again for a picture that was not ready. Decoders say so themselves, this is for all else, and where the
/// processor draws, asking would take it away from them.
pub fn soon() -> Duration {
    Duration::from_millis(if now().drawing { 120 } else { 8 })
}

#[test]
fn what_counts_as_weak() {
    let of = |gb: f64, no_card| {
        let s = Short::of((gb * GB as f64) as u64, no_card);
        (s.memory, s.reading, s.drawing)
    };
    assert_eq!(of(15.4, false), (false, false, false));
    assert_eq!(of(11.6, false), (false, false, false));
    assert_eq!(of(7.7, false), (true, false, false), "8 GB and a good chip: nobody sees a difference");
    assert_eq!(of(3.7, false), (true, true, false));
    assert_eq!(of(7.7, true), (true, true, true));
    assert_eq!(of(64.0, true), (false, true, true), "a virtual machine");
}

#[test]
fn nothing_that_ends_in_a_file_asks_for_it() {
    let mut dirs = ["export", "render", "audio", "model"].map(|d| std::path::Path::new("src").join(d)).to_vec();
    while let Some(d) = dirs.pop() {
        for f in std::fs::read_dir(d).unwrap().map(|f| f.unwrap().path()) {
            if f.is_dir() {
                dirs.push(f);
            } else if f.extension().is_some_and(|e| e == "rs") {
                assert!(!std::fs::read_to_string(&f).unwrap().contains("crate::light"), "{}", f.display());
            }
        }
    }
}
