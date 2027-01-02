//! What a file with a program in it says about itself. Folders with VST2 plugins are full of other files, and opening one of them
//! would run whatever is in it. So the names it offers are looked up first, without running anything.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Is {
    /// a plugin, or something only the system can tell more about
    Fine,
    /// a plugin for a 32 bit program
    Bits32,
    Other,
}

/// What a VST2 plugin offers, the second one until 2006.
const NAMES: [&[u8]; 2] = [b"VSTPluginMain", b"main"];
/// no table of names is longer
const MOST: u64 = 64 << 20;
/// Windows opens nothing with more parts or names, and a damaged file must not keep anybody busy.
const SECTIONS: u64 = 96;
const EXPORTS: u64 = 65_535;

/// `vst2`: only one that offers these names is a plugin. The others are known by their ending already.
pub fn look(path: &Path, vst2: bool) -> Is {
    let Ok(f) = File::open(path) else { return Is::Fine };
    let f = Bytes(f);
    let found = match f.at(0, 4).as_deref() {
        Some([b'M', b'Z', ..]) => windows(&f, vst2),
        Some(b"\x7fELF") => linux(&f, vst2),
        // a Mac has bundles, and there the ending says enough
        _ if cfg!(target_os = "macos") => return Is::Fine,
        _ => None,
    };
    match found {
        Some((_, false)) | None if vst2 => Is::Other,
        Some((true, _)) => Is::Bits32,
        _ => Is::Fine,
    }
}

struct Bytes(File);
impl Bytes {
    /// None when there is less in the file
    fn at(&self, from: u64, n: u64) -> Option<Vec<u8>> {
        if n > MOST {
            return None;
        }
        let mut f = &self.0;
        f.seek(SeekFrom::Start(from)).ok()?;
        let mut all = vec![];
        f.take(n).read_to_end(&mut all).ok()?;
        (all.len() as u64 == n).then_some(all)
    }
}
/// `n` bytes as a number, the lowest first
fn number(b: &[u8], at: usize, n: usize) -> Option<u64> {
    Some(b.get(at..at.checked_add(n)?)?.iter().rev().fold(0, |v, b| v << 8 | *b as u64))
}
fn is_wanted(names: &[u8], at: usize) -> bool {
    names.get(at..).is_some_and(|n| NAMES.iter().any(|w| n.strip_prefix(*w).is_some_and(|rest| rest.first() == Some(&0))))
}

/// whether it is for 32 bit, and whether it offers one of the names
fn windows(f: &Bytes, names: bool) -> Option<(bool, bool)> {
    let start = number(&f.at(0x3c, 4)?, 0, 4)?;
    let head = f.at(start, 24)?;
    if !head.starts_with(b"PE\0\0") {
        return None;
    }
    let (sections, more) = (number(&head, 6, 2)?, number(&head, 20, 2)?);
    let old = number(&head, 4, 2)? == 0x14c;
    if !names {
        return Some((old, true));
    }
    if sections > SECTIONS {
        return None;
    }
    let more_at = start + 24;
    let options = f.at(more_at, more)?;
    let wide = number(&options, 0, 2)? == 0x20b;
    let exports = number(&options, if wide { 112 } else { 96 }, 4)?;
    let sections = f.at(more_at + more, sections * 40)?;
    // where something lies in the file that is at this place in memory
    let place = |rva: u64| {
        sections.as_chunks::<40>().0.iter().find_map(|s| {
            let [size, at, raw, from] = [8, 12, 16, 20].map(|i| number(s, i, 4).unwrap_or(0));
            (at..at + size.max(raw)).contains(&rva).then(|| from + (rva - at))
        })
    };
    if exports == 0 {
        return Some((old, false));
    }
    let table = f.at(place(exports)?, 40)?;
    let count = number(&table, 24, 4)?;
    if count > EXPORTS {
        return None;
    }
    let all = f.at(place(number(&table, 32, 4)?)?, count * 4)?;
    let offers = |rva: &[u8; 4]| {
        let mut name = place(u32::from_le_bytes(*rva) as u64).and_then(|p| f.at(p, 14)).unwrap_or_default();
        name.push(0);
        is_wanted(&name, 0)
    };
    Some((old, all.as_chunks::<4>().0.iter().any(offers)))
}

