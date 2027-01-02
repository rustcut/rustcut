mod cache;
mod find;
mod footage;
#[cfg(test)]
mod formats;
mod frame;
mod hand;
mod hardware;
mod hdr;
mod highlights;
mod inside;
mod lacks;
mod lottie;
mod moves;
mod people;
mod pool;
mod probe;
mod proxy;
mod reader;
mod scenes;
mod spec;
mod steady;
mod stream;
#[cfg(feature = "testing")]
pub mod tests;
mod things;
mod thumbs;
mod timecode;
mod tools;
mod trace;
#[cfg(test)]
mod trace_tests;
mod tracker;

pub use cache::*;
#[cfg(feature = "testing")]
pub use find::tests as coloured;
pub use find::*;
pub use footage::{Survey, survey};
pub use frame::*;
pub use hardware::*;
#[cfg(feature = "testing")]
pub use highlights::tests as made_up;
pub use highlights::{liveliness, sound_part};
pub use inside::*;
pub use lacks::*;
pub use lottie::*;
pub use moves::*;
pub use people::*;
pub use pool::*;
pub use probe::*;
pub use proxy::*;
pub use scenes::*;
pub use spec::*;
pub use steady::*;
pub use stream::*;
pub use things::*;
pub use thumbs::*;
pub use timecode::*;
pub use tools::*;
pub use trace::*;

/// endings of videos, pictures and sounds, each between two spaces
pub const MEDIA_ENDINGS: &str = " mp4 m4v mov mkv webm avi gif ts mts m2ts flv wmv asf 3gp 3g2 mpg mpeg vob mxf ogv dv \
    mp3 m4a aac flac ogg oga opus wma aif aiff wav mka ac3 caf wv \
    jpg jpeg png apng webp bmp tif tiff tga avif heic heif hif lottie tgs cube ";

/// This file was written over, nothing that was found in it counts any more.
pub fn forget(path: &std::path::Path) {
    steady::forget_way(path);
    people::forget_film(path);
    things::forget_things(path);
    find::forget_footage(path);
}

/// Look again at files that could not be looked at: they came back, or ffmpeg did.
pub fn forget_failures() {
    steady::forget_ways();
    people::forget_films();
    things::forget_lost_things();
    find::forget_lost_footage();
}
