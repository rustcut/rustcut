//! Several recordings of one moment (takes), and how the files of a recording go onto tracks.
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// One take of a clip. File, moment, sound track and repairs belong to it, everything else to the place on the timeline.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Recorded {
    pub media: Id,
    /// the moment that is second 0 of the first take is this second here
    pub at: f64,
    /// The one that is shown, several can be parts of one file. What it says about sound and repairs is old, the clip knows it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on: bool,
    /// First and last second of the file it showed as a clip of its own. None when it was recorded for this very moment:
    /// then it keeps to it, and a short one is silent at its end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<(f64, f64)>,
    /// How many frames the clip has because this take has no more, and how many it had before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short: Option<(i64, i64)>,
    #[serde(default, skip_serializing_if = "at_first")]
    pub sound: u8,
    #[serde(default, skip_serializing_if = "at_both")]
    pub side: Channel,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repairs: Vec<Repair>,
}

fn at_first(sound: &u8) -> bool {
    *sound == 0
}
fn at_both(side: &Channel) -> bool {
    *side == Channel::Both
}

impl Recorded {
    pub fn of(media: Id, at: f64) -> Recorded {
        Recorded { media, at, ..Default::default() }
    }
    /// an older rustcut would forget something of it
    pub(super) fn is_new(&self) -> bool {
        Recorded { on: false, ..self.clone() } != Recorded::of(self.media, self.at)
    }
}

impl Clip {
    /// which of its takes is shown
    pub fn take(&self) -> Option<usize> {
        let shown = |t: &Recorded| self.kind == Kind::Media(t.media);
        self.takes.iter().position(|t| t.on && shown(t)).or_else(|| self.takes.iter().position(shown))
    }

    /// everything it can show, as takes of a place that shows this clip
    fn as_takes(&self, fps: Fps) -> Vec<Recorded> {
        let Some(media) = self.media() else { return vec![] };
        let (from, to) = self.part(fps);
        let own = Recorded {
            on: true,
            part: Some((from.max(0.0), to.max(0.0))),
            sound: self.sound,
            side: self.side,
            repairs: self.repairs.clone(),
            ..Recorded::of(media, self.src_in)
        };
        let Some(now) = self.take() else { return vec![own] };
        let was = self.takes[now].at;
        let mut all = self.takes.clone();
        for t in &mut all {
            let d = t.at - was;
            t.at = self.src_in + d;
            t.part = t.part.or(Some(((from + d).max(0.0), (to + d).max(0.0))));
        }
        all[now] = own;
        all
    }

    /// As it would be with another take, when nothing is in its way. `room` is how many frames it can have.
    pub fn with_take(&self, p: &Project, n: usize, room: i64) -> Option<Clip> {
        let (m, fps) = (p.media(self.takes.get(n)?.media)?, p.fps);
        let mut c = self.clone();
        let (at, mut whole) = match c.take() {
            Some(now) => {
                let old = &mut c.takes[now];
                (old.on, old.sound, old.side, old.repairs) = (false, c.sound, c.side, std::mem::take(&mut c.repairs));
                (old.at, old.short.take().filter(|s| s.0 == c.len).map(|s| s.1))
            }
            None => (c.src_in, None),
        };
        let new = &mut c.takes[n];
        (new.on, c.kind, c.sound, c.side) = (true, Kind::Media(m.id), new.sound, new.side);
        c.repairs = std::mem::take(&mut new.repairs);
        let (want, free) = (c.src_in + new.at - at, new.part.is_some());
        c.move_source(want.max(0.0) - c.src_in);
        if let Some(whole) = whole {
            c.set_end(whole.min(room), fps);
        }
        // the end of a clip can lie between two pictures of its file
        let past = c.part(fps).1 - m.dur > fps.secs(1) * c.speed;
        if free && past && !m.still && !m.loops && !c.freeze && !c.remapped() {
            let fits = c.back_into(m.dur, fps).max(1);
            if fits < c.len {
                let was = *whole.get_or_insert(c.len);
                c.set_end(fits, fps);
                c.takes[n].short = Some((fits, was));
            }
        }
        c.takes[n].at += c.src_in - want;
        Some(c)
    }

