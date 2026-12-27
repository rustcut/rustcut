//! A CLAP file inside of the test program, with plugins that do what others do by accident.
use crate::audio::CHUNK;
use clap_sys::entry::clap_plugin_entry;
use clap_sys::events::{
    CLAP_EVENT_PARAM_GESTURE_BEGIN, CLAP_EVENT_PARAM_GESTURE_END, CLAP_EVENT_PARAM_VALUE, clap_event_header, clap_event_param_gesture,
    clap_event_param_value,
};
use clap_sys::ext::audio_ports::{CLAP_EXT_AUDIO_PORTS, clap_audio_port_info, clap_plugin_audio_ports};
use clap_sys::ext::latency::{CLAP_EXT_LATENCY, clap_plugin_latency};
use clap_sys::ext::params::{
    CLAP_EXT_PARAMS, CLAP_PARAM_IS_AUTOMATABLE, CLAP_PARAM_IS_HIDDEN, CLAP_PARAM_IS_STEPPED, clap_param_info, clap_plugin_params,
};
use clap_sys::ext::render::{CLAP_EXT_RENDER, CLAP_RENDER_OFFLINE, clap_plugin_render};
use clap_sys::ext::state::{CLAP_EXT_STATE, clap_plugin_state};
use clap_sys::factory::plugin_factory::clap_plugin_factory;
use clap_sys::host::clap_host;
use clap_sys::plugin::{clap_plugin, clap_plugin_descriptor};
use clap_sys::process::{CLAP_PROCESS_CONTINUE, CLAP_PROCESS_ERROR, clap_process};
use clap_sys::stream::{clap_istream, clap_ostream};
use clap_sys::version::CLAP_VERSION;
use std::collections::VecDeque;
use std::ffi::{CStr, c_char, c_void};
use std::ptr::{null, null_mut};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

pub const FILE: &str = "/rustcut-test-plugin";
pub const DELAY: usize = 1000;
/// samples "later" is late once its gain is 1 or more
pub const LATER: usize = 3000;

const IDS: [&CStr; 19] = [
    c"huge", c"half", c"late", c"crash", c"hang", c"slow", c"mono", c"broken", c"hand", c"errs", c"later", c"offline", c"stays", c"stuck",
    c"thinks", c"tired", c"heavy", c"mute", c"clock",
];

pub static ENTRY: clap_plugin_entry =
    clap_plugin_entry { clap_version: CLAP_VERSION, init: Some(init), deinit: Some(deinit), get_factory: Some(factory) };
static FACTORY: clap_plugin_factory =
    clap_plugin_factory { get_plugin_count: Some(count), get_plugin_descriptor: Some(about), create_plugin: Some(create) };
// stays English
static ABOUT: [clap_plugin_descriptor; IDS.len()] = {
    let mut all = [clap_plugin_descriptor {
        clap_version: CLAP_VERSION,
        id: null(),
        name: c"Test".as_ptr(),
        vendor: c"rustcut".as_ptr(),
        url: null(),
        manual_url: null(),
        support_url: null(),
        version: null(),
        description: null(),
        features: null(),
    }; IDS.len()];
    let mut i = 0;
    while i < IDS.len() {
        all[i].id = IDS[i].as_ptr();
        i += 1;
    }
    all
};

/// so long "tired" is slow after its first chunk
const TIRED: Duration = Duration::from_millis(4500);
static BEGIN: LazyLock<Instant> = LazyLock::new(Instant::now);

struct State {
    id: &'static CStr,
    line: VecDeque<[f32; 2]>,
    chunks: usize,
    /// what it makes of the sound, and all of its state
    gain: f32,
    /// what "later" is late by since it was started, and wants to be by its gain
    late: usize,
    offline: bool,
    host: *const clap_host,
}
impl State {
    fn wants(&self) -> usize {
        if self.gain >= 1.0 { LATER } else { 200 }
    }
}

