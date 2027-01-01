//! "Find footage by describing it", in the library in the place of the files: what was typed, and the moments that come closest to
//! it. What looks through the files is in media/find.
use crate::fetch::{self, FOOTAGE};
use crate::media::{
    FOOTAGE_RATE, Frame, Moment, Sought, footage_find, footage_fits, footage_going, footage_picture, footage_ready, footage_reel,
    footage_wanted,
};
use crate::model::*;
use crate::ui::library::{media, show_tab};
use crate::ui::widgets::{self, chip, clock, elide, ghost, grid, icon_button, icons, main, ring};
use crate::ui::workspace::Panel;
use crate::ui::{Editor, Msg, fetching, theme};
use eframe::egui::{self, Align2, Color32, Painter, Rect, RichText, Sense, TextEdit, TextureHandle, Ui, pos2, vec2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// so many pictures are made at a time, and kept
const AT_ONCE: usize = 2;
const KEPT: usize = 200;
/// While files are looked through the answer gets better, but not so often that nobody can look at it.
const AGAIN: Duration = Duration::from_secs(5);
/// what people could type, for an empty field
const IDEAS: [&str; 4] = ["Car at night", "Somebody laughing", "The sea from above", "A dog in the snow"];

#[derive(Default)]
pub struct State {
    /// it stands in the place of the files
    pub open: bool,
    words: String,
    /// this picture of a file instead of words
    like: Option<(Id, f64)>,
    answer: Answer,
    reel: Option<Reel>,
    /// sharper than those of the timeline, by file and millisecond, None while one is made
    pictures: HashMap<(PathBuf, i64), Option<TextureHandle>>,
    /// the field wants the keyboard
    focus: bool,
    /// it begins as soon as its model is here
    wanted: bool,
    paused: bool,
    /// files were handed in
    was_on: bool,
}

/// What was asked last and what came back. The library has one, the search another.
#[derive(Default)]
pub struct Answer {
    /// with how many looks there were to ask
    of: Option<(Sought, usize)>,
    busy: bool,
    when: Option<Instant>,
    pub found: Vec<Moment>,
    /// counts the answers
    pub edition: usize,
    error: Option<String>,
}

/// the card under the mouse, in motion
struct Reel {
    of: (PathBuf, f64),
    /// None until they are made
    frames: Option<Vec<TextureHandle>>,
    since: f64,
}

impl Answer {
    /// Once for each picture of the window that wants to know this. `at` is where this answer will be found then. A `calm` one is
    /// not asked again while files are looked through.
    pub fn ask(&mut self, ed: &Editor, at: fn(&mut Editor) -> Option<&mut Answer>, what: &Sought, calm: bool) {
        let looks = footage_going().looks;
        let more = || self.of.as_ref().is_none_or(|o| o.1 != looks) && self.when.is_none_or(|t| t.elapsed() > AGAIN);
        if self.busy || self.of.as_ref().is_some_and(|o| o.0 == *what) && (calm || !more()) {
            return;
        }
        (self.busy, self.when) = (true, Some(Instant::now()));
        let what = what.clone();
        ed.spawn(move || {
            let found = footage_find(&what);
            Msg::Do(Box::new(move |ed| {
                let Some(a) = at(ed) else { return };
                (a.busy, a.of, a.edition) = (false, Some((what, looks)), a.edition + 1);
                match found {
                    Ok(found) => (a.found, a.error) = (found, None),
                    Err(e) => (a.found, a.error) = (vec![], Some(e)),
                }
            }))
        });
    }
}

impl State {
    /// another project is opened
    pub fn forget(&mut self) {
        *self = State { wanted: self.wanted, paused: self.paused, was_on: self.was_on, ..Default::default() };
    }

    /// The picture of a file at this second, whole and in the middle. First one as the timeline has it, then the exact one.
    pub fn picture(&mut self, ed: &Editor, paint: &Painter, rect: Rect, m: &Media, secs: f64) {
        let of = (m.path.clone(), (secs * 1000.0) as i64);
        if let Some(Some(tex)) = self.pictures.get(&of) {
            return whole(paint, rect, tex);
        }
        still(ed, paint, rect, m, secs);
        if self.pictures.contains_key(&of) || self.pictures.values().filter(|p| p.is_none()).count() >= AT_ONCE || !ed.may_make_thumbs() {
            return;
        }
        if self.pictures.len() > KEPT {
            self.pictures.retain(|_, p| p.is_none());
        }
        self.pictures.insert(of.clone(), None);
        let m = m.clone();
        ed.spawn(move || {
            let made = footage_picture(&m, secs);
            Msg::Do(Box::new(move |ed| {
                match made {
                    Some(f) => {
                        let tex = load(&ed.ctx, &f);
                        ed.footage.pictures.insert(of, Some(tex));
                    }
                    // the small one has to do
                    None => _ = ed.footage.pictures.remove(&of),
                }
            }))
        });
    }
}

impl Editor {
    // stays English
    /// Open it, with these words or with those from before.
    pub fn find_footage(&mut self, words: Option<String>) {
        let st = &mut self.footage;
        if let Some(words) = words.filter(|w| !w.trim().is_empty()) {
            st.words = words;
        }
        (st.open, st.focus, st.like) = (true, true, None);
        show_tab(&self.ctx, "Media");
        self.show_panel = Some(Panel::Library);
    }

    /// Moments like the picture that the selected clip, or the one at the playhead, shows there.
    pub fn find_like(&mut self) {
        let head = self.head();
        let mut ids: Vec<Id> = self.sel.iter().copied().collect();
        if ids.is_empty() {
            ids = self.under_head(head);
        }
        let of = |id: &Id| {
            let c = self.p.clip(*id)?;
            let m = self.p.media_of(c).filter(|m| footage_fits(m))?;
            let k = if (c.start..c.end()).contains(&head) { head - c.start } else { c.len / 2 };
            Some((m.id, c.source_at(k as f64, self.p.fps)))
        };
        match ids.iter().find_map(of) {
            Some((m, secs)) => self.more_like(m, secs),
            None => self.say("Select a video or picture first, or move the playhead over one"),
        }
    }
    pub fn more_like(&mut self, media: Id, secs: f64) {
        self.find_footage(None);
        (self.footage.like, self.footage.focus) = (Some((media, secs)), false);
    }

    /// once per frame
    pub(super) fn footage_tick(&mut self) {
        if self.footage.wanted {
            match FOOTAGE.state() {
                fetch::State::Here => {
                    (self.footage.wanted, self.settings.footage) = (false, true);
                    // whoever waited for it wants to type now, unless he went on with something else
                    self.footage.focus = self.footage.open && self.ctx.memory(|m| m.focused().is_none());
                    self.save_settings();
                }
                fetch::State::Loading(_) | fetch::State::Checking => self.ctx.request_repaint_after(Duration::from_millis(300)),
                _ => self.footage.wanted = false,
            }
        }
        let on = self.finds_footage();
        if !on && !self.footage.was_on {
            return;
        }
        self.footage.was_on = on;
        let p = self.p.clone();
        let files: Vec<&Media> = p.media.iter().filter(|m| on && !self.is_gone(m)).collect();
        footage_wanted(&files, self.footage.paused || !self.may_make_thumbs());
    }

    /// somebody has switched it on, and all it takes is here
    pub fn finds_footage(&self) -> bool {
        self.settings.footage && footage_ready()
    }

    /// The file of a moment, None when it was taken out of the project since.
    pub fn media_of_moment(&self, f: &Moment) -> Option<&Media> {
        self.p.media.iter().find(|m| m.path == f.path)
    }
    /// Show it in the Source panel with its part marked.
    pub fn show_moment(&mut self, f: &Moment) {
        let Some((id, still)) = self.media_of_moment(f).map(|m| (m.id, m.still)) else { return };
        if still { self.source_open(id, None) } else { self.source_show(id, f.at, (f.from, f.to)) }
    }
}

enum Do {
    Show(Moment),
    Add(Moment),
    Like(Id, f64),
    /// to its next use on the timeline
    Use(i64, Id),
    /// its file in the library
    File(Id),
}

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let mut st = std::mem::take(&mut ed.footage);
    field(ed, ui, &mut st);
    ui.add_space(4.0);
    let films = ed.p.media.iter().filter(|m| footage_fits(m)).count();
    let run = if films == 0 {
        let area = ui.available_rect_before_wrap();
        widgets::empty(ui, area, icons::BINOCULARS, "Import videos or pictures first", "Then describe the moment you look for");
        None
    } else if !ed.finds_footage() {
        set_up(ed, ui, &mut st);
        None
    } else {
        progress(ui, &mut st);
        answers(ed, ui, &mut st)
    };
    ed.footage = st;
    match run {
        Some(Do::Show(f)) => ed.show_moment(&f),
        Some(Do::Add(f)) => {
            let Some(id) = ed.media_of_moment(&f).map(|m| m.id) else { return };
            let head = ed.head();
            if let Some((kind, c)) = ed.edit().clip_of_part(id, f.from, f.to, Take::Both, head) {
                media::add_clip(ed, kind, c);
            }
        }
        Some(Do::Like(m, secs)) => ed.more_like(m, secs),
        Some(Do::Use(at, id)) => {
            ed.sel = [id].into();
            ed.seek(at);
        }
        Some(Do::File(id)) => (ed.footage.open, ed.lit) = (false, Some(id)),
        None => {}
    }
}

