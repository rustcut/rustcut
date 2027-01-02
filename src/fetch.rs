//! Files that a tool needs and that are too large for everybody's download: what a computer has learned to listen or to
//! look with. Each is fetched once, when somebody clicks on a button that says how large it is and where it comes from
//! (ui/fetching.rs). After that the tool works without the internet.
//!
//! A new one is an entry in `ALL`. `state` says how far it is, `path` where it is once all of it is there and right.
use crate::lock::Mutex;
use crate::media::our_dir;
use crate::update;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(PartialEq, Debug)]
pub struct Item {
    /// what it is called here, and at the end of its address
    pub file: &'static str,
    pub name: &'static str,
    /// what it is for, in one sentence
    pub about: &'static str,
    /// its address without the file. It names one version for good, or the sum would be wrong one day
    from: &'static str,
    pub size: u64,
    sha256: &'static str,
}

const WHISPER: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/";
const PARAKEET: &str = "https://huggingface.co/ggml-org/parakeet-GGUF/resolve/35156454d1a39de06863303dd209fd2bed6ee079/";

// Only from its authors, and never in our package: docs/DECISIONS.md says what is known about its licence
const MATTING: &str = "https://github.com/PeterL1n/RobustVideoMatting/releases/download/v1.0.0/";

// Meta puts code and weights under Apache-2.0
const EDGETAM: &str = "https://huggingface.co/facebook/EdgeTAM/resolve/14d7ecc48c656b94e5184519f698cd5386c5a2bf/";

// Meta puts code and weights under MIT, and says so to those who want to earn money with it: docs/DECISIONS.md
const FISSION: &str = "https://huggingface.co/facebook/stem-fission/resolve/42d524af9997186360cc6a5dcc227c6100ac178a/";

// Google puts code and weights under Apache-2.0. Ours to host, as tools/find.py has made them a quarter as large
const OURS: &str = "https://github.com/rustcut/rustcut/releases/download/models/";

pub static ALL: [Item; 7] = [
    Item {
        file: "ggml-parakeet-tdt-0.6b-v3-q4_k.bin",
        name: "Parakeet, by NVIDIA",
        about: "Writes down what is said in 25 European languages",
        from: PARAKEET,
        size: 415_611_879,
        sha256: "8b205b8b39c6535e153de6fb11c51db46125d45c4f16ba496fe41a0fe71b885e",
    },
    Item {
        file: "ggml-large-v3-turbo-q5_0.bin",
        name: "Whisper, by OpenAI",
        about: "Writes down what is said in 99 languages",
        from: WHISPER,
        size: 574_041_195,
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
    },
    Item {
        file: "rvm_mobilenetv3_fp16.onnx",
        name: "Robust Video Matting, by Lin, Yang, Saleemi and Sengupta",
        about: "Finds people in a video, to remove the background",
        from: MATTING,
        size: 7_503_483,
        sha256: "6a0d5ce6cc17702613be548559879b4521ed424cfe14ddc48d1acaa44d616f64",
    },
    Item {
        file: "edgetam.pt",
        name: "EdgeTAM, by Meta",
        about: "Finds what you click on in a video, and follows it",
        from: EDGETAM,
        size: 56_116_523,
        sha256: "ed2d4850b8792c239689b043c47046ec239b6e808a3d9b6ae676c803fd8780df",
    },
    Item {
        file: "stem-fission-v1-Small-encoder-da2aaa09.pt",
        name: "Stem Fission, by Meta, file 1 of 2",
        about: "Splits a song into voice, drums, bass and the rest",
        from: FISSION,
        size: 1_612_655_987,
        sha256: "da2aaa09c546e89a4cb7329797e0dc8c7430befb42652e62fe184f6b71b3ceee",
    },
    Item {
        file: "stem-fission-v1-Small-separator-967e9642.pt",
        name: "Stem Fission, by Meta, file 2 of 2",
        about: "Splits a song into voice, drums, bass and the rest",
        from: FISSION,
        size: 161_745_483,
        sha256: "967e9642af28005e741453542be00846cccb0dbd58bff67c0164514f60ebcef3",
    },
    Item {
        file: "siglip2-b32-256-int8.safetensors",
        name: "SigLIP 2, by Google",
        about: "Finds footage by describing what is in it",
        from: OURS,
        size: 382_137_111,
        sha256: "ef0df5f4a9073815bd6cf899078c9a55d8140763cf423b232ba30c6bc1f74048",
    },
];
/// the one that finds people
pub static PEOPLE: &Item = &ALL[2];
/// the one that finds things
pub static THINGS: &Item = &ALL[3];
/// the two that take a song apart
pub static SONGS: [&Item; 2] = [&ALL[4], &ALL[5]];
/// the one that finds footage by words
pub static FOOTAGE: &Item = &ALL[6];

