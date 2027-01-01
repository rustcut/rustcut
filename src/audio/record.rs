//! From the microphone into a file, and where on the timeline that belongs.
use crate::audio::*;
use crate::lock::Mutex;
use crate::model::*;
use std::collections::VecDeque;
use std::fs::File;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

/// in the name of a file that is still being written, a crash leaves it behind
pub const UNFINISHED: &str = " (recording).";

#[derive(Clone, PartialEq, Debug)]
pub struct Mic {
    pub id: String,
    pub name: String,
}

/// All microphones, the one the system prefers first. Takes a moment, do not ask on the ui thread.
pub fn mics() -> Vec<Mic> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let host = cpal::default_host();
    let mic = |d: cpal::Device| {
        let id = d.id().ok()?.to_string();
        Some(Mic { name: d.description().map_or_else(|_| id.clone(), |d| d.name().to_string()), id })
    };
    let first = host.default_input_device().and_then(mic);
    let all: Vec<Mic> = host.input_devices().into_iter().flatten().filter_map(mic).collect();
    let mut out: Vec<Mic> = first.into_iter().collect();
    for m in all {
        if !out.iter().any(|o| o.id == m.id) {
            out.push(m);
        }
    }
    if test_mic() {
        out.push(Mic { id: TEST.into(), name: "Test signal".into() });
    }
    out
}

/// a microphone for machines without one, to try the window: RUSTCUT_TEST_MIC=1 in a debug build
const TEST: &str = "test";
fn test_mic() -> bool {
    cfg!(feature = "testing") || cfg!(debug_assertions) && std::env::var_os("RUSTCUT_TEST_MIC").is_some()
}

/// keeps a microphone open, dropping it closes it
pub enum Open {
    Real(#[allow(dead_code)] cpal::Stream),
    Test(Arc<AtomicBool>),
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Program(std::process::Child),
}

impl Drop for Open {
    fn drop(&mut self) {
        match self {
            Open::Real(_) => {}
            Open::Test(on) => on.store(false, Relaxed),
            Open::Program(p) => {
                let _ = p.kill();
                let _ = p.wait();
            }
        }
    }
}

/// Not a microphone but what the computer plays, for `listen`.
pub const COMPUTER: &str = "computer";

/// Sound that a program writes to a pipe, two channels of f32. On Linux only the sound server knows what is played, and
/// its own recorder comes with every desktop.
#[cfg(target_os = "linux")]
fn overhear(tape: &Tape, player: &Player) -> Result<Open, String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let mut c = Command::new("parec");
    c.args(["--device=@DEFAULT_MONITOR@", "--format=float32le", "--rate=48000", "--channels=2", "--latency-msec=20"]);
    let mut p = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|_| {
        t!("To record the computer's sound, rustcut needs the program parec. It is in the package pulseaudio-utils, or libpulse.")
    })?;
    tape.lock().rate = SR as u32;
    let (mut out, tape, player) = (p.stdout.take().unwrap(), tape.clone(), player.clone());
    std::thread::spawn(move || {
        let mut buf = [0u8; 480 * 8];
        while out.read_exact(&mut buf).is_ok() {
            let v = |b: &[u8]| f32::from_le_bytes(b.try_into().unwrap());
            let block: Vec<Frame> = buf.chunks_exact(8).map(|b| [v(&b[..4]), v(&b[4..])]).collect();
            // the block itself, and what the server holds back
            tape.feed(&block, 0.01 + 0.02, &player);
        }
        tape.lock().lost = Some(t!("The computer's sound has stopped").into());
    });
    Ok(Open::Program(p))
}

