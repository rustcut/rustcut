//! Linux: gamepads and jog wheels as evdev files in /dev/input, which inotify says come and go, MIDI from the sequencer of ALSA.
//! One thread that sleeps in `poll`, and hears only its bell while another program is in front.
use super::pad::{self, Look};
use super::wheel::{self, Report};
use super::{Feed, Kind, Move, Trouble, midi};
use alsa::poll::Descriptors;
use alsa::seq::{Addr, ClientIter, EvCtrl, EvNote, EventType, PortCap, PortIter, PortSubscribe, PortType, Seq};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::path::{Path, PathBuf};

const INPUT: &str = "/dev/input";

pub struct Source(Option<File>);

pub fn open(feed: Feed) -> Source {
    // SAFETY: it takes two numbers and gives a file that belongs to nobody yet, or -1
    let bell = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
    if bell < 0 {
        return Source(None);
    }
    // SAFETY: see above
    let bell = unsafe { File::from_raw_fd(bell) };
    let Ok(ours) = bell.try_clone() else { return Source(None) };
    std::thread::spawn(move || listen(&feed, ours));
    Source(Some(bell))
}

impl Source {
    pub fn bell(&mut self) {
        self.0.iter_mut().for_each(|b| _ = b.write(&1u64.to_ne_bytes()));
    }
}

/// Sleeps until one of them has something, and says which. Only looks when `now`.
fn wait(files: &[RawFd], now: bool) -> Vec<bool> {
    let mut all: Vec<_> = files.iter().map(|&fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 }).collect();
    // SAFETY: the list lives longer than the call and its length is right
    unsafe { libc::poll(all.as_mut_ptr(), all.len() as _, if now { 0 } else { -1 }) };
    all.iter().map(|p| p.revents != 0).collect()
}

fn listen(feed: &Feed, mut bell: File) {
    let mut watch = watch();
    let mut files = Files::new(INPUT, "/sys/class/input");
    for f in std::fs::read_dir(INPUT).into_iter().flatten().flatten() {
        files.look(feed, &f.file_name().to_string_lossy());
    }
    let (mut music, mut wanted, mut front) = (Music::default(), false, false);
    while !feed.over() {
        if feed.front() != front {
            front = !front;
            if front {
                // what has piled up meanwhile was meant for somebody else
                files.again(feed);
                names(&mut watch).iter().for_each(|n| files.look(feed, n));
            }
        }
        if feed.music() != wanted {
            wanted = !wanted;
            music.ear = if wanted { Ear::open() } else { None };
            music.look(feed);
        }
        let mut all = vec![bell.as_raw_fd()];
        if front {
            all.extend(watch.iter().map(|w| w.as_raw_fd()));
            all.extend(files.open.values().filter_map(|f| Some(f.file.as_ref()?.as_raw_fd())));
            all.extend(music.ear.iter().flat_map(|e| &e.files));
        }
        let more = music.ear.as_ref().is_some_and(|e| e.more());
        let has = wait(&all, more);
        let has = |fd: RawFd| all.iter().zip(&has).any(|(f, on)| *f == fd && *on);
        if has(bell.as_raw_fd()) {
            let _ = bell.read(&mut [0; 8]);
            continue; // whether it is in front may have changed, and the rest waits
        }
        files.read(feed, has);
        if more || music.ear.as_ref().is_some_and(|e| e.files.iter().any(|f| has(*f))) {
            music.read(feed);
        }
        names(&mut watch).iter().for_each(|n| files.look(feed, n));
    }
}

fn watch() -> Option<File> {
    // SAFETY: a number in, a file that belongs to nobody yet or -1 out
    let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
    if fd < 0 {
        return None;
    }
    // SAFETY: see above
    let file = unsafe { File::from_raw_fd(fd) };
    let path = std::ffi::CString::new(INPUT).ok()?;
    // the rights to read it come a moment after the file
    let when = libc::IN_CREATE | libc::IN_ATTRIB | libc::IN_DELETE;
    // SAFETY: the path ends with a zero and lives longer than the call
    (unsafe { libc::inotify_add_watch(fd, path.as_ptr(), when) } >= 0).then_some(file)
}

