//! Where the letters of a text stand when it is not written in lines: on a circle, turned as a whole, or below each other.
//!
//! Everything is laid out in lines first, also columns: x goes along a line and y from one line to the next. A `Way` says where
//! such a place is in the picture, whose middle is at 0, 0.
use crate::model::{Flow, TextStyle};
use cosmic_text::{Buffer, LayoutGlyph, LayoutRun};
use std::collections::BTreeSet;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use unicode_script::{Script, UnicodeScript};

/// from the top of a cell to what a letter stands on, in sizes of the letter. The squares of Chinese letters go by it
const STAND: f32 = 0.88;
/// how low the middle of small letters is above the line, in sizes of the letters
const MIDDLE: f32 = 0.3;

/// where the ink of a line is
#[derive(Clone, Copy, Debug)]
pub struct Span {
    pub line: usize,
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub at: [f32; 2],
    /// clockwise
    pub turn: f32,
}

pub struct Way {
    how: How,
    /// what is taken off every place, so the middle of all is at 0, 0
    middle: [f32; 2],
    half: [f32; 2],
}

enum How {
    /// The radius at the height `at`, and at each line, below 0 when the middle of the circle is above the text. `from` is the
    /// place in a line that stands at the angle `first`.
    Round { radius: f32, at: f32, lines: Vec<f32>, from: f32, first: f32 },
    /// a quarter clockwise
    Turned,
    /// columns, and the letters in them that lie on their side
    Down { rightwards: bool, lying: BTreeSet<(usize, usize)> },
}

impl Way {
    /// `rows` is where the ink of each line is that has some, `long` how long a line may get. None for a text in straight lines.
    pub fn new(s: &TextStyle, runs: &[LayoutRun], rows: &[Span], columns: Option<&Columns>, size: f32, long: f32) -> Option<Way> {
        let how = match s.flow {
            _ if rows.is_empty() => return None,
            Flow::Across if s.bend == 0.0 => return None,
            Flow::Across => round(s, runs, rows, size, long),
            Flow::Turned => How::Turned,
            Flow::Down => {
                let c = columns?;
                How::Down { rightwards: c.rightwards, lying: c.lying.clone() }
            }
        };
        let mut way = Way { how, middle: [0.0; 2], half: [0.0; 2] };
        let [l, t, r, b] = way.around(rows);
        (way.middle, way.half) = ([(l + r) / 2.0, (t + b) / 2.0], [(r - l) / 2.0, (b - t) / 2.0]);
        if let (How::Round { .. }, Some(_)) = (&way.how, s.wide) {
            // A straight text with a line length of its own stands in the middle of that and not of its letters. From there it bends.
            let ink = rows.iter().fold((f32::MAX, f32::MIN), |x, r| (x.0.min(r.left), x.1.max(r.right)));
            let behind = s.letter_gap * size * (s.align.clamp(-1, 1) + 1) as f32 / 2.0;
            way.middle[0] += (long / 2.0 - behind - (ink.0 + ink.1) / 2.0) * (1.0 - s.bend.abs());
        }
        Some(way)
    }

    /// half of the width and of the height of all of it
    pub fn half(&self) -> [f32; 2] {
        self.half
    }
    pub fn is_round(&self) -> bool {
        matches!(self.how, How::Round { .. })
    }

    /// The same place for every line: on a circle lines further out have less turn for the same length.
    pub fn along(&self, line: usize, x: f32) -> f32 {
        match &self.how {
            How::Round { radius, lines, from, first, .. } => radius * (first + (x - from) / lines[line]),
            _ => x,
        }
    }

    /// from what `along` gives and a height to the picture
    pub fn at(&self, x: f32, y: f32) -> [f32; 2] {
        let [x, y] = match &self.how {
            How::Round { radius, at, .. } => {
                let (turn, y) = (x / radius, y - at);
                // the way down from the top of a large circle, without taking two large numbers from each other
                [(radius - y) * turn.sin(), y * turn.cos() + 2.0 * radius * (turn / 2.0).sin().powi(2)]
            }
            How::Turned | How::Down { rightwards: false, .. } => [-y, x],
            How::Down { .. } => [y, x],
        };
        [x - self.middle[0], y - self.middle[1]]
    }

    /// Left, top, right and bottom of what these lines cover in the picture.
    pub fn around(&self, rows: &[Span]) -> [f32; 4] {
        let mut out = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for r in rows {
            let (from, to) = (self.along(r.line, r.left), self.along(r.line, r.right));
            // a circle goes furthest where it crosses the axes
            let edges: Vec<f32> = match &self.how {
                How::Round { radius, .. } => (-4..=4).map(|k| k as f32 * FRAC_PI_2 * radius).filter(|x| (from..to).contains(x)).collect(),
                _ => vec![],
            };
            for x in edges.into_iter().chain([from, to]) {
                for [x, y] in [r.top, r.bottom].map(|y| self.at(x, y)) {
                    out = [out[0].min(x), out[1].min(y), out[2].max(x), out[3].max(y)];
                }
            }
        }
        out
    }

