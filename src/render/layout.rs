//! Where each clip lands on the canvas, as the numbers the shader gets, and which decoder frame it shows.
use crate::media::Spec;
use crate::model::*;
use crate::render::space::{self, Aff, Eye};
use crate::render::{Carry, Leads, carry, carry_in_space, eye};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Uniform {
    pub ax: [f32; 4],
    pub origin: [f32; 4],
    pub crop: [f32; 4],
    pub window: [f32; 4],
    pub more: [f32; 4],
    pub texel: [f32; 4],
    pub depth: [f32; 4],
    pub mask: [f32; 4],
    pub iris: [f32; 4],
    pub fx: [f32; 4],
    pub blur: [f32; 4],
    pub fill: [f32; 4],
}

/// so many blinds open in a picture, the same as in shader.wgsl
const BLINDS: f32 = 12.0;

impl Uniform {
    /// a finished picture that covers the canvas
    pub(super) fn sheet((w, h): (f32, f32)) -> Uniform {
        let all = [0.0, 0.0, w, h];
        Uniform { ax: [w, 0.0, 0.0, h], origin: all, window: all, more: [1.0, 2.0, 0.0, 0.0], texel: [w, h, 1.0, 0.0], ..Uniform::PLAIN }
    }

    const PLAIN: Uniform = Uniform {
        ax: [0.0; 4],
        origin: [0.0; 4],
        crop: [0.0, 0.0, 1.0, 1.0],
        window: [0.0; 4],
        more: [1.0, 0.0, 0.0, 0.0],
        texel: [1.0; 4],
        depth: [0.0, 0.0, 1.0, 0.0],
        mask: [-9.0, -9.0, 9.0, 9.0],
        iris: [0.5, 0.5, 1e9, 1.0],
        fx: [0.0; 4],
        blur: [0.0; 4],
        fill: [0.0; 4],
    };

    /// scale on the canvas, then move by pixels
    pub fn shift(&mut self, k: f32, by: [f32; 2]) {
        let [du, dv, d, _] = self.depth;
        let [ux, uy, vx, vy] = self.ax;
        self.ax = [ux * k + by[0] * du, uy * k + by[1] * du, vx * k + by[0] * dv, vy * k + by[1] * dv];
        self.origin[0] = self.origin[0] * k + by[0] * d;
        self.origin[1] = self.origin[1] * k + by[1] * d;
    }

    /// canvas pixel of a point of the picture
    pub fn at(&self, u: f32, v: f32) -> [f32; 2] {
        let d = self.depth[0] * u + self.depth[1] * v + self.depth[2];
        [0, 1].map(|i| (self.origin[i] + u * self.ax[i] + v * self.ax[i + 2]) / d)
    }

    /// the point of the picture at a canvas pixel, None when it is seen from the side
    pub fn find(&self, x: f32, y: f32) -> Option<[f32; 2]> {
        // x * d = o + u * a + v * b for both axes, with d = du * u + dv * v + d0
        let row = |i: usize, at: f32| {
            let [a, b] = [self.ax[i] - at * self.depth[0], self.ax[i + 2] - at * self.depth[1]];
            [a, b, at * self.depth[2] - self.origin[i]]
        };
        let ([a, b, e], [c, d, f]) = (row(0, x), row(1, y));
        let det = a * d - b * c;
        (det.abs() > 1e-6).then(|| [(e * d - b * f) / det, (a * f - e * c) / det])
    }

    /// how visible the mask and the round opening leave a point, the same as in the shader
    pub fn open(&self, u: f32, v: f32) -> f32 {
        let px = [self.ax[0].hypot(self.ax[1]), self.ax[2].hypot(self.ax[3])];
        let [l, t, r, b] = self.mask;
        let straight = ((u - l).min(r - u) * px[0]).min((v - t).min(b - v) * px[1]);
        let pattern = match self.fill[0] as u8 {
            _ if self.fill[3] > 0.0 => 1.0,
            1 => ((u * BLINDS).rem_euclid(1.0) < self.fill[1]) as u8 as f32,
            2 => ((v * BLINDS).rem_euclid(1.0) < self.fill[1]) as u8 as f32,
            3 => self.fill[1],
            _ => 1.0,
        };
        let ring = self.iris[2] - ((u - self.iris[0]) * px[0]).hypot((v - self.iris[1]) * px[1]);
        pattern * Ease::InOut.at(straight.min(ring) / self.iris[3] + 0.5)
    }

    /// corners of the visible part in canvas pixels
    pub fn corners(&self) -> [[f32; 2]; 4] {
        let [l, t, r, b] = self.crop;
        [self.at(l, t), self.at(r, t), self.at(r, b), self.at(l, b)]
    }
}

/// a flat transform with perspective, rows first
pub(super) type Mat = [[f32; 3]; 3];

const ONE: Mat = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// `b` first, then `a`
pub(super) fn mul(a: Mat, b: Mat) -> Mat {
    [0, 1, 2].map(|r| [0, 1, 2].map(|c| (0..3).map(|i| a[r][i] * b[i][c]).sum()))
}

pub(super) fn moved(x: f32, y: f32) -> Mat {
    [[1.0, 0.0, x], [0.0, 1.0, y], [0.0, 0.0, 1.0]]
}

pub(super) fn turned(degrees: f32) -> Mat {
    let (sin, cos) = degrees.to_radians().sin_cos();
    [[cos, -sin, 0.0], [sin, cos, 0.0], [0.0, 0.0, 1.0]]
}

