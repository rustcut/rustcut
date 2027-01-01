//! What is in the file of a video without decoding it: where each packet of its picture lies and when it is shown.
use super::nal::{Codec, Sets};
use crate::lock::Mutex;
use crate::media::{cache_dir, cache_grew, ffmpeg, inside, open, tool, within};
use serde_json::Value;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, SystemTime};

pub struct Packet {
    /// in `Listed::tick`s, None for one that is decoded and never shown
    pub at: Option<i64>,
    pub key: bool,
    pos: u64,
    pub size: u32,
}

/// The picture of a file. Packets lie in the order a decoder wants them, pictures count in the order they are seen.
pub struct Listed {
    pub packets: Vec<Packet>,
    /// the packet of each picture
    pub shown: Vec<u32>,
    /// the picture of each packet, `NEVER` for one that is not shown
    pub nth: Vec<u32>,
    /// seconds
    pub tick: f64,
    /// our 0 in its clock, in seconds, see `Inside`
    pub zero: f64,
    pub codec: String,
    pub profile: String,
    pub pixels: String,
    pub size: (u32, u32),
    /// bits a second of its picture
    pub rate: u64,
    /// how many pictures a decoder keeps
    pub refs: u32,
    /// what has to be the same in all files of one film, as ffprobe says it
    pub look: Vec<(&'static str, String)>,
    /// the front of an MP4 with its first packet
    pub moov: Vec<u8>,
    /// for H.264 and HEVC
    pub sets: Option<Sets>,
    /// where the packets are read from, its own path or a copy in the cache
    data: PathBuf,
    /// Matroska says where the block of a packet begins, and has a few bytes in front of the data there
    blocks: bool,
}

impl Packet {
    /// its part of the whole file
    pub fn of<'a>(&self, file: &'a [u8]) -> Option<&'a [u8]> {
        file.get(self.pos as usize..)?.get(..self.size as usize)
    }
}

pub const NEVER: u32 = u32::MAX;
/// Colours, in the words that ffmpeg takes too.
pub const COLOURS: [(&str, &str); 4] = [
    ("color_range", "-color_range"),
    ("color_space", "-colorspace"),
    ("color_transfer", "-color_trc"),
    ("color_primaries", "-color_primaries"),
];

type Known = HashMap<PathBuf, (Option<SystemTime>, Arc<Listed>)>;
static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Default::default);

fn changed(path: &Path) -> Option<SystemTime> {
    path.metadata().and_then(|m| m.modified()).ok()
}

/// Everything about one file, remembered. Slow: some kinds of files have to be read to their end for it.
pub fn listed(path: &Path, stop: &AtomicBool) -> Result<Arc<Listed>, String> {
    let now = changed(path);
    if let Some(l) = KNOWN.lock().unwrap().get(path).filter(|l| l.0 == now && l.1.data.exists()) {
        return Ok(l.1.clone());
    }
    let l = Arc::new(look(path, stop)?);
    KNOWN.lock().unwrap().insert(path.into(), (now, l.clone()));
    Ok(l)
}

fn asked(path: &Path) -> Result<Value, String> {
    let mut c = tool("ffprobe");
    c.args(["-v", "quiet", "-of", "json", "-show_format", "-show_streams", "-select_streams", "V:0"]);
    open(&mut c, path);
    let out = within(c, Duration::from_secs(60)).map_err(|e| e.to_string())?;
    serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())
}

