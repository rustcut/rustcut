//! Everything rustcut can do without a window: projects, decoding, drawing, sound, export. The window, `src/ui`, is the program
//! on top of it, a crate of its own, so that a change there does not build all of this again.
// the tests in here are for their own build, the one for the tests of the window only has what those call
#![cfg_attr(all(feature = "testing", not(test)), allow(dead_code, unused_imports))]

// stays English
#[cfg(all(test, not(feature = "testing")))]
compile_error!("without -p rustcut, or with --features testing: crates/testing switches on what the tests need");

// first, the others use its macros
#[macro_use]
pub mod lang;

pub mod audio;
pub mod capture;
pub mod checkup;
pub mod collect;
pub mod crash;
pub mod devices;
pub mod exchange;
pub mod export;
pub mod fetch;
pub mod freesound;
pub mod light;
pub mod lock;
pub mod mcp;
pub mod media;
pub mod memory;
pub mod model;
pub mod opens;
pub mod packs;
pub mod plugins;
pub mod render;
pub mod speech;
pub mod spell;
pub mod template;
pub mod update;
pub mod voices;
