//! "Find highlights": the liveliest moments of a long recording as a list that one looks through, corrects, and makes clips of.
//! What counts as lively is in model/highlights.rs.
use crate::media::{cache_dir, liveliness, probe, sound_part};
use crate::model::*;
use crate::render::fit;
use crate::ui::inspector::place::{How, Spot, sent};
use crate::ui::inspector::row;
use crate::ui::library::{freesound, media::picture};
use crate::ui::settings::UseProxies;
use crate::ui::source::Viewer;
use crate::ui::widgets::{big, choice, clock, dropdown, elide, icon_at, icon_button, icons, length, main, play_at, toggle, window};
use crate::ui::{Action, Editor, Msg, reach, theme, transport};
use eframe::egui::{self, Align2, Color32, CursorIcon, Painter, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};
use eframe::egui_wgpu;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

const MANY: [usize; 4] = [5, 10, 20, 40];
const SECS: [f64; 3] = [15.0, 30.0, 60.0];
/// the sound of a suggestion has this number in the small project that plays it
const SOUND: Id = 1 << 40;
/// width of the grips at both ends of a suggestion
const GRIP: f32 = 8.0;

#[derive(Default)]
struct Watch {
    stop: AtomicBool,
    /// in thousandths
    part: AtomicU32,
}

/// Looking goes on until this is dropped.
struct Job {
    of: Looked,
    media: Id,
    watch: Arc<Watch>,
    since: Instant,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.watch.stop.store(true, Relaxed);
    }
}

/// what one chooses, it stays as long as the program runs
#[derive(Clone, Copy, PartialEq)]
struct Wish {
    many: usize,
    secs: f64,
    tall: bool,
    /// the whole picture with itself blurred behind, not only its middle
    whole: bool,
}
impl Default for Wish {
    fn default() -> Wish {
        Wish { many: 10, secs: 30.0, tall: false, whole: false }
    }
}

/// what was found in one recording
struct Found {
    of: Looked,
    media: Id,
    path: PathBuf,
    part: (f64, f64),
    lively: Arc<Lively>,
    /// how many words were known when it was compared
    words: usize,
    heat: Arc<Heat>,
    list: Vec<Highlight>,
    /// by `key`: those without a tick, and those whose ends somebody has moved
    off: HashSet<u64>,
    moved: HashMap<u64, (f64, f64)>,
    now: u64,
    look: Option<Look>,
}

/// The suggestion in the small player: a project of its own with the picture, and its sound once that is here.
struct Look {
    of: u64,
    /// seconds of the file it can show, more than the suggestion
    span: (f64, f64),
    p: Arc<Project>,
    /// None while its sound is on the way
    ready: bool,
    wanted: bool,
    playing: bool,
    at: i64,
}

#[derive(Default)]
pub struct State {
    open: bool,
    job: Option<Job>,
    found: Option<Found>,
    wish: Wish,
    /// it is done and nobody has looked yet
    news: bool,
    screen: Viewer,
}

/// it stays the same when its ends are moved, or fewer are wanted
fn key(h: &Highlight) -> u64 {
    (h.peak * 1000.0).round() as u64
}

fn words(m: &Media) -> usize {
    m.talks.iter().map(|t| t.words.len()).sum()
}

impl State {
    /// another project is opened
    pub fn forget(&mut self) {
        *self = State { wish: self.wish, ..Default::default() };
    }
    #[cfg(test)]
    pub fn plays(&self) -> bool {
        self.found.as_ref().and_then(|f| f.look.as_ref()).is_some_and(|l| l.playing)
    }
    /// the player is about to play something else
    pub fn halt(&mut self) {
        if let Some(l) = self.found.as_mut().and_then(|f| f.look.as_mut()) {
            (l.playing, l.wanted) = (false, false);
        }
    }
    fn close(&mut self) {
        self.open = false;
        self.screen = Viewer::default();
        self.found.iter_mut().for_each(|f| f.look = None);
    }
}

impl Found {
    fn pick(&mut self, w: &Wish, scale: f64) {
        self.list = self.heat.pick(w.many, w.secs * scale);
        for h in &mut self.list {
            (h.from, h.to) = self.moved.get(&key(h)).copied().unwrap_or((h.from, h.to));
        }
        if !self.list.iter().any(|h| key(h) == self.now) {
            (self.now, self.look) = (self.list.first().map_or(0, key), None);
        }
    }
    fn chosen(&self) -> Vec<Highlight> {
        self.list.iter().filter(|h| !self.off.contains(&key(h))).cloned().collect()
    }
}

/// how many seconds of its file a clip shows in one
fn speed(p: &Project, of: Looked) -> f64 {
    let Looked::Clip(id) = of else { return 1.0 };
    let pace = p.clip(id).map_or(1.0, |c| (c.part(p.fps).1 - c.part(p.fps).0) / p.fps.secs(c.len));
    if pace > 0.0 { pace } else { 1.0 }
}

