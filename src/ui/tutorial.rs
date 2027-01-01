//! The tutorial: a new person cuts an example on the real buttons. A step looks at the project to know what is left to do,
//! and the bubble goes where the thing said it is with `spot`. The first course is data, see `course.rs`, the short lessons are in `lessons.rs`.
use crate::lock::Mutex;
use crate::model::*;
use crate::ui::files::Then;
use crate::ui::settings::config_dir;
use crate::ui::widgets::{self, icon_button, icons, main};
use crate::ui::workspace::Panel;
use crate::ui::{Action, Editor, library, theme, timeline};
use eframe::egui::{self, Align, Context, Id as Name, Key, Layout, Mesh, Modifiers, Pos2, Rect, RichText, Shape, Ui, Vec2, pos2, vec2};
use std::fmt::Debug;
use std::hash::Hash;
use std::path::PathBuf;
use std::sync::Arc;

mod cards;
pub mod course;
#[cfg(test)]
mod film_tests;
mod first;
mod lessons;

use cards::{leave, list, the_end, welcome};
pub use lessons::LESSONS;

const FILM: &[u8] = include_bytes!("../../assets/example/film.mp4");
const TUNE: &[u8] = include_bytes!("../../assets/example/tune.ogg");
const GREY: (i64, i64) = (270, 450);
const LONG: i64 = 720;
/// seconds of the tune before the music begins, and all of it
const COUNT: f64 = 2.0;
const TUNE_LONG: f64 = 26.0;
const NEAR: i64 = 10;
pub const DISCORD: &str = "https://discord.gg/5M2BxscqTw";
/// the channel for what people think of the courses
const ABOUT_COURSES: &str = "https://discord.gg/jVABQey64n";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Told(&'static course::Told),
    Rewrite,
    Restyle,
    Appear,
    Above,
    Shrink,
    Corner,
    Turn,
    Effect,
    Faster,
    Still,
    Captions,
    Listen,
    FindBeat,
    CutBeat,
    Person,
    Recorder,
    Sources,
    KeyOn,
    KeyTime,
    KeyMove,
    KeyPlay,
}

#[derive(Default)]
pub struct State {
    pub welcome: bool,
    /// the list of lessons is open
    pub list: bool,
    lesson: usize,
    pub tour: Option<Tour>,
    /// how far the edge between two panels is pulled to show that it moves
    pub pull: f32,
    own: Option<(bool, bool)>,
}

impl State {
    /// Does it point at this right now?
    pub fn asks(&self, name: &str) -> bool {
        self.tour.as_ref().and_then(|t| t.say.as_ref()).is_some_and(|s| matches!(s.at, At::Named(n) if n == name))
    }
    /// Start and length of the scenes in a clip of the film. A row of pictures shows a change up to one picture too late, and here
    /// somebody has to find it, so each scene gets a row of its own.
    pub fn scenes(&self, c: &crate::model::Clip, fps: Fps) -> Vec<(i64, i64)> {
        let film = self.tour.as_ref().is_some_and(|t| c.media() == Some(t.film));
        if !film || c.speed != 1.0 || c.bent() || c.reverse || c.freeze {
            return vec![(0, c.len)];
        }
        let first = (c.src_in * fps.f64()).round() as i64;
        let cuts = [GREY.0 - first, GREY.1 - first].into_iter().filter(|at| (1..c.len).contains(at));
        let all: Vec<i64> = [0].into_iter().chain(cuts).chain([c.len]).collect();
        all.windows(2).map(|w| (w[0], w[1] - w[0])).collect()
    }
    /// Where a card of this name comes in the library: those to choose from first, the others as they are.
    pub fn order(&self, name: &str) -> usize {
        let lit = self.tour.as_ref().and_then(|t| t.say.as_ref()).map_or(&[][..], |s| s.lit);
        lit.iter().position(|l| *l == name).unwrap_or(lit.len())
    }
}

pub struct Tour {
    pub lesson: usize,
    step: usize,
    start: Arc<Project>,
    player: Option<Rect>,
    /// the example was built again, whoever goes on has made another one
    resumed: bool,
    since: f64,
    did_something: bool,
    found: Vec<Arc<Project>>,
    seen: bool,
    pub say: Option<Say>,
    wanted: Vec<Panel>,
    looked: f64,
    helped: bool,
    leaving: bool,
    film: Id,
    tune: Id,
    balloon: Id,
    title_clip: Id,
    back: Option<PathBuf>,
    opened: usize,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Say {
    pub text: String,
    pub at: At,
    panels: &'static [Panel],
    does: Option<Action>,
    /// nothing has to be done, or enough was
    pub enough: bool,
    /// a drawn mouse shows it
    shows: bool,
    pub to: Option<At>,
    lit: &'static [&'static str],
}

