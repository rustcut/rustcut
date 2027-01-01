//! How the blocks of a picture moved since the one before, as the encoder of a video looks for it: each goes where it finds itself
//! again, first in a small picture, then more exactly in larger ones. Datamosh drags old pictures along with that.
use crate::media::Frame;
use std::sync::atomic::{AtomicU64, Ordering};

/// Lines of the pictures that are compared, or columns when they stand upright.
const SIDE: usize = 360;
/// pixels of a block in there
const BLOCK: usize = 8;
/// A block that differs by less than this, of 255, is no new one, however even it is.
const NEW: f32 = 7.0;
/// steps in a pixel
const FINE: f32 = 32.0;

/// One entry for every block, from the top left.
pub struct Moves {
    /// another one for each
    pub id: u64,
    pub wide: usize,
    pub high: usize,
    /// pixels of the pictures that were compared
    size: [f32; 2],
    at: Vec<[i16; 2]>,
    /// what is there was nowhere before, like the one behind a door that opens
    fresh: Vec<bool>,
}

/// how large the pictures have to be for a film of this shape
pub fn moves_size(w: u32, h: u32) -> (u32, u32) {
    let k = SIDE as f64 / w.min(h).max(1) as f64;
    let even = |x: u32| ((x as f64 * k / 2.0).round() as u32 * 2).clamp(SIDE as u32, SIDE as u32 * 4);
    (even(w), even(h))
}

impl Moves {
    /// Where what is seen in a block was in the picture before, seen from there, as a part of the width and of the height.
    pub fn of(&self, x: usize, y: usize) -> [f32; 2] {
        let [dx, dy] = self.at[y.min(self.high - 1) * self.wide + x.min(self.wide - 1)];
        [dx as f32 / FINE / self.size[0], dy as f32 / FINE / self.size[1]]
    }
    /// The same for a place in the picture, both from 0 to 1, and whether that is new there. None outside.
    pub fn at(&self, u: f32, v: f32) -> Option<([f32; 2], bool)> {
        let inside = (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v);
        let (x, y) = ((u * self.size[0]) as usize / BLOCK, (v * self.size[1]) as usize / BLOCK);
        inside.then(|| (self.of(x, y), self.fresh[y.min(self.high - 1) * self.wide + x.min(self.wide - 1)]))
    }
}

/// A grey picture and smaller ones of it, each half as large.
pub struct Greys(Vec<Grey>);

/// with its edges going on for `PAD` pixels on every side, so that nobody has to look where it ends
struct Grey {
    w: usize,
    h: usize,
    row: usize,
    data: Vec<u8>,
}

/// A square that lies beside the picture sees only its edge, however far away it is: the largest square, and one more for slopes.
const PAD: i32 = 2 * BLOCK as i32 + 1;

impl Greys {
    /// `f` is as large as `moves_size` says, or smaller for a card
    pub fn new(f: &Frame) -> Greys {
        let (w, h) = (f.w as usize, f.h as usize);
        let bright = |c: &[u8]| ((c[0] as u32 * 54 + c[1] as u32 * 183 + c[2] as u32 * 19) >> 8) as u8;
        let data = if f.rgba { f.data.chunks_exact(4).take(w * h).map(bright).collect() } else { f.data[..w * h].to_vec() };
        let mut all = vec![Grey::new(w, h, &data)];
        while all.len() < 4 {
            all.push(all[all.len() - 1].half());
        }
        Greys(all)
    }
}

impl Grey {
    fn new(w: usize, h: usize, data: &[u8]) -> Grey {
        let pad = PAD as usize;
        let mut out = Vec::with_capacity((w + 2 * pad) * (h + 2 * pad));
        for y in 0..h + 2 * pad {
            let line = &data[y.saturating_sub(pad).min(h - 1) * w..][..w];
            out.extend(std::iter::repeat_n(line[0], pad));
            out.extend_from_slice(line);
            out.extend(std::iter::repeat_n(line[w - 1], pad));
        }
        Grey { w, h, row: w + 2 * pad, data: out }
    }
    /// `N` pixels to the right of a place, which has to be at most `PAD` outside
    fn from<const N: usize>(&self, x: i32, y: i32) -> &[u8; N] {
        let at = (y + PAD) as usize * self.row + (x + PAD) as usize;
        self.data[at..at + N].try_into().expect("N of them")
    }
    /// where a square of this size sees the same as it does here, without leaving what there is
    fn near(&self, [x, y]: [i32; 2], size: i32) -> [i32; 2] {
        [x.clamp(1 - PAD, self.w as i32 + PAD - 1 - size), y.clamp(1 - PAD, self.h as i32 + PAD - 1 - size)]
    }
    fn half(&self) -> Grey {
        let (w, h) = ((self.w / 2).max(1), (self.h / 2).max(1));
        let mut data = Vec::with_capacity(w * h);
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let ([a, b], [c, d]) = (self.from::<2>(2 * x, 2 * y), self.from::<2>(2 * x, 2 * y + 1));
                data.push(((*a as u32 + *b as u32 + *c as u32 + *d as u32 + 2) / 4) as u8);
            }
        }
        Grey::new(w, h, &data)
    }
}

