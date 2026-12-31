//! Puts a marked part of a file on the timeline: inserted, over what is there, or at the end.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Put {
    /// later clips make room
    Insert,
    /// what is there gets covered
    Overwrite,
    /// behind the last clip
    End,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Take {
    Both,
    Picture,
    Sound,
}

impl Project {
    pub fn clip_of_part(&mut self, media: Id, from: f64, to: f64, take: Take, start: i64) -> Option<(TrackKind, Clip)> {
        let m = self.media(media)?;
        let (dur, still, audio) = (m.dur, m.still, m.audio);
        let kind = if m.video && (take != Take::Sound || !audio) { TrackKind::Video } else { TrackKind::Audio };
        let (_, mut c) = self.clip_from(media, start)?;
        let fps = self.fps.f64();
        if still {
            c.len = (((to - from) * fps).round() as i64).clamp(1, FAR - 1);
        } else {
            c.src_in = from.min(dur - 1.0 / fps).max(0.0);
            let most = ((dur - c.src_in) * fps + 0.01).floor() as i64;
            c.len = (((to.min(dur) - c.src_in) * fps).round() as i64).clamp(1, most.max(1));
        }
        c.muted = audio && kind == TrackKind::Video && take == Take::Picture;
        Some((kind, c))
    }

    /// The track somebody chose for what is inserted, overwritten or pasted, unless it is locked.
    pub fn goal(&self, kind: TrackKind) -> Option<usize> {
        self.of_kind(kind).into_iter().find(|&t| self.tracks[t].goal && !self.tracks[t].lock)
    }

    /// One track of each kind can be chosen.
    pub fn set_goal(&mut self, t: usize, on: bool) {
        let kind = self.tracks[t].kind;
        self.tracks.iter_mut().filter(|t| t.kind == kind).for_each(|t| t.goal = false);
        self.tracks[t].goal = on;
    }

    /// Where the clips of `from` go that were copied from track `t`, None for their old place. With a chosen track the lowest of them
    /// goes there and the others stay as far above it.
    pub fn goal_of_copy(&self, from: &Project, copied: &[usize], t: usize) -> Option<usize> {
        let kind = from.tracks[t].kind;
        let all = self.of_kind(kind);
        let goal = all.iter().position(|x| Some(*x) == self.goal(kind))?;
        let rows = from.of_kind(kind);
        let row = |t: usize| rows.iter().position(|x| *x == t);
        let lowest = copied.iter().filter_map(|t| row(*t)).min()?;
        all.get(goal + row(t)? - lowest).copied()
    }

    /// Puts a marked part on the timeline. With a range it fills it, from the in point, or backwards from the out point when only that is set.
    /// Without a range it starts at `head`. Returns the new clip.
    pub fn put(&mut self, media: Id, marks: (Option<f64>, Option<f64>), take: Take, how: Put, head: i64) -> Option<Id> {
        let m = self.media(media)?;
        let (still, end) = (m.still, if m.still { 5.0 } else { m.dur });
        let range = self.range.filter(|r| how != Put::End && 0 <= r.0 && r.0 < r.1 && r.1 < FAR);
        let (mut from, mut to) = (marks.0.unwrap_or(0.0), marks.1.unwrap_or(end));
        let backwards = !still && marks.0.is_none() && marks.1.is_some();
        if let Some((a, b)) = range {
            let len = self.fps.secs(b - a);
            if backwards {
                from = (to.min(end) - len).max(0.0);
            } else {
                to = from + len;
            }
        }
        let (kind, mut c) = self.clip_of_part(media, from, to, take, range.map_or(head, |r| r.0))?;
        if let Some((_, b)) = range.filter(|_| backwards) {
            c.start = b - c.len;
        }
        let open = self.of_kind(kind).into_iter().find(|&t| !self.tracks[t].lock);
        let t = self.goal(kind).or(open).unwrap_or_else(|| self.add_track(kind));
        if how == Put::End {
            c.start = self.tracks[t].clips.last().map_or(0, |c| c.end());
        }
        let id = c.id;
        if how == Put::Overwrite {
            self.overwrite(t, c);
        } else {
            // cut first, so what sits on the second half has a clip to follow
            if let Some(i) = self.tracks[t].at(c.start) {
                self.split(self.tracks[t].clips[i].id, c.start);
            }
            let before = self.clone();
            self.insert(t, c);
            self.pack_main();
            self.follow_main(&before);
        }
        self.pack_main();
        if range.is_some() {
            self.range = None; // it is filled, the next part goes behind it
        }
        Some(id)
    }
}
