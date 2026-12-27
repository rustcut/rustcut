//! Opens .clap files and runs what is in them. Only in the process of a plugin, see side.rs.
use super::side::Msg;
use super::window::{self, Inside};
use crate::audio::{CHUNK, Chunk};
use crate::model::{SR, STATE_MOST};
use asks::*;
use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::entry::clap_plugin_entry;
use clap_sys::events::{
    CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_PARAM_GESTURE_BEGIN, CLAP_EVENT_PARAM_GESTURE_END, CLAP_EVENT_PARAM_VALUE, clap_event_header,
    clap_event_param_value, clap_input_events, clap_output_events,
};
use clap_sys::ext::audio_ports::{CLAP_EXT_AUDIO_PORTS, clap_audio_port_info, clap_plugin_audio_ports};
use clap_sys::ext::gui::{
    CLAP_EXT_GUI, CLAP_WINDOW_API_COCOA, CLAP_WINDOW_API_WIN32, CLAP_WINDOW_API_X11, clap_host_gui, clap_plugin_gui, clap_window,
    clap_window_handle,
};
use clap_sys::ext::latency::{CLAP_EXT_LATENCY, clap_host_latency, clap_plugin_latency};
use clap_sys::ext::params::{
    CLAP_EXT_PARAMS, CLAP_PARAM_IS_AUTOMATABLE, CLAP_PARAM_IS_HIDDEN, CLAP_PARAM_IS_READONLY, CLAP_PARAM_IS_STEPPED, clap_host_params,
    clap_param_info, clap_plugin_params,
};
#[cfg(unix)]
use clap_sys::ext::posix_fd_support::{CLAP_EXT_POSIX_FD_SUPPORT, clap_host_posix_fd_support, clap_plugin_posix_fd_support};
use clap_sys::ext::render::{CLAP_EXT_RENDER, CLAP_RENDER_OFFLINE, clap_plugin_render};
use clap_sys::ext::state::{CLAP_EXT_STATE, clap_host_state, clap_plugin_state};
use clap_sys::ext::thread_check::{CLAP_EXT_THREAD_CHECK, clap_host_thread_check};
use clap_sys::ext::timer_support::{CLAP_EXT_TIMER_SUPPORT, clap_host_timer_support, clap_plugin_timer_support};
use clap_sys::factory::plugin_factory::{CLAP_PLUGIN_FACTORY_ID, clap_plugin_factory};
use clap_sys::host::clap_host;
use clap_sys::plugin::{clap_plugin, clap_plugin_descriptor};
use clap_sys::plugin_features::{CLAP_PLUGIN_FEATURE_AUDIO_EFFECT, CLAP_PLUGIN_FEATURE_INSTRUMENT};
use clap_sys::process::{CLAP_PROCESS_ERROR, clap_process};
use clap_sys::stream::{clap_istream, clap_ostream};
use clap_sys::version::{CLAP_VERSION, clap_version_is_compatible};
use std::cell::Cell;
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::Sender;
use std::thread::ThreadId;
use std::time::Duration;

/// a port with more has nothing to do with stereo sound
const CHANNELS_MOST: u32 = 64;
const PORTS_MOST: u32 = 16;
pub const VALUES_MOST: u32 = 20_000;

pub struct Library {
    factory: *const clap_plugin_factory,
    entry: *const clap_plugin_entry,
    /// last, the two above lie in it
    _file: Option<libloading::Library>,
}

/// what one says about itself
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct About {
    pub id: String,
    pub name: String,
    pub maker: String,
}

/// # Safety
/// `text` is null or ends with a zero.
unsafe fn words(text: *const c_char) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: as promised above
    unsafe { CStr::from_ptr(text) }.to_string_lossy().chars().filter(|c| !c.is_control()).take(100).collect()
}

/// the same when there may be no zero
fn words_in(text: &[c_char]) -> String {
    let bytes: Vec<u8> = text.iter().take_while(|c| **c != 0).map(|c| *c as u8).collect();
    String::from_utf8_lossy(&bytes).chars().filter(|c| !c.is_control()).take(100).collect()
}

/// a value that can be turned
pub struct Value {
    pub id: u32,
    pub name: String,
    /// where its maker has put it, like "Band 1/Filter"
    pub part: String,
    /// least, most, at the start, now, and how large its steps are
    pub numbers: [f32; 5],
}

