//! What moves in a Lottie: values with their keys, matrices, and outlines that can be cut, flattened and drawn along with a pen.
use crate::model::Ease;
use std::borrow::Cow;

pub type P = [f32; 2];

pub fn mix(a: P, b: P, x: f32) -> P {
    [a[0] + (b[0] - a[0]) * x, a[1] + (b[1] - a[1]) * x]
}
fn far(a: P, b: P) -> f32 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// a b c d e f as in css: x' = a x + c y + e
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Mat(pub [f32; 6]);

impl Mat {
    pub const ONE: Mat = Mat([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    pub fn moved([x, y]: P) -> Mat {
        Mat([1.0, 0.0, 0.0, 1.0, x, y])
    }
    pub fn scaled([x, y]: P) -> Mat {
        Mat([x, 0.0, 0.0, y, 0.0, 0.0])
    }
    pub fn turned(degrees: f32) -> Mat {
        let (sin, cos) = degrees.to_radians().sin_cos();
        Mat([cos, sin, -sin, cos, 0.0, 0.0])
    }
    pub fn slanted(degrees: f32) -> Mat {
        Mat([1.0, 0.0, degrees.to_radians().tan().clamp(-1e4, 1e4), 1.0, 0.0, 0.0])
    }
    /// `first` is done first
    pub fn after(self, first: Mat) -> Mat {
        let ([a, b, c, d, e, f], [p, q, r, s, t, u]) = (self.0, first.0);
        Mat([a * p + c * q, b * p + d * q, a * r + c * s, b * r + d * s, a * t + c * u + e, b * t + d * u + f])
    }
    pub fn at(self, [x, y]: P) -> P {
        let [a, b, c, d, e, f] = self.0;
        [a * x + c * y + e, b * x + d * y + f]
    }
    /// None when it makes everything flat
    pub fn back(self) -> Option<Mat> {
        let [a, b, c, d, e, f] = self.0;
        let k = a * d - b * c;
        let m = Mat([d / k, -b / k, -c / k, a / k, (c * f - d * e) / k, (b * e - a * f) / k]);
        m.0.iter().all(|v| v.is_finite()).then_some(m)
    }
    /// how much larger something gets at most
    pub fn size(self) -> f32 {
        let [a, b, c, d, ..] = self.0;
        a.hypot(b).max(c.hypot(d))
    }
}

pub struct Key {
    pub t: f32,
    pub from: Vec<f32>,
    pub to: Vec<f32>,
    /// x1, y1, x2, y2 of the curve to the next key, for all numbers or for each. None holds the value.
    pub ease: Option<Vec<[f32; 4]>>,
    /// the handles of the curve on which a place goes there
    pub way: Option<[P; 2]>,
}

/// a value of any number of numbers
pub enum Anim {
    Still(Vec<f32>),
    /// never empty, in the order of time
    Keys(Vec<Key>),
    Apart(Box<[Anim; 2]>),
}

impl Anim {
    pub fn at(&self, t: f32) -> Cow<'_, [f32]> {
        let keys = match self {
            Anim::Still(v) => return v.into(),
            Anim::Apart(two) => return vec![two[0].one(t, 0.0), two[1].one(t, 0.0)].into(),
            Anim::Keys(k) => k,
        };
        let i = keys.partition_point(|k| k.t <= t);
        if i == 0 {
            return keys[0].from.as_slice().into();
        }
        let k = &keys[i - 1];
        let (Some(next), Some(ease)) = (keys.get(i), &k.ease) else { return k.from.as_slice().into() };
        let x = (t - k.t) / (next.t - k.t);
        let eased = |i: usize| match ease.get(i).or(ease.last()) {
            Some(&[a, b, c, d]) if a != b || c != d => Ease::Bezier(a, b, c, d).at(x),
            _ => x,
        };
        if let (Some(way), [ax, ay, ..], [bx, by, ..]) = (k.way, &k.from[..], &k.to[..]) {
            let line = [[*ax, *ay], [ax + way[0][0], ay + way[0][1]], [bx + way[1][0], by + way[1][1]], [*bx, *by]];
            return along(line, eased(0)).to_vec().into();
        }
        // an outline with another number of points can not be mixed
        if k.from.len() != k.to.len() {
            return k.from.as_slice().into();
        }
        let all = (ease.len() < 2).then(|| eased(0));
        k.from.iter().zip(&k.to).enumerate().map(|(i, (a, b))| a + (b - a) * all.unwrap_or_else(|| eased(i))).collect::<Vec<_>>().into()
    }
    pub fn one(&self, t: f32, or: f32) -> f32 {
        self.at(t).first().copied().unwrap_or(or)
    }
    pub fn two(&self, t: f32, or: P) -> P {
        let v = self.at(t);
        [0, 1].map(|i| v.get(i).copied().unwrap_or(or[i]))
    }
}

/// the place at a part of the length of a curve, beyond its ends straight on
fn along(line: [P; 4], x: f32) -> P {
    const N: usize = 100;
    let points: Vec<P> = (0..=N).map(|i| on(line, i as f32 / N as f32)).collect();
    let mut left = points.windows(2).map(|w| far(w[0], w[1])).sum::<f32>() * x;
    for (i, w) in points.windows(2).enumerate() {
        let long = far(w[0], w[1]);
        if long > 0.0 && (left <= long || i + 1 == N) {
            return mix(w[0], w[1], left / long);
        }
        left -= long;
    }
    line[3]
}

fn on([a, b, c, d]: [P; 4], x: f32) -> P {
    let (l, m, r) = (mix(a, b, x), mix(b, c, x), mix(c, d, x));
    mix(mix(l, m, x), mix(m, r, x), x)
}

/// An outline: for each point its place and its two handles, that to the point before and that to the next, as places too.
#[derive(Clone, Debug, Default)]
pub struct Line {
    pub points: Vec<[P; 3]>,
    pub closed: bool,
}

/// how long a handle is for a quarter of a circle
const ROUND: f32 = 0.5523;

impl Line {
    pub fn corners(points: impl IntoIterator<Item = P>) -> Line {
        Line { points: points.into_iter().map(|p| [p; 3]).collect(), closed: true }
    }
    pub fn rect([x, y]: P, [w, h]: P, round: f32) -> Line {
        let (w, h) = (w / 2.0, h / 2.0);
        let line = Line::corners([[x + w, y - h], [x + w, y + h], [x - w, y + h], [x - w, y - h]]);
        let r = round.min(w.abs()).min(h.abs());
        if r <= 0.0 {
            return line;
        }
        let mut line = line.rounded(r);
        // trimming begins on the right side then, below the corner
        line.points.rotate_left(1);
        line
    }
    pub fn ellipse([x, y]: P, [w, h]: P) -> Line {
        let (w, h) = (w / 2.0, h / 2.0);
        let (a, b) = (w * ROUND, h * ROUND);
        let points = vec![
            [[x, y - h], [x - a, y - h], [x + a, y - h]],
            [[x + w, y], [x + w, y - b], [x + w, y + b]],
            [[x, y + h], [x + a, y + h], [x - a, y + h]],
            [[x - w, y], [x - w, y + b], [x - w, y - b]],
        ];
        Line { points, closed: true }
    }
    pub fn turn_around(&mut self) {
        self.points.reverse();
        self.points.iter_mut().for_each(|p| p.swap(1, 2));
    }
    fn curves(&self) -> impl Iterator<Item = [P; 4]> {
        let n = self.points.len();
        (0..if self.closed { n } else { n.saturating_sub(1) }).map(move |i| {
            let (a, b) = (self.points[i], self.points[(i + 1) % n]);
            [a[0], a[2], b[1], b[0]]
        })
    }