#[derive(Clone, PartialEq, Debug)]
pub enum State {
    Absent,
    /// so many bytes are here, somebody stopped it or the line broke
    Part(u64),
    Loading(u64),
    /// all of it is here, is it the right one?
    Checking,
    Here,
    Failed(String),
}

/// what is going on with a file, by where it will be
struct Job {
    stop: Arc<AtomicBool>,
    checking: bool,
    error: Option<String>,
}
static JOBS: Mutex<Option<HashMap<PathBuf, Job>>> = Mutex::new(None);

fn job<T>(at: &Path, look: impl FnOnce(&mut Job) -> T) -> Option<T> {
    JOBS.lock().unwrap().as_mut()?.get_mut(at).map(look)
}

/// Not the cache: that may be emptied by anybody at any time, and these are hundreds of MB.
pub fn folder() -> PathBuf {
    let dir = our_dir("LOCALAPPDATA", "Library/Application Support", ("XDG_DATA_HOME", ".local/share")).join("models");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn part(at: &Path) -> PathBuf {
    let mut name = at.as_os_str().to_owned();
    name.push(".part");
    name.into()
}
fn length(p: &Path) -> u64 {
    std::fs::metadata(p).map_or(0, |m| m.len())
}

/// How far several files are that only work together.
pub fn together(all: &[&Item]) -> State {
    all_of(all.iter().map(|i| (i.state(), i.size)).collect())
}
fn all_of(states: Vec<(State, u64)>) -> State {
    let got = |(s, size): &(State, u64)| match s {
        State::Here | State::Checking => *size,
        State::Part(n) | State::Loading(n) => *n,
        _ => 0,
    };
    let sum = states.iter().map(got).sum();
    let is = |f: fn(&State) -> bool| states.iter().any(|s| f(&s.0));
    match () {
        _ if is(|s| matches!(s, State::Loading(_))) => State::Loading(sum),
        _ if is(|s| *s == State::Checking) => State::Checking,
        _ if is(|s| matches!(s, State::Failed(_))) => states.into_iter().map(|s| s.0).find(|s| matches!(s, State::Failed(_))).unwrap(),
        _ if !is(|s| *s != State::Here) => State::Here,
        _ if sum > 0 => State::Part(sum),
        _ => State::Absent,
    }
}

impl Item {
    /// who sends it, for the button that fetches it
    pub fn host(&self) -> &str {
        self.from.split('/').nth(2).unwrap_or(self.from)
    }
    pub fn path(&self) -> Option<PathBuf> {
        self.path_in(&folder())
    }
    fn path_in(&self, dir: &Path) -> Option<PathBuf> {
        // it got its name after its sum was right. Somebody may also have put it there by hand
        Some(dir.join(self.file)).filter(|p| length(p) == self.size)
    }

    /// All of it, None when it is not here or not what its authors made.
    pub fn read(&self) -> Option<Vec<u8>> {
        self.path().filter(|_| self.right()).and_then(|p| std::fs::read(p).ok())
    }

    /// Is it still what its authors made? Reads all of it the first time in every run, so not for the thread of the window. One
    /// that is not is thrown away, it can be fetched again.
    pub fn right(&self) -> bool {
        self.right_in(&folder())
    }
    fn right_in(&self, dir: &Path) -> bool {
        static SEEN: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);
        let Some(at) = self.path_in(dir) else { return false };
        let mut seen = SEEN.lock().unwrap();
        if seen.contains(&at) {
            return true;
        }
        // a disk that can not be read for a moment is no reason to throw it away
        let Ok(sum) = std::fs::File::open(&at).and_then(sha256) else { return false };
        let right = sum == self.sha256;
        if right {
            seen.push(at);
        } else {
            let _ = std::fs::remove_file(at);
        }
        right
    }

    pub fn state(&self) -> State {
        self.state_in(&folder())
    }
    fn state_in(&self, dir: &Path) -> State {
        let at = dir.join(self.file);
        let got = length(&part(&at));
        match job(&at, |j| (j.checking, j.error.clone())) {
            Some((_, Some(e))) => State::Failed(e),
            Some((true, _)) => State::Checking,
            Some(_) => State::Loading(got.min(self.size)),
            None if length(&at) == self.size => State::Here,
            None if got > 0 => State::Part(got.min(self.size)),
            None => State::Absent,
        }
    }

    /// Fetch it in the background, from where it stopped. `done` hears whether it is here now, it is not when somebody
    /// stopped it or when `state` says what went wrong.
    pub fn fetch(&'static self, done: impl FnOnce(bool) + Send + 'static) {
        let from = update::setting("RUSTCUT_MODELS", self.from);
        self.fetch_into(folder(), from, done);
    }
    fn fetch_into(&'static self, dir: PathBuf, from: String, done: impl FnOnce(bool) + Send + 'static) {
        let at = dir.join(self.file);
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut jobs = JOBS.lock().unwrap();
            let jobs = jobs.get_or_insert_default();
            if jobs.get(&at).is_some_and(|j| j.error.is_none()) {
                return; // it is on its way
            }
            jobs.insert(at.clone(), Job { stop: stop.clone(), checking: false, error: None });
        }
        std::thread::spawn(move || {
            let r = self.load(&at, &format!("{from}{}", self.file), &stop);
            let good = r.is_ok();
            if let Some(jobs) = &mut *JOBS.lock().unwrap() {
                match r {
                    Err(e) if !stop.load(Ordering::Relaxed) => _ = jobs.get_mut(&at).map(|j| j.error = Some(e)),
                    _ => _ = jobs.remove(&at),
                }
            }
            done(good);
        });
    }

    fn load(&self, at: &Path, url: &str, stop: &AtomicBool) -> Result<(), String> {
        let (part, plain) = (part(at), |e: std::io::Error| crate::model::plain(&e));
        // two windows that write into one file make rubbish. The system lets go of the lock when one of them crashes
        let lock = at.with_extension("lock");
        let held = std::fs::File::options().read(true).write(true).create(true).truncate(false).open(lock).map_err(plain)?;
        // a program that is being started has our open files for a moment, so one no is not enough
        let mine = (0..20).any(|_| held.try_lock().is_ok() || std::thread::sleep(std::time::Duration::from_millis(50)) != ());
        if !mine {
            return Err(t!("Another rustcut window is already downloading it").into());
        }
        if length(&part) > self.size {
            std::fs::remove_file(&part).map_err(plain)?;
        }
        if length(&part) < self.size {
            update::fetch(url, Some(&part), self.size, stop)?;
        }
        job(at, |j| j.checking = true);
        let sum = std::fs::File::open(&part).and_then(sha256).map_err(plain)?;
        if sum != self.sha256 {
            let _ = std::fs::remove_file(&part);
            return Err(t!("The download was not the right file, so it was deleted").into());
        }
        std::fs::rename(&part, at).map_err(plain)
    }

    /// What is here so far stays, `fetch` goes on from there.
    pub fn stop(&self) {
        job(&folder().join(self.file), |j| j.stop.store(true, Ordering::Relaxed));
    }

    /// Delete it, or what is here of it.
    pub fn remove(&self) -> Result<(), String> {
        self.remove_in(&folder())
    }
    fn remove_in(&self, dir: &Path) -> Result<(), String> {
        let at = dir.join(self.file);
        if job(&at, |j| j.error.is_none()) == Some(true) {
            return Err(tf!("{} is still downloading, stop it first", self.name));
        }
        JOBS.lock().unwrap().as_mut().map(|jobs| jobs.remove(&at));
        for p in [part(&at), at.with_extension("lock"), at] {
            if p.exists() {
                std::fs::remove_file(&p).map_err(|e| tf!("{} can't be deleted: {}", self.name, crate::model::plain(&e)))?;
            }
        }
        Ok(())
    }
}

