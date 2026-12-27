#[path = "../../src/plugins/parts.rs"]
pub mod parts;
#[path = "../../src/plugins/shared.rs"]
pub mod shared;
#[path = "../../src/plugins/side.rs"]
pub mod side;
#[path = "../../src/plugins/vst2.rs"]
pub mod vst2;
#[path = "../../src/plugins/vst2_api.rs"]
pub mod vst2_api;
#[path = "../../src/plugins/window.rs"]
pub mod window;

/// The other kinds have been 64 bit for long.
pub mod kinds {
    pub use super::vst2::{Library, Main, Running};
    pub fn is_vst2(_: &std::path::Path) -> bool {
        true
    }
}