/// Open a microphone and hand everything it hears to `tape`. An empty id is the one the system prefers.
pub fn listen(id: &str, tape: &Tape, player: &Player) -> Result<Open, String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    if id == TEST && test_mic() {
        return Ok(pretend(tape, player));
    }
    tape.lock().patient = id == COMPUTER;
    #[cfg(target_os = "linux")]
    if id == COMPUTER {
        return overhear(tape, player);
    }
    // cpal ends the thread there, and the recording with it
    #[cfg(target_os = "macos")]
    if id == COMPUTER && objc2::runtime::AnyClass::get(c"CATapDescription").is_none() {
        return Err(t!("To record the computer's sound, rustcut needs macOS 14.6 or newer.").into());
    }
    let host = cpal::default_host();
    let device = match id.parse::<cpal::DeviceId>() {
        // an output that is opened like an input gives back what it plays
        _ if id == COMPUTER => host.default_output_device().ok_or(t!("No speakers or headphones were found."))?,
        Ok(id) => host.device_by_id(&id).ok_or(t!("This microphone is not plugged in. Choose another one."))?,
        _ => host.default_input_device().ok_or(t!("No microphone was found. Plug one in and look again."))?,
    };
    let config = if id == COMPUTER { device.default_output_config() } else { device.default_input_config() };
    let words = |e: &cpal::Error| {
        match e.kind() {
        cpal::ErrorKind::PermissionDenied if id == COMPUTER && cfg!(target_os = "macos") => t!(
            "macOS does not let rustcut record the computer's sound. Open System Settings, Privacy & Security, Screen & System Audio Recording, and switch rustcut on."
        )
        .into(),
        _ if id == COMPUTER => tf!("The computer's sound can't be recorded: {e}"),
        _ => microphone(e),
    }
    };
    let config = config.map_err(|e| words(&e))?;
    let (channels, rate) = (config.channels() as usize, config.sample_rate());
    tape.lock().rate = rate;

    fn build<T: cpal::SizedSample>(
        d: &cpal::Device,
        c: cpal::StreamConfig,
        tape: &Tape,
        player: &Player,
    ) -> Result<cpal::Stream, cpal::Error>
    where
        f32: cpal::FromSample<T>,
    {
        let (channels, me, lost, player) = (c.channels as usize, tape.clone(), tape.clone(), player.clone());
        let mut block: Vec<Frame> = vec![];
        d.build_input_stream(
            c,
            move |data: &[T], info: &cpal::InputCallbackInfo| {
                let get = |v: T| <f32 as cpal::FromSample<T>>::from_sample_(v);
                block.clear();
                block.extend(data.chunks_exact(channels).map(|v| [get(v[0]), get(v[(channels > 1) as usize])]));
                let t = info.timestamp();
                let late = t.callback.checked_duration_since(t.capture).unwrap_or_default().min(Duration::from_millis(500));
                me.feed(&block, late.as_secs_f64(), &player);
            },
            move |e| {
                // it goes on after these
                if !matches!(e.kind(), cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied | cpal::ErrorKind::DeviceChanged) {
                    lost.lock().lost = Some(microphone(&e));
                }
            },
            None,
        )
    }
    use cpal::SampleFormat::*;
    let c = config.config();
    let stream = match config.sample_format() {
        F32 => build::<f32>(&device, c, tape, player),
        I16 => build::<i16>(&device, c, tape, player),
        I32 => build::<i32>(&device, c, tape, player),
        I24 => build::<cpal::I24>(&device, c, tape, player),
        U8 => build::<u8>(&device, c, tape, player),
        U16 => build::<u16>(&device, c, tape, player),
        F64 => build::<f64>(&device, c, tape, player),
        other => return Err(tf!("This microphone sends {other} sound, which rustcut can't read.")),
    }
    .map_err(|e| words(&e))?;
    stream.play().map_err(|e| words(&e))?;
    tape.lock().mono = channels == 1;
    Ok(Open::Real(stream))
}

/// what went wrong with a microphone, for people
fn microphone(e: &cpal::Error) -> String {
    use cpal::ErrorKind::*;
    let settings =
        t!("Open the Windows settings, Privacy & security, Microphone, and switch on \"Let desktop apps access your microphone\".");
    match e.kind() {
        PermissionDenied if cfg!(windows) => tf!("Windows does not let rustcut use the microphone. {settings}"),
        PermissionDenied if cfg!(target_os = "macos") => t!(
            "macOS does not let rustcut use the microphone. Open System Settings, Privacy & Security, Microphone, and switch rustcut on."
        )
        .into(),
        PermissionDenied => t!("The system does not let rustcut use the microphone.").into(),
        DeviceNotAvailable | StreamInvalidated => t!("The microphone can't be reached. Is it plugged in and switched on?").into(),
        DeviceBusy => t!("Another program has this microphone all to itself. Close it and try again.").into(),
        HostUnavailable => t!("The sound system of this computer is not responding.").into(),
        // a refused microphone comes without a kind of its own there, and its text is in the language of the system
        _ if cfg!(windows) => tf!("The microphone could not be opened ({e}). If rustcut may not use it: {settings}"),
        _ => tf!("The microphone could not be opened: {e}"),
    }
}

/// speaks in a room without anybody
fn pretend(tape: &Tape, player: &Player) -> Open {
    let on = Arc::new(AtomicBool::new(true));
    let (go, tape, player) = (on.clone(), tape.clone(), player.clone());
    {
        let mut t = tape.lock();
        (t.rate, t.mono) = (SR as u32, true);
    }
    std::thread::spawn(move || {
        let (start, mut n) = (Instant::now(), 0i64);
        while go.load(Relaxed) {
            let to = (start.elapsed().as_secs_f64() * SR as f64) as i64;
            let block: Vec<Frame> = (n..to)
                .map(|i| {
                    let t = i as f32 / SR as f32;
                    let loud = (t * 2.3).sin().max(0.0) * (0.6 + 0.4 * (t * 0.7).sin());
                    [loud * 0.35 * ((t * 150.0 * std::f32::consts::TAU).sin() + 0.5 * (t * 450.0 * std::f32::consts::TAU).sin()); 2]
                })
                .collect();
            n = to;
            tape.feed(&block, 0.0, &player);
            std::thread::sleep(Duration::from_millis(10));
        }
    });
    Open::Test(on)
}

/// Where the sound of a microphone goes: to the meter, to the speakers, and while recording into a file.
#[derive(Clone, Default)]
pub struct Tape(Arc<Mutex<Inner>>);

