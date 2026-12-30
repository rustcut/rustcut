//! One frame of a Lottie to pixels, on the processor. Every step costs something of `left`, and when that is used up the rest is not drawn:
//! a small file can ask for more shapes than there are atoms.
use super::read::*;
use super::value::*;
use std::rc::Rc;
use zeno::{Command, Fill, Mask as Cover, PathBuilder};

/// left, top, right, bottom in pixels
type Area = [usize; 4];
const NONE: Area = [usize::MAX, usize::MAX, 0, 0];

/// colours are multiplied with their alpha, everything outside of `used` is clear
struct Sheet {
    data: Vec<u8>,
    used: Area,
}

/// pictures of their own that may be open at once, compounds in compounds, and pieces of one line
const SHEETS: usize = 12;
const DEEP: usize = 24;
const PIECES: usize = 20_000;

/// a pixel of an edge may be off by that part of it
const OFF: f32 = 0.05;

struct Node<'a> {
    mat: Mat,
    opacity: f32,
    what: Part<'a>,
}
enum Part<'a> {
    /// with the outlines it paints, by their number, and the way from those to here
    Paint(&'a Paint, Vec<(usize, Mat)>),
    /// the first one is on top
    Many(Rc<Vec<Node<'a>>>),
}

struct Painter<'a> {
    film: &'a Lottie,
    w: usize,
    h: usize,
    left: i64,
    /// how many sheets are in use, and those that wait for the next one
    open: usize,
    shelf: Vec<Sheet>,
}

/// `frame` counts from the first one. Gives rgba, not multiplied with alpha.
pub fn draw(film: &Lottie, frame: f32, w: usize, h: usize) -> Vec<u8> {
    let left = (w * h) as i64 * 300 + 20_000_000;
    let mut p = Painter { film, w, h, left, open: 0, shelf: vec![] };
    let mut sheet = p.sheet();
    p.layers(&film.layers, film.from + frame, Mat::scaled([w as f32 / film.w, h as f32 / film.h]), &mut sheet, 0);
    straight(&mut sheet, w, h);
    sheet.data
}

/// The card mixes colours of neighbours before it looks at their alpha, so clear pixels at an edge get the colour beside them.
fn straight(s: &mut Sheet, w: usize, h: usize) {
    let [l, t, r, b] = s.used;
    for y in t..b {
        for p in s.data[(y * w + l) * 4..(y * w + r) * 4].chunks_exact_mut(4) {
            let a = p[3] as u32;
            if a > 0 && a < 255 {
                p[..3].iter_mut().for_each(|v| *v = ((*v as u32 * 255 + a / 2) / a).min(255) as u8);
            }
        }
    }
    if l >= r {
        return;
    }
    for y in t.saturating_sub(1)..(b + 1).min(h) {
        for x in l.saturating_sub(1)..(r + 1).min(w) {
            let i = (y * w + x) * 4;
            if s.data[i + 3] == 0 {
                let all = [(0, 1), (2, 1), (1, 0), (1, 2), (0, 0), (2, 0), (0, 2), (2, 2)].map(|(a, b)| (x + a, y + b));
                let near = all.into_iter().filter(|(x, y)| (1..=w).contains(x) && (1..=h).contains(y));
                if let Some(j) = near.map(|(x, y)| ((y - 1) * w + x - 1) * 4).find(|j| s.data[j + 3] > 0) {
                    s.data.copy_within(j..j + 3, i);
                }
            }
        }
    }
}