impl Editor {
    /// For the selected clip, the file clicked in the library, the clip at the playhead, or the only file there is.
    pub fn find_highlights(&mut self) {
        let fits = |m: &Media| !m.still && !m.is_line() && !m.is_lottie() && (m.video || m.audio);
        let clip = |id: &Id| self.p.clip(*id).is_some_and(|c| !c.freeze && self.p.media_of(c).is_some_and(fits));
        let mut files = self.p.media.iter().filter(|m| fits(m));
        let lit = self.lit.filter(|id| self.p.media(*id).is_some_and(fits));
        let longest =
            |ids: Vec<Id>| ids.into_iter().filter(clip).max_by_key(|id| self.p.clip(*id).map(|c| (c.len, std::cmp::Reverse(*id))));
        let of = longest(self.sel.iter().copied().collect())
            .map(Looked::Clip)
            .or(lit.map(Looked::File))
            .or_else(|| longest(self.under_head(self.head())).map(Looked::Clip))
            .or_else(|| files.next().filter(|_| files.next().is_none()).map(|m| Looked::File(m.id)));
        match of {
            Some(of) => self.find_highlights_in(of),
            None => self.say("Select a long recording first, on the timeline or in the library"),
        }
    }

    pub fn find_highlights_in(&mut self, of: Looked) {
        let Some(m) = self.p.media_looked(of).cloned() else { return };
        if self.is_gone(&m) {
            return self.complain(tf!("{} is missing", m.name));
        }
        let part = match of {
            Looked::File(_) => (0.0, m.dur),
            Looked::Clip(id) => self.p.clip(id).map_or((0.0, 0.0), |c| (c.part(self.p.fps).0.max(0.0), c.part(self.p.fps).1.min(m.dur))),
        };
        self.play(0.0);
        let scale = speed(&self.p, of);
        let st = &mut self.highlights;
        (st.open, st.news) = (true, false);
        if st.job.is_some() {
            return;
        }
        let near = |a: (f64, f64)| (a.0 - part.0).abs() < 0.05 && (a.1 - part.1).abs() < 0.05;
        if let Some(f) = st.found.as_mut().filter(|f| f.path == m.path && near(f.part)) {
            // it was looked through already
            (f.of, f.media) = (of, m.id);
            return f.pick(&st.wish, scale);
        }
        st.found = None;
        let watch = Arc::new(Watch::default());
        st.job = Some(Job { of, media: m.id, watch: watch.clone(), since: Instant::now() });
        self.spawn_here(move || {
            let go = |x: f32| {
                watch.part.store((x * 1000.0) as u32, Relaxed);
                !watch.stop.load(Relaxed)
            };
            let all = liveliness(&m, part, &go).map(|l| (Arc::new(Heat::new(&l, &m)), Arc::new(l)));
            Msg::Do(Box::new(move |ed| ed.highlights_are_here(&watch, m, part, all)))
        });
    }

    fn highlights_are_here(&mut self, job: &Arc<Watch>, m: Media, part: (f64, f64), all: Result<(Arc<Heat>, Arc<Lively>), String>) {
        let st = &mut self.highlights;
        let Some(job) = st.job.take_if(|j| Arc::ptr_eq(&j.watch, job)) else { return };
        let (heat, lively) = match all {
            Ok(a) => a,
            Err(e) => {
                st.close();
                return self.complain(e);
            }
        };
        let mut f = Found {
            of: job.of,
            media: m.id,
            path: m.path.clone(),
            part,
            lively,
            words: words(&m),
            heat,
            list: vec![],
            off: HashSet::new(),
            moved: HashMap::new(),
            now: 0,
            look: None,
        };
        f.pick(&st.wish, speed(&self.p, job.of));
        (st.found, st.news) = (Some(f), !st.open);
    }

    /// Space plays the suggestion while the window is open. False for everything that has nothing to do with it.
    pub(super) fn highlights_act(&mut self, a: Action) -> bool {
        let st = &self.highlights;
        if !st.open || a != Action::Play || self.rate != 0.0 {
            return false;
        }
        let Some(l) = st.found.as_ref().and_then(|f| f.look.as_ref()) else { return false };
        let on = l.playing || l.wanted;
        self.play(0.0);
        if let Some(l) = self.highlights.found.as_mut().and_then(|f| f.look.as_mut()) {
            l.wanted = !on;
        }
        true
    }
}

/// How far it is, in the bar at the top, while the window is closed.
pub fn progress(ed: &mut Editor, ui: &mut Ui) {
    let st = &mut ed.highlights;
    if st.open {
        return;
    }
    if let Some(job) = &st.job {
        let percent = job.watch.part.load(Relaxed) / 10;
        if icon_button(ui, icons::STOP, None, "Stop looking for highlights").clicked() {
            st.job = None;
        }
        st.open |= ui.button(tf!("Highlights {percent}%")).on_hover_text(t!("Show the window again")).clicked();
        ui.ctx().request_repaint_after(Duration::from_millis(300));
    } else if st.news {
        st.open = ui.button(t!("Highlights are ready")).clicked();
        st.news = !st.open;
    }
}