fn field(ed: &mut Editor, ui: &mut Ui, st: &mut State) {
    ui.horizontal(|ui| {
        if icon_button(ui, icons::ARROW_LEFT, None, "Back to the files").on_hover_text(t!("Back to the files")).clicked() {
            st.open = false;
        }
        let wide = ui.available_width() - 4.0;
        if let Some((id, secs)) = st.like {
            let (rect, _) = ui.allocate_exact_size(vec2(wide - 30.0, theme::ROW), Sense::hover());
            let pic = Rect::from_min_size(rect.min, vec2(43.0, rect.height()));
            if let Some(m) = ed.p.media(id) {
                still(ed, ui.painter(), pic, m, secs);
            }
            elide(
                ui.painter(),
                pic.right_center() + vec2(8.0, 0.0),
                rect.width() - 52.0,
                t!("Like this picture"),
                theme::BODY,
                theme::TEXT,
            );
            if icon_button(ui, icons::X, None, "Describe something instead").on_hover_text(t!("Describe something instead")).clicked() {
                (st.like, st.focus) = (None, true);
            }
            return;
        }
        let r = ui.add(TextEdit::singleline(&mut st.words).hint_text(t!("Describe what you look for")).desired_width(wide));
        if std::mem::take(&mut st.focus) {
            r.request_focus();
        }
    });
}

