use crate::audio::bank::Seat;
use crate::audio::repair::repair;
use crate::audio::{Bands, Frame, Heard, Mixer, bands};
use crate::lock::Mutex;
use crate::media::{cache_dir, cache_grew, ffmpeg, free_space, inside, no_start, open};
use crate::model::*;
use crate::plugins;
use memmap2::{Mmap, MmapMut};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// A decoded sound: 48 kHz, 32 bit float, mapped from a cache file so length does not cost memory. What was recorded louder than
/// 0 dB is above 1 and comes back when somebody turns it down.
pub struct Pcm {
    map: Mmap,
    /// samples of all channels together
    count: usize,
    pub channels: usize,
    /// loudest sample of every 10 ms, 1 is 0 dB
    pub peaks: Vec<f32>,
    bands: OnceLock<Bands>,
    looking: AtomicBool,
    looked: AtomicUsize,
    /// Why a plugin is not heard in the mix of this timeline. Only a whole one is found in the cache again.
    pub lacks: Option<String>,
    path: PathBuf,
    /// a shared lock on the cache file tells every rustcut that it is in use
    _file: std::fs::File,
}

pub const PEAK: i64 = SR / 100;
/// The end of a cache file: samples, then their peaks, then how many samples there are, then this. Another number for another format.
const WHOLE: u64 = u64::from_le_bytes(*b"rcsound1");
const END: usize = 16;

fn top(v: &[f32]) -> f32 {
    v.iter().fold(0.0, |a, v| a.max(v.abs()))
}

impl Pcm {
    pub(super) fn load(path: &Path, channels: usize) -> std::io::Result<Pcm> {
        // Windows only lets a writable file get a new date
        let f = std::fs::File::options().read(true).write(true).open(path).or_else(|_| std::fs::File::open(path))?;
        // without it another rustcut may delete the file, what is mapped stays readable all the same
        let _ = f.try_lock_shared();
        // SAFETY: nobody writes into a finished file of the cache, a new one is renamed into its place, and cleaning only takes its
        // name away. Another program that cut it short would end us with SIGBUS, that is the price for hours of sound without memory.
        let map = unsafe { Mmap::map(&f)? };
        let damaged = || std::io::Error::from(std::io::ErrorKind::InvalidData);
        let (count, peaks) = read_end(&map, channels).ok_or_else(damaged)?;
        let _ = f.set_modified(std::time::SystemTime::now()); // the cache drops what was not used for longest
        let (bands, looking, looked) = (OnceLock::new(), AtomicBool::new(false), AtomicUsize::new(0));
        Ok(Pcm { map, count, channels, peaks, bands, looking, looked, lacks: None, path: path.into(), _file: f })
    }
    pub(super) fn path(&self) -> &Path {
        &self.path
    }
    /// nobody will ask for this one again
    pub fn forget(&self) {
        let _ = std::fs::remove_file(&self.path);
    }
    pub fn samples(&self) -> &[Frame] {
        let all = self.all();
        bytemuck::cast_slice(&all[..all.len() / 2 * 2])
    }
    /// channel after channel, moment after moment
    pub fn all(&self) -> &[f32] {
        bytemuck::cast_slice(&self.map[..self.count * 4])
    }
    /// the highest of these peaks
    pub fn loudest(&self, r: std::ops::Range<usize>) -> f32 {
        let end = r.end.min(self.peaks.len());
        top(&self.peaks[r.start.min(end)..end])
    }
    /// how much of its spectrum is made, 0 to 1
    pub fn looked(&self) -> f32 {
        self.looked.load(Ordering::Relaxed) as f32 / self.peaks.len().max(1) as f32
    }
    /// its spectrum over time. Without `wait` it is made in the background, and there is none until then
    pub fn bands(self: &Arc<Self>, wait: bool) -> Option<&Bands> {
        if wait {
            return Some(self.bands.get_or_init(|| bands(self.samples(), &self.looked)));
        }
        if self.bands.get().is_none() && !self.looking.swap(true, Ordering::Relaxed) {
            let me = self.clone();
            std::thread::spawn(move || _ = me.bands(true));
        }
        self.bands.get()
    }
}

