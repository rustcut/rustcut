//! Compound clips that play from a finished picture. The timeline inside stays as it is and is what gets exported, the file is only
//! for looking: it is found by what lies inside, so a change there is seen at once and never an old picture.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::Arc;

/// A compound clip somebody wants to play from a file. Whether there is one says nobody here.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Baked {
    /// it was a compound clip before, and is one again without this
    Compound,
    /// it was made for this, so it is taken apart afterwards
    Clips,
}

/// All that the picture of a timeline depends on.
#[derive(Clone, PartialEq)]
pub struct Within {
    lines: Vec<Line>,
    files: Vec<Media>,
    tempo: Tempo,
}

/// The number of something that is in no project, only in what the player draws.
fn stand(id: Id) -> Id {
    FAR as Id + id
}

impl Project {
    /// Why this timeline can not be baked.
    pub fn no_bake(&self, line: Id) -> Option<&'static str> {
        let m = self.media(line)?;
        let line = m.line.as_ref()?;
        match () {
            _ if m.cams => Some("A multicam clip can't be baked. Make a compound clip of it first"),
            _ if line.0.globe || self.globe => Some("360° videos can't be baked"),
            _ if !m.video => Some("There is no picture in it, sound needs no baking"),
            _ => None,
        }
    }

    pub fn set_baked(&mut self, line: Id, baked: Option<Baked>) {
        self.media.iter_mut().filter(|m| m.id == line && m.is_line()).for_each(|m| m.baked = baked);
    }

    /// Play these compound clips as they are again. Gives the clips that are there then.
    pub fn unbake(&mut self, ids: &BTreeSet<Id>) -> BTreeSet<Id> {
        let of = |p: &Project, id: &Id| p.clip(*id).and_then(|c| p.media_of(c)).map(|m| (m.id, m.baked));
        let (apart, mut out): (BTreeSet<Id>, BTreeSet<Id>) =
            ids.iter().copied().partition(|id| of(self, id).is_some_and(|m| m.1 == Some(Baked::Clips)));
        for (line, _) in out.iter().filter_map(|id| of(self, id)).collect::<Vec<_>>() {
            self.set_baked(line, None);
        }
        out.extend(self.take_apart(&apart));
        out
    }

    /// None while it is open, or while the open one lies in it: that one changes all the time.
    pub fn within(&self, m: &Media) -> Option<Within> {
        let lines = self.lines_of(m)?;
        let clips = || lines.iter().flat_map(|l| &l.0.tracks).flat_map(|t| &t.clips);
        let guides = clips().filter_map(|c| c.trans.as_ref()?.picture);
        let used: BTreeSet<Id> = clips().filter_map(|c| c.media()).chain(guides).collect();
        // what somebody calls a file or thinks of it is not seen
        let bare = |m: &Media| Media {
            name: String::new(),
            filed: Filed::default(),
            parts: vec![],
            talks: vec![],
            credit: None,
            hands: None,
            ..m.clone()
        };
        let files = self.media.iter().filter(|m| !m.is_line() && used.contains(&m.id)).map(bare).collect();
        Some(Within { lines, files, tempo: self.tempo.clone() })
    }

    /// The same project with a finished picture in place of what is in these timelines. Only for the player. Sounds and markers
    /// inside stay, others listen to them.
    pub fn with_baked<'a>(&self, all: impl Iterator<Item = (Id, &'a Media, &'a Line)>) -> Project {
        let mut p = self.clone();
        for (id, film, line) in all {
            p.media.iter_mut().filter(|m| m.id == id).for_each(|m| m.line = Some(line.clone()));
            p.media.push(film.clone());
        }
        p
    }

    /// What `with_baked` needs for the timeline `id`: its file under a number of its own, and the timeline that shows it.
    pub fn baked_line(&self, id: Id, film: Media) -> Option<(Media, Line)> {
        let m = self.media(id)?;
        let mut t = (*m.line.as_ref()?.0).clone();
        let film = Media { id: stand(id), audio: false, sounds: vec![], ..film };
        t.tracks.iter_mut().filter(|t| t.kind == TrackKind::Video).for_each(|t| t.hide = true);
        let mut over = Track::new(TrackKind::Video, String::new());
        let len = (m.dur * t.fps.f64()).round() as i64;
        over.clips.push(Clip::new(stand(id), Kind::Media(film.id), 0, len));
        t.tracks.push(over);
        Some((film, Line(Arc::new(t))))
    }
}