    /// The take that is shown is of another file now. `was` is where the clip began in the old one.
    pub(super) fn took(&mut self, take: Option<usize>, media: Id, was: f64, fps: Fps) {
        let (part, from) = (self.part(fps), self.src_in);
        if let Some(t) = take.and_then(|n| self.takes.get_mut(n)) {
            t.part = t.part.map(|_| (part.0.max(0.0), part.1.max(0.0)));
            (t.media, t.at, t.on, t.short) = (media, t.at + from - was, true, None);
        }
    }

    /// Another length that begins at the same second of the file, also when it plays backwards.
    fn set_end(&mut self, len: i64, fps: Fps) {
        let from = self.src_in;
        self.set_tail(len, fps);
        self.src_in = from;
    }

    /// Not longer than what its file has from here on. Only a take of one moment may be, it is silent at the end.
    fn within(&mut self, m: &Media, fps: Fps) {
        let free = m.still || m.loops || self.freeze || self.remapped() || self.ramp.as_ref().is_some_and(|r| r.keep);
        let has = ((self.run_to(m.dur) * fps.f64() + 0.01).floor() as i64).max(1);
        if !free && has < self.len {
            self.set_end(has, fps);
        }
    }

    /// Goes back in its file when it shows what comes after the end. Returns how many frames it can have from there.
    pub(super) fn back_into(&mut self, dur: f64, fps: Fps) -> i64 {
        let over = if self.remapped() { 0.0 } else { self.part(fps).1.max(self.src_in + fps.secs(1)) - dur };
        self.move_source(-over.clamp(0.0, self.src_in));
        if self.freeze || self.remapped() { self.len } else { (self.run_to(dur) * fps.f64() + 0.01).floor() as i64 }
    }

    pub(super) fn tidy_takes(&mut self, media: &BTreeSet<Id>) {
        let good = |s: f64| s.is_finite() && s.abs() < 1e7;
        self.takes.retain(|t| media.contains(&t.media) && good(t.at));
        self.takes.truncate(TAKES_MOST.most);
        for t in &mut self.takes {
            t.part = t.part.filter(|p| good(p.0) && good(p.1) && 0.0 <= p.0 && p.0 <= p.1);
            t.short = t.short.filter(|s| 0 < s.0 && s.0 < s.1 && s.1 < FAR);
            tidy_repairs(&mut t.repairs);
        }
    }
}

impl Project {
    /// The clip and those of its group that change their take with it, like its detached sound. The picture comes first.
    fn stack(&self, id: Id) -> Vec<Id> {
        let Some(c) = self.clip(id) else { return vec![] };
        let along = |o: &Clip| {
            let both = o.group.is_some() && o.group == c.group && o.takes.len() == c.takes.len();
            both && o.takes.iter().zip(&c.takes).all(|(a, b)| a.part.is_some() && b.part.is_some())
        };
        let on = |k: TrackKind| self.tracks.iter().filter(move |t| t.kind == k).flat_map(|t| &t.clips);
        on(TrackKind::Video).chain(on(TrackKind::Audio)).filter(|o| o.id == id || along(o)).map(|o| o.id).collect()
    }

