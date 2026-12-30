mod actions;
#[cfg(test)]
mod agree_tests;
mod alike;
mod app;
mod captions;
mod editor;
mod effect_files;
mod export;
mod fetching;
mod files;
mod fonts;
mod history;
mod inspector;
mod inspector_animation;
mod keyframes;
mod keys;
#[cfg(test)]
mod lang_tests;
mod layouts;
mod library;
mod lines;
mod listen;
mod loudness;
#[cfg(target_os = "macos")]
mod mac;
mod mark;
mod mixer;
mod multicam;
mod music;
#[cfg(debug_assertions)]
mod names;
mod paste;
mod plugins;
mod preview;
mod prompter;
mod record;
mod room;
mod saved;
mod scopes;
mod search;
mod settings;
mod shared;
mod source;
mod spectrum;
mod speech;
mod templates;
#[cfg(test)]
mod tests;
mod theme;
mod thumbs;
mod timeline;
mod tracing;
mod transcript;
mod transport;
mod trouble;
mod tutorial;
mod updating;
mod widgets;
pub(crate) use widgets::clock;
mod workspace;

pub use actions::Action;
pub use app::start;
pub use editor::{Ask, Drop, Editor, Msg, Swap};
pub use effect_files::now as effect_files_now;
pub use fonts::load as load_fonts;
pub use plugins::load as load_plugins;
pub use settings::{Settings, config_dir};
