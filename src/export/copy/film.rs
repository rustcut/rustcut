//! An MP4 with only a picture, made of packets that are there already. ffmpeg puts the sound beside it afterwards: given the pieces
//! themselves it would guess when their pictures are shown.
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

/// what is in the atom at the end of this way
pub fn atom<'a>(mut data: &'a [u8], way: &[&[u8; 4]]) -> Option<&'a [u8]> {
    let Some((first, rest)) = way.split_first() else { return Some(data) };
    while data.len() >= 8 {
        let n = u32::from_be_bytes(data[..4].try_into().unwrap()) as usize;
        let (head, n) = match n {
            0 => (8, data.len()),
            1 => (16, u64::from_be_bytes(data.get(8..16)?.try_into().unwrap()) as usize),
            n => (8, n),
        };
        let all = data.get(head..n)?;
        if data[4..8] == first[..] {
            return atom(all, rest);
        }
        data = &data[n..];
    }
    None
}

fn boxed(name: &[u8; 4], parts: &[&[u8]]) -> Vec<u8> {
    let n = 8 + parts.iter().map(|p| p.len()).sum::<usize>();
    [&(n as u32).to_be_bytes()[..], name].into_iter().chain(parts.iter().copied()).collect::<Vec<_>>().concat()
}

/// how the picture of a film is coded: its size, colours and settings
pub fn entry(moov: &[u8]) -> Option<&[u8]> {
    atom(moov, &[b"trak", b"mdia", b"minf", b"stbl", b"stsd"])?.get(8..)
}

/// in front of the atoms in there, with its own head
const ENTRY: usize = 86;

pub fn settings<'a>(moov: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    atom(entry(moov)?.get(ENTRY..)?, &[name])
}

/// The same with other settings, and without Dolby Vision, which the pieces that are encoded anew do not have.
fn changed(moov: &[u8], new: Option<(&[u8; 4], Vec<u8>)>) -> Option<Vec<u8>> {
    let old = entry(moov)?;
    let Some((name, new)) = new else { return Some(old.to_vec()) };
    let (head, mut data) = old.split_at_checked(ENTRY)?;
    let mut all = vec![head[8..].to_vec()];
    while data.len() >= 8 {
        let n = u32::from_be_bytes(data[..4].try_into().unwrap()) as usize;
        let one = data.get(..n).filter(|_| n >= 8)?;
        match &one[4..8] {
            x if x == name => all.push(boxed(name, &[&new])),
            b"dvcC" | b"dvvC" | b"dvwC" => {}
            _ => all.push(one.to_vec()),
        }
        data = &data[n..];
    }
    Some(boxed(old[4..8].try_into().unwrap(), &[&all.concat()]))
}

#[derive(Clone, Copy, Debug)]
pub struct Sample {
    from: u64,
    size: u32,
    pub key: bool,
    /// when it is shown
    pub at: i64,
}

pub struct Film {
    out: BufWriter<File>,
    at: u64,
}

/// where the packets begin, behind the kind of the file
const FRONT: u64 = 28;

// stays English
impl Film {
    pub fn new(path: &Path) -> std::io::Result<Film> {
        let mut out = BufWriter::with_capacity(1 << 20, File::create(path)?);
        out.write_all(&boxed(b"ftyp", &[b"isom\0\0\x02\0isomiso2mp41"]))?;
        out.write_all(&[0, 0, 0, 1])?;
        out.write_all(b"mdat\0\0\0\0\0\0\0\0")?;
        Ok(Film { out, at: FRONT + 16 })
    }

    pub fn put(&mut self, data: &[u8], key: bool, at: i64) -> std::io::Result<Sample> {
        self.out.write_all(data)?;
        let s = Sample { from: self.at, size: data.len() as u32, key, at };
        self.at += data.len() as u64;
        Ok(s)
    }