unsafe extern "C" fn init(_: *const c_char) -> bool {
    println!("a plugin that talks\nwake 1");
    true
}
unsafe extern "C" fn deinit() {}
unsafe extern "C" fn factory(_: *const c_char) -> *const c_void {
    (&raw const FACTORY).cast()
}
unsafe extern "C" fn count(_: *const clap_plugin_factory) -> u32 {
    IDS.len() as u32
}
unsafe extern "C" fn about(_: *const clap_plugin_factory, i: u32) -> *const clap_plugin_descriptor {
    ABOUT.get(i as usize).map_or(null(), |a| a)
}
unsafe extern "C" fn create(_: *const clap_plugin_factory, host: *const clap_host, id: *const c_char) -> *const clap_plugin {
    // SAFETY: the host gives a text that ends with a zero
    let id = unsafe { CStr::from_ptr(id) };
    let Some(i) = IDS.iter().position(|x| *x == id) else { return null() };
    let state = Box::new(State { id: IDS[i], line: [[0.0; 2]; DELAY].into(), chunks: 0, gain: 0.5, late: 200, offline: false, host });
    if id == c"heavy" {
        std::thread::sleep(Duration::from_millis(400));
    }
    #[cfg(unix)]
    if id == c"stays" {
        extern "C" fn stay() {
            std::thread::sleep(Duration::from_secs(60));
        }
        // SAFETY: it is a function that takes nothing
        unsafe { libc::atexit(stay) };
    }
    Box::into_raw(Box::new(clap_plugin {
        desc: &ABOUT[i],
        plugin_data: Box::into_raw(state).cast(),
        init: Some(start),
        destroy: Some(destroy),
        activate: Some(activate),
        deactivate: Some(nothing),
        start_processing: Some(start),
        stop_processing: Some(nothing),
        reset: Some(reset),
        process: Some(process),
        get_extension: Some(extension),
        on_main_thread: Some(nothing),
    }))
}

