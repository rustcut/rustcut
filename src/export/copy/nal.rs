//! Pieces of H.264 and HEVC that were encoded apart in one film. Each piece only makes sense with the settings it was made with (its
//! parameter sets). All of them go to the front of the film, where every player looks, and get numbers of their own there. What
//! the pictures say about the numbers is changed with them, by whole bytes, so the coded picture behind it stays as it is.

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Codec {
    H264,
    Hevc,
}
use Codec::*;

type Res<T> = Result<T, &'static str>;
// stays English
const BAD: &str = "its packets are damaged";

impl Codec {
    pub fn of(name: &str) -> Option<Codec> {
        [("h264", H264), ("hevc", Hevc)].into_iter().find(|c| c.0 == name).map(|c| c.1)
    }
    /// the atom of an MP4 that holds the settings
    pub fn atom(self) -> &'static [u8; 4] {
        if self == H264 { b"avcC" } else { b"hvcC" }
    }
    fn kind(self, nal: &[u8]) -> u8 {
        if self == H264 { nal[0] & 31 } else { nal[0] >> 1 & 63 }
    }
    fn head(self) -> usize {
        if self == H264 { 1 } else { 2 }
    }
    /// VPS, SPS and PPS
    fn sets(self) -> &'static [u8] {
        if self == H264 { &[7, 8] } else { &[32, 33, 34] }
    }
    fn is_slice(self, kind: u8) -> bool {
        if self == H264 { matches!(kind, 1 | 5) } else { kind < 32 }
    }
    /// the parts of a packet, each has its length in front
    fn split(self, mut packet: &[u8], len: usize) -> Res<Vec<&[u8]>> {
        let mut all = vec![];
        while !packet.is_empty() {
            let (n, rest) = packet.split_at_checked(len).ok_or(BAD)?;
            let n = n.iter().fold(0, |n, b| n << 8 | *b as usize);
            let (nal, rest) = rest.split_at_checked(n).ok_or(BAD)?;
            if n >= self.head() {
                all.push(nal);
            }
            packet = rest;
        }
        Ok(all)
    }
    /// Can a film begin with this packet? One that is called a key frame may still need what came before it.
    pub fn starts(self, packet: &[u8], len: usize) -> bool {
        let Ok(nals) = self.split(packet, len) else { return false };
        let first = nals.iter().map(|n| self.kind(n)).find(|k| self.is_slice(*k));
        first.is_some_and(|k| if self == H264 { k == 5 } else { (16..=21).contains(&k) })
    }
}

struct Bits<'a>(&'a [u8], usize);

impl Bits<'_> {
    fn take(&mut self, n: usize) -> Res<usize> {
        let mut v = 0;
        for _ in 0..n {
            v = v << 1 | (*self.0.get(self.1 / 8).ok_or(BAD)? >> (7 - self.1 % 8) & 1) as usize;
            self.1 += 1;
        }
        Ok(v)
    }
    /// a number that is the longer the larger it is, as both codecs write them
    fn number(&mut self) -> Res<usize> {
        let mut zeros = 0;
        while self.take(1)? == 0 {
            zeros += 1;
            if zeros > 20 {
                return Err(BAD);
            }
        }
        Ok((1 << zeros) - 1 + self.take(zeros)?)
    }
}

fn digits(v: usize) -> usize {
    2 * (v + 1).ilog2() as usize + 1
}

/// `data` with other bits instead of those from `from` to `to`. What comes after them moves along.
fn put(data: &[u8], (from, to): (usize, usize), (value, n): (usize, usize)) -> Vec<u8> {
    let bit = |i: usize| data[i / 8] >> (7 - i % 8) & 1;
    let whole = (to.div_ceil(8) * 8).min(data.len() * 8);
    let shifts = (n + from) % 8 != to % 8;
    let end = if shifts { data.len() * 8 } else { whole };
    let bits = (0..from).map(bit).chain((0..n).rev().map(|i| (value >> i & 1) as u8)).chain((to..end).map(bit));
    let mut out = Vec::with_capacity(data.len() + n / 8 + 1);
    for (i, b) in bits.enumerate() {
        if i % 8 == 0 {
            out.push(0);
        }
        *out.last_mut().unwrap() |= b << (7 - i % 8);
    }
    if !shifts {
        out.extend(&data[whole / 8..]);
    } else {
        // what was filled up at the end is no part of it, the last bit is always a one
        out.truncate(out.iter().rposition(|b| *b != 0).map_or(0, |i| i + 1));
    }
    out
}

