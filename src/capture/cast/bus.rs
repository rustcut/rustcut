//! As much of D-Bus as it takes to ask the desktop for the screen, after its specification: one call at a time, the signals that come
//! meanwhile, and the files that come along. A library for it would bring thirty others.
use std::collections::VecDeque;
use std::io::Write;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

/// What comes in. All whole numbers are one kind, arrays, structs and pairs are lists, and a variant is what is in it.
#[derive(Clone, PartialEq, Debug)]
pub enum Value {
    Number(i64),
    Text(String),
    List(Vec<Value>),
}

impl Value {
    pub fn number(&self) -> Option<i64> {
        if let Value::Number(n) = self { Some(*n) } else { None }
    }
    pub fn text(&self) -> Option<&str> {
        if let Value::Text(t) = self { Some(t) } else { None }
    }
    pub fn list(&self) -> &[Value] {
        if let Value::List(l) = self { l } else { &[] }
    }
    /// what stands beside this word in a dictionary
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.list().iter().map(Value::list).find(|p| p.first().and_then(Value::text) == Some(name))?.get(1)
    }
}

/// what goes out
pub enum Arg<'a> {
    Text(&'a str),
    Path(&'a str),
    Options(Vec<(&'a str, Is<'a>)>),
}
pub enum Is<'a> {
    Text(&'a str),
    Number(u32),
}

#[derive(Default, Debug)]
pub struct Message {
    /// 1 a call, 2 an answer, 3 an error, 4 a signal
    pub kind: u8,
    #[cfg_attr(not(test), allow(dead_code))]
    pub serial: u32,
    /// the call this answers
    pub answers: u32,
    pub path: String,
    pub member: String,
    pub error: String,
    pub body: Vec<Value>,
    pub files: Vec<OwnedFd>,
    /// how many files belong to it
    pub with: usize,
}

pub struct Bus {
    to: UnixStream,
    serial: u32,
    /// how others call us, ":1.42"
    pub name: String,
    read: Vec<u8>,
    files: Vec<OwnedFd>,
    /// signals that nobody has asked for yet
    waiting: VecDeque<Message>,
}

/// a desktop that looks for its parts for the first time gives up on a missing one after 25 s
const CALL: Duration = Duration::from_secs(40);
// stays English
pub const DBUS: &str = "org.freedesktop.DBus";
/// where the bus itself is
// stays English
pub const HOME: &str = "/org/freedesktop/DBus";
// stays English
pub const SILENT: &str = "D-Bus: no answer";

pub fn pad(out: &mut Vec<u8>, to: usize) {
    out.resize(out.len().next_multiple_of(to), 0);
}

pub fn number(out: &mut Vec<u8>, n: u32) {
    pad(out, 4);
    out.extend(n.to_ne_bytes());
}

pub fn text(out: &mut Vec<u8>, t: &str) {
    number(out, t.len() as u32);
    out.extend(t.as_bytes());
    out.push(0);
}

/// what a variant says about what is in it
pub fn kind(out: &mut Vec<u8>, k: &str) {
    out.push(k.len() as u8);
    out.extend(k.as_bytes());
    out.push(0);
}

/// a list of pairs or structs, each of them begins with `pad` to 8
pub fn list(out: &mut Vec<u8>, fill: impl FnOnce(&mut Vec<u8>)) {
    number(out, 0);
    let at = out.len() - 4;
    pad(out, 8);
    let begin = out.len();
    fill(out);
    let n = (out.len() - begin) as u32;
    out[at..at + 4].copy_from_slice(&n.to_ne_bytes());
}

/// A message as it goes over the wire: 1 is a call. `fields` are the parts of its head: 1 path, 2 interface, 3 member, 6 to whom.
/// `counts` are those that are numbers: 5 the call it answers, 9 how many files it brings. `kinds` says what is in `body`.
pub fn packed(message: u8, serial: u32, fields: &[(u8, &str)], counts: &[(u8, u32)], kinds: &str, body: &[u8]) -> Vec<u8> {
    let order = if cfg!(target_endian = "little") { b'l' } else { b'B' };
    let mut out = vec![order, message, 0, 1];
    number(&mut out, body.len() as u32);
    number(&mut out, serial);
    // sixteen bytes so far, so everything in the list lies as if it began here
    list(&mut out, |out| {
        for (id, value) in fields {
            pad(out, 8);
            out.push(*id);
            kind(out, if *id == 1 { "o" } else { "s" });
            text(out, value);
        }
        for (id, n) in counts {
            pad(out, 8);
            out.push(*id);
            kind(out, "u");
            number(out, *n);
        }
        if !kinds.is_empty() {
            pad(out, 8);
            out.push(8);
            kind(out, "g");
            kind(out, kinds);
        }
    });
    pad(&mut out, 8);
    out.extend(body);
    out
}

/// what goes along with a call, and of what kind it is
pub fn written(args: &[Arg]) -> (String, Vec<u8>) {
    let (mut kinds, mut body) = (String::new(), vec![]);
    for a in args {
        match a {
            Arg::Text(t) | Arg::Path(t) => {
                kinds += if matches!(a, Arg::Path(_)) { "o" } else { "s" };
                text(&mut body, t);
            }
            Arg::Options(all) => {
                kinds += "a{sv}";
                list(&mut body, |out| {
                    for (name, value) in all {
                        pad(out, 8);
                        text(out, name);
                        match value {
                            Is::Text(t) => {
                                kind(out, "s");
                                text(out, t);
                            }
                            Is::Number(n) => {
                                kind(out, "u");
                                number(out, *n);
                            }
                        }
                    }
                });
            }
        }
    }
    (kinds, body)
}

struct Reader<'a> {
    from: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize, align: usize) -> Option<&'a [u8]> {
        let begin = self.at.next_multiple_of(align);
        let part = self.from.get(begin..begin.checked_add(n)?)?;
        self.at = begin + n;
        Some(part)
    }
    fn number(&mut self) -> Option<u32> {
        Some(u32::from_ne_bytes(self.take(4, 4)?.try_into().ok()?))
    }
    fn string(&mut self, n: usize) -> Option<String> {
        let t = String::from_utf8_lossy(self.take(n, 1)?).into_owned();
        self.take(1, 1)?;
        Some(t)
    }
    /// The next value, of the kind that `kinds` begins with, which is taken off it.
    fn value(&mut self, kinds: &mut &[u8]) -> Option<Value> {
        let (k, rest) = kinds.split_first()?;
        *kinds = rest;
        Some(match k {
            b'y' => Value::Number(self.take(1, 1)?[0] as i64),
            b'n' | b'q' => Value::Number(i16::from_ne_bytes(self.take(2, 2)?.try_into().ok()?) as i64),
            b'b' | b'u' | b'h' => Value::Number(self.number()? as i64),
            b'i' => Value::Number(self.number()? as i32 as i64),
            b'x' | b't' | b'd' => Value::Number(i64::from_ne_bytes(self.take(8, 8)?.try_into().ok()?)),
            b's' | b'o' => {
                let n = self.number()? as usize;
                Value::Text(self.string(n)?)
            }
            b'g' => {
                let n = self.take(1, 1)?[0] as usize;
                Value::Text(self.string(n)?)
            }
            b'v' => {
                let n = self.take(1, 1)?[0] as usize;
                let inner = self.string(n)?;
                self.value(&mut inner.as_bytes())?
            }
            b'(' | b'{' => {
                self.take(0, 8)?;
                let mut all = vec![];
                while !matches!(kinds.first()?, b')' | b'}') {
                    all.push(self.value(kinds)?);
                }
                *kinds = &kinds[1..];
                Value::List(all)
            }
            b'a' => {
                let n = self.number()? as usize;
                self.take(0, if matches!(kinds.first()?, b'(' | b'{' | b'x' | b't' | b'd') { 8 } else { 1 })?;
                let end = self.at.checked_add(n)?;
                let mut all = vec![];
                while self.at < end {
                    all.push(self.value(&mut &kinds[..])?);
                }
                *kinds = &kinds[whole(kinds)?..];
                Value::List(all)
            }
            _ => return None,
        })
    }
}

