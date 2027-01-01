//! A song that was taken apart: its parts come under the clip that plays it, each on a track of its own, and that clip falls silent.
use super::*;
use serde::{Deserialize, Serialize};

/// What can be taken out of a song.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum SongPart {
    Voice,
    Drums,
    Bass,
    /// what the three before leave
    Rest,
    /// all but the voice
    Music,
}

impl SongPart {
    pub const fn name(self) -> &'static str {
        match self {
            SongPart::Voice => "Voice",
            SongPart::Drums => "Drums",
            SongPart::Bass => "Bass",
            SongPart::Rest => "Rest",
            SongPart::Music => "Music",
        }
    }
}

/// Which sound a file is a part of, and from which second of it on. At another speed all parts have to be put together from the same
/// pieces as the song, or they would drift apart by some ms and not add up to it any more.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct PartOf {
    pub media: Id,
    pub sound: u8,
    pub from: f64,
}

/// Files with parts of a sound, all from the same second of it on.
pub struct Apart {
    /// the seconds of the sound that are in them
    pub from: f64,
    pub to: f64,
    pub files: Vec<(SongPart, Media)>,
}

/// what the sound of a track goes through, to compare it with another
fn way(t: &Track) -> Track {
    Track { kind: TrackKind::Audio, clips: vec![], goal: false, under: false, height: 0.0, mute: false, solo: false, id: 0, ..plain(t) }
}
fn plain(t: &Track) -> Track {
    Track { name: String::new(), hide: false, lock: false, captions: false, shown: None, clips: vec![], ..t.clone() }
}

impl Project {
    /// The clips that play what `of` played when somebody asked: it was cut, moved or made faster since. Only those that stay
    /// within these seconds of the file.
    fn still_play(&self, of: &Clip, from: f64, to: f64) -> Vec<(usize, usize)> {
        let slack = 1.0 / self.fps.f64();
        let same = |c: &Clip| {
            let sound = |c: &Clip| (c.media(), c.sound, c.repairs_key());
            let (a, b) = c.part(self.fps);
            c.family() == of.family() && sound(c) == sound(of) && self.sounds(c) && a > from - slack && b < to + slack
        };
        let all = self.tracks.iter().enumerate().filter(|(_, t)| !t.lock);
        all.flat_map(|(t, tr)| tr.clips.iter().enumerate().map(move |(i, c)| (t, i, c))).filter(|x| same(x.2)).map(|x| (x.0, x.1)).collect()
    }

    /// Lay the parts under the clip, in the same place to the sample and grouped with it, and mute it. Gives the new clips. None
    /// when nothing plays this sound any more: then the files only come into the project.
    pub fn lay_apart(&mut self, of: &Clip, apart: Apart) -> Vec<Id> {
        let places = self.still_play(of, apart.from, apart.to);
        let mut out = vec![];
        let ids: Vec<(usize, Id)> = places.iter().map(|&(t, i)| (t, self.tracks[t].clips[i].id)).collect();
        let song = of.media().map(|media| PartOf { media, sound: of.sound, from: apart.from });
        let Some(&(first, _)) = ids.first() else {
            self.add_apart(song, apart.files);
            return out;
        };
        let (video, like) = (self.tracks[first].kind == TrackKind::Video, self.tracks[first].clone());
        let mut pieces = vec![];
        for (t, id) in ids {
            let new = self.id();
            let video = self.tracks[t].kind == TrackKind::Video;
            let c = self.clip_mut(id).unwrap();
            let group = *c.group.get_or_insert(new);
            let mut a = c.clone();
            c.muted = true;
            a.marks.clear();
            a.forget_cuts();
            (a.follow, a.kin, a.opening, a.camera, a.group) = (None, 0, None, None, Some(group));
            a.drives.retain(|d| matches!(&d.what, Address::Clip(p) if Param::SOUND.contains(p)));
            if video {
                a.only_sound();
            }
            // the files have one sound for two speakers, with the repairs in it, and begin at another second
            (a.sound, a.repairs, a.route, a.takes, a.said) = (0, vec![], vec![], vec![], Default::default());
            a.src_in = (a.src_in - apart.from).max(0.0);
            pieces.push(a);
        }
        let mut under = if video { self.of_kind(TrackKind::Audio).first().copied().unwrap_or(self.tracks.len()) } else { first + 1 };
        let names: Vec<&str> = apart.files.iter().map(|f| f.0.name()).collect();
        let media = self.add_apart(song, apart.files);
        for (name, media) in names.into_iter().zip(media) {
            let free = |t: &Track| t.kind == TrackKind::Audio && !t.lock && !t.mute && t.name == name && way(t) == way(&like);
            let free = |t: &Track| free(t) && pieces.iter().all(|c| t.free(c.start, c.end()));
            let t = self.tracks.iter().position(free).unwrap_or_else(|| {
                let t = Track { name: name.into(), height: 56.0, ..way(&like) };
                self.tracks.insert(under, t);
                under
            });
            under = t + 1;
            for c in &pieces {
                let id = self.id();
                out.push(id);
                self.tracks[t].clips.push(Clip { id, kind: Kind::Media(media), ..c.clone() });
            }
            self.tracks[t].sort();
        }
        out
    }

