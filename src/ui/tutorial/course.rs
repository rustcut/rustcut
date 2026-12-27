//! A course is plain data: parts, their steps, and in each step the lines to say one after the other. This file knows what the words in
//! there mean, `first.rs` has the first course. A new one needs no code as long as these words are enough for it.
use super::{At, COUNT, GREY, LONG, NEAR, Say, Step, Tour, act, find};
use crate::model::*;
use crate::ui::workspace::Panel;
use crate::ui::{Action, Editor, inspector, inspector_animation, keys, library};
use eframe::egui::Rect;
use std::collections::BTreeSet;
use std::sync::Arc;

pub struct Part {
    pub name: &'static str,
    pub steps: &'static [Told],
}

/// One step. `gives` is done for everybody who comes here, `skip` is what the lines ask for, for those who do not do it themselves.
pub struct Told {
    pub key: &'static str,
    pub gives: &'static [Make],
    pub view: &'static [View],
    pub needs: &'static [Is],
    pub lines: &'static [Line],
    pub skip: &'static [Make],
}

/// Said as long as `until` is not true. The step is done when none is left.
pub struct Line {
    pub text: &'static str,
    /// said instead when this is so, and what is pointed at then
    pub or: Option<(Is, &'static str, Spot)>,
    pub at: Spot,
    pub to: To,
    /// cards of the library to choose from, they come first there
    pub lit: &'static [&'static str],
    pub see: &'static [Panel],
    pub until: Is,
}

pub const STEP: Told = Told { key: "", gives: &[], view: &[], needs: &[], lines: &[], skip: &[] };
pub const LINE: Line = Line { text: "", or: None, at: Spot::Named(""), to: To::Nowhere, lit: &[], see: &[], until: Is::Next };

