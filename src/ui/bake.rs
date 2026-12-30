//! Baked clips: finds the file for each in the cache, or makes it in the background, and hands the player a project that shows it.
//! Somebody only says that a clip shall be baked. What was changed inside is baked anew when nothing happens for a moment.
use crate::export::{self, CANCELLED, Format, Progress, Settings};
use crate::media::{cache_dir, cache_grew, free_space, probe};
use crate::model::*;
use crate::ui::export::size_name;
use crate::ui::{Action, Editor, Msg};
use std::collections::{BTreeSet, HashMap};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant, SystemTime};

/// Lines of the picture at most. It is only for looking, exports are made from what is inside.
const LINES: u32 = 1080;
const QUIET: Duration = Duration::from_millis(1500);

#[derive(Default)]
pub struct State {
    ready: HashMap<Id, Ready>,
    job: Option<Job>,
    /// what did not work is not tried again before something in it changes
    failed: HashMap<Id, Within>,
    seen: Option<Arc<Project>>,
    changed: Option<Instant>,
    /// a project, and how the player shows it
    played: Option<(Arc<Project>, Arc<Project>)>,
}

struct Ready {
    within: Within,
    film: Media,
    line: Line,
    size: u64,
    /// the cache leaves files alone that are locked
    _held: File,
}

struct Job {
    line: Id,
    within: Within,
    prog: Arc<Progress>,
}

pub enum Stage {
    Waits,
    /// 0 to 1
    Bakes(f32),
    /// bytes
    Ready(u64),
    Failed,
}

impl State {
    pub fn forget(&mut self) {
        self.stop();
        *self = State::default();
    }
    fn stop(&mut self) {
        self.job.take().into_iter().for_each(|j| j.prog.stop.store(true, Relaxed));
    }
}

impl Editor {
    /// How far the file of this timeline is, None when nobody wants one.
    pub fn bake_stage(&self, m: &Media) -> Option<Stage> {
        m.baked?;
        let part = |n: i64, of: i64| n as f32 / of.max(1) as f32;
        Some(match &self.bake {
            b if b.ready.contains_key(&m.id) => Stage::Ready(b.ready[&m.id].size),
            b if b.failed.contains_key(&m.id) => Stage::Failed,
            State { job: Some(j), .. } if j.line == m.id => Stage::Bakes(part(j.prog.done.load(Relaxed), j.prog.total.load(Relaxed))),
            _ => Stage::Waits,
        })
    }

    /// What the player draws for `p`: baked clips from their files, as long as nothing in them has changed.
    pub fn as_played(&mut self, p: Arc<Project>) -> Arc<Project> {
        if self.bake.ready.is_empty() {
            return p;
        }
        if let Some((_, q)) = self.bake.played.as_ref().filter(|x| Arc::ptr_eq(&x.0, &p)) {
            return q.clone();
        }
        let good = |(id, r): &(&Id, &Ready)| p.media(**id).is_some_and(|m| m.baked.is_some() && p.within(m).as_ref() == Some(&r.within));
        let all: Vec<_> = self.bake.ready.iter().filter(good).map(|(id, r)| (*id, &r.film, &r.line)).collect();
        let q = if all.is_empty() { p.clone() } else { Arc::new(p.with_baked(all.into_iter())) };
        self.bake.played = Some((p, q.clone()));
        q
    }

    pub(super) fn bake_tick(&mut self) {
        let p = self.p.clone();
        if !self.bake.seen.as_ref().is_some_and(|s| Arc::ptr_eq(s, &p)) {
            self.bake.seen = Some(p.clone());
            self.bake.changed = Some(Instant::now());
            // one that is open is looked at again when somebody leaves it
            let good = |id: &Id, was: &Within| p.media(*id).is_some_and(|m| m.baked.is_some() && p.within(m).is_none_or(|w| w == *was));
            self.bake.ready.retain(|id, r| good(id, &r.within));
            self.bake.failed.retain(|id, w| good(id, w));
            if self.bake.job.as_ref().is_some_and(|j| !good(&j.line, &j.within)) {
                self.bake.stop();
            }
        }
        if self.bake.job.is_some() {
            return self.ctx.request_repaint_after(Duration::from_millis(200));
        }
        let b = &self.bake;
        let wants = |m: &&Media| m.baked.is_some() && !b.ready.contains_key(&m.id) && !b.failed.contains_key(&m.id);
        let Some((line, within)) = p.media.iter().filter(wants).find_map(|m| Some((m.id, p.within(m)?))) else { return };
        let quiet = self.bake.changed.map_or(QUIET, |t| t.elapsed());
        if self.rate != 0.0 || self.export.running() || self.ctx.input(|i| i.pointer.any_down()) || quiet < QUIET {
            return self.ctx.request_repaint_after(Duration::from_millis(300));
        }
        let prog = Arc::new(Progress::default());
        self.bake.job = Some(Job { line, within: within.clone(), prog: prog.clone() });
        let (q, _) = self.seen_from(line);
        let (gpu, bank) = (self.renderer.gpu.clone(), self.bank.fork());
        self.spawn_here(move || {
            let done = within.sum(&p).ok_or(String::new()).and_then(|sum| {
                let file = file_of(sum);
                take(&file).or_else(|_| {
                    let made = make(&q, file, prog.clone(), |set| export::run(&q, set, gpu, &bank, &prog))?;
                    cache_grew();
                    take(&made)
                })
            });
            Msg::Do(Box::new(move |ed| ed.baked(line, within, done)))
        });
    }