    /// Where a letter begins on its line, and how it is turned there. `x` is its place in the line and `k` how much larger it is drawn.
    pub fn spot(&self, (line, run): (usize, &LayoutRun), g: &LayoutGlyph, (x, y): (f32, f32), k: f32) -> Spot {
        let em = g.font_size * k;
        let by = [g.x_offset * em, -g.y_offset * em];
        if let How::Down { lying, .. } = &self.how {
            let [mid, top] = self.at(x, run.line_top + run.line_height / 2.0);
            return if lying.contains(&(line, g.start)) {
                // about the middle of its cell
                let low = (STAND - 0.5) * em;
                Spot { at: [mid - low + by[1], top + em / 2.0 + by[0]], turn: FRAC_PI_2 }
            } else {
                Spot { at: [mid + by[0], top + STAND * em + by[1]], turn: 0.0 }
            };
        }
        // a mark on a letter has no width, but knows how far it is from there
        let half = if g.w > 0.0 { g.w * k / 2.0 } else { by[0] };
        let on = self.along(line, x + half);
        let turn = if let How::Round { radius, .. } = &self.how { on / radius } else { FRAC_PI_2 };
        let ((sin, cos), [x, y], back) = (turn.sin_cos(), self.at(on, y), by[0] - half);
        Spot { at: [x + back * cos - by[1] * sin, y + back * sin + by[1] * cos], turn }
    }

    /// The outline of something in `along` and heights as it is in the picture, with more points where it has to bend.
    pub fn bent(&self, points: &[[f32; 2]], size: f32) -> Vec<[f32; 2]> {
        let step = if self.is_round() { size / 6.0 } else { f32::MAX };
        let next = points.iter().cycle().skip(1);
        let side = points.iter().zip(next).flat_map(|(a, b)| {
            let n = ((b[0] - a[0]).abs() / step).ceil().clamp(1.0, 2000.0) as usize;
            (0..n).map(move |i| [0, 1].map(|k| a[k] + (b[k] - a[k]) * i as f32 / n as f32))
        });
        side.map(|[x, y]| self.at(x, y)).collect()
    }
}

/// The longest line gets as much of the circle as is wished, and a space between its end and its beginning.
fn round(s: &TextStyle, runs: &[LayoutRun], rows: &[Span], size: f32, long: f32) -> How {
    let (side, much) = (s.bend.signum(), s.bend.abs().min(1.0));
    let turn = much * TAU;
    let height = |line: usize| runs[line].line_y - size * MIDDLE;
    let at = height(rows[0].line);
    let wide = |r: &Span| (r.right - r.left).max(1.0) + size * 0.35 * much;
    // of the circle at the first line, so that no line further in goes around more than once
    let radius = rows.iter().map(|r| wide(r) / turn + side * (height(r.line) - at)).fold(size * 0.1, f32::max) * side;
    let lines: Vec<f32> = (0..runs.len()).map(|i| radius - (height(i) - at)).map(|r| if r * side < 1.0 { side } else { r }).collect();
    let end = rows.iter().map(|r| (r.right - r.left) / 2.0 / lines[r.line].abs()).fold(0.0, f32::max).min(PI);
    let align = s.align.clamp(-1, 1) as f32;
    How::Round { radius, at, from: long * (align + 1.0) / 2.0, first: align * end * side, lines }
}

/// A text as columns: its letters in cells below each other.
pub struct Columns {
    pub lines: Vec<Column>,
    rightwards: bool,
    lying: BTreeSet<(usize, usize)>,
}

pub struct Column {
    line_i: usize,
    glyphs: Vec<LayoutGlyph>,
    top: f32,
    high: f32,
    /// without the room between lines
    own: f32,
    long: f32,
}

/// does not stand at the top of a column, it goes on below the end of the one before
const CLOSING: &str = "\u{3001}\u{3002}\u{ff0c}\u{ff0e}\u{300d}\u{300f}\u{ff09}\u{3011}\u{3015}\u{300b}\u{3009}\u{ff01}\u{ff1f}\u{ff1a}\u{ff1b}\u{30fc}\u{2026}\u{30fb}!?,.:;)]}\u{2019}\u{201d}";
/// What lies on its side in a column. A font for Chinese or Japanese has its own letters for that.
const LYING: &str = "\u{30fc}\u{301c}\u{ff5e}\u{2014}\u{2013}\u{2026}\u{2025}-()[]{}<>\u{300c}\u{300d}\u{300e}\u{300f}\u{ff08}\u{ff09}\u{3010}\u{3011}\u{3014}\u{3015}\u{3008}\u{3009}\u{300a}\u{300b}\u{ff3b}\u{ff3d}\u{ff5b}\u{ff5d}\u{ff1a}\u{ff1b}\u{ff1d}=~|";