/// the files that came, changed or went
fn names(watch: &mut Option<File>) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut buf = [0; 4096];
    while let Some(n) = watch.as_mut().and_then(|w| w.read(&mut buf).ok()).filter(|n| *n > 0) {
        let mut rest = &buf[..n];
        // four numbers, the last is how long the name is that follows
        while let Some((head, after)) = rest.split_at_checked(16) {
            let long = u32::from_ne_bytes(head[12..].try_into().unwrap()) as usize;
            let Some((name, next)) = after.split_at_checked(long) else { break };
            out.insert(String::from_utf8_lossy(name).trim_end_matches('\0').into());
            rest = next;
        }
    }
    out
}

/// What a device says it has, from /sys, where everybody may read it.
#[derive(Default)]
pub(super) struct Has {
    pub name: String,
    pub vendor: u16,
    pub driver: String,
    pub keys: Vec<u64>,
    pub wheels: Vec<u64>,
    pub axes: Vec<u64>,
}

const KEY: u16 = 1;
const WHEEL: u16 = 2;
const AXIS: u16 = 3;
/// BTN_TRIGGER of a joystick and BTN_SOUTH of a gamepad
const STICK: u16 = 0x120;
const PAD: u16 = 0x130;
const TURN: u16 = 7;
const SIDEWAYS: u16 = 0;
const ROUND: u16 = 8;
/// BTN_0
const PLAIN: u16 = 0x100;

pub(super) fn bits(text: &str) -> Vec<u64> {
    text.split_whitespace().rev().map(|w| u64::from_str_radix(w, 16).unwrap_or(0)).collect()
}
fn bit(all: &[u64], n: u16) -> bool {
    all.get(n as usize / 64).is_some_and(|w| w >> (n % 64) & 1 == 1)
}

impl Has {
    fn of(dir: &Path) -> Has {
        let read = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap_or_default().trim().to_string();
        let driver = std::fs::read_link(dir.join("device/driver")).unwrap_or_default();
        Has {
            name: read("name"),
            vendor: u16::from_str_radix(&read("id/vendor"), 16).unwrap_or(0),
            driver: driver.file_name().unwrap_or_default().to_string_lossy().into(),
            keys: bits(&read("capabilities/key")),
            wheels: bits(&read("capabilities/rel")),
            axes: bits(&read("capabilities/abs")),
        }
    }
    /// None for keyboards, mice and the other files of a gamepad: its touchpad, its motion sensors
    pub fn kind(&self) -> Option<Kind> {
        let wheel = bit(&self.wheels, TURN) && bit(&self.keys, PLAIN) && !bit(&self.wheels, SIDEWAYS);
        match () {
            // the maker has mice too
            _ if self.vendor == wheel::VENDOR && bit(&self.wheels, TURN) || wheel => Some(Kind::Wheel),
            _ if bit(&self.keys, PAD) || bit(&self.keys, STICK) && bit(&self.axes, 0) => Some(Kind::Pad),
            _ => None,
        }
    }
}

/// lowest, highest and now
pub(super) type Range = (i32, i32, i32);

