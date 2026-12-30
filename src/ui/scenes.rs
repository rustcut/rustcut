//! A finished video is cut where its shots begin.
use crate::media::scene_changes;
use crate::model::*;
use crate::ui::widgets::{icon_button, icons};
use crate::ui::{Editor, Msg};
use eframe::egui::Ui;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::Duration;

#[derive(Default)]
struct Watch {
    stop: AtomicBool,
    percent: AtomicU32,
}

/// Looking for changes of shot goes on until this is dropped.
pub struct Job(Arc<Watch>);

impl Drop for Job {
    fn drop(&mut self) {
        self.0.stop.store(true, Relaxed);
    }
}

impl Editor {
    /// Look at what the selected videos show, or the one at the playhead, and cut them where a new shot begins.
    pub fn split_scenes(&mut self) {
        if self.scenes.is_some() {
            return self.say("rustcut is already looking for scene changes");
        }
        let sel = if self.sel.is_empty() { self.under_head(self.head()).into_iter().collect() } else { self.selected() };
        let tracks = self.p.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.lock);
        let clips = tracks.flat_map(|t| &t.clips).filter(|c| sel.contains(&c.id) && !c.freeze);
        let film = |c: &Clip| self.p.media_of(c).filter(|m| m.video && !m.still && !m.is_line() && !m.is_lottie()).cloned();
        let films: Vec<(Clip, Media)> = clips.filter_map(|c| Some((c.clone(), film(c)?))).collect();
        if films.is_empty() {
            return self.say("Select a video first, or move the playhead over one. In a compound clip, put it on the videos inside");
        }
        let (watch, fps, next) = (Arc::new(Watch::default()), self.p.fps, self.p.next_id);
        self.scenes = Some(Job(watch.clone()));
        self.spawn_here(move || {
            let parts: Vec<(f64, f64)> = films.iter().map(|(c, m)| (c.part(fps).0.max(0.0), c.part(fps).1.min(m.dur))).collect();
            let all = parts.iter().map(|p| p.1 - p.0).sum::<f64>().max(1e-3);
            let mut before = 0.0;
            let mut found = vec![];
            for ((c, m), part) in films.into_iter().zip(parts) {
                let go = |at: f64| {
                    watch.percent.store(((before + at - part.0) / all * 100.0).clamp(0.0, 99.0) as u32, Relaxed);
                    !watch.stop.load(Relaxed)
                };
                let changes = scene_changes(&m, part, go);
                found.push((c, m, changes));
                before += part.1 - part.0;
                if watch.stop.load(Relaxed) {
                    break;
                }
            }
            Msg::Do(Box::new(move |ed| {
                if ed.scenes.take_if(|j| Arc::ptr_eq(&j.0, &watch)).is_some() {
                    ed.cut_scenes(found, next);
                }
            }))
        });
    }

    /// `next`: clips with this number and those above are new since somebody asked
    fn cut_scenes(&mut self, found: Vec<(Clip, Media, Result<Vec<f64>, String>)>, next: Id) {
        let (mut cuts, mut clips, mut looked) = (0, 0, 0);
        for (was, m, changes) in found {
            let changes = match changes {
                Ok(c) => c,
                Err(e) => {
                    self.complain(e);
                    continue;
                }
            };
            looked += 1;
            // it may be in pieces by now, moved, or play at another speed, the seconds of its file are still right
            let mine = |c: &&Clip| c.id == was.id || c.id >= next && c.family() == was.family();
            let same = |c: &&Clip| self.p.media_of(c).is_some_and(|n| n.path == m.path);
            let open = self.p.tracks.iter().filter(|t| !t.lock).flat_map(|t| &t.clips);
            let ids: Vec<Id> = open.filter(mine).filter(same).map(|c| c.id).collect();
            clips += ids.len();
            if !changes.is_empty() && !ids.is_empty() {
                let p = self.edit();
                cuts += ids.into_iter().map(|id| p.cut_at_scenes(id, &changes)).sum::<usize>();
            }
        }
        match (cuts, clips) {
            _ if looked == 0 => {}
            (_, 0) => self.say("The clips have changed in the meantime, try again"),
            (0, _) => self.say("No scene changes found"),
            _ => self.say(tf!("Split into {} scenes", cuts + clips)),
        }
    }
}

/// How far it is, in the bar at the top, with a button to stop.
pub fn progress(ed: &mut Editor, ui: &mut Ui) {
    let Some(job) = &ed.scenes else { return };
    let percent = job.0.percent.load(Relaxed);
    if icon_button(ui, icons::STOP, None, "Stop looking for scene changes").clicked() {
        ed.scenes = None;
    }
    ui.weak(tf!("Looking for scenes {percent}%"));
    ui.ctx().request_repaint_after(Duration::from_millis(200));
}
