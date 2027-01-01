//! "Captions from speech": what to ask before it listens, how far it is, and what it brings.
use crate::export::captions::Found;
use crate::fetch::State as File;
use crate::lang::text_in;
use crate::model::*;
use crate::speech::{self, LANGUAGES, MODELS, Order, Progress, Who};
use crate::ui::saved::{self, TextLook};
use crate::ui::widgets::{self, big, choice, clock, dropdown, main, under, window};
use crate::ui::workspace::Panel;
use crate::ui::{Editor, Msg, captions, fetching, speech_files, theme};
use eframe::egui::{self, AtomExt, Rect, RichText, ScrollArea, Sense, Ui, pos2, vec2};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

/// how it was used last
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub language: String,
    /// the one for all languages, although the other knows this one too
    pub all: bool,
    pub amount: Amount,
    pub how: Option<How>,
    /// cleaning up a transcript: pauses longer than so many seconds get as short as the other
    pub longer: f64,
    pub keep: f64,
}
impl Default for Choice {
    fn default() -> Self {
        Choice { language: "auto".into(), all: false, amount: Amount::Lines, how: None, longer: 1.0, keep: 0.5 }
    }
}

#[derive(Default)]
pub struct State {
    open: bool,
    /// clips somebody asked for with a right click, and whether only they are meant
    clips: BTreeSet<Id>,
    alone: bool,
    /// ticked by hand, None: as `speech::speaks` thinks
    tracks: Option<BTreeSet<usize>>,
    /// keep what was heard before
    keep: bool,
    /// it begins as soon as its model is here
    wanted: bool,
    find: String,
    run: Option<Run>,
    pub files: speech_files::State,
}

struct Run {
    prog: Arc<Progress>,
    /// the project it listens to, to notice that it became another one
    p: Arc<Project>,
    opened: usize,
}

const TITLE: &str = "Captions from speech";
const LABEL: f32 = 92.0;

/// Open the window. `alone`: for the clips that are selected, somebody clicked on one of them.
pub fn open(ed: &mut Editor, alone: bool) {
    let sounds = |id: &Id| ed.p.clip(*id).is_some_and(|c| ed.p.sounds(c));
    let clips: BTreeSet<Id> = ed.sel.iter().copied().filter(sounds).collect();
    let st = &mut ed.speech;
    if st.run.is_none() {
        (st.alone, st.clips, st.tracks, st.keep) = (alone && !clips.is_empty(), clips, None, false);
    }
    st.open = true;
}

impl State {
    pub fn is_open(&self) -> bool {
        self.open
    }
    /// another project is opened
    pub fn forget(&mut self) {
        self.run.iter().for_each(|r| r.prog.stop.store(true, Ordering::Relaxed));
        self.files.stop();
        *self = Default::default();
    }
    pub fn part(&self) -> Option<f32> {
        self.run.as_ref().map(|r| r.prog.part())
    }
}

/// a small line in the bar at the top while the window is closed
pub fn progress(ed: &mut Editor, ui: &mut Ui) {
    let captions = ed.speech.part().filter(|_| !ed.speech.open).map(|p| (p, t!("Writes captions from speech. Click to see more")));
    let words = ed.transcript.part().map(|p| (p, t!("Speech recognition for the transcript. Click to see more")));
    let files = ed.speech.files.part().map(|p| (p, t!("Speech recognition for your files. Click to see more")));
    for (i, (part, hint)) in [captions, words, files].into_iter().enumerate().filter_map(|(i, x)| Some((i, x?))) {
        if ui.add(big(&tf!("Listening {:.0}%", (part * 100.0).floor()))).on_hover_text(hint).clicked() {
            match i {
                0 => ed.speech.open = true,
                1 => ed.show_panel = Some(Panel::Transcript),
                _ => speech_files::open(ed),
            }
        }
        ui.ctx().request_repaint_after(Duration::from_millis(500));
    }
}

/// Captions out of words that are known already, in milliseconds of the timeline.
pub fn write(ed: &mut Editor, words: Vec<Said>) {
    let (p, c) = (ed.p.clone(), ed.settings.speech.clone());
    done(ed, &p, words, &c, true);
}

/// the model for a choice: the fast one, unless it does not know the language
pub fn model(c: &Choice) -> usize {
    usize::from(c.all || !MODELS[0].knows(&c.language))
}

pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    let mut st = std::mem::take(&mut ed.speech);
    if let Some(r) = st.run.take_if(|r| r.opened != ed.opened()) {
        r.prog.stop.store(true, Ordering::Relaxed);
        ed.say("Another project is open, the captions were not finished");
    }
    if std::mem::take(&mut st.wanted) {
        match MODELS[model(&ed.settings.speech)].item.state() {
            File::Here if st.run.is_none() => begin(ed, &mut st),
            File::Loading(_) | File::Checking => {
                st.wanted = true;
                ctx.request_repaint_after(Duration::from_millis(300));
            }
            _ => {}
        }
    }
    let mut open = st.open;
    window(ctx, TITLE, "speech", &mut open, 440.0, None, |ui| {
        crate::ui::tutorial::spot(ui, "speech", ui.max_rect().with_max_y(ui.max_rect().top() + 60.0));
        ui.spacing_mut().item_spacing.y = 8.0;
        if st.run.is_some() {
            running(ui, &mut st);
        } else if !speech::ready() {
            ui.label(t!("This copy of rustcut was built without speech recognition. The ones from the download page have it."));
        } else {
            ask(ed, ui, &mut st);
        }
    });
    st.open &= open;
    ed.speech = st;
    speech_files::show(ed, ctx);
}

/// a name on the left, and the room beside it
pub fn row(ui: &mut Ui, name: &str, high: f32) -> Rect {
    let rect = ui.allocate_exact_size(vec2(ui.available_width(), high), Sense::hover()).0;
    ui.painter().text(pos2(rect.left(), rect.top() + theme::ROW / 2.0), egui::Align2::LEFT_CENTER, t!(name), theme::BODY, theme::TEXT);
    rect.with_min_x(rect.left() + LABEL * crate::lang::now().room)
}

/// The list to choose a language from. Returns the name of the one that is chosen.
pub fn languages(ui: &mut Ui, rect: Rect, c: &mut Choice, find: &mut String) -> &'static str {
    let now = LANGUAGES.iter().find(|l| l.0 == c.language).map_or(ALONE, |l| l.1);
    let now = t!(now);
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        dropdown("language", rect.width(), now).show_ui(ui, |ui| {
            ui.add(egui::TextEdit::singleline(find).hint_text(t!("Search")).desired_width(f32::INFINITY));
            let low = crate::lang::low(find.trim());
            let all = [("auto", ALONE)].into_iter().chain(LANGUAGES);
            for (code, name) in all.filter(|l| crate::lang::both(l.1).contains(&low)) {
                if ui.selectable_label(c.language == code, t!(name)).clicked() {
                    (c.language, *find) = (code.into(), String::new());
                }
            }
        });
    });
    now
}

/// first in the list of languages
const ALONE: &str = "Detect automatically";

