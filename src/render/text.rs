mod back;
mod parts;
#[cfg(test)]
mod tests;
mod turned;
mod way;

use crate::media::Frame;
use crate::model::{Around, AroundKind, BackForm, EMOJI, Fill, Flow, How, Picture, TextStyle, font_files, font_files_changed, varies};
use crate::render::letters::{across, stand_in};
use cosmic_text::fontdb::{Database, FaceInfo, ID, Query, Source};
use cosmic_text::{
    Align, Attrs, Buffer, CacheKey, Color, Command, Fallback, Family, FontSystem, LayoutGlyph, LayoutRun, Metrics, PlatformFallback,
    Shaping, Style, SwashCache, Weight,
};
use std::collections::BTreeSet;
use std::sync::{Arc, LazyLock};
use way::{Columns, Span, Way};
use zeno::Vector;

/// how many bits the number of a letter has, `on_map` in shader.wgsl counts on it
const LETTER_BITS: u32 = 10;
/// how much larger a word gets while it is said
const POP: f32 = 0.14;

/// A place for the cursor in a text: before which byte, in which line as it is drawn, how far along it, and where in the picture,
/// from 0 to 1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Caret {
    pub byte: usize,
    pub line: usize,
    pub along: f32,
    pub head: [f32; 2],
    pub foot: [f32; 2],
}

/// a text ready to be moved letter by letter
pub struct Letters {
    /// After the rgba pixels come two bytes for each pixel: the number of its letter, from 1, in the lower ten bits. Those above say
    /// how much of it the form behind the letters covers.
    pub frame: Frame,
    /// where each letter is in the frame, l t r b from 0 to 1. Turned around for a space.
    pub boxes: Vec<[f32; 4]>,
    /// how far each is turned, clockwise. Empty when none is
    pub turns: Vec<f32>,
    /// font size in pixels of the frame
    pub size: f32,
    pub places: Vec<Caret>,
    /// the line each letter is in and the byte it begins at, more than one for a box in a very long text
    pub names: Vec<(usize, usize)>,
}

impl Letters {
    fn none(size: f32) -> Letters {
        let frame = Frame { w: 2, h: 2, rgba: true, data: vec![0; 16] };
        Letters { frame, boxes: vec![], turns: vec![], size, places: vec![], names: vec![] }
    }
}

/// How large a letter of a font from a file may be, in sizes of the text. The longest ligatures have about twenty. In a damaged
/// file one can be endless, and there is no memory for a picture of that.
const MOST_EMS: f32 = 32.0;

pub struct Text {
    fonts: FontSystem,
    cache: SwashCache,
    emoji: Vec<ID>,
    /// fonts from files, see font_file.rs, and which state of them this is
    own: Vec<ID>,
    known: usize,
    /// a font of this computer for figures that the wished one does not have
    figures: String,
    /// how many pixels a side of a texture may have
    pub most: u32,
    /// Pixels that are painted at once, each takes about 45 bytes meanwhile.
    band: usize,
}

/// Does a text begin with a sign that is a letter? The font of the emoji has figures too, as nothing, to put them on
/// keys, and a picture for ©. Such a picture is only meant with a mark behind the sign.
fn bare(text: &str) -> bool {
    let mut signs = text.chars();
    signs.next().is_some_and(|c| c <= '\u{2139}') && !matches!(signs.next(), Some('\u{fe0f}' | '\u{20e3}'))
}