/// On a Mac it is a folder, and the program lies in it.
pub fn program(path: &Path) -> PathBuf {
    let inside = path.join("Contents").join("MacOS");
    let named = inside.join(path.file_stem().unwrap_or_default());
    let first = || std::fs::read_dir(&inside).ok()?.flatten().map(|f| f.path()).next();
    if named.is_file() { named } else { first().unwrap_or(path.into()) }
}

impl Library {
    pub fn open(path: &Path) -> Result<Library, String> {
        #[cfg(test)]
        if path.starts_with(super::test_plugin::FILE) {
            return Library::with(path, &super::test_plugin::ENTRY, None);
        }
        // SAFETY: this runs code of somebody else, that is why it has a process of its own
        let file = unsafe { libloading::Library::new(program(path)) }.map_err(|e| e.to_string())?;
        // SAFETY: the standard says what this name is
        let entry =
            unsafe { file.get::<*const clap_plugin_entry>(b"clap_entry\0") }.map_err(|_| t!("This isn't a CLAP plugin").to_string())?;
        let entry = *entry;
        Library::with(path, entry, Some(file))
    }

    fn with(path: &Path, entry: *const clap_plugin_entry, file: Option<libloading::Library>) -> Result<Library, String> {
        let no = || t!("This isn't a CLAP plugin").to_string();
        let name = CString::new(path.to_string_lossy().as_bytes()).map_err(|_| no())?;
        // SAFETY: from here on the plugin keeps to the standard or brings down only this process. The functions are called in the
        // order and on the threads it asks for, all pointers live as long as it says.
        unsafe {
            let e = entry.as_ref().filter(|e| clap_version_is_compatible(e.clap_version)).ok_or_else(no)?;
            if !e.init.ok_or_else(no)?(name.as_ptr()) {
                return Err(t!("The plugin didn't start").into());
            }
            let factory = e.get_factory.ok_or_else(no)?(CLAP_PLUGIN_FACTORY_ID.as_ptr()).cast::<clap_plugin_factory>();
            if factory.is_null() {
                return Err(no());
            }
            Ok(Library { factory, entry, _file: file })
        }
    }

    pub fn all(&self) -> Vec<About> {
        // SAFETY: see `with`
        unsafe {
            let f = &*self.factory;
            let (Some(count), Some(get)) = (f.get_plugin_count, f.get_plugin_descriptor) else { return vec![] };
            let all = (0..count(f).min(1000)).filter_map(|i| get(f, i).as_ref());
            // what plays notes has nothing to do with a sound that is there
            let effect = |d: &&clap_plugin_descriptor| {
                let is = |what: &CStr| {
                    let mut all =
                        (0..100).map(|i| if d.features.is_null() { null() } else { *d.features.add(i) }).take_while(|f| !f.is_null());
                    all.any(|f| CStr::from_ptr(f) == what)
                };
                is(CLAP_PLUGIN_FEATURE_AUDIO_EFFECT) || !is(CLAP_PLUGIN_FEATURE_INSTRUMENT)
            };
            all.filter(effect)
                .map(|d| About {
                    id: Some(words(d.id)).filter(|i| !i.is_empty()).map_or(String::new(), |i| format!("clap:{i}")),
                    name: words(d.name),
                    maker: words(d.vendor),
                })
                .filter(|a| !a.id.is_empty())
                .collect()
        }
    }