/// scale, tilt and turn of a pose around the point `at`. `size` is the longer side, it sets how strong the perspective is.
fn bend(p: &Pose, at: [f32; 2], size: f32) -> Mat {
    let mut m = [[p.scale[0], 0.0, 0.0], [0.0, p.scale[1], 0.0], [0.0, 0.0, 1.0]];
    let far = 1.6 * size;
    for (axis, angle) in p.tilt.iter().enumerate().filter(|a| *a.1 != 0.0) {
        let (sin, cos) = angle.to_radians().sin_cos();
        let mut t = ONE;
        // seen exactly from the side there is nothing left to draw
        t[axis][axis] = if cos.abs() < 0.001 { 0.001 } else { cos };
        t[2][axis] = sin / far;
        m = mul(t, m);
    }
    mul(moved(at[0], at[1]), mul(turned(p.turn), mul(m, moved(-at[0], -at[1]))))
}

/// Where a clip is at a frame of the project, in canvas pixels. Of a row of copies it is the one to work with, see `nearest`.
pub fn placed(p: &Project, c: &Clip, frame: i64, natural: (f32, f32), leads: &Leads) -> Uniform {
    nearest(&row(p, c, frame, natural, leads)).u
}

/// every place where a clip is seen at a frame of the project
pub fn row(p: &Project, c: &Clip, frame: i64, natural: (f32, f32), leads: &Leads) -> Vec<Placed> {
    let t = (frame - c.start) as f64;
    let tail = p.find(c.id).map_or(0, |(t, i)| p.tracks[t].tail(i));
    let now = &*leads.live(p, c, t);
    let canvas = (p.w as f32, p.h as f32);
    if c.space.is_some() {
        let to = (eye(p, frame as f64, canvas, leads), carry_in_space(p, c, natural, frame as f64, leads));
        return row_in(now, t, &now.poses(t, tail, p.fps), natural, canvas, Way { deep: Some(&to), ..Default::default() });
    }
    let by = carry(p, c, natural, frame as f64, leads).map(|m| (m, 1.0));
    row_in(now, t, &now.poses(t, tail, p.fps), natural, canvas, Way { by, around: posted(p, now, t), ..Default::default() })
}

/// In a 360° timeline what is flat stands somewhere around, or it would be bent. Backgrounds are all around by themselves.
pub(super) fn posted(p: &Project, c: &Clip, t: f64) -> bool {
    p.globe && c.space.is_none() && c.material().is_none() && c.globe_at(t).is_none_or(|g| g.get("view") != WHOLE)
}

/// what is between the numbers of a clip and where it is seen
#[derive(Default)]
pub struct Way<'a> {
    /// for one in space the camera, and what following does to it
    pub(super) deep: Option<&'a (Eye, Option<Aff>)>,
    /// for one that is flat what following does to it, and how much larger than the project the canvas is
    pub(super) by: Option<(Carry, f32)>,
    /// the left edge of the picture and its right one are the same place, see `posted`
    pub(super) around: bool,
    /// how long a pixel of the project is on the canvas, 0 stands for 1
    pub(super) px: f32,
}

impl Way<'_> {
    /// for a sketch, where nothing has to move by whole pixels
    pub fn sketch() -> Self {
        Way { px: 0.01, ..Default::default() }
    }
}

/// A place where a clip is drawn. A ticker makes a row of them, everything else has one.
#[derive(Clone, Copy)]
pub struct Placed {
    pub u: Uniform,
    /// from uv to the world, see `place_in`
    pub(super) world: Option<Aff>,
    /// Which one of the row it is, across and down. It keeps this on its whole way.
    pub(super) nth: [i64; 2],
    /// how far tickers have moved it, in canvas pixels
    pub aside: [f32; 2],
    /// The picture is close. Only the one that others follow can be somewhere else.
    pub(super) here: bool,
}

impl Placed {
    /// whether some of it can be on the canvas, without what effects draw around it
    pub fn seen(&self) -> bool {
        (0..2).all(|i| {
            let ends = self.u.corners().map(|c| c[i]);
            ends.iter().any(|x| *x > 0.0) && ends.iter().any(|x| *x < self.u.origin[i + 2])
        })
    }
}

/// Of those that are seen the one that is closest to where the clip is without a ticker. It moves along when the clip is dragged.
pub fn nearest(row: &[Placed]) -> &Placed {
    let far = |s: &Placed| if s.here && s.seen() { s.aside[0].hypot(s.aside[1]) } else { f32::INFINITY };
    row.iter().min_by(|a, b| far(a).total_cmp(&far(b))).expect("a clip is somewhere")
}

/// Pixels from one copy of a ticker to the next, for something that is `wide` along the way. With a gap of 1 as far as from outside
/// to outside. Not less than a part of the picture, or a dot would have thousands of copies. `ring` when a whole number has to fit.
fn lap(wide: f32, size: f32, gap: f32, ring: bool) -> f32 {
    let round = ((size + wide) * 1.02 * gap + wide * (1.0 - gap)).max(size / 40.0);
    if ring { size / (size / round).floor().max(1.0) } else { round }
}

/// The same for the ticker `m` of a clip.
pub fn lap_of(p: &Project, c: &Clip, m: &Motion, t: f64, natural: (f32, f32)) -> f32 {
    let canvas = (p.w as f32, p.h as f32);
    let axis = (m.side.vec()[1] != 0.0) as usize;
    let u = place(c, t, &[], natural, canvas);
    let front = c.space.and_then(|_| place_in(c, t, &[], natural, canvas, Some(&(Eye::plain(canvas), None))).1);
    let (low, high) = ends(&front.map_or(u.corners(), |w| in_the_world(&w, u.crop)), axis);
    lap(high - low, [canvas.0, canvas.1][axis], m.gap, axis == 0 && m.gap < 1.0 && posted(p, c, t))
}