/// Emoji in any text are ours and not those of the system, or a project would look different on every computer.
struct Own(Vec<&'static str>);

impl Fallback for Own {
    fn common_fallback(&self) -> &[&'static str] {
        &self.0
    }
    fn forbidden_fallback(&self) -> &[&'static str] {
        PlatformFallback.forbidden_fallback()
    }
    fn script_fallback(&self, script: unicode_script::Script, locale: &str) -> &[&'static str] {
        PlatformFallback.script_fallback(script, locale)
    }
}

/// What this computer writes with, and its fonts. They are looked for once, every `Text` starts with a copy of the list.
static FONTS: LazyLock<(String, Database)> = LazyLock::new(|| {
    let (locale, mut db) = FontSystem::new().into_locale_and_db();
    db.load_font_source(Source::Binary(Arc::new(epaint_default_fonts::UBUNTU_LIGHT))); // a system without fonts would panic
    db.load_font_source(Source::Binary(Arc::new(include_bytes!("../../assets/Twemoji.ttf"))));
    // a font only stands in for another one of its weight, and there is one of the emoji
    let regular = db.faces().find(|f| f.families.iter().any(|f| f.0 == EMOJI)).cloned();
    let others = [100, 200, 300, 500, 600, 700, 800, 900].map(Weight);
    regular.iter().for_each(|f| others.iter().for_each(|w| _ = db.push_face_info(FaceInfo { weight: *w, ..f.clone() })));
    (locale, db)
});

impl Default for Text {
    fn default() -> Self {
        let known = font_files_changed();
        let (locale, mut db) = FONTS.clone();
        let mut own = vec![];
        for f in font_files() {
            // what a stranger's project calls Arial is not put in place of the one that is here
            if f.path.is_some() || !db.faces().any(|x| x.families.iter().any(|x| f.names.contains(&x.0))) {
                own.extend(db.load_font_source(Source::Binary(f.bytes)));
            }
        }
        let has = |name: &str| db.faces().any(|f| f.families.iter().any(|f| f.0 == name));
        let usual = PlatformFallback.common_fallback().iter().find(|n| !n.contains("Emoji") && !n.contains("Symbol") && has(n));
        let figures = usual.unwrap_or(&"Ubuntu").to_string();
        let emoji = db.faces().filter(|f| f.families.iter().any(|f| f.0 == EMOJI)).map(|f| f.id).collect();
        let fonts =
            FontSystem::new_with_locale_and_db_and_fallback(locale, db, Own([&[EMOJI], PlatformFallback.common_fallback()].concat()));
        Text { fonts, cache: SwashCache::new(), emoji, own, known, figures, most: 8192, band: 1 << 20 }
    }
}

/// a font file as the window takes it, and which font in it
pub type FontFile = (String, Arc<dyn AsRef<[u8]> + Send + Sync>, u32);

impl Text {
    /// Takes in fonts that came or went since the last time. True when there were some.
    pub fn renew(&mut self) -> bool {
        let old = self.known != font_files_changed();
        if old {
            *self = Text { most: self.most, band: self.band, ..Default::default() };
        }
        old
    }

    /// The weight of the face that is closest to what is wished. cosmic-text takes another font when a family does not have the
    /// very weight, and most fonts for titles have only one.
    fn weight(&self, family: Family, style: Style, bold: bool) -> Weight {
        let weight = if bold { Weight::BOLD } else { Weight::NORMAL };
        let db = self.fonts.db();
        let face = db.query(&Query { families: &[family], weight, stretch: Default::default(), style }).and_then(|id| db.face(id));
        let Some(face) = face.filter(|f| f.weight != weight) else { return weight };
        if db.with_face_data(face.id, varies) == Some(true) { weight } else { face.weight }
    }

    /// Can this letter be drawn? See `MOST_EMS`.
    fn sane(&mut self, key: CacheKey) -> bool {
        if !self.own.contains(&key.font_id) {
            return true;
        }
        let far = MOST_EMS * f32::from_bits(key.font_size_bits);
        let near = |p: &Vector| p.x.abs() <= far && p.y.abs() <= far;
        self.cache.get_outline_commands(&mut self.fonts, key).is_none_or(|all| {
            all.iter().all(|c| match c {
                Command::MoveTo(a) | Command::LineTo(a) => near(a),
                Command::QuadTo(a, b) => near(a) && near(b),
                Command::CurveTo(a, b, c) => near(a) && near(b) && near(c),
                Command::Close => true,
            })
        })
    }

    pub fn fonts(&self) -> Vec<String> {
        let mut names: Vec<String> = self.fonts.db().faces().filter_map(|f| Some(f.families.first()?.0.clone())).collect();
        names.retain(|n| n != EMOJI);
        names.sort();
        names.dedup();
        names
    }

    /// The font a sign is drawn with that the usual ones do not have, the same one as in the picture. None: nobody has it.
    pub fn font_for(&mut self, sign: &str) -> Option<FontFile> {
        let mut b = Buffer::new(&mut self.fonts, Metrics::new(16.0, 20.0));
        b.set_text(sign, &Attrs::new(), Shaping::Advanced, None);
        b.shape_until_scroll(&mut self.fonts, false);
        let id = b.layout_runs().flat_map(|r| r.glyphs).find(|g| g.glyph_id != 0)?.font_id;
        let face = self.fonts.db().face(id)?;
        let data = match &face.source {
            Source::Binary(d) | Source::SharedFile(_, d) => d.clone(),
            Source::File(path) => Arc::new(std::fs::read(path).ok()?),
        };
        Some((face.post_script_name.clone(), data, face.index))
    }

    /// draw the text as it looks on a canvas of `w` by `h`, cut to its own size
    pub fn draw(&mut self, s: &TextStyle, w: u32, h: u32) -> Frame {
        self.fitting(s, w, h).0
    }

    /// The same, and how much smaller it had to be than on that canvas, 1 for almost every text.
    pub fn fitting(&mut self, s: &TextStyle, w: u32, h: u32) -> (Frame, f32) {
        let (l, k) = self.smaller(s, w, h, false);
        (l.frame, k)
    }

    fn smaller(&mut self, s: &TextStyle, w: u32, h: u32, split: bool) -> (Letters, f32) {
        let mut k = 1.0;
        loop {
            let of = |x: u32| ((x as f32 * k) as u32).max(1);
            let (wide, high) = match self.paint(s, of(w), of(h), split) {
                Ok(l) => return (l, k),
                Err(size) => size,
            };
            let less = (1..200).map(|n| 0.9f32.powi(n)).find(|x| self.fits(wide * x, high * x));
            k *= less.unwrap_or(0.5);
        }
    }

    /// Can a picture of this size be drawn, folded when it is higher than a texture?
    pub fn fits(&self, w: f32, h: f32) -> bool {
        // 256 MB
        const PIXELS: f32 = (64 << 20) as f32;
        let columns = if h <= self.most as f32 { 1.0 } else { (h / (self.most - 2) as f32).ceil() };
        w * columns <= self.most as f32 && w * h <= PIXELS
    }

    /// The same without its background, with a map of which pixel belongs to which letter.
    pub fn letters(&mut self, s: &TextStyle, w: u32, h: u32) -> Letters {
        self.smaller(s, w, h, true).0
    }

    /// Where the cursor can stand, in reading order. Nothing for a text that shows nothing.
    pub fn places(&mut self, s: &TextStyle, w: u32, h: u32) -> Vec<Caret> {
        self.smaller(s, w, h, false).0.places
    }

    /// Err with its size when that is too large, see `fits`
    fn paint(&mut self, s: &TextStyle, w: u32, h: u32, split: bool) -> Result<Letters, (f32, f32)> {
        let k = h as f32 / 1080.0;
        let size = (s.size * k).max(1.0);
        let mut b = Buffer::new(&mut self.fonts, parts::metrics(s, size));
        let long_line = if s.flow == Flow::Across { w } else { h } as f32 * s.wide.unwrap_or(0.9);
        b.set_size(Some(long_line).filter(|_| s.flow != Flow::Down), None);
        let family = if s.font.is_empty() { Family::SansSerif } else { Family::Name(&s.font) };
        let slant = if s.italic { Style::Italic } else { Style::Normal };
        let weight = |t: &Text, family| t.weight(family, slant, s.bold);
        let attrs = parts::spaced(s, Attrs::new().family(family).weight(weight(self, family)).style(slant));
        let align = Some([Align::Left, Align::Center, Align::Right][(s.align.clamp(-1, 1) + 1) as usize]).filter(|_| s.flow != Flow::Down);
        b.set_text(&s.text, &attrs, Shaping::Advanced, align);
        if !s.parts.is_empty() {
            self.put_parts(&mut b, s, size);
        }
        b.shape_until_scroll(&mut self.fonts, false);
        // the wished font is not on this computer or has no figures: they must not come from the emoji
        let glyphs =
            b.layout_runs().flat_map(|r| r.glyphs.iter().filter(|g| self.emoji.contains(&g.font_id)).map(move |g| &r.text[g.start..]));
        let lost: BTreeSet<char> = glyphs.filter(|t| s.font != EMOJI && bare(t)).filter_map(|t| t.chars().next()).collect();
        if !lost.is_empty() && s.parts.is_empty() {
            let own = Family::Name(&self.figures);
            let own = attrs.clone().family(own).weight(weight(self, own));
            let spans = s.text.char_indices().map(|(i, c)| {
                let letter = lost.contains(&c) && bare(&s.text[i..]);
                (&s.text[i..i + c.len_utf8()], if letter { own.clone() } else { attrs.clone() })
            });
            b.set_rich_text(spans, &attrs, Shaping::Advanced, align);
            b.shape_until_scroll(&mut self.fonts, false);
        }

        let wild = |g: &LayoutGlyph| self.own.contains(&g.font_id) && !(g.w.abs() <= MOST_EMS * g.font_size);
        if b.layout_runs().any(|r| r.glyphs.iter().any(wild)) {
            let mut plain = TextStyle { font: String::new(), ..s.clone() };
            plain.parts.iter_mut().for_each(|p| p.own.font = None);
            return if plain == *s { Ok(Letters::none(size)) } else { self.paint(&plain, w, h, split) };
        }

        let columns = (s.flow == Flow::Down).then(|| Columns::new(s, &b, long_line, |g, c| self.is_own(g, c)));
        let mut runs: Vec<LayoutRun> = columns.as_ref().map_or_else(|| b.layout_runs().collect(), |c| c.runs(&b));
        let (pad, more) = room_around(s, h as f32);
        let way = loop {
            let rows = if s.is_straight() { vec![] } else { self.rows(&runs, s) };
            let Some(way) = Way::new(s, &runs, &rows, columns.as_ref(), size, long_line) else { break None };
            let [x, y] = way.half().map(|v| 2.0 * v + 2.0 * pad as f32 + 4.0);
            match () {
                _ if self.fits(x, y) => break Some((way, rows)),
                _ if s.size * k > 1.0 => return Err((x, y)),
                _ if runs.len() < 2 => return Ok(Letters::none(size)),
                // nobody could read it any more
                _ => runs.truncate(runs.len() / 2),
            }
        };
        let (way, rows) = way.as_ref().map_or((None, &[][..]), |(way, rows)| (Some(way), rows));
        let mut dots = vec![];
        let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for run in runs.iter().filter(|_| way.is_none()) {
            // keep the full line height, so the text does not jump when letters change
            let (top, bottom) = parts::own_height(run, s);
            (y0, y1) = (y0.min(top as i32), y1.max(bottom as i32));
            if s.steady {
                (x0, x1) = across(run, (x0, x1));
            }
        }
        if let Some([x, y]) = way.map(|w| w.half().map(|v| v.ceil() as i32)) {
            (x0, y0, x1, y1) = (-x, -y, x, y);
        }
        // before anything as large as that is made
        let widest = runs.iter().map(|r| r.line_w).fold(0.0, f32::max);
        if y0 < y1 && way.is_none() && !self.fits(widest, (y1 - y0) as f32) && s.size * k > 1.0 {
            return Err((widest, (y1 - y0) as f32));
        }
        let filled = Filled::new(s, &runs, way, size);
        // glyphs that make up one character count as one letter, in reading order
        let mut names: Vec<_> = runs.iter().enumerate().flat_map(|(i, r)| r.glyphs.iter().map(move |g| (i, g.start))).collect();
        names.sort();
        names.dedup();
        let a = s.color[3];
        let lit = s.say.zip(s.lit.as_ref());
        let starts = parts::starts(&b, &s.text);
        // how opaque letters with a colour of their own are
        let mut alone: Vec<Option<u8>> = vec![None; if s.parts.is_empty() { 0 } else { names.len() }];
        let mut boxes_behind: Vec<(usize, [f32; 4])> = vec![];
        let mut turns: Vec<f32> = way.map_or(vec![], |_| vec![0.0; names.len()]);
        for (i, run) in runs.iter().enumerate() {
            let from = starts.get(run.line_i).copied().unwrap_or(0);
            let now = |start: usize| lit.filter(|(_, l)| l.at.contains(&(from + start))).map(|(say, l)| (say, l.grown));
            let mine = run.glyphs.iter().filter(|g| now(g.start).is_some());
            let (left, right, size) = mine.fold((f32::MAX, f32::MIN, 0.0), |r, g| (r.0.min(g.x), r.1.max(g.x + g.w), g.font_size.max(r.2)));
            if left < right && lit.is_some_and(|(say, _)| say.how == How::Box) {
                // a small word stands on the same line as the large ones
                let top = parts::own_height(run, s).0;
                let top = top + (run.line_y - top) * (1.0 - size / parts::largest(run, size));
                boxes_behind.push((i, [left - size * 0.12, top + size * 0.06, right + size * 0.12, top + size * 1.2]));
            }
            // a long one grows less, or it would close the gaps beside it
            let most = POP.min(size * 0.3 / (right - left).max(1.0));
            for glyph in run.glyphs {
                let n = names.binary_search(&(i, glyph.start)).unwrap_or(0) as u32;
                let say = now(glyph.start).filter(|(say, _)| say.how != How::Box);
                let own = s.own_at(from + glyph.start).color.filter(|_| say.is_none());
                if let Some([.., a]) = own {
                    alone[n as usize] = Some(a);
                }
                let filled = filled.as_ref().filter(|_| say.is_none() && own.is_none() && !self.emoji.contains(&glyph.font_id));
                let [r, g, bl, _] = say.map(|(say, _)| say.color).or(own).unwrap_or(s.color);
                let pop = say.filter(|(say, _)| say.how == How::Pop).map(|(_, grown)| 1.0 + most * f32::from(grown) / 4.0);
                let other = stand_in(&mut self.fonts, s, from + glyph.start, glyph);
                let spot = |g: &LayoutGlyph, (x, y): (f32, f32), k: f32| way.map(|w| w.spot((i, run), g, (g.x * k + x, y), k));
                let on = spot(glyph, (0.0, run.line_y), 1.0);
                turns.get_mut(n as usize).into_iter().zip(on).for_each(|(t, on)| *t = on.turn);
                self.pixels(glyph, (0.0, run.line_y), 1.0, on, Color::rgba(r, g, bl, 255), |x, y, c| {
                    // a word that pops does not make the picture larger, or the others would move
                    (x0, x1) = (x0.min(x), x1.max(x + 1));
                    (y0, y1) = (y0.min(y), y1.max(y + 1));
                    if other.is_none() && pop.is_none() {
                        let c = filled.map_or(c, |f| f.at(x, y, c));
                        dots.push((x, y, c, n));
                    }
                });
                let popped = |k: f32| (glyph, ((left + right) / 2.0 * (1.0 - k), run.line_y + size * 0.3 * (k - 1.0)), k);
                if let Some((one, at, k)) = other.as_ref().map(|g| (g, (0.0, run.line_y), 1.0)).or(pop.map(popped)) {
                    self.pixels(one, at, k, spot(one, at, k), Color::rgba(r, g, bl, 255), |x, y, c| {
                        dots.push((x, y, filled.map_or(c, |f| f.at(x, y, c)), n))
                    });
                }
            }
        }
        if dots.is_empty() {
            return Ok(Letters::none(size));
        }

        if way.is_some() {
            // The middle stays where it is. A straight text goes by letters that are higher than their line, and from there it bends.
            let straight = if s.flow == Flow::Across { 1.0 - s.bend.abs().min(1.0) } else { 0.0 };
            let mid = ((y0 + y1) as f32 / 2.0 * straight).round() as i32;
            let (x, y) = (x1.max(-x0), (y1 - mid).max(mid - y0));
            (x0, y0, x1, y1) = (-x, mid - y, x, mid + y);
        } else if let Some(wide) = s.wide {
            // every line has the room of a letter behind its last one, which must not push it out of the middle
            let behind = (s.letter_gap * size * (s.align.clamp(-1, 1) + 1) as f32 / 2.0).round() as i32;
            (x0, x1) = (x0.min(-behind), x1.max((w as f32 * wide).round() as i32 - behind));
        }
        let outline = s.outline * k;
        let shadow = s.shadow * k;
        // an odd size keeps the middle of the ink on a pixel, so it is not drawn softer
        let long = |ink: i32, canvas: u32| ((ink + pad * 2) + ((ink ^ canvas as i32) & 1)) as usize;
        let (w, h) = (long(x1 - x0, w), long(y1 - y0, h));
        if !self.fits(w as f32, h as f32) && s.size * k > 1.0 {
            return Err((w as f32, h as f32));
        }
        let area = [more as f32, more as f32, (w as i32 - more) as f32, (h as i32 - more) as f32];
        let form = s
            .back
            .filter(|_| !s.behind.is_plain())
            .map(|c| (c, behind(s, &runs, way, rows, area, [x0, x1], [pad - x0, pad - y0], size, outline)));
        let mut places = vec![];
        for (line, run) in runs.iter().enumerate() {
            let from = starts.get(run.line_i).copied().unwrap_or(0);
            let (top, bottom) = parts::own_height(run, s);
            let mut put = |byte: usize, x: f32| {
                let at = |y: f32| {
                    let [x, y] = way.map_or([x, y], |way| way.at(way.along(line, x), y));
                    [(x - x0 as f32 + pad as f32) / w as f32, (y - y0 as f32 + pad as f32) / h as f32]
                };
                places.push(Caret { byte: from + byte, line, along: x, head: at(top), foot: at(bottom) });
            };
            for g in run.glyphs {
                let part = &run.text[g.start..g.end];
                let all = part.chars().count().max(1) as f32;
                for (i, (at, _)) in part.char_indices().enumerate() {
                    let along = i as f32 / all;
                    put(g.start + at, g.x + g.w * if g.level.is_rtl() { 1.0 - along } else { along });
                }
            }
            match run.glyphs.iter().max_by_key(|g| g.end) {
                Some(g) => put(g.end, if g.level.is_rtl() { g.x } else { g.x + g.w }),
                None => put(0, long_line * (s.align.clamp(-1, 1) + 1) as f32 / 2.0),
            }
        }
        places.sort_by_key(|p| (p.line, p.byte));
        places.dedup_by_key(|p| (p.line, p.byte));
        // a long one in bands, all of it at once would take a gigabyte. What is around a band reaches into it
        let around = 2 * pad as usize + 8;
        let band = if w * h <= self.band { h } else { (self.band / w).max(4 * around) };
        // ponytail: past 1000 letters neighbours move together
        let group = names.len() as u32 / 1000 + 1;
        let turns = turns.into_iter().step_by(group as usize).collect();
        let said = back::path(&way.map_or(vec![], |way| said(way, &boxes_behind, size, [pad - x0, pad - y0])));
        let none = vec![[f32::MAX, f32::MAX, f32::MIN, f32::MIN]; if split { names.len().div_ceil(group as usize) } else { 0 }];
        // the pixels of a band, whose letter each is, and where its letters are
        let one = |from: usize| {
            let (mut map, mut boxes) = (vec![], none.clone());
            let to = (from + band).min(h);
            let top = from.saturating_sub(around);
            let high = (to + around).min(h) - top;
            // premultiplied, 0..1
            let mut ink = vec![[0f32; 4]; w * high];
            let mut owner = vec![(u32::MAX, 0u8); if split { w * high } else { 0 }];
            let letters = |x: i32, y: i32| filled.as_ref().map_or(a as f32, |f| f.alpha(x, y));
            // the same as `ink`, of how opaque each letter is
            let mut opaque = vec![0f32; if alone.iter().any(|a| a.is_some()) { w * high } else { 0 }];
            for &(at_x, at_y, c, n) in &dots {
                let (x, y) = (at_x, at_y);
                // far too large when it is left of all or above
                let (x, y) = ((x - x0 + pad) as usize, ((y - y0 + pad) as usize).wrapping_sub(top));
                if x < w && y < high {
                    let a = c.a() as f32 / 255.0;
                    let dot = [c.r() as f32 / 255.0 * a, c.g() as f32 / 255.0 * a, c.b() as f32 / 255.0 * a, a];
                    over(&mut ink[y * w + x], dot);
                    if let Some(p) = opaque.get_mut(y * w + x) {
                        *p = alone[n as usize].map_or_else(|| letters(at_x, at_y), f32::from) * a + *p * (1.0 - a);
                    }
                    if split && c.a() > owner[y * w + x].1 {
                        owner[y * w + x] = (n, c.a());
                    }
                }
            }
            let mut body: Vec<f32> = ink.iter().map(|p| p[3]).collect();
            // from the inside to the outside: the colour of each outline and what it covers with those before it
            let mut rings: Vec<([u8; 4], Vec<f32>)> = vec![];
            if outline + s.dress.outlines() > 0.0 {
                let far = distance(&body, w, high);
                let cover = |wide: f32| far.iter().map(|d| (wide + 0.5 - d).clamp(0.0, 1.0)).collect::<Vec<_>>();
                if outline > 0.0 {
                    body = cover(outline);
                }
                let mut wide = outline;
                for a in s.dress.around.iter().filter(|a| a.on) {
                    if let AroundKind::Outline { wide: more } = a.what {
                        wide += more * k;
                        rings.push((a.color, cover(wide)));
                    }
                }
            }
            let whole = rings.last().map_or(&body, |r| &r.1);

            let mut out = vec![[0f32; 4]; w * high];
            let cover = form.as_ref().map(|(_, path)| back::cover(path, w, top, high));
            if let Some((cover, (c, _))) = cover.as_ref().zip(form.as_ref()).filter(|_| !split) {
                out.iter_mut().zip(cover).for_each(|(p, a)| *p = premultiply(*c, *a as f32 / 255.0));
            } else if let Some(c) = s.back.filter(|_| !split) {
                let more = more as usize;
                for (y, row) in out.chunks_exact_mut(w).enumerate() {
                    if (more..h - more).contains(&(top + y)) {
                        row[more..w - more].fill(premultiply(c, 1.0));
                    }
                }
            }
            if !said.is_empty() {
                let color = s.say.map_or([0; 4], |say| say.color);
                let cover = back::cover(&said, w, top, high);
                out.iter_mut().zip(&cover).for_each(|(p, a)| over(p, premultiply(color, *a as f32 / 255.0)));
            }
            for (_, r) in boxes_behind.iter().filter(|_| way.is_none()) {
                let [l, t, r, b] = [r[0] - x0 as f32, r[1] - y0 as f32, r[2] - x0 as f32, r[3] - y0 as f32].map(|v| v + pad as f32);
                let (t, b) = (t - top as f32, b - top as f32);
                let color = s.say.map_or([0; 4], |say| say.color);
                let round = size * 0.14;
                for y in (t.max(0.0) as usize)..(b.ceil() as usize).min(high) {
                    for x in (l.max(0.0) as usize)..(r.ceil() as usize).min(w) {
                        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                        let dx = (l + round - px).max(px - r + round).max(0.0);
                        let dy = (t + round - py).max(py - b + round).max(0.0);
                        over(&mut out[y * w + x], premultiply(color, (round + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0)));
                    }
                }
            }
            if shadow > 0.0 {
                let soft = blur(whole, w, high, (shadow / 2.0) as usize);
                let d = (shadow * 0.7) as usize;
                for y in d..high {
                    for x in d..w {
                        over(&mut out[y * w + x], [0.0, 0.0, 0.0, soft[(y - d) * w + x - d] * 0.75]);
                    }
                }
            }
            for a in s.dress.around.iter().rev().filter(|a| a.on) {
                below(&mut out, a, whole, (w, high), k);
            }
            for (color, cover) in rings.iter().rev() {
                out.iter_mut().zip(cover).for_each(|(p, c)| over(p, premultiply(*color, *c)));
            }
            // most of a picture is empty, above all inside of a circle
            for (i, p) in out.iter_mut().enumerate().filter(|(i, _)| body[*i] > 0.0 || ink[*i][3] > 0.0) {
                if outline > 0.0 {
                    over(p, premultiply(s.outline_color, body[i]));
                }
                let a = match opaque.get(i) {
                    Some(p) => p / ink[i][3].max(1e-6),
                    None => letters((i % w) as i32 + x0 - pad, (top + i / w) as i32 + y0 - pad),
                };
                over(p, ink[i].map(|v| v * a / 255.0));
            }
            let mine = (from - top) * w..(to - top) * w;
            let mut data = vec![0u8; mine.len() * 4];
            for (to, p) in data.chunks_exact_mut(4).zip(&out[mine.clone()]).filter(|(_, p)| **p != [0.0; 4]) {
                let a = p[3].max(1e-6);
                to.copy_from_slice(&[p[0] / a, p[1] / a, p[2] / a, p[3]].map(|v| (v * 255.0 + 0.5) as u8));
            }
            if split {
                let owner = nearest(owner.into_iter().map(|o| o.0).collect(), w, high);
                for i in mine {
                    let n = owner[i] / group;
                    let behind = cover.as_ref().map_or(0, |c| c[i] as u16 >> 2);
                    map.extend((n as u16 + 1 | behind << LETTER_BITS).to_le_bytes());
                    if out[i][3] > 0.0 {
                        let (x, y, b) = ((i % w) as f32, (top + i / w) as f32, &mut boxes[n as usize]);
                        *b = [b[0].min(x), b[1].min(y), b[2].max(x + 1.0), b[3].max(y + 1.0)];
                    }
                }
            }
            (data, map, boxes)
        };
        let (mut data, mut map, mut boxes) = (vec![], vec![], none.clone());
        let from: Vec<usize> = (0..h).step_by(band).collect();
        // as many at a time as there is memory for
        for some in from.chunks(std::thread::available_parallelism().map_or(1, |n| n.get()).min(4)) {
            let made: Vec<_> = match some {
                [from] => vec![one(*from)],
                _ => std::thread::scope(|all| {
                    let hands: Vec<_> = some.iter().map(|from| all.spawn(|| one(*from))).collect();
                    hands.into_iter().map(|h| h.join().expect("it does the same as without threads")).collect()
                }),
            };
            for (pixels, letters, places) in made {
                if h > band {
                    data.reserve_exact((w * h * if split { 6 } else { 4 }).saturating_sub(data.len()));
                }
                if data.is_empty() {
                    data = pixels
                } else {
                    data.extend(pixels)
                }
                map.extend(letters);
                boxes.iter_mut().zip(places).for_each(|(b, p)| *b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[2]), b[3].max(p[3])]);
            }
        }
        data.extend(map);
        boxes.iter_mut().for_each(|b| *b = [b[0] / w as f32, b[1] / h as f32, b[2] / w as f32, b[3] / h as f32]);
        let lines: Vec<usize> = runs.iter().map(|r| starts.get(r.line_i).copied().unwrap_or(0)).collect();
        names.iter_mut().for_each(|n| n.1 += lines[n.0]);
        Ok(Letters { frame: Frame { w: w as u32, h: h as u32, rgba: true, data }, boxes, turns, size, places, names })
    }
}

