//! VST2 files inside of the test program: a shell with one that makes everything half as loud and one that is 1000 samples late
//! too, one plugin alone, and an instrument. They also do what others do wrong.
// SAFETY, for all of this file: only our own host calls it, with pointers that are good as long as the call
#![allow(clippy::undocumented_unsafe_blocks)]
use super::vst2_api::{Ask, Effect, MAGIC, ask, category, flags, host};
use crate::audio::CHUNK;
use std::collections::VecDeque;
use std::ffi::{CStr, c_void};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

/// samples "Late" is late
const DELAY: usize = 1000;
/// four letters, as everybody writes them
pub const HALF: i32 = i32::from_be_bytes(*b"Half");
pub const LATE: i32 = i32::from_be_bytes(*b"Late");
const SHELL: i32 = i32::from_be_bytes(*b"Shel");
const SYNTH: i32 = i32::from_be_bytes(*b"Synt");

struct State {
    host: Ask,
    kind: i32,
    gain: f32,
    line: VecDeque<[f32; 2]>,
    bytes: [u8; 4],
    asked: usize,
    chunks: usize,
}

pub extern "C" fn shell(host: Ask) -> *mut Effect {
    match host(null_mut(), host::CURRENT_ID, 0, 0, null_mut(), 0.0) as i32 {
        0 => effect(host, SHELL),
        n => effect(host, n),
    }
}
pub extern "C" fn alone(host: Ask) -> *mut Effect {
    effect(host, HALF)
}
/// What it does wrong is the end of the name of its file.
pub extern "C" fn wrong(host: Ask) -> *mut Effect {
    static MADE: AtomicU32 = AtomicU32::new(0);
    // one process has room for one
    if is("null") || is("mono") && MADE.fetch_add(1, SeqCst) > 0 {
        return null_mut();
    }
    let e = effect(host, HALF);
    unsafe {
        (*e).ask = Some(wrong_answer);
        (*e).process = Some(wrong_process);
        match () {
            _ if is("number") => (*e).id = 0,
            _ if is("late") => (*e).delay = i32::MAX,
            _ if is("magic") => (*e).magic = 0,
            _ if is("many") => (*e).outputs = 100,
            _ if is("empty") => (*e).flags |= flags::CHUNKS,
            _ if is("mono") => ((*e).inputs, (*e).outputs) = (1, 1),
            _ => {}
        }
    }
    e
}
fn is(what: &str) -> bool {
    std::env::var("RUSTCUT_TEST_PLUGIN").is_ok_and(|f| f.ends_with(&format!("-{what}.vst")))
}
extern "C" fn wrong_answer(e: *mut Effect, what: i32, i: i32, value: isize, ptr: *mut c_void, opt: f32) -> isize {
    let s = state(e);
    match what {
        ask::OPEN if is("number") => unsafe { (*e).id = HALF },
        #[cfg(unix)]
        ask::OPEN if is("starts") => drop(std::process::Command::new("sleep").arg("20").spawn()),
        // it is only late while it is on, and says so each time
        ask::ON if is("switches") => {
            unsafe { (*e).delay = if value == 1 { DELAY as i32 } else { 0 } };
            s.line = vec![[0.0; 2]; DELAY].into();
            (s.host)(e, host::IO_CHANGED, 0, 0, null_mut(), 0.0);
        }
        // nothing to say, and that without an address
        ask::SAVE if is("empty") => return 0,
        _ => {}
    }
    answer(e, what, i, value, ptr, opt)
}
extern "C" fn wrong_process(e: *mut Effect, from: *const *const f32, to: *mut *mut f32, n: i32) {
    let s = state(e);
    s.chunks += 1;
    let grows = [("grows", 8), ("bursts", 100)].into_iter().find(|g| is(g.0) && s.chunks == 50);
    if let Some((_, n)) = grows {
        unsafe { (*e).outputs = n };
        (s.host)(e, host::IO_CHANGED, 0, 0, null_mut(), 0.0);
    }
    if is("clock") {
        let time = (s.host)(e, host::TIME, 0, 0, null_mut(), 0.0) as *const [f64; 5];
        let [_, _, _, beats, tempo] = unsafe { *time };
        let v = [beats / 100.0, tempo / 1000.0];
        return (0..2).for_each(|c| unsafe { std::slice::from_raw_parts_mut(*to.add(c), n as usize) }.fill(v[c] as f32));
    }
    for i in 0..n as usize {
        let mut v = [0, 1].map(|c| unsafe { *(*from.add(c)).add(i) });
        if is("switches") {
            s.line.push_back(v);
            v = s.line.pop_front().unwrap();
        }
        // it writes into all that it says it has, also in the chunk in which it says so
        (0..unsafe { (*e).outputs } as usize).for_each(|c| unsafe { *(*to.add(c)).add(i) = v[c % 2] * s.gain });
    }
}
pub extern "C" fn synth(host: Ask) -> *mut Effect {
    effect(host, SYNTH)
}