/// without the bytes that keep a start code from showing up inside
fn bare(nal: &[u8]) -> Vec<u8> {
    let (mut out, mut zeros) = (Vec::with_capacity(nal.len()), 0);
    for b in nal {
        if zeros >= 2 && *b == 3 {
            zeros = 0;
            continue;
        }
        zeros = if *b == 0 { zeros + 1 } else { 0 };
        out.push(*b);
    }
    out
}

fn dressed(data: &[u8]) -> Vec<u8> {
    let (mut out, mut zeros) = (Vec::with_capacity(data.len() + data.len() / 64), 0);
    for b in data {
        if zeros == 2 && *b <= 3 {
            out.push(3);
            zeros = 0;
        }
        zeros = if *b == 0 { zeros + 1 } else { 0 };
        out.push(*b);
    }
    if zeros > 0 {
        out.push(3);
    }
    out
}

/// The settings of one encoder run, as they stand in the atom of an MP4.
#[derive(Clone, PartialEq, Debug)]
pub struct Sets {
    codec: Codec,
    atom: Vec<u8>,
    nals: Vec<Vec<u8>>,
    /// how many bytes say how long a part of a packet is
    pub len: usize,
}

impl Sets {
    pub fn read(codec: Codec, atom: &[u8]) -> Res<Sets> {
        let mut nals = vec![];
        let mut at = if codec == H264 { 5 } else { 22 };
        let byte = |at: usize| atom.get(at).map(|b| *b as usize).ok_or(BAD);
        let mut some = |at: &mut usize, n: usize| -> Res<()> {
            for _ in 0..n {
                let len = byte(*at)? << 8 | byte(*at + 1)?;
                nals.push(atom.get(*at + 2..*at + 2 + len).filter(|n| n.len() > 2).ok_or(BAD)?.to_vec());
                *at += 2 + len;
            }
            Ok(())
        };
        if codec == H264 {
            for mask in [31, 255] {
                let n = byte(at)? & mask;
                at += 1;
                some(&mut at, n)?;
            }
        } else {
            let arrays = byte(at)?;
            at += 1;
            for _ in 0..arrays {
                let n = byte(at + 1)? << 8 | byte(at + 2)?;
                at += 3;
                some(&mut at, n)?;
            }
            nals.retain(|n| codec.sets().contains(&codec.kind(n)));
        }
        let len = (byte(if codec == H264 { 4 } else { 21 })? & 3) + 1;
        Ok(Sets { codec, atom: atom.to_vec(), nals, len })
    }
}

/// All settings in a film, each encoder run with numbers that no other has.
pub struct Mix {
    codec: Codec,
    runs: Vec<Run>,
}

struct Run {
    sets: Sets,
    /// old and new numbers of its VPS and SPS
    vps: Vec<(usize, usize)>,
    sps: Vec<(usize, usize)>,
}

/// The new number of a PPS in run `n`. It is always eight bits longer than the old one, so nothing behind it has to be shifted
/// within its bytes.
fn pps(old: usize, n: usize) -> usize {
    if n == 0 { old } else { (old + 1 << 4 | n) - 1 }
}

// stays English, what goes wrong here is for a bug report
impl Mix {
    pub fn new(codec: Codec) -> Mix {
        Mix { codec, runs: vec![] }
    }

