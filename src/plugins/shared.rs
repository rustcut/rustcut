//! The memory that rustcut and the process of a plugin both see: a ring of chunks on their way there, and one on the way back.
//! Every chunk has a number that never comes again, so what comes too late is never taken for something new.
use crate::audio::{CHUNK, Chunk};
use memmap2::MmapMut;
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::*};

/// chunks that can be on their way
pub const SLOTS: u32 = 32;
/// chunks up to this number were handed out
pub const ASKED: usize = 0;
/// The first chunk of a new piece of sound: what is before it has nothing to do with it.
pub const FROM: usize = 1;
/// the other side has to say when this many are done, 0 for never
pub const WANTED: usize = 2;
/// nobody works, a line has to wake them. Only in the memory of a process.
pub const SLEEPS: usize = 3;
/// 1 while the plugin is being told something: the chunks that wait are for how it is afterwards
pub const CHANGES: usize = 4;
/// The last piece the plugin was too busy for, from this chunk to before that one: what was turned in them it has never seen.
const LOST: [usize; 2] = [5, 6];
/// for each place in the ring the number of the chunk that came back, plus one
const MADE: usize = 16;
/// for each place how many samples the plugin was late when it made that chunk, or `ERRS`
const LATE: usize = MADE + SLOTS as usize;
/// the plugin said that it could not
pub const ERRS: u32 = u32::MAX;
const NUMBERS: usize = 512;
const CHUNKS: usize = 2 * SLOTS as usize * size_of::<Chunk>();
/// Values of the plugin that change with a chunk: how many, then the number and the value of each.
type Turns = [[u32; 2]; 256];
/// where a chunk is on the timeline
#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(C)]
pub struct Moment {
    /// samples from its start
    pub sample: f64,
    /// a beat is a quarter of a bar
    pub beats: f64,
    /// beats per minute
    pub bpm: f64,
}
impl Moment {
    pub const NONE: Moment = Moment { sample: 0.0, beats: 0.0, bpm: 120.0 };
    /// the beat with which its bar has begun
    pub fn bar(&self) -> f64 {
        (self.beats / 4.0).floor() * 4.0
    }
}
const TURNS: usize = SLOTS as usize * size_of::<Turns>();
const BYTES: usize = NUMBERS + CHUNKS + TURNS + SLOTS as usize * size_of::<Moment>();

pub struct Shared {
    map: MmapMut,
    /// whoever made it deletes it
    file: Option<PathBuf>,
}