/// How far the credits `m` of a clip have to go until they are gone, and how far they go in a frame, in pixels of the project.
pub fn roll_of(p: &Project, c: &Clip, m: &Motion, t: f64, natural: (f32, f32)) -> (f32, f32) {
    let canvas = (p.w as f32, p.h as f32);
    let axis = (m.side.vec()[1] != 0.0) as usize;
    let (low, high) = ends(&place(c, t, &[], natural, canvas).corners(), axis);
    let far = [canvas.0, canvas.1][axis] + high - low;
    (far, rolled(far, m.len as f32))
}

/// How far credits go with every frame when they have `far` to go in `len` frames: whole pixels, or one in every so many frames.
fn rolled(far: f32, len: f32) -> f32 {
    let need = (far / len.max(1.0)).max(1e-6);
    if need > 1.0 { (need - 1e-3).ceil() } else { 1.0 / (1.0 / need + 1e-3).floor() }
}

/// the corners of what is seen of a clip in space from the front, wherever the camera is
fn in_the_world(world: &Aff, [l, t, r, b]: [f32; 4]) -> [[f32; 2]; 4] {
    [[l, t], [r, t], [r, b], [l, b]].map(|[u, v]| world.at([u as f64, v as f64, 0.0])).map(|[x, y, _]| [x as f32, y as f32])
}

fn ends(corners: &[[f32; 2]; 4], axis: usize) -> (f32, f32) {
    let all = corners.map(|c| c[axis]);
    (all.iter().copied().fold(f32::MAX, f32::min), all.iter().copied().fold(f32::MIN, f32::max))
}

/// how far it is until something is outside at the beginning, and at the end
fn ways((low, high): (f32, f32), size: f32) -> [f32; 2] {
    [-high.max(0.0) * 1.02, (size - low).max(0.0) * 1.02]
}

/// a row of copies along one axis, in canvas pixels
#[derive(Clone, Copy, Default)]
struct Row {
    /// from one to the next, 0 without a ticker
    round: f32,
    /// how far the one that others follow has gone, and which one it is
    by: f32,
    nth: i64,
    /// the first and the last one, counted from that one
    from: i64,
    to: i64,
    /// its copies are apart by less than the picture
    close: bool,
}

/// size of a picture at 100% scale: as big as fits on the canvas
pub fn fit(w: f32, h: f32, canvas: (f32, f32)) -> (f32, f32) {
    let s = (canvas.0 / w).min(canvas.1 / h);
    (w * s, h * s)
}

/// Where a clip ends up on the canvas: its own numbers first, the ready-made animations on top. One that stands in space is laid
/// flat on the canvas, `place_in` knows the way it is seen.
pub fn place(c: &Clip, t: f64, poses: &[Pose], natural: (f32, f32), canvas: (f32, f32)) -> Uniform {
    place_in(c, t, poses, natural, canvas, None).0
}

/// The same for a clip in space as a camera sees it, and where it stands: from uv to the world, with a pixel of depth as the
/// third. `to` has the camera and what following does to the clip.
pub(super) fn place_in(
    c: &Clip,
    t: f64,
    poses: &[Pose],
    natural: (f32, f32),
    canvas: (f32, f32),
    to: Option<&(Eye, Option<Aff>)>,
) -> (Uniform, Option<Aff>) {
    let first = row_in(c, t, poses, natural, canvas, Way { deep: to, ..Default::default() })[0];
    (first.u, first.world)
}

