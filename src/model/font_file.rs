//! Fonts from files: those somebody added, which lie in the folder of ui/fonts.rs, and those that came with a project. The
//! renderer of texts puts them beside the fonts of the system, and a project takes the ones it uses along in its file.
use crate::lock::{Mutex, caught};
use crate::model::*;
use cosmic_text::fontdb::{Database, Source};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

/// How large such a file may be, fonts with all signs of Chinese have 20 MB. All that a project takes along has no more either,
/// as it is written every few seconds.
pub const FONT_BYTES: usize = 32 << 20;
/// Pictures instead of outlines. They can say they are any size, and are made whole before anybody can look.
const PICTURES: [&[u8]; 5] = [b"CBDT", b"EBDT", b"sbix", b"SVG ", b"COLR"];

#[derive(Clone, Debug)]
pub struct FontFile {
    /// what texts call it, more than one for a collection
    pub names: Vec<String>,
    pub bytes: Arc<Vec<u8>>,
    /// whether its maker lets it be passed on in a document that others can change
    pub travels: bool,
    /// None: it came with a project
    pub path: Option<PathBuf>,
    /// as it goes into projects
    text: OnceLock<Arc<str>>,
}

static ALL: Mutex<Vec<FontFile>> = Mutex::new(Vec::new());
static CHANGES: AtomicUsize = AtomicUsize::new(0);

/// Another number whenever a font came or went, for whoever keeps pictures of texts.
pub fn font_files_changed() -> usize {
    CHANGES.load(Ordering::Relaxed)
}
pub fn font_files() -> Vec<FontFile> {
    ALL.lock().unwrap().clone()
}

fn word(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_be_bytes(b.get(at..at.checked_add(2)?)?.try_into().ok()?) as usize)
}
fn long(b: &[u8], at: usize) -> Option<usize> {
    Some(word(b, at)? << 16 | word(b, at.checked_add(2)?)?)
}
/// where the tables of the font that begins at `at` are
fn tables(b: &[u8], at: usize) -> Option<Vec<(&[u8], usize)>> {
    (0..word(b, at + 4)?).map(|i| at + 12 + i * 16).map(|t| Some((b.get(t..t + 4)?, long(b, t + 8)?))).collect()
}

/// Can the font of this number in a file be of any weight by itself?
pub fn varies(b: &[u8], index: u32) -> bool {
    let at = if b.starts_with(b"ttcf") { long(b, 12 + index as usize * 4) } else { Some(0) };
    at.and_then(|at| tables(b, at)).is_some_and(|all| all.iter().any(|t| t.0 == b"fvar"))
}

/// The least strict of the bits in fsType counts: 8 may be passed on in documents that are changed, 2 not at all and 4 only to
/// be looked at. None of them is everything. 0x200 allows no outlines.
fn may_travel(kind: usize) -> bool {
    kind & 0x200 == 0 && (kind & 8 != 0 || kind & 6 == 0)
}