    /// The number of this run, the first one keeps everything as it is.
    pub fn add(&mut self, sets: &Sets) -> Res<usize> {
        if let Some(n) = self.runs.iter().position(|r| r.sets.nals == sets.nals && r.sets.len == sets.len) {
            return Ok(n);
        }
        let n = self.runs.len();
        let mut run = Run { sets: sets.clone(), vps: vec![], sps: vec![] };
        let hevc = self.codec == Hevc;
        for nal in &sets.nals {
            let data = bare(nal);
            let (kind, mut b) = (self.codec.kind(nal), Bits(&data, self.codec.head() * 8));
            let (old, vps) = match kind {
                32 if hevc => (b.take(4)?, true),
                33 if hevc => (sps_at(&mut b)?.2, false),
                7 if !hevc => {
                    b.take(24)?;
                    (b.number()?, false)
                }
                _ => {
                    let old = b.number()?;
                    if old > 14 || pps(old, n) > if hevc { 63 } else { 255 } {
                        return Err("its settings have numbers that are too high");
                    }
                    continue;
                }
            };
            let of = |r: &Run| if vps { r.vps.clone() } else { r.sps.clone() };
            let taken: Vec<usize> = self.runs.iter().chain([&run]).flat_map(of).map(|x| x.1).collect();
            let new = if n == 0 { Some(old) } else { (0..if hevc { 16 } else { 32 }).find(|i| !taken.contains(i)) };
            let new = new.filter(|_| n < 16).ok_or("too many different settings")?;
            if vps { &mut run.vps } else { &mut run.sps }.push((old, new));
        }
        self.runs.push(run);
        Ok(n)
    }

    /// A packet as it stands in the film. `first`: a piece begins with it, and nothing of it needs what was there before.
    pub fn fit(&self, packet: &[u8], n: usize, first: bool) -> Res<Vec<u8>> {
        let run = &self.runs[n];
        let mut out = Vec::with_capacity(packet.len() + 64);
        for nal in self.codec.split(packet, run.sets.len)? {
            let kind = self.codec.kind(nal);
            let new = if self.codec.sets().contains(&kind) {
                // some cameras change them on the way, and keep the number
                if !run.sets.nals.iter().any(|s| s == nal) && !run.sets.nals.iter().any(|s| bare(s) == bare(nal)) {
                    return Err("its settings change on the way");
                }
                continue;
            } else {
                self.renumbered(nal, run, n)?
            };
            let Some(mut new) = new else { continue };
            if first && self.codec == Hevc && self.codec.is_slice(kind) {
                // "nothing that is shown before me follows", or the decoder waits for pictures that were left out
                let kind = if matches!(kind, 19 | 20) { 20 } else { 18 };
                new[0] = new[0] & 0x81 | kind << 1;
            }
            out.extend((new.len() as u32).to_be_bytes());
            out.extend(new);
        }
        Ok(out)
    }

    fn renumbered(&self, nal: &[u8], run: &Run, n: usize) -> Res<Option<Vec<u8>>> {
        let (kind, head) = (self.codec.kind(nal), self.codec.head());
        if n == 0 {
            return Ok(Some(nal.to_vec()));
        }
        let hevc = self.codec == Hevc;
        let data = if self.codec.sets().contains(&kind) || self.codec.is_slice(kind) || matches!((hevc, kind), (false, 6) | (true, 39)) {
            bare(nal)
        } else if !hevc && matches!(kind, 2..=4 | 19..=21) {
            return Err("it has more than one picture at a time");
        } else {
            return Ok(Some(nal.to_vec()));
        };
        if hevc && ((data[0] & 1) as usize) << 5 | data[1] as usize >> 3 != 0 {
            return Err("it has more than one picture at a time");
        }
        let mut b = Bits(&data, head * 8);
        let new = |of: &[(usize, usize)], old: usize| of.iter().find(|x| x.0 == old).map(|x| x.1).ok_or(BAD);
        let code = |v: usize| (v + 1, digits(v));
        Ok(Some(dressed(&match (hevc, kind) {
            (true, 32) => {
                let v = new(&run.vps, b.take(4)?)?;
                put(&data, (16, 20), (v, 4))
            }
            (true, 33) => {
                let (vps, at, sps) = sps_at(&mut b)?;
                let data = put(&data, (at, b.1), code(new(&run.sps, sps)?));
                put(&data, (16, 20), (new(&run.vps, vps)?, 4))
            }
            (false, 7) => {
                b.take(24)?;
                let (at, old) = (b.1, b.number()?);
                put(&data, (at, b.1), code(new(&run.sps, old)?))
            }
            (true, 34) | (false, 8) => {
                let (at, old) = (b.1, b.number()?);
                let (mid, sps) = (b.1, b.number()?);
                let data = put(&data, (mid, b.1), code(new(&run.sps, sps)?));
                put(&data, (at, mid), code(pps(old, n)))
            }
            (true, 39) | (false, 6) => match notes(&data, head) {
                Some(data) => data,
                None => return Ok(None),
            },
            _ => {
                if hevc {
                    b.take(if (16..24).contains(&kind) { 2 } else { 1 })?;
                } else {
                    (b.number()?, b.number()?);
                }
                let (at, old) = (b.1, b.number()?);
                put(&data, (at, b.1), code(pps(old, n)))
            }
        })))
    }

