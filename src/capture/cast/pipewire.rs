//! The pictures of a screen or a window out of PipeWire. Its library is opened when it is there, so rustcut starts without it.
//! What its structures look like is from the headers of PipeWire 1.0, which are MIT. They do not change, old programs have to go on.
use super::{Arrow, Cast};
use libloading::Library;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::os::fd::{IntoRawFd, OwnedFd};
use std::sync::{OnceLock, Weak};

type Any = *mut c_void;

macro_rules! library {
    ($($name:ident: fn($($t:ty),*) $(-> $r:ty)?;)*) => {
        struct Lib { $($name: unsafe extern "C" fn($($t),*) $(-> $r)?),* }
        impl Lib {
            fn load() -> Result<Lib, libloading::Error> {
                // SAFETY: the library of the system, whose start does nothing. It stays open for ever, and the functions are
                // declared as in its headers
                unsafe {
                    let lib = Box::leak(Box::new(Library::new("libpipewire-0.3.so.0")?));
                    Ok(Lib { $($name: *lib.get(stringify!($name).as_bytes())?),* })
                }
            }
        }
    };
}

library! {
    pw_init: fn(Any, Any);
    pw_thread_loop_new: fn(*const c_char, Any) -> Any;
    pw_thread_loop_get_loop: fn(Any) -> Any;
    pw_thread_loop_start: fn(Any) -> c_int;
    pw_thread_loop_lock: fn(Any);
    pw_thread_loop_unlock: fn(Any);
    pw_thread_loop_stop: fn(Any);
    pw_thread_loop_destroy: fn(Any);
    pw_context_new: fn(Any, Any, usize) -> Any;
    pw_context_connect_fd: fn(Any, c_int, Any, usize) -> Any;
    pw_context_destroy: fn(Any);
    pw_core_disconnect: fn(Any) -> c_int;
    pw_properties_new_string: fn(*const c_char) -> Any;
    pw_stream_new: fn(Any, *const c_char, Any) -> Any;
    pw_stream_add_listener: fn(Any, *mut [usize; 6], *const Events, Any);
    pw_stream_connect: fn(Any, c_int, u32, c_int, *const *const u64, u32) -> c_int;
    pw_stream_update_params: fn(Any, *const *const u64, u32) -> c_int;
    pw_stream_dequeue_buffer: fn(Any) -> *mut *const Buffer;
    pw_stream_queue_buffer: fn(Any, *mut *const Buffer) -> c_int;
    pw_stream_destroy: fn(Any);
}

fn lib() -> Option<&'static Lib> {
    static LIB: OnceLock<Option<Lib>> = OnceLock::new();
    LIB.get_or_init(|| {
        // stays English
        let lib = Lib::load().inspect_err(|e| eprintln!("PipeWire: {e}")).ok()?;
        // SAFETY: it may be left without the command line, and runs once
        unsafe { (lib.pw_init)(std::ptr::null_mut(), std::ptr::null_mut()) };
        Some(lib)
    })
    .as_ref()
}

fn missing() -> String {
    t!("To record the screen on Wayland, rustcut needs PipeWire. Install the package pipewire, then log in again.").into()
}

pub fn there() -> Result<(), String> {
    lib().map(|_| ()).ok_or_else(missing)
}

/// `pw_stream_events`, version 0
#[repr(C)]
struct Events {
    version: u32,
    destroy: usize,
    state: unsafe extern "C" fn(*mut Own, c_int, c_int, *const c_char),
    control: usize,
    io: usize,
    param: unsafe extern "C" fn(*mut Own, u32, *const u32),
    add: usize,
    remove: usize,
    process: unsafe extern "C" fn(*mut Own),
    rest: [usize; 3],
}
static EVENTS: Events =
    Events { version: 0, destroy: 0, state: changed, control: 0, io: 0, param: agreed, add: 0, remove: 0, process: arrived, rest: [0; 3] };