pub fn show(ed: &mut Editor, ctx: &egui::Context, screen: &egui_wgpu::RenderState) {
    if !ed.highlights.open {
        return;
    }
    let mut st = std::mem::take(&mut ed.highlights);
    let (mut open, mut stop, mut run) = (true, false, None);
    let of = st.job.as_ref().map(|j| j.media).or(st.found.as_ref().map(|f| f.media));
    let m = of.and_then(|id| ed.p.media(id)).cloned();
    if let Some(f) = st.found.as_mut().zip(m.as_ref()).map(|f| f.0) {
        // the clip was deleted, the recording is still there
        if matches!(f.of, Looked::Clip(id) if ed.p.clip(id).is_none()) {
            f.of = Looked::File(f.media);
        }
        follow(ed, f);
        let m = m.as_ref().unwrap();
        if f.words != words(m) {
            // somebody had the speech recognised since
            f.words = words(m);
            let (lively, m) = (f.lively.clone(), m.clone());
            ed.spawn_here(move || {
                let heat = Arc::new(Heat::new(&lively, &m));
                Msg::Do(Box::new(move |ed| {
                    let (st, p) = (&mut ed.highlights, &ed.p);
                    if let Some(f) = st.found.as_mut().filter(|f| Arc::ptr_eq(&f.lively, &lively)) {
                        f.heat = heat;
                        f.pick(&st.wish, speed(p, f.of));
                    }
                }))
            });
        }
    }
    let wide = if st.found.as_ref().is_some_and(|f| !f.list.is_empty()) { 920.0 } else { 440.0 };
    // another width begins in the middle again
    let id = if wide > 500.0 { "highlights" } else { "highlights-job" };
    window(ctx, "Find highlights", id, &mut open, wide, None, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        let Some(m) = &m else { return };
        if let Some(job) = &st.job {
            stop = looking(ui, job, m);
        } else if let Some(f) = st.found.as_mut() {
            run = results(ed, ui, screen, &mut st.screen, f, &mut st.wish, m);
        }
    });
    if stop {
        st.job = None;
    }
    // it asked for the transcript
    open &= ed.show_panel.is_none();
    if !open || stop || m.is_none() || run.is_some() {
        if st.found.as_ref().and_then(|f| f.look.as_ref()).is_some_and(|l| l.playing) {
            ed.player.pause();
        }
        st.close();
    }
    // what came meanwhile went into the empty one
    ed.highlights = st;
    if let Some(run) = run {
        put(ed, run);
    }
}

fn looking(ui: &mut Ui, job: &Job, m: &Media) -> bool {
    let part = job.watch.part.load(Relaxed) as f32 / 1000.0;
    ui.add(egui::Label::new(RichText::new(crate::ui::widgets::seen(&m.shown())).color(theme::DIM)).truncate());
    ui.label(RichText::new(format!("{:.0}%", (part * 100.0).floor())).font(theme::strong(theme::BIG)));
    ui.add(egui::ProgressBar::new(part).desired_height(8.0).corner_radius(theme::ROUND).fill(theme::TEXT));
    let gone = job.since.elapsed().as_secs_f64();
    // the first seconds say little about the rest
    let left = (part > 0.02 && gone > 3.0).then(|| gone / part as f64 * (1.0 - part as f64));
    ui.label(left.map_or(t!("Listening and looking").to_string(), |s| tf!("{} left", clock(s.max(1.0)))));
    ui.weak(t!(
        "Looks for moments that are louder or livelier than the rest of the recording. It doesn't understand what happens in them, so have a look at each one."
    ));
    ui.weak(t!("You can close this window and keep editing, the bar at the top shows how far it is."));
    ui.ctx().request_repaint_after(Duration::from_millis(250));
    ui.add(big("Cancel")).clicked()
}

/// what one wants to have done with the chosen ones
#[derive(Clone, Copy, PartialEq)]
enum Do {
    Mark,
    Row,
    Apart,
}

fn results(
    ed: &mut Editor,
    ui: &mut Ui,
    screen: &egui_wgpu::RenderState,
    viewer: &mut Viewer,
    f: &mut Found,
    wish: &mut Wish,
    m: &Media,
) -> Option<(Do, Looked, Vec<Highlight>, Wish)> {
    if f.list.is_empty() {
        ui.add(egui::Label::new(RichText::new(crate::ui::widgets::seen(&m.shown())).color(theme::DIM)).truncate());
        ui.label(t!("Nothing stands out. It's about equally loud and lively all the way through."));
        ui.weak(t!("What goes on all the time, like music or a loud game, doesn't count."));
        recognise(ed, ui, m);
        return None;
    }
    let was = *wish;
    let line = row::line(ui, theme::ROW);
    let numbers = MANY.map(|n| n.to_string());
    let lengths = SECS.map(|s| tf!("{} s", s as i64));
    let right = line.with_min_x(line.right() - 190.0);
    let left = Rect::from_min_size(right.min - vec2(250.0, 0.0), vec2(160.0, line.height()));
    let small = |at: Rect, text: &str| {
        ui.painter().text(at.left_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER, text, theme::BODY, theme::DIM).left()
    };
    let end = small(left, t!("At most"));
    small(right, t!("Length"));
    if let Some(i) = choice(ui, left, &[0, 1, 2, 3].map(|i| (numbers[i].as_str(), "", MANY[i] == wish.many))) {
        wish.many = MANY[i];
    }
    if let Some(i) = choice(ui, right, &[0, 1, 2].map(|i| (lengths[i].as_str(), "", SECS[i] == wish.secs))) {
        wish.secs = SECS[i];
    }
    elide(ui.painter(), line.left_center(), end - line.left() - 16.0, &m.shown(), theme::BODY, theme::DIM);
    if (was.many, was.secs) != (wish.many, wish.secs) {
        if was.secs != wish.secs {
            f.moved.clear();
        }
        f.pick(wish, speed(&ed.p, f.of));
    }
    overview(ui, f);
    let wide = ui.available_width();
    let high = (crate::ui::widgets::room(ui.ctx()) - 190.0).clamp(150.0, 380.0);
    let all = row::line(ui, high);
    let list = all.with_max_x(all.left() + (wide * 0.46).floor());
    let side = all.with_min_x(list.right() + 12.0);
    rows(ed, &mut ui.new_child(egui::UiBuilder::new().max_rect(list).id_salt("list")), f, m);
    one(ed, &mut ui.new_child(egui::UiBuilder::new().max_rect(side).id_salt("one")), screen, viewer, f, wish, m);
    recognise(ed, ui, m);

    let chosen = f.chosen();
    let secs = chosen.iter().map(|h| h.to - h.from).sum::<f64>() / speed(&ed.p, f.of);
    ui.add_space(2.0);
    let mut run = None;
    ui.horizontal(|ui| {
        let words = if chosen.len() == 1 { tf!("1 chosen, {}", clock(secs)) } else { tf!("{} chosen, {}", chosen.len(), clock(secs)) };
        ui.label(RichText::new(words).font(theme::strong(theme::BODY.size)));
        if m.video {
            ui.add_space(8.0);
            let (rect, _) =
                ui.allocate_exact_size(vec2(crate::ui::widgets::toggle_room(ui, t!("Upright 9:16"), 96.0), theme::ROW), Sense::hover());
            if toggle(ui, rect, icons::DEVICE_MOBILE, "Upright 9:16", wish.tall).on_hover_text(t!("For Shorts, Reels and TikTok")).clicked()
            {
                wish.tall = !wish.tall;
            }
            if wish.tall {
                let name = |whole: bool| if whole { t!("All of it, blurred behind") } else { t!("The middle fills it") };
                dropdown("upright", 170.0, name(wish.whole)).show_ui(ui, |ui| {
                    [false, true].into_iter().for_each(|w| _ = ui.selectable_value(&mut wish.whole, w, name(w)));
                });
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let some = !chosen.is_empty();
            let empty = ed.p.end() == 0;
            let row = match () {
                _ if empty => t!("Onto the timeline, in the order of the recording"),
                _ if wish.tall => t!("On a new timeline, as the open one has another shape"),
                _ => t!("Behind everything on the timeline, in the order of the recording"),
            };
            let mark = match f.of {
                Looked::File(m) if ed.p.users(m).is_empty() => {
                    t!("The recording is on no timeline yet, so they become kept parts in the Source panel")
                }
                _ => t!("On the recording on the timeline, nothing is cut"),
            };
            let apart = t!("One for each, to finish and export them as separate videos");
            for (what, button, hint) in [
                (Do::Apart, main("A timeline each"), apart),
                (Do::Row, main("One after another"), row),
                (Do::Mark, big("Only markers"), mark),
            ] {
                if ui.add_enabled(some, button).on_hover_text(hint).clicked() {
                    run = Some((what, f.of, chosen.clone(), *wish));
                }
            }
        });
    });
    run
}