    /// Straight pieces that are at most `off` away from it, the first point again at the end when it is closed.
    pub fn flat(&self, off: f32) -> Vec<P> {
        let mut out: Vec<P> = self.points.iter().take(1).map(|p| p[0]).collect();
        for c in self.curves() {
            let bend = |a: P, b: P, c: P| (a[0] - 2.0 * b[0] + c[0]).hypot(a[1] - 2.0 * b[1] + c[1]);
            let bent = bend(c[0], c[1], c[2]).max(bend(c[1], c[2], c[3]));
            let n = (bent * 0.75 / off).sqrt().ceil().clamp(1.0, 200.0);
            out.extend((1..n as usize).map(|i| on(c, i as f32 / n)));
            out.push(c[3]);
        }
        out
    }

    /// Only corners without handles get round, as in After Effects.
    pub fn rounded(&self, by: f32) -> Line {
        let n = self.points.len();
        let mut points = vec![];
        for (i, &p) in self.points.iter().enumerate() {
            let end = !self.closed && (i == 0 || i + 1 == n);
            if end || p[1] != p[0] || p[2] != p[0] || n < 3 {
                points.push(p);
                continue;
            }
            for (to, first) in [(self.points[(i + n - 1) % n][0], true), (self.points[(i + 1) % n][0], false)] {
                let long = far(p[0], to);
                let x = if long > 0.0 { by.min(long / 2.0) / long } else { 0.0 };
                let (at, handle) = (mix(p[0], to, x), mix(p[0], to, x * (1.0 - ROUND)));
                points.push(if first { [at, at, handle] } else { [at, handle, at] });
            }
        }
        Line { points, closed: self.closed }
    }