/// the largest letters a text can have, its own size is `size`
fn largest(s: &TextStyle, size: f32) -> f32 {
    s.parts.iter().filter_map(|p| p.own.size).fold(size, |most, k| most.max(size * k))
}

/// How many pixels the text picture goes on around its letters, and how many are outside its background.
pub fn room_around(s: &TextStyle, h: f32) -> (i32, i32) {
    let k = h / 1080.0;
    let size = (s.size * k).max(1.0);
    let largest = largest(s, size);
    let more = if s.say.is_some() { (largest * 0.4).ceil() as i32 } else { 0 } + (s.dress.room() * k).ceil() as i32;
    // the usual box goes by the usual letters
    let back = if s.back.is_none() { 0.0 } else { back::reach(&s.behind) * if s.behind.is_plain() { size } else { largest } };
    ((s.outline * k + s.shadow * k * 2.0 + back).ceil() as i32 + 2 + more, more)
}

/// The form behind the letters. `area` is the box around all of them with its room, `ink` where they begin and end, `by` how far
/// all of it is moved in the picture, and `edge` how wide their outline is.
#[allow(clippy::too_many_arguments)]
fn behind(
    s: &TextStyle,
    runs: &[LayoutRun],
    way: Option<&Way>,
    rows: &[Span],
    area: [f32; 4],
    ink: [i32; 2],
    by: [i32; 2],
    size: f32,
    edge: f32,
) -> Vec<Command> {
    if matches!(s.behind.form, BackForm::Box | BackForm::Bubble) {
        return back::path(&back::whole(&s.behind, area, largest(s, size)));
    }
    let row = |(line, r): (usize, &LayoutRun)| {
        let seen = r.glyphs.iter().filter(|g| g.w > 0.0 && !r.text[g.start..g.end].trim().is_empty());
        let (left, right, size) = seen.fold((f32::MAX, f32::MIN, 0f32), |x, g| (x.0.min(g.x), x.1.max(g.x + g.w), x.2.max(g.font_size)));
        let (left, right) = match way {
            Some(way) => {
                let row = rows.binary_search_by_key(&line, |r| r.line).ok().map(|i| rows[i])?;
                (way.along(line, row.left), way.along(line, row.right))
            }
            None => (left.max(ink[0] as f32), right.min(ink[1] as f32)),
        };
        (left < right).then(|| back::Row { left: left - edge, right: right + edge, base: r.line_y, size })
    };
    let all = back::lines(&s.behind, &runs.iter().enumerate().filter_map(row).collect::<Vec<_>>());
    back::path(&placed(way, all, size, by))
}