/// the way to the words, as long as there are none
fn recognise(ed: &mut Editor, ui: &mut Ui, m: &Media) {
    if !m.audio || !m.talks.is_empty() || !crate::speech::ready() {
        return;
    }
    ui.horizontal(|ui| {
        ui.weak(t!("With the speech recognised, calls like \"no way!\" count too, and no word is cut in half."));
        if ui.small_button(t!("Recognise speech")).clicked() {
            ed.act(Action::ShowTranscript);
        }
    });
}

/// all of the recording: how lively it is, and where the suggestions are
fn overview(ui: &mut Ui, f: &mut Found) {
    let rect = row::line(ui, 46.0);
    let r = ui.interact(rect, ui.scope_id().with("overview"), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, t!("All of the recording")));
    let (from, to) = f.part;
    let long = (to - from).max(MOMENT);
    let x = |t: f64| rect.left() + ((t - from) / long) as f32 * rect.width();
    let paint = ui.painter_at(rect);
    paint.rect_filled(rect, theme::ROUND, theme::BACK);
    let block = |h: &Highlight| {
        let (a, b) = (x(h.from), x(h.to));
        let more = (4.0 - (b - a)).max(0.0) / 2.0;
        Rect::from_x_y_ranges(a - more..=b + more, rect.y_range())
    };
    for h in &f.list {
        paint.rect_filled(block(h), 0.0, if f.off.contains(&key(h)) { theme::RAISED } else { theme::ON });
    }
    curve(&paint, rect.shrink2(vec2(0.0, 3.0)), &f.heat, f.part, theme::KEY);
    if let Some(h) = f.list.iter().find(|h| key(h) == f.now) {
        paint.rect_stroke(block(h), 0.0, Stroke::new(1.5, theme::accent()), StrokeKind::Inside);
    }
    let Some(at) = r.hover_pos() else { return };
    let secs = from + ((at.x - rect.left()) / rect.width()) as f64 * long;
    let near = f.list.iter().min_by(|a, b| (a.peak - secs).abs().total_cmp(&(b.peak - secs).abs()));
    let near = near.filter(|h| block(h).expand2(vec2(4.0, 0.0)).contains(at)).map(key);
    if r.clicked()
        && let Some(k) = near
    {
        (f.now, f.look) = (k, None);
    }
    if near.is_some() {
        ui.set_cursor_icon(CursorIcon::PointingHand);
    }
    crate::ui::widgets::readout(&paint, at, rect, clock(secs));
}

/// a line for how lively it is
fn curve(paint: &Painter, rect: Rect, heat: &Heat, (from, to): (f64, f64), color: Color32) {
    let n = rect.width().max(1.0) as usize;
    let at = |i: usize| from + (to - from) * i as f64 / n as f64;
    let lines = (0..n).map(|i| {
        let h = heat.most(at(i), at(i + 1)).min(1.5) / 1.5 * (rect.height() - 1.0) + 1.0;
        Shape::vline(rect.left() + i as f32 + 0.5, rect.bottom() - h..=rect.bottom(), Stroke::new(1.0, color))
    });
    paint.extend(lines);
}