/// how many letters the first kind of several takes
fn whole(kinds: &[u8]) -> Option<usize> {
    match kinds.first()? {
        b'a' => Some(1 + whole(&kinds[1..])?),
        b'(' | b'{' => {
            let mut depth = 0;
            let end = kinds.iter().position(|k| {
                depth += matches!(k, b'(' | b'{') as i32 - matches!(k, b')' | b'}') as i32;
                depth == 0
            });
            end.map(|n| n + 1)
        }
        _ => Some(1),
    }
}

/// The first message in there and how long it is. None: not all of it has come yet.
pub fn unpacked(from: &[u8]) -> Result<Option<(Message, usize)>, String> {
    const MOST: usize = 1 << 27;
    // stays English
    let strange = || "D-Bus: a message that makes no sense".to_string();
    let word = |at: usize| from.get(at..at + 4).map(|b| u32::from_ne_bytes(b.try_into().unwrap()) as usize);
    let (Some(body), Some(serial), Some(head)) = (word(4), word(8), word(12)) else { return Ok(None) };
    let begin = (16 + head).next_multiple_of(8);
    if head.max(body) > MOST {
        return Err(strange());
    }
    let Some(all) = from.get(..begin + body) else { return Ok(None) };
    let mut m = Message { kind: all[1], serial: serial as u32, ..Default::default() };
    let fields = Reader { from: &all[..16 + head], at: 12 }.value(&mut &b"a(yv)"[..]).ok_or_else(strange)?;
    let mut kinds = String::new();
    for f in fields.list() {
        let [Value::Number(id), value] = f.list() else { continue };
        let text = value.text().unwrap_or_default().to_string();
        match id {
            1 => m.path = text,
            3 => m.member = text,
            4 => m.error = text,
            5 => m.answers = value.number().unwrap_or(0) as u32,
            8 => kinds = text,
            9 => m.with = value.number().unwrap_or(0) as usize,
            _ => {}
        }
    }
    let (mut r, mut kinds) = (Reader { from: &all[begin..], at: 0 }, kinds.as_bytes());
    while !kinds.is_empty() {
        m.body.push(r.value(&mut kinds).ok_or_else(strange)?);
    }
    Ok(Some((m, begin + body)))
}

