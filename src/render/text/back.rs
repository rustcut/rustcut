//! The forms behind the letters of a text, as outlines in pixels.
use crate::model::{BackForm, Behind};
use zeno::{Command, Mask, PathBuilder};

type Points = Vec<[f32; 2]>;

/// how far the tail of a bubble goes out of it, in sizes of the letters
const TAIL: f32 = 0.42;
/// steps between lines that are smaller than this are none, in sizes of the letters
const STEP: f32 = 0.35;

/// where the ink of a line is: its ends, what it stands on, and the size of its largest letter
#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub left: f32,
    pub right: f32,
    pub base: f32,
    pub size: f32,
}

/// how far a form goes beyond the letters, in their sizes
pub fn reach(b: &Behind) -> f32 {
    match b.form {
        BackForm::Box | BackForm::Lines => b.room,
        BackForm::Bubble => b.room + TAIL,
        BackForm::Marker => b.room * 0.6 + 0.1,
        BackForm::Underline => b.room * 0.5 + 0.2,
    }
}

/// The form around a whole text, whose box with room and tail is l t r b.
pub fn whole(b: &Behind, [l, t, r, d]: [f32; 4], size: f32) -> Vec<Points> {
    let tail = if b.form == BackForm::Bubble { TAIL * size } else { 0.0 };
    let [l, t, r, d] = [l + tail, t + tail, r - tail, d - tail];
    let round = b.round * ((r - l).min(d - t) / 2.0).max(0.0).min(size * 1.5);
    let mut all = vec![rounded(&[[l, t], [r, t], [r, d], [l, d]], round)];
    if tail > 0.0 {
        let (wide, turn) = (r - l, |x: f32| if b.right { r - (x - l) } else { x });
        // it begins inside, where the corner is already as deep as this
        let from = l + (round * 0.45).min(wide * 0.3);
        let drop = round - (round * round - (round - (from - l)).max(0.0).powi(2)).max(0.0).sqrt();
        let to = (from + size * 0.75).min(l + wide * 0.8);
        let (top, tip) = (d - drop - size * 0.1, [l - size * 0.1, d + tail]);
        let mut horn = vec![[from, top]];
        horn.extend(bow([from, top], [from + size * 0.02, d + tail * 0.6], tip));
        horn.extend(bow(tip, [from + (to - from) * 0.75, d + tail * 0.95], [to, d - size * 0.02]));
        horn.push([to, top]);
        horn.iter_mut().for_each(|p| p[0] = turn(p[0]));
        // all of them go around the same way, or they would cut holes into each other
        if !b.right {
            horn.reverse();
        }
        all.push(horn);
    }
    all
}