    /// Only the files, when they are not wanted on the timeline. They go into the folder of the song.
    pub fn add_apart(&mut self, song: Option<PartOf>, files: Vec<(SongPart, Media)>) -> Vec<Id> {
        let folder = song.and_then(|s| self.media(s.media)).map_or(0, |m| m.filed.folder);
        let add = |(_, m): (SongPart, Media)| {
            let id = self.id();
            self.media.push(Media { id, song, filed: Filed { folder, ..m.filed.clone() }, ..m });
            id
        };
        files.into_iter().map(add).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// seconds of the file a clip plays at its first and last frame, with what the file leaves out at its beginning
    fn heard(p: &Project, c: &Clip, from: f64) -> [f64; 2] {
        [0.0, c.len as f64 - 1.0].map(|k| ((c.source_at(k, p.fps) + from) * 1e6).round() / 1e6)
    }
    fn song() -> (Project, Id) {
        let mut p = Project { magnetic: false, ..Default::default() };
        p.media.push(Media { id: 100, dur: 60.0, audio: true, ..Default::default() });
        p.next_id = 101;
        let t = p.add_track(TrackKind::Audio);
        let (_, mut c) = p.clip_from(100, 30).unwrap();
        (c.len, c.src_in, c.gain) = (300, 12.0, -3.0);
        let id = c.id;
        p.tracks[t].clips.push(c);
        p.tracks[t].volume = 0.5;
        (p, id)
    }
    fn apart(from: f64, to: f64, all: &[SongPart]) -> Apart {
        let m = Media { dur: to - from, audio: true, ..Default::default() };
        Apart { from, to, files: all.iter().map(|s| (*s, m.clone())).collect() }
    }
    const FOUR: [SongPart; 4] = [SongPart::Voice, SongPart::Drums, SongPart::Bass, SongPart::Rest];

    #[test]
    fn parts_play_the_same_moments_under_the_song() {
        for change in 0..4 {
            let (mut p, id) = song();
            match change {
                1 => p.clip_mut(id).unwrap().speed = 1.5,
                2 => p.clip_mut(id).unwrap().reverse = true,
                3 => p.remap(id),
                _ => {}
            }
            let was = p.clip(id).unwrap().clone();
            let (from, to) = was.part(p.fps);
            let new = p.lay_apart(&was, apart(from - 1.0, to + 1.0, &FOUR));
            let track = p.find(id).unwrap().0;
            let names: Vec<&str> = p.tracks[track + 1..].iter().map(|t| &t.name[..]).collect();
            assert_eq!((new.len(), names), (4, vec!["Voice", "Drums", "Bass", "Rest"]));
            assert!(p.clip(id).unwrap().muted && p.clip(id).unwrap().group.is_some());
            for n in new {
                let (t, i) = p.find(n).unwrap();
                let c = &p.tracks[t].clips[i];
                assert_eq!((c.start, c.len, c.group, c.gain, c.muted), (was.start, was.len, p.clip(id).unwrap().group, -3.0, false));
                assert_eq!(heard(&p, c, from - 1.0), heard(&p, &was, 0.0), "change {change}");
                assert_eq!(p.tracks[t].volume, 0.5, "as loud as before");
            }
            p.check().unwrap();
        }
    }

    #[test]
    fn a_song_that_was_cut_and_moved_meanwhile() {
        let (mut p, id) = song();
        let was = p.clip(id).unwrap().clone();
        p.split(id, 130);
        let t = p.find(id).unwrap().0;
        p.tracks[t].clips[1].start += 500;
        let new = p.lay_apart(&was, apart(12.0, 22.0, &[SongPart::Voice, SongPart::Music]));
        assert_eq!((new.len(), p.tracks.len() - t), (4, 3), "two pieces of two parts on two tracks");
        let voice: Vec<_> = p.tracks[t + 1].clips.iter().map(|c| (c.start, heard(&p, c, 12.0))).collect();
        let song: Vec<_> = p.tracks[t].clips.iter().map(|c| (c.start, heard(&p, c, 0.0))).collect();
        assert_eq!(voice, song);
        // made longer than what was taken apart, or gone: nothing is laid down wrongly, the files are there
        for gone in [false, true] {
            let (mut p, id) = song_with(was.clone());
            if gone {
                p.tracks.iter_mut().for_each(|t| t.clips.clear());
            } else {
                p.clip_mut(id).unwrap().len += 90;
            }
            assert!(p.lay_apart(&was, apart(12.0, 22.0, &FOUR)).is_empty());
            assert_eq!(p.media.len(), 5);
            assert!(p.clip(id).is_none_or(|c| !c.muted));
        }
    }
    fn song_with(c: Clip) -> (Project, Id) {
        let (mut p, id) = song();
        *p.clip_mut(id).unwrap() = Clip { id, ..c };
        (p, id)
    }

    #[test]
    fn sound_of_a_video_and_a_second_song() {
        let (mut p, _) = song();
        p.media.push(Media { id: 200, dur: 60.0, audio: true, video: true, w: 1920, h: 1080, fps: 30.0, ..Default::default() });
        let (_, mut c) = p.clip_from(200, 0).unwrap();
        c.len = 100;
        let id = c.id;
        let t = p.of_kind(TrackKind::Video).first().copied().unwrap_or_else(|| p.add_track(TrackKind::Video));
        p.tracks[t].clips.push(c.clone());
        let new = p.lay_apart(&c, apart(0.0, 60.0, &[SongPart::Voice]));
        let (voice, _) = p.find(new[0]).unwrap();
        assert!(p.tracks[voice].kind == TrackKind::Audio && p.clip(id).unwrap().muted);
        // another one later in the video goes onto the same track
        let mut c = Clip { id: p.id(), start: 400, group: None, ..c };
        c.muted = false;
        let t = p.find(id).unwrap().0;
        p.tracks[t].clips.push(c.clone());
        let tracks = p.tracks.len();
        let new = p.lay_apart(&c, apart(0.0, 60.0, &[SongPart::Voice]));
        assert_eq!((p.find(new[0]).unwrap().0, p.tracks.len()), (voice, tracks));
    }
}