/// Makes sense of the events of one file.
pub(super) enum Reader {
    Pad {
        now: Look,
        told: Option<Look>,
        /// axis, and what it is: a stick by its number and way, a trigger or a pair of buttons by theirs
        axes: BTreeMap<u16, (As, Range)>,
        /// the driver calls what lies in the west "X", and that number is the one of the north
        crossed: bool,
    },
    Shuttle {
        now: Report,
        told: Option<Report>,
    },
    Dial,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum As {
    Stick(usize, f32),
    Trigger(usize),
    Cross(usize, usize),
}

impl Reader {
    pub fn new(has: &Has, range: impl Fn(u16) -> Option<Range>) -> Reader {
        match has.kind() {
            Some(Kind::Wheel) if has.vendor == wheel::VENDOR => return Reader::Shuttle { now: Report::default(), told: None },
            Some(Kind::Wheel) => return Reader::Dial,
            _ => {}
        }
        let pad = bit(&has.keys, PAD);
        // over Bluetooth some have the right stick and the triggers elsewhere
        let second = if bit(&has.axes, 3) { [3, 4, 2, 5] } else { [2, 5, 10, 9] };
        let mut axes = BTreeMap::new();
        for n in (0..0x28).filter(|n| bit(&has.axes, *n)) {
            let Some(range) = range(n).filter(|r| r.1 > r.0) else { continue };
            let what = match n {
                0x10 => As::Cross(14, 15),
                0x11 => As::Cross(12, 13),
                _ if !pad => As::Stick(pad::STICKS.len() + axes.len(), 1.0),
                0 => As::Stick(0, 1.0),
                1 => As::Stick(1, -1.0),
                n if n == second[0] => As::Stick(2, 1.0),
                n if n == second[1] => As::Stick(3, -1.0),
                // one that is a button too says it there
                n if n == second[2] && !bit(&has.keys, 0x138) => As::Trigger(6),
                n if n == second[3] && !bit(&has.keys, 0x139) => As::Trigger(7),
                _ => continue,
            };
            axes.insert(n, (what, range));
        }
        let xbox = has.vendor == 0x045e || has.driver == "xpad" || has.name.to_lowercase().contains("box");
        let mut new = Reader::Pad { now: Look::default(), told: None, axes, crossed: xbox };
        new.stand();
        new
    }

    /// puts the sticks where their ranges say they are
    fn stand(&mut self) {
        let Reader::Pad { now, axes, .. } = self else { return };
        now.buttons.resize(pad::BUTTONS.len(), false);
        now.sticks.resize(pad::STICKS.len(), 0.0);
        for (what, range) in axes.values() {
            place(now, *what, *range);
        }
    }

    /// Says where the sticks of a gamepad are. A jog wheel has to move first, nobody knows where its counter stands.
    pub fn begin(&mut self, feed: &Feed, id: u64) {
        if matches!(self, Reader::Pad { .. }) {
            self.event((0, 0, 0), feed, id);
        }
    }

    /// After a while in which nobody listened: where the sticks are now, and nothing is pressed.
    pub fn again(&mut self, range: impl Fn(u16) -> Option<Range>) {
        match self {
            Reader::Pad { now, told, axes, .. } => {
                (*now, *told) = Default::default();
                axes.iter_mut().for_each(|(n, a)| a.1 = range(*n).unwrap_or(a.1));
                self.stand();
            }
            Reader::Shuttle { told, .. } => *told = None,
            Reader::Dial => {}
        }
    }

