//! Words with a font, a weight and a size of their own inside a text. Their colours are looked up while the letters are painted.
use super::{Text, bare};
use crate::model::{EMOJI, Flow, Own, TextStyle};
use crate::render::letters::figures;
use cosmic_text::{Attrs, AttrsList, Buffer, Family, FeatureTag, FontFeatures, LayoutGlyph, LayoutRun, Metrics, Style};
use std::collections::BTreeSet;
use std::ops::Range;

type Piece<'a> = (Range<usize>, Attrs<'a>, &'a Own);

pub(super) fn metrics(s: &TextStyle, size: f32) -> Metrics {
    Metrics::new(size, size * 1.2 * s.line_gap)
}

/// no letters that are drawn as one, and in columns those that a font has for them
fn single(s: &TextStyle) -> FontFeatures {
    let mut all = figures(s);
    all.disable(FeatureTag::STANDARD_LIGATURES).disable(FeatureTag::CONTEXTUAL_LIGATURES);
    if s.flow == Flow::Down {
        all.enable(FeatureTag::new(b"vert"));
    }
    all
}

pub(super) fn spaced<'a>(s: &TextStyle, attrs: Attrs<'a>) -> Attrs<'a> {
    if s.letter_gap == 0.0 {
        return attrs.font_features(if s.flow == Flow::Down { single(s) } else { figures(s) });
    }
    attrs.letter_spacing(s.letter_gap).font_features(single(s))
}

/// Top and bottom of the letters of a line. The room between lines is not theirs.
pub(super) fn own_height(run: &LayoutRun, s: &TextStyle) -> (f32, f32) {
    let high = run.line_height / s.line_gap;
    let top = run.line_top + (run.line_height - high) / 2.0;
    (top, top + high)
}

/// how large the largest letter of a line is
pub(super) fn largest(run: &LayoutRun, size: f32) -> f32 {
    run.glyphs.iter().map(|g| g.font_size).reduce(f32::max).unwrap_or(size)
}

/// Where each line begins in the text.
pub(super) fn starts(b: &Buffer, text: &str) -> Vec<usize> {
    let ends = b.lines.iter().scan(0, |at, l| {
        *at += l.text().len();
        // a line of `set_rich_text` does not know how it ended
        let rest = text.get(*at..).unwrap_or("");
        let two = rest.starts_with("\r\n") || rest.starts_with("\n\r");
        *at += if two { 2 } else { rest.chars().next().map_or(0, char::len_utf8) };
        Some(*at)
    });
    std::iter::once(0).chain(ends).collect()
}

impl Text {
    /// Gives each part its own letters, in a buffer that has the text already.
    pub(super) fn put_parts(&mut self, b: &mut Buffer, s: &TextStyle, size: f32) {
        let mut pieces: Vec<Piece> = vec![];
        for (at, own) in s.pieces() {
            let font = own.font.as_ref().unwrap_or(&s.font);
            let attrs = self.of_part(s, own, if font.is_empty() { Family::SansSerif } else { Family::Name(font) }, size);
            // a word that only has another colour stays joined to its neighbours, or they would move
            match pieces.last_mut().filter(|p| p.1 == attrs) {
                Some(p) => p.0.end = at.end,
                None => pieces.push((at, attrs, own)),
            }
        }
        lay(b, &pieces);
        b.shape_until_scroll(&mut self.fonts, false);
        // letters that are drawn as one have one colour, so a part that begins among them takes them apart
        let borders: BTreeSet<usize> = s.parts.iter().flat_map(|p| [p.at.start, p.at.end]).collect();
        let begins = starts(b, &s.text);
        let split = |line: usize, g: &LayoutGlyph| {
            let after = borders.range(begins[line] + g.start + 1..).next();
            after.is_some_and(|x| *x < begins[line] + g.end)
        };
        if b.layout_runs().any(|r| r.glyphs.iter().any(|g| split(r.line_i, g))) {
            pieces.iter_mut().for_each(|p| p.1.font_features = single(s));
            lay(b, &pieces);
            b.shape_until_scroll(&mut self.fonts, false);
        }
        // figures that a font does not have, as for a text without parts
        let starts = starts(b, &s.text);
        let which = |byte: usize| pieces.partition_point(|p| p.0.end <= byte);
        let from_emoji = |r: LayoutRun| -> Vec<(usize, char)> {
            let glyphs = r.glyphs.iter().filter(|g| self.emoji.contains(&g.font_id)).map(|g| (g.start, &r.text[g.start..]));
            glyphs.filter(|g| bare(g.1)).filter_map(|(at, t)| Some((which(starts[r.line_i] + at), t.chars().next()?))).collect()
        };
        let mut lost: BTreeSet<(usize, char)> = b.layout_runs().flat_map(from_emoji).collect();
        lost.retain(|l| pieces.get(l.0).is_some_and(|p| p.1.family != Family::Name(EMOJI)));
        if lost.is_empty() {
            return;
        }
        let mut split: Vec<Piece> = vec![];
        for (i, (at, attrs, own)) in pieces.iter().enumerate() {
            let figures = self.of_part(s, own, Family::Name(&self.figures), size);
            for (n, c) in s.text[at.clone()].char_indices() {
                let n = at.start + n;
                let letter = lost.contains(&(i, c)) && bare(&s.text[n..]);
                split.push((n..n + c.len_utf8(), if letter { figures.clone() } else { attrs.clone() }, own));
            }
        }
        lay(b, &split);
        b.shape_until_scroll(&mut self.fonts, false);
    }

