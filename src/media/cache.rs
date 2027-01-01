use crate::lock::Mutex;
use crate::model::away;
use std::fs;
use std::io::{ErrorKind, Result, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant, SystemTime};

// Open files and queued cleanups must use the same folder for the whole session.
static CUSTOM: OnceLock<Option<PathBuf>> = OnceLock::new();
const FOLDER: &str = "rustcut-cache";
const OWNER: &[u8] = b"rustcut cache\n";

pub fn start_cache(parent: &Path) {
    CUSTOM.get_or_init(|| probe(parent, away::PATIENCE, |p| prepare_cache(p, false)));
}

// Only the caller chooses the cache. An answer from a sleeping disk can come too late.
fn probe(parent: &Path, wait: Duration, ask: fn(&Path) -> Result<PathBuf>) -> Option<PathBuf> {
    if parent.as_os_str().is_empty() {
        return None;
    }
    away::each(vec![parent.to_owned()], wait, ask).remove(parent)?.ok()
}

pub fn cache_dir() -> PathBuf {
    CUSTOM.get().cloned().flatten().unwrap_or_else(|| cache_at(Path::new("")))
}

pub fn cache_at(parent: &Path) -> PathBuf {
    if parent.as_os_str().is_empty() {
        our_dir("LOCALAPPDATA", "Library/Caches", ("XDG_CACHE_HOME", ".cache"))
    } else {
        parent.join(FOLDER)
    }
}

fn plain(path: &Path) -> Result<fs::Metadata> {
    let m = path.symlink_metadata()?;
    if m.is_symlink() { Err(ErrorKind::InvalidInput.into()) } else { Ok(m) }
}

fn owned(dir: &Path) -> bool {
    let mark = dir.join(".rustcut");
    plain(dir).is_ok_and(|m| m.is_dir())
        && plain(&mark).is_ok_and(|m| m.is_file() && m.len() == OWNER.len() as u64)
        && fs::read(mark).is_ok_and(|bytes| bytes == OWNER)
}

/// A removable disk or a folder on it may have changed since startup.
pub fn cache_subdir(dir: &Path) -> Result<&Path> {
    if dir.parent().is_some_and(|root| root.ends_with(FOLDER) && !owned(root)) {
        return Err(ErrorKind::PermissionDenied.into());
    }
    if let Err(e) = fs::create_dir(dir)
        && e.kind() != ErrorKind::AlreadyExists
    {
        return Err(e);
    }
    if !plain(dir)?.is_dir() {
        return Err(ErrorKind::NotADirectory.into());
    }
    for entry in fs::read_dir(dir)? {
        let m = plain(&entry?.path())?;
        if !m.is_file() && !m.is_dir() {
            return Err(ErrorKind::InvalidInput.into());
        }
    }
    Ok(dir)
}

/// Only claim a new folder when the user chooses it, never on a missing drive at startup.
pub fn prepare_cache(parent: &Path, create: bool) -> Result<PathBuf> {
    if !parent.is_absolute() || parent.to_str().is_none() || !parent.metadata()?.is_dir() {
        return Err(ErrorKind::InvalidInput.into());
    }
    let dir = cache_at(parent);
    if create && !dir.try_exists()? {
        fs::create_dir(&dir)?;
        fs::File::create_new(dir.join(".rustcut"))?.write_all(OWNER)?;
    }
    if !owned(&dir) {
        return Err(ErrorKind::AlreadyExists.into());
    }
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            continue;
        }
        if !matches!(entry.file_name().to_str(), Some("projects" | "templates")) || !plain(&entry.path())?.is_dir() {
            return Err(ErrorKind::InvalidInput.into());
        }
    }
    let probe = dir.join(format!(".write-{}", std::process::id()));
    fs::File::create_new(&probe)?;
    fs::remove_file(probe)?;
    Ok(dir)
}

/// Where a system wants a program to keep things: Windows says it in a variable, a Mac has a fixed place in the home
/// folder, Linux has both.
pub fn our_dir(windows: &str, mac: &str, linux: (&str, &str)) -> PathBuf {
    let (told, usual) = if cfg!(windows) {
        (std::env::var_os(windows), linux.1)
    } else if cfg!(target_os = "macos") {
        (None, mac)
    } else {
        (std::env::var_os(linux.0), linux.1)
    };
    let base = told.map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(usual)));
    let dir = base.unwrap_or_else(std::env::temp_dir).join("rustcut");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn cached(dir: &Path) -> Vec<(SystemTime, u64, PathBuf)> {
    // A removable disk may have been replaced since startup.
    if dir.ends_with(FOLDER) && !owned(dir) {
        return vec![];
    }
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
    files
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|x| ["sound", "pcm", "proxy", "steady", "people", "heard", "find", "mov", "part"].iter().any(|k| x == *k))
        })
        .filter_map(|e| {
            let m = e.metadata().ok().filter(|m| m.is_file())?;
            Some((m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len(), e.path()))
        })
        .collect()
}

