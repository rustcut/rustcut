//! Folders for the files of a long project, and what somebody wrote down about a file. None of it is seen or heard.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Folder {
    pub id: Id,
    pub name: String,
    /// the folder it lies in, 0 for none
    #[serde(default, skip_serializing_if = "none")]
    pub inside: Id,
}

/// where a file lies in the library and what somebody thinks of it
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Filed {
    /// 0 for none
    #[serde(default, skip_serializing_if = "none")]
    pub folder: Id,
    /// 1 to 5, 0 for not rated
    #[serde(default, skip_serializing_if = "none")]
    pub stars: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

pub(super) fn none<T: Default + PartialEq>(n: &T) -> bool {
    *n == T::default()
}

impl Project {
    pub fn folder(&self, id: Id) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }

    /// The folders one goes through to this one, with itself at the end. Empty for 0 and for one that is gone.
    pub fn way_to(&self, id: Id) -> Vec<Id> {
        let mut way = vec![];
        let mut at = id;
        while let Some(f) = self.folder(at).filter(|f| !way.contains(&f.id)) {
            way.push(f.id);
            at = f.inside;
        }
        way.reverse();
        way
    }

    pub fn add_folder(&mut self, name: &str, inside: Id) -> Id {
        let id = self.id();
        self.folders.push(Folder { id, name: name.into(), inside });
        id
    }

    /// What was in it lies where the folder was, no file leaves the project.
    pub fn remove_folder(&mut self, id: Id) {
        let up = self.folder(id).map_or(0, |f| f.inside);
        self.folders.retain(|f| f.id != id);
        self.folders.iter_mut().filter(|f| f.inside == id).for_each(|f| f.inside = up);
        self.media.iter_mut().filter(|m| m.filed.folder == id).for_each(|m| m.filed.folder = up);
    }

    /// Whether a folder can lie in another: not in itself, nor in one that lies in it.
    pub fn folder_fits(&self, id: Id, into: Id) -> bool {
        !self.way_to(into).contains(&id)
    }

    /// Is every one of the words in its name, its note or the names of its folders?
    pub fn file_fits(&self, m: &Media, words: &str) -> bool {
        let folders = self.way_to(m.filed.folder);
        let folders = folders.iter().filter_map(|id| self.folder(*id)).map(|f| f.name.as_str());
        let shown = m.shown();
        let all = [&*m.name, &shown, &m.filed.note].into_iter().chain(folders).collect::<Vec<_>>().join("\n").to_lowercase();
        words.to_lowercase().split_whitespace().all(|w| all.contains(w))
    }

    pub(super) fn tidy_folders(&mut self) {
        let mut seen = BTreeSet::from([0]);
        self.folders.retain(|f| seen.insert(f.id));
        self.folders.truncate(FOLDERS_MOST.most);
        let there: BTreeSet<Id> = self.folders.iter().map(|f| f.id).collect();
        self.folders.iter_mut().filter(|f| !there.contains(&f.inside)).for_each(|f| f.inside = 0);
        for i in 0..self.folders.len() {
            // in a circle no way begins at the top
            let start = self.way_to(self.folders[i].id)[0];
            if self.folder(start).is_some_and(|f| f.inside != 0) {
                self.folders[i].inside = 0;
            }
        }
        for m in self.media.iter_mut().map(|m| &mut m.filed) {
            if !there.contains(&m.folder) {
                m.folder = 0;
            }
            m.stars = m.stars.min(5);
            if let Some((most, _)) = m.note.char_indices().nth(NOTE_MOST.most) {
                m.note.truncate(most);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> (Project, [Id; 3]) {
        let mut p = Project::default();
        let day = p.add_folder("Day 1", 0);
        let cam = p.add_folder("Camera A", day);
        let old = p.add_folder("Old", cam);
        for (name, folder) in [("clip.mp4", cam), ("clip.mp4", day), ("song.wav", 0)] {
            let id = p.id();
            let filed = Filed { folder, ..Default::default() };
            p.media.push(Media { id, name: name.into(), filed, dur: 1.0, audio: true, ..Default::default() });
        }
        (p, [day, cam, old])
    }

    #[test]
    fn folders_lie_in_each_other_and_never_take_files_along() {
        let (mut p, [day, cam, old]) = project();
        assert_eq!((p.way_to(old), p.way_to(0), p.way_to(99)), (vec![day, cam, old], vec![], vec![]));
        assert!(!p.folder_fits(day, old) && !p.folder_fits(cam, cam) && p.folder_fits(old, day) && p.folder_fits(old, 0));
        p.remove_folder(cam);
        assert_eq!(p.media.iter().map(|m| m.filed.folder).collect::<Vec<_>>(), [day, day, 0]);
        assert_eq!(p.way_to(old), [day, old]);
    }

    #[test]
    fn a_search_finds_names_notes_and_folders() {
        let (mut p, _) = project();
        p.media[1].filed.note = "Best take, Anna laughs".into();
        let found = |words: &str| (0..3).filter(|&i| p.file_fits(&p.media[i], words)).collect::<Vec<_>>();
        assert_eq!(found("CLIP"), [0, 1]);
        assert_eq!(found("anna best"), [1]);
        assert_eq!(found("camera clip"), [0]);
        assert_eq!(found("day anna"), [1]);
        assert_eq!((found("  "), found("anna song")), (vec![0, 1, 2], vec![]));
    }

    #[test]
    fn folders_and_notes_are_saved_and_a_strangers_are_put_right() {
        let (mut p, [day, cam, old]) = project();
        let version = |p: &Project| p.for_a_file().unwrap().0.version;
        p.media[2].filed = Filed { folder: old, stars: 4, color: Some([1, 2, 3]), note: "loud".into() };
        assert_eq!(version(&p), FILED);
        assert_eq!(Project::read(&p.text().unwrap(), "x").unwrap().media, p.media);
        p.folders.clear();
        p.media.iter_mut().for_each(|m| m.filed = Default::default());
        assert_eq!(version(&p), 1);
        assert!(!p.text().unwrap().contains("filed"));

        let (mut p, _) = project();
        p.folders[0].inside = old;
        p.folders.push(Folder { id: cam, name: "twice".into(), inside: 0 });
        p.folders.push(Folder { id: 500, name: "lost".into(), inside: 77 });
        p.media[0].filed = Filed { folder: 66, stars: 200, note: "x".repeat(NOTE_MOST.most + 9), color: None };
        p.check().unwrap();
        assert_eq!(p.folders.iter().map(|f| f.id).collect::<Vec<_>>(), [day, cam, old, 500]);
        assert!(p.folders.iter().all(|f| p.folder(p.way_to(f.id)[0]).unwrap().inside == 0) && p.folder(500).unwrap().inside == 0);
        assert_eq!((p.media[0].filed.folder, p.media[0].filed.stars, p.media[0].filed.note.len()), (0, 5, NOTE_MOST.most));
        assert!(p.next_id > 500);
    }
}