fn why(h: &Highlight) -> String {
    let one = |r: &Reason| match r {
        Reason::Loud => t!("loud").to_string(),
        Reason::Voice => t!("raised voice").into(),
        Reason::Bursts => t!("like laughter").into(),
        Reason::Moves => t!("movement").into(),
        Reason::Words(w) => format!("\"{w}\""),
    };
    h.why.iter().map(one).collect::<Vec<_>>().join(", ")
}

fn rows(ed: &mut Editor, ui: &mut Ui, f: &mut Found, m: &Media) {
    const HIGH: f32 = 54.0;
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.spacing_mut().scroll.floating_allocated_width = 8.0;
    let room = ui.available_height();
    egui::ScrollArea::vertical().auto_shrink(false).max_height(room).show_rows(ui, HIGH, f.list.len(), |ui, seen| {
        for i in seen {
            let h = f.list[i].clone();
            let k = key(&h);
            let rect = row::line(ui, HIGH);
            let r = ui.interact(rect, ui.scope_id().with(("row", k)), Sense::click());
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, f.now == k, tf!("Highlight {}", i + 1)));
            crate::ui::widgets::under(ui.painter(), rect, &r, f.now == k, theme::PANEL);
            let on = !f.off.contains(&k);
            let box_at = Rect::from_center_size(rect.left_center() + vec2(15.0, 0.0), vec2(26.0, HIGH - 8.0));
            let tick = ui.interact(box_at, ui.scope_id().with(("tick", k)), Sense::click());
            let mut shown = on;
            tick.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, tf!("Choose {}", i + 1)));
            let spot = Rect::from_center_size(box_at.center(), vec2(18.0, 18.0));
            reach::called(ui, box_at, &tf!("Choose {}", i + 1));
            ui.new_child(egui::UiBuilder::new().max_rect(spot).id_salt(("box", k))).add(egui::Checkbox::without_text(&mut shown));
            if tick.clicked() || shown != on {
                if on {
                    f.off.insert(k)
                } else {
                    f.off.remove(&k)
                };
            }
            let pic = Rect::from_min_size(rect.min + vec2(32.0, 3.0), vec2(85.0, HIGH - 6.0));
            let paint = ui.painter().with_clip_rect(pic.intersect(ui.clip_rect()));
            still(ed, &paint, pic, m, f, &h);
            let place = Rect::from_min_size(pic.min, vec2(if i < 9 { 16.0 } else { 22.0 }, 16.0));
            paint.rect_filled(place, theme::ROUND, theme::SHADE);
            paint.text(place.center(), Align2::CENTER_CENTER, i + 1, theme::SMALL, theme::TEXT);
            theme::dark(pic);
            let play = ui.interact(pic, ui.scope_id().with(("pic", k)), Sense::click());
            play.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tf!("Play {}", i + 1)));
            if play.hovered() {
                paint.rect_filled(pic, theme::ROUND, theme::SHADE);
                icons::paint(&paint, pic.center(), icons::PLAY, 20.0, theme::TEXT, true);
            }
            let left = pic.right() + 10.0;
            let ink = if on { theme::TEXT } else { theme::DIM };
            let first = pos2(left, rect.top() + 18.0);
            let time = ui.painter().text(first, Align2::LEFT_CENTER, clock(h.from), theme::strong(theme::BODY.size), ink);
            ui.painter().text(pos2(time.right() + 10.0, first.y), Align2::LEFT_CENTER, length(h.to - h.from), theme::BODY, theme::DIM);
            let room = rect.right() - left - 6.0;
            elide(ui.painter(), pos2(left, rect.top() + 37.0), room, &why(&h), theme::SMALL, theme::DIM);
            if play.clicked() || r.clicked() || tick.clicked() && f.now != k {
                if f.now != k {
                    (f.now, f.look) = (k, None);
                    ed.play(0.0);
                }
                if play.clicked() {
                    wants(ed, f, m);
                }
            }
        }
    });
}

/// the picture of a moment, or how loud it is around it
fn still(ed: &Editor, paint: &Painter, rect: Rect, m: &Media, f: &Found, h: &Highlight) {
    if m.video {
        picture(ed, paint, rect, m, None);
        if let Some(s) = ed.strip_of(m) {
            let k = (rect.width() / s.aspect).min(rect.height());
            let (tex, uv) = ed.picture_of(m, h.peak, 0.0, rect.width()).unwrap_or((s.tex.id(), s.uv(h.peak)));
            paint.rect_filled(rect, theme::ROUND, theme::BACK);
            paint.image(tex, Rect::from_center_size(rect.center(), vec2(k * s.aspect, k)), uv, Color32::WHITE);
        }
    } else {
        paint.rect_filled(rect, theme::ROUND, theme::body(theme::AUDIO_CLIP));
        wave(paint, rect, &f.heat, (h.from, h.to));
    }
}

fn wave(paint: &Painter, rect: Rect, heat: &Heat, (from, to): (f64, f64)) {
    let n = rect.width().max(1.0) as usize;
    let at = |i: usize| from + (to - from) * i as f64 / n as f64;
    let lines = (0..n).map(|i| {
        let (half, y) = ((heat.loud(at(i), at(i + 1)) * rect.height() * 0.45).max(0.5), rect.center().y);
        Shape::vline(rect.left() + i as f32 + 0.5, y - half..=y + half, Stroke::new(1.0, theme::GOOD))
    });
    paint.extend(lines);
}