fn is_eastern(c: char) -> bool {
    use Script::*;
    matches!(c.script(), Han | Hiragana | Katakana | Hangul | Bopomofo)
}

impl Columns {
    /// `b` was laid out without a line length. `own` tells whether a letter is another one than its sign usually has,
    /// and may put the usual one in its place.
    pub fn new(s: &TextStyle, b: &Buffer, long: f32, mut own: impl FnMut(&mut LayoutGlyph, char) -> bool) -> Columns {
        let mut out = Columns { lines: vec![], rightwards: !s.text.chars().any(is_eastern), lying: BTreeSet::new() };
        let mut top = 0.0;
        for run in b.layout_runs() {
            let mut all: Vec<&LayoutGlyph> = run.glyphs.iter().collect();
            all.sort_by_key(|g| g.start);
            let letters: Vec<&[&LayoutGlyph]> = all.chunk_by(|a, b| a.start == b.start).collect();
            let sign = |i: usize| run.text[letters[i][0].start..].chars().next().unwrap_or(' ');
            let high = |i: usize| {
                let own = if sign(i).is_whitespace() && sign(i) != '\u{3000}' { 0.5 } else { 1.0 };
                letters[i][0].font_size * (own + s.letter_gap).max(0.1)
            };
            let mut from = 0;
            loop {
                // as many as there is room for, and then back to where a word ends
                let (mut to, mut end) = (from, 0.0);
                while to < letters.len() && (to == from || end + high(to) <= long || CLOSING.contains(sign(to))) {
                    end += high(to);
                    to += 1;
                }
                let word = |i: usize| sign(i - 1).is_whitespace() || is_eastern(sign(i)) || is_eastern(sign(i - 1));
                let ends = |i: &usize| word(*i) && !CLOSING.contains(sign(*i));
                if to < letters.len() {
                    to = (from + 1..=to).rev().find(ends).unwrap_or(to);
                }
                let end: f32 = (from..to).map(high).sum();
                let mut x = (long - end) * (s.align.clamp(-1, 1) + 1) as f32 / 2.0;
                let mut glyphs = vec![];
                for i in from..to {
                    let left = letters[i].iter().map(|g| g.x).fold(f32::MAX, f32::min);
                    // the room behind a letter is below it here
                    let right = letters[i].iter().map(|g| g.x + g.w).fold(f32::MIN, f32::max) - s.letter_gap * letters[i][0].font_size;
                    for g in letters[i] {
                        let aside = (g.x - left - (right - left) / 2.0) / g.font_size;
                        let level = unicode_bidi::Level::ltr();
                        glyphs.push(LayoutGlyph { x, w: high(i), x_offset: g.x_offset + aside, level, ..(*g).clone() });
                    }
                    let first = glyphs.len() - letters[i].len();
                    if !own(&mut glyphs[first], sign(i)) {
                        if LYING.contains(sign(i)) {
                            out.lying.insert((out.lines.len(), letters[i][0].start));
                        } else if matches!(sign(i), '\u{3001}' | '\u{3002}') {
                            // in the upper right corner instead of the lower left
                            (glyphs[first].x_offset, glyphs[first].y_offset) = (glyphs[first].x_offset + 0.6, glyphs[first].y_offset + 0.6);
                        }
                    }
                    x += high(i);
                }
                out.lines.push(Column {
                    line_i: run.line_i,
                    glyphs,
                    top,
                    high: run.line_height,
                    own: run.line_height / s.line_gap,
                    long: end,
                });
                top += run.line_height;
                from = to;
                if from >= letters.len() {
                    break;
                }
            }
        }
        out
    }

    pub fn runs<'a>(&'a self, b: &'a Buffer) -> Vec<LayoutRun<'a>> {
        let run = |c: &'a Column| LayoutRun {
            line_i: c.line_i,
            text: b.lines[c.line_i].text(),
            rtl: false,
            glyphs: &c.glyphs,
            decorations: &[],
            line_y: c.top + (c.high - c.own) / 2.0 + c.own * 0.8,
            line_top: c.top,
            line_height: c.high,
            line_w: c.long,
        };
        self.lines.iter().map(run).collect()
    }
}