#[repr(C)]
struct Buffer {
    metas: u32,
    datas: u32,
    meta: *const Meta,
    data: *const Data,
}
#[repr(C)]
struct Meta {
    kind: u32,
    size: u32,
    data: *const u8,
}
#[repr(C)]
struct Data {
    kind: u32,
    flags: u32,
    fd: i64,
    from: u32,
    size: u32,
    data: *const u8,
    chunk: *const Chunk,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Chunk {
    offset: u32,
    size: u32,
    stride: i32,
    flags: i32,
}

/// what the functions above get, it stays where it is until the stream is gone
struct Own {
    lib: &'static Lib,
    stream: Any,
    cast: Weak<Cast>,
    format: u32,
    size: [usize; 2],
    hook: [usize; 6],
    began: bool,
}

/// The kinds of pixels we take, by their number in PipeWire: bytes of one, and where its red, green and blue are.
const PIXELS: [(u32, usize, [usize; 3]); 6] =
    [(8, 4, [2, 1, 0]), (12, 4, [2, 1, 0]), (7, 4, [0, 1, 2]), (11, 4, [0, 1, 2]), (16, 3, [2, 1, 0]), (15, 3, [0, 1, 2])];

const HEADER: u32 = 1;
const CROP: u32 = 2;
const CURSOR: u32 = 5;
const TURN: u32 = 8;

// numbers of SPA, the format of everything that programs agree on here
const ID: u32 = 3;
const INT: u32 = 4;
const RECTANGLE: u32 = 10;
const FRACTION: u32 = 11;
const OBJECT: u32 = 15;
const CHOICE: u32 = 19;
const FORMAT: u32 = 4;

/// A value: its size, its kind, and itself up to the next eighth byte.
fn pod(kind: u32, value: &[u32]) -> Vec<u32> {
    let mut out = vec![value.len() as u32 * 4, kind];
    out.extend(value);
    out.resize(out.len().next_multiple_of(2), 0);
    out
}

/// One of several, the first is the one we like best. `how`: 1 from the second to the third, 3 one of these, 4 any of these bits.
fn choice(how: u32, kind: u32, wide: usize, values: &[u32]) -> Vec<u32> {
    pod(CHOICE, &[&[how, 0, wide as u32 * 4, kind], values].concat())
}

fn object(kind: u32, id: u32, values: &[(u32, Vec<u32>)]) -> Vec<u32> {
    let mut all = vec![kind, id];
    values.iter().for_each(|(key, v)| all.extend([*key, 0].iter().chain(v)));
    pod(OBJECT, &all)
}

/// The pictures we take: as large as they come, and not more of them than the file gets.
pub(in crate::capture) fn wanted(fps: u32) -> Vec<u32> {
    let all = PIXELS.map(|p| p.0);
    let values = [
        (1, pod(ID, &[2])),
        (2, pod(ID, &[1])),
        (0x20001, choice(3, ID, 1, &[&all[..1], &all].concat())),
        (0x20003, choice(1, RECTANGLE, 2, &[1920, 1080, 1, 1, 16384, 16384])),
        (0x20004, choice(1, FRACTION, 2, &[0, 1, 0, 1, 1000, 1])),
        (0x20005, choice(1, FRACTION, 2, &[fps, 1, 1, 1, fps, 1])),
    ];
    object(0x40003, 3, &values)
}

/// What both sides have agreed on: the kind of pixels and the size.
pub(in crate::capture) fn read(format: &[u32]) -> Option<(u32, [usize; 2])> {
    let (mut at, mut kind, mut size) = (4, None, None);
    let end = 2 + *format.first()? as usize / 4;
    while at + 4 <= end.min(format.len()) {
        let (key, wide, what) = (format[at], format[at + 2] as usize / 4, format[at + 3]);
        let value = format.get(at + 4..at + 4 + wide)?;
        // one that could still be chosen has its first value behind four numbers about it
        let value = if what == CHOICE { value.get(4..)? } else { value };
        match key {
            0x20001 => kind = value.first().copied(),
            0x20003 => size = Some([*value.first()? as usize, *value.get(1)? as usize]),
            _ => {}
        }
        at += 4 + wide.next_multiple_of(2);
    }
    Some((kind?, size?))
}

/// Give `pods` to a call that wants them where eight bytes begin.
fn given<T>(pods: &[Vec<u32>], call: impl FnOnce(*const *const u64, u32) -> T) -> T {
    let whole = |p: &Vec<u32>| p.chunks(2).map(|c| bytemuck::cast([c[0], c[1]])).collect::<Vec<u64>>();
    let pods: Vec<Vec<u64>> = pods.iter().map(whole).collect();
    let at: Vec<*const u64> = pods.iter().map(|p| p.as_ptr()).collect();
    call(at.as_ptr(), at.len() as u32)
}

/// Pixels of the kind `format` as the rest of rustcut wants them, without what fills up the lines. False when they are not all there.
pub(in crate::capture) fn convert(from: &[u8], stride: usize, format: u32, [w, h]: [usize; 2], out: &mut [u8]) -> bool {
    let Some((_, wide, [r, g, b])) = PIXELS.into_iter().find(|p| p.0 == format) else { return false };
    if w == 0 || h == 0 || stride < w * wide || from.len() < stride * (h - 1) + w * wide {
        return false;
    }
    for (line, row) in out.chunks_exact_mut(w * 4).enumerate() {
        let line = &from[line * stride..][..w * wide];
        if (wide, b) == (4, 0) {
            row.copy_from_slice(line);
            continue;
        }
        for (p, c) in row.chunks_exact_mut(4).zip(line.chunks_exact(wide)) {
            p.copy_from_slice(&[c[b], c[g], c[r], c[wide - 1]]);
        }
    }
    true
}

/// The picture of a turned screen as people see it. sway and Hyprland hand out what goes to the screen: mirrored from 4 on, and then
/// turned to the left by a quarter for each of the rest. Of an odd number of quarters `out` is as wide as `picture` is high.
pub(in crate::capture) fn upright(picture: &[u8], [w, h]: [usize; 2], how: u32, out: &mut [u8]) {
    let wide = if how % 2 == 1 { h } else { w };
    for (i, p) in out.chunks_exact_mut(4).enumerate() {
        let (x, y) = (if how >= 4 { wide - 1 - i % wide } else { i % wide }, i / wide);
        let (x, y) = match how % 4 {
            0 => (x, y),
            1 => (y, h - 1 - x),
            2 => (w - 1 - x, h - 1 - y),
            _ => (w - 1 - y, x),
        };
        p.copy_from_slice(&picture[(y * w + x) * 4..][..4]);
    }
}

/// `spa_meta_cursor`: a number that is 0 when there is none, its place, the point that points, and a new look when it has one.
pub(in crate::capture) fn cursor(m: &[u8]) -> Option<(Option<[i32; 2]>, Option<Arrow>)> {
    let int = |at: usize| Some(i32::from_ne_bytes(m.get(at..at + 4)?.try_into().ok()?));
    if int(0)? == 0 {
        return Some((None, None));
    }
    let look = || -> Option<Arrow> {
        let b = int(24)? as usize;
        if b == 0 {
            return None;
        }
        let (format, size) = (int(b)? as u32, [int(b + 4)? as usize, int(b + 8)? as usize]);
        let (stride, off) = (int(b + 12)? as usize, int(b + 16)? as usize);
        // one that is not shown has no pixels
        if off == 0 || size[0] == 0 || size[1] == 0 || size[0].max(size[1]) > 1024 {
            return Some(Arrow::default());
        }
        let mut pixels = vec![0; size[0] * size[1] * 4];
        convert(m.get(b + off..)?, stride, format, size, &mut pixels).then(|| Arrow {
            size,
            hot: [int(16).unwrap(), int(20).unwrap()],
            pixels,
        })
    };
    Some((Some([int(8)?, int(12)?]), look()))
}

// Called by PipeWire on its own thread, one after the other, with the `Own` the stream was made with.

unsafe extern "C" fn changed(own: *mut Own, _: c_int, new: c_int, why: *const c_char) {
    // SAFETY: see above, and the text is there during the call or null
    let (own, why) = unsafe { (&mut *own, (!why.is_null()).then(|| CStr::from_ptr(why).to_string_lossy().into_owned())) };
    const STREAMING: c_int = 3;
    const PAUSED: c_int = 2;
    own.began |= new == STREAMING;
    let Some(cast) = own.cast.upgrade() else { return };
    match new {
        -1 if own.began => cast.close(super::portal::ended()),
        -1 => cast.close(why.unwrap_or_default()),
        PAUSED.. => {}
        _ if own.began => cast.close(super::portal::ended()),
        _ => {}
    }
}

unsafe extern "C" fn agreed(own: *mut Own, id: u32, format: *const u32) {
    if id != FORMAT || format.is_null() {
        return;
    }
    // SAFETY: see above. The first number says how many bytes follow the first two
    let (own, format) = unsafe { (&mut *own, std::slice::from_raw_parts(format, 2 + *format as usize / 4)) };
    let Some((kind, size)) = read(format) else { return };
    (own.format, own.size) = (kind, size);
    let meta = |kind: u32, size: Vec<u32>| object(0x40005, 6, &[(1, pod(ID, &[kind])), (2, size)]);
    let arrow = |side: u32| 28 + 20 + side * side * 4;
    let pods = [
        // in memory, where we can read them: a file, or ours already
        object(0x40004, 5, &[(6, choice(4, INT, 1, &[1 << 1 | 1 << 2]))]),
        meta(HEADER, pod(INT, &[32])),
        meta(CROP, pod(INT, &[16])),
        meta(TURN, pod(INT, &[4])),
        meta(CURSOR, choice(1, INT, 1, &[arrow(64), arrow(1), arrow(1024)])),
    ];
    // SAFETY: the stream lives as long as it calls us, and copies what it is given
    given(&pods, |p, n| unsafe { (own.lib.pw_stream_update_params)(own.stream, p, n) });
}

unsafe extern "C" fn arrived(own: *mut Own) {
    // SAFETY: see above
    let own = unsafe { &mut *own };
    loop {
        // SAFETY: a buffer is ours from taking it until giving it back, and only looked at in between
        unsafe {
            let b = (own.lib.pw_stream_dequeue_buffer)(own.stream);
            if b.is_null() {
                return;
            }
            look(own, &**b);
            (own.lib.pw_stream_queue_buffer)(own.stream, b);
        }
    }
}

/// # Safety
/// `b` has to be what PipeWire has given us and not taken back.
unsafe fn look(own: &Own, b: &Buffer) {
    let Some(cast) = own.cast.upgrade() else { return };
    // SAFETY: PipeWire says how many there are, and how large each is
    let (metas, data) = unsafe {
        let all = if b.metas == 0 { &[][..] } else { std::slice::from_raw_parts(b.meta, b.metas as usize) };
        let bytes = |m: &Meta| (m.kind, if m.data.is_null() { &[][..] } else { std::slice::from_raw_parts(m.data, m.size as usize) });
        (all.iter().map(bytes).collect::<Vec<_>>(), if b.datas == 0 { None } else { b.data.as_ref() })
    };
    let of = |kind: u32| metas.iter().find(|m| m.0 == kind).map(|m| m.1);
    if let Some((at, arrow)) = of(CURSOR).and_then(cursor) {
        cast.mouse(at, arrow);
    }
    let Some(data) = data.filter(|d| !d.data.is_null() && !d.chunk.is_null()) else { return };
    // SAFETY: not null, and it lives as long as the buffer
    let chunk = unsafe { *data.chunk };
    const BROKEN: i32 = 1;
    let broken = of(HEADER).and_then(|h| h.first()).is_some_and(|f| f & 2 != 0);
    // only the mouse has moved, or the picture is not finished
    if chunk.size == 0 || chunk.flags & BROKEN != 0 || broken {
        return;
    }
    // SAFETY: that many bytes are mapped there. Another program may still write to them, then the picture is torn and not more
    let all = unsafe { std::slice::from_raw_parts(data.data, data.size as usize) };
    let Some(wide) = PIXELS.iter().find(|p| p.0 == own.format).map(|p| p.1) else { return };
    let stride = if chunk.stride > 0 { chunk.stride as usize } else { own.size[0] * wide };
    // a window can come in a picture that is as large as the screen
    let part: Option<[i32; 4]> = of(CROP).and_then(|c| bytemuck::try_pod_read_unaligned(c.get(..16)?).ok());
    let part = part.filter(|[x, y, w, h]| *x >= 0 && *y >= 0 && *w > 0 && *h > 0);
    let [x, y, w, h] = part.map_or([0, 0, own.size[0], own.size[1]], |p| p.map(|v| v as usize));
    let (w, h) = (w.min(own.size[0].saturating_sub(x)), h.min(own.size[1].saturating_sub(y)));
    let begin = chunk.offset as usize + y * stride + x * wide;
    let Some(from) = all.get(begin..).filter(|f| w > 0 && h > 0 && f.len() >= stride * (h - 1) + w * wide) else { return };
    let how = of(TURN).and_then(|t| bytemuck::try_pod_read_unaligned(t.get(..4)?).ok()).unwrap_or(0);
    if !(1..8).contains(&how) {
        return cast.picture([w, h], |out| _ = convert(from, stride, own.format, [w, h], out));
    }
    let mut lying = vec![0; w * h * 4];
    if convert(from, stride, own.format, [w, h], &mut lying) {
        cast.picture(if how % 2 == 1 { [h, w] } else { [w, h] }, |out| upright(&lying, [w, h], how, out));
    }
}

pub struct Stream {
    lib: &'static Lib,
    thread: Any,
    context: Any,
    core: Any,
    own: *mut Own,
}

// SAFETY: every call goes to PipeWire's thread or happens under its lock, or when that thread has ended
unsafe impl Send for Stream {}

impl Stream {
    /// Pictures of `node` go into `cast` from now on, until this is dropped.
    pub fn open(door: OwnedFd, node: u32, fps: u32, cast: Weak<Cast>) -> Result<Stream, String> {
        let lib = lib().ok_or_else(missing)?;
        let failed = |what: &str| tf!("PipeWire could not be opened: {what}");
        let null = std::ptr::null_mut();
        // SAFETY: made in the order the library asks for and checked for null, `drop` ends what is there. Everything it keeps a
        // pointer to is in `own`, which is freed after the stream. `door` becomes its own
        unsafe {
            let own = Own { lib, stream: null, cast, format: 0, size: [0; 2], hook: [0; 6], began: false };
            let mut s = Stream { lib, thread: null, context: null, core: null, own: Box::into_raw(Box::new(own)) };
            s.thread = (lib.pw_thread_loop_new)(c"rustcut".as_ptr(), null);
            if s.thread.is_null() {
                return Err(failed("pw_thread_loop_new"));
            }
            s.context = (lib.pw_context_new)((lib.pw_thread_loop_get_loop)(s.thread), null, 0);
            if s.context.is_null() {
                return Err(failed("pw_context_new"));
            }
            if (lib.pw_thread_loop_start)(s.thread) < 0 {
                return Err(failed("pw_thread_loop_start"));
            }
            (lib.pw_thread_loop_lock)(s.thread);
            let connected = s.connect(door, node, fps);
            (lib.pw_thread_loop_unlock)(s.thread);
            connected.map_err(failed).map(|_| s)
        }
    }

