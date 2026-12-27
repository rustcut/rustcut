//! Several cameras that filmed the same moment: a compound clip in which every video track is a camera, and a clip of it that says
//! which one is seen.
use super::timeline::usual;
use super::*;
use std::collections::BTreeSet;

#[derive(Clone, PartialEq, Debug)]
pub struct Shot {
    pub clip: Clip,
    pub at: f64,
    pub drift: f64,
    pub good: f32,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Angle {
    pub track: Id,
    pub name: String,
    pub on: bool,
}

pub(super) const NOTHING: &str = "This camera has no picture here";

/// can one choose this track, or does it belong to all cameras
fn films(t: &Track) -> bool {
    t.kind == TrackKind::Video && !t.under && !t.captions && !t.hide && !t.clips.is_empty()
}

fn plain_name(file: &str) -> &str {
    file.rsplit_once('.').map_or(file, |n| n.0)
}

/// whatever a camera puts into the names of all its files
fn stem(name: &str) -> String {
    plain_name(name).chars().filter(|c| !c.is_ascii_digit()).collect()
}

impl Project {
    fn tracks_in<'a>(&'a self, m: &'a Media) -> &'a [Track] {
        if m.id == self.open { &self.tracks } else { m.line.as_ref().map_or(&[], |l| &l.0.tracks) }
    }

    /// The cameras of a multicam clip in the order of their numbers, none for everything else.
    pub fn cameras(&self, m: &Media) -> Vec<Angle> {
        let all = self.tracks_in(m).iter().filter(|t| m.cams && films(t));
        all.map(|t| Angle { track: t.id, name: t.name.clone(), on: !t.mute }).collect()
    }

    /// everything in it that can be heard
    pub fn cam_sounds(&self, m: &Media) -> Vec<Angle> {
        let sound = |t: &&Track| t.clips.iter().any(|c| self.sounds(c));
        let all = self.tracks_in(m).iter().filter(|_| m.cams).filter(sound);
        all.map(|t| Angle { track: t.id, name: t.name.clone(), on: !t.mute }).collect()
    }

    /// Which of its cameras a clip shows, counted from 0. One that is gone is the first.
    pub fn camera_of(&self, c: &Clip) -> Option<usize> {
        let all = self.cameras(self.media_of(c)?);
        let at = all.iter().position(|s| Some(s.track) == c.camera);
        (!all.is_empty()).then(|| at.unwrap_or(0))
    }

    /// What a compound clip shows: its timeline, of several cameras only the chosen one.
    pub fn inside_seen(&self, m: &Media, camera: Option<Id>) -> Option<Project> {
        let mut p = self.inside(m)?;
        p.see_camera(camera);
        Some(p)
    }

    /// In the open timeline of a multicam clip hide all cameras but this one, or but the first.
    pub fn see_camera(&mut self, camera: Option<Id>) {
        let all = self.media(self.open).map(|m| self.cameras(m)).unwrap_or_default();
        if let Some(on) = all.iter().find(|s| Some(s.track) == camera).or(all.first()) {
            self.tracks.iter_mut().filter(|t| films(t) && t.id != on.track).for_each(|t| t.hide = true);
        }
    }

    /// Of the timeline of a multicam clip leave only what is seen and heard of it, to take it apart.
    pub(super) fn keep_seen(&mut self, camera: Option<Id>) {
        let all = self.media(self.open).map(|m| self.cameras(m)).unwrap_or_default();
        let Some(on) = all.iter().find(|s| Some(s.track) == camera).or(all.first()).map(|s| s.track) else { return };
        let sound = |c: &Clip| self.media_of(c).is_some_and(|m| m.audio);
        let silent: BTreeSet<Id> = self.tracks.iter().flat_map(|t| &t.clips).filter(|c| !sound(c)).map(|c| c.id).collect();
        let heard: Vec<bool> = self.tracks.iter().map(|t| self.hears(t)).collect();
        for (t, heard) in self.tracks.iter_mut().zip(heard) {
            let other = films(t) && t.id != on;
            if !heard && (other || t.kind == TrackKind::Audio) {
                t.clips.clear();
            } else if !heard {
                t.clips.iter_mut().for_each(|c| c.muted = true);
            } else if other {
                t.kind = TrackKind::Audio;
                t.clips.retain(|c| !silent.contains(&c.id));
                t.clips.iter_mut().for_each(Clip::only_sound);
            }
            t.mute = false;
        }
        self.tracks.retain(|t| !t.clips.is_empty());
    }