/// `place_in` for every copy that a ticker makes. The first one is the one others follow: it goes out completely before it comes in
/// again on the other side, so it can be outside.
pub fn row_in(c: &Clip, t: f64, poses: &[Pose], natural: (f32, f32), canvas: (f32, f32), way: Way) -> Vec<Placed> {
    let Way { deep: to, by: carried, around, px: pixel } = way;
    let pixel = if pixel > 0.0 { pixel } else { 1.0 };
    let at_frame = t;
    let g = |p| c.get(p, t);
    let scale = g(Param::Scale).max(0.0001);
    let [wide, high] = c.ratio(t);
    let (w, h) = (natural.0 * scale * wide, natural.1 * scale * high);
    let (px, py) = (g(Param::AnchorX) * 0.5, g(Param::AnchorY) * 0.5);
    let (u0, v0) = (0.5 + px, 0.5 + py);
    let (l, t) = (g(Param::CropL), g(Param::CropT));
    let crop = [l, t, (1.0 - g(Param::CropR)).max(l), (1.0 - g(Param::CropB)).max(t)];

    let own = mul(
        moved(canvas.0 * (0.5 + g(Param::X)) + px * natural.0, canvas.1 * (0.5 + g(Param::Y)) + py * natural.1),
        turned(g(Param::Rotation)),
    );
    let local = [[w, 0.0, -u0 * w], [0.0, h, -v0 * h], [0.0, 0.0, 1.0]];
    let mut u = Uniform {
        origin: [0.0, 0.0, canvas.0, canvas.1],
        crop,
        window: [0.0, 0.0, canvas.0, canvas.1],
        more: [g(Param::Opacity), 0.0, c.flip_h as u8 as f32, c.flip_v as u8 as f32],
        ..Uniform::PLAIN
    };
    u.put(mul(own, local));
    let deep = to.map(|to| {
        let flat = Aff([[w as f64, 0.0, 0.0, (-u0 * w) as f64], [0.0, h as f64, 0.0, (-v0 * h) as f64], [0.0, 0.0, scale as f64, 0.0]]);
        let own = space::own(c, at_frame, natural, canvas);
        let before = move |by: [f64; 2]| {
            let own = Aff::moved([by[0], by[1], 0.0]).of(own);
            to.1.map_or(own, |m| m.of(own))
        };
        (to.0, before, flat)
    });
    // how much larger it looks than its own numbers say
    let mut seen = 1.0;
    let world = deep.as_ref().map(|(_, before, flat)| before([0.0; 2]).of(*flat));
    if let (Some((eye, ..)), Some(world)) = (&deep, &world)
        && let Some((m, k)) = eye.place(world)
    {
        u.put(m);
        seen = k as f32;
    }

    let (cw, ch) = (crop[2] - crop[0], crop[3] - crop[1]);
    let rest = u.corners();
    let mut all = ONE;
    let mut round = Aff::ONE;
    let mut by = [0.0; 2];
    let mut rows = [Row::default(); 2];
    // tickers along the same way make one row
    let gap = |axis: usize| {
        let same = poses.iter().filter(|p| (p.side.vec()[1] != 0.0) as usize == axis);
        same.filter_map(|p| p.row).map(|r| r.0).fold(1.0, f32::min)
    };
    for p in poses.iter().filter(|p| **p != Pose::REST) {
        let at = p.pivot.map_or([0.0; 2], |[x, y]| [(crop[0] + x * cw - u0) * w, (crop[1] + y * ch - v0) * h]);
        if deep.is_some() {
            round = space::posed(p, at.map(f64::from)).of(round);
        } else {
            all = mul(bend(p, at, w.max(h)), all);
        }
        let axis = (p.side.vec()[1] != 0.0) as usize;
        let (low, high) = ends(&rest, axis);
        let size = [canvas.0, canvas.1][axis];
        let row = &mut rows[axis];
        let way = |ends| {
            let [back, forth] = ways(ends, size);
            if p.side.vec()[axis] < 0.0 { (back, forth) } else { (forth, back) }
        };
        // a row goes out with all that is in it
        let all_of_it =
            if row.close { (low + row.by + row.from as f32 * row.round, high + row.by + row.to as f32 * row.round) } else { (low, high) };
        by[axis] += p.travel * way(all_of_it).0;
        if let Some([t, len]) = p.roll {
            // Rolling text shakes unless every picture moves it by the same number of whole pixels. So it is a little faster than it
            // had to be, and gone a little before the end.
            let step = rolled((size + high - low) / pixel, len);
            let gone = if step < 1.0 { (step * t + 1e-3).floor() } else { step * t } * pixel;
            by[axis] += if p.side.vec()[axis] < 0.0 { size - low - gone } else { gone - high };
        }
        if let Some((_, rounds)) = p.row {
            let (out, other) = way((low, high));
            let gap = gap(axis);
            row.close = gap < 1.0;
            let ring = around && row.close && axis == 0;
            row.round = match &deep {
                _ if !row.close => (out - other).abs(),
                Some((.., flat)) => {
                    let (low, high) = ends(&in_the_world(&space::own(c, at_frame, natural, canvas).of(*flat), crop), axis);
                    lap((high - low) * seen, size, gap, ring)
                }
                None => lap(high - low, size, gap, ring),
            };
            // so many rounds take it from outside to outside, or once around
            let long = if ring { size } else { (out - other).abs() };
            let many = (long / row.round - 1e-3).ceil().max(1.0) as i64;
            let mut n = rounds.rem_euclid(many);
            let gone = p.through + n as f32;
            // easing can go below zero first, that is no way out on the other side
            if gone > 0.0 && gone * row.round >= out.abs() {
                n -= many;
            }
            let on = (p.through + n as f32) * row.round.copysign(out - other);
            by[axis] += on;
            row.by += on;
            row.nth += (n - rounds) * if out < other { -1 } else { 1 };
            // Effects draw around it, and other animations make it larger. In space one can see more than the canvas.
            let room = (size + high - low) * if deep.is_some() { 1.0 } else { 0.25 };
            let canvas = [[0.0, 0.0], [canvas.0, 0.0], [canvas.0, canvas.1], [0.0, canvas.1]];
            let (left, right) = match &carried {
                Some((m, k)) => ends(&canvas.map(|c| m.back(c.map(|x| x / k)).map(|x| x * k)), axis),
                None => (0.0, size),
            };
            row.from = ((left.max(-size) - room - high - row.by) / row.round).ceil() as i64;
            row.to = ((right.min(2.0 * size) + room - low - row.by) / row.round).floor() as i64;
            if ring {
                (row.from, row.to) = (0, many - 1);
            }
        }
        by = [by[0] + p.shift[0] * canvas.0, by[1] + p.shift[1] * canvas.1];

        u.more[0] *= p.alpha.clamp(0.0, 1.0);
        let m = [p.mask[0] * cw + crop[0], p.mask[1] * ch + crop[1], p.mask[2] * cw + crop[0], p.mask[3] * ch + crop[1]];
        u.mask = [u.mask[0].max(m[0]), u.mask[1].max(m[1]), u.mask[2].min(m[2]), u.mask[3].min(m[3])];
        let reach = (cw * w).hypot(ch * h) / 2.0 * seen;
        u.iris = [crop[0] + cw / 2.0, crop[1] + ch / 2.0, u.iris[2].min(p.iris * reach), u.iris[3].max(p.soft * reach)];
        if p.iris >= 9.0 && p.soft > 0.0 {
            // a straight edge is soft along its own side, not along the diagonal
            u.iris[3] = p.soft * seen * if p.mask[0] > -9.0 || p.mask[2] < 9.0 { cw * w } else { ch * h };
        }
        u.fx = [u.fx[0].max(p.block * canvas.1), u.fx[1] + p.slice * canvas.1, u.fx[2] + p.seed, 0.0];
        if p.pattern[0] > 0.0 {
            // without the last one nothing is filled, see shader.wgsl
            u.fill = [p.pattern[0], p.pattern[1], p.seed, 0.0];
        }
        let more = [p.blur[0], p.blur[1], p.split[0], p.split[1]];
        u.blur = std::array::from_fn(|i| u.blur[i] + more[i] * canvas.1);
    }
    if all != ONE {
        u.put(mul(own, mul(all, local)));
    }
    let spot = |n: [i64; 2]| {
        let on = [0, 1].map(|i| n[i] as f32 * rows[i].round);
        let (mut u, mut world, by) = (u, world, [by[0] + on[0], by[1] + on[1]]);
        if let Some((eye, before, flat)) = &deep {
            let now = before(by.map(|x| (x / seen) as f64)).of(round).of(*flat);
            match eye.place(&now) {
                Some((m, _)) => u.put(m),
                // the camera has passed it
                None => u.more[0] = 0.0,
            }
            u.more[0] *= eye.in_front(&now);
            world = Some(now);
        } else if by != [0.0; 2] {
            u.shift(1.0, by);
        }
        if let Some((m, k)) = &carried {
            m.put(&mut u, *k);
        }
        let here = (0..2).all(|i| (rows[i].from..=rows[i].to).contains(&n[i]));
        Placed { u, world, nth: [0, 1].map(|i| rows[i].nth + n[i]), aside: [0, 1].map(|i| rows[i].by + on[i]), here }
    };
    let [across, down] = rows.map(|r| r.from..=r.to);
    let others = across.flat_map(|x| down.clone().map(move |y| [x, y])).filter(|n| *n != [0; 2]);
    let close = rows.iter().any(|r| r.close);
    let first = spot([0; 2]);
    // with a whole picture between them two are only seen at once when something has made them larger
    let both = |s: &Placed| close || first.seen() && s.seen();
    std::iter::once(first).chain(others.map(spot).filter(both)).collect()
}