/// How different a square of `now` with its corner at `at` is from that in `was` at `to`, for each pixel.
fn differ<const N: usize>(now: &Grey, was: &Grey, at: [i32; 2], to: [i32; 2]) -> f32 {
    let (at, to) = (now.near(at, N as i32), was.near(to, N as i32));
    let line = |y: i32| {
        let (a, b) = (now.from::<N>(at[0], at[1] + y), was.from::<N>(to[0], to[1] + y));
        (0..N).map(|i| a[i].abs_diff(b[i]) as u32).sum::<u32>()
    };
    (0..N as i32).map(line).sum::<u32>() as f32 / (N * N) as f32
}

/// one block at one size of the picture, whose surroundings are looked at too
struct Look<'a> {
    now: &'a Grey,
    was: &'a Grey,
    corner: [i32; 2],
    size: i32,
}

impl Look<'_> {
    fn cost(&self, v: [i32; 2]) -> f32 {
        let to = [self.corner[0] + v[0], self.corner[1] + v[1]];
        match self.size {
            16 => differ::<16>(self.now, self.was, self.corner, to),
            _ => differ::<8>(self.now, self.was, self.corner, to),
        }
    }
}

/// How everything in `now` has moved since `was`. Both are of the same size.
pub fn moves_between(was: &Greys, now: &Greys) -> Moves {
    let (w, h) = (now.0[0].w, now.0[0].h);
    let (mut wide, mut high, mut field) = (0, 0, vec![]);
    let mut pan = [0, 0];
    for level in (0..now.0.len()).rev() {
        let (a, b) = (&now.0[level], &was.0[level]);
        // blocks of four pixels up to half the size, and as many of eight in the whole one
        let block = if level == 0 { BLOCK } else { BLOCK / 2 };
        let (nw, nh) = (a.w.div_ceil(block), a.h.div_ceil(block));
        let size = 2 * block as i32;
        let old = (wide, high, std::mem::take(&mut field));
        pan = whole(a, b, pan.map(|v| v * 2), if level + 1 == now.0.len() { far(a) } else { 1 });
        for (y, x) in (0..nh).flat_map(|y| (0..nw).map(move |x| (y, x))) {
            let corner = [x, y].map(|i| (i * block) as i32 - (size - block as i32) / 2);
            let look = Look { now: a, was: b, corner, size };
            field.push(if level + 1 == now.0.len() { first(&look) } else { closer(&look, &old, (x, y), level, pan) });
        }
        calm(&mut field, nw, nh);
        (wide, high) = (nw, nh);
    }
    // parts of a pixel
    let fine = |i: usize| {
        let corner = [i % wide, i / wide].map(|i| (i * BLOCK) as i32 - BLOCK as i32 / 2);
        let part = rest(&now.0[0], &was.0[0], corner, field[i]);
        [0, 1].map(|k| ((field[i][k] as f32 + part[k]) * FINE).round() as i32)
    };
    let mut all = (0..field.len()).map(fine).collect();
    calm(&mut all, wide, high);
    let at: Vec<[i16; 2]> = all.iter().map(|v| v.map(|v| v.clamp(-32000, 32000) as i16)).collect();
    // an encoder gives up on a block when it is easier to write down as it is: when it differs by more than its own ups and downs
    let gone = |i: usize| {
        let corner = [i % wide, i / wide].map(|i| (i * BLOCK) as i32);
        let look = Look { now: &now.0[0], was: &was.0[0], corner, size: BLOCK as i32 };
        look.cost(field[i]) > rough(&now.0[0], corner).max(NEW)
    };
    let fresh = (0..field.len()).map(gone).collect();
    static COUNT: AtomicU64 = AtomicU64::new(1);
    Moves { id: COUNT.fetch_add(1, Ordering::Relaxed), wide, high, size: [w as f32, h as f32], at, fresh }
}