/// The sum of a file as everybody writes it down (FIPS 180-4).
pub fn sha256(mut from: impl Read) -> std::io::Result<String> {
    // the first 32 bits behind the point of the cube roots of the first 64 primes, and of the square roots of the first 8
    let primes = || (2u32..).filter(|n| (2..*n).take_while(|d| d * d <= *n).all(|d| n % d != 0));
    let bits = |root: f64| (root.fract() * 4_294_967_296.0) as u32;
    let k: Vec<u32> = primes().take(64).map(|p| bits(f64::from(p).cbrt())).collect();
    let mut h: Vec<u32> = primes().take(8).map(|p| bits(f64::from(p).sqrt())).collect();
    let mut eat = |block: &[u8]| {
        let mut w = [0u32; 64];
        for (w, b) in w.iter_mut().zip(block.chunks_exact(4)) {
            *w = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        }
        for i in 16..64 {
            let (a, b) = (w[i - 15], w[i - 2]);
            let a = a.rotate_right(7) ^ a.rotate_right(18) ^ (a >> 3);
            let b = b.rotate_right(17) ^ b.rotate_right(19) ^ (b >> 10);
            w[i] = w[i - 16].wrapping_add(a).wrapping_add(w[i - 7]).wrapping_add(b);
        }
        let mut s = [0u32; 8];
        s.copy_from_slice(&h);
        for i in 0..64 {
            let [a, b, c, d, e, f, g, x] = s;
            let t = (e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25)).wrapping_add((e & f) ^ (!e & g));
            let t = t.wrapping_add(x).wrapping_add(k[i]).wrapping_add(w[i]);
            let u = (a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22)).wrapping_add((a & b) ^ (a & c) ^ (b & c));
            s = [t.wrapping_add(u), a, b, c, d.wrapping_add(t), e, f, g];
        }
        h.iter_mut().zip(s).for_each(|(h, s)| *h = h.wrapping_add(s));
    };
    let (mut buf, mut all) = (vec![0; 1 << 20], 0u64);
    loop {
        // whole blocks, only the last one may be shorter
        let mut n = 0;
        while n < buf.len() {
            match from.read(&mut buf[n..]) {
                Ok(0) => break,
                Ok(m) => n += m,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        all += n as u64;
        if n == buf.len() {
            buf.chunks_exact(64).for_each(&mut eat);
            continue;
        }
        let mut last = buf[..n].to_vec();
        last.push(0x80);
        last.resize((last.len() + 8).next_multiple_of(64) - 8, 0);
        last.extend((all * 8).to_be_bytes());
        last.chunks_exact(64).for_each(&mut eat);
        return Ok(h.iter().map(|h| format!("{h:08x}")).collect());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::tests::url;
    use std::sync::mpsc::channel;

    /// a file of 300 kB somewhere, and its entry
    fn shop(name: &str, sum: Option<&'static str>) -> (PathBuf, PathBuf, &'static Item, String) {
        let d = crate::media::tests::dir(name).canonicalize().unwrap();
        let (shop, home) = (d.join("shop"), d.join("home"));
        std::fs::create_dir_all(&shop).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let bytes: Vec<u8> = (0..300_000u32).map(|i| (i.wrapping_mul(i) >> 7) as u8).collect();
        std::fs::write(shop.join("m.bin"), &bytes).unwrap();
        let sha256 = sum.unwrap_or_else(|| Box::leak(super::sha256(&bytes[..]).unwrap().into_boxed_str()));
        let item = Item { file: "m.bin", name: "M", about: "", from: "https://example.org/x/", size: 300_000, sha256 };
        let from = format!("{}/", url(&shop));
        (d, home, Box::leak(Box::new(item)), from)
    }
    fn fetch(item: &'static Item, home: &Path, from: &str) -> bool {
        let (tx, rx) = channel();
        item.fetch_into(home.into(), from.into(), move |good| tx.send(good).unwrap());
        rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap()
    }

    #[test]
    fn sums_are_right() {
        assert_eq!(sha256(&b""[..]).unwrap(), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256(&b"abc"[..]).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        // over more than one round of reading, and around the end of a block
        let a = |n: usize| sha256(&vec![b'a'; n][..]).unwrap();
        assert_eq!(a(1_000_000), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
        assert_eq!(a(1 << 21), "5256ec18f11624025905d057d6befb03d77b243511ac5f77ed5e0221ce6d84b5");
        assert_eq!(a(55), "9f4390f8d30c2dd92ec9f095b65e2b9ae9b0a925a5258e241c9f1e910f734318");
        assert_eq!(a(56), "b35439a4ac6f0948b6d6f9e3c6af0f5f590ce20f1bde7090ef7970686ec6738a");
        assert_eq!(a(64), "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb");
    }

    #[test]
    fn comes_goes_on_and_is_deleted() {
        let (d, home, item, from) = shop("fetch", None);
        assert_eq!((item.state_in(&home), item.path_in(&home)), (State::Absent, None));
        // stopped at a third the last time
        let real = std::fs::read(d.join("shop/m.bin")).unwrap();
        std::fs::write(home.join("m.bin.part"), &real[..100_000]).unwrap();
        assert_eq!((item.state_in(&home), item.path_in(&home)), (State::Part(100_000), None));
        assert!(fetch(item, &home, &from));
        assert_eq!(item.state_in(&home), State::Here);
        assert_eq!(std::fs::read(item.path_in(&home).unwrap()).unwrap(), real);
        item.remove_in(&home).unwrap();
        assert_eq!(std::fs::read_dir(&home).unwrap().count(), 0, "nothing is left there");
        assert_eq!(item.state_in(&home), State::Absent);
        crate::media::tests::clear(&d);
    }

    #[test]
    fn one_that_was_changed_later_is_thrown_away() {
        let (d, home, item, from) = shop("later", None);
        assert!(!item.right_in(&home));
        assert!(fetch(item, &home, &from));
        let at = item.path_in(&home).unwrap();
        let mut bytes = std::fs::read(&at).unwrap();
        bytes[1000] ^= 1;
        std::fs::write(&at, &bytes).unwrap();
        assert!(!item.right_in(&home));
        assert_eq!(item.state_in(&home), State::Absent);
        assert!(fetch(item, &home, &from) && item.right_in(&home));
        crate::media::tests::clear(&d);
    }

    #[test]
    fn a_wrong_file_is_never_used() {
        let (d, home, item, from) = shop("wrong", Some("00"));
        assert!(!fetch(item, &home, &from));
        assert!(matches!(item.state_in(&home), State::Failed(e) if e.contains("not the right file")));
        assert_eq!(item.path_in(&home), None);
        assert!(!home.join("m.bin.part").exists(), "or it would never get better");
        // nobody there, and it can be tried again after that
        assert!(!fetch(item, &home, "file:///nowhere/"));
        assert!(matches!(item.state_in(&home), State::Failed(_)));
        item.remove_in(&home).unwrap();
        assert_eq!(item.state_in(&home), State::Absent);
        crate::media::tests::clear(&d);
    }

    #[test]
    fn two_windows_do_not_write_into_one_file() {
        let (d, home, item, from) = shop("both", None);
        let other = std::fs::File::create(home.join("m.lock")).unwrap();
        other.try_lock().unwrap();
        assert!(!fetch(item, &home, &from));
        assert!(matches!(item.state_in(&home), State::Failed(e) if e.contains("Another rustcut window")));
        drop(other);
        assert!(fetch(item, &home, &from));
        crate::media::tests::clear(&d);
    }

    #[test]
    fn stopping_keeps_what_is_there() {
        let (d, home, item, _) = shop("stop", None);
        std::fs::write(home.join("m.bin.part"), vec![0; 5000]).unwrap();
        // somebody who takes the call and says nothing
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let from = format!("https://{}/", door.local_addr().unwrap());
        let (tx, rx) = channel();
        item.fetch_into(home.clone(), from, move |good| tx.send(good).unwrap());
        let _guest = door.accept().unwrap();
        assert_eq!(item.state_in(&home), State::Loading(5000));
        job(&home.join("m.bin"), |j| j.stop.store(true, Ordering::Relaxed)).unwrap();
        assert!(!rx.recv_timeout(std::time::Duration::from_secs(20)).unwrap());
        assert_eq!(item.state_in(&home), State::Part(5000));
        crate::media::tests::clear(&d);
    }

    #[test]
    fn several_files_are_one_download() {
        use State::*;
        let of = |a, b| all_of(vec![(a, 100), (b, 10)]);
        assert_eq!((of(Absent, Absent), of(Here, Here)), (Absent, Here));
        assert_eq!((of(Here, Absent), of(Part(30), Here)), (Part(100), Part(40)));
        assert_eq!((of(Loading(5), Here), of(Loading(5), Failed("x".into()))), (Loading(15), Loading(5)));
        assert_eq!((of(Here, Checking), of(Here, Failed("x".into()))), (Checking, Failed("x".into())));
    }

    #[test]
    fn every_entry_is_complete() {
        for i in &ALL {
            assert!(i.from.starts_with("https://") && i.from.ends_with('/') && i.sha256.len() == 64 && i.size > 0, "{}", i.file);
            // a version, not "the newest"
            let version = |p: &str| p.len() == 40 && p.chars().all(|c| c.is_ascii_hexdigit());
            let fixed = match i.host() {
                // what lies in our own is never replaced, a new one gets another name
                "github.com" => i.from == OURS || i.from.contains("/releases/download/v"),
                host => host == "huggingface.co" && i.from.split('/').any(version),
            };
            assert!(fixed, "{}", i.file);
        }
    }
}
