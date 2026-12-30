//! What animations need to know about the letters of a text, and signs that stand in their place for a moment.
use crate::model::{Flow, TextStyle, Unit, signs_like, word_at, word_starts};
use cosmic_text::{FeatureTag, FontFeatures, FontSystem, LayoutGlyph, LayoutRun};

/// For every box of `Letters` which letter, word and line it is, with what moves along. `names` as in there.
pub(super) fn units(text: &str, names: &[(usize, usize)], boxes: &[[f32; 4]], turns: &[f32]) -> Vec<[Unit; 3]> {
    let starts = word_starts(text);
    // a box has more than one letter in a very long text
    let first = names.chunks(names.len().div_ceil(boxes.len().max(1)).max(1)).map(|n| n[0]);
    let mut nth: Vec<[usize; 3]> = vec![];
    let mut last = None;
    for (i, (line, byte)) in first.enumerate() {
        // empty lines have no turn
        let before = nth.last().map_or(0, |n| n[2]);
        nth.push([i, word_at(&starts, byte), before + last.is_some_and(|l| l != line) as usize]);
        last = Some(line);
    }
    let of = nth.last().map_or([0; 3], |n| n.map(|i| i + 1));
    let mut areas = of.map(|n| vec![[f32::MAX, f32::MAX, f32::MIN, f32::MIN]; n]);
    for (n, b) in nth.iter().zip(boxes).filter(|(_, b)| b[0] < b[2]) {
        for k in 0..3 {
            let a = &mut areas[k][n[k]];
            *a = [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])];
        }
    }
    // what moves as one lies as the middle between its first and its last letter
    let mut ends = of.map(|n| vec![(f32::MAX, f32::MIN); n]);
    for (n, turn) in nth.iter().zip(turns) {
        (0..3).for_each(|k| ends[k][n[k]] = (ends[k][n[k]].0.min(*turn), ends[k][n[k]].1.max(*turn)));
    }
    let lies = |k: usize, n: usize| if turns.is_empty() { 0.0 } else { (ends[k][n].0 + ends[k][n].1) / 2.0 };
    nth.iter().map(|n| [0, 1, 2].map(|k| Unit { nth: n[k], of: of[k], area: areas[k][n[k]], lies: lies(k, n[k]) })).collect()
}

/// numbers that count do not shake when all figures are equally wide
pub(super) fn figures(s: &TextStyle) -> FontFeatures {
    let mut f = FontFeatures::new();
    if s.steady {
        f.enable(FeatureTag::new(b"tnum"));
    }
    f
}

/// from where to where a line goes, and `now` with it
pub(super) fn across(run: &LayoutRun, now: (i32, i32)) -> (i32, i32) {
    run.glyphs.iter().fold(now, |(l, r), g| (l.min(g.x.floor() as i32), r.max((g.x + g.w).ceil() as i32)))
}

/// What is drawn in the place of a letter that is mixed up, in the middle of its room. The line stays as it is.
pub(super) fn stand_in(fonts: &mut FontSystem, s: &TextStyle, byte: usize, g: &LayoutGlyph) -> Option<LayoutGlyph> {
    let pick = s.scrambled.as_ref()?.at(byte)? as usize;
    let font = fonts.get_font(g.font_id, g.font_weight)?;
    let font = font.as_swash();
    let (map, wide) = (font.charmap(), font.glyph_metrics(&[]).scale(g.font_size));
    let of = |c: char| Some(map.map(c)).filter(|id| *id != 0).map(|id| (id, wide.advance_width(id)));
    // in a column its width is that of its cell, and it stands in the middle
    let down = s.flow == Flow::Down;
    let room = if down { -2.0 * g.x_offset * g.font_size } else { g.w };
    // an accent that is a sign of its own goes with its letter
    let signs = if room < g.font_size * 0.02 { vec![' '] } else { signs_like(s.text[byte..].chars().next()?) };
    let mut all: Vec<(u16, f32)> = signs.into_iter().filter_map(of).collect();
    // a wide one would run into its neighbours, and a narrow one leaves a hole
    all.sort_by(|a, b| (a.1 - room).abs().total_cmp(&(b.1 - room).abs()));
    let near = all.iter().take_while(|x| (x.1 - room).abs() < g.font_size * 0.08).count();
    all.truncate(near.max(5));
    let (id, w) = *all.get(pick % all.len().max(1))?;
    let new = LayoutGlyph { glyph_id: id, x_offset: -w / 2.0 / g.font_size, y_offset: 0.0, ..g.clone() };
    Some(if down { new } else { LayoutGlyph { x: g.x + (g.w - w) / 2.0, w, x_offset: 0.0, ..new } })
}