/// Play the suggestion that is chosen from its start, as soon as its sound is here.
fn wants(ed: &mut Editor, f: &mut Found, m: &Media) {
    ed.play(0.0);
    prepare(ed, f, m);
    let Some(h) = f.list.iter().find(|h| key(h) == f.now) else { return };
    if let Some(l) = &mut f.look {
        (l.wanted, l.playing, l.at) = (true, false, frame(l, h.from));
    }
}

fn frame(l: &Look, secs: f64) -> i64 {
    ((secs - l.span.0) * l.p.fps.f64()).round().max(0.0) as i64
}

/// Have the small project of the chosen suggestion, and its sound made in the background.
fn prepare(ed: &Editor, f: &mut Found, m: &Media) {
    let Some(h) = f.list.iter().find(|h| key(h) == f.now) else { return };
    // its ends need some room around them, but not while somebody pulls one
    let still = ed.ctx.input(|i| !i.pointer.any_down());
    let tight = |l: &Look| h.from < l.span.0 + 1.0 && l.span.0 > 0.0 || h.to > l.span.1 - 1.0 && l.span.1 < m.dur;
    if f.look.as_ref().is_some_and(|l| l.of == f.now && (l.playing || l.wanted || !still || !tight(l))) {
        return;
    }
    let more = ((h.to - h.from) / 2.0).clamp(5.0, 30.0);
    let span = ((h.from - more).max(0.0), (h.to + more).min(m.dur));
    let fps = m.own_rate(ed.p.fps);
    let mut p = Project { fps, next_id: m.id + 1, magnetic: false, ..Default::default() };
    if m.video {
        (p.w, p.h) = (m.w.clamp(16, 7680) / 2 * 2, m.h.clamp(16, 7680) / 2 * 2);
    }
    p.media.push(m.clone());
    if m.video
        && let Some((kind, c)) = p.clip_of_part(m.id, span.0, span.1, Take::Picture, 0)
    {
        p.place(kind, Clip { muted: true, ..c });
    }
    let at = ((h.from - span.0) * fps.f64()).round() as i64;
    f.look = Some(Look { of: f.now, span, p: Arc::new(p), ready: !m.audio, wanted: false, playing: false, at });
    if !m.audio {
        return;
    }
    let (bank, path, of, media) = (ed.bank.clone(), m.path.clone(), f.now, m.id);
    let sound = match f.of {
        Looked::Clip(id) => ed.p.clip(id).map_or(0, |c| c.sound),
        Looked::File(_) => 0,
    };
    ed.spawn_here(move || {
        static N: AtomicUsize = AtomicUsize::new(0);
        let to = cache_dir().join(format!("highlight-{}-{}.wav", std::process::id(), N.fetch_add(1, Relaxed)));
        let made = sound_part(&path, sound, span, &to).and_then(|()| {
            let ready = freesound::ready(&bank, Media { id: SOUND, ..probe(&to)? }, fps);
            Ok(ready?.0)
        });
        // it is decoded, that lies in the cache
        let _ = std::fs::remove_file(&to);
        Msg::Do(Box::new(move |ed| {
            let found = ed.highlights.found.as_mut().filter(|f| f.media == media);
            let Some(l) = found.and_then(|f| f.look.as_mut()).filter(|l| l.of == of && l.span == span) else { return };
            l.ready = true;
            // without its sound the picture can still be looked at
            let Ok(q) = made else { return };
            let p = Arc::make_mut(&mut l.p);
            p.media.extend(q.media.iter().cloned());
            p.next_id = SOUND + 2;
            let clips = q.tracks.iter().flat_map(|t| &t.clips).cloned();
            clips.for_each(|c| p.place(TrackKind::Audio, Clip { id: SOUND + 1, ..c }));
        }))
    });
}

/// once per picture: begin when the sound is here, and stop at the end
fn follow(ed: &mut Editor, f: &mut Found) {
    let end = f.list.iter().find(|h| key(h) == f.now).map(|h| (h.from, h.to));
    let Some((l, (from, to))) = f.look.as_mut().zip(end) else { return };
    let (from, to, last) = (frame(l, from), frame(l, to), l.p.duration());
    if l.wanted && l.ready && last > 0 {
        if l.at >= to - 1 && l.at <= to + 1 || l.at >= last - 1 {
            l.at = from;
        }
        ed.player.play(l.p.clone(), l.at, 1);
        (l.wanted, l.playing) = (false, true);
    } else if l.playing {
        let now = ed.player.frame();
        // who begins behind the end wants to hear what comes there
        let stop = if l.at < to { to } else { last };
        l.at = now.clamp(0, last.max(1) - 1);
        if now >= stop {
            ed.player.pause();
            (l.playing, l.at) = (false, stop.min(last - 1));
        }
        ed.ctx.request_repaint();
    } else if l.wanted {
        ed.ctx.request_repaint_after(Duration::from_millis(50));
    }
}