/// The box behind the word that is said, for a text that is not in straight lines.
fn said(way: &Way, boxes: &[(usize, [f32; 4])], size: f32, by: [i32; 2]) -> Vec<Vec<[f32; 2]>> {
    let one = |(line, [l, t, r, b]): &(usize, [f32; 4])| {
        let (l, r) = (way.along(*line, *l), way.along(*line, *r));
        back::rounded(&[[l, *t], [r, *t], [r, *b], [l, *b]], size * 0.14)
    };
    placed(Some(way), boxes.iter().map(one).collect(), size, by)
}

/// outlines in lines as they are in the picture
fn placed(way: Option<&Way>, all: Vec<Vec<[f32; 2]>>, size: f32, by: [i32; 2]) -> Vec<Vec<[f32; 2]>> {
    let mut all: Vec<_> = all.into_iter().map(|p| way.map_or_else(|| p.clone(), |way| way.bent(&p, size))).collect();
    all.iter_mut().flatten().for_each(|p| *p = [p[0] + by[0] as f32, p[1] + by[1] as f32]);
    all
}

/// One of the shadows and lights below the outlines, of what covers `body`.
fn below(out: &mut [[f32; 4]], a: &Around, body: &[f32], (w, h): (usize, usize), k: f32) {
    let (soft, [dx, dy], strength) = match a.what {
        AroundKind::Outline { .. } => return,
        AroundKind::Shadow { soft, far, angle } => {
            let (sin, cos) = angle.to_radians().sin_cos();
            (soft / 2.0, [cos, sin].map(|v| (v * far * k).round() as isize), 1.0)
        }
        // three times this is as far as it goes
        AroundKind::Glow { size, strength } => (size / 3.0, [0, 0], strength),
    };
    let soft = blur(body, w, h, (soft * k) as usize);
    for y in 0..h as isize {
        for x in 0..w as isize {
            let (fx, fy) = (x - dx, y - dy);
            if (0..w as isize).contains(&fx) && (0..h as isize).contains(&fy) {
                let light = (soft[fy as usize * w + fx as usize] * strength).min(1.0);
                over(&mut out[y as usize * w + x as usize], premultiply(a.color, light));
            }
        }
    }
}