    fn baked(&mut self, line: Id, within: Within, done: Result<(Media, File, u64), String>) {
        // stopped, and maybe another one runs already
        if !self.bake.job.as_ref().is_some_and(|j| j.line == line && j.within == within) {
            return;
        }
        self.bake.job = None;
        match done {
            Ok((film, held, size)) => {
                let Some((film, shows)) = self.p.baked_line(line, film) else { return };
                self.bake.ready.insert(line, Ready { within, film, line: shows, size, _held: held });
                self.bake.played = None;
            }
            Err(e) if e == CANCELLED => {}
            Err(e) => {
                self.bake.failed.insert(line, within);
                self.complain(tf!("This clip could not be baked, so it plays as before: {e}"));
            }
        }
    }

    pub(super) fn bake_act(&mut self, a: Action) {
        let sel = self.selected();
        let line = |p: &Project, id: &Id| p.clip(*id).and_then(|c| p.media_of(c)).filter(|m| m.is_line()).map(|m| m.id);
        if sel.is_empty() {
            return self.say("Select the clips first");
        }
        if a == Action::Unbake {
            self.sel = self.edit().unbake(&sel);
            return;
        }
        let before = self.p.clone();
        let mut lines: BTreeSet<Id> = sel.iter().filter_map(|id| line(&self.p, id)).collect();
        let mut kind = Baked::Compound;
        if sel.iter().any(|id| line(&self.p, id).is_none()) {
            self.line_act(Action::MakeCompound);
            lines = self.sel.iter().filter_map(|id| line(&self.p, id)).collect();
            kind = Baked::Clips;
            if Arc::ptr_eq(&before, &self.p) {
                return; // it has said why
            }
        }
        if let Some(why) = lines.iter().find_map(|m| self.p.no_bake(*m)) {
            (self.p, self.sel) = (before, sel);
            return self.say(why);
        }
        // a single clip is still called what it was called
        if let (Baked::Clips, Some(c)) = (kind, sel.first().filter(|_| sel.len() == 1).and_then(|id| before.clip(*id))) {
            let name = before.called(c);
            self.edit().media.iter_mut().filter(|m| lines.contains(&m.id)).for_each(|m| m.name = name.into());
        }
        for m in lines {
            self.bake.failed.remove(&m);
            if self.p.media(m).is_some_and(|m| m.baked.is_none()) {
                self.edit().set_baked(m, Some(kind));
            }
        }
        self.bake.changed = None;
    }
}

// stays English
fn file_of(sum: u64) -> PathBuf {
    cache_dir().join(format!("{sum:016x}.mov"))
}

/// a finished file from now or from an earlier time
fn take(file: &Path) -> Result<(Media, File, u64), String> {
    let bad = |e: std::io::Error| tf!("could not open {}: {}", file.display(), plain(&e));
    // writing is only for the date: the cache drops what was not used for the longest time
    let f = File::options().read(true).append(true).open(file).map_err(bad)?;
    let _ = f.set_modified(SystemTime::now());
    let _ = f.try_lock_shared();
    let size = f.metadata().map_err(bad)?.len();
    Ok((probe(file)?, f, size))
}