/// what it is, what it costs, and the button for it
fn set_up(ed: &mut Editor, ui: &mut Ui, st: &mut State) {
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.add_space(8.0);
        ui.label(RichText::new(t!("Find moments by what is seen in them")).font(theme::strong(theme::TITLE)));
        ui.label(t!("Type “car at night”, in your language, and the moments that come closest to it are shown."));
        ui.label(t!(
            "For this your videos and pictures are looked through once, in the background: an hour of video in five to ten minutes on a laptop. It pauses while something plays or is exported."
        ));
        ui.label(t!("Nothing of your footage leaves this computer."));
        if FOOTAGE.state() != fetch::State::Here {
            st.wanted |= fetching::show(ed, ui, FOOTAGE);
        } else if !footage_ready() {
            ui.label(RichText::new(t!("The part of rustcut that finds footage does not work here")).color(theme::KEY));
        } else if ui.add(main("Look through the files").min_size(vec2(ui.available_width().min(260.0), theme::BAR))).clicked() {
            st.wanted = true;
        }
    });
}

/// how far it is, nothing once all is done
fn progress(ui: &mut Ui, st: &mut State) {
    let g = footage_going();
    if g.done + g.failed.len() < g.files {
        ui.ctx().request_repaint_after(Duration::from_millis(500));
        ui.horizontal(|ui| {
            let (sign, hint) = if st.paused {
                (icons::PLAY, t!("Go on looking through the files"))
            } else {
                (icons::PAUSE, t!("Pause looking through the files"))
            };
            if icon_button(ui, sign, None, hint).on_hover_text(hint).clicked() {
                st.paused = !st.paused;
            }
            let (n, all) = (g.done + 1, g.files);
            let text = match g.left {
                _ if st.paused => tf!("Paused at file {n} of {all}"),
                _ if g.resting => tf!("File {n} of {all}, waits until the computer is free"),
                Some(left) => tf!("Looking through file {n} of {all}, {} left", clock(left)),
                None => tf!("Looking through file {n} of {all}"),
            };
            let rect = ui.available_rect_before_wrap();
            let line = Rect::from_min_size(rect.min, vec2(rect.width() - 4.0, theme::BAR));
            ui.allocate_rect(line, Sense::hover()).on_hover_text(t!("What is done can be found already. You can go on working meanwhile"));
            elide(ui.painter(), line.left_center() - vec2(0.0, 3.0), line.width(), &text, theme::SMALL, theme::DIM);
            let bar = Rect::from_min_size(pos2(line.left(), line.bottom() - 6.0), vec2(line.width(), 2.0));
            ui.painter().rect_filled(bar, 0.0, theme::RAISED);
            ui.painter().rect_filled(bar.with_max_x(bar.left() + bar.width() * g.part), 0.0, theme::DIM);
        });
        ui.add_space(4.0);
    }
    if !g.failed.is_empty() {
        let mut names = g.failed.iter().take(3).map(|n| widgets::seen(n)).collect::<Vec<_>>().join(", ");
        names += if g.failed.len() > 3 { ", …" } else { "" };
        ui.label(RichText::new(tf!("Could not be read: {names}")).color(theme::KEY).font(theme::SMALL));
    }
}

