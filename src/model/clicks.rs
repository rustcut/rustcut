//! What the mouse and the keyboard did while the screen was recorded, and what makes a tutorial of it: a zoom on the clicks, a
//! spot around the mouse with a ring on each click, and the keys as texts. All three are ordinary keyframes, an ordinary effect
//! and ordinary texts, made anew from the same notes whenever somebody wants them.
use super::time::FAR;
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Seconds are those of the file, places parts of its picture from the left and from above. They can lie outside.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Hands {
    /// second, across, down. In between the mouse goes straight
    pub mouse: Vec<[f32; 3]>,
    pub clicks: Vec<Tap>,
    /// only what may be shown, see capture/hands.rs
    pub keys: Vec<Press>,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Tap {
    pub at: f32,
    /// how long the button was held
    pub len: f32,
    pub spot: [f32; 2],
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Press {
    pub at: f32,
    pub len: f32,
    pub key: String,
    /// a letter of a text, several of them become one label
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub typed: bool,
}

/// what a recording can get
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Aid {
    Zoom,
    Mouse,
    Keys,
}

impl Aid {
    pub const ALL: [Aid; 3] = [Aid::Zoom, Aid::Mouse, Aid::Keys];
    /// how many times as large it gets when nobody says so
    pub const USUAL: f32 = 1.8;
}

/// `EffectKind::key` of the spot and its rings
pub const MOUSE: &str = "mouse";
/// how much larger it gets
pub const ZOOMS: std::ops::RangeInclusive<f32> = 1.2..=3.0;

// seconds
const IN: f64 = 0.7;
const OUT: f64 = 0.9;
/// how long it stays after the last click
const STAY: f64 = 1.6;
/// less time than this all of the picture is not worth going back for
const REST: f64 = 0.8;
const PAN: f64 = 0.6;
const PAN_LEAST: f64 = 0.3;
/// a mouse that goes on and on is followed in one move of this length at most
const PAN_MOST: f64 = 1.5;
/// how far from the middle the mouse can go before the picture follows, 1 is the edge
const CALM: f32 = 0.7;
const RING: f64 = 0.5;
/// how long a key is read after it was let go
const LINGER: f64 = 1.1;

type Spot = [f32; 2];

/// The notes of a file in frames of a clip that shows it
#[derive(Default, Debug)]
struct Seen {
    mouse: Vec<(f64, Spot)>,
    clicks: Vec<(f64, f64, Spot)>,
    keys: Vec<(f64, f64, usize)>,
}

impl Seen {
    fn mirrored(mut self, h: bool, v: bool) -> Seen {
        let spots = self.mouse.iter_mut().map(|m| &mut m.1).chain(self.clicks.iter_mut().map(|c| &mut c.2));
        spots.for_each(|s| *s = [if h { 1.0 - s[0] } else { s[0] }, if v { 1.0 - s[1] } else { s[1] }]);
        self
    }
}

fn where_at(mouse: &[(f64, Spot)], t: f64) -> Option<Spot> {
    let n = mouse.partition_point(|m| m.0 <= t);
    let (Some(b), Some(a)) = (mouse.get(n), n.checked_sub(1).map(|a| &mouse[a])) else { return mouse.get(n).or(mouse.last()).map(|m| m.1) };
    let x = ((t - a.0) / (b.0 - a.0)) as f32;
    Some([0, 1].map(|i| a.1[i] + (b.1[i] - a.1[i]) * x))
}

impl Hands {
    pub fn is_empty(&self) -> bool {
        self.mouse.is_empty() && self.clicks.is_empty() && self.keys.is_empty()
    }

    /// Only as many places as it takes to stay within three pixels of a large screen.
    pub fn thin(&mut self) {
        let all = std::mem::take(&mut self.mouse);
        let Some(last) = all.len().checked_sub(1) else { return };
        let mut keep = vec![false; all.len()];
        (keep[0], keep[last]) = (true, true);
        let mut todo = vec![(0, last)];
        while let Some((a, b)) = todo.pop() {
            let wide = (all[b][0] - all[a][0]).max(1e-6);
            let off = |k: usize| {
                let x = (all[k][0] - all[a][0]) / wide;
                [1, 2].map(|i| (all[a][i] + (all[b][i] - all[a][i]) * x - all[k][i]).abs()).into_iter().fold(0.0, f32::max)
            };
            let far = (a + 1..b).map(|k| (k, off(k))).max_by(|x, y| x.1.total_cmp(&y.1));
            if let Some((k, _)) = far.filter(|f| f.1 > 0.0015) {
                keep[k] = true;
                todo.extend([(a, k), (k, b)]);
            }
        }
        self.mouse = all.into_iter().zip(keep).filter(|m| m.1).map(|m| m.0).collect();
    }

    /// Files come from strangers.
    pub(super) fn tidy(&mut self) {
        let good = |v: &[f32]| v.iter().all(|v| v.is_finite() && v.abs() < 1e6);
        self.mouse.retain(|m| good(m));
        self.clicks.retain(|c| good(&[c.at, c.len]) && good(&c.spot) && c.len >= 0.0);
        self.keys.retain(|k| good(&[k.at, k.len]) && k.len >= 0.0 && k.key.chars().count() <= 40);
        self.mouse.truncate(MOUSE_MOST.most);
        self.clicks.truncate(PRESSES_MOST.most);
        self.keys.truncate(PRESSES_MOST.most);
        self.mouse.sort_by(|a, b| a[0].total_cmp(&b[0]));
        self.clicks.sort_by(|a, b| a.at.total_cmp(&b.at));
        self.keys.sort_by(|a, b| a.at.total_cmp(&b.at));
    }

    fn seen(&self, c: &Clip, fps: Fps) -> Seen {
        let when = |at: Vec<f64>| -> Vec<(usize, f64)> {
            if c.remapped() {
                return c.when(&at, fps);
            }
            // also what lies outside of the clip, so that both halves of a cut move as the whole did
            let inside = |k: &f64| k.abs() < FAR as f64;
            at.iter().enumerate().filter_map(|(i, s)| Some((i, c.frame_at(*s, fps).filter(inside)?))).collect()
        };
        let spans = |all: Vec<(f64, f64)>| -> Vec<(usize, f64, f64)> {
            let long = |i: usize, k: f64| all[i].1 * fps.f64() / c.rate(k, fps).abs().max(0.01);
            let mut out: Vec<_> = when(all.iter().map(|a| a.0).collect()).into_iter().map(|(i, k)| (i, k, k + long(i, k))).collect();
            if c.reverse && !c.remapped() {
                out.iter_mut().for_each(|o| (o.1, o.2) = (2.0 * o.1 - o.2, o.1));
            }
            out.sort_by(|a, b| a.1.total_cmp(&b.1));
            out
        };
        let mut mouse: Vec<_> = when(self.mouse.iter().map(|m| m[0] as f64).collect())
            .into_iter()
            .map(|(i, k)| (k, [self.mouse[i][1], self.mouse[i][2]]))
            .collect();
        mouse.sort_by(|a, b| a.0.total_cmp(&b.0));
        let clicks = spans(self.clicks.iter().map(|k| (k.at as f64, k.len as f64)).collect());
        let keys = spans(self.keys.iter().map(|k| (k.at as f64, k.len as f64)).collect());
        Seen {
            mouse,
            clicks: clicks.into_iter().map(|(i, a, b)| (a, b, self.clicks[i].spot)).collect(),
            keys: keys.into_iter().map(|(i, a, b)| (a, b, i)).collect(),
        }
    }
}

/// How a clip lies on the canvas before it is zoomed. All of it for across and for down.
struct Lies {
    /// how large the picture is, in canvases
    size: [f32; 2],
    /// where its middle is, seen from the middle of the canvas
    at: [f32; 2],
    /// the part that was not cropped away
    part: [[f32; 2]; 2],
    /// what it grows around, and how large it is at 100 %
    pivot: [f32; 2],
    whole: [f32; 2],
}

impl Lies {
    /// what of the picture is in the middle when it is `zoom` times as large, as close to `spot` as its edges allow
    fn middle(&self, zoom: f32, spot: Spot) -> Spot {
        [0, 1].map(|i| {
            let [low, high] = self.part[i];
            let half = 0.5 / (self.size[i] * zoom).max(1e-6);
            if high - low >= 2.0 * half { spot[i].min(high - half).max(low + half) } else { (low + high) / 2.0 }
        })
    }
    /// `Param::X` and `Y` then. What is smaller than the canvas grows where it is.
    fn place(&self, zoom: f32, middle: Spot) -> [f32; 2] {
        [0, 1].map(|i| {
            let ([low, high], size) = (self.part[i], self.size[i]);
            let own = (low + high) / 2.0 - 0.5;
            let covers = (high - low) * size * zoom >= 1.0;
            let at = if covers { size * zoom * (0.5 - middle[i]) } else { self.at[i] + size * own * (1.0 - zoom) };
            at - self.pivot[i] * (self.whole[i] - size * zoom)
        })
    }
    /// how far a spot is from the middle of what is seen, 1 is the edge
    fn off(&self, zoom: f32, middle: Spot, spot: Spot) -> f32 {
        [0, 1].map(|i| (spot[i] - middle[i]).abs() * 2.0 * self.size[i] * zoom).into_iter().fold(0.0, f32::max)
    }
}

/// When it zooms, and what is in the middle then. None: all of the picture. Between two of them it moves, or rests when they are
/// the same.
fn camera(seen: &Seen, lies: &Lies, zoom: f32, fps: Fps) -> Vec<(f64, Option<Spot>)> {
    let secs = |s: f64| s * fps.f64();
    let here = |s: &Spot| s.iter().zip(&lies.part).all(|(v, p)| (p[0]..=p[1]).contains(v));
    let mut times: Vec<(f64, f64, Spot)> = vec![];
    for (from, to, spot) in seen.clicks.iter().filter(|c| here(&c.2)) {
        let (from, to) = (from - secs(IN), to + secs(STAY));
        match times.last_mut() {
            Some(t) if from < t.1 + secs(OUT + REST) => t.1 = t.1.max(to),
            _ => times.push((from, to, *spot)),
        }
    }
    let at = |t: f64| where_at(&seen.mouse, t).map(|s| [0, 1].map(|i| s[i].clamp(lies.part[i][0], lies.part[i][1])));
    let mut out = vec![];
    for (from, to, first) in times {
        let mut middle = lies.middle(zoom, first);
        let mut t = from + secs(IN);
        out.extend([(from, None), (t, Some(middle))]);
        while t < to - secs(PAN) {
            let soon = at(t + secs(PAN)).unwrap_or(first);
            // a click counts more than where the mouse goes before and afterwards
            let next = seen.clicks[seen.clicks.partition_point(|c| c.0 <= t)..].iter().find(|c| here(&c.2));
            if let Some(c) = next.filter(|c| c.0 < t + secs(PAN)) {
                let to = lies.middle(zoom, c.2);
                if lies.off(zoom, middle, c.2) <= 0.95 || to == middle {
                    t += 1.0;
                    continue;
                }
                let end = c.0.max(t + secs(PAN_LEAST));
                out.extend([(t, Some(middle)), (end, Some(to))]);
                (middle, t) = (to, end);
                continue;
            }
            let (far, way) = (lies.off(zoom, middle, soon), lies.off(zoom, middle, lies.middle(zoom, soon)));
            // at an edge of the picture it can not get any closer to the middle
            if far <= CALM || way < if far < 0.95 { 0.25 } else { 0.02 } {
                t += 1.0;
                continue;
            }
            // to where the mouse comes to rest, or it would stop and go on again and again
            let mut end = t + secs(PAN);
            let goes_on = |t: f64| at(t).zip(at(t + secs(0.2))).is_some_and(|(a, b)| lies.off(zoom, a, b) > CALM / 4.0);
            let most = (t + secs(PAN_MOST)).min(to - 1.0).min(next.map_or(f64::MAX, |c| c.0));
            while goes_on(end) && end < most {
                end += 1.0;
            }
            let next = lies.middle(zoom, at(end).unwrap_or(soon));
            out.extend([(t, Some(middle)), (end, Some(next))]);
            (middle, t) = (next, end);
        }
        out.extend([(to.max(t), Some(middle)), (to.max(t) + secs(OUT), None)]);
    }
    out
}

/// What is shown from which frame on and for how long. The same key again is counted, letters become words.
fn labels(seen: &Seen, keys: &[Press], fps: Fps) -> Vec<(i64, i64, String)> {
    let secs = |s: f64| s * fps.f64();
    struct Label {
        from: f64,
        last: f64,
        to: f64,
        text: String,
        typed: bool,
        times: u32,
    }
    let mut all: Vec<Label> = vec![];
    for &(from, to, i) in &seen.keys {
        let (key, to) = (&keys[i], to + secs(LINGER));
        match all.last_mut() {
            Some(l) if key.typed && l.typed && from - l.last < secs(1.0) && l.text.chars().count() < 30 => {
                l.text += &key.key;
                (l.last, l.to) = (from, to.max(l.to));
            }
            l => {
                let times = l.filter(|l| !key.typed && !l.typed && l.text == key.key && from < l.to).map_or(1, |l| l.times + 1);
                all.push(Label { from, last: from, to, text: key.key.clone(), typed: key.typed, times });
            }
        }
    }
    let starts: Vec<i64> = all.iter().map(|l| l.from.round() as i64).collect();
    let one = |(n, l): (usize, &Label)| {
        let end = (l.to.round() as i64).min(starts.get(n + 1).copied().unwrap_or(i64::MAX));
        let text = match l.text.trim() {
            // stays English
            "" => "Space".into(),
            text if l.times > 1 => format!("{text} ×{}", l.times),
            text => text.into(),
        };
        (starts[n], end - starts[n], text)
    };
    all.iter().enumerate().map(one).filter(|l| l.1 > 0).collect()
}

/// Keys at whole frames, of two at the same one the last counts.
fn keyed(all: impl IntoIterator<Item = (f64, f32)>, ease: Ease) -> Vec<Key> {
    let mut out: Vec<Key> = vec![];
    for (t, v) in all {
        let t = (t.round() as i64).clamp(1 - FAR, FAR - 1);
        while out.last().is_some_and(|k| k.t >= t) {
            out.pop();
        }
        out.push(Key { t, v, ease });
    }
    out
}

/// How far each ring is, 1 is gone. One that is not over when the next click comes makes room for it.
fn rings(clicks: &[(f64, f64, Spot)], fps: Fps) -> Vec<Key> {
    let long = (RING * fps.f64()).round().max(2.0) as i64;
    let at: Vec<i64> = clicks.iter().map(|c| c.0.round() as i64).collect();
    let mut out = vec![];
    for (n, from) in at.iter().enumerate().filter(|(n, f)| at.get(n + 1) != Some(f)) {
        let room = at.get(n + 1).map_or(FAR, |next| next - from - 1);
        if out.is_empty() {
            out.push(Key { t: from - 1, v: 1.0, ease: Ease::Hold });
        }
        out.push(Key { t: *from, v: 0.0, ease: if room > 0 { Ease::Linear } else { Ease::Hold } });
        if room > 0 {
            let end = long.min(room);
            out.push(Key { t: from + end, v: end as f32 / long as f32, ease: Ease::Hold });
        }
    }
    out
}

const PLACES: [Param; 3] = [Param::Scale, Param::X, Param::Y];

impl Project {
    /// what was noted while this clip was recorded
    pub fn hands(&self, c: &Clip) -> Option<&Arc<Hands>> {
        self.media_of(c).filter(|m| m.video && !c.freeze)?.hands.as_ref()
    }

    /// Is there anything in the notes to make this of?
    pub fn can_aid(&self, c: &Clip, aid: Aid) -> bool {
        self.hands(c).is_some_and(|h| match aid {
            Aid::Zoom => !h.clicks.is_empty(),
            Aid::Mouse => !h.mouse.is_empty(),
            Aid::Keys => !h.keys.is_empty(),
        })
    }

    pub fn has_aid(&self, c: &Clip, aid: Aid) -> bool {
        match aid {
            Aid::Zoom => c.params.get(&Param::Scale).is_some_and(|a| !a.keys.is_empty()),
            Aid::Mouse => c.effects.iter().any(|e| e.kind == MOUSE),
            Aid::Keys => self.tracks.iter().flat_map(|t| &t.clips).any(|o| belongs(o, c)),
        }
    }

    /// Give a recording one of these anew, or take it away. `zoom` is how many times as large it gets.
    pub fn aid(&mut self, id: Id, aid: Aid, on: bool, zoom: f32) {
        let Some((t, i)) = self.edit(id) else { return };
        let (c, fps) = (self.tracks[t].clips[i].clone(), self.fps);
        let seen = self.hands(&c).filter(|_| on).map(|h| h.seen(&c, fps));
        match (aid, seen) {
            (Aid::Zoom, seen) => {
                let lies = self.lies(&c);
                let c = &mut self.tracks[t].clips[i];
                let rest = PLACES.map(|p| c.params.get(&p).map_or(c.get(p, 0.0), |a| a.v));
                let ways = seen.map_or(vec![], |s| camera(&s.mirrored(c.flip_h, c.flip_v), &lies, zoom, fps));
                let place = |m: &Option<Spot>| {
                    let Some(m) = m else { return rest };
                    let [x, y] = lies.place(zoom, *m);
                    [rest[0] * zoom, x, y]
                };
                for (n, p) in PLACES.into_iter().enumerate() {
                    c.anim(p).v = rest[n];
                    c.anim(p).keys = keyed(ways.iter().map(|(t, m)| (*t, place(m)[n])), Ease::InOut);
                }
            }
            (Aid::Mouse, seen) => {
                let c = &mut self.tracks[t].clips[i];
                c.effects.retain(|e| e.kind != MOUSE);
                let Some(s) = seen.filter(|s| !s.mouse.is_empty()) else { return };
                let id = c.add_effect(EffectKind::find(MOUSE).expect("one of ours"));
                let mut put = |key: &str, part: u8, keys: Vec<Key>, rest: f32| {
                    let slot = c.effect(id).and_then(|e| e.slot(key, part));
                    if let Some(a) = slot.and_then(|s| c.anim_mut(s)) {
                        (a.v, a.keys) = (keys.first().map_or(rest, |k| k.v), keys);
                    }
                };
                for i in 0..2 {
                    let way = s.mouse.iter().map(|m| (m.0, (m.1[i] - 0.5).clamp(-2.0, 2.0)));
                    put("centre", i as u8, keyed(way, Ease::Linear), 0.0);
                }
                put("click", 0, rings(&s.clicks, fps), 1.0);
            }
            (Aid::Keys, seen) => {
                self.tracks.iter_mut().filter(|t| !t.lock).for_each(|t| t.clips.retain(|o| !belongs(o, &c)));
                let Some(hands) = self.hands(&c).cloned().filter(|_| on) else { return };
                let said = labels(&seen.unwrap_or_default(), &hands.keys, fps);
                self.put_labels(&c, said);
            }
        }
    }

    fn lies(&self, c: &Clip) -> Lies {
        let (full, wide) = (self.picture_size(c), self.w as f32 / self.h as f32);
        let rest = |p: Param| c.params.get(&p).map_or(c.get(p, 0.0), |a| a.v);
        let (ratio, scale) = (c.ratio(0.0), rest(Param::Scale));
        let whole = [full[0] / wide, full[1]];
        let size = [0, 1].map(|i| whole[i] * ratio[i] * scale);
        let pivot = [Param::AnchorX, Param::AnchorY].map(|p| rest(p) * 0.5);
        let at = [Param::X, Param::Y].map(rest);
        Lies {
            size,
            at: [0, 1].map(|i| at[i] + pivot[i] * (whole[i] - size[i])),
            part: [[Param::CropL, Param::CropR], [Param::CropT, Param::CropB]].map(|[a, b]| [rest(a), 1.0 - rest(b)]),
            pivot,
            whole,
        }
    }

    fn put_labels(&mut self, c: &Clip, said: Vec<(i64, i64, String)>) {
        let new = self.id();
        let group = c.group.unwrap_or(new);
        let style =
            TextStyle { size: 44.0, back: Some([18, 18, 22, 225]), behind: Behind { room: 0.45, ..Behind::ROUND }, ..Default::default() };
        let mut made = vec![];
        for (from, len, text) in said {
            let (from, to) = (from.max(0), (from + len).min(c.len));
            if from < to {
                let mut l = Clip::new(self.id(), Kind::Text(TextStyle { text, ..style.clone() }), c.start + from, to - from);
                (l.group, l.pressed) = (Some(group), true);
                l.anim(Param::Y).v = 0.38;
                made.push(l);
            }
        }
        let (Some(first), Some(last)) = (made.first().map(|l| l.start), made.last().map(|l| l.end())) else { return };
        self.clip_mut(c.id).into_iter().for_each(|c| c.group = Some(group));
        let fits = |t: &usize| self.tracks[*t].name == KEYS && !self.tracks[*t].lock && self.tracks[*t].free(first, last);
        let t = self.of_kind(TrackKind::Video).into_iter().find(fits).unwrap_or_else(|| {
            let t = self.add_track(TrackKind::Video);
            self.tracks[t].name = KEYS.into();
            t
        });
        self.tracks[t].clips.extend(made);
        self.tracks[t].sort();
    }
}

// stays English
const KEYS: &str = "Keys";

/// Is this a label of that recording? One without a group was taken out of it by hand, and is still over it.
fn belongs(label: &Clip, c: &Clip) -> bool {
    label.pressed && (c.start..c.end()).contains(&label.start) && (label.group.is_none() || label.group == c.group)
}