fn make(q: &Project, file: PathBuf, prog: Arc<Progress>, run: impl FnOnce(&Settings)) -> Result<PathBuf, String> {
    let k = (LINES as f64 / q.w.min(q.h) as f64).min(1.0);
    let even = |x: u32| ((x as f64 * k / 2.0).round() as u32 * 2).max(16);
    let set = Settings {
        profile: "4444".into(), // the only one that keeps empty places empty
        replace: true,
        range: Some((0, q.length())),
        w: even(q.w),
        h: even(q.h),
        ..Settings::new(q, file, Format::ProRes)
    };
    let bits = set.format.profile(&set.profile).map_or(0.0, |p| p.bits);
    let size = (bits / 8.0 * set.w as f64 * set.h as f64 * q.length() as f64) as u64;
    if free_space(&cache_dir()).is_some_and(|free| free < size + (1 << 30)) {
        return Err(tf!("it needs up to {}, and there is not enough room for that where the cache is", size_name(size)));
    }
    run(&set);
    let end = prog.end.lock().unwrap().take();
    end.unwrap_or(Err(CANCELLED.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::tests::{clear, dir, make as film};
    use crate::render::{Gpu, Renderer};

    fn wait(ed: &mut Editor, done: impl Fn(&Editor) -> bool) {
        let start = Instant::now();
        while !done(ed) {
            assert!(start.elapsed() < Duration::from_secs(600), "still not baked: {:?}", ed.toasts.last());
            ed.tick();
            ed.settle();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn picture(r: &mut Renderer, p: &Project, frame: i64) -> Vec<u8> {
        assert!(r.draw(p, frame, (320, 180), true));
        r.grab(false).read(&r.gpu.clone()).unwrap()
    }

    /// the most any channel differs, and how much on average
    fn differ(a: &[u8], b: &[u8]) -> (u8, f64) {
        let d = || a.iter().zip(b).map(|(a, b)| a.abs_diff(*b));
        (d().max().unwrap(), d().map(|x| x as f64).sum::<f64>() / a.len() as f64)
    }

    #[test]
    fn a_baked_clip_looks_the_same_and_a_change_inside_is_seen_at_once() {
        let d = dir("bake");
        let file = d.join("a.mp4");
        film(&["-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=2", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-qp", "10"], &file);
        let mut p = Project { w: 320, h: 180, ..Default::default() };
        let m = p.id();
        p.media.push(Media { id: m, ..probe(&file).unwrap() });
        let (below, half, text) = (p.id(), p.id(), p.id());
        p.tracks[0].clips.push(Clip::new(below, Kind::Media(m), 0, 60));
        // it lies over the one below, smaller and half see-through, so the empty places of its file count
        let mut c = Clip::new(half, Kind::Media(m), 10, 40);
        c.src_in = 0.5;
        c.anim(Param::Scale).v = 0.5;
        c.anim(Param::Opacity).v = 0.6;
        c.add_effect(EffectKind::find("blur").unwrap());
        p.place_above(c);
        let words = TextStyle { text: "Words".into(), size: 60.0, ..Default::default() };
        p.place_above(Clip::new(text, Kind::Text(words), 15, 20));

        let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
        ed.replace_project(p, None);
        ed.edit().linked = false;
        ed.settle();
        let before = ed.p.clone();
        ed.sel = [half, text].into();
        ed.act(Action::Bake);
        ed.settle();
        let clip = *ed.sel.first().unwrap();
        let line = ed.p.clip(clip).unwrap().media().unwrap();
        let ready = move |ed: &Editor| matches!(ed.bake_stage(ed.p.media(line).unwrap()), Some(Stage::Ready(_)));
        wait(&mut ed, ready);
        let size = |ed: &Editor| if let Some(Stage::Ready(n)) = ed.bake_stage(ed.p.media(line).unwrap()) { n } else { 0 };
        println!("{} kB for 40 frames of 320x180", size(&ed) / 1000);

        let (mut live, mut baked) = (Renderer::new(Gpu::headless().unwrap()), Renderer::new(Gpu::headless().unwrap()));
        let played = ed.as_played(ed.p.clone());
        assert!(!Arc::ptr_eq(&played, &ed.p));
        for f in [9, 10, 11, 20, 34, 35, 49, 50] {
            let (most, mean) = differ(&picture(&mut live, &ed.p, f), &picture(&mut baked, &played, f));
            println!("frame {f}: {most} of 255 at most, {mean:.3} on average");
            assert!(most <= 5 && mean < 0.3, "frame {f}: {most}, {mean}");
        }

        // inside: another size of the text. The file is wrong at once, not when somebody bakes again
        let main = ed.p.main_line();
        ed.open_line(line);
        let c = ed.edit().clip_mut(text).unwrap();
        c.anim(Param::Scale).v = 2.0;
        ed.settle();
        let mut back = (*ed.p).clone();
        back.open_line(main);
        let back = Arc::new(back);
        assert!(Arc::ptr_eq(&ed.as_played(back.clone()), &back));
        ed.open_line(main);
        ed.tick();
        assert!(!ready(&ed));
        wait(&mut ed, ready);
        // undone, the first file is right again and nothing is made
        ed.undo();
        ed.open_line(main);
        ed.tick();
        assert!(!ready(&ed));
        wait(&mut ed, ready);

        ed.sel = [clip].into();
        ed.act(Action::Unbake);
        ed.settle();
        assert_eq!((&ed.p.tracks, &ed.p.media), (&before.tracks, &before.media));
        let p = ed.p.clone();
        assert!(Arc::ptr_eq(&ed.as_played(p.clone()), &p));
        clear(&d);
    }

    #[test]
    fn what_can_not_be_baked_says_so_and_stays() {
        let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
        let mut p = Project::default();
        let (id, c) = (p.id(), p.id());
        let (path, name) = ("/gone.mp4".into(), "gone".into());
        p.media.push(Media { id, path, name, dur: 9.0, w: 64, h: 36, fps: 30.0, video: true, ..Default::default() });
        p.tracks[0].clips.push(Clip::new(c, Kind::Media(id), 0, 60));
        ed.replace_project(p, None);
        ed.sel = [c].into();
        ed.act(Action::Bake);
        ed.settle();
        let line = ed.p.clip(*ed.sel.first().unwrap()).unwrap().media().unwrap();
        let failed = move |ed: &Editor| matches!(ed.bake_stage(ed.p.media(line).unwrap()), Some(Stage::Failed));
        wait(&mut ed, failed);
        assert!(ed.toasts.last().unwrap().0.contains("gone"), "{:?}", ed.toasts.last());
        let p = ed.p.clone();
        assert!(Arc::ptr_eq(&ed.as_played(p.clone()), &p));
    }
}