impl Uniform {
    /// Samples per axis so that nothing of the picture is skipped when it is drawn smaller.
    /// A rounding error must not turn 1 into 2, that would soften the picture.
    pub fn shrink(&self) -> f32 {
        let mut across = (self.ax[0].hypot(self.ax[1]), self.ax[2].hypot(self.ax[3]));
        if self.texel[3] > 0.0 {
            // in space the far end of it is what counts
            let [l, t, r, b] = self.crop;
            let far = |u: f32, v: f32| self.depth[0] * u + self.depth[1] * v + self.depth[2];
            let most = far(l, t).max(far(r, t)).max(far(l, b)).max(far(r, b)).max(1.0);
            across = (across.0 / most, across.1 / most);
        }
        ((self.texel[0] / across.0).max(self.texel[1] / across.1) - 0.001).ceil().clamp(1.0, 8.0)
    }

    /// The same place for another picture, which covers the part l t r b of the one that is there now.
    fn part(&self, [l, t, r, b]: [f32; 4]) -> Uniform {
        let (w, h) = (r - l, b - t);
        let mut u = *self;
        let me = [[u.ax[0], u.ax[2], u.origin[0]], [u.ax[1], u.ax[3], u.origin[1]], [u.depth[0], u.depth[1], u.depth[2]]];
        u.put(mul(me, [[w, 0.0, l], [0.0, h, t], [0.0, 0.0, 1.0]]));
        u.crop = [0.0, 0.0, 1.0, 1.0];
        let [ml, mt, mr, mb] = u.mask;
        // an open mask stays open, however much room there is around
        let far = |x: f32, from: f32, size: f32| if x.abs() >= 9.0 { x.signum() * 1e6 } else { (x - from) / size };
        u.mask = [far(ml, l, w), far(mt, t, h), far(mr, l, w), far(mb, t, h)];
        (u.iris[0], u.iris[1]) = ((u.iris[0] - l) / w, (u.iris[1] - t) / h);
        u
    }

    /// from uv to canvas pixels
    pub(super) fn mat(&self) -> Mat {
        let (a, o, d) = (self.ax, self.origin, self.depth);
        [[a[0], a[2], o[0]], [a[1], a[3], o[1]], [d[0], d[1], d[2]]]
    }
    /// something more happens to it on the canvas
    pub(super) fn carry(&mut self, m: Mat) {
        self.put(mul(m, self.mat()));
    }

    /// `m` goes from uv to canvas pixels
    pub(super) fn put(&mut self, m: Mat) {
        self.ax = [m[0][0], m[1][0], m[0][1], m[1][1]];
        (self.origin[0], self.origin[1]) = (m[0][2], m[1][2]);
        (self.depth[0], self.depth[1], self.depth[2]) = (m[2][0], m[2][1], m[2][2]);
    }