pub fn cache_size() -> u64 {
    cached(&cache_dir()).iter().map(|f| f.1).sum()
}

/// Drop what was not used for longest until the cache is at most `max` bytes. Files that a rustcut window
/// has open are locked and stay, and so do those still being written.
pub fn clean_cache(max: u64) {
    clean(&cache_dir(), max);
}

/// Keeps a folder below a limit while files are made in it.
struct Tidy {
    /// bytes, nothing is deleted before somebody has set it
    most: AtomicU64,
    waits: AtomicBool,
    last: Mutex<Option<Instant>>,
}
static CACHE: Tidy = Tidy::new();

impl Tidy {
    const fn new() -> Tidy {
        Tidy { most: AtomicU64::new(u64::MAX), waits: AtomicBool::new(false), last: Mutex::new(None) }
    }
    /// A file was made: clean in the background, at once or when `every` has gone by since the last time. All that are made until
    /// then are looked at together.
    fn grew(&'static self, dir: PathBuf, every: Duration) {
        if self.most.load(Relaxed) == u64::MAX || self.waits.swap(true, Relaxed) {
            return;
        }
        std::thread::spawn(move || {
            let last = *self.last.lock().unwrap();
            std::thread::sleep(last.map_or(Duration::ZERO, |l| every.saturating_sub(l.elapsed())));
            *self.last.lock().unwrap() = Some(Instant::now());
            // before looking: whoever comes from now on may be too late for this look
            self.waits.store(false, Relaxed);
            clean(&dir, self.most.load(Relaxed));
        });
    }
}

/// From now on the cache is kept at `max` bytes, see `cache_grew`.
pub fn limit_cache(max: u64) {
    CACHE.most.store(max, Relaxed);
}
/// Say so after a file was put there. It may be called for each one.
pub fn cache_grew() {
    CACHE.grew(cache_dir(), Duration::from_secs(60));
}

pub(super) fn clean(dir: &Path, max: u64) {
    // Sounds with 16 bit, from before 0.3.0-beta.8. An older rustcut beside this one still makes and uses them
    let old = |f: &(SystemTime, u64, PathBuf)| {
        let most = f.2.extension().and_then(|x| [("pcm", OLD), ("find", SEEN)].into_iter().find(|o| x == o.0));
        most.is_some_and(|o| f.0.elapsed().unwrap_or_default() > o.1)
    };
    let mut files = cached(dir);
    files.retain(|f| !(old(f) && drop_unused(&f.2)));
    // a few MB at most, and nothing here takes longer to make
    files.retain(|f| f.2.extension().is_none_or(|x| x != "find"));
    files.sort();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    for (when, len, path) in files {
        if total <= max {
            break;
        }
        // "x.part", and "x.part.mov" of a baked clip
        let writing = path.file_name().is_some_and(|n| n.to_string_lossy().contains(".part"))
            && when.elapsed().unwrap_or_default() < Duration::from_secs(600);
        if !writing && drop_unused(&path) {
            total -= len;
        }
    }
}

/// so long after an older rustcut has used one
const OLD: Duration = Duration::from_secs(2 * 86400);
/// and what was seen in a file that is in no project any more
const SEEN: Duration = Duration::from_secs(365 * 86400);

/// Delete a file that no rustcut has open.
fn drop_unused(path: &Path) -> bool {
    let free = std::fs::File::open(path).is_ok_and(|f| f.try_lock().is_ok());
    let gone = free && std::fs::remove_file(path).is_ok();
    if gone && path.extension().is_some_and(|x| x == "pcm") && plain(&path.with_extension("gain")).is_ok_and(|m| m.is_file()) {
        let _ = std::fs::remove_file(path.with_extension("gain"));
    }
    gone
}