/// the same for Linux
fn linux(f: &Bytes, names: bool) -> Option<(bool, bool)> {
    let head = f.at(0, 52)?;
    let old = head[4] == 1;
    if !names {
        return Some((old, true));
    }
    let head = if old { head } else { f.at(0, 64)? };
    // where numbers are in the head, in a section and in a name, and how long they are
    let (word, at, size, [kind, from, len, link], sym) =
        if old { (4, 0x20, 0x2e, [4, 0x10, 0x14, 0x18], 16) } else { (8, 0x28, 0x3a, [4, 0x18, 0x20, 0x28], 24) };
    let (one, count) = (number(&head, size, 2)?, number(&head, size + 2, 2)?);
    let sections = f.at(number(&head, at, word)?, one * count)?;
    if one == 0 {
        return None;
    }
    let section = |i: usize| sections.chunks_exact(one as usize).nth(i);
    let whole = |s: &[u8]| f.at(number(s, from, word)?, number(s, len, word)?);
    const NAMES_IT_OFFERS: u64 = 11;
    let table = (0..count as usize).filter_map(section).find(|s| number(s, kind, 4) == Some(NAMES_IT_OFFERS))?;
    let texts = whole(section(number(table, link, 4)? as usize)?)?;
    let offers = |s: &[u8]| {
        // 0 is a name it asks others for
        let own = number(s, if old { 14 } else { 6 }, 2) != Some(0);
        own && is_wanted(&texts, number(s, 0, 4).unwrap_or(u64::MAX) as usize)
    };
    Some((old, whole(table)?.chunks_exact(sym).any(offers)))
}

#[cfg(feature = "testing")]
pub mod tests {
    use super::*;

    /// a .dll with these names in it and nothing else
    pub fn dll(wide: bool, names: &[&str]) -> Vec<u8> {
        let mut b = vec![0u8; 0x400];
        let mut put = |at: usize, v: &[u8]| b[at..at + v.len()].copy_from_slice(v);
        put(0, b"MZ");
        put(0x3c, &64u32.to_le_bytes());
        put(64, b"PE\0\0");
        put(68, &(if wide { 0x8664u16 } else { 0x14c }).to_le_bytes());
        put(70, &1u16.to_le_bytes());
        put(84, &240u16.to_le_bytes());
        put(88, &(if wide { 0x20bu16 } else { 0x10b }).to_le_bytes());
        put(88 + if wide { 112 } else { 96 }, &0x1000u32.to_le_bytes());
        let section = 88 + 240;
        [(8, 0x200u32), (12, 0x1000), (16, 0x200), (20, 0x200)].iter().for_each(|(i, v)| put(section + i, &v.to_le_bytes()));
        put(0x200 + 24, &(names.len() as u32).to_le_bytes());
        put(0x200 + 32, &0x1028u32.to_le_bytes());
        let mut at = 0x80;
        for (i, n) in names.iter().enumerate() {
            put(0x228 + i * 4, &(0x1000 + at as u32).to_le_bytes());
            put(0x200 + at, n.as_bytes());
            at += n.len() + 1;
        }
        b
    }

    #[test]
    fn a_file_says_whether_it_is_a_plugin_before_it_is_opened() {
        let d = crate::media::tests::dir("headers");
        let is = |bytes: &[u8], vst2| {
            std::fs::write(d.join("a.dll"), bytes).unwrap();
            look(&d.join("a.dll"), vst2)
        };
        assert_eq!(is(&dll(true, &["Other", "VSTPluginMain"]), true), Is::Fine);
        assert_eq!(is(&dll(true, &["main"]), true), Is::Fine);
        assert_eq!(is(&dll(false, &["VSTPluginMain"]), true), Is::Bits32);
        assert_eq!(is(&dll(false, &["VSTPluginMainX", "mainly", "domain"]), true), Is::Other);
        assert_eq!(is(&dll(true, &[]), true), Is::Other);
        assert_eq!(is(b"just some words", true), if cfg!(target_os = "macos") { Is::Fine } else { Is::Other });
        // the others only have to be for this kind of program
        assert_eq!((is(&dll(true, &[]), false), is(&dll(false, &[]), false)), (Is::Fine, Is::Bits32));
        // a damaged one takes no time
        let mut many = dll(true, &["Other"]);
        many[0x200 + 24..0x200 + 28].copy_from_slice(&0x00ff_ffffu32.to_le_bytes());
        many.resize(80 << 20, 0);
        std::fs::write(d.join("a.dll"), &many).unwrap();
        let begin = std::time::Instant::now();
        assert_eq!(look(&d.join("a.dll"), true), Is::Other);
        assert!(begin.elapsed() < std::time::Duration::from_secs(2), "{:?}", begin.elapsed());
        // whatever a file says, nothing is read that is not there
        let good = dll(true, &["VSTPluginMain"]);
        for i in 0..good.len().min(0x240) {
            for v in [0, 0x7f, 0xff] {
                let mut b = good.clone();
                b[i] = v;
                is(&b, true);
            }
        }
        (0..good.len()).step_by(7).for_each(|n| _ = is(&good[..n], true));
        crate::media::tests::clear(&d);
        #[cfg(target_os = "linux")]
        {
            // this program has a main, but offers it to nobody
            assert_eq!(look(&std::env::current_exe().unwrap(), true), Is::Other);
            assert_eq!(look(&std::env::current_exe().unwrap(), false), Is::Fine);
        }
    }
}
