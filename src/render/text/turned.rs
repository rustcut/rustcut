//! Letters that do not stand upright on a whole pixel: their outlines are turned and then drawn, so they are as sharp as any other.
use super::way::{Span, Spot};
use super::*;
use cosmic_text::{CacheKeyFlags, SwashContent, SwashImage};
use zeno::{Mask, Transform};

impl Text {
    /// The pixels of a letter of a line that is moved by `by`, or of one that stands on a `spot`. `k` times as large.
    pub(super) fn pixels(
        &mut self,
        g: &LayoutGlyph,
        by: (f32, f32),
        k: f32,
        spot: Option<Spot>,
        colour: Color,
        mut draw: impl FnMut(i32, i32, Color),
    ) {
        let mut draw = |x, y, c: Color| {
            if c.a() > 0 {
                draw(x, y, c)
            }
        };
        let Some(spot) = spot else {
            let at = g.physical(by, k);
            if self.sane(at.cache_key) {
                self.cache.with_pixels(&mut self.fonts, at.cache_key, colour, |x, y, c| draw(x + at.x, y + at.y, c));
            }
            return;
        };
        let key = key(g, k);
        if !self.sane(key) {
            return;
        }
        let picture = |i: &Option<SwashImage>| i.as_ref().is_some_and(|i| i.content == SwashContent::Color);
        if picture(self.cache.get_image(&mut self.fonts, key)) {
            let large = self::key(g, k * 2.0);
            return self.cache.get_image(&mut self.fonts, large).iter().for_each(|i| sampled(i, spot, &mut draw));
        }
        let Some(outline) = self.cache.get_outline_commands(&mut self.fonts, key) else { return };
        let ((sin, cos), whole) = (spot.turn.sin_cos(), spot.at.map(f32::floor));
        // outlines of letters have their y upwards
        let way = Transform { xx: cos, xy: sin, yx: sin, yy: -cos, x: spot.at[0] - whole[0], y: spot.at[1] - whole[1] };
        let (cover, on) = Mask::new(outline).transform(Some(way)).render();
        let from = [on.left + whole[0] as i32, on.top + whole[1] as i32];
        for (y, row) in cover.chunks_exact(on.width.max(1) as usize).enumerate() {
            for (x, a) in row.iter().enumerate() {
                draw(from[0] + x as i32, from[1] + y as i32, Color::rgba(colour.r(), colour.g(), colour.b(), *a));
            }
        }
    }

    /// where the ink of each line is, for those that have some
    pub(super) fn rows(&mut self, runs: &[LayoutRun], s: &TextStyle) -> Vec<Span> {
        let mut out = vec![];
        for (line, r) in runs.iter().enumerate() {
            let (mut left, mut right) = (f32::MAX, f32::MIN);
            for g in r.glyphs.iter().filter(|g| !r.text[g.start..g.end].trim().is_empty()) {
                let (mut from, mut to) = (g.x, g.x + g.w);
                if s.flow != Flow::Down
                    && !s.steady
                    && let Some(ink) = self.ink(g)
                {
                    let at = g.x + g.x_offset * g.font_size;
                    (from, to) = (at + ink.0, at + ink.1);
                }
                (left, right) = (left.min(from), right.max(to));
            }
            if left < right {
                let (top, bottom) = parts::own_height(r, s);
                out.push(Span { line, left, right, top, bottom });
            }
        }
        out
    }

    /// where a letter begins and ends, from where it is put
    fn ink(&mut self, g: &LayoutGlyph) -> Option<(f32, f32)> {
        let key = key(g, 1.0);
        if !self.sane(key) {
            return None;
        }
        match self.cache.get_image(&mut self.fonts, key) {
            Some(i) if i.content == SwashContent::Color => {
                let left = i.placement.left as f32;
                Some((left, left + i.placement.width as f32))
            }
            _ => ink(self.cache.get_outline_commands(&mut self.fonts, key)?),
        }
    }