    /// The layer showing only letter `n`, moved by its poses, each around the box of what moves together, and up is where the top of
    /// that is. `frame` is the text picture's size, `font` its letters'.
    pub fn letter(&self, n: usize, part: [f32; 4], poses: &[(Pose, Unit)], frame: (f32, f32), font: f32) -> Uniform {
        let (me, mut u) = (*self, *self);
        // in a flipped text the letter is on the other side
        let turn = |a: f32, b: f32, on: f32| if on > 0.5 { (1.0 - b, 1.0 - a) } else { (a, b) };
        let seen = |[l, t, r, b]: [f32; 4]| {
            let ((l, r), (t, b)) = (turn(l, r, me.more[2]), turn(t, b, me.more[3]));
            [l, t, r, b]
        };
        let part = seen(part);
        let mut all = ONE;
        for (p, unit) in poses.iter().filter(|p| p.0 != Pose::REST) {
            let ([l, t, r, b], [x, y]) = (seen(unit.area), p.pivot.unwrap_or([0.5; 2]));
            let lies = if (me.more[2] > 0.5) == (me.more[3] > 0.5) { unit.lies } else { -unit.lies };
            let pose = |at: [f32; 2]| mul(moved(p.shift[0] * font, p.shift[1] * font), bend(p, at, font));
            let one = if lies == 0.0 {
                pose([(l + (r - l) * x) * frame.0, (t + (b - t) * y) * frame.1])
            } else {
                let ((sin, cos), w, h) = (lies.sin_cos(), (r - l) * frame.0, (b - t) * frame.1);
                let off = [(x - 0.5) * (w * cos.abs() + h * sin.abs()), (y - 0.5) * (w * sin.abs() + h * cos.abs())];
                let mid = [(l + r) / 2.0 * frame.0, (t + b) / 2.0 * frame.1];
                let at = [mid[0] + off[0] * cos - off[1] * sin, mid[1] + off[0] * sin + off[1] * cos];
                let about = |angle: f32| mul(moved(at[0], at[1]), mul(turned(angle.to_degrees()), moved(-at[0], -at[1])));
                mul(about(lies), mul(pose(at), about(-lies)))
            };
            all = mul(one, all);
            u.more[0] *= p.alpha.clamp(0.0, 1.0);
            let wide = me.ax[0].hypot(me.ax[1]) / frame.0;
            (u.blur[0], u.blur[1]) = (u.blur[0] + p.blur[0] * font * wide, u.blur[1] + p.blur[1] * font * wide);
        }
        let px = [[frame.0, 0.0, 0.0], [0.0, frame.1, 0.0], [0.0, 0.0, 1.0]];
        let uv = [[1.0 / frame.0, 0.0, 0.0], [0.0, 1.0 / frame.1, 0.0], [0.0, 0.0, 1.0]];
        if all != ONE {
            u.put(mul(me.mat(), mul(uv, mul(all, px))));
        }
        // two more pixels, the edge of the box must not show
        let pad = [2.0 / frame.0, 2.0 / frame.1];
        u.crop = [
            u.crop[0].max(part[0] - pad[0]),
            u.crop[1].max(part[1] - pad[1]),
            u.crop[2].min(part[2] + pad[0]),
            u.crop[3].min(part[3] + pad[1]),
        ];
        u.depth[3] = n as f32 + 1.0;
        u
    }
}

/// A clip with effects is drawn flat into a texture of its own first, this is where in there.
/// It lies upright, cropped, and at the size it has on the canvas. Everything else happens to the finished texture.
#[derive(Clone)]
pub struct Sheet {
    pub size: (u32, u32),
    /// the picture, or its letters
    pub parts: Vec<Uniform>,
    /// how much of the picture the texture covers, l t r b, and how to look at it
    part: [f32; 4],
    kind: f32,
    pub rect: [f32; 4],
    pub all: [f32; 4],
    /// pixels in one canvas height
    pub unit: f32,
    /// its pixels for one of the canvas, less than 1 when there was no room for more
    pub kept: f32,
}

impl Sheet {
    /// a part of the picture of the clip as one of this
    pub(super) fn inside(&self, of: [f32; 4]) -> [f32; 4] {
        let [l, t, r, b] = self.part;
        let (px, py) = (2.0 / self.size.0 as f32, 2.0 / self.size.1 as f32);
        let at = |v: f32, a: f32, b: f32| (v - a) / (b - a);
        [at(of[0], l, r) - px, at(of[1], t, b) - py, at(of[2], l, r) + px, at(of[3], t, b) + py].map(|v| v.clamp(0.0, 1.0))
    }
    pub(super) fn part(&self) -> [f32; 4] {
        self.part
    }
    /// What is left to draw on the canvas: the whole texture, where the clip would be without effects.
    pub fn place(&self, u: &Uniform) -> Uniform {
        let mut placed = u.part(self.part);
        placed.more = [u.more[0], self.kind, 0.0, 0.0];
        placed.texel = [self.size.0 as f32, self.size.1 as f32, 1.0, u.texel[3]];
        placed.texel[2] = placed.shrink();
        placed
    }
}

/// The part of a picture that is on the canvas in any of these places. None when it can not be told, or shakes about.
pub(super) fn on_canvas(all: &[Uniform]) -> Option<[f32; 4]> {
    let mut seen = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for u in all {
        let still = u.depth[..2] == [0.0; 2] && u.fx[..3] == [0.0; 3] && u.blur == [0.0; 4];
        let (w, h) = (u.origin[2], u.origin[3]);
        for [x, y] in [[0.0, 0.0], [w, 0.0], [0.0, h], [w, h]] {
            let [x, y] = u.find(x, y).filter(|_| still)?;
            seen = [seen[0].min(x), seen[1].min(y), seen[2].max(x), seen[3].max(y)];
        }
    }
    Some(seen)
}

/// a sheet of a part of the picture begins at a multiple of this many pixels
const STEP: f32 = 32.0;
/// Pixels beyond what effects say they look at, and 1.3 times as far: the pixels of a smaller pass are large
const EDGE: f32 = 16.0;

/// what of a clip gets into its sheet
pub struct Fits {
    /// the space effects need around it, in canvas heights
    pub room: f32,
    pub solid: bool,
    /// `on_canvas`, and how far from there effects look, in canvas heights. None: they may need all of the picture.
    pub seen: Option<([f32; 4], f32)>,
    /// how many pixels a side may have
    pub limit: u32,
}

