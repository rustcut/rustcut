//! Pictures that are not for looking at: what another track shows or a file, laid where a clip lies, so an effect can go by it.
use super::*;
use crate::render::chain::{DEEP, Given};
use crate::render::layout::{Mat, mul};

#[derive(Default)]
pub(super) struct Guides {
    /// the next scene shows this track and nothing else, also when it is hidden
    pub only: Option<usize>,
    /// What tracks show in this frame, by the timeline they are in, and whether that is final. One that bends many clips is drawn once.
    drawn: HashMap<(u64, usize), (wgpu::Texture, bool)>,
    /// The tracks whose clips wait for such a picture now. They can not be in it, or two that bend each other would never end.
    waiting: Vec<(u64, usize)>,
}

impl Renderer {
    pub(super) fn forget_guides(&mut self) {
        let given = self.chain.given.drain().flat_map(|g| [Some(g.1.by), g.1.first]).flatten();
        let drawn = self.guides.drawn.drain().map(|g| g.1.0);
        given.chain(drawn).collect::<Vec<_>>().into_iter().for_each(|t| self.chain.shelf.give(t));
    }

    /// Has the pictures ready that these effects of a clip on track `n` go by, `placed` says where the texture they work on lies and
    /// `px` how large it is. Those without one do nothing and are left out. False when something is still to come.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn guide(
        &mut self,
        p: &Project,
        c: &Clip,
        (n, key): (usize, u64),
        effects: &mut Vec<EffectNow>,
        placed: &Uniform,
        (px, size): ((f32, f32), (u32, u32)),
        (frame, wait): (i64, bool),
    ) -> bool {
        let mut ready = true;
        effects.retain_mut(|e| {
            let given = match e.guide {
                None => return true,
                Some(Guide::Track { track, .. }) => {
                    bending(p, n, track, frame).and_then(|by| self.track_picture(p, (n, by), (size, frame), wait, &mut ready)).map(|t| {
                        let bind = self.bind([&t.create_view(&Default::default()), &self.chain.white]);
                        let mut u = Uniform::sheet((size.0 as f32, size.1 as f32));
                        let canvas = [[size.0 as f32, 0.0, 0.0], [0.0, size.1 as f32, 0.0], [0.0, 0.0, 1.0]];
                        let sheet = [[px.0, 0.0, 0.0], [0.0, px.1, 0.0], [0.0, 0.0, 1.0]];
                        u.put(mul(sheet, mul(back(placed.mat()), canvas)));
                        (bind, u)
                    })
                }
                Some(Guide::File(m)) => {
                    p.media(m).and_then(|m| self.file_picture(p, c, m, (key, e.id), (px, frame), wait, &mut ready))
                }
            };
            let Some((bind, mut u)) = given else { return false };
            (u.origin[2], u.origin[3]) = px;
            u.window = [0.0, 0.0, px.0, px.1];
            let by = self.laid(&bind, &u, (px.0 as u32, px.1 as u32));
            self.chain.given.insert((key, e.id), Given { first: None, by });
            e.turn[0] = 2.0;
            true
        });
        ready
    }

    /// What track `by` shows at a frame, as large as the canvas and clear where nothing is.
    fn track_picture(
        &mut self,
        p: &Project,
        (n, by): (usize, usize),
        (size, frame): ((u32, u32), i64),
        wait: bool,
        ready: &mut bool,
    ) -> Option<wgpu::Texture> {
        let (me, it) = ((self.inside, n), (self.inside, by));
        if let Some((t, right)) = self.guides.drawn.get(&it) {
            *ready &= right;
            return Some(t.clone());
        }
        if self.guides.waiting.contains(&it) {
            return None;
        }
        self.room.0 -= size.0 as i64 * size.1 as i64;
        if self.room.0 < 0 {
            return None;
        }
        let new = self.chain.shelf.take(&self.gpu.device, size.0, size.1, wgpu::TextureFormat::Rgba8Unorm);
        let mine = std::mem::replace(&mut self.target, new);
        let (clear, full) = (std::mem::replace(&mut self.clear, true), self.full);
        self.guides.waiting.push(me);
        self.guides.only = Some(by);
        let right = self.scene(p, frame, size, wait);
        self.guides.waiting.pop();
        (self.clear, self.full) = (clear, full);
        let t = std::mem::replace(&mut self.target, mine);
        *ready &= right;
        self.guides.drawn.insert(it, (t.clone(), right));
        Some(t)
    }

    /// A file that goes along with a clip, and how it covers a texture with `px` pixels.
    #[allow(clippy::too_many_arguments)]
    fn file_picture(
        &mut self,
        p: &Project,
        c: &Clip,
        m: &Media,
        (key, effect): (u64, Id),
        (px, frame): ((f32, f32), i64),
        wait: bool,
        ready: &mut bool,
    ) -> Option<(wgpu::BindGroup, Uniform)> {
        // the one of its transition has only `GUIDE`, and there are far fewer effects than that
        let id = GUIDE | (effect % 4095 + 1) << SLOT | key;
        let len = ((m.dur * p.fps.f64() + 0.01) as i64).max(1);
        let film = Clip::new(id, Kind::Media(m.id), 0, len);
        let k = if m.still { 0 } else { (frame - c.start + c.done).rem_euclid(len) };
        let (f, right) = match self.on_film(&film, k, p.fps) {
            Some(f) => (Some(f), true),
            None => self.pool.get(id, &spec(p, &film, m, self.films, self.limit()), k, wait),
        };
        *ready &= right;
        let f = f?;
        let (w, h) = (f.w.max(1) as f32, f.h.max(1) as f32);
        let whole = (px.0 / w).max(px.1 / h);
        let mut u = place(&film, 0.0, &[], (w * whole, h * whole), px);
        u.more[1] = f.rgba as u8 as f32;
        u.texel = [w, h, 1.0, 0.0];
        u.texel[2] = u.shrink();
        self.upload(id, f);
        self.seen.insert(id);
        Some((self.pictures[&id].bind.clone(), u))
    }

    /// One layer alone on a clear texture.
    pub(super) fn laid(&mut self, picture: &wgpu::BindGroup, u: &Uniform, size: (u32, u32)) -> wgpu::Texture {
        let (deep, d) = (self.deep(), self.gpu.device.clone());
        let t = self.chain.shelf.take(&d, size.0, size.1, DEEP);
        let usage = wgpu::BufferUsages::UNIFORM;
        let buffer = d.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::bytes_of(u), usage });
        let resource = wgpu::BindingResource::Buffer(wgpu::BufferBinding {
            buffer: &buffer,
            offset: 0,
            size: std::num::NonZeroU64::new(size_of::<Uniform>() as u64),
        });
        let uniforms = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layer.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource }],
        });
        let mut enc = d.create_command_encoder(&Default::default());
        {
            let view = t.create_view(&Default::default());
            let mut pass = begin(&mut enc, &view, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
            pass.set_pipeline(&deep);
            pass.set_bind_group(0, &uniforms, &[0]);
            pass.set_bind_group(1, picture, &[]);
            pass.draw(0..4, 0..1);
        }
        self.gpu.submit(enc);
        t
    }
}