impl Shared {
    pub fn new() -> std::io::Result<Shared> {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = Path::new("/dev/shm");
        let dir = if dir.is_dir() { dir.into() } else { std::env::temp_dir() };
        #[cfg(windows)]
        clean(&dir);
        let path = dir.join(format!("rustcut-plugin-{}-{}", std::process::id(), N.fetch_add(1, Relaxed)));
        let mut how = OpenOptions::new();
        // everybody can write into these folders, and could have put a link there
        how.read(true).write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut how, 0o600);
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::attributes(&mut how, 0x100); // temporary: Windows need not write it to the disk
        _ = std::fs::remove_file(&path);
        let f = how.open(&path)?;
        f.set_len(BYTES as u64)?;
        Shared::map(&f, Some(path))
    }
    pub fn open(path: &Path) -> std::io::Result<Shared> {
        let f = OpenOptions::new().read(true).write(true).open(path)?;
        if f.metadata()?.len() != BYTES as u64 {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        Shared::map(&f, None)
    }
    fn map(f: &std::fs::File, file: Option<PathBuf>) -> std::io::Result<Shared> {
        // SAFETY: only these two processes know the file and none of them makes it shorter. What is in it is read as atomics or
        // copied out, never borrowed.
        Ok(Shared { map: unsafe { MmapMut::map_mut(f)? }, file })
    }
    /// The other side has opened it, so nobody needs its name any more, and none stays behind when rustcut is killed.
    pub fn is_open(&self) {
        #[cfg(unix)]
        self.file.iter().for_each(|f| _ = std::fs::remove_file(f));
    }
    pub fn path(&self) -> &Path {
        self.file.as_deref().unwrap_or(Path::new(""))
    }

    pub fn at(&self, i: usize) -> &AtomicU32 {
        assert!(i < NUMBERS / 4);
        // SAFETY: the map begins at a page, and these bytes are only touched as atomics
        unsafe { &*self.map.as_ptr().cast::<AtomicU32>().add(i) }
    }
    fn place(&self, back: bool, k: u32) -> *mut Chunk {
        // SAFETY: there is room for two rings behind the numbers, see BYTES
        unsafe { self.map.as_ptr().add(NUMBERS).cast_mut().cast::<Chunk>().add((k % SLOTS + back as u32 * SLOTS) as usize) }
    }
    fn read(&self, back: bool, k: u32) -> Chunk {
        // SAFETY: any bytes are numbers. When the other side writes here meanwhile the chunk is one that came too late, and thrown away
        unsafe { self.place(back, k).read_volatile() }
    }
    fn write(&self, back: bool, k: u32, chunk: &Chunk) {
        // SAFETY: each of the rings has only one side that writes
        unsafe { self.place(back, k).write_volatile(*chunk) }
    }

    fn turns(&self, k: u32) -> *mut Turns {
        // SAFETY: there is room for them behind the chunks, see BYTES
        unsafe { self.map.as_ptr().add(NUMBERS + CHUNKS).cast_mut().cast::<Turns>().add((k % SLOTS) as usize) }
    }

    fn place_of_moment(&self, k: u32) -> *mut Moment {
        // SAFETY: there is room for them behind the values, see BYTES, and all before is a multiple of eight bytes
        unsafe { self.map.as_ptr().add(NUMBERS + CHUNKS + TURNS).cast_mut().cast::<Moment>().add((k % SLOTS) as usize) }
    }
    pub fn moment(&self, k: u32) -> Moment {
        // SAFETY: any bytes are numbers, and `hand` has written them before it said that the chunk is there
        unsafe { self.place_of_moment(k).read_volatile() }
    }

    /// `turned` are values that are other ones from this chunk on, 255 at most.
    pub fn hand(&self, k: u32, chunk: &Chunk, turned: &[(u32, f32)], at: Moment) {
        self.write(false, k, chunk);
        // SAFETY: as for the values below
        unsafe { self.place_of_moment(k).write_volatile(at) };
        let n = turned.len().min(255);
        let mut all: Turns = [[0; 2]; 256];
        all[0][0] = n as u32;
        all[1..].iter_mut().zip(turned).for_each(|(to, (id, v))| *to = [*id, v.to_bits()]);
        // SAFETY: only the side of rustcut writes here, and not into a chunk that is still waited for
        unsafe { self.turns(k).cast::<[u32; 2]>().copy_from_nonoverlapping(all.as_ptr(), n + 1) };
        self.at(ASKED).store(k + 1, SeqCst);
    }
    pub fn handed(&self, k: u32) -> Chunk {
        self.read(false, k)
    }
    pub fn turned(&self, k: u32) -> Vec<(u32, f32)> {
        // SAFETY: any bytes are numbers, and `hand` has written them before it said that the chunk is there
        let all = unsafe { self.turns(k).read_volatile() };
        all[1..].iter().take(all[0][0] as usize).map(|t| (t[0], f32::from_bits(t[1]))).collect()
    }
    /// Only the side of the plugin says this, and the end last: whoever reads it in between finds nothing.
    pub fn lose(&self, chunks: std::ops::Range<u32>) {
        self.at(LOST[0]).store(chunks.start, SeqCst);
        self.at(LOST[1]).store(chunks.end, SeqCst);
    }
    pub fn lost(&self) -> std::ops::Range<u32> {
        let end = self.at(LOST[1]).load(SeqCst);
        self.at(LOST[0]).load(SeqCst)..end
    }
    /// `late` in samples, or `ERRS`.
    pub fn give(&self, k: u32, chunk: &Chunk, late: u32) {
        self.write(true, k, chunk);
        self.at(LATE + (k % SLOTS) as usize).store(late, SeqCst);
        self.at(MADE + (k % SLOTS) as usize).store(k + 1, SeqCst);
    }
    pub fn is_back(&self, k: u32) -> bool {
        self.at(MADE + (k % SLOTS) as usize).load(SeqCst) == k + 1
    }
    /// The chunk and what `give` said about it, None when it is not back.
    pub fn back(&self, k: u32) -> Option<(Chunk, u32)> {
        self.is_back(k).then(|| (self.read(true, k), self.at(LATE + (k % SLOTS) as usize).load(SeqCst)))
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // Windows deletes it only after the last one has let go
        self.file.iter().for_each(|f| _ = std::fs::remove_file(f));
    }
}

/// Windows can not delete a file that is open, so what stood behind when rustcut was killed goes the next day.
#[cfg(windows)]
fn clean(dir: &Path) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let old =
            |f: &std::fs::DirEntry| f.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() > 86400));
        let ours = |f: &std::fs::DirEntry| f.file_name().to_string_lossy().starts_with("rustcut-plugin-");
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|f| ours(f) && old(f))
            .for_each(|f| _ = std::fs::remove_file(f.path()));
    });
}

// a 32 bit program reads the same memory, so nothing in it may depend on that
const _: () = assert!(BYTES == 197_888 && size_of::<Chunk>() == 2048 && size_of::<Turns>() == 2048 && size_of::<AtomicU32>() == 4);
const _: () = assert!(CHUNK == 256 && MADE == 16 && LATE == 48 && SLOTS == 32 && NUMBERS == 512 && CHUNKS == 131_072);
