//! Which files of the project are there, which did not work and can be tried again, and which were written over.
use crate::media::probe_as;
use crate::model::{Kind, Media, away};
use crate::ui::{Editor, Msg};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

const EVERY: Duration = Duration::from_secs(3);
/// a disk that sleeps may take that long to answer in the background
const WAIT: Duration = Duration::from_secs(10);

/// when a file was changed, and how long it is
type Stamp = (SystemTime, u64);
/// None for one that is not there
type Dates = BTreeMap<PathBuf, Option<Stamp>>;

#[derive(Default)]
pub struct Watch {
    dates: Dates,
    asked: Vec<PathBuf>,
    looked: Option<Instant>,
    looking: bool,
    told: HashSet<PathBuf>,
    /// the files as they were when they were first seen or read anew, what is kept of them is of those
    read: BTreeMap<PathBuf, Stamp>,
    /// other than that at the last look
    fresh: BTreeMap<PathBuf, Stamp>,
}

fn date(p: &Path) -> Option<Stamp> {
    p.metadata().ok().map(|m| (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len()))
}

impl Editor {
    pub fn is_gone(&self, m: &Media) -> bool {
        !m.is_line() && self.files.watch.dates.get(&m.path) == Some(&None)
    }
    pub fn has_missing(&self) -> bool {
        self.p.media.iter().any(|m| self.is_gone(m))
    }

    /// Looks at the files now, which can hold up the window for `PATIENCE`.
    pub(super) fn look_at_files(&mut self) {
        let paths = self.p.media.iter().filter(|m| !m.is_line()).map(|m| m.path.clone()).collect();
        self.files_are(away::each(paths, away::PATIENCE, date));
    }

    /// Once per frame. Looks at the files every few seconds and at new ones at once, in the background.
    pub(in crate::ui) fn watch_files(&mut self) {
        let paths: Vec<PathBuf> = self.p.media.iter().filter(|m| !m.is_line()).map(|m| m.path.clone()).collect();
        let w = &self.files.watch;
        if paths.is_empty() || w.looking {
            return;
        }
        if self.lacks.is_none() && paths == w.asked {
            self.say_what_is_silent();
        }
        // each look draws the window twice
        let every = EVERY * if crate::light::now().drawing { 4 } else { 1 };
        let w = &mut self.files.watch;
        if paths == w.asked
            && let Some(left) = w.looked.and_then(|t| every.checked_sub(t.elapsed()))
        {
            return self.ctx.request_repaint_after(left);
        }
        (w.looking, w.looked, w.asked) = (true, Some(Instant::now()), paths.clone());
        self.spawn_here(move || {
            let dates = away::each(paths, WAIT, date);
            Msg::Do(Box::new(move |ed| ed.files_are(dates)))
        });
    }

    fn say_what_is_silent(&mut self) {
        for (path, e) in self.bank.news() {
            let Some(m) = self.p.media.iter().find(|m| m.path == path && !self.is_gone(m)) else { continue };
            if self.files.watch.told.insert(path) {
                self.complain(tf!("{} has no sound: {e}", m.shown()));
            }
        }
    }

    fn files_are(&mut self, now: Dates) {
        let w = &mut self.files.watch;
        w.looking = false;
        let (mut changed, mut back) = (false, false);
        let mut over = vec![];
        for (p, at) in now {
            if let Some(at) = at {
                let read = *w.read.entry(p.clone()).or_insert(at);
                // one that is still being written is another one at every look
                if read == at {
                    w.fresh.remove(&p);
                } else if w.fresh.insert(p.clone(), at) == Some(at) {
                    w.fresh.remove(&p);
                    w.read.insert(p.clone(), at);
                    over.push((p.clone(), read));
                }
            }
            let was = w.dates.insert(p, at);
            changed |= was.is_some_and(|old| old != at);
            back |= was == Some(None) && at.is_some();
        }
        if changed {
            self.try_again(back);
        }
        for (path, old) in over {
            let treat = self.p.media.iter().find(|m| m.path == path).map(|m| m.treat.chosen()).unwrap_or_default();
            self.spawn_here(move || {
                let new = probe_as(&path, treat);
                Msg::Do(Box::new(move |ed| match new {
                    Ok(new) => ed.written_over(new),
                    // whoever writes it may not be done: what was there stays, and the next looks try again
                    Err(_) => _ = ed.files.watch.read.insert(path, old),
                }))
            });
        }
    }

    /// Another program has written over a file of the project, or it is read in another way now. No step for undo: all of them show the new one.
    pub(in crate::ui) fn written_over(&mut self, new: Media) {
        self.forget_file(&new.path);
        self.files.watch.told.remove(&new.path);
        let mine = |m: &Media| !m.is_line() && m.path == new.path;
        let Some(old) = self.p.media.iter().find(|m| mine(m)).cloned() else { return };
        self.in_every_step(|p| {
            let mut p = p.media.iter().any(mine).then(|| p.clone())?;
            for m in p.media.iter_mut().filter(|m| mine(m)) {
                let name = m.name.clone();
                *m = Media { name, ..std::mem::take(m).found_as(new.clone()) };
            }
            Some(p)
        });
        if new.still || new.loops || new.dur >= old.dur {
            return;
        }
        let mut n = 0;
        (*self.p).clone().in_all_lines(|p| {
            let end = new.dur + p.fps.secs(1);
            let clips = p.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.kind == Kind::Media(old.id) && !c.freeze);
            n += clips.filter(|c| c.part(p.fps).1 > end).count();
        });
        let name = old.shown();
        match n {
            0 => {}
            1 => self.say(tf!("{name} is shorter now, and a clip runs past its end")),
            n => self.say(tf!("{name} is shorter now, and {n} clips run past its end")),
        }
    }
}
