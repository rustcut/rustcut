//! Lottie animations: a .json, the same packed as .lottie (zip) or as .tgs, a sticker of Telegram (gzip). ffmpeg does not know them, so
//! `Stream` and the small pictures ask here. They come from strangers: everything has a limit, and what is broken is left out.
mod draw;
mod read;
#[cfg(test)]
mod tests;
mod value;

use crate::lock::Mutex;
use crate::model::*;
use miniz_oxide::inflate::decompress_to_vec_with_limit;
use read::Lottie;
use serde_json::Value;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::SystemTime;

/// bytes, of the text and of each picture beside it
const MOST: usize = 32 << 20;
/// so many of them stay read
const KEPT: usize = 16;

pub(super) fn is_lottie(path: &Path) -> bool {
    path.extension().is_some_and(|e| ["json", "lottie", "tgs"].iter().any(|k| e.eq_ignore_ascii_case(k)))
}

impl super::Spec {
    pub(super) fn is_lottie(&self) -> bool {
        self.vcodec == LOTTIE
    }
}

/// when the file was written, when somebody last asked, and what is in it
type Seen = HashMap<PathBuf, (Option<SystemTime>, u64, Arc<Lottie>)>;

fn load(path: &Path) -> Option<Arc<Lottie>> {
    static SEEN: LazyLock<Mutex<Seen>> = LazyLock::new(Default::default);
    static ASKED: AtomicU64 = AtomicU64::new(0);
    let written = path.metadata().and_then(|m| m.modified()).ok();
    let asked = ASKED.fetch_add(1, Ordering::Relaxed);
    if let Some(s) = SEEN.lock().unwrap().get_mut(path).filter(|s| s.0 == written) {
        s.1 = asked;
        return Some(s.2.clone());
    }
    let film = Arc::new(parse(&small_file(path)?, &|name| beside(path, name))?);
    let mut seen = SEEN.lock().unwrap();
    seen.insert(path.into(), (written, asked, film.clone()));
    let oldest = seen.iter().min_by_key(|s| s.1.1).map(|s| s.0.clone());
    if let Some(old) = oldest.filter(|_| seen.len() > KEPT) {
        seen.remove(&old);
    }
    Some(film)
}

fn small_file(path: &Path) -> Option<Vec<u8>> {
    let mut bytes = vec![];
    std::fs::File::open(path).ok()?.take(MOST as u64 + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= MOST).then_some(bytes)
}

/// A picture in the folder of the file or below it, nothing from elsewhere.
fn beside(path: &Path, name: &str) -> Option<Vec<u8>> {
    let inside = Path::new(name).components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    small_file(&path.parent()?.join(name)).filter(|_| inside)
}

fn parse(bytes: &[u8], file: &dyn Fn(&str) -> Option<Vec<u8>>) -> Option<Lottie> {
    let text = |bytes: &[u8]| serde_json::from_slice::<Value>(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).ok();
    if bytes.starts_with(&[0x1f, 0x8b, 8]) {
        return read::read(&text(&gzip(bytes)?)?, file);
    }
    if !bytes.starts_with(b"PK") {
        return read::read(&text(bytes)?, file);
    }
    let zip = Zip(bytes);
    let about = zip.file(|n| n == "manifest.json").and_then(|b| text(&b)).unwrap_or_default();
    let first = about["animations"][0]["id"].as_str().unwrap_or("");
    let one = zip.file(|n| n == format!("animations/{first}.json") || n == format!("a/{first}.json"));
    let film = one.or_else(|| zip.file(|n| (n.starts_with("animations/") || n.starts_with("a/")) && n.ends_with(".json")))?;
    let last = |n: &str| n.rsplit('/').next().unwrap_or("").to_string();
    read::read(&text(&film)?, &|name| zip.file(|n| (n.starts_with("images/") || n.starts_with("i/")) && last(n) == last(name)))
}