/// Look into a font, which may come from a stranger. Not for the ui thread when it is large.
pub fn read_font(bytes: Vec<u8>) -> Result<FontFile, String> {
    if bytes.len() > FONT_BYTES {
        return Err(t!("the file is too large").into());
    }
    let not = || t!("this is not a font rustcut can read, it takes .ttf, .otf and .ttc").to_string();
    let parts = match bytes.get(..4) {
        Some([0, 1, 0, 0] | b"OTTO" | b"true") => vec![0],
        // a file can say it has billions of them
        Some(b"ttcf") => (0..long(&bytes, 8).filter(|n| *n <= 64).ok_or_else(not)?).filter_map(|i| long(&bytes, 12 + i * 4)).collect(),
        _ => return Err(not()),
    };
    let mut travels = true;
    for at in parts {
        let tables = tables(&bytes, at).ok_or_else(not)?;
        if tables.iter().any(|t| PICTURES.contains(&t.0)) {
            return Err(t!("fonts with coloured letters can't be used from a file").into());
        }
        // everything in it is divided by this, the numbers are those of the format
        let units = tables.iter().find(|t| t.0 == b"head").and_then(|t| word(&bytes, t.1.checked_add(18)?));
        if !units.is_some_and(|u| (16..=16384).contains(&u)) {
            return Err(not());
        }
        let kind = tables.iter().find(|t| t.0 == b"OS/2").and_then(|t| word(&bytes, t.1.checked_add(8)?));
        travels &= kind.is_some_and(may_travel);
    }
    let bytes = Arc::new(bytes);
    let names = caught(|| {
        let mut db = Database::new();
        db.load_font_source(Source::Binary(bytes.clone()));
        let names = db.faces().filter_map(|f| Some(f.families.first()?.0.clone()));
        names.filter(|n| !n.trim().is_empty() && n.len() <= 200 && n != EMOJI).collect::<BTreeSet<_>>()
    });
    let names: Vec<String> = names.unwrap_or_default().into_iter().collect();
    if names.is_empty() {
        return Err(not());
    }
    Ok(FontFile { names, bytes, travels, path: None, text: OnceLock::new() })
}

/// One from the folder. It counts more than one with the same name that came with a project.
pub fn add_font(font: FontFile, path: &Path) {
    let mut all = ALL.lock().unwrap();
    all.retain(|f| f.path.as_deref() != Some(path) && (f.path.is_some() || !f.names.iter().any(|n| font.names.contains(n))));
    all.push(FontFile { path: Some(path.into()), ..font });
    CHANGES.fetch_add(1, Ordering::Relaxed);
}

pub fn remove_font(path: &Path) {
    ALL.lock().unwrap().retain(|f| f.path.as_deref() != Some(path));
    CHANGES.fetch_add(1, Ordering::Relaxed);
}

