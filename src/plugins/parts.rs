//! What the plugins of all standards have in common, and how bytes go over the line. The program for 32 bit plugins has this too.
use crate::audio::{CHUNK, Chunk};
use crate::model::{from_base64, to_base64};
use std::path::{Path, PathBuf};

pub const VALUES_MOST: u32 = 20_000;

/// what one says about itself
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct About {
    pub id: String,
    pub name: String,
    pub maker: String,
}

/// a value that can be turned
pub struct Value {
    pub id: u32,
    pub name: String,
    /// where its maker has put it, like "Band 1/Filter"
    pub part: String,
    /// least, most, at the start, now, and how large its steps are
    pub numbers: [f32; 5],
}

/// It said no at this step, whose name in the standard tells its maker where to look.
pub fn refused(step: &str) -> String {
    format!("{} ({step})", t!("The plugin didn't start"))
}
pub fn not_in_file() -> String {
    t!("This plugin isn't in its file any more").into()
}
pub fn refused_settings() -> String {
    t!("The plugin doesn't accept its saved settings").into()
}
pub fn damaged_settings() -> String {
    t!("Its saved settings are damaged").into()
}

/// why there is nothing to save
pub enum Unsaved {
    TooLarge,
    /// the plugin said that it did not work
    Refused,
}
/// How it is set, empty when it has nothing to say about that.
pub type Saved = Result<Vec<u8>, Unsaved>;

/// The letters of a name without what says that it is for 32 or 64 bit.
pub fn without_bits(name: &str) -> String {
    let name: String = name.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    ["win64", "win32", "64bit", "32bit", "x64", "x86", "64", "32"].iter().fold(name, |n, bits| n.replace(bits, ""))
}

/// On a Mac it is a folder, and the program lies in it.
pub fn program(path: &Path) -> PathBuf {
    let inside = path.join("Contents").join("MacOS");
    let named = inside.join(path.file_stem().unwrap_or_default());
    let first = || std::fs::read_dir(&inside).ok()?.flatten().map(|f| f.path()).next();
    if named.is_file() { named } else { first().unwrap_or(path.into()) }
}

/// channels of a port with the sound in them
pub type Port = Vec<Box<[f32; CHUNK]>>;

/// The sound of a chunk into the main port. One with one channel gets `side` of it, or both added up.
pub fn put_in(ports: &mut [Port], chunk: &Chunk, side: Option<usize>) {
    let Some(main) = ports.first_mut() else { return };
    let mono = main.len() == 1;
    for (c, to) in main.iter_mut().enumerate() {
        to.iter_mut().zip(chunk).for_each(|(to, v)| {
            *to = match side {
                None if mono => (v[0] + v[1]) * 0.5,
                Some(s) if mono => v[s],
                _ => v.get(c).copied().unwrap_or(0.0),
            }
        });
    }
}
/// and back. Without a port the sound stays as it is.
pub fn take_out(ports: &[Port], chunk: &mut Chunk, side: Option<usize>) {
    let Some(main) = ports.first().filter(|m| !m.is_empty()) else { return };
    let mono = main.len() == 1;
    for (i, v) in chunk.iter_mut().enumerate() {
        // nobody wants to hear what comes after one that is no number
        let clean = |x: f32| if x.is_finite() { x.clamp(-64.0, 64.0) } else { 0.0 };
        match side {
            Some(s) if mono => v[s] = clean(main[0][i]),
            _ => *v = [clean(main[0][i]), clean(main[mono as usize ^ 1][i])],
        }
    }
}
/// Where the channels of all ports are, as both standards want it.
pub fn places(ports: &mut [Vec<Port>; 2]) -> [Vec<Vec<*mut f32>>; 2] {
    ports.each_mut().map(|p| p.iter_mut().map(|c| c.iter_mut().map(|c| c.as_mut_ptr()).collect()).collect())
}

/// bytes in a line: how many, and base64 filled up with zeros
pub fn packed(bytes: &[u8]) -> String {
    let mut whole = bytes.to_vec();
    whole.resize(bytes.len().next_multiple_of(3), 0);
    // stays English
    format!("{}:{}", bytes.len(), to_base64(&whole))
}
pub fn unpacked(text: &str) -> Option<Vec<u8>> {
    let (len, data) = text.split_once(':')?;
    let mut bytes = from_base64(data)?;
    let len = len.parse().ok().filter(|l| *l <= bytes.len())?;
    bytes.truncate(len);
    Some(bytes)
}