fn gzip(bytes: &[u8]) -> Option<Vec<u8>> {
    let flags = *bytes.get(3)?;
    let mut at = 10;
    if flags & 4 > 0 {
        at += 2 + u16::from_le_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]) as usize;
    }
    // a name and a remark, each ends with a zero
    for _ in 0..(flags >> 3 & 1) + (flags >> 4 & 1) {
        at += bytes.get(at..)?.iter().position(|b| *b == 0)? + 1;
    }
    at += (flags & 2) as usize;
    decompress_to_vec_with_limit(bytes.get(at..)?, MOST).ok()
}

pub(super) struct Zip<'a>(pub &'a [u8]);

impl<'a> Zip<'a> {
    fn number(&self, at: usize, bytes: usize) -> Option<usize> {
        let all = self.0.get(at..at.checked_add(bytes)?)?;
        Some(all.iter().rev().fold(0, |n, b| n << 8 | *b as usize))
    }

    /// The first file with such a name, unpacked.
    fn file(&self, name: impl Fn(&str) -> bool) -> Option<Vec<u8>> {
        match self.find(name)? {
            (0, data) => Some(data.to_vec()),
            (8, data) => decompress_to_vec_with_limit(data, MOST).ok(),
            _ => None,
        }
    }

    /// How it is packed, 0 for not at all, and its bytes.
    pub fn find(&self, name: impl Fn(&str) -> bool) -> Option<(usize, &'a [u8])> {
        // the list stands at the end, a remark may come behind it
        let low = self.0.len().saturating_sub(65557);
        let end = low + self.0[low..].windows(4).rposition(|w| w == b"PK\x05\x06")?;
        let (many, mut at) = (self.number(end + 10, 2)?, self.number(end + 16, 4)?);
        for _ in 0..many {
            let (own, more, remark) = (self.number(at + 28, 2)?, self.number(at + 30, 2)?, self.number(at + 32, 2)?);
            if std::str::from_utf8(self.0.get(at + 46..at + 46 + own)?).is_ok_and(&name) {
                let (how, size, head) = (self.number(at + 10, 2)?, self.number(at + 20, 4)?, self.number(at + 42, 4)?);
                let from = head + 30 + self.number(head + 26, 2)? + self.number(head + 28, 2)?;
                return Some((how, self.0.get(from..from + size)?));
            }
            at += 46 + own + more + remark;
        }
        None
    }
}

pub(super) fn probe_lottie(path: &Path, name: String) -> Result<Media, String> {
    let film = load(path).ok_or_else(|| tf!("{name}: this is not a Lottie animation, or it is damaged"))?;
    let still = film.frames <= 1.0;
    Ok(Media {
        path: path.into(),
        name,
        dur: if still { 0.0 } else { (film.frames as f64 / film.fps as f64).min(MOST_SECONDS) },
        w: film.w.round() as u32,
        h: film.h.round() as u32,
        fps: film.fps as f64,
        video: true,
        still,
        loops: !still,
        alpha: true,
        matrix: "bt709".into(),
        vcodec: LOTTIE.into(),
        ..Default::default()
    })
}

/// What a file has in it and we do not draw, in English. Reads the file when nobody did lately.
pub fn lottie_lacks(m: &Media) -> Vec<&'static str> {
    load(&m.path).filter(|_| m.is_lottie()).map_or(vec![], |f| f.lacks.iter().copied().collect())
}

pub(super) fn lottie_pictures(m: &Media, size: (u32, u32), times: impl IntoIterator<Item = f64>) -> Vec<Vec<u8>> {
    let mut all = vec![];
    draw_lottie(&m.path, size, times, &mut |f| {
        all.push(f);
        true
    });
    all
}

/// The pictures of these seconds as rgba, one after the other for as long as `out` wants more. False when the file can not be read.
pub(super) fn draw_lottie(
    path: &Path,
    (w, h): (u32, u32),
    times: impl IntoIterator<Item = f64>,
    out: &mut dyn FnMut(Vec<u8>) -> bool,
) -> bool {
    let Some(film) = load(path) else { return false };
    // a time that was worked out may lie a little before the frame it means
    let frame = |secs: f64| ((secs * film.fps as f64 * 1000.0).round() / 1000.0).rem_euclid(film.frames as f64) as f32;
    times.into_iter().all(|t| out(draw::draw(&film, frame(t), w as usize, h as usize)));
    true
}