/// How many samples there are and their peaks. None when the file is not whole. A disk that fails can give back anything, so some
/// of the peaks are counted anew.
fn read_end(all: &[u8], channels: usize) -> Option<(usize, Vec<f32>)> {
    let end = all.len().checked_sub(END)?;
    let [count, whole]: [u64; 2] = bytemuck::pod_read_unaligned(&all[end..]);
    let (count, block) = (usize::try_from(count).ok()?, PEAK as usize * channels);
    let from = count.checked_mul(4).filter(|_| whole == WHOLE)?;
    if from.checked_add(count.div_ceil(block) * 4)? != end {
        return None;
    }
    let peaks: Vec<f32> = bytemuck::pod_collect_to_vec(&all[from..end]);
    let samples: &[f32] = bytemuck::cast_slice(&all[..from]);
    let right = |k: usize| top(&samples[k * block..((k + 1) * block).min(count)]) == peaks[k];
    let some = (0..16).map(|i| i * peaks.len() / 16).chain(peaks.len().checked_sub(1)).filter(|k| *k < peaks.len());
    some.into_iter().all(right).then_some((count, peaks))
}

/// Make a cache file of raw samples: nothing in it that is no number or beyond all measure, and its end.
/// Hold what it gives until the file is loaded: its lock keeps everybody from cleaning it away before that.
fn finish(part: &Path, channels: usize) -> std::io::Result<std::fs::File> {
    /// 60 dB more than a file without float can hold
    const MOST: f32 = 1000.0;
    // not for appending: Windows does not map such a file for writing
    let mut f = std::fs::File::options().read(true).write(true).open(part)?;
    let (mut peaks, mut count) = (vec![], 0);
    if f.metadata()?.len() >= 4 {
        // SAFETY: nobody else knows this file before it gets its name
        let mut map = unsafe { MmapMut::map_mut(&f)? };
        count = map.len() / 4;
        for v in bytemuck::cast_slice_mut::<u8, f32>(&mut map[..count * 4]).chunks_mut(PEAK as usize * channels) {
            // written only where it must be, or all of the file would go to the disk twice
            v.iter_mut().filter(|v| v.is_nan() || v.abs() > MOST).for_each(|v| *v = if v.is_nan() { 0.0 } else { v.clamp(-MOST, MOST) });
            peaks.push(top(v));
        }
    }
    std::io::Seek::seek(&mut f, std::io::SeekFrom::Start(count as u64 * 4))?;
    let end = [count as u64, WHOLE];
    std::io::Write::write_all(&mut f, &[bytemuck::cast_slice(&peaks), bytemuck::bytes_of(&end)].concat())?;
    // a power cut must not leave a file that has its name and no sound
    f.sync_all()?;
    let _ = f.try_lock_shared();
    Ok(f)
}

/// The sound of a file, decoded and repaired. Every step is a file in the cache.
pub fn decode(path: &Path, how: Heard, channels: u8, repairs: &[Repair]) -> Result<Pcm, String> {
    let of = stamp(path)?;
    if how.repairs != 0 {
        return repaired((path, &[of]), how, channels, repairs, &|| decode(path, Heard { repairs: 0, ..how }, channels, &[]));
    }
    cached((path, &[of]), how, channels, |part, count| {
        // the clock of the file, not of this sound, which may start later than the picture
        let mut af = format!("asetpts=PTS-({:.6})/TB,aresample=48000:async=1:first_pts=0:rematrix_maxval=1", inside(path).video);
        if channels == 1 {
            // ffmpeg would make it 3 dB quieter on its way to two speakers
            af += ",pan=stereo|c0=c0|c1=c0";
        } else if count == 2 {
            // Here and not by -ac: for float that one puts six speakers into two without making them quieter, 7.6 dB louder than before
            af += ",aformat=channel_layouts=stereo";
        }
        room_for(part, inside(path).dur, count)?;
        let sound = format!("0:a:{}", how.sound);
        let mut c = ffmpeg();
        c.arg("-copyts");
        open(&mut c, path);
        convert(c.args(["-map", &sound]), &af, count, part).map(|()| None)
    })
}

