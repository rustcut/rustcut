//! Tells "No background" where people are in the picture of a clip, and `media::people_wanted` which pictures it needs.
use crate::media::{Seen, Wanted, people_at, thing_at};
use crate::model::*;
use crate::render::layout::pick;
use std::sync::Arc;

/// Everything in the project that needs to know where people are, for `media::people_wanted`: its file, its part, and which
/// moment of it frame `head` shows. Only clips seen in these frames, and in compound clips all of them.
pub fn people_in(p: &Project, head: i64, (from, to): (i64, i64)) -> Vec<(&Media, (f64, f64), Option<f64>)> {
    let mut out = vec![];
    for (open, track, i) in with_effect(p, (from, to), EffectKind::finds_people) {
        let c = &track.clips[i];
        if let Some(m) = p.film_of(c) {
            let now = (open && (c.start..c.end()).contains(&head)).then(|| c.source_at((head - c.start) as f64, p.fps));
            out.push((m, track.part_shown(i, m, p.fps), now));
        }
    }
    out
}

/// The things somebody clicked on, for `media::things_wanted`, in the same clips.
pub fn things_in(p: &Project, head: i64, (from, to): (i64, i64)) -> Vec<Wanted<'_>> {
    let open = p.tracks.len();
    let mut out = vec![];
    for (n, t) in p.all_tracks().enumerate() {
        for (i, c) in t.clips.iter().enumerate().filter(|c| !c.1.off) {
            let seen = n >= open || c.end() + t.tail(i) > from && c.start - t.lead(i) < to;
            let effects = c.effects.iter().filter(|e| !e.off).flat_map(|e| &e.masks);
            let masks = c.masks.iter().chain(effects).filter(|m| !m.off && !m.clicks.is_empty());
            let Some(m) = p.film_of(c).filter(|_| seen) else { continue };
            let now = (n < open && (c.start..c.end()).contains(&head)).then(|| c.source_at((head - c.start) as f64, p.fps));
            out.extend(masks.map(|x| Wanted { media: m, clicks: x.clicks.clone(), part: t.part_shown(i, m, p.fps), now }));
        }
    }
    out
}

/// Fill in the lines around things at frame `k` of a clip, for its own masks or those of an effect. False when one was not looked
/// at yet: until then the clip is whole, and the effect does nothing.
pub(super) fn outline(p: &Project, c: &Clip, k: i64, masks: &mut Vec<MaskNow>, own: bool) -> bool {
    let mut known = true;
    masks.retain_mut(|m| {
        if m.clicks.is_empty() {
            return true;
        }
        let film = p.film_of(c);
        let rings = film.and_then(|f| {
            let now = c.source_at(k as f64, p.fps);
            thing_at(f, &m.clicks, if f.loops && f.dur > 0.0 { now.rem_euclid(f.dur) } else { now })
        });
        known &= rings.is_some() || film.is_none();
        if rings.is_none() {
            (m.opacity, m.invert) = (0.0, false);
            return !own;
        }
        m.rings = rings.map(|r| {
            let turn = [c.flip_h, c.flip_v].map(|f| if f { -1.0 } else { 1.0 });
            if turn == [1.0; 2] {
                r
            } else {
                Arc::new(r.iter().map(|r| r.iter().map(|p| [p[0] * turn[0], p[1] * turn[1]]).collect()).collect())
            }
        });
        true
    });
    known
}

/// The clips with an effect of this kind seen in these frames of the open timeline, and all of those in others: whether
/// it lies in the open one, its track and its place there.
pub(super) fn with_effect(p: &Project, (from, to): (i64, i64), kind: fn(&EffectKind) -> bool) -> Vec<(bool, &Track, usize)> {
    let open = p.tracks.len();
    let all = p.all_tracks().enumerate().flat_map(|(n, t)| (0..t.clips.len()).map(move |i| (n < open, t, i)));
    all.filter(|(open, t, i)| {
        let c = &t.clips[*i];
        let on = |e: &VisualEffect| !e.off && e.kind().is_some_and(kind);
        !c.off && (!open || c.end() + t.tail(*i) > from && c.start - t.lead(*i) < to) && c.effects.iter().any(on)
    })
    .collect()
}

/// Fill in where people are at frame `k` of clip `i`, and put these effects first.
/// False when nobody has looked at that picture yet. Nothing waits here: an export has looked at it before (`export::run`).
pub(super) fn tell(p: &Project, track: &Track, i: usize, k: i64, effects: &mut Vec<EffectNow>) -> bool {
    if !effects.iter().any(|e| e.kind.finds_people()) {
        return true;
    }
    let (mut first, rest): (Vec<_>, Vec<_>) = std::mem::take(effects).into_iter().partition(|e| e.kind.finds_people());
    *effects = rest;
    let c = &track.clips[i];
    let Some(m) = p.film_of(c) else { return true };
    let part = track.part_shown(i, m, p.fps);
    let now = c.source_at(k as f64, p.fps);
    let now = if m.loops && m.dur > 0.0 { now.rem_euclid(m.dur) } else { now };
    let mut lines = match people_at(m, now, part) {
        Seen::Here(l) => l,
        // an empty clip would only look broken, the panel says what is wrong
        Seen::Nobody => return true,
        Seen::NotYet => return false,
    };
    // a picture between two of the file, so its edges are between theirs
    if let Some((x, _)) = pick(p, c, m, (p.w, p.h), k, u32::MAX).mix
        && let Seen::Here(next) = people_at(m, now + 1.0 / m.fps.max(1.0), part)
        && next.at.len() == lines.at.len()
    {
        let mix = |(a, b): (&[u16; 2], &[u16; 2])| std::array::from_fn(|i| half(unhalf(a[i]) * (1.0 - x) + unhalf(b[i]) * x));
        lines = Arc::new(People { at: lines.at.iter().zip(&next.at).map(mix).collect(), ..*lines });
    }
    for e in &mut first {
        e.turn = [c.flip_h as u8 as f32, c.flip_v as u8 as f32, 0.0, 0.0];
        e.people = Some(lines.clone());
    }
    effects.splice(..0, first);
    true
}
