//! What people share for rustcut: the list of it, and fetching one thing. The list and the files are the pages of the repository
//! github.com/rustcut/packs, packs/README.md says what may be in there. Nothing here happens by itself, somebody has opened
//! "From others" before (ui/packs.rs).
//! All of it is from strangers: an entry with anything odd in it is left out, a name is never a path, only that one address is
//! asked, and nothing is used before its sum is right.
use crate::fetch::sha256;
use crate::media::cache_dir;
use crate::model::*;
use crate::update;
use eframe::egui::IconData;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const HOME: &str = "https://rustcut.github.io/packs/";
/// what "rustcut_packs" says at the start of the list
const NEWEST: u64 = 1;
const MOST_LIST: u64 = 8 << 20;
const MOST_ITEMS: usize = 10_000;
const MOST_PICTURE: u64 = 512 << 10;
/// the longer side of the picture of a card
const SIDE: u32 = 640;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Template,
    Effect,
    Transition,
    Animation,
    Text,
    Look,
    Lut,
    Sticker,
    Sound,
}

impl Kind {
    /// its endings and the most bytes, packs/check.py has the same
    // stays English
    const fn file(self) -> (&'static [&'static str], u64) {
        match self {
            Kind::Template => (&["rustcut-template"], 50 << 20),
            Kind::Effect | Kind::Transition => (&["wgsl"], 64 << 10),
            Kind::Animation | Kind::Text | Kind::Look => (&["json"], 1 << 20),
            Kind::Lut => (&["cube"], 10 << 20),
            Kind::Sticker => (&["png", "webp", "gif"], 5 << 20),
            Kind::Sound => (&["ogg", "mp3", "wav", "flac"], 20 << 20),
        }
    }
    /// what several of them are called
    pub fn name(self) -> &'static str {
        match self {
            Kind::Template => "Templates",
            Kind::Effect => "Effects",
            Kind::Transition => "Transitions",
            Kind::Animation => "Animations",
            Kind::Text => "Text styles",
            Kind::Look => "Looks",
            Kind::Lut => "LUTs",
            Kind::Sticker => "Stickers",
            Kind::Sound => "Sounds",
        }
    }
    /// goes on the timeline as a file, so its author is named with the video
    pub fn is_media(self) -> bool {
        matches!(self, Kind::Sticker | Kind::Sound)
    }
    /// a program for the graphics card, which somebody has to allow
    pub fn runs(self) -> bool {
        matches!(self, Kind::Effect | Kind::Transition)
    }
}

/// As the list writes it, as people read it, what it asks of a video, and its version. All of them allow videos that earn money,
/// any other one keeps its thing out of the window.
// stays English
const LICENCES: [(&str, &str, Licence, &str); 4] = [
    ("CC0-1.0", "CC0", Licence::Zero, "1.0"),
    ("MIT", "MIT", Licence::Zero, ""),
    ("CC-BY-4.0", "CC BY 4.0", Licence::By, "4.0"),
    ("CC-BY-3.0", "CC BY 3.0", Licence::By, "3.0"),
];

/// one thing in the list
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Item {
    pub kind: Kind,
    /// the folder it lies in, and what its pack is called
    pub pack: String,
    pub pack_name: String,
    pub name: String,
    pub by: String,
    licence: String,
    file: String,
    pub size: u64,
    pub sha256: String,
    /// a PNG, its bytes and its sum
    picture: Option<(String, u64, String)>,
    #[serde(default)]
    pub words: String,
}

impl Item {
    /// one thing for good, also when there is a newer version of it
    pub fn key(&self) -> String {
        format!("{}/{}", self.pack, self.file)
    }
    /// its short name, and what it asks for
    pub fn licence(&self) -> (&'static str, &'static str) {
        LICENCES.iter().find(|l| l.0 == self.licence).map_or(("", ""), |l| (l.1, l.2.about()))
    }
    pub fn page(&self) -> String {
        format!("{PACKS}/tree/main/packs/{}", self.pack)
    }
    pub fn ending(&self) -> &str {
        self.file.rsplit('.').next().unwrap_or("")
    }
    /// Whose it is, for a file on the timeline.
    pub fn credit(&self) -> Option<Credit> {
        let l = LICENCES.iter().find(|l| l.0 == self.licence).filter(|_| self.kind.is_media())?;
        Some(Credit { id: 0, pack: self.key(), name: self.name.clone(), by: self.by.clone(), licence: l.2, version: l.3.into() })
    }