    /// One of them, ready to get sound. `n` is what it is called in `Msg`.
    pub fn make(&self, id: &str, n: u32, tx: Sender<Msg>, state: Option<&[u8]>, offline: bool) -> Result<Running, String> {
        let hooks = Box::new(Hooks {
            n,
            tx,
            main: std::thread::current().id(),
            plugin: Cell::new(null()),
            clocks: Cell::new(0),
            restarts: AtomicBool::new(false),
        });
        let host = Box::new(clap_host {
            clap_version: CLAP_VERSION,
            host_data: (&raw const *hooks).cast_mut().cast(),
            name: c"rustcut".as_ptr(),
            vendor: c"rustcut".as_ptr(),
            url: c"https://github.com/rustcut/rustcut".as_ptr(),
            version: concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast(),
            get_extension: Some(extension),
            request_restart: Some(restart),
            request_process: Some(request_flush),
            request_callback: Some(callback),
        });
        let id = CString::new(id).map_err(|e| e.to_string())?;
        let gone = || t!("The plugin didn't start").to_string();
        // SAFETY: see `with`. `host` lies in a box that `Running` keeps until the plugin is destroyed
        unsafe {
            let create = (*self.factory).create_plugin.ok_or_else(gone)?;
            let plugin = create(self.factory, &*host, id.as_ptr());
            if plugin.is_null() {
                return Err(gone());
            }
            hooks.plugin.set(plugin);
            let mut r = Running { plugin, ports: [vec![], vec![]], works: false, _host: host, hooks };
            if !(*plugin).init.is_some_and(|f| f(plugin)) {
                return Err(gone());
            }
            if state.is_some_and(|s| !r.main().load(s)) {
                return Err(t!("The plugin doesn't accept its saved settings").into());
            }
            if let (true, Some(f)) = (offline, ask::<clap_plugin_render>(plugin, CLAP_EXT_RENDER).and_then(|r| r.set)) {
                f(plugin, CLAP_RENDER_OFFLINE);
            }
            if !r.activate() {
                return Err(gone());
            }
            Ok(r)
        }
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: see `with`, whoever drops it has no plugin of it any more
        unsafe {
            if let Some(f) = (*self.entry).deinit {
                f()
            }
        }
    }
}

struct Hooks {
    n: u32,
    tx: Sender<Msg>,
    main: ThreadId,
    /// these two are only for the main thread
    plugin: Cell<*const clap_plugin>,
    clocks: Cell<u32>,
    /// it has asked for `Msg::Restart` and did not get it yet
    restarts: AtomicBool,
}

/// # Safety
/// Only for the host that `make` gives to a plugin.
unsafe fn hooks<'a>(host: *const clap_host) -> &'a Hooks {
    // SAFETY: `make` has put it there and `Running` keeps it
    unsafe { &*(*host).host_data.cast::<Hooks>() }
}
unsafe extern "C" fn extension(_: *const clap_host, id: *const c_char) -> *const c_void {
    static THREADS: clap_host_thread_check = clap_host_thread_check { is_main_thread: Some(is_main), is_audio_thread: Some(is_audio) };
    static LATENCY: clap_host_latency = clap_host_latency { changed: Some(nothing) };
    static PARAMS: clap_host_params = clap_host_params { rescan: Some(rescan), clear: Some(clear), request_flush: Some(request_flush) };
    static STATE: clap_host_state = clap_host_state { mark_dirty: Some(dirty) };
    static GUI: clap_host_gui = clap_host_gui {
        resize_hints_changed: Some(nothing),
        request_resize: Some(resize),
        request_show: Some(yes),
        request_hide: Some(yes),
        closed: Some(closed),
    };
    static CLOCKS: clap_host_timer_support = clap_host_timer_support { register_timer: Some(clock), unregister_timer: Some(no_clock) };
    #[cfg(unix)]
    static FILES: clap_host_posix_fd_support =
        clap_host_posix_fd_support { register_fd: Some(file), modify_fd: Some(other_file), unregister_fd: Some(no_file) };
    // SAFETY: the plugin asks with a name that ends with a zero
    match unsafe { CStr::from_ptr(id) } {
        i if i == CLAP_EXT_THREAD_CHECK => (&raw const THREADS).cast(),
        // it changes only while the plugin is not active, and then it is asked anyway
        i if i == CLAP_EXT_LATENCY => (&raw const LATENCY).cast(),
        i if i == CLAP_EXT_PARAMS => (&raw const PARAMS).cast(),
        i if i == CLAP_EXT_STATE => (&raw const STATE).cast(),
        i if i == CLAP_EXT_GUI => (&raw const GUI).cast(),
        i if i == CLAP_EXT_TIMER_SUPPORT => (&raw const CLOCKS).cast(),
        #[cfg(unix)]
        i if i == CLAP_EXT_POSIX_FD_SUPPORT => (&raw const FILES).cast(),
        _ => null(),
    }
}
/// # Safety
/// As for `hooks`.
unsafe fn tell(host: *const clap_host, what: impl FnOnce(u32) -> Msg) {
    // SAFETY: as promised above
    let h = unsafe { hooks(host) };
    _ = h.tx.send(what(h.n));
}
// SAFETY, for all down to `no_file`: the plugin gives back the host it got, on the thread the standard says, and room for a number
#[allow(clippy::undocumented_unsafe_blocks)] // said once for all above
mod asks {
    use super::*;
    pub unsafe extern "C" fn rescan(host: *const clap_host, _: u32) {
        unsafe { tell(host, Msg::Dirty) }
    }
    pub unsafe extern "C" fn clear(_: *const clap_host, _: u32, _: u32) {}
    pub unsafe extern "C" fn request_flush(host: *const clap_host) {
        unsafe { tell(host, Msg::Flush) }
    }
    pub unsafe extern "C" fn dirty(host: *const clap_host) {
        unsafe { tell(host, Msg::Dirty) }
    }
    pub unsafe extern "C" fn resize(host: *const clap_host, w: u32, h: u32) -> bool {
        unsafe { tell(host, |n| Msg::Resize(n, (w, h))) };
        true
    }
    pub unsafe extern "C" fn yes(_: *const clap_host) -> bool {
        true
    }
    pub unsafe extern "C" fn closed(host: *const clap_host, _: bool) {
        unsafe { tell(host, Msg::Closed) }
    }
    pub unsafe extern "C" fn clock(host: *const clap_host, ms: u32, id: *mut u32) -> bool {
        let h = unsafe { hooks(host) };
        let (n, plugin) = (h.clocks.get(), h.plugin.get());
        h.clocks.set(n + 1);
        unsafe { id.write(n) };
        window::call_every((h.n, n as usize), Duration::from_millis(ms as u64), move |_| {
            if let Some(f) = ask::<clap_plugin_timer_support>(plugin, CLAP_EXT_TIMER_SUPPORT).and_then(|t| t.on_timer) {
                unsafe { f(plugin, n) }
            }
        });
        true
    }
    pub unsafe extern "C" fn no_clock(host: *const clap_host, id: u32) -> bool {
        window::call_no_more((unsafe { hooks(host) }.n, id as usize))
    }