fn answers(ed: &mut Editor, ui: &mut Ui, st: &mut State) -> Option<Do> {
    let like = st.like.and_then(|(id, secs)| Some(Sought::Like(Box::new(ed.p.media(id)?.clone()), secs)));
    let words = st.words.trim();
    let what = like.or((!words.is_empty() && st.like.is_none()).then(|| Sought::Words(words.into())));
    let Some(what) = what else {
        ui.add_space(4.0);
        ui.weak(t!("For example"));
        for idea in IDEAS {
            if ui.button(t!(idea)).clicked() {
                st.words = t!(idea).to_string();
            }
        }
        return None;
    };
    let over = ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| ui.available_rect_before_wrap().contains(p));
    st.answer.ask(ed, |ed| Some(&mut ed.footage.answer), &what, over);
    let a = &st.answer;
    if let Some(e) = &a.error {
        ui.label(RichText::new(e).color(theme::KEY));
        return None;
    }
    let found: Vec<(Moment, Media)> = a.found.iter().filter_map(|f| Some((f.clone(), ed.media_of_moment(f)?.clone()))).collect();
    if found.is_empty() {
        if a.of.is_some() && !a.busy {
            let area = ui.available_rect_before_wrap();
            widgets::empty(ui, area, icons::BINOCULARS, "Nothing has been looked through yet", "The first moments show up here soon");
        }
        return None;
    }
    ui.label(RichText::new(t!("The closest there is")).font(theme::SMALL).color(theme::DIM))
        .on_hover_text(t!("The best comes first. When nothing in your files fits, this still shows what comes closest to it"));
    ui.add_space(2.0);
    let (mut run, mut moving) = (None, false);
    grid(ui, found.len(), 112.0, |w| (w * 9.0 / 16.0).round() + 34.0, &mut |ui, i, rect| {
        let (f, m) = &found[i];
        run = card(ed, ui, st, f, m, rect, &mut moving).or(run.take());
    });
    if !moving {
        st.reel = None;
    }
    run
}

fn card(ed: &mut Editor, ui: &mut Ui, st: &mut State, f: &Moment, m: &Media, rect: Rect, moving: &mut bool) -> Option<Do> {
    let id = ui.scope_id().with(("moment", m.id, (f.at * 1000.0) as i64));
    let r = ui.interact(rect, id, Sense::click_and_drag());
    let time = if m.still { t!("Picture").to_string() } else { clock(f.from) };
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}, {time}", m.shown())));
    let pic = Rect::from_min_size(rect.min, vec2(rect.width(), rect.height() - 34.0));
    let paint = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let over = r.contains_pointer();
    st.picture(ed, &paint, pic, m, f.at);
    if over && !m.still && !r.dragged() {
        *moving = true;
        play(ed, ui, &paint, st, f, m, pic);
    }
    if over {
        ring(&paint, pic, false);
    }
    elide(&paint, pos2(pic.left(), pic.bottom() + 10.0), rect.width(), &m.shown(), theme::BODY, theme::TEXT);
    let y = pic.bottom() + 25.0;
    paint.text(pos2(pic.left(), y), Align2::LEFT_CENTER, time, theme::SMALL, theme::DIM);
    if !m.still {
        paint.text(pos2(pic.right(), y), Align2::RIGHT_CENTER, widgets::length(f.to - f.from), theme::SMALL, theme::DIM);
    }
    let mut run = None;
    let plus = Rect::from_min_size(pic.max - vec2(26.0, 26.0), vec2(22.0, 22.0));
    if over && chip(ui, &paint, plus, id.with("add"), icons::PLUS).on_hover_text(t!("Add at the playhead")).clicked() {
        run = Some(Do::Add(f.clone()));
    }
    if r.drag_started()
        && let Some(clip) = (*ed.p).clone().clip_of_part(m.id, f.from, f.to, Take::Both, 0)
    {
        r.dnd_set_drag_payload::<(TrackKind, Clip)>(clip);
    }
    if let Some(at) = ui.ctx().pointer_latest_pos().filter(|_| r.dragged()) {
        ghost(ui.ctx(), at, &m.shown(), |paint, r| still(ed, paint, r, m, f.at));
    }
    if r.clicked() {
        run = Some(Do::Show(f.clone()));
    }
    r.context_menu(|ui| {
        let n = ((f.at + 0.001) * m.own_rate(ed.p.fps).f64()).floor() as i64;
        let (uses, head) = (ed.p.uses_of(m.id, n), ed.head());
        let next = uses.iter().find(|u| u.0 > head).or(uses.first()).copied();
        for (name, what) in [
            (t!("Open in Source"), Some(Do::Show(f.clone()))),
            (t!("Add to timeline"), Some(Do::Add(f.clone()))),
            (t!("More like this"), Some(Do::Like(m.id, f.at))),
            (t!("Next use on the timeline"), next.map(|(at, id)| Do::Use(at, id))),
            (t!("Show the file in the library"), Some(Do::File(m.id))),
        ] {
            if ui.add_enabled(what.is_some(), egui::Button::new(name)).clicked() {
                run = what;
                ui.close();
            }
        }
    });
    run
}