    /// # Safety
    /// Only from `open`, under the lock of the thread.
    unsafe fn connect(&mut self, door: OwnedFd, node: u32, fps: u32) -> Result<(), &'static str> {
        const INPUT: c_int = 0;
        const AUTOCONNECT: c_int = 1;
        const MAP: c_int = 4;
        const DONT_RECONNECT: c_int = 128;
        let (lib, own, null) = (self.lib, self.own, std::ptr::null_mut());
        // SAFETY: see `open`
        unsafe {
            self.core = (lib.pw_context_connect_fd)(self.context, door.into_raw_fd(), null, 0);
            if self.core.is_null() {
                return Err("pw_context_connect_fd");
            }
            let about = c"media.type=Video media.category=Capture media.role=Screen";
            let stream = (lib.pw_stream_new)(self.core, c"rustcut".as_ptr(), (lib.pw_properties_new_string)(about.as_ptr()));
            if stream.is_null() {
                return Err("pw_stream_new");
            }
            (*own).stream = stream;
            (lib.pw_stream_add_listener)(stream, &raw mut (*own).hook, &EVENTS, own.cast());
            let flags = AUTOCONNECT | MAP | DONT_RECONNECT;
            let r = given(&[wanted(fps)], |p, n| (lib.pw_stream_connect)(stream, INPUT, node, flags, p, n));
            if r < 0 { Err("pw_stream_connect") } else { Ok(()) }
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: nobody calls us any more once the thread has ended, then each goes once and before what it lives in
        unsafe {
            if !self.thread.is_null() {
                (self.lib.pw_thread_loop_stop)(self.thread);
            }
            let stream = (*self.own).stream;
            if !stream.is_null() {
                (self.lib.pw_stream_destroy)(stream);
            }
            if !self.core.is_null() {
                (self.lib.pw_core_disconnect)(self.core);
            }
            if !self.context.is_null() {
                (self.lib.pw_context_destroy)(self.context);
            }
            if !self.thread.is_null() {
                (self.lib.pw_thread_loop_destroy)(self.thread);
            }
            drop(Box::from_raw(self.own));
        }
    }
}