    /// `all` in the order a decoder wants them. `rate`: how many of their ticks make a second, `end`: where the last picture ends.
    /// `moov` is the front of a film with such pictures.
    pub fn end(mut self, all: &[Sample], (rate, end): (u32, i64), moov: &[u8], sets: Option<(&[u8; 4], Vec<u8>)>) -> std::io::Result<()> {
        let odd = || std::io::Error::other("no front");
        let (kind, head) = (changed(moov, sets).ok_or_else(odd)?, atom(moov, &[b"trak", b"tkhd"]).ok_or_else(odd)?);
        let words = |all: &[u32]| all.iter().flat_map(|w| w.to_be_bytes()).collect::<Vec<u8>>();
        // the same value several times in a row is written once
        let runs = |all: &mut dyn Iterator<Item = i64>| {
            let mut runs: Vec<[u32; 2]> = vec![];
            for v in all {
                match runs.last_mut() {
                    Some([n, x]) if *x == v as i32 as u32 => *n += 1,
                    _ => runs.push([1, v as i32 as u32]),
                }
            }
            words(&[&[runs.len() as u32][..], runs.as_flattened()].concat())
        };
        let mut shown: Vec<i64> = all.iter().map(|s| s.at).collect();
        shown.sort();
        let next = shown.iter().skip(1).chain([&end]);
        let long = runs(&mut next.zip(&shown).map(|(b, a)| b - a));
        // Each is decoded at the time the one in its place is shown. How much later it is shown itself may be below zero, which
        // ffmpeg evens out.
        let later = runs(&mut all.iter().zip(&shown).map(|(s, t)| s.at - t));
        let n = all.len() as u32;
        let sizes = words(&[&[0, 0, n][..], &all.iter().map(|s| s.size).collect::<Vec<_>>()].concat());
        let keys: Vec<u32> = all.iter().zip(1..).filter(|s| s.0.key).map(|s| s.1).collect();
        let places: Vec<u8> = all.iter().flat_map(|s| s.from.to_be_bytes()).collect();
        let table = boxed(
            b"stbl",
            &[
                &boxed(b"stsd", &[&words(&[0, 1]), &kind]),
                &boxed(b"stts", &[&words(&[0]), &long]),
                &boxed(b"ctts", &[&words(&[1 << 24]), &later]),
                &boxed(b"stss", &[&words(&[0, keys.len() as u32]), &words(&keys)]),
                &boxed(b"stsc", &[&words(&[0, 1, 1, 1, 1])]),
                &boxed(b"stsz", &[&sizes]),
                &boxed(b"co64", &[&words(&[0, n]), &places]),
            ],
        );
        let info = boxed(b"dinf", &[&boxed(b"dref", &[&words(&[0, 1]), &boxed(b"url ", &[&words(&[1])])])]);
        let media = boxed(b"minf", &[&boxed(b"vmhd", &[&words(&[1, 0, 0])]), &info, &table]);
        let wide = |x: i64| (x as u64).to_be_bytes();
        let times = [&words(&[1 << 24, 0, 0, 0, 0, rate])[..], &wide(end)].concat();
        let media = boxed(
            b"mdia",
            &[
                &boxed(b"mdhd", &[&times, &words(&[0x55c4 << 16])]),
                &boxed(b"hdlr", &[&words(&[0, 0]), b"vide", &words(&[0, 0, 0]), b"\0"]),
                &media,
            ],
        );
        // its rotation is in there
        let mut head = head.to_vec();
        head.get_mut(20..24).ok_or_else(odd)?.copy_from_slice(&((end * 1000 / rate as i64) as u32).to_be_bytes());
        let straight = words(&[1 << 16, 0, 0, 0, 1 << 16, 0, 0, 0, 1 << 30]);
        let whole = words(&[0, 0, 0, 1000, (end * 1000 / rate as i64) as u32, 1 << 16, 1 << 24, 0, 0]);
        let whole = boxed(b"mvhd", &[&whole, &straight, &[0; 24], &words(&[2])]);
        self.out.write_all(&boxed(b"moov", &[&whole, &boxed(b"trak", &[&boxed(b"tkhd", &[&head]), &media])]))?;
        self.out.seek(SeekFrom::Start(FRONT + 8))?;
        self.out.write_all(&(self.at - FRONT).to_be_bytes())?;
        self.out.flush()
    }
}
