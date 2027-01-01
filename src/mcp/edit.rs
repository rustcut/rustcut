//! Changing the timeline: a list of steps that all happen or none, through the same functions the window calls.
use super::choices::{motions, range};
use super::report::{at as told, code, frame, none, project, short, slug, track};
use super::tools::{Kit, read};
use super::{Call, jobs};
use crate::model::*;
use serde::Deserialize;
use serde_json::{Map, Value as Json, json};
use std::collections::BTreeSet;

pub const ABOUT: &str = "Does a list of steps in order. All of them happen or none, and together they are one undo. \
The answer lists what is new (+), changed (*), moved and gone. Gaps on the main track V1 close after the last step, and what lies over a clip moves along, \
so while you delete and trim the times stay those you read before. `clips` takes an id, a list of ids, a track such as \"V1\" for all its clips, \"all\", \
or \"$2\" for the clips that step 2 of this call made. Steps and their fields:\n\
add: media, from, to (seconds of the file, without them all of it), at (without it: behind the last clip), track, sound (false: only the picture)\n\
split: clips, at (one time or a list)\n\
trim: clips, start and/or end (where its edges shall be on the timeline)\n\
cut_out: parts ([[from, to], ...] of the timeline, taken out of all tracks, gaps close)\n\
move: clips, to (where the first one begins) or by (seconds), track\n\
delete: clips, close_gap (on tracks above and below V1)\n\
speed: clips, speed (2 is twice as fast), reverse\n\
freeze: clips, at, length\n\
volume: clips, db (0 is as recorded, -6 is half), fade_in, fade_out, mute\n\
duck: clips (the music), db (how much it goes down while anything else is heard, -12 is usual, 0 to end that)\n\
place: clips, x, y (percent from the middle, 50 is the right or lower edge), scale, opacity (percent), rotation (degrees), fill (true: fill the picture, false: see all of it)\n\
text: words, at, length, style, color, size, x, y, in, out (names of animations). With clips instead of at and length it changes texts that are there\n\
ready_edit: clips, name, strength (percent), every (beats). Finds the beat of the music by itself. \"none\" takes it off\n\
effect: clips, name, values ({name: value}), remove\n\
look: clips, name, strength (percent). \"none\" takes it off\n\
transition: clips (each gets one at its beginning, from the clip before it), name, length, values, remove\n\
animation: clips, name, when (in, out, loop), length. \"none\" takes it off\n\
sound_effect: clips, name, remove\n\
keys: clips, value (x, y, scale, rotation, opacity, volume, or effect.value such as glow.amount), keys ([{at, value, ease}], at on the timeline, ease linear, smooth, hold, in, out, bounce_out ...)\n\
on_beat: clips, every (beats), how (fit: change the lengths so that every cut is on a beat, cut: cut them at every beat)\n\
layer: at, length (an empty layer over everything, effects on \"$n\" then work on all below)\n\
marker: at, name, length, remove\n\
Names come from `choices`.";

/// One flat object for all steps: assistants fill that better than twenty alternatives.
pub fn schema() -> Json {
    let mut of = Map::new();
    let kinds: [(&str, &str); 7] = [
        ("integer", "media every"),
        ("number", "from to by start end length db fade_in fade_out speed x y scale opacity rotation size strength"),
        ("string", "track name words style value in out"),
        ("boolean", "mute reverse fill remove close_gap sound"),
        ("array", "parts keys"),
        ("object", "values"),
        ("", "at"),
    ];
    for (kind, names) in kinds {
        let what = if kind.is_empty() { json!({}) } else { json!({ "type": kind }) };
        names.split(' ').for_each(|n| _ = of.insert(n.into(), what.clone()));
    }
    of.insert("do".into(), json!({ "type": "string", "enum": STEPS }));
    of.insert("clips".into(), json!({ "description": "id, list of ids, track, \"all\" or \"$n\"" }));
    of.insert("color".into(), json!({ "type": "string", "description": "#rrggbb" }));
    of.insert("when".into(), json!({ "type": "string", "enum": ["in", "out", "loop"] }));
    of.insert("how".into(), json!({ "type": "string", "enum": ["fit", "cut"] }));
    let step = json!({ "type": "object", "required": ["do"], "properties": of, "additionalProperties": false });
    json!({ "type": "array", "minItems": 1, "maxItems": 200, "items": step })
}
const STEPS: [&str; 22] = [
    "add",
    "split",
    "trim",
    "cut_out",
    "move",
    "delete",
    "speed",
    "freeze",
    "volume",
    "duck",
    "place",
    "text",
    "ready_edit",
    "effect",
    "look",
    "transition",
    "animation",
    "sound_effect",
    "keys",
    "on_beat",
    "layer",
    "marker",
];