    /// files have the numbers behind those of all clocks
    #[cfg(unix)]
    const FILES: usize = 1 << 32;
    #[cfg(unix)]
    pub unsafe extern "C" fn file(host: *const clap_host, fd: i32, what: u32) -> bool {
        let h = unsafe { hooks(host) };
        let plugin = h.plugin.get();
        let both = [(1, libc::POLLIN), (2, libc::POLLOUT), (4, libc::POLLERR)];
        let polled = both.iter().filter(|b| what & b.0 != 0).fold(0, |all, b| all | b.1);
        window::call_when((h.n, FILES + fd as usize), fd, polled, move |is| {
            let is = both.iter().filter(|b| is & b.1 != 0).fold(0, |all, b| all | b.0);
            if let Some(f) = ask::<clap_plugin_posix_fd_support>(plugin, CLAP_EXT_POSIX_FD_SUPPORT).and_then(|t| t.on_fd) {
                unsafe { f(plugin, fd, is) }
            }
        });
        true
    }
    #[cfg(unix)]
    pub unsafe extern "C" fn other_file(host: *const clap_host, fd: i32, what: u32) -> bool {
        unsafe { no_file(host, fd) && file(host, fd, what) }
    }
    #[cfg(unix)]
    pub unsafe extern "C" fn no_file(host: *const clap_host, fd: i32) -> bool {
        window::call_no_more((unsafe { hooks(host) }.n, FILES + fd as usize))
    }
}
unsafe extern "C" fn is_main(host: *const clap_host) -> bool {
    // SAFETY: the plugin gives back what it got
    unsafe { hooks(host) }.main == std::thread::current().id()
}
unsafe extern "C" fn is_audio(host: *const clap_host) -> bool {
    // SAFETY: as above
    unsafe { hooks(host) }.main != std::thread::current().id()
}
unsafe extern "C" fn nothing(_: *const clap_host) {}
unsafe extern "C" fn restart(host: *const clap_host) {
    // SAFETY: as above
    let h = unsafe { hooks(host) };
    if !h.restarts.swap(true, SeqCst) {
        _ = h.tx.send(Msg::Restart(h.n));
    }
}
unsafe extern "C" fn callback(host: *const clap_host) {
    // SAFETY: as above
    let h = unsafe { hooks(host) };
    _ = h.tx.send(Msg::Callback(h.n));
}