    /// The atom with the settings of all runs, for the front of the film.
    pub fn atom(&self) -> Res<Vec<u8>> {
        let of = |kind: u8| -> Res<Vec<Vec<u8>>> {
            let all = self.runs.iter().enumerate();
            let all = all.flat_map(|(n, r)| r.sets.nals.iter().filter(|s| self.codec.kind(s) == kind).map(move |s| (n, r, s)));
            all.map(|(n, r, s)| self.renumbered(s, r, n)?.ok_or(BAD)).collect()
        };
        let put = |out: &mut Vec<u8>, all: &[Vec<u8>]| {
            for s in all {
                out.extend((s.len() as u16).to_be_bytes());
                out.extend(s);
            }
        };
        let first = &self.runs.first().ok_or(BAD)?.sets.atom;
        let most = |at: usize| self.runs.iter().map(|r| r.sets.atom[at]).max().unwrap_or(0);
        if self.codec == H264 {
            let (sps, pps) = (of(7)?, of(8)?);
            if sps.len() > 31 || pps.len() > 255 {
                return Err("too many different settings");
            }
            // the highest profile and level of them
            let top = self.runs.iter().map(|r| &r.sets.atom).max_by_key(|a| a[1]).unwrap_or(first);
            let mut out = vec![1, top[1], top[2], most(3), 0xff, 0xe0 | sps.len() as u8];
            put(&mut out, &sps);
            out.push(pps.len() as u8);
            put(&mut out, &pps);
            // colours and bits, which a high profile says once more at the end
            let sets = &self.runs.iter().find(|r| &r.sets.atom == top).ok_or(BAD)?.sets;
            let end = 7 + sets.nals.iter().map(|n| n.len() + 2).sum::<usize>();
            out.extend(top.get(end..).filter(|e| e.len() >= 4 && e[3] == 0).map_or(&[][..], |e| &e[..4]));
            return Ok(out);
        }
        let mut out = first.get(..22).ok_or(BAD)?.to_vec();
        out[12] = most(12);
        out[21] |= 3;
        out.push(3);
        for kind in self.codec.sets() {
            let all = of(*kind)?;
            out.extend([0x80 | kind, (all.len() >> 8) as u8, all.len() as u8]);
            put(&mut out, &all);
        }
        Ok(out)
    }
}

/// the VPS an HEVC SPS belongs to, where its own number stands, and that number
fn sps_at(b: &mut Bits) -> Res<(usize, usize, usize)> {
    let (vps, layers) = (b.take(4)?, b.take(3)?);
    b.take(1)?;
    b.1 += 96;
    if layers > 0 {
        let own: Vec<_> = (0..8).map(|_| Ok((b.take(1)?, b.take(1)?))).collect::<Res<_>>()?;
        b.1 += own[..layers.min(8)].iter().map(|(p, l)| p * 88 + l * 8).sum::<usize>();
    }
    let at = b.1;
    Ok((vps, at, b.number()?))
}

/// Notes for the decoder without those that name an SPS by its number. They only matter for the speed of a transmission.
fn notes(data: &[u8], head: usize) -> Option<Vec<u8>> {
    let mut out = data[..head].to_vec();
    let mut at = head;
    while data.len() > at + 2 {
        let from = at;
        let mut read = || {
            let mut v = 0;
            while data.get(at) == Some(&255) {
                (v, at) = (v + 255, at + 1);
            }
            v += *data.get(at)? as usize;
            at += 1;
            Some(v)
        };
        let (kind, len) = (read()?, read()?);
        at += len;
        if kind != 0 && (head == 1 || kind != 129) {
            out.extend(data.get(from..at)?);
        }
    }
    out.push(0x80);
    (out.len() > head + 1).then_some(out)
}