/// The mix of a timeline that lies in another one. `path` says what is heard in there, `q` is that timeline.
pub(super) fn mixed(seat: &Seat, q: &Project, path: &Path, how: Heard, channels: u8, repairs: &[Repair]) -> Result<Pcm, String> {
    let files: Vec<Stamp> = q.media.iter().filter(|m| !m.is_line()).filter_map(|m| stamp(&m.path).ok()).collect();
    let plain = Heard { repairs: 0, ..how };
    if how.repairs != 0 {
        return repaired((path, &files), how, channels, repairs, &|| mixed(seat, q, path, plain, channels, &[]));
    }
    cached((path, &files), how, channels, |part, count| {
        // A file that is missing is silent, the others are heard as on the timeline. An export says so before it begins.
        let mut q = q.clone();
        let gone: Vec<Id> = q.media.iter().filter(|m| !m.is_line() && !m.path.exists()).map(|m| m.id).collect();
        let clips = q.tracks.iter_mut().flat_map(|t| &mut t.clips);
        clips.filter(|c| c.media().is_some_and(|m| gone.contains(&m))).for_each(|c| c.muted = true);
        let all = seat.aside(|| seat.bank.wait_all(&q, &AtomicBool::new(false)))?;
        let mut lacks = all.iter().find_map(|p| p.lacks.clone());
        let say = |e: std::io::Error| crate::model::plain(&e);
        // 60 s after the last heard sound, so echoes can end
        let heard = q.tracks.iter().filter(|t| q.hears(t)).flat_map(|t| &t.clips).filter(|c| q.sounds(c)).map(|c| c.end()).max();
        let end = q.fps.sample(q.length()).min(q.fps.sample(heard.unwrap_or(0)) + 60 * SR);
        if end > 24 * 3600 * SR {
            return Err(t!("this timeline is longer than a day").into());
        }
        room_for(part, end as f64 / SR as f64, count)?;
        let _until = plugins::until(Some(seat.bank.stop()));
        let mut lost = |p: &Plugin, state: Option<u64>, why: String, asks: bool| {
            if !seat.bank.exports() && !asks {
                plugins::does_not_work(p, state, why.clone());
            }
            _ = lacks.get_or_insert(why);
        };
        for (p, state, no) in plugins::settle(&mut q, (0, i64::MAX / 4), true) {
            lost(&p, state, no.says(p.of.name), no == plugins::No::Stranger);
        }
        // one that fails on the way is left out from the beginning
        while let Err((p, why)) = mix_into(&q, seat, part, end, count).map_err(say)? {
            let mut state = None;
            q.each_heard_plugin((0, i64::MAX / 4), |e, _| {
                if e.plugin().is_some_and(|o| o.of == p.of) {
                    state = state.or(e.state.as_ref().map(PluginState::id));
                    e.off = true;
                }
            });
            lost(&p, state, why, false);
        }
        Ok(lacks)
    })
}

/// Writes the whole mix. The inner error is a plugin that failed, and why.
fn mix_into(q: &Project, seat: &Seat, part: &Path, end: i64, count: usize) -> std::io::Result<Result<(), (Plugin, String)>> {
    let mut f = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(part)?);
    let mut mixer = Mixer::new(None);
    let mut block = vec![0f32; SR as usize / 2 * count];
    _ = plugins::failed();
    for at in (0..end).step_by(SR as usize / 2) {
        if plugins::stopped() {
            return Err(std::io::ErrorKind::Interrupted.into());
        }
        let now = &mut block[..(end - at).min(SR / 2) as usize * count];
        mixer.mix_to(q, &seat.bank, at, 1, now, count);
        if let Some(f) = plugins::which_failed() {
            return Ok(Err(f));
        }
        std::io::Write::write_all(&mut f, bytemuck::cast_slice(now))?;
    }
    // it asks its plugins once more
    drop(mixer);
    std::io::Write::flush(&mut f)?;
    Ok(plugins::which_failed().map_or(Ok(()), Err))
}