/// The gradient or the picture in the letters, over the box they stand in. It goes by the lines and not by the ink, so it stays
/// where it is while somebody types.
struct Filled<'a> {
    /// left, top, width, height
    area: [f32; 4],
    from: [u8; 4],
    how: Paint<'a>,
}
enum Paint<'a> {
    Gradient { to: [u8; 4], way: [f32; 2] },
    Picture(&'a Picture),
}

impl Filled<'_> {
    fn new<'a>(s: &'a TextStyle, runs: &[LayoutRun], way: Option<&Way>, size: f32) -> Option<Filled<'a>> {
        let how = match &s.dress.fill {
            Fill::Plain => return None,
            Fill::Gradient { to, angle } => Paint::Gradient { to: *to, way: [angle.to_radians().cos(), angle.to_radians().sin()] },
            Fill::Picture(p) => Paint::Picture(p.picture.as_ref()?),
        };
        let glyphs = runs.iter().flat_map(|r| r.glyphs).filter(|g| g.w > 0.0);
        let (left, right) = glyphs.fold((f32::MAX, f32::MIN), |r, g| (r.0.min(g.x), r.1.max(g.x + g.w)));
        let own = |r: &LayoutRun| {
            let size = parts::largest(r, size);
            (r.line_y - size * 0.75, r.line_y + size * 0.05)
        };
        if let Some(way) = way {
            let row = |(line, r): (usize, &LayoutRun)| {
                let ends = r.glyphs.iter().filter(|g| g.w > 0.0).fold((f32::MAX, f32::MIN), |r, g| (r.0.min(g.x), r.1.max(g.x + g.w)));
                Span { line, left: ends.0, right: ends.1, top: own(r).0, bottom: own(r).1 }
            };
            let rows: Vec<Span> = runs.iter().enumerate().map(row).filter(|r| r.left < r.right).collect();
            let [l, t, r, b] = way.around(&rows);
            return Some(Filled { area: [l, t, (r - l).max(1.0), (b - t).max(1.0)], from: s.color, how });
        }
        let (top, bottom) = runs.iter().map(own).fold((f32::MAX, f32::MIN), |r, (top, bottom)| (r.0.min(top), r.1.max(bottom)));
        Some(Filled { area: [left, top, (right - left).max(1.0), (bottom - top).max(1.0)], from: s.color, how })
    }

    /// how far a pixel is on the way from the first to the second colour, whose ends touch the box
    fn along(&self, x: i32, y: i32, [dx, dy]: [f32; 2]) -> f32 {
        let [l, t, w, h] = self.area;
        let (x, y) = (x as f32 + 0.5 - l - w / 2.0, y as f32 + 0.5 - t - h / 2.0);
        ((x * dx + y * dy) / (w * dx.abs() + h * dy.abs()) + 0.5).clamp(0.0, 1.0)
    }

    fn at(&self, x: i32, y: i32, c: Color) -> Color {
        let [r, g, b] = match &self.how {
            Paint::Gradient { to, way } => {
                let x = self.along(x, y, *way);
                [0, 1, 2].map(|i| (self.from[i] as f32 * (1.0 - x) + to[i] as f32 * x).round() as u8)
            }
            Paint::Picture(p) => {
                // the picture covers the box
                let [l, t, w, h] = self.area;
                let one = (p.w as f32 / w).min(p.h as f32 / h);
                let at = |v: f32, long: usize| v * one + long as f32 / 2.0;
                pixel(p, at(x as f32 + 0.5 - l - w / 2.0, p.w), at(y as f32 + 0.5 - t - h / 2.0, p.h), one)
            }
        };
        Color::rgba(r, g, b, c.a())
    }

    fn alpha(&self, x: i32, y: i32) -> f32 {
        match &self.how {
            Paint::Gradient { to, way } => {
                let x = self.along(x, y, *way);
                self.from[3] as f32 * (1.0 - x) + to[3] as f32 * x
            }
            Paint::Picture(_) => self.from[3] as f32,
        }
    }
}

