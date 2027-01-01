//! The morph cut: what both sides of a cut show moves to where it is in the other picture while one turns into the other. Where that
//! can not be found they only dissolve, and when that is most of the picture all of it does.
use crate::model::*;
use crate::render::between::{Job, Passes};
use crate::render::*;
use eframe::wgpu::{self, TextureFormat::*};

/// Lines of the pictures in which movement is looked for. With twice as many the result is the same and it takes four times as long.
const LINES: f32 = 180.0;
/// Pieces along the longer side in which one looks whether it was found.
const PIECES: f32 = 64.0;
/// So much of what differs has to have its place in both pictures. Cuts in an interview have 0.85 and more, those to another shot
/// 0.2 and less, and a head that comes up from under its cap 0.4.
pub const ALIKE: f32 = 0.6;

impl Passes {
    /// The picture `x` of the way from `a` to `b` in `out`, all as large as the canvas, and one pixel that says how well they fit.
    pub fn morph(
        &self,
        gpu: &Gpu,
        enc: &mut wgpu::CommandEncoder,
        [a, b]: [&wgpu::Texture; 2],
        x: f32,
        out: &wgpu::Texture,
    ) -> [wgpu::Texture; 2] {
        let (d, size) = (&gpu.device, (a.width(), a.height()));
        let ([there, back], [small_a, small_b]) = self.flow(d, enc, [a, b], size, (2.0, LINES));
        let k = PIECES / size.0.max(size.1) as f32;
        let pieces = ((size.0 as f32 * k).ceil().max(1.0) as u32, (size.1 as f32 * k).ceil().max(1.0) as u32);
        let job = |(w, h): (u32, u32)| Job { size: [w as f32, h as f32], x: x.clamp(0.0, 1.0), flow: 1.0, rgba: 2.0, top: 0.0 };
        let [one, other] = [(&small_a, &small_b, &there, &back), (&small_b, &small_a, &back, &there)].map(|(from, to, there, back)| {
            let out = canvas(d, pieces.0, pieces.1, Rgba16Float);
            self.pass(d, enc, &self.pieces, job(pieces), &[(2, from), (3, to), (6, there), (7, back)], &out);
            out
        });
        let trust = canvas(d, pieces.0, pieces.1, Rgba8Unorm);
        self.pass(d, enc, &self.trust, job(pieces), &[(2, &one), (3, &other)], &trust);
        let fit = canvas(d, 1, 1, Rgba8Unorm);
        self.pass(d, enc, &self.whole, job(pieces), &[(2, &trust)], &fit);
        self.pass(d, enc, &self.morph, job(size), &[(2, a), (3, &trust), (4, b), (5, &fit), (6, &there), (7, &back)], out);
        [fit, trust]
    }
}

impl Renderer {
    /// How much of what differs between the two sides of the morph cut into this clip is there because something moved: 1 is all of
    /// it, and below `ALIKE` they only dissolve. None when nothing could be seen. Draws the middle of the cut, not for the ui thread.
    pub fn morph_fit(&mut self, p: &Project, clip: Id) -> Option<f32> {
        let (t, i) = p.find(clip)?;
        let track = &p.tracks[t];
        let (before, after) = track.around(i);
        let mut alone = p.clone();
        alone.tracks.iter_mut().enumerate().for_each(|(n, track)| track.hide = n != t);
        alone.tracks[t].clips[i].off = false;
        let size = fitting((p.w, p.h));
        self.draw(&alone, track.clips[i].start + (after - before) / 2, size, true);
        let (fit, gpu) = (self.fits.get(&clip)?[0].clone(), self.gpu.clone());
        let pixel = std::mem::replace(&mut self.target, fit);
        let px = self.grab(false).read(&gpu);
        self.target = pixel;
        Some(px.ok()?[0] as f32 / 255.0)
    }
}

/// as small as the flow is looked for anyway
fn fitting((w, h): (u32, u32)) -> (u32, u32) {
    let k = (2.0 * LINES / w.min(h).max(1) as f32).min(1.0);
    ((w as f32 * k).round().max(2.0) as u32, (h as f32 * k).round().max(2.0) as u32)
}