    /// Shows take `n` of a clip, with the detached sound that belongs to it. The place stays as long as it is, unless the file has
    /// less than that, and is as long as before again with the next take that has enough.
    pub fn choose_take(&mut self, id: Id, n: usize) -> Result<(), &'static str> {
        let all = self.stack(id);
        for id in &all {
            let (t, i) = self.edit(*id).ok_or("This clip, or its sound, is on a locked track")?;
            let c = &self.tracks[t].clips[i];
            c.takes.get(n).and_then(|t| self.media(t.media)).ok_or("There is no such take")?;
            if !self.has(c, n, self.tracks[t].kind) {
                return Err("This take has no sound, and here the sound is a clip of its own");
            }
        }
        for id in all {
            self.show_take(self.find(id).expect("it was there just now"), n);
        }
        Ok(())
    }

    /// has take `n` something for such a track?
    fn has(&self, c: &Clip, n: usize, kind: TrackKind) -> bool {
        let m = c.takes.get(n).and_then(|t| self.media(t.media));
        m.is_some_and(|m| if kind == TrackKind::Audio { m.audio } else { m.video })
    }

    fn show_take(&mut self, (t, i): (usize, usize), n: usize) {
        let pushes = self.magnetic && self.of_kind(TrackKind::Video).first() == Some(&t);
        let (c, next) = (&self.tracks[t].clips[i], self.tracks[t].clips.get(i + 1));
        let room = next.filter(|_| !pushes).map_or(FAR, |n| n.start - c.start);
        let Some(new) = c.with_take(self, n, room).filter(|_| c.take() != Some(n)) else { return };
        let d = new.len - c.len;
        self.tracks[t].clips[i] = new;
        if pushes {
            self.tracks[t].clips[i + 1..].iter_mut().for_each(|c| c.start += d);
        }
    }

    /// The take after the one that is shown, or before it with `by` -1, for each of these clips that has several.
    pub fn next_take(&mut self, ids: &BTreeSet<Id>, by: i64) -> Result<(), &'static str> {
        let (mut done, mut out) = (BTreeSet::new(), Err("Put several clips together as takes first"));
        for id in ids {
            let Some(c) = self.clip(*id).filter(|c| c.takes.len() > 1 && !done.contains(id)) else { continue };
            let (now, count) = (c.take().unwrap_or(0) as i64, c.takes.len() as i64);
            done.extend(self.stack(*id));
            let mut tries = (1..count).map(|k| self.choose_take(*id, (now + by * k).rem_euclid(count) as usize));
            let first = tries.next().expect("there are two");
            let went = if first.is_ok() { first } else { tries.find(|r| r.is_ok()).unwrap_or(first) };
            out = out.or(went);
        }
        out
    }

    pub fn drop_take(&mut self, id: Id, n: usize) {
        let Some(c) = self.clip(id).filter(|c| n < c.takes.len() && c.takes.len() > 1) else { return };
        if c.take() == Some(n) && self.choose_take(id, if n > 0 { n - 1 } else { 1 }).is_err() {
            return;
        }
        for id in self.stack(id) {
            if let Some((t, i)) = self.edit(id) {
                self.tracks[t].clips[i].takes.remove(n);
            }
        }
    }

    /// Makes several clips one, at the place of the first and with all it has. The others are its takes. Clips that are grouped
    /// are one take together, so a picture and its detached sound stay together. Returns what is left of them.
    pub fn put_takes(&mut self, ids: &BTreeSet<Id>) -> Result<BTreeSet<Id>, &'static str> {
        let all = self.with_groups(ids);
        let mut whole: Vec<(Id, Vec<(usize, usize)>)> = vec![];
        for (t, i) in all.iter().filter_map(|id| self.find(*id)) {
            let c = &self.tracks[t].clips[i];
            if self.tracks[t].lock {
                return Err("One of these clips is on a locked track");
            }
            if self.media_of(c).is_none_or(|m| m.is_line()) {
                return Err("Only videos, pictures and sounds can be takes, no texts and no compound clips");
            }
            // both kinds of numbers come from one counter
            let key = c.group.unwrap_or(c.id);
            match whole.iter_mut().find(|w| w.0 == key) {
                Some(w) => w.1.push((t, i)),
                None => whole.push((key, vec![(t, i)])),
            }
        }
        let mut whole: Vec<_> = whole.into_iter().map(|w| w.1).collect();
        if let [one] = &whole[..] {
            whole = one.iter().map(|at| vec![*at]).collect();
        }
        if whole.len() < 2 {
            return Err("Select two or more clips first, they become takes of one place");
        }
        let sound = |at: &(usize, usize)| self.tracks[at.0].kind == TrackKind::Audio;
        whole.iter_mut().for_each(|w| w.sort_by_key(|at| (sound(at), *at)));
        whole.sort_by_key(|w| (w.iter().map(|at| self.tracks[at.0].clips[at.1].start).min(), w[0]));
        if whole.iter().any(|w| !w.iter().map(sound).eq(whole[0].iter().map(sound))) {
            return Err(if whole.iter().all(|w| w.len() == 1) {
                "A picture and a sound can't be takes of each other"
            } else {
                "Some of these clips have their sound beside them and others don't. Detach it from all of them, or from none"
            });
        }
        let mut made = vec![];
        for k in 0..whole[0].len() {
            let takes = whole.iter().flat_map(|w| self.tracks[w[k].0].clips[w[k].1].as_takes(self.fps));
            let mut takes: Vec<Recorded> = takes.collect();
            if takes.len() > TAKES_MOST.most {
                return Err(TAKES_MOST.says);
            }
            let shown = takes.iter().position(|t| t.on).unwrap_or(0);
            takes.iter_mut().enumerate().for_each(|(i, t)| t.on = i == shown);
            takes[shown].repairs = vec![];
            made.push((whole[0][k], takes));
        }
        let mut left = BTreeSet::new();
        for ((t, i), takes) in made {
            self.tracks[t].clips[i].takes = takes;
            left.insert(self.tracks[t].clips[i].id);
        }
        self.delete(&all.difference(&left).copied().collect(), false);
        Ok(left)
    }

    /// Every take as a clip of its own again. The one that is shown stays, the others come behind it with the part they had, or on
    /// other tracks when there is no room. Those that were recorded for this moment lie above each other. Returns all of them.
    pub fn spread_takes(&mut self, ids: &BTreeSet<Id>) -> BTreeSet<Id> {
        let (mut out, mut done, fps) = (BTreeSet::new(), BTreeSet::new(), self.fps);
        let main = self.of_kind(TrackKind::Video).first().copied().filter(|_| self.magnetic);
        for id in ids {
            let all = self.stack(*id);
            if done.contains(id) || all.iter().any(|id| self.edit(*id).is_none()) {
                continue;
            }
            done.extend(all.iter().copied());
            let clips: Vec<Clip> = all.iter().filter_map(|id| self.clip(*id)).filter(|c| c.takes.len() > 1).cloned().collect();
            let Some(first) = clips.first() else { continue };
            let (now, mut at) = (first.take(), first.end());
            let mut rows: Vec<Vec<Clip>> = vec![vec![]; clips.len()];
            for n in (0..first.takes.len()).filter(|n| Some(*n) != now) {
                let group = (clips.len() > 1).then(|| self.id());
                let mut next = at;
                for (k, c) in clips.iter().enumerate() {
                    // a take without sound has nothing to lay where the sound is a clip of its own
                    if !self.find(c.id).is_some_and(|(t, _)| self.has(c, n, self.tracks[t].kind)) {
                        continue;
                    }
                    let Some(mut new) = c.with_take(self, n, FAR) else { continue };
                    let part = new.takes[n].part;
                    if let Some((from, to)) = part.filter(|p| p.1 > p.0 && !new.freeze && !new.remapped()) {
                        new.move_source(from - new.src_in);
                        new.set_end(((new.run_to(to) * fps.f64()).round() as i64).max(1), fps);
                    }
                    (new.id, new.kin, new.group, new.trans, new.opening) = (self.id(), 0, group, None, None);
                    new.takes.clear();
                    new.marks.clear();
                    new.forget_cuts();
                    out.insert(new.id);
                    if part.is_none() {
                        let Some((t, _)) = self.find(c.id) else { continue };
                        self.media_of(&new).cloned().into_iter().for_each(|m| new.within(&m, fps));
                        self.place(self.tracks[t].kind, new);
                        continue;
                    }
                    new.start = at + c.start - first.start;
                    if k == 0 {
                        next = new.end();
                    }
                    rows[k].push(new);
                }
                at = next;
            }
            for (c, row) in clips.iter().zip(rows) {
                let Some((t, _)) = self.find(c.id) else { continue };
                let Some((from, to)) = row.first().map(|c| c.start).zip(row.iter().map(|c| c.end()).max()) else { continue };
                if main == Some(t) {
                    self.tracks[t].clips.iter_mut().filter(|o| o.start >= from).for_each(|o| o.start += to - from);
                }
                // parts of a sound that are longer than their picture would lie over each other
                let apart = row.windows(2).all(|w| w[0].end() <= w[1].start);
                let kind = self.tracks[t].kind;
                let open = |t: &usize| !self.tracks[*t].lock && !self.tracks[*t].captions && self.tracks[*t].free(from, to);
                let room = self.of_kind(kind).into_iter().filter(|o| *o >= t).find(open);
                if !apart {
                    row.into_iter().for_each(|c| self.place(kind, c));
                    continue;
                }
                let t = room.unwrap_or_else(|| self.add_track(kind));
                self.tracks[t].clips.extend(row);
                self.tracks[t].sort();
            }
            for id in all {
                out.insert(id);
                let media = self.clip(id).and_then(|c| self.media_of(c)).cloned();
                let Some(c) = self.clip_mut(id) else { continue };
                let had = !std::mem::take(&mut c.takes).is_empty();
                media.into_iter().filter(|_| had).for_each(|m| c.within(&m, fps));
            }
        }
        out
    }

    /// Clips that show this file show another take before it goes, those that have none are left as they are.
    pub(super) fn forget_takes(&mut self, media: Id) {
        for t in 0..self.tracks.len() {
            let sound = self.tracks[t].kind == TrackKind::Audio;
            for i in 0..self.tracks[t].clips.len() {
                let c = &self.tracks[t].clips[i];
                let good = |m: &Media| m.id != media && if sound { m.audio } else { m.video };
                let other = c.takes.iter().position(|t| self.media(t.media).is_some_and(good));
                if let Some(n) = other.filter(|_| c.kind == Kind::Media(media)) {
                    self.show_take((t, i), n);
                }
                self.tracks[t].clips[i].takes.retain(|t| t.media != media);
            }
        }
    }

    /// The same for takes that are not shown now. Was there any?
    pub(super) fn replace_unseen(&mut self, old: Id, new: Id) -> bool {
        let Some((video, audio)) = self.media(new).filter(|m| !m.is_line()).map(|m| (m.video, m.audio)) else { return false };
        let mut any = false;
        for t in self.tracks.iter_mut().filter(|t| !t.lock && if t.kind == TrackKind::Audio { audio } else { video }) {
            for c in &mut t.clips {
                let now = c.take();
                for (_, t) in c.takes.iter_mut().enumerate().filter(|(n, t)| Some(*n) != now && t.media == old) {
                    (t.media, any) = (new, true);
                }
            }
        }
        any
    }

    /// how many clips go when this file does, the others have another take
    pub fn only_users(&self, media: Id) -> usize {
        let other = |c: &Clip| c.takes.iter().any(|t| t.media != media);
        self.kept_tracks().flat_map(|t| &t.clips).filter(|c| c.kind == Kind::Media(media) && !other(c)).count()
    }

    /// Puts a recording on the track as another take of a clip already there, else as a clip on it, or on a new track when there is no room.
    /// `src` is the second at frame `start`; with `punch` only `len` frames from `start` change. Returns the clip and its track.
    pub fn add_take(&mut self, track: Option<usize>, media: Id, src: f64, (start, len): (i64, i64), punch: bool) -> Option<(Id, usize)> {
        let (_, mut new) = self.clip_from(media, start)?;
        (new.src_in, new.len) = (src.max(0.0), len.max(1));
        new.takes = vec![Recorded::of(media, 0.0)];
        let fits = |t: &usize| self.tracks.get(*t).is_some_and(|t| t.kind == TrackKind::Audio && !t.lock);
        if let Some(t) = track.filter(fits) {
            let on = &self.tracks[t];
            let end = start + new.len;
            if let Some(i) = on.at(start) {
                let c = &on.clips[i];
                let room = on.clips.get(i + 1).map_or(FAR, |n| n.start);
                if !c.takes.is_empty() && c.pitch() == Pitch::Plain && !c.reverse && !c.freeze && end <= room.max(c.end()) {
                    let mut id = c.id;
                    id = self.cut(id, start).unwrap_or(id);
                    if punch {
                        self.cut(id, end);
                    }
                    let c = self.clip_mut(id)?;
                    let now = c.takes.get(c.take().unwrap_or(0))?.at;
                    c.takes.push(Recorded::of(media, now + src - c.src_in));
                    c.len = c.len.max(new.len);
                    let last = c.takes.len() - 1;
                    self.show_take(self.find(id)?, last);
                    return Some((id, t));
                }
            }
            if on.free(start, end) {
                let id = new.id;
                self.tracks[t].clips.push(new);
                self.tracks[t].sort();
                return Some((id, t));
            }
        }
        let id = new.id;
        self.place(TrackKind::Audio, new);
        Some((id, self.find(id)?.0))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Role {
    Screen,
    Webcam,
    Voice,
    Computer,
}

impl Role {
    pub const ALL: [Role; 4] = [Role::Screen, Role::Webcam, Role::Voice, Role::Computer];
    pub fn ending(self) -> &'static str {
        if matches!(self, Role::Screen | Role::Webcam) { "mkv" } else { "wav" }
    }
    // stays English
    pub fn file(self) -> &'static str {
        match self {
            Role::Screen => "Screen",
            Role::Webcam => "Webcam",
            Role::Voice => "Voice",
            Role::Computer => "Computer",
        }
    }
}