    /// One can only choose tracks that have a number.
    pub(super) fn number_cameras(&mut self) {
        if self.media(self.open).is_some_and(|m| m.cams) {
            (0..self.tracks.len()).filter(|t| self.tracks[*t].id == 0).collect::<Vec<_>>().into_iter().for_each(|t| _ = self.track_id(t));
        }
    }

    /// Lay the recordings of one moment into a timeline of their own. Files of the same kind that never run at the same time are
    /// one camera that was stopped in between. The best sound is heard. Returns the new item for the library.
    pub fn make_multicam(&mut self, shots: &[Shot]) -> Option<Id> {
        let fps = self.fps;
        let rate = |s: &Shot| 1.0 + s.drift * 1e-6;
        let from = shots.iter().map(|s| s.at + s.clip.src_in / rate(s)).reduce(f64::min)?;
        let mut rows: Vec<(usize, String, Vec<Clip>, f64)> = vec![];
        let mut order: Vec<usize> = (0..shots.len()).collect();
        order.sort_by(|a, b| shots[*a].at.total_cmp(&shots[*b].at));
        for n in order {
            let s = &shots[n];
            let m = self.media_of(&s.clip)?;
            // stays English
            let of = match m.video {
                true => format!("{}x{} {:.0} {} {}", m.w, m.h, m.fps, m.vcodec, stem(&m.name)),
                false => format!("sound {}", stem(&m.name)),
            };
            let at = |frame: i64| (from + fps.secs(frame) - s.at) * rate(s);
            let mut start = ((s.at + s.clip.src_in / rate(s) - from) * fps.f64()).round().max(0.0) as i64;
            while at(start) < s.clip.src_in - 0.002 {
                start += 1;
            }
            let last = if m.still { FAR as f64 } else { s.clip.part(fps).1 };
            let fits = |r: &(usize, String, Vec<Clip>, f64)| r.1 == of && r.2.last().is_none_or(|c| c.end() <= start + 2);
            let row = rows.iter().position(fits).unwrap_or_else(|| {
                rows.push((n, of, vec![], 0.0));
                rows.len() - 1
            });
            let row = &mut rows[row];
            start = start.max(row.2.last().map_or(0, |c| c.end()));
            let len = ((last - at(start)) / rate(s) * fps.f64() + 0.01).floor() as i64;
            if len < 1 {
                continue;
            }
            row.0 = row.0.min(n);
            row.3 += s.good as f64 * len as f64;
            let id = self.id();
            row.2.push(Clip {
                id,
                start,
                len,
                src_in: at(start).max(s.clip.src_in),
                speed: rate(s),
                group: None,
                trans: None,
                follow: None,
                ..s.clip.clone()
            });
        }
        rows.retain(|r| !r.2.is_empty());
        rows.sort_by_key(|r| r.0);
        let best = (0..rows.len()).max_by(|a, b| rows[*a].3.total_cmp(&rows[*b].3)).filter(|b| rows[*b].3 > 0.0);
        let mut tracks = vec![];
        for (i, (_, _, clips, _)) in rows.into_iter().enumerate() {
            let m = self.media_of(&clips[0])?;
            let kind = if m.video { TrackKind::Video } else { TrackKind::Audio };
            let name = plain_name(&m.name).to_string();
            tracks.push(Track { id: self.id(), clips, mute: best.is_some_and(|b| b != i), ..Track::new(kind, name) });
        }
        tracks.sort_by_key(|t| t.kind == TrackKind::Audio);
        Some(self.add_multicam(tracks))
    }

