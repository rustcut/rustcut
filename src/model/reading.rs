//! Texts that a voice of the computer reads. The sound is a file like a recording, and the file knows what it was made of, so it can
//! be said again after somebody has corrected the text.
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// How much quicker than it was said a voice may play to fit its text. More than that sounds hurried.
pub const READ_HURRY: f64 = 1.25;
/// how fast and how high a voice can be asked to speak: times the usual, and semitones
pub const READ_PACE: (f32, f32) = (0.5, 2.0);
pub const READ_TONE: f32 = 5.0;
/// letters in one go, some 40 minutes
pub const READ_MOST: usize = 40_000;

/// what a file with a voice was made of
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Reading {
    pub text: String,
    /// what the system calls the voice, and what people do
    pub voice: String,
    pub name: String,
    pub speed: f32,
    pub pitch: f32,
    /// the text clip it reads, None for a text that was typed only for it
    pub of: Option<Id>,
    /// what that clip said then, empty when it was the same: names are often written otherwise for a voice
    #[serde(skip_serializing_if = "String::is_empty")]
    pub wrote: String,
}

impl Default for Reading {
    fn default() -> Self {
        Reading { text: String::new(), voice: String::new(), name: String::new(), speed: 1.0, pitch: 0.0, of: None, wrote: String::new() }
    }
}

impl Reading {
    /// What to read for a clip that says `words` now: as it was written for the voice, until the clip says something else.
    pub fn for_words<'a>(&'a self, words: &'a str) -> &'a str {
        let then = if self.wrote.is_empty() { &self.text } else { &self.wrote };
        if words == then { &self.text } else { words }
    }

    pub fn tidy(&mut self) {
        for text in [&mut self.text, &mut self.wrote] {
            if let Some((most, _)) = text.char_indices().nth(READ_MOST) {
                text.truncate(most);
            }
        }
        (self.voice, self.name) = (one_line(&self.voice, 400), one_line(&self.name, 100));
        self.speed = if self.speed.is_finite() { self.speed.clamp(READ_PACE.0, READ_PACE.1) } else { 1.0 };
        self.pitch = if self.pitch.is_finite() { self.pitch.clamp(-READ_TONE, READ_TONE) } else { 0.0 };
    }
}

/// where a voice goes
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ReadAt {
    /// a frame, on any track with room there
    At(i64),
    /// the time of this text. The voice that has read it before goes
    Text(Id),
    /// the place of this clip, which is a voice too
    Instead(Id),
}

/// what became of voices that were put on the timeline
#[derive(Clone, PartialEq, Debug, Default)]
pub struct ReadOut {
    pub clips: Vec<Id>,
    /// how many are quicker now to fit their text, and how many are longer than it all the same
    pub quicker: usize,
    pub longer: usize,
    /// their text or clip is not there any more
    pub lost: usize,
}

impl Project {
    pub fn reading(&self, c: &Clip) -> Option<&Reading> {
        self.media_of(c)?.reading.as_deref()
    }

    /// The voice that reads this text.
    pub fn reads(&self, text: Id) -> Option<&Clip> {
        let files: Vec<Id> = self.media.iter().filter(|m| m.reading.as_ref().is_some_and(|r| r.of == Some(text))).map(|m| m.id).collect();
        self.tracks.iter().flat_map(|t| &t.clips).find(|c| c.media().is_some_and(|m| files.contains(&m)))
    }