    fn read(pack: &Value, v: &Value) -> Option<Item> {
        let line = |v: &Value, most: usize| Some(one_line(v.as_str()?, most)).filter(|s| !s.is_empty());
        let sum = |v: &Value| v.as_str().filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())).map(str::to_lowercase);
        let size = |v: &Value, most: u64| v.as_u64().filter(|n| (1..=most).contains(n));
        let kind: Kind = serde_json::from_value(v["kind"].clone()).ok()?;
        let (endings, most) = kind.file();
        let file = v["file"].as_str().filter(|f| is_file(f, endings))?.to_string();
        // an effect or a LUT does not say in a project whose it is, so nobody could be reminded
        let good = |l: &&str| LICENCES.iter().any(|k| k.0 == *l && (k.2 == Licence::Zero || kind.is_media()));
        let licence = v["licence"].as_str().filter(good)?.to_string();
        let p = &v["picture"];
        let picture = p["file"].as_str().filter(|f| is_file(f, &["png"]));
        let picture = picture.and_then(|f| Some((f.to_string(), size(&p["size"], MOST_PICTURE)?, sum(&p["sha256"])?)));
        Some(Item {
            kind,
            pack: pack["id"].as_str().filter(|p| is_plain(p))?.into(),
            pack_name: line(&pack["name"], 60)?,
            name: line(&v["name"], 60)?,
            by: line(&v["by"], 60)?,
            licence,
            file,
            size: size(&v["size"], most)?,
            sha256: sum(&v["sha256"])?,
            picture,
            words: line(&v["words"], 200).unwrap_or_default(),
        })
    }
}

