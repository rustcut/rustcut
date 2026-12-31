//! What one overlooks in a long film: a shot that is in it twice, and a cut that cuts nothing.
use super::*;
use std::collections::{BTreeSet, HashMap};

/// frames, a cut by hand often shares one or two with its neighbour
const LEAST: f64 = 3.0;

impl Project {
    /// Where a clip shows what another one shows at another time, in frames of the clip, in order and apart from each other.
    pub fn twice(&self) -> HashMap<Id, Vec<(i64, i64)>> {
        let mut shots: HashMap<_, Vec<(&Clip, (f64, f64))>> = HashMap::new();
        let seen = self.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.hide).flat_map(|t| &t.clips);
        for c in seen.filter(|c| !c.off && !c.freeze) {
            if let Some(m) = self.media_of(c).filter(|m| m.video && !m.still && !m.loops && !m.is_lottie()) {
                shots.entry((m.id, self.camera_of(c))).or_default().push((c, c.part(self.fps)));
            }
        }
        let mut out: HashMap<Id, Vec<(i64, i64)>> = HashMap::new();
        for shots in shots.values_mut() {
            shots.sort_by(|a, b| a.1.0.total_cmp(&b.1.0));
            for (i, (a, x)) in shots.iter().enumerate() {
                for (b, y) in shots[i + 1..].iter().take_while(|(_, y)| y.0 < x.1) {
                    let same = (y.0, x.1.min(y.1));
                    // on top of itself it is a blurred background or an effect
                    let together = a.start < b.end() && b.start < a.end();
                    if together || (same.1 - same.0) < (LEAST - 0.5) * self.fps.secs(1) * a.speed.max(b.speed) {
                        continue;
                    }
                    for c in [a, b] {
                        let at = |secs: f64| c.frame_at(secs, self.fps).map(|f| (f.round() as i64).clamp(0, c.len));
                        let (from, to) = at(same.0).zip(at(same.1)).unwrap_or((0, c.len));
                        out.entry(c.id).or_default().push((from.min(to), from.max(to)));
                    }
                }
            }
        }
        for parts in out.values_mut() {
            parts.sort();
            parts.dedup_by(|next, last| next.0 <= last.1 && (last.1 = last.1.max(next.1)) == ());
        }
        out
    }

    /// Both clips as one, when nothing at all changes at the cut between them.
    pub fn without_cut(&self, a: &Clip, b: &Clip) -> Option<Clip> {
        let bare = b.trans.is_none() && b.cut_before.is_empty() && a.cut_after.is_empty();
        let one = bare && self.goes_on(a, b) && self.camera_of(a) == self.camera_of(b);
        one.then(|| self.mended(a, b)).flatten()
    }

    /// Takes away the cuts that cut nothing, only those at these clips when there are any. Returns how many.
    pub fn join_needless(&mut self, at: &BTreeSet<Id>) -> usize {
        let (mut joined, mut groups) = (0, vec![]);
        for t in (0..self.tracks.len()).filter(|&t| !self.tracks[t].lock).collect::<Vec<_>>() {
            let mut out: Vec<Clip> = vec![];
            let mut near = false;
            for c in std::mem::take(&mut self.tracks[t].clips) {
                let asked = at.is_empty() || at.contains(&c.id);
                let one = out.last().filter(|_| asked || near).and_then(|a| self.without_cut(a, &c));
                near = asked || one.is_some() && near;
                match one {
                    Some(one) => {
                        groups.extend(c.group.zip(one.group).filter(|g| g.0 != g.1));
                        joined += 1;
                        *out.last_mut().expect("it was joined with it") = Clip { group: one.group.or(c.group), ..one };
                    }
                    None => out.push(c),
                }
            }
            self.tracks[t].clips = out;
        }
        // what belonged to the second half belongs to the whole now
        for (from, to) in groups {
            self.tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| c.group == Some(from)).for_each(|c| c.group = Some(to));
        }
        joined
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film(clips: &[(i64, i64, f64)]) -> (Project, Vec<Id>) {
        let mut p = Project { magnetic: false, ..Default::default() };
        p.media.push(Media { id: 100, dur: 60.0, video: true, audio: true, w: 1920, h: 1080, fps: 30.0, ..Default::default() });
        p.next_id = 101;
        let ids = clips.iter().map(|&(start, len, src_in)| {
            let id = p.id();
            p.tracks[0].clips.push(Clip { src_in, ..Clip::new(id, Kind::Media(100), start, len) });
            id
        });
        let ids = ids.collect();
        (p, ids)
    }

    #[test]
    fn a_shot_that_comes_again_is_found() {
        // 0 to 4 s, 10 to 12 s, then 3 to 6 s: one second is there twice
        let (mut p, ids) = film(&[(0, 120, 0.0), (120, 60, 10.0), (180, 90, 3.0)]);
        assert_eq!(p.twice(), HashMap::from([(ids[0], vec![(90, 120)]), (ids[2], vec![(0, 30)])]));
        // backwards at double speed: 3 to 9 s, its last half second is second 3 to 4
        (p.tracks[0].clips[2].speed, p.tracks[0].clips[2].reverse) = (2.0, true);
        assert_eq!(p.twice(), HashMap::from([(ids[0], vec![(90, 120)]), (ids[2], vec![(75, 90)])]));
        p.tracks[0].clips[2].off = true;
        assert!(p.twice().is_empty());
        // both parts of a third one, joined where they touch
        let (p, ids) = film(&[(0, 60, 0.0), (60, 60, 2.0), (300, 120, 0.0)]);
        assert_eq!(p.twice()[&ids[2]], [(0, 120)]);
        // two frames are a cut that was not exact
        assert!(film(&[(0, 60, 0.0), (60, 60, 58.0 / 30.0)]).0.twice().is_empty());
        assert_eq!(film(&[(0, 60, 0.0), (60, 60, 57.0 / 30.0)]).0.twice().len(), 2);
    }

    #[test]
    fn a_blurred_background_is_no_repeat() {
        let (mut p, _) = film(&[(0, 120, 0.0)]);
        let t = p.add_track(TrackKind::Video);
        let over = Clip { id: 200, ..p.tracks[0].clips[0].clone() };
        p.tracks[t].clips.push(over);
        assert!(p.twice().is_empty());
        p.tracks[t].clips[0].start = 120;
        assert_eq!(p.twice().len(), 2);
    }

    #[test]
    fn needless_cuts_go_and_others_stay() {
        let (whole, ids) = film(&[(0, 120, 1.0)]);
        let mut p = whole.clone();
        let second = p.cut(ids[0], 40).unwrap();
        let third = p.cut(second, 70).unwrap();
        let cut = p.clone();
        assert_eq!(p.join_needless(&BTreeSet::new()), 2);
        assert_eq!(p.tracks, whole.tracks);

        let mut p = cut.clone();
        assert_eq!(p.join_needless(&BTreeSet::from([third])), 1);
        assert_eq!(p.tracks[0].clips.iter().map(|c| (c.start, c.len)).collect::<Vec<_>>(), [(0, 40), (40, 80)]);

        // a zoom begins at the first cut, the second one still cuts nothing
        let mut p = cut.clone();
        p.tracks[0].clips[1..].iter_mut().for_each(|c| _ = c.params.insert(Param::Scale, Anim { v: 1.5, ..Default::default() }));
        assert_eq!((p.join_needless(&BTreeSet::new()), p.tracks[0].clips.len()), (1, 2));

        let mut p = cut.clone();
        p.tracks[0].clips[1].start += 1;
        assert_eq!(p.join_needless(&BTreeSet::from([second])), 0, "a gap is no cut");
        let mut p = cut;
        p.tracks[0].lock = true;
        assert_eq!(p.join_needless(&BTreeSet::new()), 0);
    }
}