#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
enum Times {
    One(f64),
    Many(Vec<f64>),
}
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct KeyAt {
    at: f64,
    value: Json,
    ease: Option<String>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
enum Step {
    Add {
        media: Id,
        from: Option<f64>,
        to: Option<f64>,
        at: Option<f64>,
        track: Option<String>,
        sound: Option<bool>,
    },
    Split {
        clips: Json,
        at: Times,
    },
    Trim {
        clips: Json,
        start: Option<f64>,
        end: Option<f64>,
    },
    CutOut {
        parts: Vec<[f64; 2]>,
    },
    Move {
        clips: Json,
        to: Option<f64>,
        by: Option<f64>,
        track: Option<String>,
    },
    Delete {
        clips: Json,
        #[serde(default)]
        close_gap: bool,
    },
    Speed {
        clips: Json,
        speed: Option<f64>,
        reverse: Option<bool>,
    },
    Freeze {
        clips: Json,
        at: f64,
        length: f64,
    },
    Volume {
        clips: Json,
        db: Option<f32>,
        fade_in: Option<f64>,
        fade_out: Option<f64>,
        mute: Option<bool>,
    },
    Duck {
        clips: Json,
        db: Option<f32>,
    },
    Place {
        clips: Json,
        x: Option<f32>,
        y: Option<f32>,
        scale: Option<f32>,
        opacity: Option<f32>,
        rotation: Option<f32>,
        fill: Option<bool>,
    },
    Text {
        clips: Option<Json>,
        words: Option<String>,
        at: Option<f64>,
        length: Option<f64>,
        style: Option<String>,
        color: Option<String>,
        size: Option<f32>,
        x: Option<f32>,
        y: Option<f32>,
        #[serde(rename = "in")]
        come: Option<String>,
        out: Option<String>,
    },
    ReadyEdit {
        clips: Json,
        name: String,
        strength: Option<f32>,
        every: Option<u8>,
    },
    Effect {
        clips: Json,
        name: String,
        #[serde(default)]
        values: Map<String, Json>,
        #[serde(default)]
        remove: bool,
    },
    Look {
        clips: Json,
        name: String,
        strength: Option<f32>,
    },
    Transition {
        clips: Json,
        name: Option<String>,
        length: Option<f64>,
        #[serde(default)]
        values: Map<String, Json>,
        #[serde(default)]
        remove: bool,
    },
    Animation {
        clips: Json,
        name: String,
        when: Option<String>,
        length: Option<f64>,
    },
    SoundEffect {
        clips: Json,
        name: String,
        #[serde(default)]
        remove: bool,
    },
    Keys {
        clips: Json,
        value: String,
        keys: Vec<KeyAt>,
    },
    OnBeat {
        clips: Option<Json>,
        every: Option<usize>,
        how: Option<String>,
    },
    Layer {
        at: f64,
        length: f64,
    },
    Marker {
        at: f64,
        name: Option<String>,
        length: Option<f64>,
        #[serde(default)]
        remove: bool,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit_ {
    steps: Json,
    state: Option<u64>,
}

pub fn edit(kit: &Kit, c: &Call) -> Result<String, String> {
    let a: Edit_ = read(&c.args)?;
    // some send the list as a text
    let steps = match &a.steps {
        Json::String(s) => serde_json::from_str(s).map_err(|e| format!("steps is a list of objects: {e}"))?,
        other => other.clone(),
    };
    let Json::Array(steps) = steps else { return Err("steps is a list of objects".into()) };
    if steps.is_empty() || steps.len() > 200 {
        return Err("steps has 1 to 200 steps".into());
    }
    let mut all = vec![];
    for (n, s) in steps.iter().enumerate() {
        let what = s["do"].as_str().unwrap_or("?").to_string();
        let step: Step = serde_json::from_value(s.clone()).map_err(|e| format!("Nothing was changed. Step {} ({what}): {e}", n + 1))?;
        all.push((what, step));
    }
    let beat = |s: &Step| match s {
        Step::OnBeat { .. } => true,
        Step::ReadyEdit { name, .. } => Edit::find(name).is_some_and(|e| e.counts()),
        _ => false,
    };
    if all.iter().any(|(_, s)| beat(s)) && kit.desk.now()?.p.beat_frames(&BTreeSet::new(), 1).is_empty() {
        kit.desk.allow(c)?;
        jobs::hear_beats(kit, c)?;
    }
    kit.change(c, a.state, Box::new(move |p| steps_on(p, &all)))
}

/// Do all of it on this project. Whoever calls throws the project away when it fails.
fn steps_on(p: &mut Project, all: &[(String, Step)]) -> Result<String, String> {
    let (mut made, mut notes): (Vec<BTreeSet<Id>>, Vec<String>) = (vec![], vec![]);
    for (n, (what, step)) in all.iter().enumerate() {
        let before = ids(p);
        let note = one(p, step, &made).map_err(|e| format!("Nothing was changed. Step {} ({what}): {e}", n + 1))?;
        notes.extend(note.map(|t| format!("Step {} ({what}): {t}", n + 1)));
        made.push(ids(p).difference(&before).copied().collect());
    }
    Ok(notes.join("\n"))
}

#[cfg(test)]
pub(super) fn on(p: &mut Project, steps: Json) -> Result<String, String> {
    let all = steps.as_array().unwrap().iter();
    let all: Result<Vec<_>, String> =
        all.map(|s| Ok((s["do"].to_string(), serde_json::from_value(s.clone()).map_err(|e| e.to_string())?))).collect();
    steps_on(p, &all?)
}

fn ids(p: &Project) -> BTreeSet<Id> {
    p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect()
}

/// the clips a step means, in the order of time
fn who(p: &Project, v: &Json, made: &[BTreeSet<Id>]) -> Result<Vec<Id>, String> {
    fn add(p: &Project, v: &Json, made: &[BTreeSet<Id>], out: &mut BTreeSet<Id>) -> Result<(), String> {
        let word = match v {
            Json::Array(all) => return all.iter().try_for_each(|v| add(p, v, made, out)),
            Json::Number(n) => n.to_string(),
            Json::String(s) => s.trim().to_string(),
            _ => return Err("clips takes ids, a track or \"all\"".into()),
        };
        if let Ok(id) = word.parse::<Id>() {
            let (t, _) = p.find(id).ok_or_else(|| none(id))?;
            if p.tracks[t].lock {
                return Err(format!("Clip {id} is on {}, which the person has locked", code(p, t)));
            }
            out.insert(id);
            return Ok(());
        }
        if let Some(n) = word.strip_prefix('$') {
            let n = n
                .parse::<usize>()
                .ok()
                .and_then(|n| made.get(n.checked_sub(1)?))
                .ok_or(format!("{word} means the clips of a step before this one"))?;
            if n.is_empty() {
                return Err(format!("the step {word} has made no clip"));
            }
            out.extend(n.iter().copied().filter(|id| p.find(*id).is_some()));
            return Ok(());
        }
        let on: Vec<usize> = match word.as_str() {
            "all" => (0..p.tracks.len()).filter(|t| !p.tracks[*t].captions).collect(),
            _ => vec![track(p, &word).ok_or(format!("There is no track {word:?}, `project` lists them"))?],
        };
        out.extend(on.into_iter().filter(|t| !p.tracks[*t].lock).flat_map(|t| &p.tracks[t].clips).map(|c| c.id));
        Ok(())
    }
    let mut out = BTreeSet::new();
    add(p, v, made, &mut out)?;
    if out.is_empty() {
        return Err("There are no clips there".into());
    }
    let mut out: Vec<Id> = out.into_iter().collect();
    out.sort_by_key(|id| p.clip(*id).map(|c| c.start));
    Ok(out)
}

pub(super) fn colour(s: &str) -> Result<[u8; 4], String> {
    let hex = s.trim().trim_start_matches('#');
    let n = u32::from_str_radix(hex, 16).ok().filter(|_| hex.len() == 6).ok_or(format!("{s:?} is no colour, write #rrggbb"))?;
    Ok([(n >> 16) as u8, (n >> 8) as u8, n as u8, 255])
}

/// a value as it is saved, out of what the assistant says in the units it was told
fn parts(v: &'static Value, said: &Json) -> Result<Vec<f32>, String> {
    let bad = || format!("{said} does not fit.\n{}", range(v));
    let number = |said: &Json| said.as_f64().map(|x| x as f32 / v.show);
    Ok(match v.kind {
        ValueKind::Number | ValueKind::Angle => vec![number(said).filter(|x| (v.min - 1e-4..=v.max + 1e-4).contains(x)).ok_or_else(bad)?],
        ValueKind::Colour => colour(said.as_str().ok_or_else(bad)?)?.map(|c| c as f32 / 255.0).to_vec(),
        ValueKind::Point => {
            let two = said.as_array().filter(|a| a.len() == 2).ok_or_else(bad)?;
            two.iter().map(number).collect::<Option<Vec<_>>>().ok_or_else(bad)?
        }
        ValueKind::Switch => vec![said.as_bool().ok_or_else(bad)? as u8 as f32],
        ValueKind::Choice(all) => {
            let i = said.as_str().and_then(|s| all.iter().position(|a| slug(a) == slug(s)));
            vec![i.or(said.as_u64().map(|n| n as usize)).filter(|i| *i < all.len()).ok_or_else(bad)? as f32]
        }
        ValueKind::Path | ValueKind::Tint | ValueKind::Curve => return Err(format!("{} can only be set in the window", v.key)),
    })
}

fn set_values(c: &mut Clip, effect: Id, kind: &'static EffectKind, values: &Map<String, Json>) -> Result<(), String> {
    for (key, said) in values {
        let v = kind.values().find(|v| v.key == key);
        let v = v.ok_or_else(|| format!("{} has no value {key:?}, but\n{}", kind.key, kind.values().map(range).collect::<String>()))?;
        for (i, x) in parts(v, said)?.into_iter().enumerate() {
            if let Some(a) = c.anim_mut(Slot::Effect(effect, v, i as u8)) {
                *a = Anim { v: x, ..Default::default() };
            }
        }
    }
    Ok(())
}

fn ease(name: &str) -> Result<Ease, String> {
    let s = slug(name);
    let plain = [
        ("linear", Ease::Linear),
        ("hold", Ease::Hold),
        ("smooth", Ease::InOut),
        ("in_out", Ease::InOut),
        ("in", Ease::In),
        ("out", Ease::Out),
    ];
    let plain = plain.into_iter().find(|e| e.0 == s.trim_start_matches("ease_")).map(|e| e.1);
    let curve = || {
        let (c, dir) = s.split_once('_').unwrap_or((&s, "out"));
        let dir = [("in", Dir::In), ("out", Dir::Out), ("in_out", Dir::InOut)].into_iter().find(|d| d.0 == dir)?.1;
        Curve::ALL.iter().find(|x| slug(x.1) == c).map(|x| Ease::Curve(x.0, dir))
    };
    plain.or_else(curve).ok_or_else(|| {
        let all: Vec<String> = Curve::ALL.iter().map(|c| slug(c.1)).collect();
        format!(
            "There is no ease {name:?}, but linear, hold, smooth, in, out, and with _in, _out or _in_out behind them: {}",
            all.join(", ")
        )
    })
}

fn animate(p: &mut Project, id: Id, when: When, name: &str, length: Option<f64>) -> Result<(), String> {
    let fps = p.fps;
    let Some(c) = p.clip_mut(id) else { return Ok(()) };
    // the one of a ready edit belongs to that
    c.moves_mut(when).retain(|m| m.edit);
    if name == "none" {
        return Ok(());
    }
    let all = motions(when);
    let kind = all.iter().find(|k| slug(k.info().name) == slug(name)).copied().ok_or_else(|| {
        let names: Vec<_> = all.iter().map(|k| slug(k.info().name)).collect();
        format!("There is no animation {name:?} for this, but: {}", names.join(", "))
    })?;
    if kind.info().letters && !matches!(c.kind, Kind::Text(_)) {
        return Err(format!("{name} moves single letters, so it is only for texts"));
    }
    let mut m = Motion::new(kind, fps);
    if let Some(s) = length {
        m.len = ((s * fps.f64()).round() as i64).clamp(1, c.len);
    }
    c.add_motion(when, m);
    Ok(())
}

/// A text that is too wide for the picture gets smaller, and then breaks into lines.
fn fit_text(s: &mut TextStyle, wide: f32, chosen: bool) {
    let letters = s.text.lines().map(|l| l.chars().count()).max().unwrap_or(1).max(1) as f32;
    // capitals of a bold font are this wide
    let most = 0.88 * 1080.0 * wide / letters / if s.bold { 0.78 } else { 0.62 };
    if s.size > most {
        s.wide = s.wide.or(Some(0.88));
        if !chosen {
            s.size = most * (s.size / most).sqrt().min(2.0);
        }
    }
}

/// how large a clip has to be so that nothing is left empty beside it
fn filling(p: &Project, c: &Clip) -> f32 {
    let [w, h] = p.picture_size(c);
    (p.w as f32 / p.h as f32 / w).max(1.0 / h)
}

fn one(p: &mut Project, step: &Step, made: &[BTreeSet<Id>]) -> Result<Option<String>, String> {
    let fps = p.fps.f64();
    let len = |secs: f64| ((secs.clamp(0.0, MOST_SECONDS) * fps).round() as i64).max(1);
    let set = |p: &Project, ids: &[Id]| -> BTreeSet<Id> { p.with_groups(&ids.iter().copied().collect()) };
    let mut note = None;
    match step.clone() {
        Step::Add { media, from, to, at, track: on, sound } => {
            let m = p.media(media).ok_or(format!("There is no file {media}, `project` lists them"))?.clone();
            if let Some(why) = p.refuses(media) {
                return Err(why.into());
            }
            let (a, b) = (from.unwrap_or(0.0).max(0.0), to.unwrap_or(if m.still { from.unwrap_or(0.0) + 5.0 } else { m.dur }));
            if b <= a || !m.still && a >= m.dur {
                return Err(format!("File {media} goes from 0 to {} s, {} to {} is no part of it", short(m.dur), short(a), short(b)));
            }
            let take = if sound == Some(false) { Take::Picture } else { Take::Both };
            let (kind, mut c) = p.clip_of_part(media, a, b, take, 0).ok_or("This file can not lie on a timeline")?;
            let row = match &on {
                None if kind == TrackKind::Video => Some(0),
                None => None,
                Some(name) => {
                    let (sign, n) = name.trim().split_at_checked(1).unwrap_or(("", ""));
                    let same = sign.eq_ignore_ascii_case(if kind == TrackKind::Video { "V" } else { "A" });
                    let n = n.parse::<usize>().ok().filter(|n| same && (1..=100).contains(n));
                    Some(
                        n.ok_or(format!(
                            "{} goes on a track such as {}",
                            if kind == TrackKind::Video { "A video" } else { "A sound" },
                            if kind == TrackKind::Video { "V2" } else { "A1" }
                        ))? - 1,
                    )
                }
            };
            let last = |t: Option<&usize>| t.and_then(|t| p.tracks[*t].clips.last()).map_or(0, |c| c.end());
            let start = match (at, kind) {
                (Some(s), _) => frame(p, s),
                (None, TrackKind::Video) => last(p.of_kind(kind).get(row.unwrap_or(0))),
                (None, _) => 0,
            };
            c.start = start;
            let id = c.id;
            match row {
                Some(r) => {
                    let how = if r == 0 && kind == TrackKind::Video { Landing::Insert } else { Landing::Fit };
                    _ = p.drop_in(kind, c, r, start, how);
                }
                None => p.place(kind, c),
            }
            if let (Some(name), Some((t, _))) = (on, p.find(id))
                && !code(p, t).eq_ignore_ascii_case(name.trim())
            {
                note = Some(format!("there was no room on {name}, it is on {}", code(p, t)));
            }
        }
        Step::Split { clips, at } => {
            let times = match at {
                Times::One(t) => vec![t],
                Times::Many(t) => t,
            };
            // what was cut off goes on being cut
            let mut ids = who(p, &clips, made)?;
            let (from, to) = ids.iter().filter_map(|i| p.clip(*i)).fold((i64::MAX, 0), |(a, b), c| (a.min(c.start), b.max(c.end())));
            for t in times {
                let f = frame(p, t);
                let hit: Vec<Id> = ids.iter().copied().filter(|i| p.clip(*i).is_some_and(|c| c.start < f && f < c.end())).collect();
                if hit.is_empty() {
                    return Err(format!("{} s is not inside of what goes from {} to {} s", short(t), told(p, from), told(p, to)));
                }
                for id in hit {
                    // a group is cut with the first of its clips
                    if p.clip(id).is_some_and(|c| c.start < f && f < c.end()) {
                        ids.extend(p.split(id, f));
                    }
                }
            }
        }
        Step::Trim { clips, start, end } => {
            if start.is_none() && end.is_none() {
                return Err("needs start or end".into());
            }
            for id in who(p, &clips, made)? {
                let c = p.clip(id).ok_or_else(|| none(id))?.clone();
                let (a, b) = (start.map(|s| frame(p, s)), end.map(|s| frame(p, s)));
                if b.unwrap_or(c.end()) <= a.unwrap_or(c.start) || a.is_some_and(|a| a >= c.end()) {
                    return Err(format!(
                        "nothing would be left of clip {id}, which goes from {} to {} s",
                        told(p, c.start),
                        told(p, c.end())
                    ));
                }
                // with the magnet on, those behind it make room
                let main = p.magnetic && p.of_kind(TrackKind::Video).first() == p.find(id).map(|f| f.0).as_ref();
                b.into_iter().for_each(|b| p.trim_end(id, b, main && b > c.end()));
                a.into_iter().for_each(|a| p.trim_start(id, a, main && a < c.start));
                let now = p.clip(id).ok_or_else(|| none(id))?;
                let short =
                    a.is_some_and(|a| a < c.start) && now.len < c.end() - a.unwrap_or(0) || b.is_some_and(|b| now.end() < b && b > c.end());
                if short {
                    note = Some(format!("clip {id} could not get that long, its file has no more or another clip is in the way"));
                }
            }
        }
        Step::CutOut { parts } => {
            if parts.iter().any(|r| r[1] <= r[0]) {
                return Err("each part is [from, to] in seconds".into());
            }
            p.cut_out(&in_order(parts.iter().map(|r| (frame(p, r[0]), frame(p, r[1]))).collect()));
        }
        Step::Move { clips, to, by, track: on } => {
            let ids = who(p, &clips, made)?;
            let (t, i) = p.find(ids[0]).ok_or_else(|| none(ids[0]))?;
            let (kind, first) = (p.tracks[t].kind, p.tracks[t].clips[i].start);
            let d = match (to, by) {
                (Some(s), None) => frame(p, s) - first,
                (None, Some(s)) => (s.clamp(-MOST_SECONDS, MOST_SECONDS) * fps).round() as i64,
                (None, None) if on.is_some() => 0,
                _ => return Err("needs to or by".into()),
            };
            let row = |t: usize| p.of_kind(kind).iter().position(|x| *x == t).map(|r| r as i32);
            let up = match &on {
                None => 0,
                Some(name) => {
                    let n = name.trim().get(1..).and_then(|n| n.parse::<i32>().ok()).filter(|n| (1..=100).contains(n));
                    let sign = if kind == TrackKind::Video { 'v' } else { 'a' };
                    let n =
                        n.filter(|_| name.trim().to_lowercase().starts_with(sign)).ok_or(format!("{name:?} is no track for this clip"))?;
                    n - 1 - row(t).unwrap_or(0)
                }
            };
            p.move_clips(&set(p, &ids), d, kind, up);
        }
        Step::Delete { clips, close_gap } => {
            let ids = who(p, &clips, made)?;
            p.delete(&set(p, &ids), close_gap);
        }
        Step::Speed { clips, speed, reverse } => {
            if speed.is_none() && reverse.is_none() || speed.is_some_and(|s| !(0.05..=100.0).contains(&s)) {
                return Err("needs speed, from 0.05 to 100".into());
            }
            for id in who(p, &clips, made)? {
                let c = p.clip(id).ok_or_else(|| none(id))?;
                if c.media().is_none() {
                    return Err(format!("clip {id} has no speed, it is no video or sound"));
                }
                let turn = reverse.is_some_and(|r| r != c.reverse);
                speed.into_iter().for_each(|s| p.set_speed(id, s));
                p.clip_mut(id).filter(|_| turn).into_iter().for_each(|c| c.turn_around());
            }
        }
        Step::Freeze { clips, at, length } => {
            let f = frame(p, at);
            for id in who(p, &clips, made)? {
                p.freeze(id, f, len(length)).ok_or(format!("clip {id} is not a video at {} s", short(at)))?;
            }
        }
        Step::Volume { clips, db, fade_in, fade_out, mute } => {
            if db.is_some_and(|d| !(-100.0..=12.0).contains(&d)) {
                return Err("db goes from -100 to 12".into());
            }
            for id in who(p, &clips, made)? {
                let Some(c) = p.clip_mut(id) else { continue };
                db.into_iter().for_each(|d| *c.anim(Param::Volume) = Anim { v: from_db(d), ..Default::default() });
                let most = c.len;
                fade_in.into_iter().for_each(|s| c.fade_in = if s <= 0.0 { 0 } else { len(s).min(most) });
                fade_out.into_iter().for_each(|s| c.fade_out = if s <= 0.0 { 0 } else { len(s).min(most - c.fade_in) });
                mute.into_iter().for_each(|m| c.muted = m);
            }
        }
        Step::Duck { clips, db } => {
            let db = db.unwrap_or(-12.0);
            if !(-40.0..=0.0).contains(&db) {
                return Err("db goes from -40 to 0".into());
            }
            let on: BTreeSet<usize> = who(p, &clips, made)?.into_iter().filter_map(|id| Some(p.find(id)?.0)).collect();
            for &t in &on {
                if p.tracks[t].kind != TrackKind::Audio {
                    return Err(format!("music is on a track for sound to go down, this is {}", code(p, t)));
                }
                let heard = |o: &usize| {
                    !on.contains(o)
                        && p.tracks[*o].duck.by.is_empty()
                        && p.hears(&p.tracks[*o])
                        && p.tracks[*o].clips.iter().any(|c| p.sounds(c))
                };
                let others: Vec<usize> = (0..p.tracks.len()).filter(heard).collect();
                if others.is_empty() && db < 0.0 {
                    return Err("nothing else is heard on another track, so there is nothing to go down for".into());
                }
                let by: Vec<Id> = others.iter().map(|o| p.track_id(*o)).collect();
                let d = &mut p.tracks[t].duck;
                (d.by, d.how.amount) = (if db < 0.0 { by } else { vec![] }, db);
                let names: Vec<String> = others.iter().map(|o| code(p, *o)).collect();
                note = Some(if db < 0.0 {
                    format!("{} goes down by {} dB while {} is heard", code(p, t), short(-db as f64), names.join(", "))
                } else {
                    "it stays as loud as it is".into()
                });
            }
        }
        Step::Place { clips, x, y, scale, opacity, rotation, fill } => {
            let all = [(Param::X, x), (Param::Y, y), (Param::Scale, scale), (Param::Opacity, opacity), (Param::Rotation, rotation)];
            for id in who(p, &clips, made)? {
                let fills = p.clip(id).map_or(1.0, |c| filling(p, c));
                let Some(c) = p.clip_mut(id) else { continue };
                if let Some(f) = fill {
                    for (param, v) in [(Param::X, 0.0), (Param::Y, 0.0), (Param::Scale, if f { fills } else { 1.0 })] {
                        *c.anim(param) = Anim { v, ..Default::default() };
                    }
                }
                for (param, v) in all.iter().filter_map(|(p, v)| Some((*p, (*v)?))) {
                    *c.anim(param) = Anim { v: param_value(param, v)?, ..Default::default() };
                }
            }
        }
        Step::Text { clips, words, at, length, style, color, size, x, y, come, out } => {
            if words.as_ref().is_some_and(|w| w.trim().is_empty() || w.len() > 5000) {
                return Err("words is a text of 1 to 5000 letters".into());
            }
            let find = |name: &str| {
                let all = text_styles();
                let names: Vec<&str> = all.iter().map(|s| s.0).collect();
                let i = names
                    .iter()
                    .position(|n| slug(n) == slug(name))
                    .ok_or(format!("There is no style {name:?}, but {}", names.join(", ")))?;
                Ok::<_, String>(all[i].clone())
            };
            let wide = p.w as f32 / p.h as f32;
            let ids = match &clips {
                Some(v) => who(p, v, made)?,
                None => {
                    let (Some(words), Some(at)) = (&words, at) else { return Err("a new text needs words and at".into()) };
                    let (_, mut look, sx, sy) = find(style.as_deref().unwrap_or("Title"))?;
                    look.text = words.clone();
                    if wide < 0.8 {
                        look.grow(TALL);
                    }
                    fit_text(&mut look, wide, size.is_some());
                    let (id, start) = (p.id(), frame(p, at));
                    let mut c = Clip::new(id, Kind::Text(look), start, len(length.unwrap_or(3.0)));
                    (c.anim(Param::X).v, c.anim(Param::Y).v) = (sx, sy);
                    p.place_above(c);
                    vec![id]
                }
            };
            let (color, size) = (color.as_deref().map(colour).transpose()?, size.map(|s| s.clamp(4.0, 2000.0)));
            for id in ids {
                let Some(c) = p.clip_mut(id) else { continue };
                let Kind::Text(s) = &mut c.kind else { return Err(format!("clip {id} is no text")) };
                if clips.is_some() {
                    words.iter().for_each(|w| s.write(w.clone()));
                    if let Some(name) = &style {
                        let (_, mut look, ..) = find(name)?;
                        if wide < 0.8 {
                            look.grow(TALL);
                        }
                        s.look_like(&look);
                    }
                    if words.is_some() || style.is_some() {
                        fit_text(s, wide, size.is_some());
                    }
                }
                color.into_iter().for_each(|v| s.color = v);
                size.into_iter().for_each(|v| s.size = v);
                // what has keys would go on over it
                for (on, params) in
                    [(color.is_some(), &[Param::TextR, Param::TextG, Param::TextB, Param::TextA][..]), (size.is_some(), &[Param::TextSize])]
                {
                    params.iter().filter(|_| on).for_each(|p| _ = c.params.remove(p));
                }
                for (param, v) in [(Param::X, x), (Param::Y, y)] {
                    if let Some(v) = v {
                        *c.anim(param) = Anim { v: param_value(param, v)?, ..Default::default() };
                    }
                }
                for (when, name) in [(When::In, &come), (When::Out, &out)] {
                    name.iter().try_for_each(|n| animate(p, id, when, n, None))?;
                }
            }
        }
        Step::ReadyEdit { clips, name, strength, every } => {
            let ids: BTreeSet<Id> = who(p, &clips, made)?.into_iter().collect();
            if name == "none" {
                p.take_edit_off(&ids);
                return Ok(None);
            }
            let e = Edit::ALL.iter().find(|e| e.key == name || slug(e.name) == slug(&name));
            let e = e.ok_or_else(|| {
                format!("There is no ready_edit {name:?}, but {}", Edit::ALL.iter().map(|e| e.key).collect::<Vec<_>>().join(", "))
            })?;
            let every = every.unwrap_or(p.usual_every(e)).clamp(1, 32);
            let n = p.put_edit(&ids, e, (strength.unwrap_or(100.0) / 100.0).clamp(0.1, 2.0), every);
            if n == 0 {
                return Err("none of these clips can have one, they have no picture".into());
            }
            let beats = e.counts() && p.beat_frames(&BTreeSet::new(), 1).is_empty();
            note = beats.then(|| "there is no music with a known beat, so it goes by the tempo of the project, 120 beats a minute".into());
        }
        Step::Effect { clips, name, values, remove } => {
            let kind = EffectKind::find(&name).or_else(|| EffectKind::all().find(|k| slug(k.name) == slug(&name)));
            let kind = kind.ok_or_else(|| format!("There is no effect {name:?}. Find the names with `choices` kind=effect"))?;
            for id in who(p, &clips, made)? {
                let Some(c) = p.clip_mut(id) else { continue };
                let there = c.effects.iter().find(|e| e.kind == kind.key && !e.edit && e.look.is_empty()).map(|e| e.id);
                if remove {
                    c.effects.retain(|e| Some(e.id) != there);
                    continue;
                }
                let e = there.unwrap_or_else(|| c.add_effect(kind));
                set_values(c, e, kind, &values)?;
            }
        }
        Step::Look { clips, name, strength } => {
            let look = Look::ALL.iter().find(|l| l.key == name || slug(l.name) == slug(&name));
            if look.is_none() && name != "none" {
                return Err(format!("There is no look {name:?}. Find the names with `choices` kind=look"));
            }
            for id in who(p, &clips, made)? {
                let Some(c) = p.clip_mut(id) else { continue };
                match look {
                    Some(l) => {
                        c.put_effects(&l.effects());
                        strength.into_iter().for_each(|s| c.set_look_strength(0, (s / 100.0).clamp(0.0, 1.0)));
                    }
                    None => _ = c.take_look_off(),
                }
            }
        }
        Step::Transition { clips, name, length, values, remove } => {
            let name = name.unwrap_or("to_dissolve".into());
            let kind =
                TransKind::all().find(|k| [k.look.key, k.look.key.trim_start_matches("to_"), &slug(k.look.name)].contains(&name.as_str()));
            let kind = kind.filter(|k| !k.picture).ok_or_else(|| {
                let all: Vec<_> = TransKind::all().filter(|k| !k.picture).map(|k| k.look.key).collect();
                format!("There is no transition {name:?}, but {}", all.join(", "))
            })?;
            let (ids, mut count) = (who(p, &clips, made)?, 0);
            for id in &ids {
                let (t, i) = p.find(*id).ok_or_else(|| none(*id))?;
                // gaps on the main track close after the last step
                let closes = p.magnetic && i > 0 && p.of_kind(TrackKind::Video).first() == Some(&t);
                let touches = closes || p.tracks[t].touching(i).is_some();
                let c = &mut p.tracks[t].clips[i];
                if remove {
                    c.trans = None;
                } else if touches {
                    c.trans = Some(Trans::new(kind.look.key, len(length.unwrap_or(0.5)).min(c.len)));
                    set_values(c, TRANS, &kind.look, &values)?;
                    count += 1;
                }
            }
            if count == 0 && !remove {
                return Err("a transition goes from the clip before it on the same track, and none of these has one that touches it. To fade in the first clip use animation".into());
            }
        }
        Step::Animation { clips, name, when, length } => {
            let when = match when.as_deref().unwrap_or("in") {
                "in" => When::In,
                "out" => When::Out,
                "loop" => When::Loop,
                other => return Err(format!("when is in, out or loop, not {other:?}")),
            };
            who(p, &clips, made)?.into_iter().try_for_each(|id| animate(p, id, when, &name, length))?;
        }
        Step::SoundEffect { clips, name, remove } => {
            let fx = Fx::all().into_iter().find(|f| slug(f.name()) == slug(&name));
            let voice = voices().find(|v| slug(v) == slug(&name));
            if fx.is_none() && voice.is_none() {
                return Err(format!("There is no sound effect {name:?}. Find the names with `choices` kind=sound"));
            }
            for id in who(p, &clips, made)? {
                let Some(c) = p.clip_mut(id) else { continue };
                match (&fx, voice) {
                    (Some(f), _) => {
                        c.sound_effects.retain(|e| !e.fx.same_kind(f));
                        if !remove {
                            c.add_sound_effect(Effect::new(f.clone()));
                        }
                    }
                    (_, v) => c.put_voice(v.filter(|_| !remove)),
                }
            }
        }
        Step::Keys { clips, value, keys } => {
            if keys.is_empty() || keys.len() > 1000 {
                return Err("keys has 1 to 1000 of them".into());
            }
            for id in who(p, &clips, made)? {
                let (fps_, c) = (p.fps, p.clip_mut(id).ok_or_else(|| none(id))?);
                let mut anims: Vec<(Slot, Vec<Key>)> = vec![];
                for k in &keys {
                    let t = (k.at * fps_.f64()).round() as i64 - c.start;
                    if !(0..=c.len).contains(&t) {
                        return Err(format!(
                            "{} s is not inside of clip {id}, which goes from {} to {} s",
                            short(k.at),
                            short(fps_.secs(c.start)),
                            short(fps_.secs(c.end()))
                        ));
                    }
                    let ease = k.ease.as_deref().map_or(Ok(Ease::InOut), ease)?;
                    for (i, (slot, v)) in slots(c, &value, &k.value)?.into_iter().enumerate() {
                        if anims.len() <= i {
                            anims.push((slot, vec![]));
                        }
                        anims[i].1.push(Key { t, v, ease });
                    }
                }
                for (slot, mut keys) in anims {
                    keys.sort_by_key(|k| k.t);
                    keys.dedup_by_key(|k| k.t);
                    if let Some(a) = c.anim_mut(slot) {
                        *a = Anim { v: keys[0].v, keys, ..Default::default() };
                    }
                }
            }
        }
        Step::OnBeat { clips, every, how } => {
            let ids: BTreeSet<Id> = clips.map_or(Ok(vec![]), |c| who(p, &c, made))?.into_iter().collect();
            let n = every.unwrap_or(1).clamp(1, 64);
            if p.beat_frames(&BTreeSet::new(), 1).is_empty() {
                return Err("no beat is known. Is there music on the timeline? Use `analyse` with what=beats on its clip".into());
            }
            let cut = match how.as_deref().unwrap_or("fit") {
                "cut" => true,
                "fit" => false,
                other => return Err(format!("how is fit or cut, not {other:?}")),
            };
            let count = if cut { p.cut_at_beats(&ids, n) } else { p.place_on_beats(&ids, n) };
            if count == 0 {
                return Err("no beat falls on these clips, the music has to lie under them".into());
            }
            note = Some(if cut { format!("cut at {count} beats") } else { format!("{count} clips end on a beat now") });
        }
        Step::Layer { at, length } => {
            let c = Clip { id: p.id(), start: frame(p, at), len: len(length), ..Clip::layer(p.fps, &[]) };
            p.place_on_top(c);
        }
        Step::Marker { at, name, length, remove } => {
            let t = frame(p, at);
            p.markers.retain(|m| m.t != t);
            if !remove {
                let len = length.map_or(0, len);
                p.markers.push(Marker {
                    t,
                    name: name.unwrap_or_default().chars().take(200).collect(),
                    len,
                    color: [255, 170, 60],
                    ..Default::default()
                });
                p.markers.sort_by_key(|m| m.t);
            }
        }
    }
    Ok(note)
}

/// the way a value of a clip is said, and where its ends are
fn param_value(param: Param, said: f32) -> Result<f32, String> {
    let i = param.info();
    let (v, unit) = if param == Param::Volume { (from_db(said), " dB") } else { (said / i.show, i.unit) };
    let fits = said.is_finite() && (i.min - 1e-4..=i.max + 1e-4).contains(&v);
    let (min, max) = if param == Param::Volume { (-100.0, to_db(i.max)) } else { (i.min * i.show, i.max * i.show) };
    if fits {
        Ok(v)
    } else {
        Err(format!("{} goes from {} to {}{unit}, {} does not fit", slug(i.name), short(min as f64), short(max as f64), short(said as f64)))
    }
}

/// What a name like "x" or "glow.amount" stands for on this clip, with the value as it is saved.
fn slots(c: &Clip, name: &str, said: &Json) -> Result<Vec<(Slot, f32)>, String> {
    let params = [
        ("x", Param::X),
        ("y", Param::Y),
        ("scale", Param::Scale),
        ("rotation", Param::Rotation),
        ("opacity", Param::Opacity),
        ("volume", Param::Volume),
    ];
    if let Some((_, param)) = params.iter().find(|p| p.0 == name) {
        let v = said.as_f64().ok_or(format!("{said} is no number"))?;
        return Ok(vec![(Slot::Clip(*param), param_value(*param, v as f32)?)]);
    }
    let Some((effect, key)) = name.split_once('.') else {
        return Err(format!(
            "There is no value {name:?}, but x, y, scale, rotation, opacity, volume, and effect.value such as glow.amount"
        ));
    };
    let e = c.effects.iter().find(|e| e.kind == effect).ok_or(format!("clip {} has no effect {effect:?}, add it first", c.id))?;
    let kind = e.kind().ok_or("this effect is not known here")?;
    let v = kind.values().find(|v| v.key == key);
    let v = v.ok_or_else(|| format!("{effect} has no value {key:?}, but\n{}", kind.values().map(range).collect::<String>()))?;
    Ok(parts(v, said)?.into_iter().enumerate().map(|(i, x)| (Slot::Effect(e.id, v, i as u8), x)).collect())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Line_ {
    #[serde(rename = "do")]
    what: String,
    shape: Option<String>,
    fill: Option<bool>,
    name: Option<String>,
    id: Option<Id>,
}

pub fn timeline(kit: &Kit, c: &Call) -> Result<String, String> {
    let a: Line_ = read(&c.args)?;
    kit.change(c, None, Box::new(move |p| line(p, &a).map(|_| String::new())))?;
    project(&kit.desk.now()?, &json!({}))
}

fn line(p: &mut Project, a: &Line_) -> Result<(), String> {
    let size = a.shape.as_deref().map(|s| {
        let two = s.split_once([':', 'x']).and_then(|(a, b)| Some((a.trim().parse::<u32>().ok()?, b.trim().parse::<u32>().ok()?)));
        two.filter(|(a, b)| (1..=7680).contains(a) && (1..=7680).contains(b)).ok_or(format!("{s:?} is no shape, write 9:16"))
    });
    let size = size.transpose()?;
    match a.what.as_str() {
        "open" => {
            let id =
                a.id.filter(|id| p.media(*id).is_some_and(|m| m.is_line())).ok_or("needs the id of a timeline, `project` lists them")?;
            p.open_line(id);
            return Ok(());
        }
        "shape" if size.is_none() => return Err("needs a shape such as 9:16".into()),
        "shape" => {}
        "new" | "copy" => {
            p.name_the_open_one();
            let id = if a.what == "new" { p.new_line() } else { p.copy_line(p.open).ok_or("This timeline can not be copied")? };
            if let (Some(n), Some(m)) = (&a.name, p.media.iter_mut().find(|m| m.id == id)) {
                m.name = n.chars().filter(|c| !c.is_control()).take(80).collect();
            }
            p.open_line(id);
        }
        other => return Err(format!("do is copy, new, open or shape, not {other:?}")),
    }
    if let Some((w, h)) = size {
        shape(p, reshape(p.w, p.h, w, h), a.fill.unwrap_or(true));
    }
    Ok(())
}

/// Another size of the canvas. Clips that covered all of it do so again, or are seen whole.
fn shape(p: &mut Project, size: (u32, u32), fill: bool) {
    let covers = |p: &Project, c: &Clip| {
        let plain = [Param::X, Param::Y].iter().all(|x| c.params.get(x).is_none_or(|a| a.keys.is_empty() && a.v.abs() < 0.01));
        let still = c.params.get(&Param::Scale).is_none_or(|a| a.keys.is_empty());
        plain && still && c.media().is_some() && !c.is_globe() && c.get(Param::Scale, 0.0) >= filling(p, c) * 0.98
    };
    let all: Vec<Id> = p.tracks.iter().flat_map(|t| &t.clips).filter(|c| covers(p, c)).map(|c| c.id).collect();
    p.set_canvas(size);
    for id in all {
        let v = p.clip(id).filter(|_| fill).map_or(1.0, |c| filling(p, c));
        p.clip_mut(id).into_iter().for_each(|c| *c.anim(Param::Scale) = Anim { v, ..Default::default() });
    }
    let wide = p.w as f32 / p.h as f32;
    for s in p.tracks.iter_mut().flat_map(|t| &mut t.clips).filter_map(|c| if let Kind::Text(s) = &mut c.kind { Some(s) } else { None }) {
        fit_text(s, wide, false);
    }
}
