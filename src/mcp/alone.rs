//! `rustcut mcp FILE`: the tools on a project file, without a window. Whoever started it has allowed it, and every change is saved
//! at once.
use super::Call;
use super::tools::{Change, Desk, Learn, MOVED_ON, Now, Wishes};
use crate::lock::Mutex;
use crate::model::*;
use crate::render::{Gpu, Renderer};
use std::path::PathBuf;
use std::sync::Arc;

const UNDO: usize = 100;

pub struct Alone {
    gpu: Gpu,
    path: PathBuf,
    wishes: Arc<Wishes>,
    at: Mutex<At>,
}
struct At {
    p: Arc<Project>,
    state: u64,
    undo: Vec<Arc<Project>>,
    /// keeps the file as it was, before it is written for the first time
    backup: Option<Box<dyn FnOnce() + Send>>,
}

impl Alone {
    /// A file that is not there yet is made with the first change.
    pub fn new(path: PathBuf, gpu: Gpu, wishes: Wishes, backup: impl FnOnce() + Send + 'static) -> Result<Alone, String> {
        let p = if path.exists() { Project::load(&path)? } else { Project::default() };
        let at = At { p: Arc::new(p), state: 1, undo: vec![], backup: Some(Box::new(backup)) };
        Ok(Alone { gpu, path, wishes: wishes.into(), at: Mutex::new(at) })
    }
    fn show(&self, at: &At) -> Now {
        Now { p: at.p.clone(), state: at.state, path: Some(self.path.clone()), wishes: self.wishes.clone(), ..Default::default() }
    }
    fn write(&self, at: &mut At, p: Project) -> Result<(), String> {
        at.backup.take().into_iter().for_each(|b| b());
        p.save(&self.path)?;
        (at.p, at.state) = (Arc::new(p), at.state + 1);
        Ok(())
    }
}

/// The project after a change, before it is put in order. None when nothing is different.
pub fn tried(before: &Project, change: Change) -> Result<(String, Option<Project>), String> {
    let mut p = before.clone();
    let said = change(&mut p)?;
    let same = (Project { next_id: p.next_id, ..before.clone() }) == p;
    Ok((said, (!same).then_some(p)))
}
/// In order as after every step, or why it can not be.
pub fn settled(
    before: &Project,
    mut p: Project,
    drop_empty: bool,
    orphans: impl FnOnce(&Project, &mut Project),
) -> Result<Project, String> {
    // another timeline is another project to compare with
    let base = if p.open == before.open || before.open == 0 || p.open == 0 { before.clone() } else { p.clone() };
    p.settle(&base, drop_empty, orphans);
    p.as_saved().map_err(|e| format!("Nothing was changed. {e}"))?;
    Ok(p)
}

impl Desk for Alone {
    fn now(&self) -> Result<Now, String> {
        Ok(self.show(&self.at.lock().unwrap()))
    }
    fn allow(&self, _: &Call) -> Result<(), String> {
        Ok(())
    }
    fn change(&self, _: &Call, seen: Option<u64>, change: Change) -> Result<(String, Now), String> {
        let mut at = self.at.lock().unwrap();
        if seen.is_some_and(|s| s != at.state) {
            return Err(MOVED_ON.into());
        }
        let (said, new) = tried(&at.p, change)?;
        if let Some(p) = new {
            let p = settled(&at.p, p, true, |base, p| {
                if p.tracks.iter().flat_map(|t| &t.clips).any(|c| c.follow.is_some()) {
                    Renderer::new(self.gpu.clone()).orphans(base, p, 0);
                }
            })?;
            let old = at.p.clone();
            self.write(&mut at, p)?;
            at.undo.push(old);
            let many = at.undo.len().saturating_sub(UNDO);
            at.undo.drain(..many);
        }
        Ok((said, self.show(&at)))
    }
    fn learn(&self, learn: Learn) {
        let mut at = self.at.lock().unwrap();
        let with = |p: &Arc<Project>| {
            let mut p = (**p).clone();
            learn(&mut p);
            p
        };
        at.undo = at.undo.iter().map(|p| Arc::new(with(p))).collect();
        let (p, state) = (with(&at.p), at.state);
        // it is written again with the next change when this fails
        if let Err(e) = self.write(&mut at, p.clone()) {
            eprintln!("rustcut: {e}");
            at.p = Arc::new(p);
        }
        // no id and no time is another one now
        at.state = state;
    }
    fn undo(&self, _: &Call) -> Result<Now, String> {
        let mut at = self.at.lock().unwrap();
        let p = at.undo.last().cloned().ok_or("There is nothing to take back")?;
        self.write(&mut at, (*p).clone())?;
        at.undo.pop();
        Ok(self.show(&at))
    }
}