impl Project {
    pub fn take_after(&mut self, m: &Media) {
        let film = |m: &Media| m.video && !m.still && !m.is_line() && !m.is_lottie();
        let first = film(m) && !self.media.iter().any(film) && self.only_captions();
        if !first {
            return;
        }
        if !m.globe {
            (self.w, self.h) = (m.w.clamp(16, 7680) / 2 * 2, m.h.clamp(16, 7680) / 2 * 2);
        }
        self.set_fps(Fps::nearest(m.fps));
    }

    /// Puts the files of one recording at frame `at`, each on its own track and grouped. Returns the clips and where they begin.
    /// The first picture goes on the main track when nothing comes later, otherwise on top; the next one goes on top of it.
    pub fn add_recording(&mut self, parts: &[(Role, Id, f64)], at: i64, secs: f64) -> (Vec<Id>, i64) {
        let main = self.of_kind(TrackKind::Video).first().copied().filter(|t| !self.tracks[*t].lock);
        let film = parts.iter().any(|p| p.0.ending() == "mkv");
        let last = main.map(|t| self.tracks[t].clips.last().map_or(0, |c| c.end())).filter(|e| film && *e <= at);
        // with the magnet on, the clips move there anyway; their sounds would stay behind
        let at = last.filter(|_| self.magnetic).unwrap_or(at);
        let len = (secs * self.fps.f64()).round() as i64;
        let group = Some(self.id()).filter(|_| parts.len() > 1);
        let (mut made, mut on_main) = (vec![], last.is_some());
        for &(role, media, src) in parts {
            let Some((kind, mut c)) = self.clip_from(media, at) else { continue };
            let there = self.media(media).map_or(0.0, |m| m.dur) - src.max(0.0);
            (c.src_in, c.len, c.group) = (src.max(0.0), len.min((there * self.fps.f64()).floor() as i64), group);
            if c.len < 1 {
                continue;
            }
            made.push(c.id);
            if kind == TrackKind::Video {
                match main.filter(|_| std::mem::take(&mut on_main)) {
                    Some(t) => self.tracks[t].clips.push(c),
                    None => self.place_on_top(c),
                }
                continue;
            }
            let fits = |t: &Track| !t.lock && (t.clips.is_empty() || t.name == role.file() && t.free(c.start, c.end()));
            let t = self.of_kind(kind).into_iter().find(|&t| fits(&self.tracks[t])).unwrap_or_else(|| self.add_track(kind));
            let t = &mut self.tracks[t];
            if t.clips.is_empty() && t.name.starts_with("Audio ") {
                t.name = role.file().into();
            }
            t.clips.push(c);
            t.sort();
        }
        (made, at)
    }
}