impl Say {
    /// A clip on the track that has to be in sight.
    fn track(&self, p: &Project) -> Option<Id> {
        match (self.at, self.to) {
            (At::Clip(id) | At::Left(id) | At::Right(id) | At::Turn(id), _) | (_, Some(At::Clip(id))) => Some(id),
            _ if self.panels.contains(&Panel::Timeline) => {
                p.of_kind(TrackKind::Video).first().and_then(|t| p.tracks[*t].clips.first()).map(|c| c.id)
            }
            _ => None,
        }
    }
    /// Is there a place it has to be dragged to, and where is that?
    pub fn aims_at(&self, ed: &Editor) -> Option<Option<Rect>> {
        self.to.map(|at| place(ed, &Say { at, ..self.clone() }))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum At {
    Named(&'static str),
    Tab(&'static str),
    /// a part of a tab, or of the animations
    Part(&'static str),
    /// a tab of Details
    Details(&'static str),
    /// a line of the library that does something
    Job(&'static str),
    Frame(i64),
    Clip(Id),
    Seen(Id),
    File(Id),
    /// the edges of a clip, and the end of the transition into it
    Left(Id),
    Right(Id),
    Turn(Id),
}

impl At {
    /// Its list or panel scrolls there.
    fn want(self, ctx: &Context) {
        let id = match self {
            At::Named(name) => Name::unique(("spot", name)),
            At::Job(sign) => Name::unique(("spot", ("job", sign))),
            _ => return,
        };
        ctx.data_mut(|d| d.insert_temp(wanted(), id));
    }
}

/// Whatever the tutorial points at says here where it is, each time it is drawn.
pub fn spot(ui: &Ui, name: impl Hash + Debug, rect: Rect) {
    let (now, id) = (ui.ctx().cumulative_pass_nr(), Name::unique(("spot", name)));
    // the bar of a list lies over its right edge
    let clip = ui.clip_rect().with_max_x(ui.clip_rect().right() - 12.0);
    let asked = ui.data(|d| d.get_temp(wanted())) == Some(id);
    if asked && (clip.contains_rect(rect) || rect.height() > clip.height()) {
        // from here on whoever sits there scrolls
        ui.data_mut(|d| d.remove::<Name>(wanted()));
    }
    if asked && !clip.contains_rect(rect) {
        ui.scroll_to_rect(rect, Some(Align::Center));
        // a list inside of a panel that is too narrow keeps the way to the side for itself, only this gets through to the panel
        let aside = (clip.right() - rect.right()).min(0.0) + (clip.left() - rect.left()).max(0.0);
        if aside != 0.0 && rect.width() <= clip.width() {
            ui.scroll_with_delta_animation(vec2(aside, 0.0), egui::style::ScrollAnimation::none());
        }
    }
    // of something small nearly all has to be there, or nobody can press it
    let (all, rect) = (rect.size(), rect.intersect(ui.clip_rect()));
    let enough = |seen: f32, all: f32| seen > (all * 0.8).min(40.0);
    if rect.is_positive() && enough(rect.width(), all.x) && enough(rect.height(), all.y) {
        ui.data_mut(|d| d.insert_temp(id, (now, rect)));
    }
}
/// What has to be scrolled to, by its name in `spot`.
fn wanted() -> Name {
    Name::unique("spot that is wanted")
}

pub fn find(ctx: &Context, name: impl Hash + Debug) -> Option<Rect> {
    let at: Option<(u64, Rect)> = ctx.data(|d| d.get_temp(Name::unique(("spot", name))));
    at.filter(|a| a.0 + 1 >= ctx.cumulative_pass_nr()).map(|a| a.1)
}

const CUTTING: &[Panel] = &[Panel::Timeline, Panel::Player];

fn say(text: impl Into<String>, at: At, panels: &'static [Panel]) -> Option<Say> {
    Some(Say { text: text.into(), at, panels, does: None, enough: false, shows: false, to: None, lit: &[] })
}
fn act(text: impl Into<String>, at: At, panels: &'static [Panel], does: Action) -> Option<Say> {
    say(text, at, panels).map(|s| Say { does: Some(does), ..s })
}

fn undo(panels: &'static [Panel]) -> Option<Say> {
    let text = t!("Something's gone that we still need. Undo brings it back, like anything else you change.");
    act(text, At::Named(Action::Undo.info().0), panels, Action::Undo)
}

impl Tour {
    pub fn now_step(&self) -> Option<Step> {
        let l = &LESSONS[self.lesson];
        course::steps(l.parts).nth(self.step).map(|s| Step::Told(s.2)).or(l.steps.get(self.step).copied())
    }
    /// the name of its part, its number in there and how many there are
    fn place_of(&self, step: usize) -> (&'static str, usize, usize) {
        let l = &LESSONS[self.lesson];
        course::steps(l.parts).nth(step).map_or(("", step + 1, l.steps.len()), |(p, i, _)| (p.name, i + 1, p.steps.len()))
    }

    /// where picture `n` of the film is on the timeline, and whether somebody has cut there
    fn cut(&self, p: &Project, n: i64) -> Option<(i64, bool)> {
        let (at, id) = p.uses_of(self.film, n).first().copied()?;
        let c = p.clip(id)?;
        Some((at, (at - c.start).min(c.end() - at) <= NEAR))
    }
    fn piece(&self, p: &Project, n: i64) -> Option<Id> {
        p.uses_of(self.film, n).first().map(|u| u.1)
    }

    /// What is left to do in this step. None: it is done.
    fn now(&mut self, ed: &Editor) -> Option<Say> {
        match self.now_step()? {
            Step::Told(step) => self.told(step, ed),
            step => self.lesson_now(step, ed),
        }
    }

    pub fn back(&self) -> Option<PathBuf> {
        self.back.clone()
    }

    /// is there nothing in it but the example?
    fn only_example(&self, p: &Project) -> bool {
        p.media.iter().all(|m| m.is_line() || m.id == self.film || m.id == self.tune)
    }
}

/// The example is written once and stays, a few hundred kB: somebody may keep the project that uses it.
fn file(name: &str, ending: &str, bytes: &[u8]) -> Result<Media, String> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _lock = ONE_AT_A_TIME.lock().unwrap();
    let folder = config_dir().join("example");
    let path = folder.join(format!("{name}.{ending}"));
    if std::fs::metadata(&path).map_or(0, |m| m.len()) != bytes.len() as u64 {
        std::fs::create_dir_all(&folder)
            .and_then(|_| replace_file(&path, bytes))
            .map_err(|e| tf!("could not write {}: {e}", path.display()))?;
    }
    Ok(Media { name: format!("{name}.{ending}"), path, ..Default::default() })
}

/// the film and a tune in the library, and an empty timeline
fn example() -> Result<(Project, [Id; 2]), String> {
    let mut p = Project { w: 1280, h: 720, fps: Fps { num: 30, den: 1 }, ..Default::default() };
    let [film, tune] = [(); 2].map(|_| p.id());
    // as `probe` finds them, a test compares it. Asking ffprobe would stop the window for a moment
    p.media = vec![
        Media {
            id: film,
            dur: 24.0,
            w: 1280,
            h: 720,
            fps: 30.0,
            video: true,
            matrix: "bt709".into(),
            vcodec: "h264".into(),
            ..file(t!("Example"), "mp4", FILM)?
        },
        Media {
            id: tune,
            dur: TUNE_LONG,
            audio: true,
            sounds: vec![Sound { name: format!("Track {}", 1), channels: 2 }],
            ..file(t!("Music"), "ogg", TUNE)?
        },
    ];
    Ok((p, [film, tune]))
}

impl Editor {
    /// Puts the example into the place of the project, which was saved or empty. `back`: that one is opened again afterwards.
    pub(super) fn begin_tutorial(&mut self, back: Option<PathBuf>) {
        self.tutorial.welcome = false;
        self.tutorial.list = false;
        let lesson = self.tutorial.lesson;
        let (p, [film, tune]) = match example() {
            Ok(e) => e,
            Err(e) => return self.complain(e),
        };
        let mut tour = Tour {
            lesson,
            step: 0,
            start: Arc::new(p),
            player: None,
            resumed: false,
            since: 0.0,
            did_something: false,
            found: vec![],
            seen: false,
            say: None,
            wanted: vec![],
            looked: 0.0,
            helped: false,
            leaving: false,
            film,
            tune,
            balloon: 0,
            title_clip: 0,
            back,
            opened: 0,
        };
        let parts = LESSONS[lesson].parts;
        let step = course::steps(parts).position(|s| s.2.key == self.settings.reached).unwrap_or(0);
        let all: Vec<_> = (0..=step).map(|s| tour.built(parts, s)).collect();
        let first = if parts.is_empty() { tour.prepare(&LESSONS[lesson]) } else { (*all[0]).clone() };
        self.replace_project(first, None);
        // one after the other, so that what was done before can be undone as if they had done it themselves
        for p in all.iter().skip(1).filter(|_| !parts.is_empty()) {
            if **p != *self.p {
                *self.edit() = (**p).clone();
                self.commit();
            }
        }
        tour.found = all[..step].to_vec();
        (tour.step, tour.resumed) = (step, step > 0);
        (self.fullscreen, self.show_export, self.show_settings) = (false, false, false);
        library::open_first(&self.ctx, "Media");
        tour.opened = self.opened();
        self.tutorial.tour = Some(tour);
        self.lend();
        self.go_to_part(step);
    }

    /// What the steps rely on and somebody may have set to something else is lent to them, and put back when the tutorial is over.
    /// Nothing of that is written to disk, see `Settings::save` and `Workspace::save`, so not even a crash leaves it behind.
    fn lend(&mut self) {
        match (self.tutorial.tour.is_some(), self.tutorial.own) {
            (true, None) => {
                self.tutorial.own = Some((self.snap, self.ripple));
                (self.snap, self.ripple) = (true, false);
                self.settings.lend();
            }
            (false, Some(own)) => {
                (self.snap, self.ripple) = own;
                self.tutorial.own = None;
                self.settings.take_back();
            }
            _ => {}
        }
    }

    /// What is open is the example and nothing of anybody: it may go without a question, and is no draft to be offered again.
    pub fn only_example(&self) -> bool {
        self.path.is_none() && self.tutorial.tour.as_ref().is_some_and(|t| t.opened == self.opened() && t.only_example(&self.p))
    }

    fn go_to_part(&mut self, step: usize) {
        self.play(0.0);
        self.commit();
        let Some(tour) = &mut self.tutorial.tour else { return };
        if step < tour.step
            && let Some(p) = tour.found.get(step).cloned()
        {
            // that is a change like any other, so it can be undone too
            let next_id = self.p.next_id;
            *Arc::make_mut(&mut self.p) = Project { next_id, ..(*p).clone() };
        }
        let (balloon, title) = (tour.balloon, tour.title_clip);
        tour.found.truncate(step);
        tour.found.push(self.p.clone());
        tour.resumed &= step == tour.step;
        (tour.step, tour.seen, tour.say, tour.leaving, tour.player) = (step, false, None, false, None);
        tour.since = self.ctx.input(|i| i.time);
        self.commit();
        self.sel.clear();
        self.close_fit();
        (self.blade, self.cropping, self.draw.tool) = (false, false, None);
        match self.tutorial.tour.as_ref().and_then(|t| t.now_step()) {
            Some(Step::Told(step)) => {
                self.enter_told(step);
                self.reached(step.key);
            }
            Some(step) => self.enter_step(step, title, balloon),
            None => {
                library::effects::look_for(&self.ctx, "");
                self.lesson_done();
                self.reached("");
            }
        }
    }

    /// Where the course goes on the next time.
    fn reached(&mut self, key: &str) {
        let course = self.tutorial.tour.as_ref().is_some_and(|t| !LESSONS[t.lesson].parts.is_empty());
        if course && self.settings.reached != key {
            self.settings.reached = key.into();
            if let Err(e) = self.settings.save() {
                self.complain(e);
            }
        }
    }

    /// Remembers that this lesson was done, unless every step was skipped.
    fn lesson_done(&mut self) {
        let Some(tour) = &self.tutorial.tour else { return };
        let key = LESSONS[tour.lesson].key;
        if tour.did_something && !self.settings.learned.iter().any(|l| l == key) {
            self.settings.learned.push(key.into());
            if let Err(e) = self.settings.save() {
                self.complain(e);
            }
        }
    }

    /// Begins a lesson by its place in `LESSONS`, after a question when a project would be lost.
    pub fn learn(&mut self, lesson: usize) {
        self.tutorial.lesson = lesson;
        self.leave_for(Then::Tutorial);
    }

    /// Goes on without it. What the next steps need is done for them.
    fn skip_part(&mut self) {
        let Some(tour) = &self.tutorial.tour else { return };
        let step = tour.step;
        if let Some(told) = tour.now_step().and_then(|s| s.told()) {
            let mut p = (*self.p).clone();
            told.skip.iter().for_each(|m| tour.make(&mut p, *m));
            if p != *self.p {
                *self.edit() = p;
            }
        }
        self.go_to_part(step + 1);
    }

    /// Can what is asked for not be done here and now?
    fn astray(&self, say: &Say) -> bool {
        self.p.open != self.p.main_line()
            || !self.is_usual()
            || say.aims_at(self).is_some_and(|r| r.is_none())
            || match say.at {
                At::Clip(_) | At::Left(_) | At::Right(_) | At::Turn(_) if self.blade => true,
                // nobody can type or pull at a frame meanwhile
                At::Seen(_) if self.rate != 0.0 => true,
                At::Seen(_) | At::Clip(_) | At::Left(_) | At::Right(_) if self.sel.len() > 1 => true,
                // it is open, but not at the part that has it
                At::Tab(name) if library::at(&self.ctx) == name => true,
                _ => place(self, say).is_none(),
            }
    }

    /// Something else was done than asked, and now the thing is not there: this brings it back on screen. Nobody's work is changed.
    fn put_right(&mut self, tour: &mut Tour, say: &Say) {
        let main = self.p.main_line();
        if self.p.open != main {
            return self.open_line(main);
        }
        self.usual();
        // it would cut what has to be clicked
        self.blade = false;
        let missing = say.panels.iter().copied().find(|p| find(&self.ctx, p.name()).is_none());
        // two that share one place would take turns for ever
        self.show_panel = missing.filter(|p| !tour.helped || say.panels.first() == Some(p));
        tour.helped |= self.show_panel.is_some() && self.show_panel != say.panels.first().copied();
        if self.show_panel.is_some() {
            return;
        }
        say.at.want(&self.ctx);
        say.track(&self.p).into_iter().for_each(|id| timeline::bring(&self.ctx, id));
        if say.aims_at(self).is_some_and(|r| r.is_none()) {
            self.zoom_fit = true;
        }
        match say.at {
            At::Frame(f) => course::reach(self, self.head(), f),
            At::Turn(id) => {
                let at = self.p.clip(id).map_or(0, |c| c.start);
                course::reach(self, at, at)
            }
            At::Clip(id) | At::Left(id) | At::Right(id) => {
                self.zoom_fit = true;
                // the others would be dragged along
                self.sel = [id].into();
            }
            At::Named("No background") => library::effects::look_for(&self.ctx, t!("No background")),
            At::Named(_) if !say.lit.is_empty() => library::effects::look_for(&self.ctx, ""),
            At::Named("styles" | "text_colour" | "text_size") => self.open_tab = Some("Text"),
            At::Named("speeds") => self.open_tab = Some("Speed"),
            At::Named("key_place") => self.open_tab = Some("Position"),
            At::Job(_) if library::at(&self.ctx) == "Sound" => library::open_part(&self.ctx, "Sound", "sound", 4),
            At::Tab("Sound") if library::at(&self.ctx) == "Sound" => library::open_first(&self.ctx, "Sound"),
            At::Seen(id) => {
                self.play(0.0);
                self.sel.clear();
                self.go_see(&[id].into())
            }
            _ => {}
        }
    }

    /// away from the example, to the project from before or to an empty one
    fn end_tutorial(&mut self) {
        let back = self.tutorial.tour.as_ref().and_then(|t| t.back.clone());
        self.show_export = false;
        self.leave_for(back.map_or(Then::New, Then::Open));
    }

    /// it is a project like all others from now on
    fn keep_example(&mut self) {
        self.tutorial.tour = None;
        // or it would count as saved as long as nothing in it is changed
        self.saved = Arc::default();
        self.save();
    }

    /// Escape asks whether to leave, unless something else is open that it closes.
    pub fn tutorial_keys(&mut self) {
        let ctx = self.ctx.clone();
        let busy = self.fullscreen
            || self.typing.is_some()
            || self.blade
            || self.cropping
            || egui::Popup::is_any_open(&ctx)
            || ctx.text_edit_focused();
        let Some(t) = &mut self.tutorial.tour else { return };
        if !busy && ctx.memory(|m| m.top_modal_layer().is_none()) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            t.leaving = true;
        }
    }
}

/// Dims what a step is not about. It lies on the panels and below all windows and menus, and stops no click.
pub fn dim(ed: &Editor, ui: &Ui) {
    let Some(say) = ed.tutorial.tour.as_ref().and_then(|t| t.say.as_ref()) else { return };
    let ctx = ui.ctx();
    let mut bright: Vec<Rect> = say.panels.iter().filter_map(|p| find(ctx, p.name())).collect();
    bright.extend(place(ed, say).map(|r| r.expand(4.0)));
    let window = ctx.content_rect();
    let edges = |from: f32, to: f32, all: Vec<f32>| {
        let mut all: Vec<f32> = all.into_iter().filter(|v| (from..to).contains(v)).chain([from, to]).collect();
        all.sort_by(f32::total_cmp);
        all
    };
    let xs = edges(window.left(), window.right(), bright.iter().flat_map(|r| [r.left(), r.right()]).collect());
    let ys = edges(window.top(), window.bottom(), bright.iter().flat_map(|r| [r.top(), r.bottom()]).collect());
    let mut dark = Mesh::default();
    for (x, y) in xs.windows(2).flat_map(|x| ys.windows(2).map(move |y| (x, y))) {
        let part = Rect::from_min_max(pos2(x[0], y[0]), pos2(x[1], y[1]));
        if part.is_positive() && !bright.iter().any(|r| r.contains(part.center())) {
            dark.add_colored_rect(part, theme::SHADE);
        }
    }
    ui.painter().add(Shape::mesh(dark));
}

/// where the thing is that a step is about
pub fn place(ed: &Editor, say: &Say) -> Option<Rect> {
    let ctx = &ed.ctx;
    // a wide one can be half out of sight, then this is not its edge
    let edge = |id, side: f32| {
        let (r, lanes) = (find(ctx, ("clip", id))?, find(ctx, "ruler")?);
        let x = if side < 0.0 { r.left() } else { r.right() };
        let c = ed.p.clip(id)?;
        let really = lanes.left() + ((if side < 0.0 { c.start } else { c.end() } as f64 - ed.scroll) * ed.scale as f64) as f32;
        // it is taken from inside of the clip
        ((x - really).abs() < 2.0).then(|| Rect::from_x_y_ranges(x.min(x - 10.0 * side)..=x.max(x - 10.0 * side), r.y_range()))
    };
    match say.at {
        At::Named(name) => find(ctx, name),
        At::Tab(name) => find(ctx, ("tab", name)),
        At::Details(name) => find(ctx, ("details_tab", name)),
        At::Job(name) => find(ctx, ("job", name)),
        At::Clip(id) => find(ctx, ("clip", id)),
        At::File(id) => find(ctx, ("file", id)),
        At::Frame(f) => {
            let ruler = find(ctx, "ruler")?;
            let x = ruler.left() + ((f as f64 - ed.scroll) * ed.scale as f64) as f32;
            Some(Rect::from_x_y_ranges(x - 9.0..=x + 9.0, ruler.y_range())).filter(|r| ruler.contains(r.center()))
        }
        At::Seen(id) => find(ctx, ("seen", id)),
        At::Part(name) => find(ctx, ("part", name)),
        At::Left(id) => edge(id, -1.0),
        At::Right(id) => edge(id, 1.0),
        At::Turn(id) => find(ctx, ("turn", id)),
    }
}

/// A place in the window for a bubble of this size: beside `spot`, and on as little as can be of `see`, each with its weight.
fn beside(window: Rect, spot: Rect, size: Vec2, see: &[(Rect, f32)]) -> Rect {
    const GAP: f32 = 16.0;
    let far = (spot.size() + size) / 2.0 + Vec2::splat(GAP);
    let along = |room: f32| [0.0, -room, room];
    let slide = ((size - spot.size()) / 2.0).abs();
    let mut all = vec![];
    for way in [1.0, -1.0] {
        all.extend(along(slide.x).map(|x| vec2(x, far.y * way)));
        all.extend(along(slide.y).map(|y| vec2(far.x * way, y)));
    }
    let inside = window.shrink(8.0);
    let over = |a: Rect, b: Rect| a.intersect(b).size().max(Vec2::ZERO).x * a.intersect(b).size().max(Vec2::ZERO).y;
    let fit = |by: Vec2| {
        let r = Rect::from_center_size(spot.center() + by, size);
        let min = r.min.min(inside.max - size).max(inside.min);
        Rect::from_min_size(min, size)
    };
    let cost = |r: &Rect| {
        over(*r, spot) * 100.0 + see.iter().map(|(s, weight)| over(*r, *s) * weight).sum::<f32>() + r.center().distance(spot.center())
    };
    all.into_iter().map(fit).min_by(|a, b| cost(a).total_cmp(&cost(b))).unwrap()
}

/// Once per frame, over everything else.
pub fn show(ed: &mut Editor, ctx: &Context) {
    if ed.tutorial.welcome {
        return welcome(ed, ctx);
    }
    if ed.tutorial.tour.as_ref().is_some_and(|t| t.opened != ed.opened()) {
        ed.tutorial.tour = None;
    }
    ed.lend();
    let pulled = std::mem::take(&mut ed.tutorial.pull);
    if ed.tutorial.list {
        return list(ed, ctx);
    }
    let Some(mut tour) = ed.tutorial.tour.take() else { return };
    let new = tour.now(ed);
    let time = ctx.input(|i| i.time);
    let done = new.is_none();
    if let Some(new) = new {
        if tour.say.as_ref().is_none_or(|s| s.at != new.at) {
            ctx.data_mut(|d| d.remove::<Name>(wanted()));
            new.at.want(ctx);
            new.track(&ed.p).into_iter().for_each(|id| timeline::bring(ctx, id));
            (tour.wanted, tour.looked, tour.helped) = (new.panels.iter().rev().copied().collect(), time, false);
        }
        tour.say = Some(new);
    }
    let (step, leaving) = (tour.step, tour.leaving);
    let say = tour.say.clone();
    if let Some(say) = &say {
        // it would run away from the place it was just dragged to
        if ed.held && matches!(say.at, At::Frame(_)) {
            ed.play(0.0);
        }
        if let Some(p) = tour.wanted.pop() {
            ed.show_panel = ed.show_panel.or(Some(p).filter(|p| find(ctx, p.name()).is_none()));
        } else if !done && (ed.astray(say) || !tour.helped && say.panels.iter().any(|p| find(ctx, p.name()).is_none())) {
            const PATIENCE: f64 = 1.0;
            if time - ed.busy.max(tour.looked) > PATIENCE && !ctx.input(|i| i.pointer.any_down()) {
                tour.looked = time;
                ed.put_right(&mut tour, say);
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
    }
    ed.tutorial.tour = Some(tour);

    let Some(now) = ed.tutorial.tour.as_ref().and_then(|t| t.now_step()) else {
        return the_end(ed, ctx);
    };
    if leaving {
        return leave(ed, ctx);
    }
    let enough = say.as_ref().is_some_and(|s| s.enough);
    let rest = match now {
        _ if !done => f64::INFINITY,
        Step::Rewrite => 1.6,
        // to see what has become of it
        Step::Told(t) if ["words", "style", "colour", "size", "longer"].contains(&t.key) => 1.6,
        _ => 0.7,
    };
    if (done || enough) && !ctx.input(|i| i.pointer.any_down()) {
        let left = rest - (time - ed.busy);
        if left <= 0.0 || say.is_none() {
            if let (Some(At::Frame(f)), Some(_)) = (say.map(|s| s.at), now.told()) {
                ed.seek(f);
            }
            ed.tutorial.tour.iter_mut().for_each(|t| t.did_something = true);
            return ed.go_to_part(step + 1);
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left.min(60.0)));
    }
    let other = ctx.memory(|m| m.top_modal_layer().is_some());
    if let Some(say) = say.filter(|_| !ed.fullscreen && !other) {
        bubble(ed, ctx, step, &say, done || enough, pulled);
    }
}

fn bubble(ed: &mut Editor, ctx: &Context, step: usize, say: &Say, done: bool, pulled: f32) {
    let enough = done;
    let done = done && !say.enough;
    let wide = 270.0 * (1.0 + (crate::lang::now().room - 1.0) / 2.0);
    let id = Name::unique("tutorial");
    let spot = place(ed, say).or_else(|| find(ctx, say.panels.first()?.name()));
    let window = ctx.content_rect();
    let size = ctx.memory(|m| m.area_rect(id)).map_or(vec2(wide + 24.0, 130.0), |r| r.size());
    let mut panels: Vec<_> = say.panels.iter().filter_map(|p| Some((find(ctx, p.name())?, 1.0))).collect();
    panels.extend(find(ctx, "picture").map(|r| (r, 2.0)));
    if say.panels.first() == Some(&Panel::Timeline) {
        panels.extend(ed.p.tracks.iter().flat_map(|t| &t.clips).filter_map(|c| Some((find(ctx, ("clip", c.id))?, 10.0))));
    }
    if matches!(say.at, At::File(_)) {
        panels.extend(find(ctx, Panel::Timeline.name()).map(|r| (r, 20.0)));
    }
    let lit: Vec<Rect> = say.lit.iter().filter_map(|name| find(ctx, *name)).collect();
    panels.extend(lit.iter().map(|r| (*r, 80.0)));
    let to = say.aims_at(ed).flatten();
    // the way down to it stays free
    let down = |r: Rect| find(ctx, Panel::Timeline.name()).map_or(r, |t| r.with_max_y(r.max.y.max(t.bottom())));
    panels.extend(to.map(|r| (down(r).expand(30.0), 50.0)));
    let ruler = find(ctx, "ruler").filter(|_| matches!(say.at, At::Frame(_)));
    panels.extend(ruler.map(|r| (r, 50.0)));
    let tabs = spot.filter(|_| matches!(say.at, At::Tab(_) | At::Part(_))).map(|_| {
        let all = library::names().filter_map(|t| find(ctx, ("tab", t)));
        all.chain(spot).reduce(|a, b| a.union(b)).unwrap()
    });
    panels.extend(tabs.zip(find(ctx, Panel::Library.name())).map(|(tab, all)| (all.with_max_y(tab.bottom()), 50.0)));
    panels.extend(ctx.memory(|m| m.area_rect(Name::unique("export"))).filter(|_| ed.show_export).map(|r| (r, 5.0)));
    let around = match spot {
        // it must not run away with the edge that is pulled to show it
        Some(spot) => beside(window, spot.translate(vec2(-pulled, 0.0)), size, &panels),
        None => beside(window, Rect::from_center_size(window.center_bottom(), Vec2::ZERO), size, &panels),
    };
    let (mut back, mut skip, mut leave) = (false, false, false);
    let mut again = false;
    let (part, n, of) = ed.tutorial.tour.as_ref().map_or(("", 1, 1), |t| t.place_of(step));
    let part = t!(part);
    let resumed = ed.tutorial.tour.as_ref().is_some_and(|t| t.resumed);
    let frame = egui::Frame::popup(&ctx.global_style()).stroke(egui::Stroke::new(1.0, theme::DIM)).inner_margin(12.0);
    let order = if ed.show_export || ed.speech.is_open() { egui::Order::Foreground } else { egui::Order::Middle };
    let area = egui::Area::new(id).order(order).fixed_pos(around.min).constrain(true);
    let r = area.show(ctx, |ui| {
        frame.show(ui, |ui| {
            ui.set_width(wide);
            ui.horizontal(|ui| {
                ui.weak(if part.is_empty() { tf!("{} of {}", n, of) } else { tf!("{part}, {n} of {of}") });
                if done {
                    ui.label(RichText::new(crate::lang::text_in("step", "Done")).color(theme::GOOD));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    leave = icon_button(ui, icons::X, None, "Leave the tutorial").on_hover_text(t!("Leave the tutorial")).clicked();
                });
            });
            if resumed {
                ui.weak(t!("Welcome back. We've rebuilt the film up to this point, so your own words aren't in it."));
                again = ui.link(t!("Start over instead")).clicked();
                ui.add_space(6.0);
            }
            ui.label(RichText::new(&say.text).size(theme::TITLE).color(theme::TEXT));
            if let Some(a) = say.does {
                ui.weak(widgets::tip(ed, a));
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if step > 0 {
                    back = ui.button(t!("Back")).clicked();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    skip = if enough { ui.add(main("Keep going")) } else { ui.button(t!("Skip this step")) }.clicked();
                });
            });
        });
    });
    if let Some(spot) = spot {
        let paint = ctx.layer_painter(r.response.layer_id);
        let free = lit.into_iter().filter(|r| !r.intersects(around));
        free.chain([spot]).for_each(|r| widgets::ring(&paint, r.expand(3.0), true));
        to.into_iter().for_each(|to| aim(&paint, spot, to, find(ctx, Panel::Timeline.name()), say.to, r.response.rect));
        point(&paint, r.response.rect, spot.expand(3.0));
        if let Some(ruler) = ruler {
            let head = ruler.left() + ((ed.head() as f64 - ed.scroll) * ed.scale as f64) as f32;
            let way = spot.center().x - head;
            if way.abs() > 130.0 && ruler.x_range().contains(head) {
                let from = pos2(head.min(ruler.right() - 36.0) + if way > 0.0 { 78.0 } else { -14.0 }, ruler.top() + 8.0);
                for line in [egui::Stroke::new(6.0, theme::PANEL), egui::Stroke::new(2.0, theme::TEXT)] {
                    paint.arrow(from, vec2(28.0 * way.signum(), 0.0), line);
                }
            }
        }
    }
    if say.shows
        && let Some(edge) = spot
        && show_pull(ed, ctx, edge)
    {
        skip = true;
    }
    if again {
        return ed.go_to_part(0);
    }
    match (leave, back, skip) {
        (true, ..) => ed.tutorial.tour.iter_mut().for_each(|t| t.leaving = true),
        (_, true, _) => ed.go_to_part(step - 1),
        (.., true) => {
            ed.tutorial.tour.iter_mut().for_each(|t| t.did_something |= done || enough && part.is_empty());
            ed.skip_part()
        }
        _ => {}
    }
}

/// Where something has to be dragged: a line through all tracks, or a frame around the clip, and an arrow that goes there.
fn aim(paint: &egui::Painter, from: Rect, to: Rect, timeline: Option<Rect>, at: Option<At>, bubble: Rect) {
    let (thick, thin) = (egui::Stroke::new(6.0, theme::PANEL), egui::Stroke::new(2.0, theme::TEXT));
    if let (Some(At::Frame(_)), Some(t)) = (at, timeline) {
        // not over the words
        let (x, end) = (to.center().x, t.bottom() - 4.0);
        let over = if bubble.x_range().contains(x) { bubble.y_range() } else { egui::Rangef::point(end) };
        for (a, b) in [(to.top(), over.min.min(end)), (over.max.max(to.top()), end)].into_iter().filter(|(a, b)| a < b) {
            let line = [pos2(x, a), pos2(x, b)];
            paint.line_segment(line, egui::Stroke::new(4.0, theme::PANEL));
            paint.extend(Shape::dashed_line(&line, thin, 6.0, 4.0));
        }
    } else {
        paint.rect_stroke(to, theme::ROUND, thin, egui::StrokeKind::Inside);
    }
    let end =
        if from.top() > to.top() || to.y_range().contains(from.center().y) { pos2(to.center().x, from.center().y) } else { to.center() };
    let way = end - from.center();
    if way.length() > 60.0 {
        let step = way.normalized();
        for line in [thick, thin] {
            paint.arrow(end - step * 44.0, step * 34.0, line);
        }
    }
}

/// A drawn mouse pulls at the edge between two panels and puts it back, again and again. True when somebody takes the edge.
fn show_pull(ed: &mut Editor, ctx: &Context, edge: Rect) -> bool {
    const FAR: f32 = 90.0;
    if ctx.input(|i| i.pointer.primary_pressed() && i.pointer.latest_pos().is_some_and(|p| edge.expand(4.0).contains(p))) {
        return true;
    }
    let since = ed.tutorial.tour.as_ref().map_or(0.0, |t| t.since);
    // where the mouse has arrived and nothing is pulled yet
    let t = if ed.settings.is_calm() { 1.2 } else { ((ctx.input(|i| i.time) - since) % 5.0) as f32 };
    let part = |from: f32, to: f32| egui::emath::ease_in_ease_out(((t - from) / (to - from)).clamp(0.0, 1.0));
    let (come, by, go) = (part(0.3, 1.0), FAR * (part(1.3, 2.3) - part(2.8, 3.8)), part(4.1, 4.8));
    ed.tutorial.pull = by;
    if !ed.settings.is_calm() {
        ctx.request_repaint();
    }
    let here = pos2(edge.center().x, edge.center().y);
    let at = here + vec2(1.0, 0.8) * 70.0 * (1.0 - come + go);
    let paint =
        ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Name::unique("drawn mouse"))).with_clip_rect(ctx.content_rect());
    let paint = &{
        let mut p = paint;
        p.set_opacity(come * (1.0 - go));
        p
    };
    if (1.1..3.95).contains(&t) {
        paint.circle(at, 13.0, theme::TEXT.gamma_multiply(0.25), egui::Stroke::new(1.5, theme::TEXT));
    }
    let shape = [(0.0, 0.0), (0.0, 17.0), (4.0, 13.5), (6.6, 19.5), (9.4, 18.3), (6.8, 12.4), (12.0, 12.4)];
    let line: Vec<Pos2> = shape.iter().map(|(x, y)| at + vec2(*x, *y) * 1.3).collect();
    // it is not convex, so it is filled in two pieces
    let white = egui::Stroke::NONE;
    paint.add(Shape::convex_polygon(vec![line[0], line[1], line[2], line[5], line[6]], theme::TEXT, white));
    paint.add(Shape::convex_polygon(vec![line[2], line[3], line[4], line[5]], theme::TEXT, white));
    paint.add(Shape::closed_line(line, egui::Stroke::new(1.5, theme::BACK)));
    false
}

/// a small corner of the bubble that shows at the thing
fn point(paint: &egui::Painter, bubble: Rect, spot: Rect) {
    let to = spot.clamp(bubble.clamp(spot.center()));
    let from = bubble.shrink(10.0).clamp(to);
    let way = to - from;
    let way = if way.x.abs() > way.y.abs() { vec2(way.x, 0.0) } else { vec2(0.0, way.y) };
    let tip = from + way * ((way.length() - 2.0).min(20.0) / way.length().max(1.0));
    if !bubble.contains(tip) {
        let side = way.normalized().rot90() * 8.0;
        let foot: Pos2 = bubble.shrink(1.0).clamp(tip);
        paint.add(Shape::convex_polygon(vec![foot - side, tip, foot + side], theme::DIM, egui::Stroke::NONE));
    }
}