    /// One event, told once the report it belongs to is whole. False when some are missing before it.
    pub fn event(&mut self, (kind, code, value): (u16, u16, i32), feed: &Feed, id: u64) -> bool {
        const WHOLE: (u16, u16) = (0, 0);
        const DROPPED: (u16, u16) = (0, 3);
        if (kind, code) == DROPPED {
            return false;
        }
        match self {
            Reader::Pad { now, told, axes, crossed } => match (kind, code) {
                WHOLE => {
                    now.tell(told, feed, id);
                }
                // 2 is a key that is held
                (KEY, _) if value < 2 => {
                    if let Some(i) = key(code, *crossed) {
                        if now.buttons.len() <= i {
                            now.buttons.resize(i + 1, false);
                            told.iter_mut().for_each(|t| t.buttons.resize(i + 1, false));
                        }
                        now.buttons[i] = value == 1;
                    }
                }
                (AXIS, _) => {
                    if let Some((what, range)) = axes.get_mut(&code) {
                        range.2 = value;
                        place(now, *what, *range);
                    }
                }
                _ => {}
            },
            Reader::Shuttle { now, told } => match (kind, code) {
                WHOLE => {
                    now.tell(*told, feed, id);
                    *told = Some(*now);
                    // The kernel leaves out what is 0, and the device says everything each time: so what is missing from the next is 0.
                    (now.ring, now.jog) = (0, 0);
                }
                (WHEEL, TURN) => now.jog = value as u8,
                (WHEEL, ROUND) => now.ring = value as i8,
                (KEY, PLAIN..=0x10f) => now.buttons = now.buttons & !(1 << (code - PLAIN)) | ((value != 0) as u16) << (code - PLAIN),
                _ => {}
            },
            Reader::Dial => match (kind, code) {
                (WHEEL, TURN) => feed.did(id, "wheel jog", Move::Turn(value.clamp(-100, 100) as f32)),
                (KEY, PLAIN..=0x10f) if value < 2 => {
                    feed.did(id, format!("wheel button {}", code - PLAIN + 1), if value == 1 { Move::Down } else { Move::Up });
                }
                _ => {}
            },
        }
        true
    }
}

fn place(now: &mut Look, what: As, (low, high, at): Range) {
    let part = ((at as f32 - low as f32) / (high as f32 - low as f32)).clamp(0.0, 1.0);
    let way = part * 2.0 - 1.0;
    match what {
        As::Stick(i, turn) => {
            if now.sticks.len() <= i {
                now.sticks.resize(i + 1, 0.0);
            }
            now.sticks[i] = way * turn;
        }
        As::Trigger(i) => now.buttons[i] = pad::trigger(now.buttons[i], part),
        As::Cross(less, more) => (now.buttons[less], now.buttons[more]) = (way < -0.5, way > 0.5),
    }
}

/// the place of a button in `pad::BUTTONS`, and behind them those without a name
fn key(code: u16, crossed: bool) -> Option<usize> {
    let extra = pad::BUTTONS.len();
    Some(match code {
        0x130 => 0,
        0x131 => 1,
        0x133 => 3 - crossed as usize,
        0x134 => 2 + crossed as usize,
        0x136..=0x13b => code as usize - 0x136 + 4,
        // the button in the middle opens Steam or the menu of the system
        0x13c => return None,
        0x13d => 10,
        0x13e => 11,
        0x220..=0x223 => code as usize - 0x220 + 12,
        STICK..=0x12f => (code - STICK) as usize + extra,
        0x2c0..=0x2e7 => (code - 0x2c0) as usize + extra + 16,
        _ => return None,
    })
}

struct Open {
    id: u64,
    /// None when it may not be read
    file: Option<File>,
    reader: Reader,
}

/// by their names, like event7
pub(super) struct Files {
    dev: PathBuf,
    sys: PathBuf,
    open: BTreeMap<String, Open>,
}

/// Reads away what has piled up. False when the device is gone: another one can have its name already.
fn emptied(f: &mut File) -> bool {
    loop {
        match f.read(&mut [0; 4096]) {
            Ok(0) => return false,
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return e.kind() == ErrorKind::WouldBlock,
        }
    }
}

fn range(f: &File, axis: u16) -> Option<Range> {
    let mut a = [0i32; 6];
    // EVIOCGABS
    let ask = 2 << 30 | (size_of_val(&a) as u64) << 16 | (b'E' as u64) << 8 | (0x40 + axis as u64);
    // SAFETY: the kernel writes six numbers, as many as `ask` says and `a` has
    let r = unsafe { libc::ioctl(f.as_raw_fd(), ask as _, a.as_mut_ptr()) };
    (r >= 0).then_some((a[1], a[2], a[0]))
}

impl Files {
    pub fn new(dev: impl Into<PathBuf>, sys: impl Into<PathBuf>) -> Files {
        Files { dev: dev.into(), sys: sys.into(), open: BTreeMap::new() }
    }

    /// This one came, went, or may be read now.
    pub fn look(&mut self, feed: &Feed, name: &str) {
        let path = self.dev.join(name);
        if !name.starts_with("event") || self.open.get(name).is_some_and(|o| o.file.is_some() && path.exists()) {
            return;
        }
        let file = {
            use std::os::unix::fs::OpenOptionsExt;
            File::options().read(true).custom_flags(libc::O_NONBLOCK).open(&path)
        };
        if file.as_ref().is_err_and(|e| e.kind() != ErrorKind::PermissionDenied) {
            return self.open.remove(name).into_iter().for_each(|o| feed.gone(o.id));
        }
        let has = Has::of(&self.sys.join(name).join("device"));
        let Some(kind) = has.kind() else { return };
        let file = file.ok();
        let id = self.open.remove(name).map_or_else(|| feed.id(), |o| o.id);
        feed.came(id, kind, &has.name, file.is_none().then_some(Trouble::Locked));
        let mut reader = Reader::new(&has, |n| file.as_ref().and_then(|f| range(f, n)));
        if file.is_some() {
            reader.begin(feed, id);
        }
        self.open.insert(name.into(), Open { id, file, reader });
    }