/// the chosen suggestion: its picture, and its ends to pull
fn one(ed: &mut Editor, ui: &mut Ui, screen: &egui_wgpu::RenderState, viewer: &mut Viewer, f: &mut Found, wish: &Wish, m: &Media) {
    prepare(ed, f, m);
    let Some(i) = f.list.iter().position(|h| key(h) == f.now) else { return };
    let (h, all) = (f.list[i].clone(), ui.max_rect());
    let Some(l) = &mut f.look else { return };
    let view = Rect::from_min_max(all.min, pos2(all.right(), all.bottom() - 84.0));
    ui.painter().rect_filled(view, theme::ROUND, theme::BACK);
    let missing = ed.is_gone(m);
    if missing {
        ui.painter().text(view.center(), Align2::CENTER_CENTER, t!("The file is missing"), theme::BODY, theme::BAD);
    } else if m.video {
        let k = (view.width() / l.p.w as f32).min(view.height() / l.p.h as f32);
        let rect = Rect::from_center_size(view.center(), vec2(l.p.w as f32, l.p.h as f32) * k);
        viewer.p = Some(l.p.clone());
        viewer.rate = l.playing as u8 as f64;
        viewer.decoders(&ed.proxies, ed.settings.proxies == UseProxies::Always);
        let with = (&ed.ctx.clone(), &ed.renderer.gpu.clone(), ed.settings.preview_height);
        if let Some(tex) = viewer.draw(with, screen, l.at) {
            ui.painter().image(tex, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
    } else {
        let rect = view.shrink2(vec2(0.0, 12.0));
        wave(ui.painter(), rect, &f.heat, (h.from, h.to));
        let now = l.span.0 + l.p.fps.secs(l.at);
        let x = rect.left() + ((now - h.from) / (h.to - h.from)).clamp(0.0, 1.0) as f32 * rect.width();
        ui.painter().vline(x, rect.y_range(), Stroke::new(2.0, theme::accent()));
    }
    let on = l.playing || l.wanted;
    let r = ui.interact(view, ui.scope_id().with("view"), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, if on { t!("Pause") } else { t!("Play") }));
    let waits = l.wanted && !l.ready;
    if waits {
        ui.put(Rect::from_center_size(view.center(), vec2(28.0, 28.0)), egui::Spinner::new());
    }
    let button = Rect::from_min_size(pos2(all.left(), view.bottom() + 54.0), vec2(theme::BAR, theme::BAR));
    let sign = if on { icons::PAUSE } else { icons::PLAY };
    let pressed = play_at(ui, button, ui.scope_id().with("play"), sign, if on { t!("Pause") } else { t!("Play this part") }).clicked();
    if (pressed || r.clicked()) && !missing {
        ed.play(0.0);
        (l.playing, l.wanted) = (false, !on);
    }

    let moved = ends(ui, Rect::from_min_size(pos2(all.left(), view.bottom() + 6.0), vec2(all.width(), 42.0)), l, &f.heat, &h);
    let y = button.center().y;
    let text = tf!("{} to {}", clock(h.from), clock(h.to));
    let time = ui.painter().text(pos2(button.right() + 8.0, y), Align2::LEFT_CENTER, text, theme::BODY, theme::TEXT);
    let long = ui.painter().text(pos2(time.right() + 12.0, y), Align2::LEFT_CENTER, length(h.to - h.from), theme::BODY, theme::DIM);
    let back = Rect::from_min_size(pos2(all.right() - theme::BAR, button.top()), vec2(theme::BAR, theme::BAR));
    elide(ui.painter(), pos2(long.right() + 12.0, y), back.left() - long.right() - 20.0, &why(&h), theme::SMALL, theme::DIM);
    let hint = t!("Back to the suggested start and end");
    let changed = f.moved.contains_key(&f.now);
    let reset =
        changed && icon_at(ui, back, ui.scope_id().with("back"), icons::ARROW_COUNTER_CLOCKWISE, None, hint).on_hover_text(hint).clicked();
    match moved {
        Some((side, secs)) => {
            // never over its neighbours
            let lo = f.list.iter().map(|o| o.to).filter(|t| *t <= h.from + 0.01).fold(l.span.0, f64::max);
            let hi = f.list.iter().map(|o| o.from).filter(|t| *t >= h.to - 0.01).fold(l.span.1, f64::min);
            let (from, to) = if side == 0 { (secs.clamp(lo, h.to - 1.0), h.to) } else { (h.from, secs.clamp(h.from + 1.0, hi)) };
            if l.playing {
                ed.play(0.0);
                l.playing = false;
            }
            l.at = if side == 0 { frame(l, from) } else { frame(l, to) - 1 };
            (f.list[i].from, f.list[i].to) = (from, to);
            f.moved.insert(f.now, (from, to));
        }
        None if reset => {
            f.moved.remove(&f.now);
            f.pick(wish, speed(&ed.p, f.of));
        }
        None => {}
    }
}

/// The ends of a suggestion, in a little more of the recording around it. Gives the side that is pulled and to where.
fn ends(ui: &mut Ui, all: Rect, l: &mut Look, heat: &Heat, h: &Highlight) -> Option<(usize, f64)> {
    let rect = all.shrink2(vec2(GRIP, 0.0));
    let long = l.span.1 - l.span.0;
    let x = |t: f64| rect.left() + ((t - l.span.0) / long) as f32 * rect.width();
    let at = |x: f32| l.span.0 + ((x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64 * long;
    let bar = ui.interact(all, ui.scope_id().with("look"), Sense::CLICK | Sense::DRAG);
    bar.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, t!("Look through the video")));
    let mut go = bar.interact_pointer_pos().filter(|_| bar.is_pointer_button_down_on() || bar.clicked()).map(|p| at(p.x));
    let (a, b) = (x(h.from), x(h.to));
    let paint = ui.painter_at(all);
    paint.rect_filled(rect, theme::ROUND, theme::BACK);
    let inner = Rect::from_x_y_ranges(a..=b, rect.y_range());
    paint.rect_filled(inner, 0.0, theme::RAISED);
    wave(&paint, rect, heat, l.span);
    curve(&paint, rect.shrink2(vec2(0.0, 2.0)), heat, l.span, theme::KEY.gamma_multiply(0.45));
    for out in [rect.with_max_x(a), rect.with_min_x(b)] {
        paint.rect_filled(out, 0.0, theme::BACK.gamma_multiply(0.65));
    }
    let mut moved = None;
    for (i, left) in [a - GRIP, b].into_iter().enumerate() {
        let grip = Rect::from_min_size(pos2(left, all.top()), vec2(GRIP, all.height()));
        let r = ui.interact(grip.expand2(vec2(2.0, 0.0)), ui.scope_id().with(("end", i)), Sense::click_and_drag());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, if i == 0 { t!("Start") } else { t!("End") }));
        let hot = r.hovered() || r.dragged();
        if r.is_pointer_button_down_on() {
            go = None;
        }
        // from where it was taken, or it would jump to the mouse
        let id = r.id.with("from");
        if r.drag_started() {
            ui.data_mut(|d| d.insert_temp(id, if i == 0 { h.from } else { h.to }));
        }
        let by = reach::arrows(ui, &r, true, false).x as f64;
        if by != 0.0 {
            moved = Some((i, if i == 0 { h.from } else { h.to } + by * 0.1));
        }
        if let (true, Some(was)) = (r.dragged(), ui.data(|d| d.get_temp::<f64>(id))) {
            let by = r.total_drag_delta().map_or(0.0, |d| d.x) as f64;
            moved = Some((i, was + by / rect.width() as f64 * long));
        }
        r.on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal);
        paint.rect_filled(grip, theme::ROUND, if hot { theme::TEXT } else { theme::DIM });
        let c = grip.center();
        paint.vline(c.x, c.y - 5.0..=c.y + 5.0, Stroke::new(1.0, theme::BACK));
    }
    for y in [all.top() + 1.0, all.bottom() - 1.0] {
        paint.hline(a..=b, y, Stroke::new(2.0, theme::DIM));
    }
    let now = l.span.0 + l.p.fps.secs(l.at);
    paint.vline(x(now), all.y_range(), Stroke::new(2.0, theme::accent()));
    if let Some(t) = go {
        // it goes on from there when it plays
        l.wanted |= std::mem::take(&mut l.playing);
        l.at = frame(l, t).min(l.p.duration().max(1) - 1);
    }
    moved
}

