//! How an assistant gets to the window that is open: `rustcut mcp` is started by its program, speaks the protocol with it and hands
//! every call on to a port of this computer. Both sides prove that they know a secret which lies in a file only this user can read,
//! so no web page, no other user and nobody who has taken the port of a rustcut that is gone gets in.
use super::{Answer, Call, Line, MODERN, line, serve};
use crate::fetch::sha256;
use crate::lock::Mutex;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::{BufReader, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// programs at once, those who have not proved anything yet count too
const MOST: usize = 8;
const GREETING: usize = 1024;
/// answers have pictures in them
const LONG_ANSWER: usize = 64 << 20;
/// for the whole greeting
const SOON: Duration = Duration::from_secs(5);

pub fn file(dir: &Path) -> PathBuf {
    dir.join("mcp.json")
}

fn chance() -> std::io::Result<String> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).map_err(|_| std::io::Error::from(ErrorKind::Unsupported))?;
    Ok(b.iter().map(|b| format!("{b:02x}")).collect())
}

/// What only somebody who knows the secret can say about these two numbers. `who` keeps one side from repeating the other.
fn proof(secret: &str, who: &str, theirs: &str, ours: &str) -> std::io::Result<String> {
    let inner = sha256(format!("{secret}{who} {theirs} {ours}").as_bytes())?;
    sha256(format!("{secret}{inner}").as_bytes())
}

/// Takes as long for a wrong one as for the right one.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && std::hint::black_box(a.bytes().zip(b.bytes()).fold(0, |d, (a, b)| d | a ^ b)) == 0
}

/// Write a file that only this user can read. On Windows the folder of the settings is private already.
fn write_private(path: &Path, words: &str) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(&tmp)?.write_all(words.as_bytes())?;
    crate::model::rename_file(&tmp, path)
}

/// reads only until a moment, however slowly the other side writes
struct Hasty<'a>(&'a TcpStream, Instant);
impl Read for Hasty<'_> {
    fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
        let left = self.1.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(ErrorKind::TimedOut.into());
        }
        self.0.set_read_timeout(Some(left))?;
        self.0.read(to)
    }
}

/// One line of the greeting. Byte by byte, so that nothing behind it is swallowed.
fn hear(s: &TcpStream, until: Instant) -> std::io::Result<Value> {
    match line(&mut BufReader::with_capacity(1, Hasty(s, until)), GREETING)? {
        Line::Whole(l) => Ok(serde_json::from_slice(&l)?),
        _ => Err(ErrorKind::InvalidData.into()),
    }
}
fn tell(mut s: &TcpStream, v: Value) -> std::io::Result<()> {
    s.write_all(format!("{v}\n").as_bytes())
}
fn word<'a>(v: &'a Value, key: &str) -> std::io::Result<&'a str> {
    v[key].as_str().filter(|w| (1..=64).contains(&w.len())).ok_or(ErrorKind::InvalidData.into())
}

struct Guest {
    /// which program this is, the same when it connects again
    run: String,
    stream: TcpStream,
}

#[derive(Default)]
struct Inside {
    guests: Mutex<Vec<Guest>>,
    /// somebody has shown them out
    ended: Mutex<BTreeSet<String>>,
    count: AtomicUsize,
    shut: AtomicBool,
}

impl Inside {
    /// gives the name of the program when it knows the secret
    fn greet(&self, s: &TcpStream, secret: &str) -> std::io::Result<String> {
        let until = Instant::now() + SOON;
        s.set_write_timeout(Some(SOON))?;
        let hello = hear(s, until)?;
        let (theirs, run, ours) = (word(&hello, "chance")?, word(&hello, "run")?.to_string(), chance()?);
        let ended = self.ended.lock().unwrap().contains(&run);
        tell(s, json!({ "chance": ours, "proof": proof(secret, "door", theirs, &ours)?, "ended": ended }))?;
        if !same(word(&hear(s, until)?, "proof")?, &proof(secret, "guest", theirs, &ours)?) || ended {
            return Err(ErrorKind::PermissionDenied.into());
        }
        s.set_read_timeout(None)?;
        Ok(run)
    }
}

/// The port an open window listens on. Nothing listens before there is one and after it is dropped.
pub struct Door {
    inside: Arc<Inside>,
    port: u16,
    file: PathBuf,
    words: String,
    waits: Option<JoinHandle<()>>,
}