    /// These are gone. One that was plugged in again at once has the same name, and nobody tells of it a second time.
    fn lost(&mut self, feed: &Feed, names: Vec<String>) {
        for n in names {
            self.open.remove(&n).into_iter().for_each(|o| feed.gone(o.id));
            self.look(feed, &n);
        }
    }

    pub fn again(&mut self, feed: &Feed) {
        let mut lost = vec![];
        for (name, o) in &mut self.open {
            let Some(f) = &mut o.file else { continue };
            if !emptied(f) {
                lost.push(name.clone());
                continue;
            }
            o.reader.again(|n| range(f, n));
            o.reader.begin(feed, o.id);
        }
        self.lost(feed, lost);
    }

    pub fn read(&mut self, feed: &Feed, has: impl Fn(RawFd) -> bool) {
        const LONG: usize = size_of::<libc::input_event>();
        let mut lost = vec![];
        for (name, o) in &mut self.open {
            let Some(f) = o.file.as_mut().filter(|f| has(f.as_raw_fd())) else { continue };
            let mut buf = [0; 64 * LONG];
            match f.read(&mut buf) {
                Ok(n) if n > 0 => {
                    for e in buf[..n].chunks_exact(LONG) {
                        // after the time, whose length differs: kind, code, value
                        let &[a, b, c, d, v @ ..] = e[LONG - 8..].first_chunk::<8>().unwrap();
                        let value = i32::from_ne_bytes(v);
                        if !o.reader.event((u16::from_ne_bytes([a, b]), u16::from_ne_bytes([c, d]), value), feed, o.id) {
                            feed.put(super::News::Lost);
                            o.reader.again(|n| range(f, n));
                        }
                    }
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
                _ => lost.push(name.clone()),
            }
        }
        self.lost(feed, lost);
    }
}

/// every MIDI device and program that sends something
#[derive(Default)]
struct Music {
    /// by client and port. They keep their numbers while nobody listens to them
    from: BTreeMap<(i32, i32), (u64, String)>,
    ear: Option<Ear>,
}

/// Our side of it, where all of them come in. ALSA gives the devices back to other programs when it is dropped.
struct Ear {
    seq: Seq,
    me: Addr,
    hears: BTreeSet<(i32, i32)>,
    files: Vec<RawFd>,
}

const WANTED: [EventType; 5] = [EventType::Noteon, EventType::Noteoff, EventType::Controller, EventType::Pgmchange, EventType::Pitchbend];
/// a program or a port came or went
const NEWS: [EventType; 4] = [EventType::ClientStart, EventType::ClientExit, EventType::PortStart, EventType::PortExit];
/// as many at once, or one that never stops would keep us from everything else
const MOST: usize = 4096;

impl Music {
    /// Who is there now.
    fn look(&mut self, feed: &Feed) {
        let Some(ear) = &mut self.ear else { return };
        let there = ear.there();
        self.from.retain(|at, known| {
            there.get(at) == Some(&known.1) || {
                feed.gone(known.0);
                ear.hears.remove(at);
                false
            }
        });
        for (at, name) in there {
            if !ear.hears.contains(&at) && ear.hear(Addr { client: at.0, port: at.1 }) {
                ear.hears.insert(at);
                let (id, name) = self.from.entry(at).or_insert_with(|| (feed.id(), name));
                feed.came(*id, Kind::Midi, name, None);
            }
        }
    }