#[derive(Default)]
struct Inner {
    rate: u32,
    mono: bool,
    /// loudest since it was read last
    peak: Frame,
    /// anything but zeros so far
    alive: bool,
    fed: Option<Instant>,
    /// why no more sound comes
    lost: Option<String>,
    monitor: bool,
    /// where the resampling for the speakers stands
    between: f64,
    file: Option<Sender<Piece>>,
    /// a recording that has to fit to others
    clock: Option<Clock>,
    /// nothing comes while nothing is heard, that is no fault
    patient: bool,
    /// samples that wait for the disk
    behind: Arc<AtomicUsize>,
    /// samples that did not fit in there any more and become silence
    hole: usize,
    /// that has happened in this recording
    slow: bool,
    count: i64,
    top: Frame,
    marks: Marks,
    /// kept for measuring the delay, with the clock of the sound card
    probe: Option<(Vec<f32>, Marks)>,
}

/// a disk that hangs for longer than this many seconds costs sound, or all of it would pile up in memory
const PATIENCE: usize = 60;

/// what goes into the file: silence, then sound. Or at the end how many samples there really were in a second
enum Piece {
    Sound(usize, Vec<Frame>),
    Rate(u32),
}

/// Keeps the samples of a sound card together with the clock of the system, by which pictures are recorded. Cards count a
/// little fast or slow, a tenth of a second in an hour is normal, and they send nothing while nothing is heard.
struct Clock {
    /// the second on the clock of the system that is second 0 of the file
    zero: f64,
    /// how much later the first samples came than their number says, in seconds
    early: Vec<f64>,
    /// the same now. It follows slowly, blocks come in lumps
    now: Option<f64>,
    /// seconds that were thrown away one after the other
    lost: f64,
}

impl Clock {
    /// more than this is not the card, then sound is missing or there is too much of it
    const HOLE: f64 = 0.25;

    /// The next `len` samples were heard from second `when` on, `count` are in the file. How many samples of silence go
    /// before them, and how many of them are too many.
    fn fit(&mut self, when: f64, count: i64, len: usize, rate: f64) -> (usize, usize) {
        let off = when - self.zero - count as f64 / rate;
        let Some(now) = self.now else {
            // the file begins at second 0, whenever the first sound comes
            self.now = Some(0.0);
            let n = (off * rate).round();
            return if n > 0.0 { (n as usize, 0) } else { (0, (-n as usize).min(len)) };
        };
        if off - now > Self::HOLE {
            return (((off - now) * rate) as usize, 0);
        }
        if off - now < -Self::HOLE {
            self.lost += len as f64 / rate;
            if self.lost < 1.0 {
                return (0, len);
            }
            // No card sends that much too much: somebody set the clock back. From here on it is right again
            self.zero = when - count as f64 / rate - now;
            self.lost = 0.0;
            return (0, 0);
        }
        self.lost = 0.0;
        // cards are off by up to 200 in a million, so the correction per block is capped
        let most = 0.0005 * len as f64 / rate;
        self.now = Some(now + (off - now).clamp(-most, most));
        if self.early.len() < 1000 {
            self.early.push(off);
        }
        (0, 0)
    }

    /// how many samples there were in a second, and the second that the first sample belongs to
    fn result(&self, count: i64, rate: u32) -> (u32, f64) {
        let mut v = self.early.clone();
        v.sort_by(f64::total_cmp);
        let first = v.get(v.len() / 2).copied().unwrap_or(0.0);
        let secs = count as f64 / rate as f64;
        // in a short one nobody hears it, and it can not be told from lumps
        if secs < 60.0 {
            return (rate, first);
        }
        let real = secs + self.now.unwrap_or(first) - first;
        let exact = count as f64 / real;
        // ponytail: a WAV has whole samples a second, so 19 ms an hour are left at both ends. Resampling would take them away
        let whole = exact.round();
        (whole as u32, first + (real - count as f64 / whole) / 2.0)
    }
}

/// seconds on the clock of the system
pub fn wall() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs_f64()
}

/// At which sample of the project, or of the sound card, the recording began, as every block sees it. The first
/// numbers trust that nothing is delayed, the second ones what the sound system says about its delays.
#[derive(Default, Clone)]
struct Marks(Vec<(f64, f64)>);

impl Marks {
    fn add(&mut self, now: f64, count: i64, rate: u32, late: f64) {
        // the first minute is plenty
        if self.0.len() < 6000 {
            let start = now - count as f64 * SR as f64 / rate as f64;
            self.0.push((start, start - late * SR as f64));
        }
    }
    /// blocks come in lumps, the middle one is right within a millisecond or two
    fn start(&self) -> Option<(f64, f64)> {
        let mid = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v.get(v.len() / 2).copied()
        };
        Some((mid(self.0.iter().map(|m| m.0).collect())?, mid(self.0.iter().map(|m| m.1).collect())?))
    }
}

/// what the window shows while the microphone is open
#[derive(Clone, Debug, Default)]
pub struct Listening {
    pub peak: Frame,
    /// nothing but digital silence so far, a switch on it is off or the system blocks it
    pub dead: bool,
    pub lost: Option<String>,
}

pub struct Recording {
    pub path: PathBuf,
    tape: Tape,
    done: Receiver<Result<(), String>>,
    trouble: Option<String>,
}