/// How a clip stands on an upright canvas.
fn upright(p: &Project, c: &mut Clip, whole: bool) {
    let Some(m) = p.media_of(c).filter(|m| m.video && !c.is_globe()) else { return };
    let canvas = (p.w as f32, p.h as f32);
    let spot = Spot { name: "", hint: "", area: [0.0, 0.0, 1.0, 1.0], how: if whole { How::Fit } else { How::Fill }, lean: 0.5 };
    for (param, v) in sent(c, 0, fit(m.w as f32, m.h as f32, canvas).into(), canvas.into(), &spot) {
        *c.anim(param) = Anim { v, ..Default::default() };
    }
    if let Some(behind) = EffectKind::find("backdrop").filter(|_| whole) {
        c.add_effect(behind);
    }
}

fn put(ed: &mut Editor, (what, of, mut all, wish): (Do, Looked, Vec<Highlight>, Wish)) {
    ed.play(0.0);
    if what != Do::Apart {
        all.sort_by(|a, b| a.from.total_cmp(&b.from));
    }
    if what == Do::Mark {
        let notes = all.into_iter().map(|h| (h.clone(), why(&h))).collect::<Vec<_>>();
        let (n, here) = ed.edit().mark_highlights(of, &notes, theme::MARKERS[0]);
        return match (n, of) {
            (0, _) => ed.say("The clips have changed in the meantime, try again"),
            (_, Looked::File(m)) if !here => {
                ed.source_open(m, None);
                ed.say(tf!("Kept as parts of the file: {n}. They are in the Source panel"));
            }
            _ => ed.say(tf!("Markers put on the recording: {n}")),
        };
    }
    let tall = wish.tall && ed.p.media_looked(of).is_some_and(|m| m.video);
    let size = if tall { transport::shaped(&ed.p, 9, 16) } else { (ed.p.w, ed.p.h) };
    let same = size == (ed.p.w, ed.p.h);
    let stand = |p: &Project, c: &mut Clip| {
        if tall {
            upright(p, c, wish.whole);
        }
    };
    if what == Do::Row && (same || ed.p.end() == 0) {
        let p = ed.edit();
        if !same {
            p.set_canvas(size);
        }
        let new = p.highlights_in_a_row(of, &all, &stand);
        let Some(at) = new.iter().filter_map(|id| ed.p.clip(*id)).map(|c| c.start).min() else {
            return ed.say("The clips have changed in the meantime, try again");
        };
        ed.sel = new;
        ed.seek(at);
        return ed.say(tf!("Highlights put on the timeline: {}", all.len()));
    }
    let lines = ed.edit().highlights_apart(of, &all, what == Do::Apart, size, &stand);
    let Some(first) = lines.first().copied() else { return ed.say("The clips have changed in the meantime, try again") };
    ed.open_line(first);
    if lines.len() == 1 {
        ed.say("They are on a timeline of their own, the other one stays as it was");
    } else {
        ed.say(tf!("New timelines in the library: {}. This is the first one", lines.len()));
    }
}