impl Move {
    fn mat(&self, t: f32) -> Mat {
        let [x, y] = self.anchor.two(t, [0.0; 2]);
        let around =
            Mat::turned(self.turn.one(t, 0.0)).after(self.bend(t)).after(Mat::scaled(self.scale.two(t, [100.0; 2]).map(|v| v / 100.0)));
        Mat::moved(self.place.two(t, [0.0; 2])).after(around).after(Mat::moved([-x, -y]))
    }
    fn bend(&self, t: f32) -> Mat {
        let (by, way) = (self.slant.one(t, 0.0), self.slant_way.one(t, 0.0));
        if by == 0.0 { Mat::ONE } else { Mat::turned(-way).after(Mat::slanted(-by)).after(Mat::turned(way)) }
    }
    /// the same done `n` times, for the copies of a repeater
    fn times(&self, t: f32, n: f32) -> Mat {
        let ([x, y], to) = (self.anchor.two(t, [0.0; 2]), self.place.two(t, [0.0; 2]));
        let size =
            self.scale.two(t, [100.0; 2]).map(|v| (v / 100.0).abs().powf(n) * if v < 0.0 && n.rem_euclid(2.0) >= 1.0 { -1.0 } else { 1.0 });
        let around = Mat::turned(self.turn.one(t, 0.0) * n).after(Mat::scaled(size));
        Mat::moved([x + to[0] * n, y + to[1] * n]).after(around).after(Mat::moved([-x, -y]))
    }
    fn seen(&self, t: f32) -> f32 {
        (self.opacity.one(t, 100.0) / 100.0).clamp(0.0, 1.0)
    }
}

fn pose(layers: &[Layer], i: usize, t: f32) -> Mat {
    let own = |l: &Layer| {
        let m = l.pose.mat(t);
        let ([a, b], [c, d]) = (l.pose.place.two(t - 0.01, [0.0; 2]), l.pose.place.two(t + 0.01, [0.0; 2]));
        if !l.follows || (a, b) == (c, d) {
            return m;
        }
        let [x, y] = l.pose.place.two(t, [0.0; 2]);
        Mat::moved([x, y]).after(Mat::turned((d - b).atan2(c - a).to_degrees())).after(Mat::moved([-x, -y])).after(m)
    };
    let mut m = own(&layers[i]);
    let mut next = layers[i].parent;
    // a layer can be its own grandfather
    for _ in 0..100 {
        let Some(l) = next.map(|i| &layers[i]) else { break };
        m = own(l).after(m);
        next = l.parent;
    }
    m
}

impl<'a> Painter<'a> {
    fn sheet(&mut self) -> Sheet {
        self.open += 1;
        self.shelf.pop().unwrap_or_else(|| Sheet { data: vec![0; self.w * self.h * 4], used: NONE })
    }
    fn done(&mut self, mut s: Sheet) {
        self.open -= 1;
        let [l, t, r, b] = s.used;
        (t..b).for_each(|y| s.data[(y * self.w + l) * 4..(y * self.w + r) * 4].fill(0));
        s.used = NONE;
        self.shelf.push(s);
    }

    fn layers(&mut self, layers: &'a [Layer], t: f32, m: Mat, to: &mut Sheet, deep: usize) {
        for i in (0..layers.len()).rev().filter(|i| !layers[*i].hidden) {
            self.layer(layers, i, t, m, to, deep);
        }
    }

    fn layer(&mut self, layers: &'a [Layer], i: usize, t: f32, m: Mat, to: &mut Sheet, deep: usize) {
        self.left -= 200;
        let l = &layers[i];
        if self.left <= 0 || deep > DEEP || t < l.from || t >= l.to {
            return;
        }
        let (m, base) = (m.after(pose(layers, i, t)), m);
        let seen = l.pose.seen(t);
        if seen <= 0.0 || self.open >= SHEETS || seen >= 1.0 && l.masks.is_empty() && l.matte.is_none() && l.blend == 0 {
            return if seen > 0.0 {
                self.content(l, t, m, to, deep)
            };
        }
        let mut own = self.sheet();
        self.content(l, t, m, &mut own, deep);
        if !l.masks.is_empty() {
            let through = self.masks(&l.masks, t, m);
            self.cut(&mut own, |at, _| through[at] as f32 / 255.0);
        }
        if let Some((by, how)) = l.matte {
            let mut other = self.sheet();
            self.layer(layers, by, t, base, &mut other, deep + 1);
            self.cut(&mut own, |at, _| {
                let [r, g, b, a] = std::array::from_fn(|i| other.data[at * 4 + i] as f32 / 255.0);
                let light = r * 0.3 + g * 0.59 + b * 0.11;
                [a, 1.0 - a, light, 1.0 - light][how as usize - 1]
            });
            self.done(other);
        }
        self.blend(&own, to, seen, l.blend);
        self.done(own);
    }