    fn of_part<'a>(&self, s: &TextStyle, own: &Own, family: Family<'a>, size: f32) -> Attrs<'a> {
        let slant = if own.italic.unwrap_or(s.italic) { Style::Italic } else { Style::Normal };
        let weight = self.weight(family, slant, own.bold.unwrap_or(s.bold));
        let attrs = spaced(s, Attrs::new().family(family).weight(weight).style(slant));
        // the height of a line only goes by letters that name theirs, so all of them do
        attrs.metrics(metrics(s, size * own.size.unwrap_or(1.0)))
    }
}

fn lay(b: &mut Buffer, pieces: &[Piece]) {
    let mut from = 0;
    for line in &mut b.lines {
        let to = from + line.text().len();
        let first = pieces.partition_point(|p| p.0.end <= from);
        let Some((_, attrs, _)) = pieces.get(first).or(pieces.last()) else { return };
        let mut all = AttrsList::new(attrs);
        for (at, attrs, _) in pieces[first..].iter().take_while(|p| p.0.start < to) {
            all.add_span(at.start.max(from) - from..at.end.min(to) - from, attrs);
        }
        line.set_attrs_list(all);
        from = to + line.ending().as_str().len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::Frame;
    use crate::model::{Fill, How, Lit, Say};

    const RED: [u8; 4] = [255, 0, 0, 255];
    const WHITE: [u8; 4] = [255; 4];

    fn style(text: &str) -> TextStyle {
        TextStyle { text: text.into(), size: 200.0, ..Default::default() }
    }
    fn with(text: &str, word: &str, f: impl Fn(&mut Own)) -> TextStyle {
        let (mut s, at) = (style(text), text.find(word).unwrap());
        s.change_part(&(at..at + word.len()), f);
        s
    }
    fn draw(s: &TextStyle) -> Frame {
        Text::default().draw(s, 1920, 1080)
    }
    /// left, top, right, bottom of what has about this colour, right and bottom not in it any more
    fn area(f: &Frame, c: [u8; 4]) -> Option<[i32; 4]> {
        let near = |p: &[u8]| p.iter().zip(c).all(|(a, b)| a.abs_diff(b) < 6);
        let all = f.data.chunks(4).enumerate().filter(|(_, p)| near(p)).map(|(i, _)| (i as i32 % f.w as i32, i as i32 / f.w as i32));
        all.fold(None, |r: Option<[i32; 4]>, (x, y)| {
            let [l, t, r, b] = r.unwrap_or([x, y, x, y]);
            Some([l.min(x), t.min(y), r.max(x + 1), b.max(y + 1)])
        })
    }

    #[test]
    fn another_colour_moves_nothing() {
        // letters that touch, that go from right to left, and two lines
        for (text, word) in [("AVATAR", "TA"), ("one two three", "two"), ("שלום עולם", "עולם"), ("one\ntwo\n", "e\nt")] {
            let (plain, red) = (draw(&style(text)), draw(&with(text, word, |o| o.color = Some(RED))));
            assert_eq!((plain.w, plain.h), (red.w, red.h), "{text}");
            let off = plain.data.chunks(4).zip(red.data.chunks(4)).map(|(a, b)| a[3].abs_diff(b[3])).max();
            assert!(off <= Some(1), "{text}: {off:?}");
            assert!(area(&red, RED).is_some() && area(&red, WHITE).is_some(), "{text}");
        }
        // letters that are drawn as one are taken apart for it
        let f = draw(&with("office", "fi", |o| o.color = Some(RED)));
        assert!(area(&f, RED).unwrap()[0] > area(&f, WHITE).unwrap()[0] + 60);
        let [l, _, r, _] = area(&draw(&with("AA BB AA", "BB", |o| o.color = Some(RED))), RED).unwrap();
        let w = draw(&style("AA BB AA")).w as i32;
        assert!(l > w / 4 && r < w * 3 / 4, "{l} to {r} of {w}");
    }

    #[test]
    fn a_large_word_stands_on_the_same_line() {
        let f = draw(&with("H H", "H", |o| (o.size, o.color) = (Some(2.0), Some(RED))));
        let (big, small) = (area(&f, RED).unwrap(), area(&f, WHITE).unwrap());
        let high = |a: [i32; 4]| a[3] - a[1];
        assert!((high(big) - 2 * high(small)).abs() < 4 && (big[3] - small[3]).abs() < 2 && big[2] < small[0], "{big:?} {small:?}");
        // a small word makes no line lower that has other words, and one of its own does
        let high = |s: &TextStyle| draw(s).h as i32;
        let (one, two) = (high(&style("a b")), high(&style("a\nb")));
        let less = |o: &mut Own| o.size = Some(0.5);
        assert_eq!(high(&with("a b", "b", less)), one);
        assert!((two - high(&with("a\nb", "b", less)) - (two - one) / 2).abs() < 3);
    }

    #[test]
    fn weight_slant_and_font_are_those_of_the_part() {
        let whole = |f: &dyn Fn(&mut TextStyle)| {
            let mut s = style("Hag");
            f(&mut s);
            draw(&s).data
        };
        let part = |f: fn(&mut Own)| draw(&with("Hag", "Hag", f)).data;
        assert_eq!(part(|o| o.bold = Some(false)), whole(&|s| s.bold = false));
        assert_eq!(part(|o| o.italic = Some(true)), whole(&|s| s.italic = true));
        assert_eq!(part(|o| o.size = Some(0.5)), whole(&|s| s.size = 100.0));
        assert_eq!(part(|o| o.font = Some("Ubuntu".into())), whole(&|s| s.font = "Ubuntu".into()));
    }

    #[test]
    fn room_between_letters_and_lines() {
        let places = |s: &TextStyle| Text::default().places(s, 1920, 1080);
        let middle = |c: &super::super::Caret| (c.head[1] + c.foot[1]) / 2.0;
        let far = |s: &TextStyle| {
            let (p, f) = (places(s), draw(s));
            ((p[2].head[0] - p[0].head[0]) * f.w as f32, (middle(&p[3]) - middle(&p[0])) * f.h as f32)
        };
        let s = style("ab\ncd");
        let (plain, wide) = (far(&s), far(&TextStyle { letter_gap: 0.5, line_gap: 2.0, ..s.clone() }));
        assert!((wide.0 - plain.0 - 200.0).abs() < 2.0, "two letters, half a size behind each: {plain:?} {wide:?}");
        assert!((plain.1 - 240.0).abs() < 1.0 && (wide.1 - 480.0).abs() < 1.0, "{plain:?} {wide:?}");
        // a single line has no lines to be away from
        let one = |line_gap| draw(&TextStyle { line_gap, ..style("Hag") });
        let (a, b, c) = (one(1.0), one(3.0), one(0.5));
        assert!(a.h.abs_diff(b.h) < 3 && a.h.abs_diff(c.h) < 3 && a.w == b.w, "{} {} {}", a.h, b.h, c.h);
        // lines of a length of their own stay in the middle
        let s = TextStyle { wide: Some(0.8), letter_gap: 0.5, ..style("HHH") };
        let f = draw(&s);
        let [l, _, r, _] = area(&f, WHITE).unwrap();
        assert!((l + r - f.w as i32).abs() < 6, "{l} to {r} of {}", f.w);
    }

    #[test]
    fn colours_can_be_seen_through_one_by_one() {
        let mut s = with("H H", "H", |o| o.color = Some([255, 0, 0, 100]));
        let f = draw(&s);
        assert!(area(&f, [255, 0, 0, 100]).unwrap()[2] < area(&f, WHITE).unwrap()[0]);
        // over a gradient the word has its colour, the others have the gradient
        s.dress.fill = Fill::Gradient { to: [0, 0, 255, 255], angle: 90.0 };
        s.color = [0, 0, 255, 255];
        let f = draw(&s);
        assert!(area(&f, [255, 0, 0, 100]).unwrap()[2] < area(&f, [0, 0, 255, 255]).unwrap()[0]);
    }

    #[test]
    fn figures_and_emoji_in_parts() {
        let ink = |s: &TextStyle| draw(s).data.chunks(4).filter(|p| p[3] > 127).count();
        for font in ["a font nobody has", "Ubuntu"] {
            let own = with("7 7", "7", |o| (o.font, o.color) = (Some(font.into()), Some(RED)));
            let [l, _, r, _] = area(&draw(&own), RED).unwrap();
            assert!(r - l > 40, "{font}: a figure and no emoji");
        }
        let fire = |size: Option<f32>| ink(&with("a 🔥", "🔥", |o| (o.size, o.italic) = (size, Some(true))));
        assert!(fire(Some(2.0)) > fire(None) * 2);
        // a family stays together, with room around it
        let wide = |text: &str| draw(&TextStyle { letter_gap: 0.3, ..style(text) }).w as i32;
        let (family, fire) = (wide("👨\u{200d}👩\u{200d}👧"), wide("🔥"));
        assert!((family - fire).abs() < 30, "{family} {fire}");
    }

    #[test]
    fn the_word_that_is_said_can_be_a_large_one() {
        let green = [0, 200, 0, 255];
        let draw = |how, size| {
            let s = with("one two", "two", |o| (o.size, o.color) = (Some(size), Some(RED)));
            draw(&TextStyle { say: Some(Say { how, color: green }), lit: Some(Lit { at: 4..7, grown: 4 }), ..s })
        };
        let f = draw(How::Box, 2.0);
        let (behind, word) = (area(&f, green).unwrap(), area(&f, RED).unwrap());
        assert!(behind[0] < word[0] && behind[1] < word[1] && behind[2] > word[2] && behind[3] > word[3], "{behind:?} {word:?}");
        let high = |f: &Frame| area(f, green).map(|a| a[3] - a[1]).unwrap() as f32;
        assert!((high(&f) / high(&draw(How::Box, 1.0)) - 2.0).abs() < 0.05);
        let f = draw(How::Pop, 2.0);
        assert!(area(&f, RED).is_none(), "its own colour waits until it was said");
        assert!((high(&f) / high(&draw(How::Colour, 2.0)) - 1.14).abs() < 0.03);
    }

    #[test]
    fn the_cursor_finds_its_places_between_parts() {
        let bytes = |s: &TextStyle| Text::default().places(s, 960, 540).iter().map(|p| (p.byte, p.line)).collect::<Vec<_>>();
        for text in ["ab\n\nж!\n", "one two\r\nthree"] {
            let s = with(text, &text[1..], |o| o.size = Some(0.5));
            assert_eq!(bytes(&s), bytes(&TextStyle { parts: vec![], ..s.clone() }), "{text:?}");
        }
    }
}
