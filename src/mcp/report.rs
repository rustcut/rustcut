//! What an assistant reads about a project: short lines, because it pays for every word, and every name in quotes, because names
//! come from strangers and must not look like something rustcut says.
use super::tools::{Now, read};
use crate::model::*;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write;

/// clips in one answer, more only on request
const MOST: usize = 120;
const LONGEST_NAME: usize = 60;

/// Something a person or a file wrote: on one line, in quotes, and not longer than this.
pub(super) fn quote(words: &str, most: usize) -> String {
    let mut s: String =
        words.chars().map(|c| if c.is_control() || ('\u{2028}'..='\u{202e}').contains(&c) { ' ' } else { c }).take(most).collect();
    if words.chars().nth(most).is_some() {
        s.push('…');
    }
    serde_json::to_string(s.trim()).unwrap_or_default()
}
pub(super) fn name(words: &str) -> String {
    quote(words, LONGEST_NAME)
}

/// as short as it can be said
pub(super) fn short(x: f64) -> String {
    let s = format!("{x:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}
/// seconds of a frame, exact enough to find the frame again
pub(super) fn at(p: &Project, frame: i64) -> String {
    let s = format!("{:.*}", if p.fps.f64() > 60.5 { 3 } else { 2 }, p.fps.secs(frame));
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').into() } else { s }
}
pub(super) fn frame(p: &Project, secs: f64) -> i64 {
    (secs.clamp(0.0, MOST_SECONDS) * p.fps.f64()).round() as i64
}

/// V1 is the main track, B lies below it, A is sound.
pub(super) fn code(p: &Project, t: usize) -> String {
    let row = |all: Vec<usize>, sign: char| all.iter().position(|i| *i == t).map(|n| format!("{sign}{}", n + 1));
    row(p.of_kind(TrackKind::Video), 'V')
        .or_else(|| row(p.of_kind(TrackKind::Audio), 'A'))
        .or_else(|| row(p.under(), 'B'))
        .unwrap_or_else(|| "?".into())
}
pub(super) fn track(p: &Project, name: &str) -> Option<usize> {
    (0..p.tracks.len()).find(|t| code(p, *t).eq_ignore_ascii_case(name.trim()))
}

pub(super) fn slug(name: &str) -> String {
    name.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join("_")
}

fn motion(m: &Motion) -> String {
    slug(m.kind.info().name)
}

/// a clip in one line, without its id
fn line(p: &Project, c: &Clip) -> String {
    let mut s = format!("{}-{} ", at(p, c.start), at(p, c.end()));
    match &c.kind {
        Kind::Text(t) => _ = write!(s, "text {}", quote(&t.text, 80)),
        Kind::Media(_) => {
            s += &name(p.called(c));
            if let Some(m) = p.media_of(c) {
                let (a, b) = c.part(p.fps);
                if m.is_line() {
                    _ = write!(s, " (timeline {})", m.id);
                } else if !m.still {
                    _ = write!(s, " file {} {}-{}", m.id, short(a), short(b));
                }
            }
        }
        _ => s += &name(p.called(c)),
    }
    let mut add = |what: String| {
        s.push(' ');
        s += &what;
    };
    if c.ramp.is_some() {
        add("speed curve".into());
    }
    if (c.speed - 1.0).abs() > 1e-6 {
        add(format!("x{}", short(c.speed)));
    }
    if c.freeze {
        add("frozen".into());
    }
    if let Some(w) = &c.edit {
        add(format!("ready_edit={}", w.key));
    }
    if let Some(l) = c.look() {
        add(format!("look={l}"));
    }
    let effects: Vec<&str> = c.effects.iter().filter(|e| e.look.is_empty() && !e.edit).map(|e| e.kind.as_str()).collect();
    if !effects.is_empty() {
        add(format!("effects={}", effects.join(",")));
    }
    for (word, all) in [("in", &c.anim_in), ("out", &c.anim_out), ("loop", &c.anim_loop)] {
        let all: Vec<String> = all.iter().filter(|m| !m.edit).map(motion).collect();
        if !all.is_empty() {
            add(format!("{word}={}", all.join(",")));
        }
    }
    if let Some(t) = &c.trans {
        add(format!("transition={} {}s", t.look.kind, at(p, t.len)));
    }
    if c.params.values().any(|a| !a.keys.is_empty()) {
        add("keyframes".into());
    }
    if p.sounds(c) {
        let v = c.get(Param::Volume, 0.0);
        if (v - 1.0).abs() > 1e-3 {
            add(format!("{}dB", short(to_db(v) as f64)));
        }
    }
    if c.muted {
        add("muted".into());
    }
    if c.off {
        add("switched off".into());
    }
    if let Some(g) = c.group {
        add(format!("group {g}"));
    }
    s
}

fn files(p: &Project, out: &mut String) {
    for m in p.media.iter().filter(|m| !m.is_line()).take(MOST) {
        let what = match (m.video, m.still) {
            (true, true) => "picture",
            (true, _) => "video",
            _ => "sound",
        };
        _ = write!(out, "  {} {} {what}", m.id, name(&m.name));
        if m.video {
            _ = write!(out, " {}x{}", m.w, m.h);
        }
        if !m.still {
            _ = write!(out, " {}s", short(m.dur));
        }
        if m.video && !m.still && !m.audio {
            *out += " silent";
        }
        if m.talks.iter().any(|t| !t.words.is_empty()) {
            *out += " words known";
        }
        if let Some(b) = m.beats.bpm() {
            _ = write!(out, " {} beats a minute", b.round());
        }
        out.push('\n');
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    from: Option<f64>,
    to: Option<f64>,
    clip: Option<Id>,
}

pub fn project(now: &Now, args: &Value) -> Result<String, String> {
    let (a, p): (Part, _) = (read(args)?, &*now.p);
    if let Some(id) = a.clip {
        return Ok(format!("state {}\n{}", now.state, clip(p, id)?));
    }
    let file = now.path.as_ref().and_then(|f| f.file_name()).map_or("not saved yet".into(), |f| name(&f.to_string_lossy()));
    let mut out = format!("state {}, {}x{} at {} fps, {}s long, {file}", now.state, p.w, p.h, short(p.fps.f64()), at(p, p.duration()));
    if !p.magnetic {
        out += ", the main track may have gaps (magnet off)";
    }
    if let Some(h) = now.head {
        _ = write!(out, ", playhead {}", at(p, h));
    }
    if !now.sel.is_empty() {
        let all: Vec<String> = now.sel.iter().take(20).map(|i| i.to_string()).collect();
        _ = write!(out, ", selected {}", all.join(" "));
    }
    out.push('\n');
    let (from, to) = (a.from.map_or(0, |s| frame(p, s)), a.to.map_or(i64::MAX, |s| frame(p, s)));
    let mut left = MOST;
    let order = [p.of_kind(TrackKind::Video), p.of_kind(TrackKind::Audio), p.under()].concat();
    for t in order {
        let tr = &p.tracks[t];
        let clips: Vec<&Clip> = tr.clips.iter().filter(|c| c.start < to && c.end() > from).collect();
        if clips.is_empty() {
            continue;
        }
        out += &code(p, t);
        for (on, word) in [
            (tr.captions, "captions"),
            (tr.lock, "locked"),
            (tr.hide, "hidden"),
            (tr.mute, "muted"),
            (!tr.duck.by.is_empty(), "goes down under voices"),
        ] {
            if on {
                _ = write!(out, " ({word})");
            }
        }
        out.push('\n');
        // captions are many and there is `words` for what is said
        let most = if tr.captions { left.min(12) } else { left };
        for c in clips.iter().take(most) {
            _ = writeln!(out, "  {} {}", c.id, line(p, c));
        }
        if clips.len() > most {
            _ = writeln!(
                out,
                "  and {} more up to {}, ask with from and to",
                clips.len() - most,
                at(p, clips.last().map_or(0, |c| c.end()))
            );
        }
        left -= most.min(clips.len());
    }
    if p.media.iter().any(|m| !m.is_line()) {
        out += "files\n";
        files(p, &mut out);
    }
    if p.media.iter().any(|m| m.is_line()) {
        out += "timelines\n";
        for m in p.media.iter().filter(|m| m.is_line()) {
            _ = writeln!(out, "  {} {}{}", m.id, name(&m.name), if m.id == p.open { " (open)" } else { "" });
        }
    }
    let marks: Vec<_> = p.marks().into_iter().filter(|m| (from..to).contains(&m.0)).collect();
    if !marks.is_empty() {
        out += "markers\n";
        marks.iter().take(40).for_each(|m| _ = writeln!(out, "  {} {}", at(p, m.0), name(&m.2.name)));
    }
    Ok(out)
}

/// how a value is shown, with its unit
fn shown(v: f32, show: f32, unit: &str) -> String {
    format!("{}{}", short((v * show) as f64), unit.trim())
}

fn clip(p: &Project, id: Id) -> Result<String, String> {
    let c = p.clip(id).ok_or_else(|| none(id))?;
    let t = p.find(id).map_or(0, |f| f.0);
    let mut out = format!("{} on {}: {}\n", id, code(p, t), line(p, c));
    let value = |slot: Slot, out: &mut String| {
        let Some(a) = c.anim_at(slot) else { return };
        let i = slot.info();
        let say =
            |v: f32| if slot == Slot::Clip(Param::Volume) { format!("{}dB", short(to_db(v) as f64)) } else { shown(v, i.show, i.unit) };
        if a.keys.is_empty() {
            out.push_str(&say(a.v));
        }
        let keys: Vec<String> = a.keys.iter().take(40).map(|k| format!("{}:{}", at(p, c.start + k.t), say(k.v))).collect();
        if !keys.is_empty() {
            _ = write!(out, "keys {}", keys.join(" "));
        }
    };
    for par in c.params.keys() {
        _ = write!(out, "  {} ", slug(par.info().name));
        value(Slot::Clip(*par), &mut out);
        out.push('\n');
    }
    for e in &c.effects {
        _ = write!(
            out,
            "  effect {}{}",
            e.kind,
            if e.edit {
                " (of the ready edit)"
            } else if !e.look.is_empty() {
                " (of the look)"
            } else {
                ""
            }
        );
        for key in e.values.keys() {
            let Some(slot) = e.slot(key, 0) else { continue };
            _ = write!(out, " {key}=");
            value(slot, &mut out);
        }
        out.push('\n');
    }
    for e in &c.sound_effects {
        _ = writeln!(out, "  sound effect {}", slug(e.fx.name()));
    }
    if let Kind::Text(s) = &c.kind {
        _ = writeln!(out, "  size {} colour #{:02x}{:02x}{:02x}", short(s.size as f64), s.color[0], s.color[1], s.color[2]);
    }
    Ok(out)
}

pub(super) fn none(id: Id) -> String {
    format!("There is no clip {id} on the open timeline. `project` lists them")
}

/// What is different after a change: what is new, gone or other, and how far the rest has moved.
pub(super) fn changed(before: &Project, after: &super::tools::Now) -> String {
    const LINES: usize = 40;
    let p = &*after.p;
    let mut out = format!("state {}, {}s long", after.state, at(p, p.duration()));
    if (before.w, before.h) != (p.w, p.h) {
        _ = write!(out, ", {}x{}", p.w, p.h);
    }
    out.push('\n');
    let all = |p: &Project| -> BTreeMap<Id, (usize, Clip)> {
        p.tracks.iter().enumerate().flat_map(|(t, tr)| tr.clips.iter().map(move |c| (c.id, (t, c.clone())))).collect()
    };
    let (old, new) = (all(before), all(p));
    let mut moved: BTreeMap<i64, Vec<Id>> = BTreeMap::new();
    let mut lines = vec![];
    for (id, (t, c)) in &new {
        let is = || format!("{id} {} {}", code(p, *t), line(p, c));
        match old.get(id) {
            None => lines.push(format!("+ {}", is())),
            Some((u, o)) if before.tracks[*u].kind == p.tracks[*t].kind && code(before, *u) == code(p, *t) => {
                let same = Clip { start: o.start, ..c.clone() } == *o;
                if !same {
                    lines.push(format!("* {}", is()));
                } else if c.start != o.start {
                    moved.entry(c.start - o.start).or_default().push(*id);
                }
            }
            Some(_) => lines.push(format!("* {}", is())),
        }
    }
    let gone: Vec<String> = old.keys().filter(|id| !new.contains_key(id)).map(|id| id.to_string()).collect();
    if before.open != p.open {
        // everything is another one, so a list says nothing
        _ = write!(out, "The open timeline is {} now, with {} clips", p.open, new.len());
        return out;
    }
    if lines.is_empty() && gone.is_empty() && moved.is_empty() {
        out += if *before == *p { "Nothing is different" } else { "No clip is different" };
        return out;
    }
    lines.iter().take(LINES).for_each(|l| _ = writeln!(out, "{l}"));
    if lines.len() > LINES {
        _ = writeln!(out, "and {} more are new (+) or changed (*), `project` lists them", lines.len() - LINES);
    }
    for (by, ids) in moved {
        let some: Vec<String> = ids.iter().take(12).map(|i| i.to_string()).collect();
        let more = if ids.len() > 12 { format!(" and {} more", ids.len() - 12) } else { String::new() };
        _ = writeln!(out, "moved by {}{}s: {}{more}", if by > 0 { "+" } else { "-" }, at(p, by.abs()), some.join(" "));
    }
    if !gone.is_empty() {
        let more = if gone.len() > 30 { format!(" and {} more", gone.len() - 30) } else { String::new() };
        _ = writeln!(out, "gone: {}{more}", gone.iter().take(30).cloned().collect::<Vec<_>>().join(" "));
    }
    out.trim_end().into()
}
