//! `rustcut plugin FILE` and `rustcut plugin look FILE` for plugins that only a 32 bit program can open. What it does is in
//! ../src/plugins/side.rs, and here is only what that needs from rustcut. It says everything in English, rustcut translates it.
#![windows_subsystem = "windows"]
#![allow(dead_code)]

macro_rules! t {
    ($text:expr) => {
        $text
    };
}

mod audio {
    /// as in rustcut, the size of the shared memory says so too
    pub const CHUNK: usize = 256;
    pub type Chunk = [[f32; 2]; CHUNK];
}
mod model {
    pub const SR: i64 = 48000;
    pub const STATE_MOST: usize = 16 << 20;
    pub use crate::bytes::*;
}
mod lang {
    pub fn speak(_: &str) {}
}
#[path = "../../src/model/bytes.rs"]
mod bytes;
#[path = "../../src/lock.rs"]
mod lock;
mod plugins;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match &args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["plugin", "look", file] => plugins::side::look(file.as_ref()),
        ["plugin", file] => plugins::side::run(file.as_ref()),
        _ => Err("rustcut starts this program for 32 bit plugins".into()),
    };
    std::process::exit(done.is_err() as i32);
}