/// # Safety
/// Only for a plugin out of `create`.
#[allow(clippy::mut_from_ref)]
unsafe fn state<'a>(p: *const clap_plugin) -> &'a mut State {
    // SAFETY: `create` has put it there, and the host calls from one thread at a time
    unsafe { &mut *(*p).plugin_data.cast::<State>() }
}
unsafe extern "C" fn start(p: *const clap_plugin) -> bool {
    // SAFETY: see `state`
    unsafe { state(p) }.id != c"broken"
}
unsafe extern "C" fn nothing(_: *const clap_plugin) {}
unsafe extern "C" fn activate(p: *const clap_plugin, _: f64, _: u32, _: u32) -> bool {
    // SAFETY: see `state`
    let s = unsafe { state(p) };
    if s.id == c"later" {
        s.late = s.wants();
        s.line = vec![[0.0; 2]; s.late].into();
    }
    true
}
unsafe extern "C" fn destroy(p: *const clap_plugin) {
    // SAFETY: both came out of a box in `create`
    unsafe {
        drop(Box::from_raw((*p).plugin_data.cast::<State>()));
        drop(Box::from_raw(p.cast_mut()));
    }
}
unsafe extern "C" fn reset(p: *const clap_plugin) {
    // SAFETY: see `state`
    unsafe { state(p) }.line.iter_mut().for_each(|v| *v = [0.0; 2]);
}
unsafe extern "C" fn extension(_: *const clap_plugin, id: *const c_char) -> *const c_void {
    static PORTS: clap_plugin_audio_ports = clap_plugin_audio_ports { count: Some(one), get: Some(port) };
    static PARAMS: clap_plugin_params = clap_plugin_params {
        count: Some(values),
        get_info: Some(info),
        get_value: Some(value),
        value_to_text: Some(text),
        text_to_value: None,
        flush: None,
    };
    static STATE: clap_plugin_state = clap_plugin_state { save: Some(save), load: Some(load) };
    static RENDER: clap_plugin_render = clap_plugin_render { has_hard_realtime_requirement: None, set: Some(render) };
    static LATENCY: clap_plugin_latency = clap_plugin_latency { get: Some(delay) };
    // SAFETY: the host gives a text that ends with a zero
    match unsafe { CStr::from_ptr(id) } {
        i if i == CLAP_EXT_AUDIO_PORTS => (&raw const PORTS).cast(),
        i if i == CLAP_EXT_PARAMS => (&raw const PARAMS).cast(),
        i if i == CLAP_EXT_STATE => (&raw const STATE).cast(),
        i if i == CLAP_EXT_RENDER => (&raw const RENDER).cast(),
        i if i == CLAP_EXT_LATENCY => (&raw const LATENCY).cast(),
        _ => null(),
    }
}
/// Its gain is value 7. The second one is for nobody, and the third has steps.
unsafe extern "C" fn values(_: *const clap_plugin) -> u32 {
    3
}
// stays English
unsafe extern "C" fn info(_: *const clap_plugin, i: u32, to: *mut clap_param_info) -> bool {
    let (name, flags) = match i {
        0 => ("Gain", CLAP_PARAM_IS_AUTOMATABLE),
        1 => ("Secret", CLAP_PARAM_IS_AUTOMATABLE | CLAP_PARAM_IS_HIDDEN),
        _ => ("Mode", CLAP_PARAM_IS_AUTOMATABLE | CLAP_PARAM_IS_STEPPED),
    };
    // SAFETY: the host gives a struct to fill in
    unsafe {
        let v = &mut *to;
        (v.id, v.flags, v.min_value, v.max_value, v.default_value) = (7 + i, flags, -4.0, 4.0, 0.5 * (i == 0) as u8 as f64);
        v.name.iter_mut().zip(name.bytes()).for_each(|(to, b)| *to = b as c_char);
        v.module.iter_mut().zip(b"All/Of it").for_each(|(to, b)| *to = *b as c_char);
    }
    true
}
unsafe extern "C" fn value(p: *const clap_plugin, id: u32, to: *mut f64) -> bool {
    // SAFETY: the host gives a number to fill in, for the rest see `state`
    unsafe { *to = if id == 7 { state(p).gain as f64 } else { 0.0 } };
    true
}
// stays English
unsafe extern "C" fn text(_: *const clap_plugin, id: u32, v: f64, to: *mut c_char, room: u32) -> bool {
    let words = format!("{id} is {v:.2}\0");
    // SAFETY: there is as much room as the host says
    unsafe { std::ptr::copy_nonoverlapping(words.as_ptr().cast(), to, words.len().min(room as usize)) };
    true
}
unsafe extern "C" fn save(p: *const clap_plugin, to: *const clap_ostream) -> bool {
    // SAFETY: the host gives a stream that takes bytes, for the rest see `state`
    unsafe {
        let s = state(p);
        let Some(write) = (*to).write else { return false };
        let bytes = s.gain.to_le_bytes();
        if s.id == c"huge" {
            let block = vec![7u8; 1 << 20];
            return (0..40).all(|_| write(to, block.as_ptr().cast(), block.len() as u64) > 0);
        }
        if s.id == c"mute" {
            return false;
        }
        // in pieces, as the standard allows, and real ones write lists that are empty
        write(to, std::ptr::null(), 0) == 0 && bytes.iter().all(|b| write(to, (&raw const *b).cast(), 1) == 1)
    }
}
unsafe extern "C" fn load(p: *const clap_plugin, from: *const clap_istream) -> bool {
    // SAFETY: the host gives a stream that fills in as many bytes as there is room for, for the rest see `state`
    unsafe {
        let mut bytes = [0u8; 100];
        let Some(read) = (*from).read else { return false };
        if read(from, bytes.as_mut_ptr().cast(), 100) != 4
            || read(from, bytes.as_mut_ptr().cast(), 100) != 0
            || read(from, null_mut(), 0) != 0
        {
            return false;
        }
        state(p).gain = f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    }
    true
}
unsafe extern "C" fn one(_: *const clap_plugin, _: bool) -> u32 {
    1
}
unsafe extern "C" fn port(p: *const clap_plugin, _: u32, _: bool, info: *mut clap_audio_port_info) -> bool {
    // SAFETY: the host gives a struct to fill in, for the rest see `state`
    unsafe { (*info).channel_count = if state(p).id == c"mono" { 1 } else { 2 } };
    true
}
unsafe extern "C" fn delay(p: *const clap_plugin) -> u32 {
    // SAFETY: see `state`
    let s = unsafe { state(p) };
    match s.id {
        i if i == c"late" => DELAY as u32,
        i if i == c"later" => s.late as u32,
        _ => 0,
    }
}
unsafe extern "C" fn render(p: *const clap_plugin, mode: i32) -> bool {
    // SAFETY: see `state`
    unsafe { state(p) }.offline = mode == CLAP_RENDER_OFFLINE;
    true
}
unsafe extern "C" fn process(p: *const clap_plugin, now: *const clap_process) -> i32 {
    // SAFETY: the host gives one port on each side with as many channels as it was told, each with `frames_count` samples
    unsafe {
        let s = state(p);
        s.chunks += 1;
        match s.id {
            i if i == c"crash" && s.chunks > 100 => std::process::abort(),
            i if i == c"stuck" || i == c"hang" && s.chunks > 100 => loop {
                std::thread::sleep(Duration::from_secs(1));
            },
            i if i == c"errs" => return CLAP_PROCESS_ERROR,
            i if (i == c"slow" || i == c"tired" && BEGIN.elapsed() < TIRED) && s.chunks.is_multiple_of(4) => {
                std::thread::sleep(Duration::from_millis(30))
            }
            _ => {}
        }
        let (from, to) = (&*(*now).audio_inputs, &*(*now).audio_outputs);
        assert!((*now).frames_count as usize == CHUNK);
        let turned = &*(*now).in_events;
        for i in 0..turned.size.map_or(0, |f| f(turned)) {
            let Some(e) = turned.get.and_then(|f| f(turned, i).as_ref()) else { continue };
            if e.type_ == CLAP_EVENT_PARAM_VALUE && e.size as usize == size_of::<clap_event_param_value>() {
                let e = &*std::ptr::from_ref(e).cast::<clap_event_param_value>();
                if e.param_id == 7 {
                    // it works out something each time it is told, also when that is what it knows
                    if s.id == c"thinks" && s.chunks > 1 {
                        std::thread::sleep(Duration::from_millis(1000));
                    }
                    s.gain = e.value as f32;
                    if let (true, Some(f)) = (s.id == c"later" && s.wants() != s.late, (*s.host).request_restart) {
                        f(s.host);
                    }
                }
            }
        }
        // somebody turns it down in its window
        if s.id == c"hand" && s.chunks == 40 && s.gain == 0.5 {
            let head = |type_, size| clap_event_header { size, time: 0, space_id: 0, type_, flags: 0 };
            let to = &*(*now).out_events;
            let push = |e: *const clap_event_header| to.try_push.is_some_and(|f| f(to, e));
            let hand = |on| clap_event_param_gesture { header: head(on, size_of::<clap_event_param_gesture>() as u32), param_id: 7 };
            let v = clap_event_param_value {
                header: head(CLAP_EVENT_PARAM_VALUE, size_of::<clap_event_param_value>() as u32),
                param_id: 7,
                cookie: std::ptr::null_mut(),
                note_id: -1,
                port_index: -1,
                channel: -1,
                key: -1,
                value: 0.25,
            };
            s.gain = 0.25;
            push(&hand(CLAP_EVENT_PARAM_GESTURE_BEGIN).header);
            push(&v.header);
            push(&hand(CLAP_EVENT_PARAM_GESTURE_END).header);
        }
        if s.id == c"clock" {
            let t = &*(*now).transport;
            let v = [t.song_pos_beats as f64 / (1u64 << 31) as f64 / 100.0, t.tempo / 1000.0];
            (0..2).for_each(|c| std::slice::from_raw_parts_mut(*to.data32.add(c), CHUNK).fill(v[c] as f32));
            return CLAP_PROCESS_CONTINUE;
        }
        for i in 0..CHUNK {
            let mut v = [0f32; 2];
            let n = from.channel_count as usize;
            (0..n).for_each(|c| v[c] = *(*from.data32.add(c)).add(i));
            if s.id == c"late" || s.id == c"later" {
                s.line.push_back(v);
                v = s.line.pop_front().unwrap_or_default();
            }
            let gain = match s.id {
                id if id == c"later" => 0.5,
                id if id == c"offline" && s.offline => 0.125,
                _ => s.gain,
            };
            (0..n).for_each(|c| *(*to.data32.add(c)).add(i) = v[c] * gain);
        }
    }
    CLAP_PROCESS_CONTINUE
}