#[derive(Debug, PartialEq)]
pub struct Finished {
    pub path: PathBuf,
    /// The sample of the project that was heard when the first sample was spoken. Nothing was playing when None.
    pub start: Option<i64>,
    /// of one that has to fit to others: the second that its first sample belongs to
    pub first: f64,
    /// a microphone on one side of a stereo input
    pub side: Channel,
    /// why it ended early, what came before is there
    pub trouble: Option<String>,
}

impl Tape {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap()
    }

    /// Sound from the microphone. The first of the samples was spoken `late` seconds before now.
    pub fn feed(&self, block: &[Frame], late: f64, player: &Player) {
        self.take(block, late + player.late(), player.sample(), player.card(), wall() - late);
        let mut t = self.lock();
        if t.monitor && t.rate > 0 {
            let step = t.rate as f64 / SR as f64;
            let mut out = vec![];
            while t.between < block.len() as f64 {
                let (i, x) = (t.between as usize, t.between.fract() as f32);
                let (a, b) = (block[i], block[(i + 1).min(block.len() - 1)]);
                out.push([a[0] + (b[0] - a[0]) * x, a[1] + (b[1] - a[1]) * x]);
                t.between += step;
            }
            t.between -= block.len() as f64;
            drop(t);
            player.also(&out, true);
        }
    }

    /// `at` is the sample of the project that goes to the speakers now, `card` what the sound card has counted, `when` the
    /// second on the clock of the system at which the first sample was heard
    fn take(&self, block: &[Frame], late: f64, at: Option<f64>, card: f64, when: f64) {
        let mut t = self.lock();
        let top = block.iter().fold([0f32; 2], |m, v| [m[0].max(v[0].abs()), m[1].max(v[1].abs())]);
        t.peak = [t.peak[0].max(top[0]), t.peak[1].max(top[1])];
        t.alive |= top != [0.0; 2];
        t.fed = Some(Instant::now());
        let (rate, count) = (t.rate.max(1), t.count);
        let open = t.file.is_some();
        let (silence, skip) = match &mut t.clock {
            Some(c) if open => c.fit(when, count, block.len(), rate as f64),
            _ => (0, 0),
        };
        let new = block.len() - skip;
        let full = open && t.behind.load(Relaxed) + new > PATIENCE * rate as usize;
        if full {
            (t.hole, t.slow) = (t.hole + silence + new, true);
        }
        let hole = t.hole;
        let send = |f: &Sender<Piece>| f.send(Piece::Sound(hole + silence, block[skip..].to_vec())).is_ok();
        if full || t.file.as_ref().is_some_and(send) {
            if !full {
                t.hole = 0;
                t.behind.fetch_add(new, Relaxed);
            }
            if let Some(at) = at {
                t.marks.add(at, count, rate, late);
            }
            t.count += (silence + new) as i64;
            t.top = [t.top[0].max(top[0]), t.top[1].max(top[1])];
        }
        if let Some((all, marks)) = &mut t.probe {
            marks.add(card, all.len() as i64, rate, 0.0);
            all.extend(block.iter().map(|v| (v[0] + v[1]) / 2.0));
        }
    }

    /// hear yourself
    pub fn monitor(&self, on: bool) {
        self.lock().monitor = on;
    }

    pub fn read(&self) -> Listening {
        let mut t = self.lock();
        // some systems just stop sending when it is unplugged
        if t.lost.is_none() && !t.patient && t.fed.is_some_and(|f| f.elapsed() > Duration::from_secs(2)) {
            t.lost = Some(t!("The microphone has stopped sending sound. Is it still plugged in?").into());
        }
        Listening { peak: std::mem::take(&mut t.peak), dead: t.fed.is_some() && !t.alive, lost: t.lost.clone() }
    }

    /// Record into a new file in `dir`, called `name` and a number.
    pub fn record(&self, dir: &Path, name: &str) -> Result<Recording, String> {
        let [path] = free_names(dir, [(name, "wav")])?;
        self.record_into(path, None)
    }

    /// `zero` is the second on the clock of the system that is the first of the file, silence fills what is before the sound.
    pub fn record_into(&self, path: PathBuf, zero: Option<f64>) -> Result<Recording, String> {
        let bad = |e: std::io::Error| tf!("Could not record to {}: {}", path.display(), plain(&e));
        let file = File::options().write(true).create_new(true).open(&path).map_err(bad)?;
        let (rate, mono) = {
            let t = self.lock();
            (t.rate, t.mono)
        };
        // not with the lock: this writes to the disk, and the microphone would wait for it
        let mut wav = Wav::new(file, rate, if mono { 1 } else { 2 }).map_err(bad)?;
        let (tx, rx) = channel();
        let (say, done) = channel();
        let waiting = Arc::new(AtomicUsize::new(0));
        let behind = waiting.clone();
        std::thread::spawn(move || {
            // the file is closed when this is over, only then it can get another name on every system
            let write = move || -> std::io::Result<()> {
                while let Ok(piece) = rx.recv() {
                    match piece {
                        Piece::Sound(silence, block) => {
                            // a computer that slept for hours
                            for at in (0..silence).step_by(SR as usize) {
                                wav.push(&vec![[0.0; 2]; (silence - at).min(SR as usize)])?;
                            }
                            wav.push(&block)?;
                            behind.fetch_sub(block.len(), Relaxed);
                        }
                        Piece::Rate(rate) => wav.rate(rate)?,
                    }
                }
                wav.finish()
            };
            let _ = say.send(write().map_err(|e| tf!("The recording stopped: {}", plain(&e))));
        });
        let mut t = self.lock();
        (t.behind, t.hole, t.slow) = (waiting, 0, false);
        (t.file, t.count, t.top, t.marks) = (Some(tx), 0, [0.0; 2], Marks::default());
        t.clock = zero.map(|zero| Clock { zero, early: vec![], now: None, lost: 0.0 });
        drop(t);
        Ok(Recording { path, tape: self.clone(), done, trouble: None })
    }
}