/// What has come, and the files that came with it. An error of the kind `WouldBlock` when nothing did in the time the socket has.
fn receive(from: &UnixStream, buf: &mut [u8], files: &mut Vec<OwnedFd>) -> std::io::Result<usize> {
    let mut part = libc::iovec { iov_base: buf.as_mut_ptr().cast(), iov_len: buf.len() };
    // room for 16 files, lying as the heads in it have to
    let mut extra = [0u64; 12];
    // SAFETY: zeros are an empty head, and everything it is given lives longer than the call
    let (n, head) = unsafe {
        let mut head: libc::msghdr = std::mem::zeroed();
        (head.msg_iov, head.msg_iovlen) = (&mut part, 1);
        (head.msg_control, head.msg_controllen) = (extra.as_mut_ptr().cast(), size_of_val(&extra) as _);
        (libc::recvmsg(from.as_raw_fd(), &mut head, libc::MSG_CMSG_CLOEXEC), head)
    };
    if n < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: the system has filled `extra` and says in `head` how far. The numbers in there are files that are ours from now on
    unsafe {
        let mut c = libc::CMSG_FIRSTHDR(&head);
        while let Some(h) = c.as_ref() {
            if (h.cmsg_level, h.cmsg_type) == (libc::SOL_SOCKET, libc::SCM_RIGHTS) {
                let bytes = h.cmsg_len as usize - libc::CMSG_LEN(0) as usize;
                let first = libc::CMSG_DATA(c).cast::<RawFd>();
                files.extend((0..bytes / 4).map(|i| OwnedFd::from_raw_fd(first.add(i).read_unaligned())));
            }
            c = libc::CMSG_NXTHDR(&head, c);
        }
    }
    Ok(n as usize)
}

// stays English
impl Bus {
    /// The bus of this user.
    pub fn open() -> Result<Bus, String> {
        let address = std::env::var("DBUS_SESSION_BUS_ADDRESS")
            .unwrap_or_else(|_| format!("unix:path={}/bus", std::env::var("XDG_RUNTIME_DIR").unwrap_or_default()));
        let mut last = "D-Bus: no address".to_string();
        for one in address.split(';') {
            match dial(one) {
                Ok(s) => return Bus::greet(s),
                Err(e) => last = format!("D-Bus: {e}"),
            }
        }
        Err(last)
    }