    /// Puts voices on the timeline, all on one track and none over another: each waits for the one before it.
    pub fn read_out(&mut self, all: Vec<(ReadAt, Media)>) -> ReadOut {
        struct Now {
            media: Id,
            old: Option<Clip>,
            start: i64,
            /// where the text ends, when it has one
            to: Option<i64>,
        }
        let (mut out, mut now, mut track) = (ReadOut::default(), vec![], None);
        for (spot, m) in all {
            let text = match spot {
                ReadAt::Text(id) => Some(id),
                ReadAt::Instead(_) => m.reading.as_ref().and_then(|r| r.of),
                ReadAt::At(_) => None,
            };
            let text = text.and_then(|id| self.clip(id)).filter(|c| c.words().is_some()).map(|c| (c.id, c.start, c.end()));
            let old = match (spot, text) {
                (ReadAt::Instead(id), _) => self.clip(id),
                (_, Some(t)) => self.reads(t.0),
                _ => None,
            };
            let old = old.and_then(|c| self.family(c.family()).min_by_key(|c| c.start)).cloned();
            let start = match (spot, text, &old) {
                (ReadAt::At(at), ..) => at,
                (ReadAt::Text(_), Some(t), _) => t.1,
                (ReadAt::Instead(_), _, Some(c)) => c.start,
                _ => {
                    out.lost += 1;
                    continue;
                }
            };
            if let Some(c) = &old {
                let t = self.find(c.id).map(|f| f.0);
                track = track.or(t.filter(|&t| !self.tracks[t].lock));
                let same = |x: &Clip| x.family() == c.family();
                self.tracks.iter_mut().filter(|t| !t.lock).for_each(|t| t.clips.retain(|x| !same(x)));
                let file = c.media().filter(|&m| self.uses(m) == 0);
                self.media.retain(|m| Some(m.id) != file);
            }
            let media = self.id();
            self.media.push(Media { id: media, ..m });
            now.push(Now { media, old, start, to: text.filter(|t| (t.1..t.2).contains(&start)).map(|t| t.2) });
        }
        if now.is_empty() {
            return out;
        }
        now.sort_by_key(|n| n.start);

        let (mut clips, mut free) = (vec![], 0);
        for n in now {
            let Some((_, new)) = self.clip_from(n.media, n.start.max(free)) else { continue };
            let mut c = match n.old {
                // it is still there on a locked track
                Some(old) if self.clip(old.id).is_none() => spoken_instead(old, &new),
                _ => new,
            };
            let long = c.len as f64;
            if let Some(to) = n.to {
                c.speed = (long / (to - c.start).max(1) as f64).clamp(1.0, READ_HURRY);
            }
            c.len = ((long / c.speed + 0.01).floor() as i64).max(1);
            out.quicker += (n.to.is_some() && c.speed > 1.0) as usize;
            out.longer += n.to.is_some_and(|to| c.end() > to) as usize;
            free = c.end();
            out.clips.push(c.id);
            clips.push(c);
        }
        let room = |t: &Track| t.kind == TrackKind::Audio && !t.lock && clips.iter().all(|c| t.free(c.start, c.end()));
        let t = track.or_else(|| self.tracks.iter().position(room)).unwrap_or_else(|| self.add_track(TrackKind::Audio));
        let track = &mut self.tracks[t];
        if track.clips.is_empty() && track.name.starts_with("Audio ") {
            track.name = "Voice".into();
        }
        track.clips.append(&mut clips);
        track.sort();
        for i in 1..track.clips.len() {
            track.clips[i].start = track.clips[i].start.max(track.clips[i - 1].end());
        }
        out
    }
}