/// "this value is this one now", for everything that sounds
fn turn(id: u32, v: f32) -> clap_event_param_value {
    let header = clap_event_header {
        size: size_of::<clap_event_param_value>() as u32,
        time: 0,
        space_id: CLAP_CORE_EVENT_SPACE_ID,
        type_: CLAP_EVENT_PARAM_VALUE,
        flags: 0,
    };
    clap_event_param_value { header, param_id: id, cookie: null_mut(), note_id: -1, port_index: -1, channel: -1, key: -1, value: v as f64 }
}
unsafe extern "C" fn how_many(all: *const clap_input_events) -> u32 {
    // SAFETY: `run` has put a list there
    unsafe { &*(*all).ctx.cast::<Vec<clap_event_param_value>>() }.len() as u32
}
unsafe extern "C" fn which(all: *const clap_input_events, i: u32) -> *const clap_event_header {
    // SAFETY: as above
    unsafe { &*(*all).ctx.cast::<Vec<clap_event_param_value>>() }.get(i as usize).map_or(null(), |e| &e.header)
}
/// what somebody turns in the window of the plugin
unsafe extern "C" fn heard(all: *const clap_output_events, event: *const clap_event_header) -> bool {
    // SAFETY: `process` has put the hooks there, and an event is as long as it says
    unsafe {
        let h = &*(*all).ctx.cast::<Hooks>();
        let e = &*event;
        if e.space_id != CLAP_CORE_EVENT_SPACE_ID {
            return true;
        }
        _ = match e.type_ {
            CLAP_EVENT_PARAM_VALUE if e.size as usize >= size_of::<clap_event_param_value>() => {
                let v = &*event.cast::<clap_event_param_value>();
                h.tx.send(Msg::Turned(h.n, v.param_id, v.value as f32))
            }
            CLAP_EVENT_PARAM_GESTURE_BEGIN => h.tx.send(Msg::Hand(h.n, true)),
            CLAP_EVENT_PARAM_GESTURE_END => h.tx.send(Msg::Hand(h.n, false)),
            _ => Ok(()),
        };
    }
    true
}

/// channels of a port with the sound in them
pub type Port = Vec<Box<[f32; CHUNK]>>;

pub struct Running {
    plugin: *const clap_plugin,
    /// what goes in and what comes out, the first of each is the main one
    ports: [Vec<Port>; 2],
    works: bool,
    _host: Box<clap_host>,
    hooks: Box<Hooks>,
}

// SAFETY: a plugin may be handed from its main thread to the one for sound and back, as long as only one has it. That is what the
// standard asks for, and `Running` is never shared.
unsafe impl Send for Running {}

impl Running {
    /// on the main thread
    pub fn activate(&mut self) -> bool {
        self.hooks.restarts.store(false, SeqCst);
        for (side, ports) in [true, false].into_iter().zip(&mut [vec![], vec![]]) {
            if let Some(clap_plugin_audio_ports { count: Some(count), get: Some(get) }) =
                ask::<clap_plugin_audio_ports>(self.plugin, CLAP_EXT_AUDIO_PORTS)
            {
                // SAFETY: the plugin fills in the struct when it says yes, zeros are a good one until then
                unsafe {
                    for i in 0..count(self.plugin, side).min(PORTS_MOST) {
                        let mut info: clap_audio_port_info = std::mem::zeroed();
                        let known = get(self.plugin, i, side, &mut info);
                        ports.push(
                            (0..if known { info.channel_count.min(CHANNELS_MOST) } else { 0 }).map(|_| Box::new([0.0; CHUNK])).collect(),
                        );
                    }
                }
            }
            self.ports[!side as usize] = std::mem::take(ports);
        }
        // SAFETY: on the main thread, and it is not active
        unsafe { (*self.plugin).activate.is_some_and(|f| f(self.plugin, SR as f64, 1, CHUNK as u32)) }
    }
    /// on the main thread, after `rest`
    pub fn deactivate(&mut self) {
        // SAFETY: it is active and gets no sound now
        unsafe { (*self.plugin).deactivate.iter().for_each(|f| f(self.plugin)) }
    }
    pub fn main(&self) -> Main {
        Main(self.plugin)
    }
    /// It wants to be started again, and what it makes until then is not right.
    pub fn restarts(&self) -> bool {
        self.hooks.restarts.load(SeqCst)
    }
    /// How many channels its main ports have. Without any it makes sound by itself or only listens.
    pub fn channels(&self) -> [usize; 2] {
        [0, 1].map(|i| self.ports[i].first().map_or(0, |p| p.len()))
    }

