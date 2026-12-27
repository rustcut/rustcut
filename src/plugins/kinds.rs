//! The three standards behind one face, for side.rs.
use super::clap::{self, About, Value};
use super::side::Msg;
use super::vst2;
use super::vst3;
use super::window::Inside;
use crate::audio::Chunk;
use std::path::Path;
use std::sync::mpsc::Sender;

pub enum Library {
    Clap(clap::Library),
    Vst3(vst3::Library),
    Vst2(vst2::Library),
}
pub enum Running {
    Clap(clap::Running),
    Vst3(vst3::Running),
    Vst2(vst2::Running),
}
#[derive(Clone)]
pub enum Main {
    Clap(clap::Main),
    Vst3(vst3::Main),
    Vst2(vst2::Main),
}

macro_rules! either {
    ($what:ident, $self:expr, $x:ident => $do:expr) => {
        match $self {
            $what::Clap($x) => $do,
            $what::Vst3($x) => $do,
            $what::Vst2($x) => $do,
        }
    };
}

/// The file with the program of a plugin, which can be a folder.
pub fn program(path: &Path) -> std::path::PathBuf {
    if is_vst3(path) { vst3::program(path) } else { clap::program(path) }
}
fn ends_in(path: &Path, all: &[&str]) -> bool {
    path.extension().is_some_and(|e| all.iter().any(|a| e.eq_ignore_ascii_case(a)))
}
fn is_vst3(path: &Path) -> bool {
    ends_in(path, &["vst3"])
}
/// The files of the oldest kind end like any other program, a look into them tells more.
pub fn is_vst2(path: &Path) -> bool {
    ends_in(path, &["dll", "so", "vst"])
}

impl Library {
    pub fn open(path: &Path) -> Result<Library, String> {
        match () {
            _ if is_vst3(path) => vst3::Library::open(path).map(Library::Vst3),
            _ if is_vst2(path) => vst2::Library::open(path).map(Library::Vst2),
            _ => clap::Library::open(path).map(Library::Clap),
        }
    }
    pub fn all(&self) -> Result<Vec<About>, String> {
        match self {
            Library::Clap(x) => Ok(x.all()),
            Library::Vst3(x) => Ok(x.all()),
            Library::Vst2(x) => x.all(),
        }
    }
    pub fn make(&self, id: &str, n: u32, tx: Sender<Msg>, state: Option<&[u8]>, offline: bool) -> Result<Running, String> {
        match self {
            Library::Clap(x) => x.make(id, n, tx, state, offline).map(Running::Clap),
            Library::Vst3(x) => x.make(id, n, tx, state, offline).map(Running::Vst3),
            Library::Vst2(x) => x.make(id, n, tx, state, offline).map(Running::Vst2),
        }
    }
}

impl Running {
    pub fn main(&self) -> Main {
        match self {
            Running::Clap(x) => Main::Clap(x.main()),
            Running::Vst3(x) => Main::Vst3(x.main()),
            Running::Vst2(x) => Main::Vst2(x.main()),
        }
    }
    pub fn restarts(&self) -> bool {
        either!(Running, self, x => x.restarts())
    }
    pub fn activate(&mut self) -> bool {
        either!(Running, self, x => x.activate())
    }
    pub fn deactivate(&mut self) {
        either!(Running, self, x => x.deactivate())
    }
    pub fn channels(&self) -> [usize; 2] {
        either!(Running, self, x => x.channels())
    }
    pub fn reset(&mut self) {
        either!(Running, self, x => x.reset())
    }
    pub fn rest(&mut self) {
        either!(Running, self, x => x.rest())
    }
    pub fn run(&mut self, chunk: &mut Chunk, side: Option<usize>, turned: &[(u32, f32)]) -> bool {
        either!(Running, self, x => x.run(chunk, side, turned))
    }
}

impl Main {
    pub fn shows(&self) -> bool {
        either!(Main, self, x => x.shows())
    }
    pub fn open(&self, parent: usize, scale: f64) -> Option<Inside> {
        either!(Main, self, x => x.open(parent, scale))
    }
    pub fn fit(&self, size: (u32, u32)) -> (u32, u32) {
        either!(Main, self, x => x.fit(size))
    }
    pub fn close(&self) {
        either!(Main, self, x => x.close())
    }
    /// A CLAP plugin tells its window by itself.
    pub fn follow(&self, turned: &[(u32, f32)]) {
        if let Main::Vst3(x) = self {
            x.follow(turned)
        }
    }
    pub fn call(&self) {
        // only one of the two asks for that
        if let Main::Clap(x) = self {
            x.call()
        }
    }
    pub fn load(&self, state: &[u8]) -> bool {
        either!(Main, self, x => x.load(state))
    }
    pub fn save(&self) -> Option<Vec<u8>> {
        either!(Main, self, x => x.save())
    }
    pub fn values(&self) -> Vec<Value> {
        either!(Main, self, x => x.values())
    }
    pub fn text(&self, id: u32, v: f32) -> String {
        either!(Main, self, x => x.text(id, v))
    }
    pub fn delay(&self) -> u32 {
        either!(Main, self, x => x.delay())
    }
}