/// The new sound with everything that was done to the old one, but what is about moments of its file.
fn spoken_instead(old: Clip, new: &Clip) -> Clip {
    let mut c = Clip {
        kind: new.kind.clone(),
        start: new.start,
        len: new.len,
        src_in: 0.0,
        kin: 0,
        reverse: false,
        freeze: false,
        ramp: None,
        done: 0,
        repairs: vec![],
        takes: vec![],
        marks: vec![],
        said: Arc::default(),
        ..old
    };
    c.params.remove(&Param::Time);
    c.forget_cuts();
    c.fade_in = c.fade_in.min(c.len);
    c.fade_out = c.fade_out.min(c.len - c.fade_in);
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    /// seconds of sound, as it would come from a voice
    fn sound(secs: f64, of: Option<Id>) -> Media {
        let reading = Some(Box::new(Reading { text: "words".into(), voice: "test".into(), of, ..Default::default() }));
        Media {
            name: "words".into(),
            path: format!("/none/{secs}-{of:?}.wav").into(),
            dur: secs,
            audio: true,
            reading,
            ..Default::default()
        }
    }
    /// texts from and to these seconds, 30 frames each
    fn texts(all: &[(i64, i64)]) -> (Project, Vec<Id>) {
        let mut p = Project::default();
        let cues = all.iter().map(|&(a, b)| Cue { start: a * 1000, end: b * 1000, text: format!("Text {a}"), said: vec![] }).collect();
        let like = Clip::new(0, Kind::Text(TextStyle::default()), 0, 1);
        p.add_captions("Captions", cues, 0, &like);
        let ids = p.caption_rows("Captions").into_iter().map(|(t, i)| p.tracks[t].clips[i].id).collect();
        (p, ids)
    }
    fn voices(p: &Project) -> Vec<(i64, i64, f64)> {
        let clips = p.tracks.iter().filter(|t| t.kind == TrackKind::Audio).flat_map(|t| &t.clips);
        clips.map(|c| (c.start, c.len, (c.speed * 1000.0).round() / 1000.0)).collect()
    }
    fn read(p: &mut Project, ids: &[Id], secs: &[f64]) -> ReadOut {
        p.read_out(ids.iter().zip(secs).map(|(id, s)| (ReadAt::Text(*id), sound(*s, Some(*id)))).collect())
    }

    #[test]
    fn each_voice_begins_with_its_text_and_none_lies_over_another() {
        let (mut p, ids) = texts(&[(0, 2), (2, 4), (4, 6), (10, 12)]);
        assert_eq!(p.fps.f64(), 30.0);
        // fits, a little too long, much too long, fits
        let r = read(&mut p, &ids, &[1.5, 2.2, 5.0, 2.0]);
        assert_eq!(voices(&p), [(0, 45, 1.0), (60, 60, 1.1), (120, 120, 1.25), (300, 60, 1.0)]);
        assert_eq!((r.clips.len(), r.quicker, r.longer, r.lost), (4, 2, 1, 0));
        // the one after a long one waits, and catches up
        let (mut p, ids) = texts(&[(0, 2), (2, 4), (4, 6)]);
        let r = read(&mut p, &ids, &[3.0, 1.75, 1.0]);
        assert_eq!(voices(&p), [(0, 72, 1.25), (72, 48, 1.083), (120, 30, 1.0)]);
        assert_eq!((r.quicker, r.longer), (2, 1));
        assert!(p.check().is_ok());
    }

    #[test]
    fn said_again_it_stays_in_its_place() {
        let (mut p, ids) = texts(&[(0, 2), (2, 4), (4, 6)]);
        read(&mut p, &ids, &[1.0, 1.0, 1.0]);
        let old = p.reads(ids[1]).unwrap().clone();
        let c = p.clip_mut(old.id).unwrap();
        (c.start, c.gain, c.name) = (70, 3.0, "mine".into());
        p.split(old.id, 80).unwrap();
        let r = p.read_out(vec![(ReadAt::Instead(old.id), sound(1.5, Some(ids[1])))]);
        assert_eq!(voices(&p), [(0, 30, 1.0), (70, 45, 1.0), (120, 30, 1.0)]);
        let c = p.reads(ids[1]).unwrap();
        assert_eq!((c.id, c.gain, &c.name[..], r.clips), (old.id, 3.0, "mine", vec![old.id]));
        assert_eq!(p.media.len(), 3, "the file nobody uses is gone");
        // all of them again after a change: at their texts, on the same track
        let r = read(&mut p, &ids, &[1.0, 5.0, 1.0]);
        assert_eq!(voices(&p), [(0, 30, 1.0), (60, 120, 1.25), (180, 24, 1.25)]);
        assert_eq!((r.longer, p.media.len(), p.tracks.iter().filter(|t| t.name == "Voice").count()), (2, 3, 1));
    }

    #[test]
    fn a_longer_one_pushes_what_comes_after_it() {
        let (mut p, ids) = texts(&[(0, 2), (2, 4)]);
        read(&mut p, &ids, &[1.0, 1.0]);
        let first = p.reads(ids[0]).unwrap().id;
        p.read_out(vec![(ReadAt::Instead(first), sound(4.0, Some(ids[0])))]);
        assert_eq!(voices(&p), [(0, 96, 1.25), (96, 30, 1.0)]);
    }

    #[test]
    fn a_typed_text_goes_to_the_playhead_and_covers_nothing() {
        let mut p = Project::default();
        p.media.push(Media { reading: None, id: 1, ..sound(10.0, None) });
        p.next_id = 5;
        let (_, song) = p.clip_from(1, 0).unwrap();
        p.place(TrackKind::Audio, song);
        let r = p.read_out(vec![(ReadAt::At(60), sound(2.0, None))]);
        let c = p.clip(r.clips[0]).unwrap().clone();
        let t = p.find(c.id).unwrap().0;
        assert_eq!((c.start, c.len, c.speed, &p.tracks[t].name[..], p.tracks[t].clips.len()), (60, 60, 1.0, "Voice", 1));
        assert_eq!((r.quicker, r.longer), (0, 0));
        // a speed somebody has given it stays
        p.set_speed(c.id, 1.5);
        p.read_out(vec![(ReadAt::Instead(c.id), sound(3.0, None))]);
        assert_eq!((p.clip(c.id).unwrap().start, p.clip(c.id).unwrap().len), (60, 60));
    }

    #[test]
    fn what_is_gone_or_locked_is_left_alone() {
        let (mut p, ids) = texts(&[(0, 2), (2, 4)]);
        p.tracks.iter_mut().for_each(|t| t.clips.retain(|c| c.id != ids[0]));
        let r = read(&mut p, &ids, &[1.0, 1.0]);
        assert_eq!((r.lost, r.clips.len(), p.media.len()), (1, 1, 1));
        let t = p.find(r.clips[0]).unwrap().0;
        p.tracks[t].lock = true;
        let was = p.tracks[t].clone();
        let r = read(&mut p, &ids[1..], &[1.5]);
        assert!(p.tracks[t] == was && !was.clips.iter().any(|c| c.id == r.clips[0]));
        assert!(p.clip(r.clips[0]).is_some() && p.media.len() == 2);
    }

    #[test]
    fn what_was_read_is_saved_and_an_older_rustcut_does_not_lose_it() {
        let (mut p, ids) = texts(&[(0, 2)]);
        let version = |p: &Project| serde_json::from_str::<serde_json::Value>(&p.text().unwrap()).unwrap()["version"].clone();
        assert!(version(&p) != READS && !p.text().unwrap().contains("reading"));
        read(&mut p, &ids, &[1.0]);
        assert_eq!(version(&p), READS);
        let q = Project::read(&p.text().unwrap(), "p").unwrap();
        assert_eq!(q.media[0].reading, p.media[0].reading);
        // from a stranger
        let r = p.media[0].reading.as_mut().unwrap();
        (r.speed, r.pitch, r.text, r.voice) = (f32::NAN, 900.0, "ы".repeat(READ_MOST + 5), "a\nb".into());
        p.check().unwrap();
        let r = p.media[0].reading.as_ref().unwrap();
        assert_eq!((r.speed, r.pitch, r.text.chars().count(), &r.voice[..]), (1.0, READ_TONE, READ_MOST, "a b"));
    }

    #[test]
    fn in_another_project_it_belongs_to_no_text() {
        let (mut p, ids) = texts(&[(0, 2)]);
        read(&mut p, &ids, &[1.0]);
        let mut q = Project::default();
        let c = q.bring(&p, p.reads(ids[0]).unwrap(), &mut Default::default()).unwrap();
        assert_eq!(q.reading(&c).map(|r| (r.of, &r.text[..])), Some((None, "words")));
    }
}