/// files that are being made, and how large they will be
static GROWING: Mutex<Vec<(PathBuf, u64)>> = Mutex::new(vec![]);

/// An error when the disk would be full after this file and those that are being made beside it: whatever else runs on this
/// computer needs some of it too.
pub(super) fn room_for(part: &Path, secs: f64, channels: usize) -> Result<(), String> {
    let needs = ((secs * SR as f64) as u64).saturating_mul(4 * channels as u64);
    let mut growing = GROWING.lock().unwrap();
    if !fits(free_space(&cache_dir()).unwrap_or(u64::MAX), needs, &growing) {
        return Err(tf!("the disk does not have enough room, this sound needs {} MB", needs.div_ceil(1 << 20)));
    }
    growing.push((part.into(), needs));
    Ok(())
}
fn fits(free: u64, needs: u64, growing: &[(PathBuf, u64)]) -> bool {
    const SPARE: u64 = 300 << 20;
    let still = |(part, all): &(PathBuf, u64)| all.saturating_sub(part.metadata().map_or(0, |m| m.len()));
    growing.iter().map(still).fold(needs.saturating_add(SPARE), u64::saturating_add) <= free
}

/// when a file was made and how long it is
pub(super) type Stamp = (u64, Option<std::time::SystemTime>);

fn stamp(path: &Path) -> Result<Stamp, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    Ok((meta.len(), meta.modified().ok()))
}