    /// Does the font draw this letter in another way than it usually does, as those for columns do?
    pub(super) fn is_own(&mut self, g: &mut LayoutGlyph, sign: char) -> bool {
        let Some(font) = self.fonts.get_font(g.font_id, g.font_weight) else { return false };
        let usual = font.as_swash().charmap().map(sign);
        // The font most Linux systems have for Chinese and Japanese gives other words instead of its signs for columns.
        if usual != 0 && self.fonts.db().face(g.font_id).is_some_and(|f| f.post_script_name.starts_with("DroidSansFallback")) {
            g.glyph_id = usual;
        }
        usual != g.glyph_id
    }
}

/// without hinting, which is made for upright letters
fn key(g: &LayoutGlyph, k: f32) -> CacheKey {
    let flags = g.cache_key_flags | CacheKeyFlags::DISABLE_HINTING;
    CacheKey::new(g.font_id, g.glyph_id, g.font_size * k, (0.0, 0.0), g.font_weight, flags).0
}

fn ink(outline: &[Command]) -> Option<(f32, f32)> {
    let ends = |c: &Command| match c {
        Command::MoveTo(a) | Command::LineTo(a) => Some((a.x, a.x)),
        Command::QuadTo(a, b) => Some((a.x.min(b.x), a.x.max(b.x))),
        Command::CurveTo(a, b, c) => Some((a.x.min(b.x).min(c.x), a.x.max(b.x).max(c.x))),
        Command::Close => None,
    };
    outline.iter().filter_map(ends).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

/// Emoji are pictures: every pixel looks where it comes from. `i` is twice as large as it is drawn, so four of its pixels make one.
fn sampled(i: &SwashImage, spot: Spot, draw: &mut impl FnMut(i32, i32, Color)) {
    let (w, h) = (i.placement.width as i32, i.placement.height as i32);
    let (left, top) = (i.placement.left as f32, -i.placement.top as f32);
    let (sin, cos) = spot.turn.sin_cos();
    let corners = [(left, top), (left + w as f32, top), (left, top + h as f32), (left + w as f32, top + h as f32)];
    let corners = corners.map(|(x, y)| (x / 2.0, y / 2.0)).map(|(x, y)| [spot.at[0] + x * cos - y * sin, spot.at[1] + x * sin + y * cos]);
    let ends = |k: usize| {
        let all = corners.map(|c| c[k]);
        (all.into_iter().fold(f32::MAX, f32::min).floor() as i32 - 1, all.into_iter().fold(f32::MIN, f32::max).ceil() as i32 + 1)
    };
    let pixel = |x: i32, y: i32| -> [f32; 4] {
        if !(0..w).contains(&x) || !(0..h).contains(&y) {
            return [0.0; 4];
        }
        let at = (y * w + x) as usize * 4;
        let a = i.data[at + 3] as f32;
        [0, 1, 2, 3].map(|k| if k == 3 { a } else { i.data[at + k] as f32 * a })
    };
    let ((x0, x1), (y0, y1)) = (ends(0), ends(1));
    for y in y0..y1 {
        for x in x0..x1 {
            let (dx, dy) = ((x as f32 + 0.5 - spot.at[0]) * 2.0, (y as f32 + 0.5 - spot.at[1]) * 2.0);
            let (u, v) = (dx * cos + dy * sin - left - 0.5, dy * cos - dx * sin - top - 0.5);
            let (fu, fv) = (u - u.floor(), v - v.floor());
            let (u, v) = (u.floor() as i32, v.floor() as i32);
            let parts = [(0, 0, (1.0 - fu) * (1.0 - fv)), (1, 0, fu * (1.0 - fv)), (0, 1, (1.0 - fu) * fv), (1, 1, fu * fv)];
            let sum = parts.into_iter().fold([0.0; 4], |s, (a, b, k)| {
                let p = pixel(u + a, v + b);
                [0, 1, 2, 3].map(|i| s[i] + p[i] * k)
            });
            let c = |i: usize| (sum[i] / sum[3].max(1e-3)).round() as u8;
            draw(x, y, Color::rgba(c(0), c(1), c(2), sum[3].round() as u8));
        }
    }
}
