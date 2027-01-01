//! Hiding the jumps in a recording with morph cuts, and looking in the background whether the pictures at a cut fit at all.
use crate::model::*;
use crate::render::ALIKE;
use crate::ui::library::transitions::show_details;
use crate::ui::{Editor, Msg};
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

/// cuts that are looked at in one go, others wait for the same renderer
const AT_ONCE: usize = 4;

#[derive(Default)]
pub struct State {
    /// What was found out: what the cut looked like then, and whether both pictures have enough in common.
    known: HashMap<Id, (u64, bool)>,
    /// clips to look at, and whether the morph cut goes when they do not fit
    waiting: Vec<(Id, bool)>,
    looking: bool,
    gone: usize,
}

/// Everything that makes the two pictures at the cut into this clip.
fn look_of(p: &Project, id: Id) -> Option<u64> {
    let (t, i) = p.find(id)?;
    let (a, b) = (p.tracks[t].touching(i)?, &p.tracks[t].clips[i]);
    let mut h = DefaultHasher::new();
    (p.w, p.h, p.fps.num, p.fps.den).hash(&mut h);
    for (c, at) in [(a, a.len), (b, 0)] {
        let moment = (c.moment(at as f64, p.fps) * 1000.0).round() as i64;
        // more words that go elsewhere change none of its two pictures
        let (mut looks, none) = (c.clone(), Clip::new(0, c.kind.clone(), 0, 0));
        (looks.id, looks.start, looks.len, looks.src_in, looks.done, looks.kin, looks.seed) = (0, 0, 0, 0.0, 0, 0, 0);
        (looks.cut_before, looks.cut_after, looks.moved, looks.marks, looks.said) = (vec![], vec![], vec![], vec![], none.said);
        (looks.trans, looks.group, looks.seam) = (None, None, Seam::None);
        (moment, serde_json::to_string(&looks).ok()?).hash(&mut h);
    }
    Some(h.finish())
}

impl Editor {
    /// Do the pictures at the cut into this clip have enough in common for a morph cut? None until somebody has looked.
    pub fn pictures_fit(&mut self, id: Id) -> Option<bool> {
        let now = look_of(&self.p, id)?;
        let known = self.jumps.known.get(&id).filter(|k| k.0 == now).map(|k| k.1);
        if known.is_none() && !self.ctx.input(|i| i.pointer.any_down()) {
            self.look_at_cuts(&[id], false);
        }
        known
    }

    /// Look at these cuts in the background. With `strict` those that do not fit lose their morph cut, in every step of the history.
    fn look_at_cuts(&mut self, clips: &[Id], strict: bool) {
        for id in clips {
            match self.jumps.waiting.iter_mut().find(|w| w.0 == *id) {
                Some(w) => w.1 |= strict,
                None => self.jumps.waiting.push((*id, strict)),
            }
        }
        if self.jumps.looking || self.jumps.waiting.is_empty() {
            return;
        }
        let n = self.jumps.waiting.len().min(AT_ONCE);
        let some: Vec<(Id, bool)> = self.jumps.waiting.drain(..n).collect();
        let (p, paint) = (self.p.clone(), self.painter());
        self.jumps.looking = true;
        self.spawn_here(move || {
            let ids: Vec<Id> = some.iter().map(|s| s.0).collect();
            let found = {
                let p = p.clone();
                paint(Box::new(move |r| Some(ids.iter().map(|id| r.morph_fit(&p, *id)).collect::<Vec<_>>())))
            };
            Msg::Do(Box::new(move |ed| {
                ed.jumps.looking = false;
                for ((id, strict), fit) in some.into_iter().zip(found.into_iter().flatten().chain(std::iter::repeat(None))) {
                    // what can not be looked at is no reason to complain
                    let fits = fit.is_none_or(|f| f >= ALIKE);
                    let Some(look) = look_of(&p, id) else { continue };
                    ed.jumps.known.insert(id, (look, fits));
                    if strict && !fits {
                        ed.leave_out(id, look);
                    }
                }
                if ed.jumps.waiting.is_empty() {
                    match std::mem::take(&mut ed.jumps.gone) {
                        0 => {}
                        1 => ed.say("One cut stays as it is, its two pictures differ too much"),
                        n => ed.say(tf!("{n} cuts stay as they are, their two pictures differ too much")),
                    }
                }
                ed.look_at_cuts(&[], false);
            }))
        });
    }

    fn leave_out(&mut self, id: Id, look: u64) {
        let here = |p: &Project| p.clip(id).is_some_and(|c| c.trans.as_ref().is_some_and(|t| t.morphs())) && look_of(p, id) == Some(look);
        self.jumps.gone += here(&self.p) as usize;
        self.in_every_step(|p| {
            here(p).then(|| {
                let mut p = p.clone();
                p.clip_mut(id).expect("it is here").trans = None;
                p
            })
        });
    }