impl Recording {
    /// Why it can not go on: the disk is full or the microphone is gone. Then `stop` it, all that came before is kept.
    pub fn trouble(&mut self) -> Option<String> {
        if self.trouble.is_none() {
            self.trouble = self.done.try_recv().ok().and_then(|r| r.err()).or_else(|| self.tape.read_lost());
        }
        self.trouble.clone()
    }

    /// Close the file. `delay` is the measured time in seconds from the speakers through the air into the file,
    /// without it the delay the sound system claims is used.
    pub fn stop(mut self, delay: Option<f64>) -> Result<Finished, String> {
        let trouble = self.trouble();
        let (marks, top, first) = {
            let mut t = self.tape.lock();
            let mut first = 0.0;
            if let Some(file) = t.file.as_ref().filter(|_| t.hole > 0) {
                let _ = file.send(Piece::Sound(t.hole, vec![]));
            }
            if let (Some(c), Some(file)) = (t.clock.take(), &t.file) {
                let rate;
                (rate, first) = c.result(t.count, t.rate);
                let _ = file.send(Piece::Rate(rate));
                // it was quiet at the end, or the microphone was pulled out: as long as the others all the same
                let missing = wall() - c.zero - first - t.count as f64 / rate.max(1) as f64;
                if missing > Clock::HOLE {
                    let _ = file.send(Piece::Sound((missing * rate as f64) as usize, vec![]));
                }
            }
            t.file = None; // the writer sees that and finishes
            (std::mem::take(&mut t.marks), t.top, first)
        };
        let end = closed(&self.done, Duration::from_secs(10));
        let trouble = trouble.or(end);
        let start = marks.start().map(|(plain, said)| delay.map_or(said, |d| plain - d * SR as f64).round() as i64);
        let quiet = |a: f32, b: f32| a < b * 0.01;
        let side = match top {
            [l, r] if quiet(r, l) => Channel::Left,
            [l, r] if quiet(l, r) => Channel::Right,
            _ => Channel::Both,
        };
        let path = finished(&self.path)?;
        Ok(Finished { path, start, first, side, trouble })
    }
}

/// Wait until the file is whole, or say what is wrong with it.
fn closed(done: &Receiver<Result<(), String>>, most: Duration) -> Option<String> {
    match done.recv_timeout(most) {
        Ok(r) => r.err(),
        Err(RecvTimeoutError::Timeout) => Some(t!("The disk is so slow that the end of the recording may be missing.").into()),
        Err(RecvTimeoutError::Disconnected) => Some(t!("rustcut hit a bug while recording, the end may be missing.").into()),
    }
}

impl Tape {
    fn read_lost(&self) -> Option<String> {
        let t = self.lock();
        if t.slow {
            return Some(t!("The disk is too slow to keep up with the sound.").into());
        }
        t.lost.clone().or_else(|| {
            let gone = !t.patient && t.fed.is_some_and(|f| f.elapsed() > Duration::from_secs(2));
            gone.then(|| t!("The microphone has stopped sending sound. Is it still plugged in?").into())
        })
    }
}

/// Names for files of one recording that are still free, with the same number: "Screen 3 (recording).mkv" and so on. The folder
/// is made when it is missing.
pub fn free_names<const N: usize>(dir: &Path, all: [(&str, &str); N]) -> Result<[PathBuf; N], String> {
    std::fs::create_dir_all(dir).map_err(|e| tf!("Could not record to {}: {}", dir.display(), plain(&e)))?;
    let there = |n: u32| all.iter().any(|(name, ext)| [".", UNFINISHED].iter().any(|u| dir.join(format!("{name} {n}{u}{ext}")).exists()));
    let n = (1..100_000).find(|n| !there(*n)).ok_or(t!("This folder has too many recordings in it."))?;
    Ok(all.map(|(name, ext)| dir.join(format!("{name} {n}{UNFINISHED}{ext}"))))
}

pub fn finished(path: &Path) -> Result<PathBuf, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().replace(UNFINISHED, ".");
    let mut to = path.with_file_name(&name);
    let (stem, ext) = name.rsplit_once('.').unwrap_or((&name, "wav"));
    for n in 2..1000 {
        if !to.exists() {
            break;
        }
        to = path.with_file_name(format!("{stem} ({n}).{ext}"));
    }
    // it is all there, just under the other name
    Ok(if std::fs::rename(path, &to).is_ok() { to } else { path.to_path_buf() })
}