    fn content(&mut self, l: &'a Layer, t: f32, m: Mat, to: &mut Sheet, deep: usize) {
        let film = self.film;
        let around = |[w, h]: P| vec![[[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]].map(|p| m.at(p)).to_vec()];
        match &l.what {
            What::Nothing => {}
            What::Solid(size, colour) => {
                if let Some(c) = self.cover(around(*size), false) {
                    self.lay(to, &c, 1.0, |_, _| *colour);
                }
            }
            What::Picture(n) => {
                let Asset::Picture(p) = &film.assets[*n] else { return };
                let (Some(c), Some(back)) = (self.cover(around(p.size), false), m.back()) else { return };
                // the one that has about as many pixels as are needed
                let k = back.size() * p.sizes[0].0 as f32 / p.size[0];
                let (w, h, data) = &p.sizes[(k.max(1.0).log2().round() as usize).min(p.sizes.len() - 1)];
                let dot = |x: f32, y: f32| {
                    let (x, y) = (x.clamp(0.0, *w as f32 - 1.0) as usize, y.clamp(0.0, *h as f32 - 1.0) as usize);
                    std::array::from_fn::<f32, 4, _>(|i| data[(y * w + x) * 4 + i] as f32 / 255.0)
                };
                self.lay(to, &c, 1.0, |x, y| {
                    let [x, y] = back.at([x, y]);
                    let (x, y) = (x / p.size[0] * *w as f32 - 0.5, y / p.size[1] * *h as f32 - 0.5);
                    let (l, t) = (x.floor(), y.floor());
                    let (a, b, c, d) = (dot(l, t), dot(l + 1.0, t), dot(l, t + 1.0), dot(l + 1.0, t + 1.0));
                    let (x, y) = (x - l, y - t);
                    std::array::from_fn(|i| (a[i] * (1.0 - x) + b[i] * x) * (1.0 - y) + (c[i] * (1.0 - x) + d[i] * x) * y)
                });
            }
            What::Layers { asset, size, time } => {
                let Asset::Layers(layers) = &film.assets[*asset] else { return };
                let t = time.as_ref().map_or((t - l.start) / l.stretch, |v| v.one(t, 0.0) * film.fps);
                let [w, h] = [self.w as f32, self.h as f32];
                let line = around(*size);
                // most fill the picture, then nothing of them is outside
                let [a, b, c, d, ..] = m.0;
                let all = b == 0.0 && c == 0.0 && a > 0.0 && d > 0.0 && {
                    let ([l, t], [r, b]) = (line[0][0], line[0][2]);
                    l <= 0.01 && t <= 0.01 && r >= w - 0.01 && b >= h - 0.01
                };
                if all || self.open >= SHEETS {
                    return self.layers(layers, t, m, to, deep + 1);
                }
                let Some((area, edge)) = self.cover(line, false) else { return };
                let mut own = self.sheet();
                self.layers(layers, t, m, &mut own, deep + 1);
                let wide = area[2] - area[0];
                self.cut(&mut own, |_, [x, y]| {
                    let inside = (area[0]..area[2]).contains(&x) && (area[1]..area[3]).contains(&y);
                    if inside { edge[(y - area[1]) * wide + x - area[0]] as f32 / 255.0 } else { 0.0 }
                });
                self.blend(&own, to, 1.0, 0);
                self.done(own);
            }
            What::Shapes(items) => {
                let mut lines = vec![];
                let (_, nodes) = self.scope(items, t, &mut lines);
                nodes.iter().rev().for_each(|n| self.node(n, &lines, t, m, 1.0, to));
            }
        }
    }