    fn read(&mut self, feed: &Feed) {
        let Some(ear) = &self.ear else { return };
        let (all, news) = ear.events();
        if news {
            self.look(feed);
        }
        for (from, m) in all {
            if let (Some((id, _)), Some((control, what))) = (self.from.get(&from), midi::message(&m)) {
                feed.did(*id, control, what);
            }
        }
    }
}

impl Ear {
    fn open() -> Option<Ear> {
        // ALSA would complain in the terminal
        if !Path::new("/dev/snd/seq").exists() {
            return None;
        }
        let seq = Seq::open(None, Some(alsa::Direction::Capture), true).ok()?;
        seq.set_client_name(c"rustcut").ok()?;
        // the clock of some devices comes a hundred times a second and would wake us each time
        WANTED.iter().chain(&NEWS).for_each(|t| _ = seq.set_client_event_filter(*t as i32));
        let port = seq
            .create_simple_port(c"rustcut", PortCap::WRITE | PortCap::SUBS_WRITE, PortType::MIDI_GENERIC | PortType::APPLICATION)
            .ok()?;
        let me = Addr { client: seq.client_id().ok()?, port };
        let list = (&seq, Some(alsa::Direction::Capture)).get().ok()?;
        let files = list.iter().map(|p| p.fd).collect();
        let e = Ear { seq, me, hears: BTreeSet::new(), files };
        e.hear(Addr::system_announce());
        Some(e)
    }
    fn hear(&self, from: Addr) -> bool {
        let Ok(s) = PortSubscribe::empty() else { return false };
        s.set_sender(from);
        s.set_dest(self.me);
        self.seq.subscribe_port(&s).is_ok()
    }

    fn there(&self) -> BTreeMap<(i32, i32), String> {
        let mut there = BTreeMap::new();
        for c in ClientIter::new(&self.seq) {
            let (client, name) = (c.get_client(), c.get_name().unwrap_or_default().to_string());
            // 0 is the system. What PipeWire has there only repeats the others, and "Midi Through" what somebody sends into it
            if client == 0 || client == self.me.client || name.starts_with("PipeWire") || name == "Midi Through" {
                continue;
            }
            let can = |caps: PortCap| caps.contains(PortCap::READ | PortCap::SUBS_READ) && !caps.contains(PortCap::NO_EXPORT);
            let ports: Vec<_> = PortIter::new(&self.seq, client).filter(|p| can(p.get_capability())).collect();
            for p in &ports {
                let name = if ports.len() > 1 { p.get_name().unwrap_or(&name).to_string() } else { name.clone() };
                there.insert((client, p.get_port()), name);
            }
        }
        there
    }

    /// Some were fetched and not looked at, `poll` knows nothing of those.
    fn more(&self) -> bool {
        self.seq.input().event_input_pending(false).is_ok_and(|n| n > 0)
    }

    /// what came, as the bytes it was, and whether somebody came or went
    fn events(&self) -> (Vec<((i32, i32), [u8; 3])>, bool) {
        let (mut out, mut news) = (vec![], false);
        let mut input = self.seq.input();
        for _ in 0..MOST {
            let e = match input.event_input() {
                Ok(e) => e,
                // too much at once, something is missing
                Err(e) if e.errno() == libc::ENOSPC => {
                    news = true;
                    continue;
                }
                Err(_) => return (out, news),
            };
            let (from, kind) = (e.get_source(), e.get_type());
            news |= NEWS.contains(&kind);
            let bytes = if let Some(n) = e.get_data::<EvNote>() {
                let status = if kind == EventType::Noteon { 0x90 } else { 0x80 };
                [status | n.channel & 15, n.note & 127, n.velocity & 127]
            } else if let Some(c) = e.get_data::<EvCtrl>() {
                let (n, v) = ((c.param & 127) as u8, (c.value & 127) as u8);
                match kind {
                    EventType::Controller => [0xb0 | c.channel & 15, n, v],
                    EventType::Pgmchange => [0xc0 | c.channel & 15, v, 0],
                    EventType::Pitchbend => {
                        let v = (c.value + 8192).clamp(0, 16383);
                        [0xe0 | c.channel & 15, (v & 127) as u8, (v >> 7) as u8]
                    }
                    _ => continue,
                }
            } else {
                continue;
            };
            out.push(((from.client, from.port), bytes));
        }
        (out, news)
    }
}