    pub fn greet(to: UnixStream) -> Result<Bus, String> {
        let mut bus = Bus { to, serial: 0, name: String::new(), read: vec![], files: vec![], waiting: VecDeque::new() };
        // SAFETY: it takes nothing and can not fail
        let id: String = unsafe { libc::geteuid() }.to_string().bytes().map(|b| format!("{b:02x}")).collect();
        bus.say(b"\0")?;
        for (line, answer) in [(format!("AUTH EXTERNAL {id}\r\n"), "OK "), ("NEGOTIATE_UNIX_FD\r\n".into(), "AGREE_UNIX_FD")] {
            bus.say(line.as_bytes())?;
            let begin = Instant::now();
            while !bus.read.ends_with(b"\r\n") {
                bus.more(Duration::from_millis(200))?;
                if begin.elapsed() > CALL {
                    return Err(SILENT.into());
                }
            }
            let said = String::from_utf8_lossy(&std::mem::take(&mut bus.read)).trim().to_string();
            if !said.starts_with(answer) {
                return Err(format!("D-Bus: {said}"));
            }
        }
        bus.say(b"BEGIN\r\n")?;
        let hello = bus.call([DBUS, HOME, DBUS, "Hello"], &[], &|| true)?;
        bus.name = hello.body.first().and_then(Value::text).unwrap_or_default().into();
        Ok(bus)
    }

    fn say(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.to.write_all(bytes).map_err(|e| format!("D-Bus: {e}"))
    }

    /// Wait for more at most this long.
    fn more(&mut self, most: Duration) -> Result<(), String> {
        let mut buf = [0; 8192];
        let _ = self.to.set_read_timeout(Some(most.max(Duration::from_millis(1))));
        match receive(&self.to, &mut buf, &mut self.files) {
            Ok(0) => Err("D-Bus: the connection was closed".into()),
            Ok(n) => {
                self.read.extend(&buf[..n]);
                Ok(())
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted) => Ok(()),
            Err(e) => Err(format!("D-Bus: {e}")),
        }
    }

    fn next(&mut self, most: Duration) -> Result<Option<Message>, String> {
        if unpacked(&self.read)?.is_none() {
            self.more(most)?;
        }
        Ok(unpacked(&self.read)?.map(|(mut m, n)| {
            self.read.drain(..n);
            // others may have come with the same read, each in its turn
            m.files = self.files.drain(..m.with.min(self.files.len())).collect();
            m
        }))
    }

    /// Ask for something and wait for the answer. An error begins with its name on the bus, and is empty when `go` said no.
    pub fn call(&mut self, [to, path, interface, member]: [&str; 4], args: &[Arg], go: &dyn Fn() -> bool) -> Result<Message, String> {
        self.serial += 1;
        let serial = self.serial;
        let (kinds, body) = written(args);
        self.say(&packed(1, serial, &[(1, path), (2, interface), (3, member), (6, to)], &[], &kinds, &body))?;
        let begin = Instant::now();
        while begin.elapsed() < CALL {
            if !go() {
                return Err(String::new());
            }
            match self.next(Duration::from_millis(200))? {
                Some(m) if m.answers == serial && m.kind == 3 => {
                    return Err(format!("{} {}", m.error, m.body.first().and_then(Value::text).unwrap_or_default()));
                }
                Some(m) if m.answers == serial => return Ok(m),
                Some(m) if m.kind == 4 => self.waiting.push_back(m),
                _ => {}
            }
        }
        Err(SILENT.into())
    }

    /// The next signal of this name from this place, None when there was none in that time.
    pub fn signal(&mut self, path: &str, member: &str, most: Duration) -> Result<Option<Message>, String> {
        let begin = Instant::now();
        loop {
            if let Some(n) = self.waiting.iter().position(|m| m.path == path && m.member == member) {
                return Ok(self.waiting.remove(n));
            }
            let left = most.saturating_sub(begin.elapsed());
            if left.is_zero() {
                return Ok(None);
            }
            let new = self.next(left)?;
            self.waiting.extend(new.filter(|m| m.kind == 4));
        }
    }
}

fn dial(address: &str) -> std::io::Result<UnixStream> {
    let of = |key: &str| address.strip_prefix("unix:")?.split(',').find_map(|p| p.strip_prefix(key)?.strip_prefix('='));
    match (of("path"), of("abstract")) {
        (Some(p), _) => UnixStream::connect(p),
        (_, Some(n)) => {
            use std::os::linux::net::SocketAddrExt;
            UnixStream::connect_addr(&std::os::unix::net::SocketAddr::from_abstract_name(n)?)
        }
        _ => Err(std::io::ErrorKind::Unsupported.into()),
    }
}