/// bytes that are free where this folder is, or will be
pub fn free_space(dir: &Path) -> Option<u64> {
    let dir = dir.ancestors().find(|d| d.is_dir())?;
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetDiskFreeSpaceExW(dir: *const u16, free: *mut u64, all: *mut u64, empty: *mut u64) -> i32;
        }
        let name: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(dir.as_os_str()).chain([0]).collect();
        let mut free = 0;
        // SAFETY: the name ends with a zero, and the two numbers that are not wanted may be nowhere
        let ok = unsafe { GetDiskFreeSpaceExW(name.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
        (ok != 0).then_some(free)
    }
    #[cfg(not(windows))]
    {
        let out = std::process::Command::new("df").arg("-Pk").arg(dir).stderr(std::process::Stdio::null()).output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        // from the back, the name of a disk can have spaces
        let words: Vec<&str> = text.lines().nth(1)?.split_whitespace().collect();
        let used = words.iter().position(|w| w.ends_with('%'))?;
        words.get(used.checked_sub(1)?)?.parse::<u64>().ok().map(|k| k * 1024)
    }
}

#[test]
fn custom_cache_stays_inside_its_own_folder() {
    let d = crate::media::tests::dir("custom-cache");
    let parent = d.join("Видео");
    assert!(prepare_cache(&parent, false).is_err() && !parent.exists());
    fs::create_dir(&parent).unwrap();
    let unrelated = parent.join("recording.sound");
    fs::write(&unrelated, b"keep").unwrap();
    let dir = prepare_cache(&parent, true).unwrap();
    assert_eq!(dir, parent.join("rustcut-cache"));
    fs::write(dir.join("a.sound"), [0; 20]).unwrap();
    fs::write(dir.join("b.proxy"), [0; 10]).unwrap();
    fs::write(dir.join("b.gain"), b"keep").unwrap();
    fs::write(dir.join("c.part"), [0; 5]).unwrap();
    let used = fs::File::open(dir.join("a.sound")).unwrap();
    used.try_lock_shared().unwrap();
    let again = prepare_cache(&parent, false).unwrap();
    assert_eq!(cached(&again).iter().map(|f| f.1).sum::<u64>(), 35);
    clean(&again, 0);
    assert!(!dir.join("b.proxy").exists() && dir.join("a.sound").exists() && dir.join("c.part").exists());
    assert_eq!(fs::read(dir.join("b.gain")).unwrap(), b"keep");
    assert_eq!(fs::read(unrelated).unwrap(), b"keep");
    drop(used);
    crate::media::tests::clear(&d);
}

#[test]
fn what_was_seen_stays_for_a_year() {
    let d = crate::media::tests::dir("seen-cache");
    for (name, days) in [("new.find", 300), ("old.find", 400), ("new.proxy", 1)] {
        fs::write(d.join(name), [0; 10]).unwrap();
        let file = fs::File::options().write(true).open(d.join(name)).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(days * 86400)).unwrap();
    }
    clean(&d, 0);
    assert_eq!(["new.find", "old.find", "new.proxy"].map(|n| d.join(n).exists()), [true, false, false]);
    crate::media::tests::clear(&d);
}

#[test]
fn a_late_cache_answer_leaves_the_default_in_use() {
    use std::sync::mpsc::{Sender, channel};
    static DONE: OnceLock<Sender<PathBuf>> = OnceLock::new();
    let (tx, rx) = channel();
    DONE.set(tx).unwrap();
    let d = crate::media::tests::dir("late-cache");
    let dir = prepare_cache(&d, true).unwrap();
    let slow = |p: &Path| {
        std::thread::sleep(Duration::from_millis(100));
        let answer = prepare_cache(p, false)?;
        DONE.get().unwrap().send(answer.clone()).unwrap();
        Ok(answer)
    };
    let session = OnceLock::new();
    assert_eq!(session.get_or_init(|| probe(&d, Duration::from_millis(10), slow)), &None);
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), dir);
    assert_eq!(session.get_or_init(|| Some(dir)), &None);
    crate::media::tests::clear(&d);
}

#[cfg(unix)]
#[test]
fn the_chosen_folder_can_be_a_link() {
    let d = crate::media::tests::dir("linked-parent");
    let disk = d.join("disk");
    let link = d.join("Videos");
    fs::create_dir(&disk).unwrap();
    std::os::unix::fs::symlink(&disk, &link).unwrap();
    assert_eq!(prepare_cache(&link, true).unwrap(), cache_at(&link));
    assert!(cache_at(&disk).join(".rustcut").is_file());
    assert_eq!(probe(&link, away::PATIENCE, |p| prepare_cache(p, false)), Some(cache_at(&link)));
    crate::media::tests::clear(&d);
}

