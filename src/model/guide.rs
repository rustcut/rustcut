//! Pictures that are not for looking at: an effect or a transition goes by them.
use crate::model::*;
use serde::{Deserialize, Serialize};

/// the key of the effect that bends a picture by another one
pub const DISPLACE: &str = "displace";

/// Where "Displacement" gets its picture from. A number that nothing has, such as 0, bends nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Guide {
    /// What another track shows at the same moment, in the same place of the canvas.
    Track {
        /// `Track::id`
        track: Id,
        /// its clips are in the video too
        #[serde(default)]
        seen: bool,
    },
    /// A file of the project. It covers the clip and begins with it, a video goes round.
    File(Id),
}

impl Clip {
    /// the files that its transition and its effects go by, they lie on no track
    pub fn guides(&self) -> impl Iterator<Item = Id> {
        let of = |e: &VisualEffect| if let Some(Guide::File(m)) = e.guide { Some(m) } else { None };
        self.trans.as_ref().and_then(|t| t.picture).into_iter().chain(self.effects.iter().filter_map(of))
    }
    /// the tracks that cut it or that its effects go by
    pub fn goes_by(&self) -> impl Iterator<Item = Id> {
        let of = |e: &VisualEffect| if let Some(Guide::Track { track, .. }) = e.guide { Some(track) } else { None };
        self.matte.map(|m| m.track).into_iter().chain(self.effects.iter().filter_map(of))
    }
    /// These tracks have other numbers now, None for one that is not there.
    pub(super) fn go_by(&mut self, now: impl Fn(Id) -> Option<Id>) {
        self.matte = self.matte.and_then(|m| Some(Matte { track: if m.track == 0 { 0 } else { now(m.track)? }, ..m }));
        for e in &mut self.effects {
            if let Some(Guide::Track { track, .. }) = &mut e.guide {
                *track = now(*track).unwrap_or(0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bent(p: &mut Project, track: usize, guide: Guide) -> Id {
        let id = p.id();
        let mut c = Clip::new(id, Kind::Text(TextStyle::default()), 0, 60);
        c.add_effect(EffectKind::find(DISPLACE).unwrap());
        c.effects[0].guide = Some(guide);
        p.tracks[track].clips.push(c);
        id
    }

    #[test]
    fn what_bends_a_clip_goes_where_it_goes() {
        let mut p = Project { magnetic: false, ..Default::default() };
        p.tracks.clear();
        (0..3).for_each(|_| _ = p.add_track(TrackKind::Video));
        let track = p.track_id(2);
        let low = bent(&mut p, 1, Guide::Track { track, seen: false });
        let by = p.id();
        p.tracks[2].clips.push(Clip::new(by, Kind::Text(TextStyle::default()), 0, 60));
        assert!(p.cuts(2, 0) && !p.cuts(1, 0), "what only bends is not seen");
        let mut q = p.clone();
        q.clip_mut(low).unwrap().effects[0].guide = Some(Guide::Track { track, seen: true });
        assert!(!q.cuts(2, 0));
        q = p.clone();
        q.clip_mut(low).unwrap().effects[0].off = true;
        assert!(!q.cuts(2, 0), "an effect that is off hides nothing");

        // into a compound clip and out of it again
        let (new, _) = p.make_compound(&[low].into()).unwrap();
        assert!(p.clip(by).is_none(), "what bends it came along");
        let inside = p.inside(p.media_of(p.clip(new).unwrap()).unwrap()).unwrap();
        let of = |p: &Project| {
            let Some(Guide::Track { track, .. }) = p.clip(low).unwrap().effects[0].guide else { panic!() };
            p.tracks.iter().position(|t| t.id == track && t.clips.iter().any(|c| c.id == by))
        };
        assert!(of(&inside).is_some());
        p.take_apart(&[new].into());
        assert!(of(&p).is_some());
    }

    #[test]
    fn a_file_that_bends_belongs_to_the_project() {
        let mut p = Project::default();
        let file = p.id();
        p.media.push(Media { id: file, path: "smoke.mp4".into(), dur: 4.0, w: 64, h: 36, fps: 30.0, video: true, ..Default::default() });
        let id = bent(&mut p, 0, Guide::File(file));
        assert_eq!(p.needs().len(), 1);
        assert_eq!(crate::collect::only_used(&p).media.len(), 1);
        let (saved, text) = p.for_a_file().unwrap();
        let q = Project::read(&text, "x").unwrap();
        assert_eq!((saved.version, q.clip(id).unwrap().effects[0].guide), (GUIDES, Some(Guide::File(file))));
        p.media.clear();
        let q = Project::read(&serde_json::to_string(&p).unwrap(), "x").unwrap();
        assert_eq!(q.clip(id).unwrap().effects[0].guide, Some(Guide::File(file)), "no pattern takes the place of a file that is gone");
    }
}