/// recordings that a crash or a power cut left behind
pub fn left_behind(dir: &Path) -> Vec<PathBuf> {
    let all = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
    let ours = |n: &str| n.contains(UNFINISHED) && (n.ends_with(".wav") || n.ends_with(".mkv"));
    let mine = all.filter(|p| p.file_name().is_some_and(|n| ours(&n.to_string_lossy())));
    // Another window may be writing one, that grows all the time. A lock would keep others from reading it on Windows.
    let old = |t: std::time::SystemTime| t.elapsed().is_ok_and(|e| e > Duration::from_secs(3));
    let still = |m: std::fs::Metadata| m.len() > HEAD as u64 && m.modified().is_ok_and(old);
    let mut found: Vec<PathBuf> = mine.filter(|p| p.metadata().is_ok_and(still)).collect();
    found.sort();
    found
}

const HEAD: usize = 44;

/// A sound file that is complete after every block. 24 bits, so a quiet voice can be made louder later.
pub(super) struct Wav {
    file: File,
    bytes: u64,
    /// bytes of the header
    head: u64,
    channels: u16,
    synced: Instant,
}

impl Wav {
    pub(super) fn new(mut file: File, rate: u32, channels: u16) -> std::io::Result<Wav> {
        let wide = 3 * channels;
        // which speakers they are for, in the order of `home`
        let speakers = match channels {
            0..=2 => None,
            3 => Some(0b111u32),
            4 => Some(0b11_0011),
            5 => Some(0b11_0111),
            6 => Some(0b11_1111),
            8 => Some(0b110_0011_1111),
            _ => Some(0),
        };
        let mut h = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        h.extend(if speakers.is_some() { 40u32 } else { 16 }.to_le_bytes());
        for v in [if speakers.is_some() { 0xfffe } else { 1 }, channels] {
            h.extend(v.to_le_bytes());
        }
        h.extend(rate.to_le_bytes());
        h.extend((rate * wide as u32).to_le_bytes());
        h.extend([wide.to_le_bytes(), 24u16.to_le_bytes()].concat());
        if let Some(mask) = speakers {
            h.extend([22u16.to_le_bytes(), 24u16.to_le_bytes()].concat());
            h.extend(mask.to_le_bytes());
            h.extend(b"\x01\0\0\0\0\0\x10\0\x80\0\0\xaa\0\x38\x9b\x71");
        }
        h.extend(b"data\0\0\0\0");
        file.write_all(&h)?;
        Ok(Wav { file, bytes: 0, head: h.len() as u64, channels, synced: Instant::now() })
    }

    pub(super) fn push(&mut self, block: &[Frame]) -> std::io::Result<()> {
        if self.channels == 1 {
            return self.push_all(&block.iter().map(|v| v[0]).collect::<Vec<_>>());
        }
        self.push_all(bytemuck::cast_slice(block))
    }

    /// the samples of all channels, moment after moment
    pub(super) fn push_all(&mut self, all: &[f32]) -> std::io::Result<()> {
        let bytes = |x: &f32| (((x.clamp(-1.0, 1.0) * 8_388_607.0) as i32) << 8).to_le_bytes();
        let out: Vec<u8> = all.iter().flat_map(|x| bytes(x).into_iter().skip(1)).collect();
        self.file.write_all(&out)?;
        self.bytes += out.len() as u64;
        self.sizes()?;
        // against a power cut
        if self.synced.elapsed() > Duration::from_secs(2) {
            self.synced = Instant::now();
            self.file.sync_data()?;
        }
        Ok(())
    }

    /// The header always tells how much there is. Its numbers end at 4 GB, that is 4 hours in stereo: the largest one means
    /// "until the end of the file" to ffmpeg, so a longer recording is whole for us and for most others.
    fn sizes(&mut self) -> std::io::Result<()> {
        for (at, size) in [(4, self.bytes + self.head - 8), (self.head - 4, self.bytes)] {
            self.file.seek(SeekFrom::Start(at))?;
            self.file.write_all(&u32::try_from(size).unwrap_or(u32::MAX).to_le_bytes())?;
        }
        self.file.seek(SeekFrom::End(0)).map(drop)
    }

    /// say anew how many samples a second has
    fn rate(&mut self, rate: u32) -> std::io::Result<()> {
        let wide = 3 * self.channels as u32;
        self.file.seek(SeekFrom::Start(24))?;
        self.file.write_all(&[rate.to_le_bytes(), (rate * wide).to_le_bytes()].concat())?;
        self.file.seek(SeekFrom::End(0)).map(drop)
    }

    pub(super) fn finish(self) -> std::io::Result<()> {
        self.file.sync_all()
    }
}

/// three rising whistles, nothing else in a room sounds like that
fn whistle() -> Vec<f32> {
    const LONG: usize = SR as usize / 5;
    let one = |i: usize| {
        let t = i as f32 / LONG as f32;
        let turn = std::f32::consts::TAU * 0.2 * (500.0 * t + 2500.0 * t * t);
        0.5 * turn.sin() * (std::f32::consts::PI * t).sin()
    };
    (0..3).flat_map(|_| (0..LONG).map(one).chain(std::iter::repeat_n(0.0, LONG / 2))).collect()
}