/// `u` is where the clip would be without effects. `split` turns the flat picture into letters. None when nothing of the clip
/// is left.
pub fn sheet(
    u: &Uniform,
    scale: f32,
    natural: (f32, f32),
    Fits { room, solid, seen, limit }: Fits,
    split: impl FnOnce(Uniform) -> Vec<Uniform>,
) -> Option<Sheet> {
    let canvas = [u.origin[2], u.origin[3]];
    let [l, t, r, b] = u.crop;
    let part = [r - l, b - t];
    let mut px = [natural.0 * scale, natural.1 * scale];
    let mut unit = canvas[1] * scale;
    let whole = [0, 1].map(|i| px[i] * part[i] + 2.0 * room * unit);
    // as many pixels as the picture itself has are enough, but a photo has more than a graphics card can hold a few times
    let most = canvas[0] * canvas[1] * (u.texel[0] * part[0] * u.texel[1] * part[1] / canvas[0] / canvas[1]).clamp(2.5, 4.0);
    let limit = limit as f32;
    let mut k = (most / (whole[0] * whole[1])).sqrt().min((limit - 8.0) / whole[0].max(whole[1])).min(1.0);
    // too large as a whole, so what is off the canvas stays away
    let seen = seen.filter(|_| k < 1.0);
    // how large it is then when everything is drawn `k` times as large
    let window = |k: f32| {
        let (at, far) = seen?;
        Some([0, 1].map(|i| {
            let need = (at[i + 2] - at[i]) * px[i] * k + 2.0 * (far * 1.3 * unit * k + EDGE) + STEP;
            // few sizes, or every picture of a zoom would need textures of its own
            (canvas[i] * 2f32.powf(((need / canvas[i]).log2() * 2.0).ceil() / 2.0)).round().min((whole[i] * k).ceil())
        }))
    };
    let fits = |w: [f32; 2]| w[0] * w[1] <= most * 1.01 && w[0].max(w[1]) <= limit - 8.0;
    // on a very small canvas what lies around it is more than all of the picture
    let cut = (0..64).map(|n| 2f32.powf(n as f32 / -4.0)).find(|k| window(*k).is_none_or(fits)).filter(|new| *new > k);
    let window = cut.and_then(&window);
    k = window.and(cut).unwrap_or(k);
    px = px.map(|x| x * k);
    unit *= k;
    if !(0..2).all(|i| px[i] * part[i] >= 0.5) {
        return None;
    }
    // whole pixels, so the edges stay sharp
    px = [0, 1].map(|i| (px[i] * part[i]).round().max(1.0) / part[i]);
    let pad = if room > 0.0 { (room * unit).ceil() + 2.0 } else { 0.0 };
    let mut low = [l * px[0] - pad, t * px[1] - pad];
    let mut high = [r * px[0] + pad, b * px[1] + pad];
    let mut crop = u.crop;
    if let Some((window, (at, far))) = window.zip(seen) {
        for i in 0..2 {
            let from = at[i] * px[i] - far * 1.3 * unit - EDGE;
            // on a grid of the picture, or passes of half the size would shimmer when it moves
            let on = low[i] + ((from - low[i]) / STEP).floor() * STEP;
            let size = window[i].min(high[i] - low[i]);
            let on = on.min(high[i] - size).max(low[i]);
            (low[i], high[i]) = (on, on + size);
            crop[i] = crop[i].max(low[i] / px[i]);
            crop[i + 2] = crop[i + 2].min(high[i] / px[i]);
        }
        if crop[0] >= crop[2] || crop[1] >= crop[3] {
            return None;
        }
    }
    let flat = Uniform { crop, more: [1.0, u.more[1], u.more[2], u.more[3]], texel: u.texel, ..Uniform::PLAIN };
    let mut parts = split(Uniform { ax: [px[0], 0.0, 0.0, px[1]], ..flat });
    if parts.len() != 1 {
        (low, high) = (low.map(|v| v + pad), high.map(|v| v - pad));
        // letters fly about. In steps, or every picture would need a texture of a new size
        for (i, v) in parts.iter().flat_map(|p| p.corners()).flat_map(|c| [(0, c[0]), (1, c[1])]).filter(|c| c.1.is_finite()) {
            low[i] = low[i].min(((v - low[i]) / 64.0).floor() * 64.0 + low[i]).max(-unit);
            high[i] = high[i].max(((v - high[i]) / 64.0).ceil() * 64.0 + high[i]).min(px[i] + unit);
        }
        (low, high) = (low.map(|v| v - pad), high.map(|v| v + pad));
    }
    let size = [0, 1].map(|i| (high[i] - low[i]).round().clamp(1.0, limit));
    let at = low.map(|v| -v);
    for p in &mut parts {
        p.shift(1.0, at);
        (p.origin[2], p.origin[3]) = (size[0], size[1]);
        p.window = [0.0, 0.0, size[0], size[1]];
        p.texel[2] = p.shrink();
    }
    let uv = |x: f32, i: usize| (x * px[i] + at[i]) / size[i];
    Some(Sheet {
        size: (size[0] as u32, size[1] as u32),
        parts,
        part: [0, 1, 2, 3].map(|i| (if i < 2 { 0.0 } else { size[i % 2] } - at[i % 2]) / px[i % 2]),
        kind: if solid { 3.0 } else { 2.0 },
        rect: [uv(l, 0), uv(t, 1), uv(r, 0), uv(b, 1)],
        all: [uv(0.0, 0), uv(0.0, 1), uv(1.0, 0), uv(1.0, 1)],
        unit,
        kept: k,
    })
}

const SIZES: [Param; 3] = [Param::Scale, Param::Width, Param::Height];

/// Scale to draw a clip with effects at. A growing one takes few steps, each size needs textures of its own.
/// `now` is the clip as it is at that moment.
pub(super) fn sharpness(c: &Clip, now: &Clip, t: f64) -> f32 {
    // ponytail: one that is stretched has more pixels than it needs in the other direction
    let [wide, high] = now.scales(t);
    let now = wide.max(high).max(0.0001);
    let moves = |p: Param| c.drive(p.into()).is_some() || c.anim_at(p).is_some_and(|a| !a.keys.is_empty());
    let still = !SIZES.into_iter().any(moves);
    if still { now } else { 2f32.powf((now.log2() * 4.0).ceil() / 4.0) }
}