fn ask(ed: &mut Editor, ui: &mut Ui, st: &mut State) {
    let speaks = speech::speaks(&ed.p);
    let heard: Vec<usize> = (0..ed.p.tracks.len()).filter(|&i| ed.p.tracks[i].clips.iter().any(|c| ed.p.sounds(c))).collect();
    if heard.is_empty() {
        ui.label(t!("There is nothing to hear on the timeline yet. Put a video or a recording there first."));
        return;
    }
    let was = ed.settings.speech.clone();
    let c = &mut ed.settings.speech;

    let rect = row(ui, "Language", theme::ROW);
    let now = languages(ui, rect, c, &mut st.find);

    let chosen = model(c);
    for (i, m) in MODELS.iter().enumerate() {
        let knows = m.knows(&c.language);
        let state = m.item.state();
        let there = match state {
            File::Here => t!("ready").to_string(),
            _ => crate::ui::export::size_name(m.item.size),
        };
        let about = if knows { t!(m.about).to_string() } else { tf!("Does not know {now}") };
        if card(ui, text_in("speech", m.name), &about, &there, i == chosen, knows) {
            c.all = i == 1;
        }
    }

    let some = st.clips.len();
    if some > 0 {
        let rect = row(ui, "Listen to", theme::ROW);
        let name = if some == 1 { t!("The selected clip").to_string() } else { tf!("The {some} selected clips") };
        let parts = [(&name[..], "", st.alone), (t!("The timeline"), "", !st.alone)];
        if let Some(i) = choice(ui, rect, &parts) {
            st.alone = i == 0;
        }
    }
    if !st.alone {
        let ticked = st.tracks.get_or_insert(speaks);
        ticked.retain(|i| heard.contains(i));
        if heard.len() > 1 {
            let high = (heard.len().min(5) as f32) * (theme::ROW + 2.0);
            let rect = row(ui, if some > 0 { "" } else { t!("Listen to") }, high);
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                ScrollArea::vertical().id_salt("tracks").max_height(high).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.set_width(rect.width());
                    for &i in &heard {
                        let mut on = ticked.contains(&i);
                        let t = &ed.p.tracks[i];
                        let first = t.clips.iter().find(|c| ed.p.sounds(c)).map_or(String::new(), |c| ed.p.shown(c).to_string());
                        let name = widgets::seen(&format!("{}: {first}", crate::lang::given(&t.name))).into_owned();
                        ui.set_min_height(theme::ROW);
                        if ui.add(egui::Checkbox::new(&mut on, egui::Atom::from(name).atom_shrink(true))).changed() {
                            if on {
                                ticked.insert(i)
                            } else {
                                ticked.remove(&i)
                            };
                        }
                    }
                });
            });
        }
    }

    let rect = row(ui, "Show", theme::ROW);
    let parts = [
        (t!("One or two lines"), t!("As on television, for longer videos"), Amount::Lines),
        (t!("A few words"), t!("For short videos, large in the picture"), Amount::Few),
        (t!("One word"), t!("Each word alone"), Amount::One),
    ];
    if let Some(i) = choice(ui, rect, &parts.map(|p| (p.0, p.1, c.amount == p.2))) {
        c.amount = parts[i].2;
    }
    let rect = row(ui, "Spoken word", theme::ROW);
    let parts = HOWS.map(|h| (text_in("speech", h.1), h.2, c.how == h.0));
    if let Some(i) = choice(ui, rect, &parts) {
        c.how = HOWS[i].0;
    }

    if was != ed.settings.speech {
        ed.save_settings();
    }
    if !saved::all::<TextLook>(ui.ctx()).is_empty() {
        let rect = row(ui, "Style", theme::ROW);
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| captions::choose_style(ed, ui, rect.width()));
    }

    let old = heard_before(&ed.p);
    if !old.is_empty() {
        let mut replace = !st.keep;
        let text = tf!("Replace the earlier captions from speech ({})", old.iter().map(|(_, n)| n).sum::<usize>());
        ui.checkbox(&mut replace, text);
        st.keep = !replace;
    }

    ui.add_space(2.0);
    let item = MODELS[model(&ed.settings.speech)].item;
    if item.state() == File::Here {
        let some = st.alone || st.tracks.as_ref().is_some_and(|t| !t.is_empty());
        if ui.add_enabled(some, main("Write captions").min_size(vec2(ui.available_width().min(260.0), theme::BAR))).clicked() {
            begin(ed, st);
        }
        ui.weak(t!("Everything stays on this computer."));
    } else {
        st.wanted |= fetching::show(ed, ui, item);
        ui.weak(if st.wanted {
            t!("Then it starts listening by itself. You can close this window and keep editing.")
        } else {
            t!("Nothing of your video leaves this computer.")
        });
    }
}

/// what can be done with the word that is being said
pub const HOWS: [(Option<How>, &str, &str); 4] = [
    (None, "Like the rest", "Nothing changes while someone speaks"),
    (Some(How::Colour), "Colour", "In another colour"),
    (Some(How::Box), "Box", "With a box behind it"),
    (Some(How::Pop), "Pop", "Larger and in another colour"),
];
/// the colour it begins with
pub fn say(how: How) -> Say {
    Say { how, color: if how == How::Box { [208, 48, 44, 255] } else { [255, 222, 60, 255] } }
}

/// One of a few things to choose from, with a sentence about it and something small on the right.
pub fn card(ui: &mut Ui, name: &str, about: &str, right: &str, on: bool, enabled: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), if enabled { Sense::click() } else { Sense::hover() });
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, enabled, on, name));
    under(ui.painter(), rect, &r, on, theme::RAISED);
    let paint = ui.painter_at(rect.shrink2(vec2(10.0, 0.0)));
    let color = if enabled { theme::TEXT } else { theme::DIM };
    let w = paint.layout_no_wrap(right.into(), theme::SMALL, theme::DIM);
    let left = rect.left() + 10.0;
    let wide = rect.width() - 20.0;
    widgets::elide(&paint, pos2(left, rect.top() + 15.0), wide - w.size().x - 8.0, name, theme::strong(theme::BODY.size), color);
    paint.galley(pos2(rect.right() - 10.0 - w.size().x, rect.top() + 15.0 - w.size().y / 2.0), w, theme::DIM);
    widgets::elide(&paint, pos2(left, rect.top() + 34.0), wide, about, theme::SMALL, if on { theme::TEXT } else { theme::DIM });
    r.clicked()
}

fn running(ui: &mut Ui, st: &mut State) {
    let hint = t!("You can close this window and keep editing. The captions appear when it is done.");
    if let Some(r) = st.run.take_if(|r| how_far(ui, &r.prog, hint)) {
        r.prog.stop.store(true, Ordering::Relaxed);
    }
}