/// The same, and nothing is remembered.
pub fn look(path: &Path, stop: &AtomicBool) -> Result<Listed, String> {
    let unfit = || t!("This kind of file can't be taken apart. MP4, MOV, MKV and TS can.").to_string();
    let j = asked(path)?;
    let format = j["format"]["format_name"].as_str().unwrap_or("").to_string();
    let v = &j["streams"][0];
    let own = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let (codec, blocks) = (own("codec_name"), format.contains("matroska"));
    let stream = format == "mpegts";
    if !(blocks || stream && Codec::of(&codec).is_some() || format.contains("mp4")) {
        return Err(unfit());
    }
    let (mut packets, tick) = (packets(path, stop)?, ticks(&own("time_base")).ok_or_else(unfit)?);
    let mut data = path.to_path_buf();
    if stream {
        data = in_one_piece(path, stop)?;
        let whole = self::packets(&data, stop)?;
        if whole.len() != packets.len() {
            let _ = std::fs::remove_file(&data);
            return Err(unfit());
        }
        packets.iter_mut().zip(whole).for_each(|(a, b)| (a.pos, a.size) = (b.pos, b.size));
    }
    let mut shown: Vec<u32> = (0..packets.len() as u32).filter(|i| packets[*i as usize].at.is_some()).collect();
    shown.sort_by_key(|i| packets[*i as usize].at);
    let mut nth = vec![NEVER; packets.len()];
    shown.iter().enumerate().for_each(|(n, i)| nth[*i as usize] = n as u32);
    let moov = front(&data, &codec)?;
    let sets = match Codec::of(&codec) {
        Some(c) => Some(super::film::settings(&moov, c.atom()).and_then(|a| Sets::read(c, a).ok()).ok_or_else(unfit)?),
        None => None,
    };
    let turned = v["side_data_list"].as_array().into_iter().flatten().map(|d| d["displaymatrix"].as_str().unwrap_or("")).collect();
    let same = ["codec_name", "pix_fmt", "sample_aspect_ratio"].into_iter().chain(COLOURS.map(|c| c.0));
    let same = same.map(|k| (k, own(k))).chain([("rotation", turned)]).collect();
    let side = |k: &str| v[k].as_u64().unwrap_or(0) as u32;
    let bytes: u64 = packets.iter().map(|p| p.size as u64).sum();
    let at = |i: Option<&u32>| i.and_then(|i| packets[*i as usize].at).unwrap_or(0) as f64 * tick;
    let long = at(shown.last()) - at(shown.first());
    Ok(Listed {
        rate: if long > 0.0 { (bytes as f64 * 8.0 / long) as u64 } else { 0 },
        shown,
        nth,
        packets,
        tick,
        zero: inside(path).video,
        profile: own("profile"),
        pixels: own("pix_fmt"),
        size: (side("width"), side("height")),
        refs: side("refs"),
        look: same,
        codec,
        moov,
        sets,
        data,
        blocks,
    })
}

fn ticks(base: &str) -> Option<f64> {
    let (a, b) = base.split_once('/')?;
    Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok().filter(|b| *b > 0.0)?)
}

pub fn packets(path: &Path, stop: &AtomicBool) -> Result<Vec<Packet>, String> {
    let mut c = tool("ffprobe");
    c.args(["-v", "quiet", "-select_streams", "V:0", "-show_entries", "packet=pts,size,pos,flags", "-of", "csv=p=0"]);
    open(&mut c, path);
    let mut child = c.stdout(Stdio::piped()).spawn().map_err(|e| crate::media::no_start("ffprobe", e))?;
    let mut all = vec![];
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        if stop.load(Relaxed) {
            let _ = child.kill();
            break;
        }
        let line = line.map_err(|e| e.to_string())?;
        let [at, size, pos, flags, ..] = line.split(',').collect::<Vec<_>>()[..] else { continue };
        let at = match at.parse() {
            _ if flags.contains('D') => None,
            Ok(at) => Some(at),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(t!("Its pictures don't say when they are shown.").into());
            }
        };
        all.push(Packet { at, key: flags.contains('K'), pos: pos.parse().unwrap_or(0), size: size.parse().unwrap_or(0) });
    }
    let _ = child.wait();
    if stop.load(Relaxed) {
        return Err(crate::export::CANCELLED.into());
    }
    Ok(all)
}

