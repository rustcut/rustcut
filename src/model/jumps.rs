//! Cuts inside of one recording, where the picture jumps, and the morph cut that hides it.
use crate::model::*;

/// seconds a new morph cut takes at most: longer ones have time to look wrong
pub const MORPH_SECS: f64 = 0.4;

impl Project {
    /// Does clip `i` go on in the recording of the one before it, with something left out between them?
    pub fn jumps_at(&self, track: &Track, i: usize) -> bool {
        let Some(a) = track.touching(i).filter(|_| track.kind == TrackKind::Video) else { return false };
        let b = &track.clips[i];
        let film = self.media_of(b).is_some_and(|m| m.video && !m.still);
        film && !b.off && a.media() == b.media() && self.camera_of(a) == self.camera_of(b) && !self.goes_on(a, b)
    }

    /// The clips that jump because words were cut out before them.
    pub fn word_jumps(&self) -> Vec<Id> {
        let tracks = self.tracks.iter().filter(|t| !t.lock);
        let here = |t: &'_ Track, i: usize| t.clips[i].seam != Seam::None && self.jumps_at(t, i);
        tracks.flat_map(|t| (0..t.clips.len()).filter(move |i| here(t, *i)).map(|i| t.clips[i].id)).collect()
    }

    /// Put the morph cut `new` on all of these that have no transition. Gives those that got it.
    pub fn morph(&mut self, clips: &[Id], new: &Trans) -> Vec<Id> {
        let mut got = vec![];
        for id in clips {
            if let Some(c) = self.clip_mut(*id).filter(|c| c.trans.is_none()) {
                c.trans = Some(new.clone());
                got.push(*id);
            }
        }
        got
    }

    /// Take the morph cuts off where words were cut out.
    pub fn show_word_jumps(&mut self) {
        for id in self.word_jumps() {
            self.clip_mut(id).into_iter().for_each(|c| c.trans = c.trans.take().filter(|t| !t.morphs()));
        }
    }
}

#[test]
fn only_one_recording_jumps() {
    let mut p = Project { magnetic: false, fps: Fps { num: 30, den: 1 }, ..Default::default() };
    for id in [1, 2] {
        p.media.push(Media { id, dur: 60.0, video: true, ..Default::default() });
    }
    // a piece left out, straight on, another file, back again after a gap in the time, and the same after a hole
    for (id, media, start, from) in [(10, 1, 0, 0), (11, 1, 30, 40), (12, 1, 60, 70), (13, 2, 90, 0), (14, 1, 120, 300), (15, 1, 160, 400)]
    {
        p.tracks[0].clips.push(Clip { src_in: p.fps.secs(from), seam: Seam::Torn, ..Clip::new(id, Kind::Media(media), start, 30) });
    }
    assert_eq!(p.word_jumps(), [11]);
    p.tracks[0].clips[2].src_in += 1.0;
    assert_eq!(p.word_jumps(), [11, 12]);
    let new = Trans::new(MORPH, 12);
    p.clip_mut(12).unwrap().trans = Some(Trans::dissolve(5));
    assert_eq!(p.morph(&p.word_jumps(), &new), [11], "a transition somebody has chosen stays");
    p.show_word_jumps();
    assert!(p.clip(11).unwrap().trans.is_none() && p.clip(12).unwrap().trans == Some(Trans::dissolve(5)));
    p.clip_mut(11).unwrap().seam = Seam::None;
    assert_eq!(p.word_jumps(), [12], "a cut by hand is not one of the words");
    assert!(p.jumps_at(&p.tracks[0], 1));
}
