//! The interface of VST2 plugins, written down by ourselves. The numbers and the layout come from src/api.rs of
//! github.com/RustAudio/vst-rs by Marko Mijalkovic and others, MIT. Nothing of Steinberg's SDK is used.
use std::ffi::c_void;

/// what a file offers under `VSTPluginMain`: it gets what the plugin may ask
pub type Entry = extern "C" fn(Ask) -> *mut Effect;
/// The plugin, what is asked, and a number, a larger one, a place and a value that belong to it. Both sides have one.
pub type Ask = extern "C" fn(*mut Effect, i32, i32, isize, *mut c_void, f32) -> isize;
pub type Process = extern "C" fn(*mut Effect, *const *const f32, *mut *mut f32, i32);

/// A plugin. Its functions can be missing in one that is damaged.
#[repr(C)]
pub struct Effect {
    pub magic: i32,
    pub ask: Option<Ask>,
    /// adds to what is there already, no longer used
    pub adds: Option<Process>,
    pub set: Option<extern "C" fn(*mut Effect, i32, f32)>,
    pub get: Option<extern "C" fn(*mut Effect, i32) -> f32>,
    pub programs: i32,
    pub values: i32,
    pub inputs: i32,
    pub outputs: i32,
    pub flags: i32,
    pub for_host: [isize; 2],
    pub delay: i32,
    pub unused: [i32; 2],
    pub unused_ratio: f32,
    pub own: *mut c_void,
    pub user: *mut c_void,
    pub id: i32,
    pub version: i32,
    pub process: Option<Process>,
    pub process_double: Option<Process>,
    pub future: [u8; 56],
}
/// "VstP"
pub const MAGIC: i32 = i32::from_be_bytes(*b"VstP");

/// bits of `Effect::flags`
pub mod flags {
    pub const EDITOR: i32 = 1;
    /// it writes over what is in the output, all but the oldest do
    pub const REPLACES: i32 = 1 << 4;
    pub const CHUNKS: i32 = 1 << 5;
    pub const SYNTH: i32 = 1 << 8;
}

/// what rustcut asks a plugin
pub mod ask {
    pub const OPEN: i32 = 0;
    pub const CLOSE: i32 = 1;
    pub const LABEL: i32 = 6;
    pub const DISPLAY: i32 = 7;
    pub const NAME: i32 = 8;
    pub const RATE: i32 = 10;
    pub const BLOCK: i32 = 11;
    pub const ON: i32 = 12;
    pub const RECT: i32 = 13;
    pub const SHOW: i32 = 14;
    pub const HIDE: i32 = 15;
    pub const IDLE: i32 = 19;
    pub const SAVE: i32 = 23;
    pub const LOAD: i32 = 24;
    pub const AUTOMATES: i32 = 26;
    pub const CATEGORY: i32 = 35;
    pub const EFFECT_NAME: i32 = 45;
    pub const VENDOR: i32 = 47;
    pub const PRODUCT: i32 = 48;
    pub const NEXT_IN_SHELL: i32 = 70;
    pub const START: i32 = 71;
    pub const STOP: i32 = 72;
}
/// answers to `ask::CATEGORY`
pub mod category {
    pub const SYNTH: isize = 2;
    pub const SHELL: isize = 10;
}

/// what a plugin asks rustcut
pub mod host {
    pub const AUTOMATE: i32 = 0;
    pub const VERSION: i32 = 1;
    pub const CURRENT_ID: i32 = 2;
    pub const TIME: i32 = 7;
    pub const IO_CHANGED: i32 = 13;
    pub const SIZE: i32 = 15;
    pub const RATE: i32 = 16;
    pub const BLOCK: i32 = 17;
    pub const LEVEL: i32 = 23;
    pub const VENDOR: i32 = 32;
    pub const PRODUCT: i32 = 33;
    pub const VENDOR_VERSION: i32 = 34;
    pub const CAN_DO: i32 = 37;
    pub const LANGUAGE: i32 = 38;
    pub const UPDATE: i32 = 42;
    pub const BEGIN: i32 = 43;
    pub const END: i32 = 44;
}

/// where the sound is, as `host::TIME` gives it
#[repr(C)]
#[derive(Default)]
pub struct Time {
    pub sample: f64,
    pub rate: f64,
    pub nanoseconds: f64,
    pub beats: f64,
    pub tempo: f64,
    pub bar: f64,
    pub cycle: [f64; 2],
    pub beats_in_bar: i32,
    pub beat_is: i32,
    pub frame: [i32; 2],
    pub to_clock: i32,
    pub flags: i32,
}

/// Offsets for 64 and for 32 bit, as a C compiler makes them.
const fn of(wide: usize, narrow: usize) -> usize {
    if size_of::<usize>() == 8 { wide } else { narrow }
}
const _: () = {
    use std::mem::offset_of;
    assert!(size_of::<Effect>() == of(192, 144) && offset_of!(Effect, flags) == of(56, 36) && offset_of!(Effect, delay) == of(80, 48));
    assert!(offset_of!(Effect, id) == of(112, 72) && offset_of!(Effect, process) == of(120, 80));
    assert!(size_of::<Time>() == 88 && offset_of!(Time, beats_in_bar) == 64 && offset_of!(Time, flags) == 84);
};