    /// Clips that lie on top of each other already, every video track is a camera. Returns the clip that takes their place.
    pub fn stack_to_multicam(&mut self, ids: &BTreeSet<Id>) -> Result<Id, &'static str> {
        let on = |p: &Project| p.tracks.iter().filter(|t| films(t) && t.clips.iter().any(|c| ids.contains(&c.id))).count();
        if on(self) < 2 {
            return Err("Put the cameras on tracks above each other first, so that the same moment is at the same place");
        }
        let id = self.make_compound(ids)?.0;
        let m = self.media_of(self.clip(id).unwrap()).unwrap().id;
        let name = self.free_name("Multicam", 1);
        self.media.iter_mut().filter(|x| x.id == m).for_each(|x| (x.cams, x.name) = (true, name.clone()));
        self.change_line(m, |p| {
            for t in 0..p.tracks.len() {
                let file = p.tracks[t].clips.first().and_then(|c| p.media_of(c)).map(|m| m.name.clone());
                if let Some(file) = file.filter(|_| usual(&p.tracks[t].name)) {
                    p.tracks[t].name = plain_name(&file).into();
                }
            }
        });
        let line = self.media(m).unwrap();
        let long = |s: &Angle| {
            let t = self.tracks_in(line).iter().find(|t| t.id == s.track).unwrap();
            (t.kind == TrackKind::Audio, t.clips.iter().map(|c| c.len).sum::<i64>())
        };
        if let Some(best) = self.cam_sounds(line).iter().filter(|s| s.on).max_by_key(|s| long(s)).map(|s| s.track) {
            self.hear_camera(m, best);
        }
        Ok(id)
    }

    /// The clips of these files, when each lies on the open timeline exactly once and whole, as after an import. Else none.
    pub fn untouched(&self, files: &BTreeSet<Id>) -> BTreeSet<Id> {
        let clips = || self.tracks.iter().filter(|t| !t.lock).flat_map(|t| &t.clips);
        let whole = |c: &Clip| self.media_of(c).is_some_and(|m| c.src_in == 0.0 && c.len >= (m.dur * self.fps.f64()) as i64 - 1);
        let one = |f: &Id| {
            let mut own = clips().filter(|c| c.media() == Some(*f));
            own.next().filter(|c| whole(c) && own.next().is_none()).map(|c| c.id)
        };
        files.iter().map(one).collect::<Option<_>>().unwrap_or_default()
    }

    /// Put a new multicam clip where these clips were, they are in it now.
    pub fn multicam_instead(&mut self, media: Id, ids: &BTreeSet<Id>) -> Option<Id> {
        let ids: BTreeSet<Id> = ids.iter().filter(|id| self.edit(**id).is_some()).copied().collect();
        let place = |id: &Id| self.find(*id).map(|(t, i)| (self.tracks[t].kind != TrackKind::Video, t, self.tracks[t].clips[i].start));
        let (sound, t, start) = ids.iter().filter_map(place).min()?;
        self.delete(&ids, false);
        let c = self.clip_from(media, start)?.1;
        let id = c.id;
        let main = self.magnetic && self.of_kind(TrackKind::Video).first() == Some(&t);
        if !sound && main {
            self.insert(t, c);
        } else if !sound && self.tracks[t].free(c.start, c.end()) {
            self.tracks[t].clips.push(c);
            self.tracks[t].sort();
        } else {
            self.place(TrackKind::Video, c);
        }
        Some(id)
    }

    /// Hear this track of a multicam clip and no other one, wherever it is used.
    pub fn hear_camera(&mut self, media: Id, track: Id) {
        self.change_line(media, |p| {
            let own = |t: &Track| t.clips.iter().any(|c| p.sounds(c));
            let sounds: Vec<bool> = p.tracks.iter().map(own).collect();
            p.tracks.iter_mut().zip(sounds).filter(|(_, s)| *s).for_each(|(t, _)| (t.mute, t.solo) = (t.id != track, false));
        });
    }

    /// Has this camera a picture at frame `k` of a clip?
    pub fn filmed_at(&self, c: &Clip, camera: Id, k: i64) -> bool {
        self.media_of(c).is_some_and(|m| self.films_at(c, m, self.tracks_in(m).iter().find(|t| t.id == camera), k))
    }
    fn films_at(&self, c: &Clip, m: &Media, t: Option<&Track>, k: i64) -> bool {
        t.zip(self.frame_inside(c, m, k)).and_then(|(t, f)| Some(!t.clips[t.at(f)?].off)).unwrap_or(false)
    }

    /// Frames of a clip in which this camera has a picture, from and to.
    pub fn filmed(&self, c: &Clip, camera: Id) -> Vec<(i64, i64)> {
        let Some(m) = self.media_of(c) else { return vec![] };
        let t = self.tracks_in(m).iter().find(|t| t.id == camera);
        let mut out: Vec<(i64, i64)> = vec![];
        for k in (0..c.len).filter(|k| self.films_at(c, m, t, *k)) {
            match out.last_mut().filter(|o| o.1 == k) {
                Some(o) => o.1 = k + 1,
                None => out.push((k, k + 1)),
            }
        }
        out
    }