    /// Forget what was heard, on the thread for sound.
    pub fn reset(&mut self) {
        // SAFETY: on the thread for sound, and it is active
        unsafe { (*self.plugin).reset.iter().for_each(|f| f(self.plugin)) }
    }
    /// No more sound for now, on the thread for sound.
    pub fn rest(&mut self) {
        if std::mem::take(&mut self.works) {
            // SAFETY: `run` has started it
            unsafe { (*self.plugin).stop_processing.iter().for_each(|f| f(self.plugin)) }
        }
    }
    /// One chunk on the thread for sound. A plugin with one channel gets `side` of it, or both added up. False when it can not.
    /// `turned` are values that are other ones from now on.
    pub fn run(&mut self, chunk: &mut Chunk, side: Option<usize>, turned: &[(u32, f32)]) -> bool {
        // SAFETY: on the thread for sound, and it is active
        if !self.works && !unsafe { (*self.plugin).start_processing.is_none_or(|f| f(self.plugin)) } {
            return false;
        }
        self.works = true;
        put_in(&mut self.ports[0], chunk, side);
        let mut places = places(&mut self.ports);
        let buffer = |c: &mut Vec<*mut f32>| clap_audio_buffer {
            data32: c.as_mut_ptr(),
            data64: null_mut(),
            channel_count: c.len() as u32,
            latency: 0,
            constant_mask: 0,
        };
        let [ins, mut outs] = places.each_mut().map(|p| p.iter_mut().map(buffer).collect::<Vec<_>>());
        let mut turns: Vec<clap_event_param_value> = turned.iter().map(|(id, v)| turn(*id, *v)).collect();
        let events = clap_input_events { ctx: (&raw mut turns).cast(), size: Some(how_many), get: Some(which) };
        let heard = clap_output_events { ctx: (&raw const *self.hooks).cast_mut().cast(), try_push: Some(heard) };
        let now = clap_process {
            steady_time: -1,
            frames_count: CHUNK as u32,
            transport: null(),
            audio_inputs: ins.as_ptr(),
            audio_outputs: outs.as_mut_ptr(),
            audio_inputs_count: ins.len() as u32,
            audio_outputs_count: outs.len() as u32,
            in_events: &events,
            out_events: &heard,
        };
        // SAFETY: all of it lives until the call is over, and every channel has room for CHUNK samples
        if !unsafe { (*self.plugin).process.is_some_and(|f| f(self.plugin, &now) != CLAP_PROCESS_ERROR) } {
            return false;
        }
        take_out(&self.ports[1], chunk, side);
        true
    }
}

/// The sound of a chunk into the main port. One with one channel gets `side` of it, or both added up.
pub fn put_in(ports: &mut [Port], chunk: &Chunk, side: Option<usize>) {
    let Some(main) = ports.first_mut() else { return };
    let mono = main.len() == 1;
    for (c, to) in main.iter_mut().enumerate() {
        to.iter_mut().zip(chunk).for_each(|(to, v)| {
            *to = match side {
                None if mono => (v[0] + v[1]) * 0.5,
                Some(s) if mono => v[s],
                _ => v.get(c).copied().unwrap_or(0.0),
            }
        });
    }
}
/// and back. Without a port the sound stays as it is.
pub fn take_out(ports: &[Port], chunk: &mut Chunk, side: Option<usize>) {
    let Some(main) = ports.first().filter(|m| !m.is_empty()) else { return };
    let mono = main.len() == 1;
    for (i, v) in chunk.iter_mut().enumerate() {
        // nobody wants to hear what comes after one that is no number
        let clean = |x: f32| if x.is_finite() { x.clamp(-64.0, 64.0) } else { 0.0 };
        match side {
            Some(s) if mono => v[s] = clean(main[0][i]),
            _ => *v = [clean(main[0][i]), clean(main[mono as usize ^ 1][i])],
        }
    }
}
/// Where the channels of all ports are, as both standards want it.
pub fn places(ports: &mut [Vec<Port>; 2]) -> [Vec<Vec<*mut f32>>; 2] {
    ports.each_mut().map(|p| p.iter_mut().map(|c| c.iter_mut().map(|c| c.as_mut_ptr()).collect()).collect())
}