/// How much of the sound was listened to. True when somebody wants no more of it.
pub fn how_far(ui: &mut Ui, prog: &Progress, hint: &'static str) -> bool {
    let (part, all) = (prog.part(), prog.all.load(Ordering::Relaxed));
    ui.label(RichText::new(format!("{:.0}%", (part * 100.0).floor())).font(theme::strong(theme::BIG)));
    ui.add(egui::ProgressBar::new(part).desired_height(8.0).corner_radius(theme::ROUND).fill(theme::TEXT));
    let text = match prog.left() {
        Some(secs) => tf!("{} left", clock(secs.max(1.0))),
        None if all == 0 => t!("Preparing the sound").into(),
        None => t!("Listening").into(),
    };
    let language = prog.language.lock().unwrap().clone();
    let name = language.and_then(|c| LANGUAGES.iter().find(|l| l.0 == c)).map(|l| t!(l.1));
    ui.label(name.map_or(text.clone(), |n| tf!("{text}. It hears {n}")));
    ui.weak(t!(hint));
    ui.ctx().request_repaint_after(Duration::from_millis(250));
    ui.add(big("Cancel")).clicked()
}

/// lists that came from speech, and how many captions each has
fn heard_before(p: &Project) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = vec![];
    for t in p.tracks.iter().filter(|t| t.captions && !t.lock && t.clips.iter().any(|c| !c.said.is_empty())) {
        match out.iter_mut().find(|o| o.0 == t.name) {
            Some(o) => o.1 += t.clips.len(),
            None => out.push((t.name.clone(), t.clips.len())),
        }
    }
    out
}

fn begin(ed: &mut Editor, st: &mut State) {
    let c = ed.settings.speech.clone();
    let item = MODELS[model(&c)].item;
    let Some(path) = item.path() else { return };
    let who = if st.alone { Who::Clips(st.clips.clone()) } else { Who::Tracks(st.tracks.clone().unwrap_or_else(|| speech::speaks(&ed.p))) };
    let order = Order { who, model: path, language: c.language.clone(), card: model(&c) == 1 };
    let (prog, p, bank) = (Arc::new(Progress::default()), ed.p.clone(), ed.bank.clone());
    st.run = Some(Run { prog: prog.clone(), p: p.clone(), opened: ed.opened() });
    let keep = st.keep;
    ed.spawn_here(move || {
        let r = if item.right() {
            speech::listen(&p, &bank, &order, &prog)
        } else {
            Err(t!("The speech recognition file was damaged and has been deleted. Download it again").into())
        };
        Msg::Do(Box::new(move |ed| {
            let mine = |r: &mut Run| Arc::ptr_eq(&r.prog, &prog);
            let Some(run) = ed.speech.run.take_if(mine) else { return };
            match r {
                Ok(mut words) => {
                    speech::Known::read(&ed.settings.words).fix(&mut words);
                    done(ed, &run.p, words, &c, keep)
                }
                Err(e) => ed.complain(e),
            }
        }))
    });
}

/// what one hears of a project: did somebody cut it meanwhile?
fn sound(p: &Project) -> Vec<(i64, i64, f64, f64)> {
    let clips = p.tracks.iter().filter(|t| !t.captions).flat_map(|t| &t.clips);
    clips.filter(|c| p.sounds(c)).map(|c| (c.start, c.len, c.src_in, c.speed)).collect()
}

fn done(ed: &mut Editor, was: &Project, words: Vec<Said>, c: &Choice, keep: bool) {
    if words.is_empty() {
        return ed.complain("Nobody was heard speaking there");
    }
    let cues = captions_of(&words, c.amount, ed.p.w as f32 / ed.p.h as f32);
    let mut like = captions::like(ed, c.amount != Amount::Lines);
    if let Kind::Text(s) = &mut like.kind {
        s.say = c.how.map(|h| s.say.filter(|s| s.how == h).unwrap_or(say(h)));
    }
    let changed = sound(&ed.p) != sound(was);
    if !keep {
        let old: Vec<String> = heard_before(&ed.p).into_iter().map(|o| o.0).collect();
        if !old.is_empty() {
            ed.edit().tracks.retain(|t| !(t.captions && !t.lock && old.contains(&t.name)));
        }
    }
    captions::put(ed, captions::NAME, Found { cues, skipped: vec![], guess: None }, 0, &like);
    if changed {
        ed.captions.note(t!("You changed the video while it was listening. Captions after that point may be too early or too late"));
    }
    ed.speech.open = false;
}