    pub fn lengths(&self) -> Vec<f32> {
        let long = |c: [P; 4]| {
            let points: Vec<P> = (0..=STEPS).map(|i| on(c, i as f32 / STEPS as f32)).collect();
            points.windows(2).map(|w| far(w[0], w[1])).sum()
        };
        self.curves().map(long).collect()
    }

    /// The part between two places on it, counted in its length. One that is closed goes on behind its end.
    pub fn part(&self, lengths: &[f32], from: f32, to: f32) -> Line {
        let mut out = Line::default();
        let mut at = 0.0;
        for (c, &long) in (0..1 + self.closed as usize).flat_map(|_| self.curves().zip(lengths)) {
            let (a, b) = ((from - at).max(0.0), (to - at).min(long));
            at += long;
            if a >= b {
                continue;
            }
            let [p, q, r, s] = cut(c, place(c, a, long), place(c, b, long));
            match out.points.last_mut() {
                Some(l) => l[2] = q,
                None => out.points.push([p, p, q]),
            }
            out.points.push([s, r, s]);
        }
        out
    }
}

const STEPS: usize = 32;

/// how far along a curve one is after a part of its length
fn place(c: [P; 4], want: f32, long: f32) -> f32 {
    if want <= 0.0 || want >= long {
        return (want > 0.0) as u8 as f32;
    }
    let (mut was, mut left) = (c[0], want);
    for i in 1..=STEPS {
        let now = on(c, i as f32 / STEPS as f32);
        let step = far(was, now);
        if left <= step && step > 0.0 {
            return (i as f32 - 1.0 + left / step) / STEPS as f32;
        }
        (left, was) = (left - step, now);
    }
    1.0
}

fn cut(c: [P; 4], from: f32, to: f32) -> [P; 4] {
    let halves = |[a, b, c, d]: [P; 4], x: f32| {
        let (l, m, r) = (mix(a, b, x), mix(b, c, x), mix(c, d, x));
        let (lm, mr) = (mix(l, m, x), mix(m, r, x));
        let p = mix(lm, mr, x);
        [[a, l, lm, p], [p, mr, r, d]]
    };
    let left = halves(c, to)[0];
    if from <= 0.0 || to <= 0.0 { left } else { halves(left, (from / to).min(1.0))[1] }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cap {
    Flat,
    Round,
    Square,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Corner {
    /// at most so many times as long as the pen is wide
    Sharp(f32),
    Round,
    Cut,
}

/// The outline of what a pen with radius `r` draws along a flattened line. It is to be filled where it goes around more than zero times.
pub fn pen(line: &[P], closed: bool, r: f32, cap: Cap, corner: Corner, off: f32, out: &mut Vec<Vec<P>>) {
    let near = 1e-4 * r.max(1e-3);
    let mut line: Vec<P> = line.to_vec();
    line.dedup_by(|a, b| far(*a, *b) <= near);
    if closed && line.len() > 2 && far(line[0], line[line.len() - 1]) <= near * 10.0 {
        line.pop();
    }
    let step = 2.0 * (1.0 - (off / r).min(0.5)).acos();
    let arc = |out: &mut Vec<P>, at: P, from: P, turn: f32| {
        let n = (turn.abs() / step).ceil().clamp(1.0, 200.0) as usize;
        for i in 0..=n {
            let (sin, cos) = (turn * i as f32 / n as f32).sin_cos();
            out.push([at[0] + (from[0] * cos - from[1] * sin) * r, at[1] + (from[0] * sin + from[1] * cos) * r]);
        }
    };
    let mut around = vec![];
    if line.len() < 2 {
        let Some(&[x, y]) = line.first() else { return };
        match cap {
            Cap::Flat => return,
            Cap::Round => arc(&mut around, [x, y], [1.0, 0.0], std::f32::consts::TAU),
            Cap::Square => around.extend([[x - r, y - r], [x + r, y - r], [x + r, y + r], [x - r, y + r]]),
        }
        out.push(around);
        return;
    }
    let ahead = |a: P, b: P| {
        let long = far(a, b);
        [(b[0] - a[0]) / long, (b[1] - a[1]) / long]
    };
    let side = |d: P| [d[1], -d[0]];
    let put = |out: &mut Vec<P>, p: P, d: P, by: f32| out.push([p[0] + d[0] * by, p[1] + d[1] * by]);
    let bend = |out: &mut Vec<P>, at: P, a: P, b: P| {
        let (n, m) = (side(a), side(b));
        let turn = (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1]);
        put(out, at, n, r);
        if turn < 0.0 {
            // the inner side goes through the point itself, or a sharp turn would leave a hole
            out.push(at);
        } else if turn > 0.1 {
            match corner {
                Corner::Round => arc(out, at, n, turn),
                Corner::Sharp(most) if (turn / 2.0).cos() * most >= 1.0 => {
                    put(out, at, [n[0] + m[0], n[1] + m[1]], r / (1.0 + n[0] * m[0] + n[1] * m[1]).max(1e-6))
                }
                _ => {}
            }
        }
        put(out, at, m, r);
    };
    let n = line.len();
    for _ in 0..2 {
        if closed && n > 2 {
            for i in 0..n {
                bend(&mut around, line[i], ahead(line[(i + n - 1) % n], line[i]), ahead(line[i], line[(i + 1) % n]));
            }
            out.push(std::mem::take(&mut around));
        } else {
            put(&mut around, line[0], side(ahead(line[0], line[1])), r);
            line.windows(3).for_each(|w| bend(&mut around, w[1], ahead(w[0], w[1]), ahead(w[1], w[2])));
            let (end, d) = (line[n - 1], ahead(line[n - 2], line[n - 1]));
            put(&mut around, end, side(d), r);
            match cap {
                Cap::Flat => {}
                Cap::Round => arc(&mut around, end, side(d), std::f32::consts::PI),
                Cap::Square => {
                    let edge = [end[0] + d[0] * r, end[1] + d[1] * r];
                    put(&mut around, edge, side(d), r);
                    put(&mut around, edge, side(d), -r);
                }
            }
        }
        line.reverse();
    }
    out.extend((!around.is_empty()).then_some(around));
}

/// Cuts a flattened line. `lengths` are those of a dash, a gap, a dash and so on. None when there would be more than `most`.
pub fn dashes(line: &[P], lengths: &[f32], begin: f32, most: usize) -> Option<Vec<Vec<P>>> {
    let all: f32 = lengths.iter().sum();
    let long: f32 = line.windows(2).map(|w| far(w[0], w[1])).sum();
    if !(all > 0.0 && long / all * (lengths.len() as f32) < most as f32) {
        return None;
    }
    let (mut n, mut left) = (0, begin.rem_euclid(all));
    while left >= lengths[n] && left > 0.0 {
        left -= lengths[n];
        n = (n + 1) % lengths.len();
    }
    left = lengths[n] - left;
    let (mut out, mut now) = (vec![], if n % 2 == 0 { vec![*line.first()?] } else { vec![] });
    for w in line.windows(2) {
        let (whole, mut at) = (far(w[0], w[1]), 0.0);
        while whole - at > left {
            at += left;
            let p = mix(w[0], w[1], at / whole);
            if n % 2 == 0 {
                now.push(p);
                out.push(std::mem::take(&mut now));
                // too small a step to get on with
                if out.len() > most {
                    return None;
                }
            } else {
                now = vec![p];
            }
            n = (n + 1) % lengths.len();
            left = lengths[n].max(all * 1e-4);
        }
        left -= whole - at;
        if n % 2 == 0 {
            now.push(w[1]);
        }
    }
    out.extend((now.len() > 1).then_some(now));
    Some(out)
}