/// What came with a project stays until the program ends. The first one with a name counts.
fn bring(texts: &[Arc<str>]) {
    let mut room = FONT_BYTES;
    for text in texts {
        if text.len() > room / 3 * 4 || ALL.lock().unwrap().iter().any(|f| f.text.get().is_some_and(|t| t == text)) {
            continue;
        }
        room -= text.len() / 4 * 3;
        let Some(Ok(font)) = from_base64(text).map(read_font) else { continue };
        let mut all = ALL.lock().unwrap();
        if !font.names.iter().all(|n| all.iter().any(|f| f.names.contains(n))) {
            all.push(FontFile { text: text.clone().into(), ..font });
            CHANGES.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl FontFile {
    fn text(&self) -> Arc<str> {
        let whole = || [&self.bytes[..], &[0, 0][..(3 - self.bytes.len() % 3) % 3]].concat();
        self.text.get_or_init(|| to_base64(&whole()).into()).clone()
    }
}

impl Project {
    /// the fonts its texts ask for by name
    pub fn font_names(&self) -> BTreeSet<&str> {
        let texts =
            self.kept_tracks().flat_map(|t| &t.clips).filter_map(|c| if let Kind::Text(s) = &c.kind { Some(&s.font[..]) } else { None });
        texts.filter(|f| !f.is_empty() && *f != EMOJI).collect()
    }
    /// The files it takes along, for the project file: those of its fonts that are not from the system and may be passed on.
    pub(super) fn needed_fonts(&self) -> Vec<Arc<str>> {
        let names = self.font_names();
        if names.is_empty() {
            return vec![];
        }
        let mut room = FONT_BYTES;
        let mine = |f: &&FontFile| f.travels && f.names.iter().any(|n| names.contains(&n[..]));
        let fits = |f: &&FontFile| {
            let fits = f.bytes.len() <= room;
            room -= if fits { f.bytes.len() } else { 0 };
            fits
        };
        ALL.lock().unwrap().iter().filter(mine).filter(fits).map(FontFile::text).collect()
    }
    /// Those from a file go where the renderer finds them.
    pub(super) fn unpack_fonts(&mut self) {
        bring(&std::mem::take(&mut self.fonts));
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// a real font under another name, and with these bits in fsType
    pub fn font(name: &str, kind: u16) -> Vec<u8> {
        let mut b = epaint_default_fonts::UBUNTU_LIGHT.to_vec();
        let at = tables(&b, 0).unwrap().iter().find(|t| t.0 == b"OS/2").unwrap().1;
        b[at + 8..at + 10].copy_from_slice(&kind.to_be_bytes());
        assert_eq!(name.len(), 6);
        // the name stands there in one and in two bytes a letter
        let wide = |s: &str| s.bytes().flat_map(|c| [0, c]).collect::<Vec<u8>>();
        for (from, to) in [(b"Ubuntu".to_vec(), name.as_bytes().to_vec()), (wide("Ubuntu"), wide(name))] {
            for i in 0..b.len() - from.len() {
                if b[i..].starts_with(&from) {
                    b[i..i + to.len()].copy_from_slice(&to);
                }
            }
        }
        b
    }
    fn using(names: &[&str]) -> Project {
        let mut p = Project::default();
        let t = p.add_track(TrackKind::Video);
        for (i, n) in names.iter().enumerate() {
            let s = TextStyle { font: n.to_string(), ..Default::default() };
            let id = p.id();
            p.tracks[t].clips.push(Clip::new(id, Kind::Text(s), i as i64 * 10, 10));
        }
        p
    }

    #[test]
    fn a_project_takes_its_fonts_along() {
        let of = |name: &str, kind: u16| read_font(font(name, kind)).unwrap();
        assert_eq!(of("Takeme", 0).names, ["Takeme"]);
        assert_eq!([0, 4, 2, 8, 12, 0x200, 0x100].map(|k| of("Takeme", k).travels), [true, false, false, true, true, false, true]);
        add_font(of("Takeme", 8), Path::new("/fonts/a.ttf"));
        add_font(of("Stayat", 2), Path::new("/fonts/b.ttf"));
        assert_eq!(using(&["", "Arial", "Stayat"]).text().unwrap(), using(&["", "Arial", "Stayat"]).text().unwrap());
        assert!(using(&["Stayat"]).packed().fonts.is_empty());

        let p = using(&["Takeme", "Takeme", "Stayat"]);
        let text = p.text().unwrap();
        assert!(text.contains(&format!("\"version\":{DRESSED}")));
        assert_eq!(p.packed().fonts.len(), 1);
        remove_font(Path::new("/fonts/a.ttf"));
        let known = |n: &str| font_files().into_iter().find(|f| f.names == [n]);
        assert!(known("Takeme").is_none() && p.packed().fonts.is_empty());

        let before = font_files_changed();
        let q = Project::read(&text, "a").unwrap();
        assert!(q.fonts.is_empty() && font_files_changed() > before);
        let back = known("Takeme").unwrap();
        assert!(back.path.is_none() && back.bytes.starts_with(&font("Takeme", 8)));
        // and on it goes, the same to the letter
        assert_eq!(q.packed().fonts, serde_json::from_str::<Project>(&text).unwrap().fonts);
    }

    #[test]
    fn broken_fonts_are_refused_or_harmless() {
        let whole = font("Broken", 0);
        for bad in [&b""[..], b"hello, I am no font", &whole[..4], &whole[..200], b"ttcf\0\x01\0\0\xff\xff\xff\xff", b"wOF2...."] {
            assert!(read_font(bad.to_vec()).is_err());
        }
        assert!(read_font(vec![0; FONT_BYTES + 1]).unwrap_err().contains("large"));
        let mut coloured = whole.clone();
        coloured[12..16].copy_from_slice(b"CBDT");
        assert!(read_font(coloured).unwrap_err().contains("coloured"));
        // one in a project does not stop it from opening
        let mut p = using(&["Broken"]);
        p.fonts = vec!["AAEAAAAA".into(), "no base64!!!".into(), to_base64(&whole[..3000]).into()];
        assert!(p.check().is_ok() && p.fonts.is_empty());
    }
}