    /// Goes through a group: what is painted in it, and the outlines that paints behind it get too. `all` has every outline, as
    /// trimming one changes it for everybody.
    fn scope(&mut self, items: &'a [Item], t: f32, all: &mut Vec<Vec<Line>>) -> (Vec<(usize, Mat)>, Vec<Node<'a>>) {
        let first = all.len();
        let (mut seen, mut nodes) = (vec![], vec![]);
        for item in items {
            self.left -= 20 + seen.len() as i64;
            if self.left <= 0 {
                break;
            }
            let (line, back) = match item {
                Item::Group(items, pose) => {
                    let (m, opacity) = (pose.mat(t), pose.seen(t));
                    let (lines, many) = self.scope(items, t, all);
                    seen.extend(lines.into_iter().map(|(i, way)| (i, m.after(way))));
                    nodes.push(Node { mat: m, opacity, what: Part::Many(many.into()) });
                    continue;
                }
                Item::Paint(p) => {
                    nodes.push(Node { mat: Mat::ONE, opacity: 1.0, what: Part::Paint(p, seen.clone()) });
                    continue;
                }
                Item::Trim { from, to, by, together } => {
                    let (from, to) = (from.one(t, 0.0) / 100.0, to.one(t, 100.0) / 100.0);
                    trim(&mut all[first..], from.clamp(0.0, 1.0), to.clamp(0.0, 1.0), by.one(t, 0.0) / 360.0, *together);
                    continue;
                }
                Item::Round(r) => {
                    let r = r.one(t, 0.0);
                    all[first..].iter_mut().flatten().filter(|_| r > 0.0).for_each(|l| *l = l.rounded(r));
                    continue;
                }
                Item::Repeat { copies, begin, above, pose, opacity } => {
                    let n = copies.one(t, 0.0).ceil().clamp(0.0, 1000.0) as usize;
                    let (begin, [a, b]) = (begin.one(t, 0.0), [0, 1].map(|i| opacity[i].one(t, 100.0) / 100.0));
                    self.left -= (n * (seen.len() + 10)) as i64;
                    if self.left <= 0 {
                        break;
                    }
                    let (lines, many) = (std::mem::take(&mut seen), Rc::new(std::mem::take(&mut nodes)));
                    for i in 0..n {
                        let m = pose.times(t, i as f32 + begin);
                        let opacity = (a + (b - a) * i as f32 / (n.max(2) - 1) as f32).clamp(0.0, 1.0);
                        seen.extend(lines.iter().map(|(i, way)| (*i, m.after(*way))));
                        nodes.push(Node { mat: m, opacity, what: Part::Many(many.clone()) });
                    }
                    if *above {
                        nodes.reverse();
                    }
                    continue;
                }
                Item::Path(line, back) => (Line::of(&line.at(t), *back), false),
                Item::Rect([place, size, round], back) => {
                    (Line::rect(place.two(t, [0.0; 2]), size.two(t, [0.0; 2]), round.one(t, 0.0)), *back)
                }
                Item::Ellipse([place, size], back) => (Line::ellipse(place.two(t, [0.0; 2]), size.two(t, [0.0; 2])), *back),
                Item::Star(s, back) => (star(s, t), *back),
            };
            let mut line = line;
            if back {
                line.turn_around();
            }
            self.left -= line.points.len() as i64 * 10;
            seen.push((all.len(), Mat::ONE));
            all.push(vec![line]);
        }
        (seen, nodes)
    }

