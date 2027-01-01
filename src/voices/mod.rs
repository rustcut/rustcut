//! The voices that this computer has, and one of them reading a text into a sound file. system.rs asks each system in its own way.
mod language;
mod system;
#[cfg(feature = "testing")]
pub mod tests;

pub use language::language_of;

use crate::audio::{Heard, PEAK, decode, write_all};
use crate::media::cache_dir;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Voice {
    /// what the system calls it
    pub id: String,
    pub name: String,
    /// "en-US", or only "en"
    pub lang: String,
}

impl Voice {
    /// its language as `speech::LANGUAGES` has it
    pub fn code(&self) -> &str {
        match self.lang.split('-').next().unwrap_or("") {
            "cmn" => "zh",
            "nb" | "nn" => "no",
            "fil" => "tl",
            "iw" => "he",
            c => c,
        }
    }
    /// "US", when it says where it is spoken
    pub fn country(&self) -> &str {
        self.lang.split('-').next_back().filter(|c| c.len() == 2 && c.chars().all(|c| c.is_ascii_uppercase())).unwrap_or("")
    }
}

/// Those of a Mac that sing, ring or sound like a computer of 1990. They come last, or one of them would speak unasked.
// stays English
const ODD: &str = "Albert,Bad News,Bahh,Bells,Boing,Bubbles,Cellos,Eddy,Flo,Fred,Good News,Grandma,Grandpa,Jester,Junior,Kathy,\
                   Organ,Ralph,Reed,Rocko,Sandy,Shelley,Superstar,Trinoids,Whisper,Wobble,Zarvox";

/// All of them, by their names. Asks the system, so not on the thread of the window.
pub fn all() -> Vec<Voice> {
    let mut all = system::all();
    let odd = |v: &Voice| ODD.split(',').any(|o| o == v.name);
    all.sort_by(|a, b| (a.code(), odd(a), &a.name).cmp(&(b.code(), odd(b), &b.name)));
    all
}

/// is there a letter or a number in it, or only dots and spaces?
pub fn speakable(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

/// Reads a text into a new file in `dir`, without the silence around it. `speed` is times the usual, `pitch` semitones. Takes a second
/// or more. The text is only ever read: no system gets it on a command line or looks for commands in it.
pub fn read(voice: &Voice, text: &str, speed: f32, pitch: f32, dir: &Path) -> Result<PathBuf, String> {
    if !speakable(text) {
        return Err(t!("There is nothing to read in this text").into());
    }
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let raw = cache_dir().join(format!("voice-{}-{}.wav", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let made = say(voice, &text.replace('\0', " "), speed, pitch, &raw).and_then(|()| {
        let sound = decode(&raw, Heard::plain(), 1, &[])?;
        // 60 dB below the loudest there can be, and a little around it for soft beginnings and ends
        let loud = |p: &f32| *p > 0.001;
        let (Some(from), Some(to)) = (sound.peaks.iter().position(loud), sound.peaks.iter().rposition(loud)) else {
            return Err(tf!("{} did not say anything. It may not know the language of this text", voice.name));
        };
        let all = sound.samples();
        let part = from.saturating_sub(2) * PEAK as usize..((to + 6) * PEAK as usize).min(all.len());
        let made = write_all(bytemuck::cast_slice(&all[part]), 2, dir, "Speech");
        sound.forget();
        made
    });
    let _ = std::fs::remove_file(&raw);
    made
}

fn say(voice: &Voice, text: &str, speed: f32, pitch: f32, to: &Path) -> Result<(), String> {
    #[cfg(feature = "testing")]
    if voice.id == tests::ID {
        return tests::say(text, speed, to);
    }
    system::say(voice, text, speed, pitch, to)
}

/// one channel with 16 bits
#[cfg(any(feature = "testing", not(any(windows, target_os = "macos"))))]
fn write_wav(sound: &[i16], rate: u32, to: &Path) -> Result<(), String> {
    let bytes = sound.len() as u32 * 2;
    let mut f = [b"RIFF", &(36 + bytes).to_le_bytes()[..], b"WAVEfmt ", &16u32.to_le_bytes()].concat();
    f.extend([1u16, 1].iter().flat_map(|v| v.to_le_bytes()));
    f.extend([rate, rate * 2].iter().flat_map(|v| v.to_le_bytes()));
    f.extend([2u16, 16].iter().flat_map(|v| v.to_le_bytes()));
    f.extend([b"data", &bytes.to_le_bytes()[..]].concat());
    f.extend(sound.iter().flat_map(|v| v.to_le_bytes()));
    std::fs::write(to, f).map_err(|e| crate::model::plain(&e))
}