/// Does this effect of a clip on track `n` have what it needs at a frame? Else it is not there at all, which is not the same as a way
/// through a shader that changes nothing.
pub(super) fn works(p: &Project, c: &Clip, n: usize, e: &EffectNow, frame: i64) -> bool {
    match e.guide {
        _ if e.kind.key == MOSH => {
            p.media_of(c).is_some_and(|m| m.video && !m.still && !c.freeze) && e.moshes(frame - c.start + c.done, p.fps).is_some()
        }
        None => true,
        Some(Guide::Track { track, .. }) => bending(p, n, track, frame).is_some(),
        Some(Guide::File(m)) => p.media(m).is_some_and(|m| m.video && !m.is_line()),
    }
}

/// The track with this number, when something on it is seen at a frame and it is not the one of the clip itself.
fn bending(p: &Project, n: usize, track: Id, frame: i64) -> Option<usize> {
    let by = p.tracks.iter().position(|t| track != 0 && t.id == track && t.kind == TrackKind::Video);
    by.filter(|by| *by != n && p.tracks[*by].showing(frame).is_some())
}

/// From canvas pixels to uv again. As large as it happens to be, for places that makes no difference.
pub(super) fn back([[a, b, c], [d, e, f], [g, h, i]]: Mat) -> Mat {
    let m = [[e * i - f * h, c * h - b * i, b * f - c * e], [f * g - d * i, a * i - c * g, c * d - a * f], [d * h - e * g, b * g - a * h, a * e - b * d]];
    let det = a * m[0][0] + b * m[1][0] + c * m[2][0];
    let k = if det.abs() > 1e-12 { 1.0 / det } else { 0.0 };
    m.map(|r| r.map(|v| v * k))
}