impl Within {
    /// Another one for everything that looks different, the same on every start of the program.
    pub fn sum(&self, p: &Project) -> Option<u64> {
        use std::hash::{Hash, Hasher};
        // change it when the same project is drawn in another way
        const EDITION: u32 = 1;
        let mine = |m: &&Media| m.line.as_ref().is_some_and(|l| self.lines.iter().any(|x| Arc::ptr_eq(&x.0, &l.0)));
        let mut q = Project { media: self.files.clone(), tempo: self.tempo.clone(), ..Default::default() };
        q.media.extend(p.media.iter().filter(mine).map(|m| Media { id: m.id, line: m.line.clone(), ..Default::default() }));
        let text = serde_json::to_string(&q.packed()).ok()?;
        let mut h = std::hash::DefaultHasher::new();
        (EDITION, text).hash(&mut h);
        for f in &self.files {
            let on_disk = std::fs::metadata(&f.path).ok();
            on_disk.map(|m| (m.len(), m.modified().ok())).hash(&mut h);
        }
        Some(h.finish())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a main track with three clips and a text over the middle one
    fn film() -> Project {
        let mut p = Project::default();
        let file = p.id();
        p.media.push(Media { id: file, dur: 100.0, w: 64, h: 36, fps: 30.0, video: true, audio: true, ..Default::default() });
        for i in 0..3 {
            let id = p.id();
            p.tracks[0].clips.push(Clip { src_in: 5.0, ..Clip::new(id, Kind::Media(file), i * 60, 60) });
        }
        let over = p.id();
        p.place_above(Clip::new(over, Kind::Text(TextStyle::default()), 70, 20));
        p
    }

    #[test]
    fn unpacking_gives_back_what_was_there() {
        let mut p = film();
        let id = p.tracks[0].clips[1].id;
        {
            let c = p.clip_mut(id).unwrap();
            c.add_effect(EffectKind::find("blur").unwrap());
            c.anim(Param::X).key(10, 0.3);
            (c.speed, c.fade_in, c.color, c.name) = (1.5, 7, Some([1, 2, 3]), "Mine".into());
            c.trans = Some(Trans::dissolve(12));
        }
        p.tracks[0].clips[2].trans = Some(Trans::dissolve(8));
        let before = p.clone();
        let (new, _) = p.make_compound(&[id].into()).unwrap();
        let line = p.clip(new).unwrap().media().unwrap();
        p.set_baked(line, Some(Baked::Clips));
        assert!(p.no_bake(line).is_none() && p.within(p.media(line).unwrap()).is_some());
        assert_eq!(p.unbake(&[new].into()), [id].into());
        assert_eq!(p.tracks, before.tracks);
        assert_eq!((p.media, p.open), (before.media, 0));
    }

    #[test]
    fn a_compound_clip_stays_one_and_is_saved_for_everybody() {
        let mut p = film();
        let ids = p.tracks[0].clips.iter().map(|c| c.id).collect();
        let (new, _) = p.make_compound(&ids).unwrap();
        let line = p.clip(new).unwrap().media().unwrap();
        let version = |p: &Project| p.for_a_file().unwrap().0.version;
        let before = (p.clone(), version(&p));
        p.set_baked(line, Some(Baked::Compound));
        assert_eq!(version(&p), before.1, "an older rustcut plays it as it is, nothing is lost");
        let q = Project::read(&p.text().unwrap(), "x").unwrap();
        assert_eq!(q.media(line).unwrap().baked, Some(Baked::Compound));
        p.unbake(&[new].into());
        assert_eq!((p.tracks, p.media), (before.0.tracks, before.0.media));
    }

    #[test]
    fn every_change_of_the_picture_is_another_file() {
        let mut p = film();
        let ids = p.tracks[0].clips.iter().map(|c| c.id).collect();
        let (new, _) = p.make_compound(&ids).unwrap();
        let line = p.clip(new).unwrap().media().unwrap();
        let sum = |p: &Project| p.within(p.media(line).unwrap()).unwrap().sum(p).unwrap();
        let first = sum(&p);
        // neither what happens around it nor what is written down about a file
        p.clip_mut(new).unwrap().anim(Param::X).key(3, 0.5);
        p.media[0].filed.note = "good".into();
        assert_eq!(sum(&p), first);
        let main = p.main_line();
        p.open_line(line);
        assert!(p.within(p.media(line).unwrap()).is_none(), "it is open");
        let inner = p.tracks[0].clips[0].id;
        p.clip_mut(inner).unwrap().add_effect(EffectKind::find("blur").unwrap());
        p.open_line(main);
        assert_ne!(sum(&p), first);
        let q = Project::read(&p.text().unwrap(), "x").unwrap();
        assert_eq!(sum(&q), sum(&p), "the same after opening it again");
        // back to how it was: the old file is right again
        p.open_line(line);
        p.clip_mut(inner).unwrap().effects.clear();
        p.open_line(main);
        assert_eq!(sum(&p), first);
    }

    #[test]
    fn the_player_gets_the_file_and_all_sounds_stay() {
        let mut p = film();
        let ids = p.tracks[0].clips.iter().map(|c| c.id).collect();
        let (new, _) = p.make_compound(&ids).unwrap();
        let line = p.clip(new).unwrap().media().unwrap();
        let film = Media { path: "x.mov".into(), video: true, audio: true, w: 64, h: 36, dur: 6.0, ..Default::default() };
        let (film, shows) = p.baked_line(line, film).unwrap();
        let q = p.with_baked([(line, &film, &shows)].into_iter());
        let of = |p: &Project| p.inside(p.media(line).unwrap()).unwrap();
        let (a, b) = (of(&p), of(&q));
        let seen: Vec<_> = b.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.hide).flat_map(|t| &t.clips).collect();
        assert_eq!(seen.iter().map(|c| (c.media().unwrap(), c.start, c.len)).collect::<Vec<_>>(), [(film.id, 0, 180)]);
        assert_eq!((a.length(), q.media(line).unwrap().path.clone()), (b.length(), p.media(line).unwrap().path.clone()));
        let sounds = |p: &Project| p.tracks.iter().flat_map(|t| &t.clips).filter(|c| p.sounds(c)).cloned().collect::<Vec<_>>();
        assert_eq!(sounds(&a), sounds(&b));
    }
}