/// a picture of a file, whole and in the middle
fn still(ed: &Editor, paint: &Painter, rect: Rect, m: &Media, secs: f64) {
    paint.rect_filled(rect, theme::ROUND, theme::BACK);
    let Some(s) = ed.strip_of(m) else { return };
    let k = (rect.width() / s.aspect).min(rect.height());
    let (tex, uv) = ed.picture_of(m, secs, 0.01, rect.width()).unwrap_or((s.tex.id(), s.uv(secs)));
    paint.image(tex, Rect::from_center_size(rect.center(), vec2(k * s.aspect, k)), uv, Color32::WHITE);
}

fn load(ctx: &egui::Context, f: &Frame) -> TextureHandle {
    let image = egui::ColorImage::from_rgba_unmultiplied([f.w as usize, f.h as usize], &f.data);
    ctx.load_texture("moment", image, Default::default())
}
fn whole(paint: &Painter, rect: Rect, tex: &TextureHandle) {
    let k = (rect.size() / tex.resolution_vec2()).min_elem();
    let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    paint.rect_filled(rect, theme::ROUND, theme::BACK);
    paint.image(tex.id(), Rect::from_center_size(rect.center(), tex.resolution_vec2() * k), all, Color32::WHITE);
}

/// The moment moves under the mouse, as soon as its pictures are there.
fn play(ed: &Editor, ui: &Ui, paint: &Painter, st: &mut State, f: &Moment, m: &Media, rect: Rect) {
    let (of, now) = ((f.path.clone(), f.at), ui.input(|i| i.time));
    if st.reel.as_ref().is_none_or(|r| r.of != of) {
        st.reel = Some(Reel { of: of.clone(), frames: None, since: now });
        let (f, m) = (f.clone(), m.clone());
        ed.spawn(move || {
            let frames = footage_reel(&m, &f);
            Msg::Do(Box::new(move |ed| {
                let (ctx, now) = (ed.ctx.clone(), ed.ctx.input(|i| i.time));
                let Some(r) = ed.footage.reel.as_mut().filter(|r| r.of == of) else { return };
                (r.frames, r.since) = (Some(frames.iter().map(|f| load(&ctx, f)).collect()), now);
            }))
        });
    }
    let Some(r) = &st.reel else { return };
    let Some(frames) = r.frames.as_ref().filter(|f| !f.is_empty()) else { return };
    whole(paint, rect, &frames[((now - r.since) * FOOTAGE_RATE as f64) as usize % frames.len()]);
    ui.ctx().request_repaint_after(Duration::from_secs_f64(1.0 / FOOTAGE_RATE as f64));
}

#[cfg(test)]
impl Editor {
    /// names of the files that were found, the best first
    pub fn footage_files(&self) -> Vec<String> {
        self.footage.answer.found.iter().filter_map(|f| Some(self.media_of_moment(f)?.name.clone())).collect()
    }
}