    /// Show another camera. With `cut` from this frame of the timeline on, else in all of the clip. Where that camera was not running
    /// everything stays as it is, so nobody makes a black hole. Without a frame it is where it runs the longest.
    pub fn choose_camera(&mut self, id: Id, camera: Id, at: Option<i64>, cut: bool) -> Result<Id, &'static str> {
        let c = self.edit(id).map(|(t, i)| &self.tracks[t].clips[i]).ok_or("The track is locked")?;
        let now = self.media_of(c).map(|m| self.cameras(m)).unwrap_or_default();
        if !now.iter().any(|s| s.track == camera) {
            return Err("There is no camera with this number");
        }
        if self.camera_of(c).is_some_and(|i| now[i].track == camera) {
            return Ok(id);
        }
        let (start, end) = (c.start, c.end());
        let runs = self.filmed(c, camera);
        let run = match at {
            Some(at) => runs.into_iter().find(|r| (r.0..r.1).contains(&(at - start))),
            None => runs.into_iter().max_by_key(|r| r.1 - r.0),
        };
        let (mut from, to) = run.map(|r| (start + r.0, start + r.1)).ok_or(NOTHING)?;
        if let Some(at) = at.filter(|_| cut) {
            from = at;
        }
        if to < end {
            self.cut(id, to);
        }
        let id = if from > start { self.cut(id, from).unwrap_or(id) } else { id };
        self.clip_mut(id).ok_or(NOTHING)?.camera = Some(camera);
        self.join_seam(id, false);
        Ok(self.join_seam(id, true).unwrap_or(id))
    }

    /// Show these cameras in the clips, each from a second of the timeline inside on. Cuts from before go where nobody sees them any
    /// more. Returns how many shots there are.
    pub fn show_cameras(&mut self, ids: &BTreeSet<Id>, plan: &[(f64, usize)]) -> usize {
        let mut shots = 0;
        for id in ids {
            let Some(c) = self.edit(*id).map(|(t, i)| self.tracks[t].clips[i].clone()) else { continue };
            let cams: Vec<Id> = self.media_of(&c).map(|m| self.cameras(m)).unwrap_or_default().iter().map(|a| a.track).collect();
            let runs: Vec<Vec<(i64, i64)>> = cams.iter().map(|t| self.filmed(&c, *t)).collect();
            let runs_at = |n: usize, k: i64| runs.get(n).is_some_and(|r| r.iter().any(|r| (r.0..r.1).contains(&k)));
            let mut now = None;
            let mut last = *id;
            for k in 0..c.len {
                let secs = c.source_at(k as f64, self.fps);
                let i = plan.partition_point(|p| p.0 <= secs + 1e-6).saturating_sub(1);
                // the plan is coarser than pictures, at the end of a camera the one next to it is there already
                let near = [Some(i), Some(i + 1), i.checked_sub(1)].into_iter().flatten().filter_map(|i| Some(plan.get(i)?.1));
                let Some(on) = near.clone().find(|n| runs_at(*n, k)).or(near.clone().next()).filter(|n| *n < cams.len()) else { continue };
                if now == Some(on) {
                    continue;
                }
                if now.is_some() {
                    last = self.cut(last, c.start + k).unwrap_or(last);
                }
                now = Some(on);
                self.clip_mut(last).into_iter().for_each(|x| x.camera = Some(cams[on]));
            }
        }
        let clips: Vec<Id> =
            self.tracks.iter().flat_map(|t| &t.clips).filter(|c| ids.contains(&c.family()) || ids.contains(&c.id)).map(|c| c.id).collect();
        for id in clips.into_iter().rev() {
            shots += self.join_seam(id, true).is_none() as usize;
        }
        shots
    }

    /// Cut a new multicam clip to where any camera has a picture, and show the first camera that runs at each moment.
    /// Returns its pieces.
    pub fn fill_with_cameras(&mut self, id: Id) -> Vec<Id> {
        let Some((mut c, m)) = self.clip(id).and_then(|c| Some((c.clone(), self.media_of(c)?.clone()))) else { return vec![] };
        let filmed = self.cameras(&m).iter().flat_map(|s| self.filmed(&c, s.track)).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
        if let Some((from, to)) = filmed {
            c.shift_head(from, self.fps);
            c.set_tail(to - from, self.fps);
            self.clip_mut(id).into_iter().for_each(|x| *x = c.clone());
        }
        let runs: Vec<(Id, Vec<(i64, i64)>)> = self.cameras(&m).iter().map(|s| (s.track, self.filmed(&c, s.track))).collect();
        let mut cuts: Vec<(i64, Id)> = vec![];
        let mut ends: BTreeSet<i64> = runs.iter().flat_map(|r| &r.1).flat_map(|r| [r.0, r.1]).collect();
        ends.insert(0);
        let second = self.fps.f64().round() as i64;
        for k in ends.into_iter().filter(|k| *k < c.len) {
            let Some((on, _)) = runs.iter().find(|r| r.1.iter().any(|r| (r.0..r.1).contains(&k))) else { continue };
            match cuts.last_mut() {
                Some(last) if k - last.0 < second => last.1 = *on,
                Some(last) if last.1 == *on => {}
                _ => cuts.push((if cuts.is_empty() { 0 } else { k }, *on)),
            }
        }
        cuts.dedup_by_key(|c| c.1);
        let mut out = vec![id];
        for (k, on) in cuts {
            let id = if k == 0 { Some(id) } else { self.cut(*out.last().unwrap(), c.start + k) };
            let Some(piece) = id.and_then(|id| self.clip_mut(id)) else { continue };
            piece.camera = Some(on);
            if k > 0 {
                out.push(piece.id);
            }
        }
        out
    }

    /// The second of two clips goes on exactly where the first one ends, both of the same cameras: only the picture changes at the
    /// cut, and moving it is all one can want there.
    pub fn is_camera_cut(&self, a: &Clip, b: &Clip) -> bool {
        self.goes_on(a, b) && self.media_of(a).is_some_and(|m| m.cams)
    }

    /// Does `b` show and play what would have come after `a`?
    pub fn goes_on(&self, a: &Clip, b: &Clip) -> bool {
        let same = a.kind == b.kind && a.end() == b.start && (a.speed, a.reverse, &a.ramp) == (b.speed, b.reverse, &b.ramp);
        let plain = !a.freeze && !b.freeze && !a.remapped() && !b.remapped();
        if !same || !plain || a.media().is_none() {
            return false;
        }
        let (x, y) = (a.part(self.fps), b.part(self.fps));
        let gap = if a.reverse { y.1 - x.0 } else { y.0 - x.1 };
        gap.abs() < 0.5 * self.fps.secs(1) * a.speed
    }

    /// Take away the cut before or after a clip when nobody can see it. Returns the clip that is left.
    fn join_seam(&mut self, id: Id, before: bool) -> Option<Id> {
        let (t, i) = self.edit(id)?;
        let i = if before { i.checked_sub(1)? } else { i };
        let clips = &self.tracks[t].clips;
        let (a, b) = (&clips[i], clips.get(i + 1)?);
        let same = self.camera_of(a) == self.camera_of(b) && a.group == b.group;
        if same && self.is_camera_cut(a, b) { self.join_exactly(t, i) } else { None }
    }

    /// Make one of clip `i` of a track and the next one, when cutting that again gives the same two. Their groups do not count.
    pub(super) fn join_exactly(&mut self, t: usize, i: usize) -> Option<Id> {
        let clips = &self.tracks[t].clips;
        let (a, b) = (&clips[i], clips.get(i + 1)?);
        if b.trans.is_some() {
            return None;
        }
        // cut it anew and look whether the same comes out
        let (a, b, fps) = (a.clone(), b.clone(), self.fps);
        let mut one = Clip { fade_out: b.fade_out, anim_out: b.anim_out.clone(), ..a.clone() };
        one.set_tail(a.len + b.len, fps);
        let mut p = Project { fps, next_id: self.next_id, tracks: vec![Track::new(TrackKind::Video, String::new())], ..Default::default() };
        p.tracks[0].clips.push(one.clone());
        p.cut(a.id, b.start)?;
        let bare = |c: &Clip, of: &Clip| {
            let src_in = if (c.src_in - of.src_in).abs() < 1e-6 { of.src_in } else { c.src_in };
            let (id, kin, seed, camera, group) = (of.id, of.kin, of.seed, of.camera, of.group);
            Clip { id, kin, seed, camera, group, src_in, anim_loop: of.anim_loop.clone(), ..c.clone() }
        };
        let halves = &p.tracks[0].clips;
        if bare(&halves[0], &a) != a || bare(&halves[1], &b) != b {
            return None;
        }
        let clips = &mut self.tracks[t].clips;
        clips.remove(i + 1);
        clips[i] = one;
        Some(a.id)
    }
}