/// The mean of a square of a picture with sides of `wide`, at least of one pixel.
fn pixel(p: &Picture, x: f32, y: f32, wide: f32) -> [u8; 3] {
    let wide = wide.max(1.0);
    let span = |v: f32, long: usize| {
        let from = (v - wide / 2.0).max(0.0).min(long as f32 - 1.0);
        let to = (v + wide / 2.0).clamp(from + 1e-3, long as f32);
        (from, to, from as usize..(to.ceil() as usize).min(long))
    };
    let ((x0, x1, columns), (y0, y1, rows)) = (span(x, p.w), span(y, p.h));
    let part = |i: usize, from: f32, to: f32| (to.min(i as f32 + 1.0) - from.max(i as f32)).max(0.0);
    let (mut sum, mut all) = ([0.0; 3], 0.0);
    for row in rows {
        for column in columns.clone() {
            let k = part(row, y0, y1) * part(column, x0, x1);
            let at = (row * p.w + column) * 3;
            (0..3).for_each(|i| sum[i] += p.rgb[at + i] as f32 * k);
            all += k;
        }
    }
    sum.map(|v| (v / all.max(1e-6)).round() as u8)
}

/// give every pixel the letter closest to it, two passes are close enough to the true distance
fn nearest(owner: Vec<u32>, w: usize, h: usize) -> Vec<u32> {
    const NONE: u32 = u32::MAX;
    let mut from: Vec<u32> = owner.iter().enumerate().map(|(i, o)| if *o == NONE { NONE } else { i as u32 }).collect();
    let far = |i: usize, s: u32| {
        let s = s as usize;
        (i % w).abs_diff(s % w).pow(2) + (i / w).abs_diff(s / w).pow(2)
    };
    let mut look = |i: usize, dx: isize, dy: isize| {
        let (x, y) = ((i % w) as isize + dx, (i / w) as isize + dy);
        if x < 0 || y < 0 || x >= w as isize || y >= h as isize {
            return;
        }
        let s = from[y as usize * w + x as usize];
        if s != NONE && (from[i] == NONE || far(i, s) < far(i, from[i])) {
            from[i] = s;
        }
    };
    for i in 0..w * h {
        [(-1, 0), (-1, -1), (0, -1), (1, -1)].into_iter().for_each(|(x, y)| look(i, x, y));
    }
    for i in (0..w * h).rev() {
        [(1, 0), (1, 1), (0, 1), (-1, 1)].into_iter().for_each(|(x, y)| look(i, x, y));
    }
    from.into_iter().map(|s| owner.get(s as usize).copied().unwrap_or(0)).collect()
}

fn premultiply(c: [u8; 4], k: f32) -> [f32; 4] {
    let a = c[3] as f32 / 255.0 * k;
    [c[0] as f32 / 255.0 * a, c[1] as f32 / 255.0 * a, c[2] as f32 / 255.0 * a, a]
}

fn over(under: &mut [f32; 4], top: [f32; 4]) {
    for i in 0..4 {
        under[i] = top[i] + under[i] * (1.0 - top[3]);
    }
}

/// distance of every pixel to the letters (Felzenszwalb and Huttenlocher)
fn distance(cover: &[f32], w: usize, h: usize) -> Vec<f32> {
    let far = 1e10f32;
    let mut d: Vec<f32> = cover.iter().map(|a| if *a <= 0.0 { far } else { (1.0 - a).powi(2) }).collect();
    let (mut v, mut z) = (vec![0usize; w.max(h)], vec![0f32; w.max(h) + 1]);
    let mut line = |f: &[f32], out: &mut Vec<f32>| {
        let n = f.len();
        let mut k = 0;
        (z[0], z[1]) = (-far, far);
        for q in 1..n {
            loop {
                let p = v[k];
                // the squares of a long text have no room for a fraction in 32 bits
                let s = ((f[q] as f64 + (q * q) as f64 - f[p] as f64 - (p * p) as f64) / (2 * (q - p)) as f64) as f32;
                if s <= z[k] && k > 0 {
                    k -= 1;
                    continue;
                }
                k += 1;
                (v[k], z[k], z[k + 1]) = (q, s, far);
                break;
            }
        }
        k = 0;
        out.clear();
        for q in 0..n {
            while z[k + 1] < q as f32 {
                k += 1;
            }
            out.push((q as f32 - v[k] as f32).powi(2) + f[v[k]]);
        }
    };
    let mut out = vec![];
    for y in 0..h {
        line(&d[y * w..][..w], &mut out);
        d[y * w..][..w].copy_from_slice(&out);
    }
    // a few columns at a time, those beside each other lie in memory together
    let mut some = vec![0f32; 16 * h];
    for x in (0..w).step_by(16) {
        let n = 16.min(w - x);
        for y in 0..h {
            (0..n).for_each(|i| some[i * h + y] = d[y * w + x + i]);
        }
        for col in some.chunks_exact_mut(h).take(n) {
            line(col, &mut out);
            col.copy_from_slice(&out);
        }
        for y in 0..h {
            (0..n).for_each(|i| d[y * w + x + i] = some[i * h + y]);
        }
    }
    d.into_iter().map(f32::sqrt).collect()
}

/// three box blurs look like a gaussian
fn blur(src: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut a = src.to_vec();
    if r == 0 {
        return a;
    }
    let part = (2 * r + 1) as f32;
    let mut b = vec![0.0; a.len()];
    for _ in 0..3 {
        for (line, to) in a.chunks_exact(w).zip(b.chunks_exact_mut(w)) {
            let mut sum: f32 = line[..r.min(w)].iter().sum();
            for i in 0..w {
                sum += if i + r < w { line[i + r] } else { 0.0 };
                sum -= if i > r { line[i - r - 1] } else { 0.0 };
                to[i] = sum / part;
            }
        }
        // all columns at once, row by row
        let mut sums = vec![0f32; w];
        let row = |y: usize| &b[y * w..][..w];
        (0..r.min(h)).for_each(|y| sums.iter_mut().zip(row(y)).for_each(|(s, v)| *s += v));
        for (y, to) in a.chunks_exact_mut(w).enumerate() {
            if y + r < h {
                sums.iter_mut().zip(row(y + r)).for_each(|(s, v)| *s += v);
            }
            if y > r {
                sums.iter_mut().zip(row(y - r - 1)).for_each(|(s, v)| *s -= v);
            }
            to.iter_mut().zip(&sums).for_each(|(to, s)| *to = s / part);
        }
    }
    a
}

#[cfg(test)]
mod letter_tests {
    use super::*;
    use crate::model::{Emoji, emoji};

