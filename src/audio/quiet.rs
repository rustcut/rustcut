//! How loud a clip is at one of its frames, to find a place for a cut.
use crate::audio::*;
use crate::model::*;

/// In dB, the loudest 10 ms before and after that frame of what the file has. None while its sound is not decoded.
pub fn level(p: &Project, bank: &Bank, c: &Clip, t: f64) -> Option<f32> {
    let pcm = bank.sound(p, p.media_of(c)?, c, false)?;
    let at = c.sample_at(t, p.fps).max(0) as usize;
    let near = pcm.channels * SR as usize / 100;
    let (all, mid) = (pcm.all(), at * pcm.channels);
    let part = &all[mid.saturating_sub(near).min(all.len())..(mid + near).min(all.len())];
    let sum: f64 = part.iter().map(|v| (*v as f64).powi(2)).sum();
    Some(to_db((sum / part.len().max(1) as f64).sqrt() as f32))
}