    fn node(&mut self, n: &Node, lines: &[Vec<Line>], t: f32, m: Mat, seen: f32, to: &mut Sheet) {
        self.left -= 20;
        let (m, seen) = (m.after(n.mat), seen * n.opacity);
        if self.left <= 0 || seen <= 0.0 {
            return;
        }
        match &n.what {
            Part::Paint(p, ways) => self.paint(p, ways, lines, t, m, seen, to),
            // what lies on top of each other in a group is seen through together
            Part::Many(all) if seen < 1.0 && all.len() > 1 && self.open < SHEETS => {
                let mut own = self.sheet();
                all.iter().rev().for_each(|n| self.node(n, lines, t, m, 1.0, &mut own));
                self.blend(&own, to, seen, 0);
                self.done(own);
            }
            Part::Many(all) => all.iter().rev().for_each(|n| self.node(n, lines, t, m, seen, to)),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint(&mut self, p: &Paint, ways: &[(usize, Mat)], lines: &[Vec<Line>], t: f32, m: Mat, seen: f32, to: &mut Sheet) {
        let seen = seen * (p.opacity.one(t, 100.0) / 100.0).clamp(0.0, 1.0);
        let mut around = vec![];
        for (i, way) in ways {
            let off = OFF / m.after(*way).size().max(1e-6);
            for line in &lines[*i] {
                let flat: Vec<P> = line.flat(off).into_iter().map(|p| way.at(p)).collect();
                self.left -= flat.len() as i64 * 10;
                if self.left <= 0 || seen <= 0.0 {
                    return;
                }
                let How::Pen { width, cap, corner, dash, begin } = &p.how else {
                    around.push(flat);
                    continue;
                };
                let (r, off) = (width.one(t, 0.0) / 2.0, OFF / m.size().max(1e-6));
                if r <= 0.0 {
                    continue;
                }
                let mut lengths: Vec<f32> = dash.iter().map(|d| d.one(t, 0.0).max(0.0)).collect();
                if lengths.len() % 2 == 1 {
                    lengths.extend_from_within(..);
                }
                match dashes(&flat, &lengths, begin.as_ref().map_or(0.0, |b| b.one(t, 0.0)), PIECES) {
                    Some(all) => {
                        self.left -= all.len() as i64 * 100;
                        all.iter().for_each(|l| pen(l, false, r, *cap, *corner, off, &mut around));
                    }
                    None => pen(&flat, line.closed, r, *cap, *corner, off, &mut around),
                }
            }
        }
        if matches!(p.how, How::Pen { .. }) {
            self.left -= around.iter().map(|l| l.len() as i64 * 10).sum::<i64>();
        }
        around.iter_mut().flatten().for_each(|p| *p = m.at(*p));
        let Some(cover) = self.cover(around, matches!(p.how, How::Fill { even_odd: true })) else { return };
        match &p.colour {
            Colour::One(c) => {
                let c = pure(&c.at(t));
                self.lay(to, &cover, seen, |_, _| c)
            }
            Colour::Many { stops, count, from, to: end, focus } => {
                let table = table(&stops.at(t), *count);
                let (Some(back), from, end) = (m.back(), from.two(t, [0.0; 2]), end.two(t, [0.0; 2])) else { return };
                let (x, y) = (end[0] - from[0], end[1] - from[1]);
                let long = (x * x + y * y).max(1e-12);
                let at = |k: f32| table[(k.clamp(0.0, 1.0) * (table.len() - 1) as f32 + 0.5) as usize];
                let Some(focus) = focus.as_ref().map(|f| [f[0].one(t, 0.0) / 100.0, f[1].one(t, 0.0)]) else {
                    return self.lay(to, &cover, seen, |a, b| {
                        let [a, b] = back.at([a, b]);
                        at(((a - from[0]) * x + (b - from[1]) * y) / long)
                    });
                };
                // the brightest spot can lie beside the middle
                let [fx, fy] = Mat::turned(focus[1]).at([x, y]).map(|v| v * focus[0].clamp(-0.99, 0.99));
                self.lay(to, &cover, seen, |a, b| {
                    let [a, b] = back.at([a, b]);
                    let (a, b) = (a - from[0] - fx, b - from[1] - fy);
                    let (far, side) = (a * a + b * b, fx * a + fy * b);
                    let root = (side * side + far * (long - fx * fx - fy * fy)).max(0.0).sqrt();
                    at(far / (root - side).max(1e-9))
                });
            }
        }
    }

    /// how much of each pixel is inside
    fn cover(&mut self, mut lines: Vec<Vec<P>>, even_odd: bool) -> Option<(Area, Vec<u8>)> {
        let ends = [self.w as f32, self.h as f32];
        lines.retain(|l| l.iter().flatten().all(|v| v.is_finite()));
        for (axis, end) in ends.into_iter().enumerate() {
            for (edge, sign) in [(0.0, 1.0), (end, -1.0)] {
                lines.iter_mut().for_each(|l| clip(l, axis, edge, sign));
            }
        }
        let all = || lines.iter().filter(|l| l.len() > 2).flatten();
        let end = |axis: usize, from: f32, f: fn(f32, f32) -> f32| all().map(|p| p[axis]).fold(from, f);
        let [l, t] = [0, 1].map(|i| end(i, f32::MAX, f32::min).floor().max(0.0) as usize);
        let [r, b] = [0, 1].map(|i| end(i, f32::MIN, f32::max).ceil().max(0.0) as usize);
        if l >= r || t >= b {
            return None;
        }
        let mut path: Vec<Command> = vec![];
        for line in lines.iter().filter(|l| l.len() > 2) {
            let at = |p: &P| [p[0] - l as f32, p[1] - t as f32];
            path.move_to(at(&line[0]));
            line[1..].iter().for_each(|p| _ = path.line_to(at(p)));
            path.close();
        }
        let mut out = vec![0; (r - l) * (b - t)];
        self.left -= out.len() as i64;
        let fill = if even_odd { Fill::EvenOdd } else { Fill::NonZero };
        Cover::new(&path).style(fill).size((r - l) as u32, (b - t) as u32).render_into(&mut out, None);
        Some(([l, t, r, b], out))
    }

    /// `colour` gives that of a place, multiplied with its alpha.
    fn lay(&mut self, to: &mut Sheet, (area, cover): &(Area, Vec<u8>), seen: f32, colour: impl Fn(f32, f32) -> [f32; 4]) {
        let [l, t, r, b] = *area;
        self.left -= cover.len() as i64 * 2;
        to.grow(*area);
        for (y, line) in (t..b).zip(cover.chunks_exact(r - l)) {
            let row = &mut to.data[(y * self.w + l) * 4..(y * self.w + r) * 4];
            for (x, (&c, p)) in line.iter().zip(row.chunks_exact_mut(4)).enumerate().filter(|p| *p.1.0 > 0) {
                let k = c as f32 / 255.0 * seen;
                let top = colour((l + x) as f32 + 0.5, y as f32 + 0.5).map(|v| v * k);
                p.iter_mut().zip(top).for_each(|(p, v)| *p = (v * 255.0 + *p as f32 * (1.0 - top[3]) + 0.5) as u8);
            }
        }
    }

    fn masks(&mut self, masks: &[Mask], t: f32, m: Mat) -> Vec<u8> {
        self.left -= (self.w * self.h) as i64;
        let mut out = vec![if masks[0].mode == b's' { 255 } else { 0 }; self.w * self.h];
        for mask in masks {
            let line = Line::of(&mask.line.at(t), false).flat(OFF / m.size().max(1e-6)).into_iter().map(|p| m.at(p)).collect();
            let (area, cover) = self.cover(vec![line], false).unwrap_or((NONE, vec![]));
            let much = (mask.opacity.one(t, 100.0) / 100.0).clamp(0.0, 1.0);
            self.left -= (self.w * self.h) as i64;
            let mut inside = cover.iter();
            for (i, o) in out.iter_mut().enumerate() {
                let (x, y) = (i % self.w, i / self.w);
                let here = (area[0]..area[2]).contains(&x) && (area[1]..area[3]).contains(&y);
                let c = if here { *inside.next().unwrap_or(&0) as f32 / 255.0 } else { 0.0 };
                let (c, was) = ((if mask.inverted { 1.0 - c } else { c }) * much, *o as f32 / 255.0);
                let now = match mask.mode {
                    b's' => was * (1.0 - c),
                    b'i' => was * c,
                    b'l' => was.max(c),
                    b'd' => was.min(c),
                    b'f' => (was - c).abs(),
                    _ => was + c - was * c,
                };
                *o = (now * 255.0 + 0.5) as u8;
            }
        }
        out
    }

    /// `keep` says how much of a pixel stays, by its number and its place.
    fn cut(&mut self, s: &mut Sheet, keep: impl Fn(usize, [usize; 2]) -> f32) {
        let [l, t, r, b] = s.used;
        for y in t..b {
            self.left -= (r - l) as i64;
            for x in l..r {
                let at = y * self.w + x;
                let k = keep(at, [x, y]);
                s.data[at * 4..at * 4 + 4].iter_mut().filter(|_| k < 1.0).for_each(|v| *v = (*v as f32 * k + 0.5) as u8);
            }
        }
    }

    fn blend(&mut self, from: &Sheet, to: &mut Sheet, seen: f32, how: u8) {
        let [l, t, r, b] = from.used;
        to.grow(from.used);
        for y in t..b {
            self.left -= (r - l) as i64 * 2;
            let row = (y * self.w + l) * 4..(y * self.w + r) * 4;
            for (s, d) in from.data[row.clone()].chunks_exact(4).zip(to.data[row].chunks_exact_mut(4)).filter(|p| p.0[3] > 0) {
                let (top, below) = ([0, 1, 2, 3].map(|i| s[i] as f32 / 255.0 * seen), [0, 1, 2, 3].map(|i| d[i] as f32 / 255.0));
                let (a, b) = (top[3], below[3]);
                for i in 0..4 {
                    let mut v = top[i] + below[i] * (1.0 - a);
                    if how > 0 && i < 3 && b > 0.0 {
                        v = top[i] * (1.0 - b) + below[i] * (1.0 - a) + a * b * mixed(how, below[i] / b, top[i] / a);
                    }
                    d[i] = (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                }
            }
        }
    }
}

impl Sheet {
    fn grow(&mut self, [l, t, r, b]: Area) {
        let u = self.used;
        self.used = [u[0].min(l), u[1].min(t), u[2].max(r), u[3].max(b)];
    }
}

/// the modes that look at each colour alone, `b` is below
fn mixed(how: u8, b: f32, s: f32) -> f32 {
    let hard = |b: f32, s: f32| if s <= 0.5 { b * 2.0 * s } else { b + (2.0 * s - 1.0) * (1.0 - b) };
    match how {
        1 => b * s,
        2 => b + s - b * s,
        3 => hard(s, b),
        4 => b.min(s),
        5 => b.max(s),
        6 if b <= 0.0 => 0.0,
        6 => (b / (1.0 - s).max(1e-6)).min(1.0),
        7 if b >= 1.0 => 1.0,
        7 => 1.0 - ((1.0 - b) / s.max(1e-6)).min(1.0),
        8 => hard(b, s),
        9 if s <= 0.5 => b - (1.0 - 2.0 * s) * b * (1.0 - b),
        9 => b + (2.0 * s - 1.0) * (if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() } - b),
        10 => (b - s).abs(),
        11 => b + s - 2.0 * b * s,
        16 => (b + s).min(1.0),
        _ => s,
    }
}

/// very old files count to 255
fn pure(c: &[f32]) -> [f32; 4] {
    let k = if c.iter().any(|v| *v > 1.0) { 255.0 } else { 1.0 };
    let v = |i: usize| (c.get(i).copied().unwrap_or(0.0) / k).clamp(0.0, 1.0);
    [v(0), v(1), v(2), 1.0]
}

/// The colours along a gradient, multiplied with their alpha. Behind `count` colours with their places stand opacities with theirs.
fn table(stops: &[f32], count: usize) -> Vec<[f32; 4]> {
    let (colours, clear) = stops.split_at((count * 4).min(stops.len()));
    fn at<const N: usize>(stops: &[f32], x: f32, or: [f32; N]) -> [f32; N] {
        let all = || stops.chunks_exact(N + 1);
        let of = |s: &[f32]| std::array::from_fn(|i| s[i + 1]);
        let Some(after) = all().find(|s| s[0] > x) else { return all().last().map_or(or, of) };
        let Some(before) = all().take_while(|s| s[0] <= x).last() else { return of(after) };
        let k = (x - before[0]) / (after[0] - before[0]).max(1e-6);
        std::array::from_fn(|i| before[i + 1] + (after[i + 1] - before[i + 1]) * k)
    }
    let n = 512;
    let one = |i: usize| {
        let x = i as f32 / (n - 1) as f32;
        let ([r, g, b], [a]) = (at(colours, x, [0.0; 3]), at(clear, x, [1.0]));
        [r * a, g * a, b * a, a].map(|v| v.clamp(0.0, 1.0))
    };
    (0..n).map(one).collect()
}

fn star(s: &Star, t: f32) -> Line {
    let n = (s.points.one(t, 5.0) + 0.001).floor().clamp(0.0, 1000.0) as usize;
    let ([x, y], turn) = (s.place.two(t, [0.0; 2]), s.turn.one(t, 0.0));
    let sides = if s.star { 2 } else { 1 };
    let radius = [0, 1].map(|i| s.radius[i].one(t, 0.0));
    let round = [0, 1].map(|i| s.round[i].one(t, 0.0) / 100.0);
    let point = |i: usize| {
        let (sin, cos) = (turn - 90.0 + 360.0 / (n * sides) as f32 * i as f32).to_radians().sin_cos();
        let r = radius[i % sides];
        let long = std::f32::consts::TAU * r / (4 * n) as f32 * round[i % sides];
        let p = [x + r * cos, y + r * sin];
        [p, [p[0] + sin * long, p[1] - cos * long], [p[0] - sin * long, p[1] + cos * long]]
    };
    Line { points: (0..n * sides).map(point).collect(), closed: true }
}

fn trim(all: &mut [Vec<Line>], a: f32, b: f32, by: f32, together: bool) {
    let long = (b - a).abs();
    if long > 1.0 - 1e-5 {
        return;
    }
    let from = (a.min(b) + by).rem_euclid(1.0);
    if long < 1e-5 {
        return all.iter_mut().for_each(Vec::clear);
    }
    let lengths: Vec<Vec<Vec<f32>>> = all.iter().map(|p| p.iter().map(Line::lengths).collect()).collect();
    let whole = lengths.iter().flatten().flatten().sum::<f32>();
    let mut at = 0.0;
    for (lines, lengths) in all.iter_mut().zip(&lengths) {
        let mut out = vec![];
        for (line, parts) in lines.iter().zip(lengths) {
            let own: f32 = parts.iter().sum();
            let (all, begin) = if together { (whole, at) } else { (own, 0.0) };
            at += own;
            if line.closed && !together {
                out.push(line.part(parts, from * all, (from + long) * all));
                continue;
            }
            for round in [0.0, 1.0] {
                let [a, b] = [from - round, from + long - round].map(|v| (v * all - begin).clamp(0.0, own));
                if b - a >= own && own > 0.0 {
                    out.push(line.clone());
                } else if b > a {
                    out.push(line.part(parts, a, b));
                }
            }
        }
        *lines = out;
    }
}

/// Leaves the part of a closed line on one side of an edge.
fn clip(line: &mut Vec<P>, axis: usize, edge: f32, sign: f32) {
    let inside = |p: &P| (p[axis] - edge) * sign >= 0.0;
    if line.iter().all(inside) {
        return;
    }
    let mut out = Vec::with_capacity(line.len() + 4);
    for (i, p) in line.iter().enumerate() {
        let next = &line[(i + 1) % line.len()];
        if inside(p) {
            out.push(*p);
        }
        if inside(p) != inside(next) {
            let mut on = mix(*p, *next, (edge - p[axis]) / (next[axis] - p[axis]));
            on[axis] = edge;
            out.push(on);
        }
    }
    *line = out;
}