/// What is missing to the whole pixels `v`, by how bright it is there and how steep (Lucas and Kanade). Nothing where all is even.
fn rest(now: &Grey, was: &Grey, at: [i32; 2], v: [i32; 2]) -> [f32; 2] {
    const N: usize = 2 * BLOCK;
    let (at, to) = (now.near(at, N as i32), was.near([at[0] + v[0], at[1] + v[1]], N as i32));
    let ([mut xx, mut yy, mut xy], mut off) = ([0.0f32; 3], [0.0f32; 2]);
    for y in 0..N as i32 {
        let line = now.from::<N>(at[0], at[1] + y);
        let [above, here, below] = [-1, 0, 1].map(|d| was.from::<{ N + 2 }>(to[0] - 1, to[1] + y + d));
        for x in 0..N {
            let sx = (here[x + 2] as f32 - here[x] as f32) / 2.0;
            let sy = (below[x + 1] as f32 - above[x + 1] as f32) / 2.0;
            let d = line[x] as f32 - here[x + 1] as f32;
            (xx, yy, xy) = (xx + sx * sx, yy + sy * sy, xy + sx * sy);
            off = [off[0] + sx * d, off[1] + sy * d];
        }
    }
    let det = xx * yy - xy * xy;
    // along a line nobody can tell how far it went
    if det < 400.0 * (xx + yy) {
        return [0.0; 2];
    }
    [(yy * off[0] - xy * off[1]) / det, (xx * off[1] - xy * off[0]) / det].map(|v| v.clamp(-0.75, 0.75))
}

/// how much the pixels of a block differ from their mean
fn rough(g: &Grey, at: [i32; 2]) -> f32 {
    let at = g.near(at, BLOCK as i32);
    let all = || (0..BLOCK as i32).flat_map(|y| g.from::<BLOCK>(at[0], at[1] + y)).map(|v| *v as f32);
    let n = (BLOCK * BLOCK) as f32;
    let mean = all().sum::<f32>() / n;
    all().map(|v| (v - mean).abs()).sum::<f32>() / n
}

/// so far everything can go from one picture to the next, a fifth of it
fn far(g: &Grey) -> i32 {
    (g.w.min(g.h) as i32 / 5).max(2)
}

/// Where the picture as one went, up to `far` from `near`: of fine grass or gravel a single block alone can not tell.
fn whole(now: &Grey, was: &Grey, near: [i32; 2], far: i32) -> [i32; 2] {
    let (w, h) = (now.w as i32, now.h as i32);
    let line = |g: &Grey, x: i32, y: i32| ((y + PAD) * g.row as i32 + x + PAD) as usize;
    let off = |dx: i32, dy: i32| {
        let (rows, n) = ((-dy).max(0)..h - dy.max(0), (w - dx.abs()).max(0) as usize);
        let many = rows.len() * n;
        let one = |y: i32| {
            let (a, b) = (&now.data[line(now, (-dx).max(0), y)..][..n], &was.data[line(was, dx.max(0), y + dy)..][..n]);
            a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as u64).sum::<u64>()
        };
        rows.map(one).sum::<u64>() as f32 / many.max(1) as f32
    };
    let all = (-far..=far)
        .flat_map(|y| (-far..=far).map(move |x| [near[0] + x, near[1] + y]))
        .filter(|v| v[0].abs() < w / 2 && v[1].abs() < h / 2);
    all.map(|v| (off(v[0], v[1]), v)).min_by(|a, b| a.0.total_cmp(&b.0)).map_or([0, 0], |b| b.1)
}

/// Everywhere. Of two that are as good the shorter way.
fn first(look: &Look) -> [i32; 2] {
    let far = far(look.now);
    let mut best = (look.cost([0, 0]) - 0.5, [0, 0]);
    for (y, x) in (-far..=far).flat_map(|y| (-far..=far).map(move |x| (y, x))) {
        let c = look.cost([x, y]) + 0.03 * (x.abs() + y.abs()) as f32;
        if c < best.0 {
            best = (c, [x, y]);
        }
    }
    best.1
}

/// What was found in the picture half as large, here and beside, and for the whole, each tried one pixel around.
fn closer(look: &Look, (wide, high, old): &(usize, usize, Vec<[i32; 2]>), (x, y): (usize, usize), level: usize, pan: [i32; 2]) -> [i32; 2] {
    // the whole picture has as many blocks as the one of half the size
    let k = if level == 0 { 1 } else { 2 };
    let (px, py) = ((x / k) as i32, (y / k) as i32);
    let of = |dx: i32, dy: i32| {
        let (x, y) = ((px + dx).clamp(0, *wide as i32 - 1), (py + dy).clamp(0, *high as i32 - 1));
        old[y as usize * wide + x as usize].map(|v| v * 2)
    };
    let parent = of(0, 0);
    let mut best = (look.cost(parent) - 0.4, parent);
    let mut tried = vec![parent];
    let mut attempt = |v: [i32; 2], best: &mut (f32, [i32; 2])| {
        if !tried.contains(&v) {
            tried.push(v);
            let far = (v[0] - parent[0]).abs() + (v[1] - parent[1]).abs();
            let c = look.cost(v) + 0.05 * far.min(8) as f32;
            if c < best.0 {
                *best = (c, v);
            }
        }
    };
    for v in [[0, 0], pan, of(-1, 0), of(1, 0), of(0, -1), of(0, 1)] {
        attempt(v, &mut best);
    }
    for _ in 0..2 {
        let from = best.1;
        for (dy, dx) in (-1..=1).flat_map(|y| (-1..=1).map(move |x| (y, x))) {
            attempt([from[0] + dx, from[1] + dy], &mut best);
        }
        if best.1 == from {
            break;
        }
    }
    best.1
}