#[test]
fn a_recording_gets_tracks_of_its_own() {
    let media = |id, video| Media {
        id,
        video,
        audio: !video,
        dur: 20.0,
        fps: 60.0,
        w: 2560,
        h: 1440,
        path: format!("{id}").into(),
        ..Default::default()
    };
    let mut p = Project::default();
    p.take_after(&media(1, true));
    assert_eq!((p.w, p.h, p.fps), (2560, 1440, Fps { num: 60, den: 1 }));
    p.media.extend([media(1, true), media(2, false), media(3, false)]);
    p.next_id = 10;
    let parts = [(Role::Screen, 1, 3.5), (Role::Voice, 2, 3.49), (Role::Computer, 3, 15.0)];
    let (ids, at) = p.add_recording(&parts, 50, 10.0);
    let on = |p: &Project, id: Id| (p.tracks[p.find(id).unwrap().0].name.clone(), p.clip(id).unwrap().clone());
    let all: Vec<_> = ids.iter().map(|id| on(&p, *id)).collect();
    assert_eq!((at, all.iter().map(|c| c.0.as_str()).collect::<Vec<_>>()), (0, vec!["Video 1", "Voice", "Computer"]));
    assert_eq!(all.iter().map(|c| (c.1.start, c.1.len, c.1.src_in)).collect::<Vec<_>>(), [(0, 600, 3.5), (0, 600, 3.49), (0, 300, 15.0)]);
    assert!(all.iter().all(|c| c.1.group.is_some() && c.1.group == all[0].1.group));
    let (ids, at) = p.add_recording(&parts, 600, 10.0);
    assert_eq!((at, p.tracks.len(), on(&p, ids[1]).0.as_str(), on(&p, ids[1]).1.start), (600, 3, "Voice", 600));
    let (ids, at) = p.add_recording(&parts, 100, 10.0);
    assert_eq!((at, on(&p, ids[0]).0.as_str(), on(&p, ids[0]).1.start, p.tracks.len()), (100, "Video 2", 100, 6));
    assert_eq!(p.of_kind(TrackKind::Video).len(), 2);
}