/// What it has to say about this, None when it knows nothing of it.
fn ask<'a, T>(plugin: *const clap_plugin, what: &CStr) -> Option<&'a T> {
    // SAFETY: the standard says which struct belongs to the name, and it lives as long as the plugin
    unsafe { (*plugin).get_extension?(plugin, what.as_ptr()).cast::<T>().as_ref() }
}

/// What the main thread may do with a plugin while another thread has it for sound. It ends before the plugin does.
#[derive(Clone)]
pub struct Main(*const clap_plugin);

impl Main {
    /// it has asked for that
    pub fn call(&self) {
        // SAFETY: on the main thread, which is the only one that destroys it
        unsafe { (*self.0).on_main_thread.iter().for_each(|f| f(self.0)) }
    }
    /// everything that can be turned and may have keys
    pub fn values(&self) -> Vec<Value> {
        let Some(p) = ask::<clap_plugin_params>(self.0, CLAP_EXT_PARAMS) else { return vec![] };
        let (Some(count), Some(info), Some(now)) = (p.count, p.get_info, p.get_value) else { return vec![] };
        let one = |i: u32| {
            // SAFETY: on the main thread, the plugin fills in the struct when it says yes, and zeros are a good one until then
            unsafe {
                let mut v: clap_param_info = std::mem::zeroed();
                let hidden = CLAP_PARAM_IS_HIDDEN | CLAP_PARAM_IS_READONLY;
                if !info(self.0, i, &mut v) || v.flags & hidden != 0 || v.flags & CLAP_PARAM_IS_AUTOMATABLE == 0 {
                    return None;
                }
                let mut at = v.default_value;
                now(self.0, v.id, &mut at);
                let step = (v.flags & CLAP_PARAM_IS_STEPPED != 0) as u8 as f64;
                let numbers = [v.min_value, v.max_value, v.default_value, at, step].map(|x| x as f32);
                Some(Value { id: v.id, name: words_in(&v.name), part: words_in(&v.module), numbers })
            }
        };
        // SAFETY: on the main thread
        (0..unsafe { count(self.0) }.min(VALUES_MOST)).filter_map(one).collect()
    }
    /// what it writes for a value, empty when it does not say
    pub fn text(&self, id: u32, v: f32) -> String {
        let mut text = [0 as c_char; 128];
        let Some(f) = ask::<clap_plugin_params>(self.0, CLAP_EXT_PARAMS).and_then(|p| p.value_to_text) else { return String::new() };
        // SAFETY: on the main thread, and it is told how much room there is
        if unsafe { f(self.0, id, v as f64, text.as_mut_ptr(), text.len() as u32) } { words_in(&text) } else { String::new() }
    }
    const KIND: &CStr = match () {
        _ if cfg!(windows) => CLAP_WINDOW_API_WIN32,
        _ if cfg!(target_os = "macos") => CLAP_WINDOW_API_COCOA,
        _ => CLAP_WINDOW_API_X11,
    };
    /// it has something for a window
    pub fn shows(&self) -> bool {
        // SAFETY: on the main thread
        ask::<clap_plugin_gui>(self.0, CLAP_EXT_GUI)
            .is_some_and(|g| g.is_api_supported.is_some_and(|f| unsafe { f(self.0, Main::KIND.as_ptr(), false) }))
    }
    /// Puts what it shows into this window. None when it does not work.
    pub fn open(&self, parent: usize, scale: f64) -> Option<Inside> {
        let kind = Main::KIND;
        let g = ask::<clap_plugin_gui>(self.0, CLAP_EXT_GUI)?;
        let to = clap_window { api: kind.as_ptr(), specific: clap_window_handle { ptr: parent as *mut c_void } };
        // SAFETY: on the main thread, in the order the standard asks for, and the window lives until `close`
        unsafe {
            if !g.create?(self.0, kind.as_ptr(), false) {
                return None;
            }
            // a Mac does that by itself
            if let (false, Some(f)) = (cfg!(target_os = "macos"), g.set_scale) {
                f(self.0, scale);
            }
            let resizes = g.can_resize.is_some_and(|f| f(self.0));
            let (mut w, mut h) = (0, 0);
            let known = g.get_size.is_some_and(|f| f(self.0, &mut w, &mut h)) && w > 0 && h > 0;
            if !g.set_parent.is_some_and(|f| f(self.0, &to)) {
                self.close();
                return None;
            }
            g.show.iter().for_each(|f| _ = f(self.0));
            Some(Inside { size: if known { (w, h) } else { (640, 480) }, resizes })
        }
    }
    /// Be as large as this. Says how large it is then.
    pub fn fit(&self, (mut w, mut h): (u32, u32)) -> (u32, u32) {
        let Some(g) = ask::<clap_plugin_gui>(self.0, CLAP_EXT_GUI) else { return (w, h) };
        // SAFETY: on the main thread, between `open` and `close`
        unsafe {
            if g.can_resize.is_some_and(|f| f(self.0)) {
                g.adjust_size.iter().for_each(|f| _ = f(self.0, &mut w, &mut h));
                g.set_size.iter().for_each(|f| _ = f(self.0, w, h));
            }
        }
        (w, h)
    }
    pub fn close(&self) {
        if let Some(f) = ask::<clap_plugin_gui>(self.0, CLAP_EXT_GUI).and_then(|g| g.destroy) {
            // SAFETY: on the main thread, and `open` has made it
            unsafe { f(self.0) }
        }
    }
    /// samples it is late
    pub fn delay(&self) -> u32 {
        // SAFETY: on the main thread, and it is active
        ask::<clap_plugin_latency>(self.0, CLAP_EXT_LATENCY).and_then(|l| l.get).map_or(0, |f| unsafe { f(self.0) })
    }
    /// Be set like this. False when it does not take it.
    pub fn load(&self, state: &[u8]) -> bool {
        let mut rest = state;
        let from = clap_istream { ctx: (&raw mut rest).cast(), read: Some(read) };
        let Some(load) = ask::<clap_plugin_state>(self.0, CLAP_EXT_STATE).and_then(|s| s.load) else { return false };
        // SAFETY: on the main thread, and the stream lives until it is done
        unsafe { load(self.0, &from) }
    }
    /// How it is set. Empty when it does not say, None when that is more than `STATE_MOST`.
    pub fn save(&self) -> Option<Vec<u8>> {
        let mut all: Vec<u8> = vec![];
        let to = clap_ostream { ctx: (&raw mut all).cast(), write: Some(write) };
        let Some(save) = ask::<clap_plugin_state>(self.0, CLAP_EXT_STATE).and_then(|s| s.save) else { return Some(vec![]) };
        // SAFETY: as above
        let done = unsafe { save(self.0, &to) };
        if done { Some(all) } else { (all.len() < STATE_MOST).then(Vec::new) }
    }
}