/// Each takes what most of its neighbours agree on, so nothing jumps about alone.
fn calm(field: &mut Vec<[i32; 2]>, wide: usize, high: usize) {
    let of = |i: usize| {
        let (x, y) = ((i % wide) as i32, (i / wide) as i32);
        let near: [[i32; 2]; 9] = std::array::from_fn(|n| {
            let (x, y) = ((x + n as i32 % 3 - 1).clamp(0, wide as i32 - 1), (y + n as i32 / 3 - 1).clamp(0, high as i32 - 1));
            field[y as usize * wide + x as usize]
        });
        let away = |v: [i32; 2]| near.iter().map(|o| (o[0] - v[0]).abs() + (o[1] - v[1]).abs()).sum::<i32>();
        // its own counts when it is as good
        let own = field[i];
        let best = near.into_iter().min_by_key(|v| away(*v)).unwrap_or(own);
        if away(own) <= away(best) { own } else { best }
    };
    let new = (0..field.len()).map(of).collect();
    *field = new;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// hills of several sizes with a square of others on top, both moved by these pixels
    fn scene(w: u32, h: u32, by: [f32; 2], square: [f32; 2]) -> Greys {
        let random =
            |x: i32, y: i32| (x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263)).wrapping_mul(1_274_126_177) as u32 >> 16 & 255;
        let hills = |x: f32, y: f32| {
            let (i, j) = (x.floor() as i32, y.floor() as i32);
            let (u, v) = (x - x.floor(), y - y.floor());
            let (u, v) = (u * u * (3.0 - 2.0 * u), v * v * (3.0 - 2.0 * v));
            let of = |i, j| random(i, j) as f32;
            (of(i, j) * (1.0 - u) + of(i + 1, j) * u) * (1.0 - v) + (of(i, j + 1) * (1.0 - u) + of(i + 1, j + 1) * u) * v
        };
        let at = |x: f32, y: f32| {
            hills(x / 70.0, y / 70.0) * 0.5 + hills(x / 23.0 + 90.0, y / 23.0) * 0.3 + hills(x / 7.0, y / 7.0 + 40.0) * 0.2
        };
        let pixel = |i: u32| {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            let (sx, sy) = (x - 200.0 - square[0], y - 100.0 - square[1]);
            if (0.0..120.0).contains(&sx) && (0.0..120.0).contains(&sy) {
                return (255.0 - at(sx * 1.3 + 900.0, sy * 1.2)) as u8;
            }
            at(x - by[0], y - by[1]) as u8
        };
        Greys::new(&Frame {
            w,
            h,
            rgba: false,
            data: (0..w * h).map(pixel).chain(std::iter::repeat_n(128, (w * h / 2) as usize)).collect(),
        })
    }

    #[test]
    fn blocks_are_found_again() {
        let (w, h) = moves_size(1920, 1080);
        assert_eq!((w, h), (640, 360));
        let rest = scene(w, h, [0.0; 2], [0.0; 2]);
        let still = moves_between(&rest, &rest);
        assert!(still.at.iter().all(|v| *v == [0, 0]), "nothing moved");
        for (by, square) in [([5.0, -3.0], [-20.0, 12.0]), ([40.0, 0.0], [0.0, 0.0]), ([2.5, 0.25], [0.0, -33.0])] {
            let m = moves_between(&rest, &scene(w, h, by, square));
            let px = |x: usize, y: usize| {
                let [u, v] = m.of(x / BLOCK, y / BLOCK);
                [-u * w as f32, -v * h as f32]
            };
            let near = |a: [f32; 2], b: [f32; 2]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.25);
            let middle = [260.0 + square[0], 160.0 + square[1]].map(|v| v as usize);
            assert!(near(px(middle[0], middle[1]), square), "the square went {square:?}: {:?}", px(middle[0], middle[1]));
            let all: Vec<_> = (80..560).step_by(8).flat_map(|x| (48..320).step_by(8).map(move |y| (x, y))).collect();
            let free: Vec<_> = all.into_iter().filter(|(x, y)| !(140..360).contains(x) || !(40..270).contains(y)).collect();
            let good = free.iter().filter(|(x, y)| near(px(*x, *y), by)).count();
            assert!(good * 100 >= free.len() * 94, "{good} of {} went {by:?}", free.len());
        }
        assert!(moves_size(1080, 1920) == (360, 640) && moves_size(0, 0).0 > 0);
    }
}