/// A transport stream has its pictures in crumbs. In the cache they lie in one piece each.
fn in_one_piece(path: &Path, stop: &AtomicBool) -> Result<PathBuf, String> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    (path, changed(path), "packets").hash(&mut h);
    let to = cache_dir().join(format!("{:016x}.mp4", h.finish()));
    if to.exists() {
        return Ok(to);
    }
    let part = to.with_extension(format!("{}.part", std::process::id()));
    let mut c = ffmpeg();
    open(&mut c, path);
    c.args(["-map", "0:V:0", "-c", "copy", "-f", "mp4"]).arg(&part);
    let mut child = c.spawn().map_err(|e| crate::media::no_start("ffmpeg", e))?;
    let done = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(s) => break s.success(),
            None if stop.load(Relaxed) => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    if !done || std::fs::rename(&part, &to).is_err() {
        let _ = std::fs::remove_file(&part);
        return Err(t!("It could not be read to the end.").into());
    }
    cache_grew();
    Ok(to)
}

/// What ffmpeg writes at the front of an MP4 with this picture: size, colours, rotation and settings in words that players know.
fn front(path: &Path, codec: &str) -> Result<Vec<u8>, String> {
    static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let to = std::env::temp_dir().join(format!("rustcut-front-{}-{}", std::process::id(), COUNT.fetch_add(1, Relaxed)));
    let mut c = ffmpeg();
    open(&mut c, path);
    c.args(["-map", "0:V:0", "-c", "copy", "-frames:v", "1"]);
    if codec == "hevc" {
        c.args(["-tag:v", "hvc1"]);
    }
    c.args(["-f", if super::EDITING.contains(&codec) { "mov" } else { "mp4" }]).arg(&to);
    let out = within(c, Duration::from_secs(60)).map_err(|e| crate::media::no_start("ffmpeg", e))?;
    let all = std::fs::read(&to).unwrap_or_default();
    let _ = std::fs::remove_file(&to);
    let moov = super::film::atom(&all, &[b"moov"]).filter(|_| out.status.success());
    Ok(moov.ok_or_else(|| tf!("{codec} can't be copied.", codec = codec.to_uppercase()))?.to_vec())
}

impl Listed {
    /// one of `look`
    pub fn says(&self, what: &str) -> &str {
        self.look.iter().find(|x| x.0 == what).map_or("", |x| &x.1)
    }
    /// seconds from our 0 to where a picture is shown
    pub fn time(&self, picture: usize) -> f64 {
        self.packets[self.shown[picture] as usize].at.unwrap_or(0) as f64 * self.tick - self.zero
    }
    /// The picture one sees at this second. One that comes a millisecond later counts, as in `Spec`.
    pub fn picture_at(&self, t: f64) -> usize {
        let t = t + 0.001 + 1e-7;
        let after = self.shown.partition_point(|i| self.packets[*i as usize].at.unwrap_or(0) as f64 * self.tick - self.zero <= t);
        after.saturating_sub(1)
    }
    pub fn open(&self) -> Result<File, String> {
        File::open(&self.data).map_err(|e| crate::model::plain(&e))
    }
    pub fn read(&self, f: &mut File, packet: usize) -> Result<Vec<u8>, String> {
        let p = &self.packets[packet];
        let mut read = |from: u64, n: usize| {
            let mut all = vec![0; n];
            f.seek(SeekFrom::Start(from)).and_then(|_| f.read_exact(&mut all)).map_err(|e| crate::model::plain(&e))?;
            Ok::<_, String>(all)
        };
        let mut pos = p.pos;
        if self.blocks {
            // the number of the track, two bytes of time, then how many packets are in it: more than one is for sound
            let head = read(pos, 12)?;
            let n = head[0].leading_zeros() as usize + 1;
            if head.get(n + 2).is_none_or(|b| b & 6 != 0) {
                return Err(t!("This kind of file can't be taken apart. MP4, MOV, MKV and TS can.").into());
            }
            pos += n as u64 + 3;
        }
        read(pos, p.size as usize)
    }
    /// Can a film begin with this packet?
    pub fn starts(&self, f: &mut File, packet: usize) -> bool {
        let (p, sets) = (&self.packets[packet], self.sets.as_ref());
        let good = |s: &Sets| self.read(f, packet).is_ok_and(|d| Codec::of(&self.codec).is_some_and(|c| c.starts(&d, s.len)));
        p.key && p.at.is_some() && sets.is_none_or(good)
    }
}