fn effect(host: Ask, kind: i32) -> *mut Effect {
    // it is not there yet, and some of this nobody has ever heard of
    assert_eq!(host(null_mut(), host::VERSION, 0, 0, null_mut(), 0.0), 2400);
    assert_eq!(host(null_mut(), host::AUTOMATE, 0, 0, null_mut(), 0.5), 0);
    assert_eq!(host(null_mut(), 999, -5, 77, null_mut(), f32::NAN), 0);
    assert_eq!(host(null_mut(), host::IO_CHANGED, 0, 0, null_mut(), 0.0), 0);
    let state = State { host, kind, gain: 0.5, line: vec![[0.0; 2]; DELAY].into(), bytes: [0; 4], asked: 0, chunks: 0 };
    let kinds = if kind == LATE { flags::CHUNKS } else { 0 } | if kind == SYNTH { flags::SYNTH } else { 0 };
    Box::into_raw(Box::new(Effect {
        magic: MAGIC,
        ask: Some(answer),
        adds: None,
        set: Some(set),
        get: Some(get),
        programs: 1,
        values: 2,
        inputs: 2,
        outputs: 2,
        flags: flags::REPLACES | kinds,
        for_host: [0; 2],
        // it says the truth only once it is switched on
        delay: 0,
        unused: [0; 2],
        unused_ratio: 1.0,
        own: Box::into_raw(Box::new(state)).cast(),
        user: null_mut(),
        id: kind,
        version: 1,
        process: Some(process),
        process_double: None,
        future: [0; 56],
    }))
}

fn state<'a>(e: *mut Effect) -> &'a mut State {
    unsafe { &mut *(*e).own.cast::<State>() }
}
extern "C" fn set(e: *mut Effect, i: i32, v: f32) {
    let s = state(e);
    if i == 1 {
        s.gain = v;
        // what somebody turns there and what it was told looks the same to it
        (s.host)(e, host::AUTOMATE, 1, 0, null_mut(), v);
    }
}
extern "C" fn get(e: *mut Effect, i: i32) -> f32 {
    if i == 1 { state(e).gain } else { 0.0 }
}
fn write(to: *mut c_void, text: &str) {
    unsafe { to.cast::<u8>().copy_from_nonoverlapping([text.as_bytes(), &[0]].concat().as_ptr(), text.len() + 1) };
}

// stays English
extern "C" fn answer(e: *mut Effect, what: i32, i: i32, value: isize, ptr: *mut c_void, opt: f32) -> isize {
    let s = state(e);
    match what {
        ask::RATE => assert_eq!(opt, 48000.0),
        ask::BLOCK => assert_eq!(value, CHUNK as isize),
        ask::ON if s.kind == LATE && value == 1 => {
            s.line = vec![[0.0; 2]; DELAY].into();
            unsafe { (*e).delay = DELAY as i32 };
            assert_eq!((s.host)(e, host::IO_CHANGED, 0, 0, null_mut(), 0.0), 1);
        }
        ask::NAME => write(ptr, if i == 1 { "Gain" } else { "A name that is much longer than the eight letters it may have" }),
        ask::DISPLAY => write(ptr, &format!("{:.0}", s.gain * 100.0)),
        ask::LABEL => write(ptr, "%"),
        ask::AUTOMATES => return (i == 1) as isize,
        ask::CATEGORY => return if s.kind == SHELL { category::SHELL } else { 1 },
        ask::EFFECT_NAME => write(ptr, if s.kind == HALF { "Half" } else { "" }),
        ask::PRODUCT => write(ptr, "Something"),
        ask::VENDOR => unsafe { ptr.cast::<u8>().copy_from_nonoverlapping(b"M\xfcller\0".as_ptr(), 7) },
        ask::NEXT_IN_SHELL => {
            s.asked += 1;
            let next = [(HALF, "Half"), (SYNTH, "Synth"), (LATE, "Late")].get(s.asked - 1).copied();
            next.iter().for_each(|n| write(ptr, n.1));
            return next.map_or(0, |n| n.0 as isize);
        }
        ask::SAVE => {
            s.bytes = s.gain.to_le_bytes();
            unsafe { ptr.cast::<*mut u8>().write(s.bytes.as_mut_ptr()) };
            return 4;
        }
        ask::LOAD if value == 4 => s.gain = f32::from_le_bytes(unsafe { ptr.cast::<[u8; 4]>().read_unaligned() }),
        ask::CLOSE => unsafe {
            drop(Box::from_raw((*e).own.cast::<State>()));
            drop(Box::from_raw(e));
        },
        _ => {}
    }
    0
}

extern "C" fn process(e: *mut Effect, from: *const *const f32, to: *mut *mut f32, n: i32) {
    let s = state(e);
    assert_eq!(n as usize, CHUNK);
    s.chunks += 1;
    let time = (s.host)(e, host::TIME, 0, 0, null_mut(), 0.0) as *const [f64; 5];
    let [sample, rate, _, beats, tempo] = unsafe { *time };
    assert!(rate == 48000.0 && tempo == 120.0 && (beats - sample / 24000.0).abs() < 1e-9);
    let can = |what: &CStr| (s.host)(e, host::CAN_DO, 0, 0, what.as_ptr().cast_mut().cast(), 0.0);
    // stays English
    assert_eq!((can(c"sizeWindow"), can(c"anything else")), (1, 0));
    for i in 0..CHUNK {
        let mut v = [0, 1].map(|c| unsafe { *(*from.add(c)).add(i) });
        if s.kind == LATE {
            s.line.push_back(v);
            v = s.line.pop_front().unwrap();
        }
        (0..2).for_each(|c| unsafe { *(*to.add(c)).add(i) = v[c] * s.gain });
    }
}