unsafe extern "C" fn read(from: *const clap_istream, to: *mut c_void, most: u64) -> i64 {
    // SAFETY: `load` has put it there, and the plugin has room for `most` bytes
    unsafe {
        let rest = &mut *(*from).ctx.cast::<&[u8]>();
        let n = rest.len().min(most as usize);
        std::ptr::copy_nonoverlapping(rest.as_ptr(), to.cast(), n);
        *rest = &rest[n..];
        n as i64
    }
}
unsafe extern "C" fn write(to: *const clap_ostream, from: *const c_void, n: u64) -> i64 {
    // SAFETY: `save` has put it there, and the plugin has `n` bytes at `from`
    unsafe {
        let all = &mut *(*to).ctx.cast::<Vec<u8>>();
        if n == 0 {
            return 0;
        }
        if from.is_null() {
            return -1;
        }
        if n as usize > STATE_MOST - all.len() {
            all.resize(STATE_MOST, 0); // so that `save` knows why
            return -1;
        }
        all.extend_from_slice(std::slice::from_raw_parts(from.cast(), n as usize));
        n as i64
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        window::forget(self.hooks.n);
        // SAFETY: on the main thread, and nobody else has it
        unsafe { (*self.plugin).destroy.iter().for_each(|f| f(self.plugin)) }
    }
}