#[test]
fn another_folder_is_not_a_cache() {
    let d = crate::media::tests::dir("unowned");
    let dir = cache_at(&d);
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("my.pcm"), b"keep").unwrap();
    assert_eq!(prepare_cache(&d, true).unwrap_err().kind(), ErrorKind::AlreadyExists);
    assert!(prepare_cache(&d, false).is_err());
    assert!(!dir.join(".rustcut").exists());
    clean(&dir, 0);
    assert_eq!(fs::read(dir.join("my.pcm")).unwrap(), b"keep");
    assert!(cache_subdir(&dir.join("templates")).is_err() && !dir.join("templates").exists());
    #[cfg(unix)]
    {
        let parent = d.join("links");
        fs::create_dir(&parent).unwrap();
        fs::write(dir.join(".rustcut"), OWNER).unwrap();
        std::os::unix::fs::symlink(&dir, cache_at(&parent)).unwrap();
        assert!(prepare_cache(&parent, true).is_err());
        std::os::unix::fs::symlink(&parent, dir.join("projects")).unwrap();
        assert_eq!(prepare_cache(&d, false).unwrap_err().kind(), ErrorKind::InvalidInput);
        assert!(cache_subdir(&dir.join("projects")).is_err());
        std::os::unix::fs::symlink(dir.join("my.pcm"), d.join("link.proxy")).unwrap();
        clean(&d, 0);
        assert!(d.join("link.proxy").is_symlink());
    }
    crate::media::tests::clear(&d);
}

#[test]
fn cleaning_leaves_what_is_in_use() {
    let d = crate::media::tests::dir("cache");
    let old = SystemTime::now() - Duration::from_secs(5000);
    for (i, name) in ["a.sound", "b.proxy", "c.sound", "new.part", "old.part", "note.txt"].iter().enumerate() {
        std::fs::write(d.join(name), [0; 100]).unwrap();
        let f = std::fs::File::options().append(true).open(d.join(name)).unwrap();
        f.set_modified(if *name == "new.part" { SystemTime::now() } else { old + Duration::from_secs(i as u64) }).unwrap();
    }
    let left = || {
        let mut n: Vec<_> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        n.sort();
        n.join(" ")
    };
    let used = std::fs::File::open(d.join("a.sound")).unwrap();
    used.try_lock_shared().unwrap();
    clean(&d, 400);
    assert_eq!(left(), "a.sound c.sound new.part note.txt old.part");
    clean(&d, 0);
    assert_eq!(left(), "a.sound new.part note.txt");
    // unlock, closing is not enough: another test process holds a copy
    used.unlock().unwrap();
    clean(&d, 0);
    assert_eq!(left(), "new.part note.txt");
    // the 16 bit sounds of older versions: they count, and go once nobody has used them for two days, however much room there is
    for (name, days) in [("used.pcm", 1), ("left.pcm", 3), ("left.gain", 3), ("own.sound", 3)] {
        std::fs::write(d.join(name), [0; 100]).unwrap();
        let f = std::fs::File::options().append(true).open(d.join(name)).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(days * 86400)).unwrap();
    }
    assert_eq!(cached(&d).iter().map(|f| f.1).sum::<u64>(), 400);
    clean(&d, 1 << 30);
    assert_eq!(left(), "new.part note.txt own.sound used.pcm");
    clean(&d, 0);
    assert_eq!(left(), "new.part note.txt");
    crate::media::tests::clear(&d);
}

#[test]
fn the_limit_holds_while_files_are_made() {
    static OWN: Tidy = Tidy::new();
    let d = crate::media::tests::dir("tidy");
    let put = |name: &str, age: u64| {
        std::fs::write(d.join(name), [0; 100]).unwrap();
        let f = std::fs::File::options().append(true).open(d.join(name)).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(age)).unwrap();
        OWN.grew(d.clone(), Duration::from_millis(1500));
    };
    let sizes = || cached(&d).len();
    let until = |n: usize| (0..500).any(|_| sizes() == n || std::thread::sleep(Duration::from_millis(20)) != ());
    put("a.sound", 90);
    put("b.sound", 80);
    put("c.sound", 70);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(sizes(), 3, "nobody has set a limit");
    OWN.most.store(200, Relaxed);
    // the oldest is in use
    let used = std::fs::File::open(d.join("a.sound")).unwrap();
    used.try_lock_shared().unwrap();
    put("d.sound", 60);
    assert!(until(2) && d.join("a.sound").exists() && d.join("d.sound").exists());
    // not again so soon, but then for all of them
    let begin = Instant::now();
    (0..5).for_each(|i| put(&format!("{i}.sound"), 50 - i));
    std::thread::sleep(Duration::from_millis(100));
    if begin.elapsed() < Duration::from_millis(700) {
        assert_eq!(sizes(), 7);
    }
    assert!(until(2) && d.join("a.sound").exists() && d.join("4.sound").exists());
    used.unlock().unwrap();
    crate::media::tests::clear(&d);
}
