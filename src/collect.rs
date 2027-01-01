//! A project with all of its files in one folder, to archive it or to take it to another computer. Nothing of the original is
//! touched. The folder has another name until everything is in it, so a half one never looks whole.
use crate::media::probe;
use crate::model::*;
use crate::template::knows;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

/// where the files lie in it
pub const MEDIA: &str = "Media";
/// so much is copied before anybody looks whether to stop
const PIECE: u64 = 32 << 20;

#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub stop: AtomicBool,
}

/// what a folder will have in it
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Plan {
    /// the file, its name in the folder, its size
    pub files: Vec<(PathBuf, String, u64)>,
    pub bytes: u64,
    /// names of those that are not there, on a computer nobody has said yes to, or no video, sound or picture
    pub missing: Vec<String>,
}

/// The project without the files that no timeline shows.
pub fn only_used(p: &Project) -> Project {
    let mut p = p.clone();
    let clips = || p.kept_tracks().flat_map(|t| &t.clips);
    let takes = clips().flat_map(|c| c.takes.iter().map(|t| t.media));
    let others = clips().flat_map(|c| [c.media(), c.trans.as_ref().and_then(|t| t.picture), c.opening.map(|o| o.stand)]);
    let used: BTreeSet<Id> = takes.chain(others.flatten()).collect();
    p.media.retain(|m| m.is_line() || used.contains(&m.id));
    p
}

/// a name that every system takes and that no other file has, whether its letters are large or small
fn free_name(path: &Path, taken: &mut BTreeSet<String>) -> String {
    let clean = |s: Option<&std::ffi::OsStr>| -> String {
        let bad = |c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c);
        s.unwrap_or_default().to_string_lossy().chars().map(|c| if bad(c) { '_' } else { c }).collect()
    };
    let (stem, end) = (clean(path.file_stem()), clean(path.extension()));
    let dot = if end.is_empty() { "" } else { "." };
    let mut names = (1..).map(|n| if n == 1 { format!("{stem}{dot}{end}") } else { format!("{stem} {n}{dot}{end}") });
    names.find(|n| taken.insert(n.to_lowercase())).unwrap()
}

/// Looks at every file, so not in the thread of the window.
pub fn plan(p: &Project) -> Plan {
    let mut out = Plan::default();
    let (mut seen, mut taken) = (BTreeSet::new(), BTreeSet::new());
    for m in p.media.iter().filter(|m| !m.is_line() && !m.path.as_os_str().is_empty()) {
        if !seen.insert(&m.path) {
            continue;
        }
        // A project of a stranger can name any file. Whoever sends the folder back must not send a key or a letter with it.
        let size = std::fs::metadata(&m.path).ok().filter(|f| away::free(&m.path) && f.is_file()).map(|f| f.len());
        match size.filter(|_| knows(&m.path) || probe(&m.path).is_ok()) {
            Some(size) => {
                out.bytes += size;
                out.files.push((m.path.clone(), free_name(&m.path, &mut taken), size));
            }
            None => out.missing.push(m.name.clone()),
        }
    }
    out
}

/// Makes the folder `name` in `into`, or "name 2" when there is one, and gives the project file in it. After an error or a stop
/// nothing of it is left.
pub fn collect(p: &Project, plan: &Plan, name: &str, into: &Path, on: &Progress) -> Result<PathBuf, String> {
    let bad = |e: std::io::Error| tf!("could not write to {}: {}", into.display(), plain(&e));
    std::fs::create_dir_all(into).map_err(bad)?;
    let into = &into.canonicalize().map(simple).unwrap_or(into.into());
    let mut names = (1..10_000).map(|i| if i == 1 { name.to_string() } else { format!("{name} {i}") }).filter(|n| !into.join(n).exists());
    let (dir, half) = loop {
        let n = names.next().ok_or_else(|| bad(ErrorKind::AlreadyExists.into()))?;
        let half = into.join(tf!("{n} (unfinished)"));
        match std::fs::create_dir(&half) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            r => break r.map(|_| (into.join(n), half)).map_err(bad)?,
        }
    };
    let fill = || -> Result<(), String> {
        std::fs::create_dir(half.join(MEDIA)).map_err(bad)?;
        let mut now = BTreeMap::new();
        for (from, name, size) in &plan.files {
            copy(from, &half.join(MEDIA).join(name), *size, on)?;
            now.insert(from, dir.join(MEDIA).join(name));
        }
        let mut p = p.clone();
        p.media.iter_mut().for_each(|m| m.path = now.get(&m.path).cloned().unwrap_or(std::mem::take(&mut m.path)));
        p.save(&half.join(file_name(name)))?;
        rename_file(&half, &dir).map_err(bad)
    };
    match fill() {
        Ok(()) => Ok(dir.join(file_name(name))),
        Err(e) => {
            let _ = std::fs::remove_dir_all(&half);
            Err(e)
        }
    }
}

fn file_name(name: &str) -> String {
    format!("{name}.rustcut")
}