/// biggest scale the clip reaches, rounded up to a power of two so dragging does not restart decoders
pub(super) fn detail(p: &Project, c: &Clip) -> f32 {
    let most = |c: &Clip| {
        let of =
            |p: Param| c.anim_at(p).map_or(1.0, |a| a.keys.iter().map(|k| k.v).fold(if a.keys.is_empty() { a.v } else { 0.0 }, f32::max));
        of(Param::Scale) * of(Param::Width).max(of(Param::Height))
    };
    // nobody knows how far something else moves it, twice as large is still sharp
    let more = if SIZES.into_iter().any(|p| c.drive(p.into()).is_some()) { 2.0 } else { 1.0 };
    let (mut top, mut follow) = (most(c) * more, c.follow);
    for _ in 0..DEEPEST {
        let Some(f) = follow.filter(|f| f.size) else { break };
        let thing = |l: &Clip| {
            let trail = |id| p.trace(id).filter(|_| !f.fill).map(|t| t.1.trail.largest(p.picture_size(l)));
            f.trace.map_or(1.0, |id| trail(id).unwrap_or(f.rest[2]))
        };
        top *= p.family(f.to).map(|l| most(l) * thing(l)).fold(0.0, f32::max) / f.rest[2].max(0.01);
        follow = p.family(f.to).find_map(|l| l.follow);
    }
    let top = top * space::closest(p, c);
    2f32.powf(top.clamp(0.05, 16.0).log2().ceil())
}

/// What a clip shows at a moment: which decoder, and which of its pictures.
pub struct Picked {
    pub spec: Spec,
    pub k: i64,
    /// pictures the decoder goes on by for one on the timeline, in the next moment
    pub rate: f64,
    /// How far the moment is from picture `k` on the way to the one behind it in the source, and the number of that.
    pub mix: Option<(f32, i64)>,
}

/// Clips with a steady speed get a decoder that puts out exactly their frames. When the speed changes, or pictures
/// between the frames are wanted, it puts out every frame of the source and the right one is picked here.
pub fn pick(p: &Project, c: &Clip, m: &Media, canvas: (u32, u32), k: i64, limit: u32) -> Picked {
    let s = spec(p, c, m, canvas, limit);
    // a Lottie is drawn for any moment, and goes round by itself
    let real = c.between == Between::Repeat && !m.loops || m.is_lottie();
    if m.still || c.freeze || !c.bent() && real {
        return Picked { spec: s, k, rate: 1.0, mix: None };
    }
    let near = Fps::nearest(m.fps);
    let fps = if (m.fps / near.f64() - 1.0).abs() < 0.002 && !m.is_lottie() {
        near
    } else {
        // such a rate is often the average of one that changes
        let own = m.fps.clamp(1.0, 1000.0);
        let times = match c.between {
            _ if m.is_lottie() => (60.0 / own).ceil(),
            Between::Repeat => (120.0 / own).ceil(),
            _ => 1.0,
        };
        Fps { num: (own * times * 1000.0).round() as u32, den: 1000 }
    };
    let (now, next) = (c.source_at(k as f64, p.fps), c.source_at(k as f64 + 1.0, p.fps));
    let (back, step, real) = (next < now, (next - now).abs(), now);
    let now = if m.loops && m.dur > 0.0 { now.rem_euclid(m.dur) } else { now };
    // a frame counts one millisecond early, as in `Spec`
    let n = ((now + 0.001) * fps.f64()).floor().max(0.0);
    let number = |n: i64| if back { FAR - 1 - n } else { n };
    let rate = step * fps.f64();
    let x = (now * fps.f64() - n) as f32;
    // faster than every second frame nobody sees what is in between, and a held picture should be a real one
    let smooth = c.between != Between::Repeat && rate > 0.0 && rate < 2.0;
    // as good as there
    let (n, x) = if smooth && x >= 0.98 { (n + 1.0, 0.0) } else { (n, x) };
    let mix = smooth && x > 0.02;
    // about as long as it takes to start a decoder
    let soon = p.fps.f64() * 0.3;
    let ahead = (c.source_at(k as f64 + soon, p.fps) - real).abs() * fps.f64() / soon;
    Picked {
        spec: Spec { src_in: 0.0, speed: 1.0, fps, reverse: back.then_some(FAR), ..s },
        k: number(n as i64),
        rate: ahead,
        mix: mix.then_some((x, number(n as i64 + 1))),
    }
}

/// more frames than any file has, backwards they are counted down from here
const FAR: i64 = 1 << 40;

/// pixels a side, larger ones of our own drawing would take too long
const LARGEST: f32 = 4096.0;

/// `limit` is how many pixels a side may have on the graphics card.
pub fn spec(p: &Project, c: &Clip, m: &Media, canvas: (u32, u32), limit: u32) -> Spec {
    let (fw, fh) = fit(m.w as f32, m.h as f32, (canvas.0 as f32, canvas.1 as f32));
    let mut s = (fw * detail(p, c) / m.w as f32).min(if m.is_lottie() { (LARGEST / m.w.max(m.h) as f32).max(1.0) } else { 1.0 });
    if c.is_globe() {
        // a part of it fills the canvas. In halves, or every bit of zoom would need another decoder
        let want = crate::render::renderer::wide_enough(c, (canvas.0 as f32, canvas.1 as f32)) * detail(p, c);
        s = 2f32.powf((want / m.w as f32).log2().ceil()).clamp(0.0625, 1.0);
    }
    let s = s.min(limit as f32 / m.w.max(m.h) as f32);
    let even = |x: f32| ((x / 2.0).round() as u32 * 2).max(2);
    let _ = fh;
    Spec {
        path: m.path.clone(),
        src_in: if m.still { 0.0 } else { c.src_in },
        speed: if m.still { 1.0 } else { c.speed },
        fps: p.fps,
        reverse: (c.reverse && !m.still && !c.freeze).then_some(c.len),
        hold: m.still || c.freeze,
        still: m.still,
        w: even(m.w as f32 * s),
        h: even(m.h as f32 * s),
        alpha: m.alpha,
        hdr: m.hdr,
        matrix: m.matrix.clone(),
        vcodec: m.vcodec.clone(),
        treat: m.treat,
        dur: m.dur,
    }
}