    /// The switch in the transcript: morph cuts wherever words were cut out, also later ones, or none there any more.
    pub fn hide_word_jumps(&mut self, on: bool) {
        self.edit().hide_jumps = on;
        if on { self.hide_new_jumps(&Default::default()) } else { self.edit().show_word_jumps() }
    }

    /// Hide the jumps that were not there `before`.
    pub fn hide_new_jumps(&mut self, before: &Project) {
        let old: HashSet<Id> = before.word_jumps().into_iter().collect();
        let fresh: Vec<Id> = self.p.word_jumps().into_iter().filter(|id| !old.contains(id)).collect();
        self.morph_these(&fresh);
    }

    fn morph_these(&mut self, clips: &[Id]) -> usize {
        let new = self.new_turn(MORPH);
        let got = self.edit().morph(clips, &new);
        self.look_at_cuts(&got, true);
        got.len()
    }

    /// The cuts between selected clips. With one clip that is the cut before it or else the one after, with none the closest one.
    pub(super) fn hide_selected_jumps(&mut self) {
        let (sel, head, p) = (self.selected(), self.head(), self.p.clone());
        let film = p.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.lock);
        let cuts: Vec<(&Track, usize)> =
            film.flat_map(|t| (0..t.clips.len()).map(move |i| (t, i))).filter(|(t, i)| t.touching(*i).is_some()).collect();
        let has = |t: &Track, i: usize| sel.contains(&t.clips[i].id);
        let mut some: Vec<_> = cuts.iter().filter(|(t, i)| has(t, *i) && has(t, i - 1)).collect();
        if some.is_empty() {
            some = cuts.iter().filter(|(t, i)| has(t, *i)).collect();
        }
        if some.is_empty() {
            some = cuts.iter().filter(|(t, i)| has(t, i - 1)).collect();
        }
        if some.is_empty() && sel.is_empty() {
            some.extend(cuts.iter().min_by_key(|(t, i)| (t.clips[*i].start - head).abs()));
        }
        if some.is_empty() {
            return self.say("Nothing jumps here. Select two clips that touch");
        }
        let jumps: Vec<Id> = some.iter().filter(|(t, i)| p.jumps_at(t, *i)).map(|(t, i)| t.clips[*i].id).collect();
        if jumps.is_empty() {
            return self.say("Only a cut inside of one recording can be hidden like this");
        }
        // what somebody asks for takes the place of another transition
        self.edit().tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| jumps.contains(&c.id)).for_each(|c| c.trans = None);
        self.morph_these(&jumps);
        if let [one] = jumps[..] {
            self.sel = [one].into();
            show_details(self);
            self.show_turn(one);
        }
    }
}

#[test]
fn another_shot_of_the_same_file_keeps_its_cut() {
    use crate::export::tests::put;
    use crate::media::tests::{clear, dir, make};
    use crate::render::{Gpu, Renderer};
    use std::time::{Duration, Instant};
    let d = dir("jumps");
    let f = d.join("shots.mp4");
    // one that comes closer slowly, and from second 4 on something else
    let scenes = "mandelbrot=s=320x180:r=30:start_scale=1:end_scale=0.7[a];testsrc2=s=320x180:r=30:d=7,format=yuv420p[b];\
        [a][b]overlay=enable='gte(t,4)':shortest=1,format=yuv420p";
    make(&["-filter_complex", scenes, "-pix_fmt", "yuv420p"], &f);
    let mut p = Project { w: 320, h: 180, magnetic: false, fps: Fps { num: 30, den: 1 }, ..Default::default() };
    put(&mut p, 0, &f, 0, 30, 0);
    let [same, other] = [(30, 50), (60, 150)].map(|(at, from)| put(&mut p, 0, &f, at, 30, from));
    p.tracks[0].clips.iter_mut().for_each(|c| c.seam = Seam::Torn);
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    ed.replace_project(p, None);
    ed.hide_word_jumps(true);
    ed.settle();
    let morphs = |ed: &Editor| [same, other].map(|id| ed.p.clip(id).unwrap().trans.is_some());
    assert_eq!(morphs(&ed), [true; 2], "at once, and looked at later");
    let begin = Instant::now();
    while ed.jumps.looking || ed.jumps.known.len() < 2 {
        assert!(begin.elapsed() < Duration::from_secs(200));
        ed.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(morphs(&ed), [true, false]);
    assert_eq!((ed.pictures_fit(same), ed.steps().1), (Some(true), 1), "and that is no step of its own");
    ed.undo();
    assert_eq!(morphs(&ed), [false; 2]);
    ed.redo();
    assert_eq!(morphs(&ed), [true, false], "it does not come back");
    clear(&d);
}