/// answers a call
pub type Take = Arc<dyn Fn(Call) -> Answer + Send + Sync>;

impl Door {
    pub fn open(dir: &Path, tools: Value, take: Take) -> std::io::Result<Door> {
        let listens = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let (port, secret) = (listens.local_addr()?.port(), chance()?);
        let words = json!({ "port": port, "secret": secret }).to_string();
        let inside = Arc::<Inside>::default();
        let (i, tools) = (inside.clone(), Arc::new(tools));
        let waits = std::thread::spawn(move || {
            for s in listens.incoming() {
                if i.shut.load(Relaxed) {
                    return;
                }
                let Ok(s) = s else {
                    // no more files can be opened just now, for example
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                };
                if i.count.fetch_add(1, Relaxed) >= MOST {
                    i.count.fetch_sub(1, Relaxed);
                    continue;
                }
                let (i, tools, take, secret) = (i.clone(), tools.clone(), take.clone(), secret.clone());
                std::thread::spawn(move || {
                    let _ = welcome(&i, s, &secret, &tools, &take);
                    i.count.fetch_sub(1, Relaxed);
                });
            }
        });
        let door = Door { inside, port, file: file(dir), words, waits: Some(waits) };
        door.announce()?;
        Ok(door)
    }

    /// Of several windows the one that did this last is the one a new program comes to.
    pub fn announce(&self) -> std::io::Result<()> {
        if self.is_known() { Ok(()) } else { write_private(&self.file, &self.words) }
    }
    fn is_known(&self) -> bool {
        std::fs::read(&self.file).is_ok_and(|w| w == self.words.as_bytes())
    }
    /// Show a program out. It can not come back before it is started anew.
    pub fn end(&self, run: &str) {
        self.inside.ended.lock().unwrap().insert(run.into());
        self.inside.guests.lock().unwrap().iter().filter(|g| g.run == run).for_each(|g| _ = g.stream.shutdown(Shutdown::Both));
    }
    /// the programs that are connected
    pub fn guests(&self) -> Vec<String> {
        self.inside.guests.lock().unwrap().iter().map(|g| g.run.clone()).collect()
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        self.inside.shut.store(true, Relaxed);
        self.inside.guests.lock().unwrap().iter().for_each(|g| _ = g.stream.shutdown(Shutdown::Both));
        if self.is_known() {
            let _ = std::fs::remove_file(&self.file);
        }
        // it waits for somebody to come
        if TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, self.port).into(), SOON).is_ok() {
            self.waits.take().map(|w| w.join());
        }
    }
}

fn welcome(i: &Inside, s: TcpStream, secret: &str, tools: &Value, take: &Take) -> std::io::Result<()> {
    let run = i.greet(&s, secret)?;
    let (stream, out) = (s.try_clone()?, s.try_clone()?);
    let me = stream.peer_addr()?;
    i.guests.lock().unwrap().push(Guest { run: run.clone(), stream });
    // it was closed while this one greeted
    if i.shut.load(Relaxed) || i.ended.lock().unwrap().contains(&run) {
        let _ = s.shutdown(Shutdown::Both);
    }
    // what was asked before the door closed, or before somebody showed them out, is not done any more
    serve(&s, out, tools, |c| match () {
        _ if i.shut.load(Relaxed) => Err(CLOSED.into()),
        _ if i.ended.lock().unwrap().contains(&run) => Err(ENDED.into()),
        _ => take(Call { run: run.clone(), ..c }),
    });
    i.guests.lock().unwrap().retain(|g| g.stream.peer_addr().is_ok_and(|a| a != me));
    Ok(())
}

// stays English
const CLOSED: &str = "rustcut is not open, or nobody has allowed this. Ask the person to open rustcut and to switch on \"Control by an AI\" in its settings, then call this again.";
const ENDED: &str = "The person has ended your access to rustcut. Stop here and tell them. Restarting this program asks them anew.";
const LOST: &str = "The connection to rustcut ended before it answered. Call `project` to see whether anything has happened.";
const CANCELLED: &str = "This was cancelled";

/// the way to the open window, made when the first call needs it
struct Link {
    stream: TcpStream,
    answers: Receiver<Value>,
    count: u64,
}