    /// `ROUNDS=20000` looks for longer.
    #[test]
    fn a_damaged_font_draws_something_or_nothing() {
        let whole = crate::model::font_file::tests::font("Broken", 0);
        let rounds = std::env::var("ROUNDS").ok().and_then(|r| r.parse().ok()).unwrap_or(150);
        let mut seed = 1u32;
        let mut dice = |most: usize| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as usize % most
        };
        let (mut read, mut most) = (0, 0);
        for _ in 0..rounds {
            let mut b = whole.clone();
            for _ in 0..1 + dice(40) {
                let at = if dice(3) == 0 { dice(300) } else { dice(b.len()) };
                b[at] = [0, 255, 127, dice(256) as u8][dice(4)];
            }
            b.truncate(if dice(5) == 0 { dice(b.len()) } else { b.len() });
            let Ok(font) = crate::model::read_font(b) else { continue };
            read += 1;
            let mut t = Text::default();
            t.own = t.fonts.db_mut().load_font_source(Source::Binary(font.bytes)).to_vec();
            let start = std::time::Instant::now();
            for size in [30.0, 300.0] {
                let s = TextStyle { text: "Abg fi 012\n\u{416}\u{e4}".into(), font: font.names[0].clone(), size, ..Default::default() };
                let f = t.draw(&s, 640, 360);
                most = most.max(f.w * f.h);
            }
            assert!(start.elapsed().as_secs() < 20, "it holds up the window");
        }
        println!("{read} of {rounds} were read, the largest picture had {most} pixels");
        assert!(read > rounds / 10);
    }

    #[test]
    fn a_letter_as_large_as_a_house_is_left_out() {
        let mut b = crate::model::font_file::tests::font("Houses", 0);
        // 16 units for the size of a letter that has a thousand
        let head = (12..).step_by(16).find(|t| &b[*t..t + 4] == b"head").unwrap();
        let at = u32::from_be_bytes(b[head + 8..head + 12].try_into().unwrap()) as usize;
        b[at + 18..at + 20].copy_from_slice(&[0, 16]);
        let mut t = Text::default();
        t.own = t.fonts.db_mut().load_font_source(Source::Binary(Arc::new(b))).to_vec();
        assert_eq!(t.own.len(), 1);
        let s = |font: &str| TextStyle { text: "W".into(), font: font.into(), size: 500.0, ..Default::default() };
        assert_eq!(t.draw(&s("Houses"), 1920, 1080).data, t.draw(&s(""), 1920, 1080).data, "the usual font stands in");
        let key = |id| CacheKey::new(id, 58, 100.0, (0.0, 0.0), Weight(300), cosmic_text::CacheKeyFlags::empty()).0;
        assert!(!t.sane(key(t.own[0])));
        let b = crate::model::font_file::tests::font("Houses", 0);
        t.own = t.fonts.db_mut().load_font_source(Source::Binary(Arc::new(b))).to_vec();
        assert!(t.sane(key(t.own[0])));
    }

    #[test]
    fn a_font_with_one_weight_is_used_for_bold_too() {
        let mut t = Text::default();
        let b = crate::model::font_file::tests::font("Lonely", 0);
        t.own = t.fonts.db_mut().load_font_source(Source::Binary(Arc::new(b))).to_vec();
        let mut wide = |font: &str, bold: bool| {
            let s = TextStyle { text: "Wavy 1 \u{1f525}".into(), font: font.into(), bold, ..Default::default() };
            t.draw(&s, 1920, 1080)
        };
        let (thin, bold, other) = (wide("Lonely", false), wide("Lonely", true), wide("", true));
        assert_eq!(thin.data, bold.data);
        assert!(thin.data != other.data, "{} and {} wide", thin.w, other.w);
        let flames = |f: &Frame| f.data.chunks(4).filter(|p| p[3] > 250 && p[0] > 200 && p[2] < 90).count();
        assert!(flames(&thin) > 100 && flames(&other) > 100, "and the emoji are still ours");
    }

    #[test]
    fn a_text_wears_all_of_it_in_order() {
        use crate::model::{Dress, FillPicture};
        let mut t = Text::default();
        let plain = TextStyle { text: "HH".into(), size: 300.0, ..Default::default() };
        let of = |dress: Dress| TextStyle { dress, ..plain.clone() };
        let is = |p: &[u8], c: [u8; 4]| p.iter().zip(c).all(|(a, b)| a.abs_diff(b) < 4);
        let mut draw = |s: &TextStyle| t.draw(s, 1920, 1080);
        let base = draw(&plain);
        // the colours from the left edge to the first letter, in the middle of its height
        let row = |f: &Frame| -> Vec<Vec<u8>> {
            let y = f.h as usize / 2 * f.w as usize * 4;
            f.data[y..y + f.w as usize * 4].chunks(4).map(<[u8]>::to_vec).collect()
        };
        let (red, green, blue) = ([255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]);
        let ring = |wide: f32, color: [u8; 4]| Around { on: true, color, what: AroundKind::Outline { wide } };
        let count = |f: &Frame, c: [u8; 4]| row(f).iter().take_while(|p| !is(p, [255; 4])).filter(|p| is(p, c)).count() as i32;
        let two = draw(&of(Dress { around: vec![ring(10.0, red), ring(20.0, green)], ..Default::default() }));
        assert!((count(&two, red) - 10).abs() < 3 && (count(&two, green) - 20).abs() < 3, "{:?}", row(&two));
        let at = |c| row(&two).iter().position(|p| is(p, c)).unwrap();
        assert!(at(green) < at(red), "the second one is outside");
        let off = Around { on: false, ..ring(20.0, green) };
        assert_eq!(count(&draw(&of(Dress { around: vec![ring(10.0, red), off], ..Default::default() })), green), 0);

        // a glow and a shadow lie below, and the letters stay where they were
        let what = AroundKind::Shadow { soft: 0.0, far: 40.0, angle: 180.0 };
        let shade = draw(&of(Dress { around: vec![Around { on: true, color: blue, what }], ..Default::default() }));
        assert!((count(&shade, blue) - 40).abs() < 3);
        let glow = draw(&of(Dress { around: vec![Around { color: red, ..Around::GLOW }], ..Default::default() }));
        let light: Vec<u8> = row(&glow).iter().take_while(|p| !is(p, [255; 4])).map(|p| p[3]).collect();
        assert!(light[0] < 3 && light.is_sorted() && light[light.len() - 2] > 150, "{light:?}");
        let ink = |f: &Frame| f.data.chunks(4).filter(|p| is(p, [255; 4])).count();
        assert_eq!((ink(&two), ink(&shade), ink(&glow)), (ink(&base), ink(&base), ink(&base)));

        let gradient = |angle| Fill::Gradient { to: blue, angle };
        let s = of(Dress { fill: gradient(0.0), around: vec![] });
        let f = draw(&TextStyle { color: red, ..s.clone() });
        let solid: Vec<Vec<u8>> = row(&f).into_iter().filter(|p| p[3] == 255).collect();
        let (first, last) = (&solid[0], &solid[solid.len() - 1]);
        assert!(first[0] > 230 && first[2] < 25 && last[2] > 230 && last[0] < 25, "{first:?} {last:?}");
        assert_eq!((f.w, f.h), (base.w, base.h));
        // half of it is clear at the end
        let f =
            draw(&TextStyle { color: red, dress: Dress { fill: Fill::Gradient { to: [255, 0, 0, 0], angle: 0.0 }, around: vec![] }, ..s });
        assert!(row(&f).iter().rfind(|p| p[3] > 0).unwrap()[3] < 40);

        let pic = Picture::from_jpeg(crate::model::dress_jpeg([20, 200, 90], 64)).unwrap();
        let fill = Fill::Picture(FillPicture::from(Arc::new(pic)));
        let f = draw(&of(Dress { fill, around: vec![ring(6.0, red)] }));
        assert!(row(&f).iter().filter(|p| is(p, [20, 200, 90, 255])).count() > 40 && count(&f, red) > 0);
    }

    #[test]
    fn figures_are_letters_and_no_emoji() {
        let mut t = Text::default();
        for font in ["", "a font nobody has"] {
            for text in ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "#", "*"] {
                let f =
                    t.draw(&TextStyle { text: text.into(), font: font.into(), size: 100.0, shadow: 0.0, ..Default::default() }, 1920, 1080);
                assert!(f.data.chunks(4).filter(|p| p[3] > 127).count() > 100, "{text} in {font:?}");
            }
        }
        let wide = |t: &mut Text, text: &str| {
            let f =
                t.draw(&TextStyle { text: text.into(), size: 100.0, shadow: 0.0, color: [0, 0, 0, 255], ..Default::default() }, 1920, 1080);
            (f.w, f.data.chunks(4).filter(|p| p[3] > 200 && p[..3].iter().any(|v| *v > 40)).count())
        };
        for sign in ["1\u{fe0f}\u{20e3}", "👨\u{200d}👩\u{200d}👧", "👋🏽", "🇩🇪"] {
            let (alone, with) = (wide(&mut t, sign), wide(&mut t, &format!("{sign}7")));
            assert!(
                alone.1 > 500 && with.1.abs_diff(alone.1) < 100 && (alone.0 + 30..alone.0 + 90).contains(&with.0),
                "{sign}: {alone:?} {with:?}"
            );
        }
        assert_eq!(wide(&mut t, "© 2026").1, 0);
    }

    #[test]
    fn the_word_that_is_said_stands_out_and_nothing_moves() {
        use crate::model::{How, Lit, Say};
        let mut t = Text::default();
        let text = "one two\nthree four";
        let red = [250, 10, 10, 255];
        let mut draw = |how: Option<How>, word: Option<&str>| {
            let at = word.map(|w| text.find(w).unwrap()..text.find(w).unwrap() + w.len());
            let say = how.map(|how| Say { how, color: red });
            t.draw(&TextStyle { text: text.into(), say, lit: at.map(|at| Lit { at, grown: 4 }), ..Default::default() }, 1920, 1080)
        };
        let is = |f: &Frame, c: [u8; 4]| -> Vec<(i32, i32)> {
            let near = |p: &[u8]| p[3] > 200 && p.iter().zip(c).all(|(a, b)| a.abs_diff(b) < 6);
            let all = f.data.chunks(4).enumerate().filter(|(_, p)| near(p));
            all.map(|(i, _)| (i as i32 % f.w as i32 - f.w as i32 / 2, i as i32 / f.w as i32 - f.h as i32 / 2)).collect()
        };
        let plain = is(&draw(None, None), [255; 4]);
        for how in [How::Colour, How::Box, How::Pop] {
            let quiet = draw(Some(how), None);
            assert_eq!(is(&quiet, [255; 4]), plain, "{how:?}: until somebody speaks it is as before");
            let mut found = vec![];
            for word in ["one", "two", "three", "four"] {
                let f = draw(Some(how), Some(word));
                assert_eq!((f.w, f.h), (quiet.w, quiet.h), "{how:?} {word}");
                let (lit, rest) = (is(&f, red), is(&f, [255; 4]));
                assert!(lit.len() > 400, "{how:?} {word}: {}", lit.len());
                let gone = plain.iter().filter(|p| !rest.contains(p)).count();
                let share = gone as f32 / plain.len() as f32;
                assert!(if how == How::Box { share == 0.0 } else { (0.1..0.45).contains(&share) }, "{how:?} {word}: {share}");
                let middle = lit.iter().map(|p| p.0 as f32).sum::<f32>() / lit.len() as f32;
                let row = lit.iter().map(|p| p.1 as f32).sum::<f32>() / lit.len() as f32;
                found.push((middle, row, lit.len()));
            }
            assert!(found[0].0 < found[1].0 && found[2].0 < found[3].0, "left to right: {found:?}");
            assert!(found[1].1 < 0.0 && found[2].1 > 0.0, "and the second line below the first: {found:?}");
        }
        let mut count = |how| is(&draw(Some(how), Some("three")), red).len() as f32;
        let more = count(How::Pop) / count(How::Colour);
        assert!((1.12..1.45).contains(&more), "{more}");
        let text = "a photographically b";
        let long = Lit { at: 2..18, grown: 4 };
        let say = Some(Say { how: How::Pop, color: red });
        let f = t.draw(&TextStyle { text: text.into(), say, lit: Some(long), ..Default::default() }, 1920, 1080);
        let column = |x: u32, c: [u8; 3]| {
            (0..f.h)
                .any(|y| f.data[((y * f.w + x) * 4) as usize..][..4].iter().zip(c.iter().chain(&[255])).all(|(a, b)| a.abs_diff(*b) < 60))
        };
        let (lit, rest): (Vec<u32>, Vec<u32>) =
            ((0..f.w).filter(|x| column(*x, [250, 10, 10])).collect(), (0..f.w).filter(|x| column(*x, [255; 3])).collect());
        let (left, right) = (rest.iter().filter(|x| **x < lit[0]).max().unwrap(), rest.iter().find(|x| **x > lit[lit.len() - 1]).unwrap());
        assert!(lit[0] - left > 8 && right - lit[lit.len() - 1] > 8, "{left} {} {} {right}", lit[0], lit[lit.len() - 1]);
    }

    /// A long text is painted in bands, and looks as if it was not.
    #[test]
    fn bands_are_not_seen() {
        let say = Some(crate::model::Say { how: How::Box, color: [200, 40, 40, 255] });
        let lines: Vec<String> = (0..60).map(|i| format!("Somebody {i} as an extra")).collect();
        let text = lines.join("\n");
        let lit = text.find("30").map(|at| crate::model::Lit { at: at - 9..at + 2, grown: 4 });
        let s = TextStyle { text, size: 40.0, outline: 6.0, shadow: 12.0, back: Some([10, 20, 60, 120]), say, lit, ..Default::default() };
        let (mut one, mut many) = (Text::default(), Text::default());
        (one.band, many.band) = (usize::MAX, 200_000);
        let (a, b) = (one.draw(&s, 1920, 1080), many.draw(&s, 1920, 1080));
        assert!((a.w, a.h) == (b.w, b.h) && a.h > 2800, "{} x {}", a.w, a.h);
        let off = a.data.iter().zip(&b.data).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(off <= 1, "{off}");
        // what rounding leaves of a shadow makes boxes larger, and nobody sees it
        let s = TextStyle { shadow: 0.0, ..s };
        let (a, b) = (one.letters(&s, 1920, 1080), many.letters(&s, 1920, 1080));
        let size = [a.frame.w, a.frame.h, a.frame.w, a.frame.h].map(|x| x as f32);
        let apart = |(a, b): (&[f32; 4], &[f32; 4])| (0..4).map(|i| (a[i] - b[i]).abs() * size[i]).fold(0.0, f32::max);
        let apart = a.boxes.iter().zip(&b.boxes).map(apart).fold(0.0, f32::max);
        // the letter of a pixel only counts where there is ink
        let rgba = a.frame.w as usize * a.frame.h as usize * 4;
        let letter = |l: &Letters, i: usize| [l.frame.data[rgba + i * 2], l.frame.data[rgba + i * 2 + 1]];
        let ink: Vec<usize> = (0..rgba / 4).filter(|i| a.frame.data[i * 4 + 3] > 0).collect();
        let others = ink.iter().filter(|i| letter(&a, **i) != letter(&b, **i)).count();
        println!("{} boxes, {apart:.1} pixels apart, {others} of {} pixels belong to another letter", a.boxes.len(), ink.len());
        assert!(a.boxes.len() == b.boxes.len() && a.boxes.len() > 600 && apart < 4.0 && others < ink.len() / 1000);
        // far too much text is drawn smaller, and all of it
        let s = TextStyle { text: "A line of a very long story\n".repeat(6000), size: 96.0, ..Default::default() };
        let (f, k) = many.fitting(&s, 1920, 1080);
        println!("{} x {}, {k:.2} of its size", f.w, f.h);
        assert!(k < 0.8 && f.h > 40_000 && many.fits(f.w as f32, f.h as f32));
        let last = &f.data[(f.h as usize - 200) * f.w as usize * 4..];
        assert!(last.chunks(4).any(|p| p[3] > 200), "the last line is there");
    }

    #[test]
    fn every_emoji_has_a_picture() {
        let mut t = Text::default();
        let mut count = 0;
        for e in emoji() {
            let f = t.draw(&TextStyle { size: 64.0, ..Emoji::style(e.sign) }, 1080, 1080);
            let seen = f.data.chunks(4).filter(|p| p[3] > 127).count();
            assert!(f.w < 110 && seen > 250, "{} {}: {} wide, {seen} pixels", e.sign, e.name, f.w);
            count += 1;
        }
        assert!(count > 1800, "{count}");
        let f = t.draw(&TextStyle { text: "ab \u{1f525}".into(), ..Default::default() }, 1080, 1080);
        assert!(f.data.chunks(4).filter(|p| p[3] > 250 && p[0] > 200 && p[2] < 90).count() > 100);
    }

    #[test]
    fn the_cursor_has_a_place_before_every_letter() {
        let mut t = Text::default();
        let style = |text: &str, align: i8| TextStyle { text: text.into(), align, ..Default::default() };
        let of = |t: &mut Text, s: &TextStyle| t.places(s, 960, 540).into_iter().map(|p| (p.byte, p.line)).collect::<Vec<_>>();
        assert_eq!(of(&mut t, &style("ab\n\nж!", 0)), [(0, 0), (1, 0), (2, 0), (3, 1), (4, 2), (6, 2), (7, 2)]);
        assert_eq!(of(&mut t, &style("ab\n", 0)).last(), Some(&(3, 1)), "the empty line at the end");
        // letters that are drawn as one, and a line that is too long
        assert_eq!(of(&mut t, &style("office", 0)).len(), 7);
        let long = "word ".repeat(30);
        let places = t.places(&style(&long, -1), 960, 540);
        assert!(places.last().unwrap().line > 1 && places.iter().all(|p| p.head[1] < p.foot[1]));
        for s in [style("abc", -1), style("abc", 1)] {
            let p = t.places(&s, 960, 540);
            assert!(p.windows(2).all(|p| p[0].head[0] < p[1].head[0]) && p[0].head[0] >= 0.0 && p[3].head[0] < 1.05, "{p:?}");
        }
    }
}