/// How long sound takes from the program out of the speakers and back through the microphone, in seconds.
/// Whistles, so it takes two seconds.
pub fn measure_delay(tape: &Tape, player: &Player) -> Result<f64, String> {
    let signal = whistle();
    tape.lock().probe = Some(Default::default());
    std::thread::sleep(Duration::from_millis(300));
    player.also(&signal.iter().map(|v| [*v; 2]).collect::<Vec<_>>(), false);
    std::thread::sleep(Duration::from_millis(1900));
    let (heard, marks) = tape.lock().probe.take().unwrap_or_default();
    let rate = tape.lock().rate.max(1) as f64;
    let out = player.also_at().ok_or(t!("The whistle could not be played."))? as f64;
    let (from, _) = marks.start().ok_or(t!("Nothing came from the microphone."))?;
    let step = rate / SR as f64;
    let at = |i: usize| {
        let (k, x) = ((i as f64 * step) as usize, (i as f64 * step).fract() as f32);
        Some(heard.get(k)? + (heard.get(k + 1)? - heard.get(k)?) * x)
    };
    let heard: Vec<f32> = (0..).map_while(at).collect();
    let found = find(&signal, &heard)
        .ok_or(t!("The microphone did not hear the whistle. Turn the speakers up, or hold the headphones up to it."))?;
    let delay = (from + found as f64 - out) / SR as f64;
    if (0.0..1.0).contains(&delay) { Ok(delay) } else { Err(t!("The delay could not be measured, try again.").into()) }
}

/// where in a recording a signal starts
pub(super) fn find(signal: &[f32], heard: &[f32]) -> Option<usize> {
    let fft = Fft::new((signal.len() + heard.len()).next_power_of_two().max(2));
    // both through one transform, see sync.rs
    let mut f: Vec<C> = (0..fft.len()).map(|i| [heard.get(i).copied().unwrap_or(0.0), signal.get(i).copied().unwrap_or(0.0)]).collect();
    fft.run(&mut f);
    let n = f.len();
    let mut c: Vec<C> = (0..n)
        .map(|k| {
            let (p, q) = (f[k], f[(n - k) % n]);
            let y = [(p[1] + q[1]) / 2.0, (q[0] - p[0]) / 2.0];
            mul([(p[0] + q[0]) / 2.0, (p[1] - q[1]) / 2.0], [y[0], -y[1]])
        })
        .collect();
    fft.back(&mut c);
    let r = &c[..heard.len().saturating_sub(signal.len() / 2)];
    let top = (0..r.len()).max_by(|a, b| r[*a][0].total_cmp(&r[*b][0]))?;
    let noise = (r.iter().map(|v| v[0] * v[0]).sum::<f32>() / r.len() as f32).sqrt();
    (r[top][0] > 8.0 * noise).then_some(top)
}

/// sound that is added to what the project plays: your own voice, or a test signal
#[derive(Default)]
pub(super) struct Also {
    ring: VecDeque<Frame>,
    /// what the sound card had counted when the last one began
    began: Option<usize>,
}