impl Link {
    fn new(dir: &Path, run: &str) -> Result<Link, String> {
        let closed = |_| CLOSED.to_string();
        let known: Value = std::fs::read(file(dir)).ok().and_then(|b| serde_json::from_slice(&b).ok()).ok_or(CLOSED)?;
        let port = known["port"].as_u64().and_then(|p| u16::try_from(p).ok()).ok_or(CLOSED)?;
        let secret = known["secret"].as_str().ok_or(CLOSED)?;
        let stream = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), SOON).map_err(|e| closed(e))?;
        let greet = || -> std::io::Result<bool> {
            let (until, ours) = (Instant::now() + SOON, chance()?);
            stream.set_nodelay(true)?;
            tell(&stream, json!({ "chance": ours, "run": run }))?;
            let v = hear(&stream, until)?;
            let theirs = word(&v, "chance")?;
            if !same(word(&v, "proof")?, &proof(secret, "door", &ours, theirs)?) {
                return Err(ErrorKind::PermissionDenied.into());
            }
            tell(&stream, json!({ "proof": proof(secret, "guest", &ours, theirs)? }))?;
            stream.set_read_timeout(None)?;
            Ok(v["ended"] == true)
        };
        if greet().map_err(closed)? {
            return Err(ENDED.into());
        }
        let (tx, answers) = channel();
        let mut from = BufReader::new(stream.try_clone().map_err(closed)?);
        std::thread::spawn(move || {
            while let Ok(Line::Whole(l)) = line(&mut from, LONG_ANSWER) {
                let Ok(v) = serde_json::from_slice(&l) else { break };
                if tx.send(v).is_err() {
                    break;
                }
            }
        });
        Ok(Link { stream, answers, count: 0 })
    }

    fn is_gone(&self) -> bool {
        loop {
            match self.answers.try_recv() {
                Ok(_) => {} // of a call that was cancelled
                Err(e) => return e == TryRecvError::Disconnected,
            }
        }
    }

    fn call(&mut self, c: &Call) -> Answer {
        self.count += 1;
        let meta = json!({
            "io.modelcontextprotocol/protocolVersion": MODERN,
            "io.modelcontextprotocol/clientInfo": { "name": c.client },
            "io.modelcontextprotocol/clientCapabilities": {},
        });
        let params = json!({ "name": c.tool, "arguments": c.args, "_meta": meta });
        tell(&self.stream, json!({ "jsonrpc": "2.0", "id": self.count, "method": "tools/call", "params": params })).map_err(|_| LOST)?;
        loop {
            if c.stop.load(Relaxed) {
                let _ = tell(
                    &self.stream,
                    json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": self.count } }),
                );
                return Err(CANCELLED.into());
            }
            let mut v = match self.answers.recv_timeout(Duration::from_millis(50)) {
                Ok(v) if v["id"] == self.count => v,
                Ok(_) | Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return Err(LOST.into()),
            };
            if let Some(e) = v["error"]["message"].as_str() {
                return Err(e.into());
            }
            let r = &mut v["result"];
            return match r["isError"] == true {
                true => Err(r["content"][0]["text"].as_str().unwrap_or(LOST).into()),
                false => Ok(r["content"].as_array_mut().map(std::mem::take).unwrap_or_default()),
            };
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

/// Speak with an assistant on one side and with the open window on the other. The window may be opened, closed and opened again
/// meanwhile, and as long as there is none every call says so.
pub fn relay(dir: &Path, input: impl Read, output: impl Write + Send, tools: &Value) -> std::io::Result<()> {
    let (run, link) = (chance()?, Mutex::new(None::<Link>));
    serve(input, output, tools, |c| {
        let mut link = link.lock().unwrap();
        if link.as_ref().is_none_or(Link::is_gone) {
            *link = None;
            *link = Some(Link::new(dir, &run)?);
        }
        let got = link.as_mut().expect("it was just made").call(&c);
        if got.as_ref().is_err_and(|e| e == LOST) {
            // the door says why, and the call itself is not made again: it may have happened
            *link = match Link::new(dir, &run) {
                Err(e) if e == ENDED => return Err(e),
                new => new.ok(),
            };
        }
        got
    });
    Ok(())
}