/// What is on the timeline. The pieces of the film are found by what they show, whoever has cut them.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Thing {
    Film,
    Day,
    Snail,
    Night,
    Balloon,
    Title,
    Heart,
    Tune,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Moment {
    Start,
    /// nearly where the grey part begins
    Rough,
    Cut1,
    Cut2,
    /// where day turns into night
    Joint,
    FilmEnd,
    /// where the music begins in the tune
    CountEnd,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What {
    Place,
    Size,
    Words,
    Look,
    Colour,
    Letters,
    Turn,
    LongerTurn,
    Effects,
    In,
    Loop,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Is {
    /// there is only something to read
    Next,
    /// the window shows it by itself
    Watched,
    Played,
    Has(Thing),
    Gone(Thing),
    Selected(Thing),
    First(Thing),
    Last(Thing),
    Starts(Thing, Moment),
    Ends(Thing, Moment),
    /// not as it was when the step began
    Changed(Thing, What),
    Cut(Moment),
    HeadAt(Moment),
    Shown(Moment),
    AllShown,
    /// so many frames or fewer are in sight
    Zoomed(i64),
    Tab(&'static str),
    /// a part of a tab, by the name of the row and its number there
    Within(&'static str, &'static str, usize),
    Details(&'static str),
    Animating(When),
    Resized,
    /// there is no room for this on the timeline
    Hidden(&'static str),
    NoKey(Action),
    Any(&'static [Is]),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Spot {
    Named(&'static str),
    Button(Action),
    Tab(&'static str),
    Part(&'static str),
    Details(&'static str),
    File(Thing),
    Clip(Thing),
    Left(Thing),
    Right(Thing),
    Turn(Thing),
    Seen(Thing),
    Head(Moment),
}

/// where it has to be dragged
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum To {
    Nowhere,
    Time(Moment),
    Clip(Thing),
}

/// something done to the project
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Make {
    Put(Thing),
    Cut(Moment),
    Remove(Thing),
    First(Thing),
    Last(Thing),
    Begin(Thing, Moment),
    End(Thing, Moment),
    Move(Thing, Moment),
    Place(Thing, f32, f32, f32),
    Turn(Thing, &'static str, i64),
    Effect(Thing, &'static str),
    Animate(Thing, When, MotionKind),
}

/// something done to the window
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    /// the playhead, so many frames after a moment
    Seek(Moment, i64),
    Fit,
    /// so many frames from the start
    From(i64),
    /// a part of the project, whichever is seen now
    NotAll,
    /// so many frames around a moment
    Around(Moment, i64),
    /// a moment and the playhead, without a change of the scale when both fit
    Reach(Moment),
    Tab(&'static str),
    Pick(Thing),
    Details(&'static str),
    Animating(When),
}

/// All steps of a course, each with the part it is in and its number there.
pub fn steps(parts: &'static [Part]) -> impl Iterator<Item = (&'static Part, usize, &'static Told)> {
    parts.iter().flat_map(|p| p.steps.iter().enumerate().map(move |(i, s)| (p, i, s)))
}

fn main(p: &Project) -> &[Clip] {
    p.of_kind(TrackKind::Video).first().map_or(&[], |t| &p.tracks[*t].clips)
}

fn in_sight(ed: &Editor) -> (f64, f64) {
    let wide = find(&ed.ctx, "ruler").map_or(1000.0, |r| r.width());
    (ed.scroll, ed.scroll + (wide / ed.scale) as f64)
}

/// Scrolls so that both can be seen, and shows everything when there is no room for that.
pub(super) fn reach(ed: &mut Editor, a: i64, b: i64) {
    let (from, to) = in_sight(ed);
    if (a - b).abs() as f64 > (to - from) * 0.8 {
        return ed.zoom_fit = true;
    }
    ed.scroll = ((a + b) as f64 / 2.0 - (to - from) / 2.0).max(0.0);
}

impl Tour {
    pub(super) fn thing(&self, p: &Project, sel: &BTreeSet<Id>, t: Thing) -> Option<Id> {
        let sign = |c: &Clip| matches!(&c.kind, Kind::Text(s) if s.font == EMOJI).then(|| c.words().unwrap_or("").to_string());
        let clips = || p.tracks.iter().flat_map(|t| &t.clips);
        // of several the one that is worked on, or the last one
        let one = |fits: &dyn Fn(&Clip) -> bool| clips().filter(|c| fits(c)).map(|c| (sel.contains(&c.id), c.id)).max().map(|c| c.1);
        match t {
            Thing::Film | Thing::Day => self.piece(p, GREY.0 / 2),
            Thing::Snail => self.piece(p, (GREY.0 + GREY.1) / 2),
            Thing::Night => self.piece(p, (GREY.1 + LONG) / 2),
            Thing::Tune => one(&|c| c.media() == Some(self.tune)),
            Thing::Title => one(&|c| matches!(c.kind, Kind::Text(_)) && sign(c).is_none()),
            Thing::Balloon => one(&|c| sign(c).is_some_and(|s| s == BALLOON)),
            Thing::Heart => one(&|c| sign(c).is_some_and(|s| s != BALLOON)),
        }
    }

    pub(super) fn moment(&self, p: &Project, m: Moment) -> Option<i64> {
        let none = BTreeSet::new();
        let clip = |t| self.thing(p, &none, t).and_then(|id| p.clip(id));
        match m {
            Moment::Start => Some(0),
            Moment::Rough => self.cut(p, GREY.0).map(|c| c.0 + 24),
            Moment::Cut1 => self.cut(p, GREY.0).map(|c| c.0),
            Moment::Cut2 => self.cut(p, GREY.1).map(|c| c.0),
            Moment::Joint => clip(Thing::Night).map(|c| c.start),
            Moment::FilmEnd => main(p).last().map(|c| c.end()),
            Moment::CountEnd => clip(Thing::Tune).map(|c| c.start + ((COUNT - c.src_in) * p.fps.f64()).round() as i64),
        }
    }

    fn changed(&self, c: &Clip, what: What) -> bool {
        let found = self.found[self.step].clip(c.id);
        let was = found.unwrap_or(c);
        let far = |a: Param, by: f32| (c.get(a, 0.0) - was.get(a, 0.0)).abs() > by;
        let text = |c: &Clip| if let Kind::Text(s) = &c.kind { s.clone() } else { Default::default() };
        let (now, before) = (text(c), text(was));
        let turn = |c: &Clip| c.trans.as_ref().map_or(0, |t| t.len);
        match what {
            What::Place => far(Param::X, 0.03) || far(Param::Y, 0.03),
            What::Size => c.get(Param::Scale, 0.0) > was.get(Param::Scale, 0.0) * 1.15,
            What::Words => now.text != before.text && !now.text.trim().is_empty(),
            What::Look => now != TextStyle { text: now.text.clone(), ..before } || c.space != was.space || c.body != was.body,
            What::Colour => now.color != before.color || [Param::TextR, Param::TextG, Param::TextB].iter().any(|a| far(*a, 0.0)),
            What::Letters => now.size != before.size || far(Param::TextSize, 0.0) || far(Param::Scale, 0.0),
            What::Turn => turn(c) > 0,
            What::LongerTurn => turn(c) > turn(was) + 6,
            What::Effects => c.effects.len() > found.map_or(0, |c| c.effects.len()),
            What::In => !c.anim_in.is_empty(),
            What::Loop => !c.anim_loop.is_empty(),
        }
    }

    pub(super) fn is(&self, ed: &Editor, what: Is) -> bool {
        let p = &*ed.p;
        let thing = |t| self.thing(p, &ed.sel, t);
        let clip = |t| thing(t).and_then(|id| p.clip(id));
        let near = |a: Option<i64>, b: Option<i64>, by: i64| a.zip(b).is_some_and(|(a, b)| (a - b).abs() <= by);
        match what {
            Is::Next | Is::Watched => false,
            Is::Played => self.seen && ed.rate == 0.0,
            Is::Has(t) => thing(t).is_some(),
            Is::Gone(t) => thing(t).is_none(),
            Is::Selected(t) => ed.sel.len() == 1 && thing(t).is_some_and(|id| ed.sel.contains(&id)),
            Is::First(t) => thing(t).is_some_and(|id| main(p).first().is_some_and(|c| c.id == id)),
            Is::Last(t) => thing(t).is_some_and(|id| main(p).last().is_some_and(|c| c.id == id)),
            Is::Starts(t, m) => near(clip(t).map(|c| c.start), self.moment(p, m), if m == Moment::Start { 3 } else { NEAR }),
            Is::Ends(t, m) => near(clip(t).map(|c| c.end()), self.moment(p, m), NEAR),
            Is::Changed(t, what) => clip(t).is_some_and(|c| self.changed(c, what)),
            Is::Cut(m) => self.cut(p, if m == Moment::Cut1 { GREY.0 } else { GREY.1 }).is_none_or(|c| c.1),
            Is::HeadAt(m) => near(Some(ed.head()), self.moment(p, m), ((8.0 / ed.scale) as i64).clamp(3, NEAR)),
            Is::Shown(m) => {
                let (from, to) = in_sight(ed);
                self.moment(p, m).is_some_and(|m| from <= m as f64 && m as f64 + (to - from) * 0.08 <= to)
            }
            Is::AllShown => ed.scroll < 1.0 && p.end() as f64 <= in_sight(ed).1,
            Is::Zoomed(n) => in_sight(ed).1 - in_sight(ed).0 <= n as f64,
            Is::Tab(name) => library::at(&ed.ctx) == name,
            Is::Within(name, parts, n) => library::at(&ed.ctx) == name && library::part(&ed.ctx, parts) == n,
            Is::Details(name) => inspector::at(&ed.ctx) == name,
            Is::Animating(when) => inspector_animation::at(&ed.ctx) == when,
            Is::Resized => find(&ed.ctx, Panel::Player.name()).zip(self.player).is_some_and(|(a, b): (Rect, Rect)| {
                let by = (a.size() - b.size()).abs();
                by.x.max(by.y) > 20.0
            }),
            Is::Hidden(name) => find(&ed.ctx, name).is_none() && find(&ed.ctx, Panel::Timeline.name()).is_some(),
            Is::NoKey(a) => keys::bound(&ed.settings.keys, a).is_empty(),
            Is::Any(all) => all.iter().any(|w| self.is(ed, *w)),
        }
    }

    fn at(&self, ed: &Editor, spot: Spot) -> Option<At> {
        let thing = |t| self.thing(&ed.p, &ed.sel, t);
        Some(match spot {
            Spot::Named(name) => At::Named(name),
            Spot::Button(a) => At::Named(a.info().0),
            Spot::Tab(name) => At::Tab(name),
            Spot::Part(name) => At::Part(name),
            Spot::Details(name) => At::Details(name),
            Spot::File(t) => At::File(if t == Thing::Tune { self.tune } else { self.film }),
            Spot::Clip(t) => At::Clip(thing(t)?),
            Spot::Left(t) => At::Left(thing(t)?),
            Spot::Right(t) => At::Right(thing(t)?),
            Spot::Turn(t) => At::Turn(thing(t)?),
            Spot::Seen(t) => At::Seen(thing(t)?),
            Spot::Head(m) => At::Frame(self.moment(&ed.p, m)?),
        })
    }

    /// What is left to do in a step of a course. None: it is done.
    pub(super) fn told(&mut self, step: &'static Told, ed: &Editor) -> Option<Say> {
        self.seen |= ed.rate != 0.0;
        self.player = self.player.or(find(&ed.ctx, Panel::Player.name()));
        if !step.needs.iter().all(|n| self.is(ed, *n)) {
            return bring_back(ed);
        }
        let line = step.lines.iter().find(|l| !self.is(ed, l.until))?;
        let (text, spot) = line.or.filter(|or| self.is(ed, or.0)).map_or((line.text, line.at), |or| (or.1, or.2));
        let Some(at) = self.at(ed, spot) else { return bring_back(ed) };
        let undo = keys::pretty(keys::bound(&ed.settings.keys, Action::Undo));
        let to = match line.to {
            To::Nowhere => None,
            To::Time(m) => self.moment(&ed.p, m).map(At::Frame),
            To::Clip(t) => self.thing(&ed.p, &ed.sel, t).map(At::Clip),
        };
        Some(Say {
            text: t!(text).replace("[undo]", &undo).replace("[ctrl]", keys::CTRL),
            at,
            panels: line.see,
            does: if let Spot::Button(a) = spot { Some(a).filter(|_| !text.contains("[undo]")) } else { None },
            enough: matches!(line.until, Is::Next | Is::Watched),
            shows: line.until == Is::Watched,
            to,
            lit: line.lit,
        })
    }

    /// The example as it is for somebody who comes to this step of the course: all that the steps before it asked for is done.
    pub(super) fn built(&self, parts: &'static [Part], step: usize) -> Arc<Project> {
        let mut p = (*self.start).clone();
        steps(parts).take(step).flat_map(|s| s.2.gives.iter().chain(s.2.skip)).for_each(|m| self.make(&mut p, *m));
        Arc::new(p)
    }

    pub(super) fn make(&self, p: &mut Project, what: Make) {
        let none = BTreeSet::new();
        let id = |p: &Project, t| self.thing(p, &none, t);
        let edit = |p: &mut Project, t, f: &dyn Fn(&mut Clip)| {
            if let Some(c) = id(p, t).and_then(|id| p.clip_mut(id)) {
                f(c)
            }
        };
        let far = p.end() + LONG;
        match what {
            Make::Put(t) if id(p, t).is_none() => self.put(p, t),
            Make::Put(_) => {}
            Make::Cut(m) => {
                let n = if m == Moment::Cut1 { GREY.0 } else { GREY.1 };
                if let Some(((at, false), id)) = self.cut(p, n).zip(self.piece(p, n)) {
                    p.split(id, at);
                }
            }
            Make::Remove(t) => p.delete(&id(p, t).into_iter().collect(), true),
            Make::First(t) => p.move_clips(&id(p, t).into_iter().collect(), -far, TrackKind::Video, 0),
            Make::Last(t) => p.move_clips(&id(p, t).into_iter().collect(), far, TrackKind::Video, 0),
            Make::Begin(t, m) => _ = id(p, t).zip(self.moment(p, m)).map(|(id, to)| p.trim_start(id, to, false)),
            Make::End(t, m) => _ = id(p, t).zip(self.moment(p, m)).map(|(id, to)| p.trim_end(id, to, false)),
            Make::Move(t, m) => {
                let to = self.moment(p, m);
                edit(p, t, &|c| c.start = to.unwrap_or(c.start))
            }
            Make::Place(t, x, y, size) => edit(p, t, &|c| {
                for (a, v) in [(Param::X, x), (Param::Y, y), (Param::Scale, size)] {
                    c.anim(a).v = v;
                }
            }),
            Make::Turn(t, key, len) => edit(p, t, &|c| c.trans = Some(Trans::new(key, len))),
            Make::Effect(t, name) => edit(p, t, &|c| {
                if c.effects.is_empty() {
                    EffectKind::all().find(|k| k.name == name).into_iter().for_each(|k| _ = c.add_effect(k));
                }
            }),
            Make::Animate(t, when, kind) => edit(p, t, &|c| {
                if c.moves(when).is_empty() {
                    c.add_motion(when, Motion::new(kind, FPS));
                }
            }),
        }
    }

    fn put(&self, p: &mut Project, t: Thing) {
        let clip = |p: &mut Project, look: TextStyle, start: i64, len: i64| Clip::new(p.id(), Kind::Text(look), start, len);
        match t {
            Thing::Balloon => {
                let mut c = clip(p, Emoji::style(BALLOON), 100, 150);
                for (what, v) in [(Param::X, 0.17), (Param::Y, 0.12), (Param::Scale, 0.45)] {
                    c.anim(what).v = v;
                }
                p.place_above(c);
            }
            Thing::Title => {
                let c =
                    clip(p, TextStyle { text: t!("My film").into(), size: 190.0, bold: true, shadow: 8.0, ..Default::default() }, 0, 90);
                p.place_above(c);
            }
            Thing::Heart => {
                let start = self.moment(p, Moment::Joint).unwrap_or(0) + 120;
                let c = clip(p, Emoji::style(HEART), start, 90);
                p.place_above(c);
            }
            Thing::Tune | Thing::Film | Thing::Day | Thing::Snail | Thing::Night => {
                let media = if t == Thing::Tune { self.tune } else { self.film };
                if let Some((kind, c)) = p.clip_from(media, 0) {
                    p.place(kind, c);
                }
            }
        }
    }
}

const BALLOON: &str = "🎈";
pub const HEART: &str = "❤️";
const FPS: Fps = Fps { num: 30, den: 1 };

/// Too much was undone, or something was deleted.
fn bring_back(ed: &Editor) -> Option<Say> {
    if !ed.can_redo() {
        return super::undo(super::CUTTING);
    }
    let text = t!("That was one step too far. This arrow brings it back.");
    act(text, At::Named(Action::Redo.info().0), super::CUTTING, Action::Redo)
}

impl Editor {
    pub(super) fn show_step(&mut self, view: View) {
        let Some(tour) = self.tutorial.tour.take() else { return };
        let when = |m| tour.moment(&self.p, m).unwrap_or(0);
        let wide = in_sight(self);
        let wide = (wide.1 - wide.0) as f32 * self.scale;
        match view {
            View::Seek(m, by) => self.seek(when(m) + by),
            View::Fit => self.zoom_fit = true,
            View::From(n) => (self.scale, self.scroll, self.zoom_fit) = (wide / n as f32, 0.0, false),
            View::NotAll if self.scroll > 0.0 && !self.zoom_fit => {}
            View::NotAll => (self.scale, self.zoom_fit) = (wide / (self.p.end() as f32 * 0.6).max(1.0), false),
            View::Around(m, n) => {
                let from = (when(m) - n / 2).max(0) as f64;
                (self.scale, self.scroll, self.zoom_fit) = (wide / n as f32, from, false);
            }
            View::Reach(m) => reach(self, self.head(), when(m)),
            View::Tab(name) => library::open_first(&self.ctx, name),
            View::Pick(t) => {
                self.sel = tour.thing(&self.p, &BTreeSet::new(), t).into_iter().collect();
                self.go_see(&self.sel.clone());
            }
            View::Details(name) => self.open_tab = Some(name),
            View::Animating(when) => inspector_animation::open(&self.ctx, when),
        }
        self.tutorial.tour = Some(tour);
    }

    pub(super) fn is_usual(&self) -> bool {
        self.p.magnetic && self.p.linked && self.snap && !self.ripple
    }
    /// The switches of the timeline as a course relies on them.
    pub(super) fn usual(&mut self) {
        if !(self.p.magnetic && self.p.linked) {
            self.quietly(|p| (p.magnetic, p.linked) = (true, true));
        }
        (self.snap, self.ripple) = (true, false);
    }

    /// Puts everything where the step begins.
    pub(super) fn enter_told(&mut self, step: &'static Told) {
        self.usual();
        let Some(tour) = &self.tutorial.tour else { return };
        let mut p = (*self.p).clone();
        step.gives.iter().for_each(|m| tour.make(&mut p, *m));
        if p != *self.p {
            *self.edit() = p;
            self.commit();
        }
        let all = |ed: &Editor| ed.tutorial.tour.as_ref().is_some_and(|t| step.needs.iter().all(|n| t.is(ed, *n)));
        if !all(self)
            && let Some(tour) = &self.tutorial.tour
        {
            let next_id = self.p.next_id;
            let mut p = (*tour.built(super::LESSONS[tour.lesson].parts, tour.step)).clone();
            step.gives.iter().for_each(|m| tour.make(&mut p, *m));
            *self.edit() = Project { next_id: p.next_id.max(next_id), ..p };
            self.commit();
        }
        step.view.iter().for_each(|v| self.show_step(*v));
    }
}

impl PartialEq for Told {
    fn eq(&self, other: &Told) -> bool {
        self.key == other.key
    }
}
impl std::fmt::Debug for Told {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.key)
    }
}
impl Step {
    pub fn told(self) -> Option<&'static Told> {
        if let Step::Told(t) = self { Some(t) } else { None }
    }
}