/// Windows gives the long form of a path, which other programs do not take
fn simple(path: PathBuf) -> PathBuf {
    path.to_str().and_then(|p| p.strip_prefix(r"\\?\")).filter(|p| p.get(1..2) == Some(":")).map_or(path.clone(), PathBuf::from)
}

fn copy(from: &Path, to: &Path, size: u64, on: &Progress) -> Result<(), String> {
    let read = |e: std::io::Error| tf!("could not open {}: {}", from.display(), plain(&e));
    let write = |e: std::io::Error| tf!("could not write to {}: {}", to.display(), plain(&e));
    let (mut a, mut b) = (File::open(from).map_err(read)?, File::create_new(to).map_err(write)?);
    let mut done = 0;
    loop {
        if on.stop.load(Relaxed) {
            return Err(crate::export::CANCELLED.into());
        }
        let n = std::io::copy(&mut (&mut a).take(PIECE), &mut b).map_err(write)?;
        done += n;
        on.done.fetch_add(n, Relaxed);
        if n < PIECE {
            break;
        }
    }
    // a stick that is full says so only now
    b.sync_all().map_err(write)?;
    if done < size { Err(tf!("{} got shorter while it was copied", from.display())) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::tests::{clear, dir};

    fn sound(p: &mut Project, path: &Path, what: &[u8]) -> Id {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, what).unwrap();
        let (id, name) = (p.id(), path.file_name().unwrap().to_string_lossy().into_owned());
        p.media.push(Media { id, name, path: path.into(), dur: 1.0, audio: true, ..Default::default() });
        id
    }

    #[test]
    fn a_project_and_its_files_move_into_one_folder() {
        let d = dir("collect");
        let mut p = Project::default();
        let a = sound(&mut p, &d.join("one/clip.wav"), b"first");
        let b = sound(&mut p, &d.join("two/CLIP.wav"), b"second");
        let unused = sound(&mut p, &d.join("two/clip 2.wav"), b"third");
        let again = p.id();
        p.media.push(Media { id: again, path: d.join("one/clip.wav"), name: "again".into(), audio: true, ..Default::default() });
        let gone = p.id();
        p.media.push(Media { id: gone, path: d.join("gone.wav"), name: "gone.wav".into(), audio: true, ..Default::default() });
        std::fs::write(d.join("key"), "-----BEGIN PRIVATE KEY-----").unwrap();
        let key = p.id();
        p.media.push(Media { id: key, path: d.join("key"), name: "key".into(), audio: true, ..Default::default() });
        for m in [a, b, again, gone] {
            let id = p.id();
            p.tracks[1].clips.push(Clip::new(id, Kind::Media(m), id as i64 * 40, 30));
        }
        p.save(&d.join("film.rustcut")).unwrap();
        let before = std::fs::read(d.join("film.rustcut")).unwrap();

        let all = plan(&p);
        assert_eq!(all.files.iter().map(|f| f.1.as_str()).collect::<Vec<_>>(), ["clip.wav", "CLIP 2.wav", "clip 2 2.wav"]);
        assert_eq!((all.bytes, all.missing.clone()), (5 + 6 + 5, vec!["gone.wav".to_string(), "key".into()]));
        let on = Progress::default();
        let to = collect(&p, &all, "Film", &d.join("out"), &on).unwrap();
        assert_eq!((to.file_name().unwrap().to_str(), on.done.load(Relaxed)), (Some("Film.rustcut"), 16));
        let q = Project::load(&to).unwrap();
        let text = |q: &Project, id: Id| std::fs::read_to_string(&q.media(id).unwrap().path).unwrap();
        assert_eq!([a, b, unused, again].map(|id| text(&q, id)), ["first", "second", "third", "first"]);
        assert!([a, b, unused].iter().all(|id| q.media(*id).unwrap().path.starts_with(to.parent().unwrap())));
        assert_eq!(q.media(gone).unwrap().path, d.join("gone.wav"), "it can still be found again");
        assert_eq!(q.tracks, p.tracks);
        assert_eq!(std::fs::read(d.join("film.rustcut")).unwrap(), before);

        // carried to another computer the files are found beside the project
        let other = d.join("stick");
        std::fs::rename(to.parent().unwrap(), &other).unwrap();
        let q = Project::load(&other.join("Film.rustcut")).unwrap();
        assert_eq!(q.media(b).unwrap().path, other.join("Media/CLIP 2.wav"));

        let few = only_used(&p);
        assert!(few.media(unused).is_none() && few.media(key).is_none() && few.media(b).is_some());
        clear(&d);
    }

    #[test]
    fn a_stop_or_an_error_leaves_nothing() {
        let d = dir("collect-stop");
        let mut p = Project::default();
        sound(&mut p, &d.join("a.wav"), b"first");
        let all = plan(&p);
        let on = Progress { stop: true.into(), ..Default::default() };
        let out = d.join("out");
        assert_eq!(collect(&p, &all, "Film", &out, &on).unwrap_err(), crate::export::CANCELLED);
        // it went away between the look and the copy
        std::fs::remove_file(d.join("a.wav")).unwrap();
        assert!(collect(&p, &all, "Film", &out, &Progress::default()).is_err());
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0);

        // what is there already stays
        std::fs::create_dir(out.join("Film")).unwrap();
        let to = collect(&p, &Plan::default(), "Film", &out, &Progress::default()).unwrap();
        assert_eq!(to, out.canonicalize().map(simple).unwrap().join("Film 2").join("Film.rustcut"));
        clear(&d);
    }
}