/// A sound from the cache, `make` writes its samples when it is missing. It says what is missing in them, see `Pcm::lacks`.
pub(super) fn cached(
    of: (&Path, &[Stamp]),
    how: Heard,
    channels: u8,
    make: impl FnOnce(&Path, usize) -> Result<Option<String>, String>,
) -> Result<Pcm, String> {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    // it changes when sounds are decoded in another way, or timelines are mixed in another way
    let way = if of.0.starts_with(TIMELINE) { 4 } else { 3 };
    match of.1 {
        [(len, when)] => (way, of.0, len, when, how, channels).hash(&mut h),
        all => (way, of.0, all, how, channels).hash(&mut h),
    }
    let file = cache_dir().join(format!("{:016x}.sound", h.finish()));
    let count = channels.max(2) as usize;
    if let Ok(p) = Pcm::load(&file, count) {
        return Ok(p);
    }
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let part = file.with_extension(format!("{}-{}.part", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let made = make(&part, count);
    GROWING.lock().unwrap().retain(|g| g.0 != part);
    let mut file = file;
    let made = made.and_then(|lacks| {
        let held = finish(&part, count).map_err(|e| plain(&e))?;
        if lacks.is_some() {
            file = part.with_extension("sound"); // a name of its own, so nobody takes it for the whole one
        }
        std::fs::rename(&part, &file).map_err(|e| e.to_string()).map(|_| (held, lacks))
    });
    let (_held, lacks) = match made {
        Ok(f) => f,
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            // Windows does not replace the one that somebody else has made and opened meanwhile, it is just as good
            return Pcm::load(&file, count).map_err(|_| e);
        }
    };
    let pcm = Pcm::load(&file, count).map(|p| Pcm { lacks, ..p }).map_err(|e| e.to_string());
    cache_grew();
    pcm
}

fn repaired(
    of: (&Path, &[Stamp]),
    how: Heard,
    channels: u8,
    repairs: &[Repair],
    whole: &dyn Fn() -> Result<Pcm, String>,
) -> Result<Pcm, String> {
    cached(of, how, channels, |part, _| {
        let p = whole()?;
        room_for(part, p.count as f64 / p.channels as f64 / SR as f64, p.channels)?;
        patch(&p, part, repairs).map_err(|e| plain(&e)).map(|()| p.lacks)
    })
}

/// a copy with everything that was painted on the spectrogram done to it
fn patch(from: &Pcm, to: &Path, repairs: &[Repair]) -> std::io::Result<()> {
    std::fs::write(to, bytemuck::cast_slice(from.all()))?;
    if from.all().is_empty() {
        return Ok(());
    }
    let f = std::fs::File::options().read(true).write(true).open(to)?;
    // SAFETY: nobody else knows this file before it gets its name
    let mut map = unsafe { MmapMut::map_mut(&f)? };
    let all: &mut [f32] = bytemuck::cast_slice_mut(&mut map);
    for r in repairs {
        if from.channels == 2 {
            repair(all, 2, [0, 1], r);
        } else {
            (0..from.channels).for_each(|c| repair(all, from.channels, [c; 2], r));
        }
    }
    map.flush()
}

fn convert(c: &mut Command, af: &str, count: usize, to: &Path) -> Result<(), String> {
    c.args(["-af", af, "-ac", &count.to_string(), "-f", "f32le"]).arg(to);
    let (good, said) = growing(c, to, Duration::from_secs(120)).map_err(|e| no_start("ffmpeg", e))?;
    if good { Ok(()) } else { Err(said) }
}

/// Runs a program that writes into a file, and ends it when that has not grown for so long. Gives whether it went well, and its
/// words. A sound can take an hour to read, so there is no time for all of it.
fn growing(c: &mut Command, to: &Path, still: Duration) -> std::io::Result<(bool, String)> {
    let mut child = c.stderr(Stdio::piped()).spawn()?;
    let mut errors = child.stderr.take().unwrap();
    let words = std::thread::spawn(move || {
        let mut said = vec![];
        let _ = std::io::Read::read_to_end(&mut errors, &mut said);
        String::from_utf8_lossy(&said).trim().to_string()
    });
    let (mut had, mut since, mut hangs) = (0, Instant::now(), false);
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        let len = to.metadata().map_or(0, |m| m.len());
        if len != had {
            (had, since) = (len, Instant::now());
        }
        if since.elapsed() > still {
            hangs = true;
            let _ = child.kill();
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let said = words.join().unwrap_or_default();
    Ok((
        status.success() && !hangs,
        if hangs { t!("ffmpeg stopped responding, the file may be on a drive that is gone").into() } else { said },
    ))
}

#[test]
fn a_decoder_that_stands_still_is_ended() {
    let d = crate::media::tests::dir("still");
    let to = d.join("a.pcm");
    let mut c = ffmpeg();
    c.args(["-re", "-f", "lavfi", "-i", "sine=d=60:r=8000", "-f", "s16le", "-flush_packets", "0"]).arg(&to);
    let start = Instant::now();
    let (good, said) = growing(&mut c, &to, Duration::from_millis(1500)).unwrap();
    assert!(!good && said.contains("stopped responding") && start.elapsed().as_secs() < 30, "{said}");
    crate::media::tests::clear(&d);
}

#[test]
fn a_disk_is_not_filled_to_the_last_byte() {
    let e = room_for(Path::new("nowhere"), 1e10, 2).unwrap_err();
    assert_eq!(e, "the disk does not have enough room, this sound needs 3662109375 MB");
    const GB: u64 = 1 << 30;
    let d = crate::media::tests::dir("room");
    std::fs::File::create(d.join("half")).unwrap().set_len(GB / 2).unwrap();
    let growing = [(d.join("half"), GB), (d.join("not begun"), GB)];
    assert!(fits(2 * GB, GB, &[]) && !fits(GB, GB, &[]));
    assert!(fits(3 * GB, GB, &growing) && !fits(5 * GB / 2, GB, &growing), "others need 1.5 GB more");
    crate::media::tests::clear(&d);
}