/// a curve from `a` to `c`, without its first point
fn bow(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> impl Iterator<Item = [f32; 2]> {
    (1..=12).map(move |i| {
        let t = i as f32 / 12.0;
        [0, 1].map(|k| (1.0 - t).powi(2) * a[k] + 2.0 * t * (1.0 - t) * b[k] + t * t * c[k])
    })
}

/// the forms that go by the lines
pub fn lines(b: &Behind, rows: &[Row]) -> Vec<Points> {
    match b.form {
        BackForm::Lines => hugged(b, rows),
        BackForm::Marker => rows.iter().enumerate().map(|(i, r)| stroke(b, r, i)).collect(),
        BackForm::Underline => rows
            .iter()
            .map(|r| {
                let (far, top) = (b.room * r.size * 0.1, r.base + r.size * (0.08 + b.room * 0.2));
                let (l, r, d) = (r.left - far, r.right + far, top + r.size * 0.12);
                rounded(&[[l, top], [r, top], [r, d], [l, d]], f32::MAX)
            })
            .collect(),
        BackForm::Box | BackForm::Bubble => vec![],
    }
}

/// A box around each line. Those that touch become one, with round corners inside and outside.
fn hugged(b: &Behind, rows: &[Row]) -> Vec<Points> {
    let boxes: Vec<([f32; 4], f32)> = rows
        .iter()
        .map(|r| {
            let (wide, high) = (b.room * r.size, b.room * r.size * 0.4);
            ([r.left - wide, r.base - r.size * 0.95 - high, r.right + wide, r.base + r.size * 0.25 + high], r.size)
        })
        .collect();
    let touching = |a: &([f32; 4], f32), b: &([f32; 4], f32)| a.0[3] >= b.0[1];
    boxes.chunk_by(touching).map(|some| joined(some.to_vec(), b.round)).collect()
}

fn joined(mut all: Vec<([f32; 4], f32)>, round: f32) -> Points {
    // a few times is enough, a long stair may keep some of its steps
    for _ in 0..8 {
        let mut same = true;
        for i in 1..all.len() {
            let ((a, size), (b, _)) = (all[i - 1], all[i]);
            for (side, wider) in [(0, f32::min as fn(f32, f32) -> f32), (2, f32::max)] {
                if a[side] != b[side] && (a[side] - b[side]).abs() < size * STEP {
                    let new = wider(a[side], b[side]);
                    (all[i - 1].0[side], all[i].0[side], same) = (new, new, false);
                }
            }
        }
        if same {
            break;
        }
    }
    let down = |side: usize| {
        let out = |x: f32| if side == 0 { -x } else { x };
        let mut y = all[0].0[1];
        let mut points = vec![[all[0].0[side], y]];
        for w in all.windows(2) {
            let (a, b) = (w[0].0, w[1].0);
            if a[side] != b[side] {
                // the wider one keeps all of its height
                y = if out(b[side]) > out(a[side]) { b[1] } else { a[3] }.max(y);
                points.extend([[a[side], y], [b[side], y]]);
            }
        }
        let last = all[all.len() - 1].0;
        points.push([last[side], last[3].max(y)]);
        points
    };
    let mut points = down(2);
    points.extend(down(0).into_iter().rev());
    let high = all.iter().map(|b| b.0[3] - b.0[1]).fold(f32::MAX, f32::min);
    rounded(&points, round * high / 2.0)
}

/// As a felt pen does it: not quite straight, and with slanted ends.
fn stroke(b: &Behind, r: &Row, n: usize) -> Points {
    let (s, wide, high) = (r.size, b.room * r.size * 0.6, b.room * r.size * 0.3);
    let (left, right) = (r.left - wide, r.right + wide);
    let (top, bottom) = (r.base - s * 0.62 - high, r.base + s * 0.02 + high);
    let steps = ((right - left) / (s * 0.25)).ceil().clamp(2.0, 400.0) as usize;
    let wave = |x: f32, by: f32| ((x / s * 1.3 + by).sin() + (x / s * 3.1 + by * 2.0).sin() * 0.4) * s * 0.02;
    let by = n as f32 * 2.4;
    let along = |i: usize| left + (right - left) * i as f32 / steps as f32;
    let slant = s * 0.09;
    let above = (0..=steps).map(|i| [along(i) + slant, top + wave(along(i), by) - s * 0.02 * i as f32 / steps as f32]);
    let below = (0..=steps).rev().map(|i| [along(i) - slant, bottom + wave(along(i), by + 1.0)]);
    let points: Points = above.chain(below).collect();
    rounded(&points, s * 0.08)
}

/// An outline with round corners. Short sides make smaller ones.
pub fn rounded(points: &[[f32; 2]], round: f32) -> Points {
    let n = points.len();
    let mut out = vec![];
    for i in 0..n {
        let (from, at, to) = (points[(i + n - 1) % n], points[i], points[(i + 1) % n]);
        let way = |a: [f32; 2], b: [f32; 2]| {
            let (x, y) = (b[0] - a[0], b[1] - a[1]);
            let long = x.hypot(y);
            ([x / long.max(1e-6), y / long.max(1e-6)], long)
        };
        let ((a, before), (b, after)) = (way(from, at), way(at, to));
        let r = round.min(before / 2.0).min(after / 2.0);
        if r < 0.05 {
            out.push(at);
            continue;
        }
        let steps = (r.sqrt() * 2.0).ceil().clamp(3.0, 24.0) as usize;
        for k in 0..=steps {
            let (sin, cos) = (k as f32 / steps as f32 * std::f32::consts::FRAC_PI_2).sin_cos();
            out.push([0, 1].map(|j| at[j] - a[j] * r * (1.0 - sin) + b[j] * r * (1.0 - cos)));
        }
    }
    out
}

/// Outlines as one path. Where two of them lie on each other it is not darker.
pub fn path(all: &[Points]) -> Vec<Command> {
    let mut out: Vec<Command> = vec![];
    for points in all.iter().filter(|p| p.len() > 2) {
        out.move_to(points[0]);
        points[1..].iter().for_each(|p| _ = out.line_to(*p));
        out.close();
    }
    out
}

/// how much of each pixel it covers, for the rows from `top` on
pub fn cover(path: &[Command], w: usize, top: usize, high: usize) -> Vec<u8> {
    let mut out = vec![0; w * high];
    Mask::new(path).size(w as u32, high as u32).offset((0.0, -(top as f32))).render_into(&mut out, None);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(cover: &[u8], w: usize, x: f32, y: f32) -> u8 {
        cover[y as usize * w + x as usize]
    }

    #[test]
    fn lines_that_touch_are_one_thing() {
        let row = |left, right, base| Row { left, right, base, size: 100.0 };
        let b = Behind { round: 1.0, ..Behind::LINES };
        // the third is almost as long as the second, the fourth is far away
        let rows = [row(300.0, 500.0, 200.0), row(200.0, 600.0, 320.0), row(210.0, 595.0, 440.0), row(300.0, 500.0, 700.0)];
        let all = lines(&b, &rows);
        assert_eq!(all.len(), 2);
        let c = cover(&path(&all), 800, 0, 900);
        let is = |x: f32, y: f32| at(&c, 800, x, y);
        // the corners are round outside, and filled where a wider line begins
        assert_eq!((is(400.0, 95.0), is(271.0, 95.0), is(528.0, 95.0)), (255, 0, 0));
        assert_eq!((is(268.0, 212.0), is(268.0, 150.0)), (255, 0), "the corner inside is round too");
        assert_eq!((is(171.0, 400.0), is(171.0, 214.0), is(628.0, 400.0)), (255, 0, 255), "both have the same length");
        assert_eq!((is(400.0, 520.0), is(400.0, 700.0)), (0, 255));
        // as if it were painted in two halves
        let halves = [cover(&path(&all), 800, 0, 300), cover(&path(&all), 800, 300, 600)].concat();
        assert!(c.iter().zip(&halves).all(|(a, b)| a.abs_diff(*b) < 2));
    }

    #[test]
    fn a_bubble_has_its_tail_where_it_was_wished() {
        for (b, x) in [(Behind::BUBBLE, 50.0), (Behind::BUBBLE_RIGHT, 350.0)] {
            for (w, h) in [(400.0, 200.0), (400.0, 390.0)] {
                let c = cover(&path(&whole(&b, [0.0, 0.0, w, h], 80.0)), 400, 0, 400);
                let low = |x: f32| (0..400).rev().find(|y| at(&c, 400, x, *y as f32) > 127).unwrap_or(0) as f32;
                assert!(low(x) > h - 14.0 && low(400.0 - x) < h - 33.0, "{b:?} {}", low(x));
                assert_eq!(at(&c, 400, 200.0, h / 2.0), 255);
                // no hole and no gap where the tail begins
                for y in (h as usize / 2)..(low(x + (200.0 - x) * 0.2) as usize) {
                    assert!(at(&c, 400, x + (200.0 - x) * 0.2, y as f32) > 250, "{b:?} {y}");
                }
            }
        }
    }

    #[test]
    fn nothing_leaves_its_room() {
        let forms = [Behind::ROUND, Behind::LINES, Behind::BUBBLE, Behind::BUBBLE_RIGHT, Behind::MARKER, Behind::UNDERLINE];
        for form in forms {
            for (room, round) in [(0.0, 0.0), (0.3, 1.0), (Behind::ROOM_MOST, 0.5)] {
                let b = Behind { room, round, ..form };
                let s = 80.0;
                let rows: Vec<Row> = (0..4)
                    .map(|i| Row { left: i as f32 * 9.0, right: 300.0 - i as f32 * 70.0, base: 96.0 * i as f32 + 74.0, size: s })
                    .collect();
                let far = reach(&b) * s + 2.0;
                let area = [-far, -far, 300.0 + far, 384.0 + far];
                for [x, y] in whole(&b, area, s).into_iter().chain(lines(&b, &rows)).flatten() {
                    assert!(x >= area[0] - 0.1 && x <= area[2] + 0.1 && y >= area[1] - 0.1 && y <= area[3] + 0.1, "{b:?} {x} {y}");
                }
            }
        }
    }
}