impl Also {
    pub(super) fn push(&mut self, v: &[Frame], live: bool) {
        if !live {
            self.began = None;
        }
        self.ring.extend(v);
        // clocks run apart, and an echo of yourself has to stay short
        let most = v.len() + SR as usize / 50;
        if live && self.ring.len() > most {
            self.ring.drain(..self.ring.len() - most);
        }
    }
    pub(super) fn next(&mut self, count: usize) -> Frame {
        let v = self.ring.pop_front();
        if v.is_some() && self.began.is_none() {
            self.began = Some(count);
        }
        v.unwrap_or_default()
    }
    pub(super) fn waits(&self) -> bool {
        !self.ring.is_empty()
    }
    pub(super) fn began(&self) -> Option<usize> {
        self.began
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    impl Tape {
        pub fn fake(rate: u32, mono: bool) -> Tape {
            let t = Tape::default();
            (t.lock().rate, t.lock().mono) = (rate, mono);
            t
        }
        pub fn speak(&self, block: &[Frame], late: f64, at: Option<f64>) {
            self.take(block, late, at, 0.0, 0.0);
        }
        pub fn heard(&self, block: &[Frame], when: f64) {
            self.take(block, 0.0, None, 0.0, when);
        }
        pub fn unplug(&self) {
            self.lock().lost = Some("gone".into());
        }
    }

    #[test]
    fn sound_stays_with_the_pictures_for_hours() {
        for ppm in [80.0, -150.0, 0.0] {
            let (rate, real) = (48000u32, 48000.0 * (1.0 + ppm / 1e6));
            let mut c = Clock { zero: 1000.0, early: vec![], now: None, lost: 0.0 };
            let (mut count, mut seen, mut heard) = (0i64, vec![], 0i64);
            while (heard as f64) < 3.0 * 3600.0 * real {
                let at = 0.7 + heard as f64 / real;
                let len = 480;
                heard += len;
                if (4000.0..4060.0).contains(&at) {
                    continue;
                }
                let late = (heard / 480 * 7 % 16) as f64 / 1000.0;
                let (silence, skip) = c.fit(1000.0 + at + late, count, len as usize, rate as f64);
                assert_eq!(skip, 0);
                count += silence as i64;
                seen.push((at, count));
                count += len;
            }
            let (whole, first) = c.result(count, rate);
            assert!((whole as f64 - real).abs() < 0.8, "{whole} for {real}");
            let off = seen
                .iter()
                .map(|(at, n)| first + *n as f64 / whole as f64 - at - 0.0075)
                .fold((0f64, 0f64), |m, v| (m.0.min(v), m.1.max(v)));
            println!("{ppm} in a million: between {:.1} and {:.1} ms off in three hours", off.0 * 1e3, off.1 * 1e3);
            assert!(off.0 > -0.075 && off.1 < 0.075, "{off:?}");
        }
    }

    #[test]
    fn a_busy_moment_makes_no_hole() {
        let mut c = Clock { zero: 0.0, early: vec![], now: None, lost: 0.0 };
        let mut count = 0i64;
        for k in 0..2000i64 {
            let at = k as f64 * 0.01;
            let when = if (10.0..10.4).contains(&at) { 10.4 } else { at };
            let (silence, skip) = c.fit(when, count, 480, 48000.0);
            count += (silence + 480 - skip) as i64;
        }
        assert!((count as f64 / 48000.0 - 20.0).abs() < 0.26, "{count}");
        // the clock is set back by a minute: what is said goes on after a second
        let mut c = Clock { zero: 0.0, early: vec![], now: None, lost: 0.0 };
        let mut count = 0;
        for k in 0..2000 {
            let when = k as f64 / 100.0 - if k < 1000 { 0.0 } else { 60.0 };
            let (silence, skip) = c.fit(when, count, 480, 48000.0);
            count += (silence + 480 - skip) as i64;
        }
        assert!((18.9..=19.1).contains(&(count as f64 / 48000.0)), "{count}");
        assert_eq!(Clock { zero: 5.0, early: vec![], now: None, lost: 0.0 }.fit(4.995, 0, 480, 48000.0), (0, 240));
        assert_eq!(Clock { zero: 5.0, early: vec![], now: None, lost: 0.0 }.fit(5.5, 0, 480, 48000.0), (24000, 0));
    }

    #[test]
    #[cfg(not(windows))] // there the hole in the file would really be written
    fn five_hours_in_one_file() {
        let d = crate::media::tests::dir("fivehours");
        let path = d.join("long.wav");
        let mut wav = Wav::new(File::create(&path).unwrap(), 48000, 2).unwrap();
        wav.bytes = 5 * 3600 * 48000 * 6 - 6 * 48000;
        wav.file.set_len(HEAD as u64 + wav.bytes).unwrap();
        wav.file.seek(SeekFrom::End(0)).unwrap();
        wav.push(&vec![[0.5; 2]; 48000]).unwrap();
        wav.finish().unwrap();
        assert!((crate::media::probe(&path).unwrap().dur - 18000.0).abs() < 0.001);
        let mut c = crate::media::ffmpeg();
        c.args(["-ss", "17999.5", "-i"]).arg(&path).args(["-f", "s16le", "-"]).stdout(std::process::Stdio::piped());
        let end = c.output().unwrap().stdout;
        assert_eq!((end.len(), i16::from_le_bytes([end[0], end[1]])), (24000 * 4, 16383)); // half as loud as it can be
        crate::media::tests::clear(&d);
    }

    #[test]
    fn a_disk_that_hangs_does_not_fill_the_memory() {
        let (tape, (tx, rx), (say, done)) = (Tape::fake(1000, true), channel(), channel());
        tape.lock().file = Some(tx);
        let mut rec = Recording { path: "nowhere.wav".into(), tape: tape.clone(), done, trouble: None };
        let speak = |blocks: usize| (0..blocks).for_each(|_| tape.speak(&[[0.5; 2]; 100], 0.0, None));
        speak(PATIENCE * 10);
        assert_eq!(rec.trouble(), None);
        speak(50);
        assert_eq!(rec.trouble().as_deref(), Some("The disk is too slow to keep up with the sound."));
        let got = rx.try_iter().count();
        assert_eq!(got, PATIENCE * 10);
        tape.lock().behind.store(0, Relaxed);
        speak(1);
        assert!(matches!(rx.try_recv(), Ok(Piece::Sound(5000, b)) if b.len() == 100));
        assert_eq!(tape.lock().count, PATIENCE as i64 * 1000 + 5100);
        assert!(closed(&rec.done, Duration::from_millis(5)).unwrap().contains("slow"));
        drop(say);
        assert!(closed(&rec.done, Duration::from_millis(5)).unwrap().contains("bug"));
    }

    #[test]
    fn a_full_disk_says_so() {
        if let Ok(f) = File::options().write(true).open("/dev/full") {
            let e = Wav::new(f, 48000, 1).err().unwrap();
            assert_eq!(plain(&e), "the disk is full");
        }
    }
}