/// small letters, figures and lines: the same on every disk and in every address
fn is_plain(s: &str) -> bool {
    (1..=60).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn is_file(s: &str, endings: &[&str]) -> bool {
    s.rsplit_once('.').is_some_and(|(name, end)| is_plain(name) && endings.contains(&end))
}

fn read(list: &[u8]) -> Result<Vec<Item>, String> {
    let odd = || t!("The list can't be read. There may be a newer version of rustcut");
    let v: Value = serde_json::from_slice(list).map_err(|_| odd())?;
    if v["rustcut_packs"].as_u64().is_none_or(|n| n > NEWEST) {
        return Err(odd().into());
    }
    let packs = v["packs"].as_array().ok_or_else(odd)?;
    let all = packs.iter().flat_map(|p| p["items"].as_array().into_iter().flatten().filter_map(move |i| Item::read(p, i)));
    Ok(all.take(MOST_ITEMS).collect())
}

/// The size stands at the start of a PNG, so it is looked at before anybody makes room for it. `most` is for each side.
pub fn small_png(png: &[u8], most: u32) -> Option<IconData> {
    let side = |at: usize| Some(u32::from_be_bytes(png.get(at..at + 4)?.try_into().ok()?));
    let small = png.starts_with(b"\x89PNG") && (1..=most).contains(&side(16)?) && (1..=most).contains(&side(20)?);
    small.then(|| eframe::icon_data::from_png_bytes(png).ok())?
}

/// Who is asked.
#[derive(Clone)]
pub struct Shop {
    home: String,
}

impl Shop {
    pub fn new() -> Shop {
        // builds for development can ask a folder or a server of their own
        Shop { home: update::setting("RUSTCUT_PACKS", HOME) }
    }

    pub fn list(&self) -> Result<Vec<Item>, String> {
        // stays English
        read(&update::ask(&format!("{}index.json", self.home), "Accept: application/json", MOST_LIST).map_err(|e| words(&e))?)
    }

    /// Its file in the cache, fetched when it is not there yet. Exactly the bytes that the list promises.
    pub fn fetch(&self, item: &Item) -> Result<PathBuf, String> {
        self.cached(&item.pack, &item.file, item.size, &item.sha256)
    }
    /// The picture for its card, see `image`.
    pub fn picture(&self, item: &Item) -> Option<PathBuf> {
        let (file, size, sum) = item.picture.as_ref()?;
        self.cached(&item.pack, file, *size, sum).ok()
    }

    fn cached(&self, pack: &str, file: &str, size: u64, sum: &str) -> Result<PathBuf, String> {
        static N: AtomicUsize = AtomicUsize::new(0);
        // stays English
        let at = cache_dir().join(format!("pack-{sum}.{}", file.rsplit('.').next().unwrap_or("")));
        if is_right(&at, size, sum) {
            // the cache drops what was not used for longest
            let _ = std::fs::File::options().append(true).open(&at).and_then(|f| f.set_modified(std::time::SystemTime::now()));
            return Ok(at);
        }
        let part = at.with_extension(format!("{}-{}.part", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let r = update::get(&[(format!("{}{pack}/{file}", self.home), part.clone())], size)
            .map_err(|e| words(&e))
            .and_then(|_| if is_right(&part, size, sum) { Ok(()) } else { Err(t!(CHANGED).into()) })
            .and_then(|_| std::fs::rename(&part, &at).map_err(|e| plain(&e)));
        if r.is_err() {
            let _ = std::fs::remove_file(part);
        }
        crate::media::cache_grew();
        r.map(|_| at)
    }
}

pub fn image(picture: &Path) -> Option<IconData> {
    small_png(&std::fs::read(picture).ok()?, SIDE)
}

fn is_right(file: &Path, size: u64, sum: &str) -> bool {
    std::fs::metadata(file).is_ok_and(|m| m.len() == size) && std::fs::File::open(file).and_then(sha256).is_ok_and(|s| s == sum)
}

/// A copy in a folder, under the first name that is free. One that is there already is not copied again.
pub fn put_into(from: &Path, dir: &Path, name: &str, ending: &str) -> std::io::Result<PathBuf> {
    static N: AtomicUsize = AtomicUsize::new(0);
    std::fs::create_dir_all(dir)?;
    let dot = if ending.is_empty() { "" } else { "." };
    let of = |i: usize| dir.join(if i == 1 { format!("{name}{dot}{ending}") } else { format!("{name} {i}{dot}{ending}") });
    let (size, mut sum) = (std::fs::metadata(from)?.len(), None);
    let mut same = |p: &Path| -> std::io::Result<bool> {
        if std::fs::metadata(p)?.len() != size {
            return Ok(false);
        }
        if sum.is_none() {
            sum = Some(sha256(std::fs::File::open(from)?)?);
        }
        Ok(sum == Some(sha256(std::fs::File::open(p)?)?))
    };
    let to = (1..).map(of).find(|p| !p.exists() || same(p).unwrap_or(false)).unwrap();
    if to.exists() {
        return Ok(to);
    }
    // they can be larger than the memory, and a half one must not have the name of a whole one
    let part = dir.join(format!(".rustcut-{}-{}.part", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let copy = || {
        // `fs::copy` would take along that the file is read-only, and Windows would never delete it
        let (mut read, mut write) = (std::fs::File::open(from)?, std::fs::File::create_new(&part)?);
        std::io::copy(&mut read, &mut write)?;
        write.sync_all()?;
        drop(write);
        rename_file(&part, &to)
    };
    copy().inspect_err(|_| _ = std::fs::remove_file(&part))?;
    Ok(to)
}

const CHANGED: &str = "This has changed since the list was loaded, so it was not used. Load the list again";

/// What curl said, for people. Its own words stay out: they may have anything in them.
fn words(e: &str) -> String {
    let number = |after: &str| {
        let rest = e.split(after).nth(1)?;
        rest.trim_start().split(|c: char| !c.is_ascii_digit()).next()?.parse::<u32>().ok()
    };
    // stays English, curl does not know our language
    let said = (number("curl: ("), number("returned error:"));
    match said {
        (Some(63), _) => t!(CHANGED).into(),
        (Some(22), Some(404)) => t!("GitHub doesn't have this any more. Load the list again").into(),
        (Some(22), _) => t!("GitHub is having trouble right now. Try again later").into(),
        (Some(5 | 97), _) => t!("The proxy can't be reached. Check it in the settings, or in those of your system").into(),
        (Some(23), _) => t!("It could not be written to the disk. Is it full?").into(),
        (Some(_), _) => t!("GitHub can't be reached. Are you online? If it is blocked where you are, a proxy in the settings helps").into(),
        (None, _) => t!("GitHub could not be reached: the program curl did not start").into(),
    }
}

#[cfg(feature = "testing")]
#[path = "packs/tests.rs"]
pub mod tests;
