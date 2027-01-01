//! "Text to speech": a voice of this computer reads what somebody types, or texts and captions of the timeline, and says it again
//! after they were corrected.
use crate::media::{cache_dir, probe};
use crate::model::*;
use crate::speech::LANGUAGES;
use crate::ui::inspector::row::{self, Num};
use crate::ui::inspector::text::is_emoji;
use crate::ui::speech::row as named;
use crate::ui::widgets::{self, big, choice, dropdown, elide, icon_at, icons, main, under, window};
use crate::ui::{Editor, Msg, captions, fetching, theme};
use crate::voices::{self, Voice, language_of, speakable};
use eframe::egui::{self, Align2, Rect, RichText, ScrollArea, Sense, TextEdit, Ui, pos2, vec2};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::time::Duration;

/// how it was used last
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub speed: f32,
    pub pitch: f32,
    /// the voice for each language
    pub voices: BTreeMap<String, String>,
}
impl Default for Choice {
    fn default() -> Self {
        Choice { speed: 1.0, pitch: 0.0, voices: BTreeMap::new() }
    }
}

/// what is read
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum What {
    #[default]
    Typed,
    /// the texts that are selected
    Texts,
    /// all captions of the list one sees
    Captions,
    /// the text of this voice once more
    Again(Id),
}

#[derive(Default)]
pub struct State {
    open: bool,
    what: What,
    typed: String,
    /// the text for a voice that is there, as it is being corrected
    fix: Option<(Id, String)>,
    /// None: that of the text
    language: Option<String>,
    /// None while the system is asked
    voices: Option<Arc<[Voice]>>,
    run: Option<Run>,
    /// the voice one wants to hear, and what plays of it
    wanted: Option<String>,
    playing: Option<Arc<Project>>,
}

struct Run {
    done: Arc<AtomicUsize>,
    all: usize,
    stop: Arc<AtomicBool>,
}

const TITLE: &str = "Text to speech";
const ROWS: usize = 5;

/// what a voice says when there is no text in its language to try it with
// stays English
const HELLO: [(&str, &str); 13] = [
    ("en", "Hello, this is how I sound."),
    ("ru", "Привет, вот так я звучу."),
    ("uk", "Привіт, ось так я звучу."),
    ("de", "Hallo, so klinge ich."),
    ("fr", "Bonjour, voici ma voix."),
    ("es", "Hola, así suena mi voz."),
    ("it", "Ciao, questa è la mia voce."),
    ("pl", "Cześć, tak brzmi mój głos."),
    ("pt", "Olá, é assim que eu falo."),
    ("id", "Halo, seperti inilah suara saya."),
    ("zh", "你好，这就是我的声音。"),
    ("ja", "こんにちは、私の声はこんな感じです。"),
    ("hi", "नमस्ते, मेरी आवाज़ ऐसी है।"),
];

/// Open the window, for the selected texts when there are some.
pub fn open(ed: &mut Editor) {
    let what = if texts(ed, What::Texts).is_empty() { What::Typed } else { What::Texts };
    open_for(ed, what);
}

fn open_for(ed: &mut Editor, what: What) {
    (ed.voice.open, ed.voice.what, ed.voice.language) = (true, what, None);
    // asked each time, somebody may have installed one
    ed.spawn(|| {
        let all: Arc<[Voice]> = voices::all().into();
        Msg::Do(Box::new(move |ed| ed.voice.voices = Some(all)))
    });
}

impl State {
    /// another project is opened
    pub fn forget(&mut self) {
        self.run.iter().for_each(|r| r.stop.store(true, Relaxed));
        *self = Default::default();
    }
    pub fn plays(&self) -> bool {
        self.playing.is_some()
    }
    /// the player is about to play something else
    pub fn halt(&mut self) {
        (self.wanted, self.playing) = (None, None);
    }
}

/// The clips with something to read, and what they say. A voice that is there keeps the way somebody has written the text for it.
fn texts(ed: &Editor, what: What) -> Vec<(Id, String)> {
    let p = &ed.p;
    let sel = ed.selected();
    let rows = if what == What::Captions { p.caption_rows(&captions::chosen(ed)) } else { vec![] };
    let listed = rows.into_iter().map(|(t, i)| &p.tracks[t].clips[i]);
    let chosen = p.tracks.iter().flat_map(|t| &t.clips).filter(|c| what == What::Texts && sel.contains(&c.id));
    let mut all: Vec<&Clip> = listed.chain(chosen).filter(|c| !is_emoji(c) && c.words().is_some_and(speakable)).collect();
    all.sort_by_key(|c| c.start);
    // the newest of a text comes last
    let read: HashMap<Id, &Reading> = p.media.iter().filter_map(|m| m.reading.as_deref()).filter_map(|r| Some((r.of?, r))).collect();
    let says = |c: &Clip| {
        let words = c.words().unwrap_or_default();
        read.get(&c.id).map_or(words, |r| r.for_words(words)).to_string()
    };
    all.into_iter().map(|c| (c.id, says(c))).collect()
}

/// what a voice should say now: as somebody is writing it, or as its text says since it was corrected
fn now_says(ed: &Editor, voice: &Clip) -> Option<String> {
    if let Some((_, text)) = ed.voice.fix.as_ref().filter(|f| f.0 == voice.id) {
        return Some(text.clone());
    }
    let r = ed.p.reading(voice)?;
    let words = r.of.and_then(|id| ed.p.clip(id)?.words());
    Some(words.map_or(&r.text[..], |w| r.for_words(w)).to_string())
}

fn language_name(code: &str, all: &[Voice]) -> String {
    let known = LANGUAGES.iter().find(|l| l.0 == code).map(|l| t!(l.1).to_string());
    known.or_else(|| all.iter().find(|v| v.code() == code).map(|v| v.name.clone())).unwrap_or_else(|| code.into())
}

/// The one that was used last for this language, or the first there is.
fn voice_for<'a>(all: &'a [Voice], code: &str, c: &Choice) -> Option<&'a Voice> {
    let mut fit = all.iter().filter(|v| v.code() == code);
    let last = c.voices.get(code).and_then(|id| fit.clone().find(|v| v.id == *id));
    last.or_else(|| fit.next())
}

/// what somebody has clicked, done when the window is drawn
enum Do {
    Hear(Voice, String),
    Read(Vec<(ReadAt, Reading)>),
}

pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    if !ed.voice.open {
        return;
    }
    let mut st = std::mem::take(&mut ed.voice);
    let (mut open, mut todo) = (st.open, None);
    window(ctx, TITLE, "voice", &mut open, 440.0, None, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        todo = if st.run.is_some() { running(ui, &st) } else { ask(ed, ui, &mut st) };
    });
    st.open = open;
    if !open && st.playing.is_some() {
        ed.player.pause();
        st.halt();
    }
    ed.voice = st;
    match todo {
        Some(Do::Hear(v, text)) => ed.hear_voice(v, text),
        Some(Do::Read(all)) => ed.read_texts(all),
        None => {}
    }
}

fn running(ui: &mut Ui, st: &State) -> Option<Do> {
    let r = st.run.as_ref()?;
    let done = r.done.load(Relaxed);
    ui.label(if r.all == 1 { t!("Reading the text").into() } else { tf!("Reading text {} of {}", (done + 1).min(r.all), r.all) });
    fetching::bar(ui, done as f32 / r.all as f32, ui.available_width());
    ui.ctx().request_repaint_after(Duration::from_millis(100));
    if ui.add(big("Cancel")).clicked() {
        r.stop.store(true, Relaxed);
    }
    None
}

fn ask(ed: &mut Editor, ui: &mut Ui, st: &mut State) -> Option<Do> {
    let (selected, all_captions) = (texts(ed, What::Texts).len(), texts(ed, What::Captions).len());
    if match st.what {
        What::Texts => selected == 0,
        What::Captions => all_captions == 0,
        What::Again(id) => ed.p.clip(id).is_none_or(|c| ed.p.reading(c).is_none()),
        What::Typed => false,
    } {
        st.what = What::Typed;
    }
    if !matches!(st.what, What::Again(_)) && selected + all_captions > 0 {
        let some = if selected == 1 { t!("The selected text").into() } else { tf!("{selected} selected texts") };
        let list = tf!("All captions ({all_captions})");
        let mut parts = vec![(t!("My own text"), What::Typed)];
        parts.extend((selected > 0).then_some((&some[..], What::Texts)));
        parts.extend((all_captions > 0).then_some((&list[..], What::Captions)));
        let rect = ui.allocate_exact_size(vec2(ui.available_width(), theme::ROW), Sense::hover()).0;
        if let Some(i) = choice(ui, rect, &parts.iter().map(|p| (p.0, "", p.1 == st.what)).collect::<Vec<_>>()) {
            (st.what, st.language) = (parts[i].1, None);
        }
    }

    let mut jobs: Vec<(ReadAt, String, Option<Id>)> = match st.what {
        What::Typed => vec![(ReadAt::At(ed.head()), st.typed.clone(), None)],
        What::Again(id) => {
            let c = ed.p.clip(id)?;
            vec![(ReadAt::Instead(id), now_says(ed, c)?, ed.p.reading(c)?.of)]
        }
        what => texts(ed, what).into_iter().map(|(id, text)| (ReadAt::Text(id), text, Some(id))).collect(),
    };
    if let [(at @ (ReadAt::At(_) | ReadAt::Instead(_)), text, _)] = &mut jobs[..] {
        let field = TextEdit::multiline(text).desired_width(f32::INFINITY).desired_rows(4).char_limit(READ_MOST);
        let high = 180.0;
        let r = ScrollArea::vertical()
            .id_salt("words")
            .max_height(high)
            .show(ui, |ui| ui.add(field.hint_text(t!("What should the voice say?"))));
        if r.inner.changed() {
            match at {
                ReadAt::Instead(id) => st.fix = Some((*id, text.clone())),
                _ => st.typed = text.clone(),
            }
        }
    } else {
        let first = jobs.first().map_or("", |j| &j.1).replace('\n', " ");
        let rect = ui.allocate_exact_size(vec2(ui.available_width(), theme::ROW), Sense::hover()).0;
        let line = if jobs.len() == 1 { tf!("“{first}”") } else { tf!("From “{first}”") };
        elide(ui.painter(), rect.left_center(), rect.width(), &line, theme::BODY, theme::DIM);
    }

    let Some(all) = st.voices.clone() else {
        ui.weak(t!("Asking the system for its voices"));
        return None;
    };
    if all.is_empty() {
        ui.add(egui::Label::new(no_voice(None)).wrap());
        again(ed, ui);
        return None;
    }
    let sample: String = jobs.iter().flat_map(|j| j.1.chars().chain([' '])).take(3000).collect();
    let found = language_of(&sample);
    // the one of the window when a text could be in any
    let of_text = found.unwrap_or(if speakable(&sample) { "en" } else { crate::lang::now().code });
    let mut code = st.language.clone().unwrap_or_else(|| of_text.into());
    languages(ui, st, &all, &mut code);

    let c = &mut ed.settings.voice;
    let was = c.clone();
    let mut todo = None;
    let voice = voice_for(&all, &code, c).cloned();
    if voice.is_none() {
        ui.add(egui::Label::new(no_voice(Some(&language_name(&code, &all)))).wrap());
    } else {
        let fit: Vec<&Voice> = all.iter().filter(|v| v.code() == code).collect();
        let on = voice.as_ref().map(|v| &v.id);
        ScrollArea::vertical().id_salt("voices").max_height(ROWS as f32 * 30.0).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for v in &fit {
                let sounds = st.wanted.as_ref() == Some(&v.id);
                let (picked, hear) = line(ui, v, Some(&v.id) == on, sounds, st.playing.is_none());
                if picked || hear {
                    c.voices.insert(code.clone(), v.id.clone());
                }
                if hear {
                    todo = Some(Do::Hear((*v).clone(), try_with(&jobs[0].1, found, &code, &v.name)));
                }
            }
        });
    }
    let times = Num { min: READ_PACE.0 as f64, max: READ_PACE.1 as f64, slide: (0.5, 2.0), log: true, step: 0.01, decimals: 1, unit: "×" };
    if let Some(v) = row::plain(ui, "Speed", (c.speed as f64, false), &times, 1.0) {
        c.speed = (v * 10.0).round() as f32 / 10.0;
    }
    let most = READ_TONE as f64;
    let tones = Num { min: -most, max: most, slide: (-most, most), log: false, step: 0.05, decimals: 0, unit: "" };
    if let Some(v) = row::plain(ui, "Pitch", (c.pitch as f64, false), &tones, 0.0) {
        c.pitch = v.round() as f32;
    }
    let (speed, pitch) = (c.speed, c.pitch);
    if was != *c {
        ed.save_settings();
    }

    ui.add_space(2.0);
    let name = match st.what {
        What::Again(_) => t!("Replace the voice"),
        _ if jobs.len() > 1 => t!("Add the voices"),
        _ => t!("Add the voice"),
    };
    let able = voice.is_some() && jobs.iter().any(|j| speakable(&j.1));
    let button = main(name).min_size(vec2(ui.available_width().min(260.0), theme::BAR));
    if ui.add_enabled(able, button).clicked()
        && let Some(v) = voice
    {
        let read =
            |(at, text, of)| (at, Reading { text, voice: v.id.clone(), name: v.name.clone(), speed, pitch, of, ..Default::default() });
        todo = Some(Do::Read(jobs.into_iter().map(read).collect()));
    }
    ui.weak(match st.what {
        What::Typed => t!("It goes to the playhead. Nothing leaves this computer."),
        What::Again(_) => t!("It stays in its place on the timeline."),
        _ => t!("Each one starts with its text. When it is too long for that, it plays up to a quarter faster."),
    });
    todo
}

/// The text itself when the voice knows its language, or something short to hear it with.
fn try_with(text: &str, found: Option<&str>, code: &str, name: &str) -> String {
    let own = speakable(text) && found.is_none_or(|f| f == code);
    if !own {
        return HELLO.iter().find(|h| h.0 == code).map_or(name, |h| h.1).into();
    }
    // up to the end of a word
    let short: String = text.chars().take(120).collect();
    if short.len() == text.len() { short } else { short.rsplit_once(' ').map_or(short.clone(), |s| s.0.into()) }
}

fn languages(ui: &mut Ui, st: &mut State, all: &[Voice], code: &mut String) {
    let rect = named(ui, t!("Language"), theme::ROW);
    let mut list: Vec<(String, String)> = vec![];
    for v in all {
        if !list.iter().any(|l| l.1 == v.code()) {
            list.push((language_name(v.code(), all), v.code().into()));
        }
    }
    list.sort();
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        dropdown("language", rect.width(), language_name(code, all)).show_ui(ui, |ui| {
            for (name, c) in list {
                if ui.selectable_label(*code == c, name).clicked() {
                    *code = c;
                    st.language = Some(code.clone());
                }
            }
        });
    });
}

/// A voice to choose, with a button to hear it. Gives whether it was chosen, and whether somebody wants to hear it or no more of it.
fn line(ui: &mut Ui, v: &Voice, on: bool, sounds: bool, waits: bool) -> (bool, bool) {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), theme::BAR), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, &v.name));
    let color = under(ui.painter(), rect, &r, on, theme::RAISED);
    let play = Rect::from_min_size(rect.min, vec2(30.0, rect.height()));
    let name = widgets::seen(&v.name);
    elide(ui.painter(), pos2(play.right() + 4.0, rect.center().y), rect.width() - 80.0, &name, theme::BODY, color);
    ui.painter().text(rect.right_center() - vec2(10.0, 0.0), Align2::RIGHT_CENTER, v.country(), theme::SMALL, theme::DIM);
    let sign = if sounds { icons::STOP } else { icons::PLAY };
    let hear = if sounds { tf!("Stop {}", v.name) } else { tf!("Hear {}", v.name) };
    let heard = icon_at(ui, play, r.id.with("hear"), sign, None, &hear).on_hover_text(&hear).clicked();
    if sounds && waits {
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }
    (r.clicked(), heard)
}

/// how to get one. None: there is none at all
fn no_voice(language: Option<&str>) -> String {
    let how = match () {
        _ if cfg!(windows) => t!("In the settings of Windows, open Time & language, Speech, and choose Add voices."),
        _ if cfg!(target_os = "macos") => {
            t!("In System Settings, open Accessibility, Spoken Content, and choose Manage Voices behind the system voice.")
        }
        _ => t!("Install the package espeak-ng, it has voices for more than 100 languages."),
    };
    match language {
        Some(l) => tf!("This computer has no voice for this language: {l}. {how} Then open this window again."),
        None => tf!("This computer has no voices yet. {how} Then open this window again."),
    }
}

fn again(ed: &mut Editor, ui: &mut Ui) {
    if ui.add(big("Look again")).clicked() {
        ed.spawn(|| {
            let all: Arc<[Voice]> = voices::all().into();
            Msg::Do(Box::new(move |ed| ed.voice.voices = Some(all)))
        });
    }
}

/// a file that a voice has made of this
fn made(r: &Reading, dir: &std::path::Path) -> Result<Media, String> {
    let voice = Voice { id: r.voice.clone(), name: r.name.clone(), ..Default::default() };
    let m = probe(&voices::read(&voice, &r.text, r.speed, r.pitch, dir)?)?;
    Ok(Media { name: one_line(&r.text, 60), reading: Some(Box::new(r.clone())), ..m })
}

impl Editor {
    /// Play a voice, or stop it when it plays.
    fn hear_voice(&mut self, v: Voice, text: String) {
        let on = self.voice.wanted.as_ref() == Some(&v.id);
        self.play(0.0);
        if on {
            return;
        }
        self.voice.wanted = Some(v.id.clone());
        let (c, bank, fps) = (&self.settings.voice, self.bank.clone(), self.p.fps);
        let r = Reading { text, voice: v.id.clone(), name: v.name, speed: c.speed, pitch: c.pitch, ..Default::default() };
        self.spawn(move || {
            let ready = made(&r, &cache_dir().join("voices")).and_then(|m| {
                let ready = crate::ui::library::freesound::ready(&bank, Media { id: 1, ..m.clone() }, fps);
                let _ = std::fs::remove_file(&m.path); // it is decoded, that lies in the cache
                Ok(ready?.0)
            });
            Msg::Do(Box::new(move |ed| {
                // somebody wants to hear another one since, or plays the video
                if ed.voice.wanted.as_ref() != Some(&r.voice) || ed.rate != 0.0 {
                    return;
                }
                match ready {
                    Ok(p) => {
                        ed.player.play(p.clone(), 0, 1);
                        ed.voice.playing = Some(p);
                    }
                    Err(e) => {
                        ed.voice.wanted = None;
                        ed.complain(e);
                    }
                }
            }))
        });
    }

    /// once per frame: a voice one listens to ends
    pub(super) fn voice_tick(&mut self) {
        let Some(p) = &self.voice.playing else { return };
        if self.player.frame() >= p.duration() {
            self.player.pause();
            self.voice.halt();
        }
        self.ctx.request_repaint();
    }

    /// Let voices read these in the background, and put them on the timeline when all are ready.
    fn read_texts(&mut self, mut all: Vec<(ReadAt, Reading)>) {
        if self.voice.run.is_some() {
            return;
        }
        self.play(0.0);
        for (_, r) in &mut all {
            let words = r.of.and_then(|id| self.p.clip(id)?.words()).unwrap_or_default();
            r.wrote = if words == r.text { String::new() } else { words.into() };
            r.tidy();
        }
        let (done, stop) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        self.voice.run = Some(Run { done: done.clone(), all: all.len(), stop: stop.clone() });
        let (dir, was) = (self.beside("Voices"), self.p.clone());
        self.spawn_here(move || {
            let (mut ready, mut trouble) = (vec![], None);
            for (at, r) in all.into_iter().filter(|a| speakable(&a.1.text)) {
                if stop.load(Relaxed) {
                    break;
                }
                match made(&r, &dir) {
                    Ok(m) => ready.push((at, m)),
                    Err(e) => {
                        trouble = Some(e);
                        break;
                    }
                }
                done.fetch_add(1, Relaxed);
            }
            let stopped = stop.load(Relaxed);
            if stopped {
                ready.drain(..).for_each(|(_, m)| _ = std::fs::remove_file(m.path));
            }
            Msg::Do(Box::new(move |ed| {
                ed.voice.run = None;
                trouble.into_iter().for_each(|e| ed.complain(e));
                if ready.is_empty() {
                    return;
                }
                // one may have gone on to another timeline
                ed.commit();
                ed.go_where_it_was(&was, |name| tf!("The voice is in {name}, which is open now"));
                let r = ed.edit().read_out(ready);
                (ed.voice.open, ed.voice.fix) = (false, None);
                ed.told(&r);
                if !r.clips.is_empty() {
                    ed.sel = r.clips.into_iter().collect();
                    ed.go_see(&ed.sel.clone());
                }
            }))
        });
    }

    fn told(&mut self, r: &ReadOut) {
        let all = r.clips.len();
        match (all, r.longer) {
            (0, _) => self.complain("The text is not there any more, so nothing was added"),
            (_, 0) if all > 1 => self.say(tf!("{all} voices were added")),
            (_, 0) => {}
            (1, _) => self.complain("The voice is longer than its text is shown, even a quarter faster. Shorten the text, show it longer or choose a higher speed"),
            (_, n) => self.complain(tf!(
                "{n} of {all} voices are longer than their texts are shown, even a quarter faster. Shorten those texts, show them longer or choose a higher speed"
            )),
        }
    }
}

/// In the details of a voice: what it says, to correct it and hear it again.
pub fn details(ed: &mut Editor, ui: &mut Ui, c: &Clip) {
    let Some(r) = ed.p.reading(c).cloned() else { return };
    let Some(mut text) = now_says(ed, c) else { return };
    row::group(ui, TITLE, false);
    let field =
        TextEdit::multiline(&mut text).id(ui.scope_id().with("reads")).desired_width(f32::INFINITY).desired_rows(3).char_limit(READ_MOST);
    if ui.add(field).changed() {
        ed.voice.fix = Some((c.id, text.clone()));
    }
    if text != r.text {
        ui.label(RichText::new(t!("The voice still says the old text.")).color(theme::KEY));
    }
    ui.horizontal_wrapped(|ui| {
        let busy = ed.voice.run.is_some();
        if ui.add_enabled(!busy && speakable(&text), main("Say it again")).on_hover_text(tf!("With the voice {}", r.name)).clicked() {
            ed.read_texts(vec![(ReadAt::Instead(c.id), Reading { text, ..r })]);
        }
        if ui.add_enabled(!busy, big("Another voice")).on_hover_text(t!("Its speed and pitch too")).clicked() {
            open_for(ed, What::Again(c.id));
        }
        if busy {
            ui.spinner();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::tests::{clear, dir};
    use crate::render::{Gpu, Renderer};
    use crate::voices::tests::{ID, voice};
    use std::time::Instant;

    fn editor(name: &str) -> (Editor, std::path::PathBuf) {
        let d = dir(name);
        let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
        ed.replace_project(Project::default(), Some(d.join("p.rustcut")));
        (ed, d)
    }
    fn wait(ed: &mut Editor) {
        let begin = Instant::now();
        while ed.voice.run.is_some() {
            assert!(begin.elapsed().as_secs() < 60);
            std::thread::sleep(Duration::from_millis(5));
            ed.tick();
        }
        ed.settle();
    }
    fn reading(text: &str, of: Option<Id>) -> Reading {
        Reading { text: text.into(), voice: ID.into(), name: "Test".into(), of, ..Default::default() }
    }
    fn captions(ed: &mut Editor, all: &[(i64, i64, &str)]) -> Vec<Id> {
        let cues = all.iter().map(|&(a, b, t)| Cue { start: a, end: b, text: t.into(), said: vec![] }).collect();
        ed.edit().add_captions("Captions", cues, 0, &Clip::new(0, Kind::Text(TextStyle::default()), 0, 1));
        ed.settle();
        ed.p.caption_rows("Captions").into_iter().map(|(t, i)| ed.p.tracks[t].clips[i].id).collect()
    }

    #[test]
    fn captions_are_read_and_a_corrected_one_again() {
        let (mut ed, d) = editor("readout");
        let ids = captions(&mut ed, &[(0, 2000, "ten or so."), (2000, 3000, "one too long"), (4000, 5000, "...")]);
        let all = texts(&ed, What::Captions);
        assert_eq!(all.iter().map(|t| t.0).collect::<Vec<_>>(), ids[..2], "there is nothing to read in dots");
        ed.read_texts(all.into_iter().map(|(id, text)| (ReadAt::Text(id), reading(&text, Some(id)))).collect());
        wait(&mut ed);
        let at = |ed: &Editor, id| ed.p.reads(id).map(|c| (c.start, c.len, c.speed)).unwrap();
        let (a, b) = (at(&ed, ids[0]), at(&ed, ids[1]));
        assert!(a.0 == 0 && (30..=33).contains(&a.1) && a.2 == 1.0, "{a:?}");
        assert!(b.0 == 60 && (28..=31).contains(&b.1) && (1.18..=1.25).contains(&b.2), "{b:?}");
        assert!(ed.p.media.iter().all(|m| m.path.starts_with(d.join("Voices")) && m.path.exists()));
        // a correction of the text is known to the voice, and one undo takes the new one back
        ed.edit().clip_mut(ids[0]).unwrap().write("five.".into());
        ed.settle();
        let c = ed.p.reads(ids[0]).unwrap().clone();
        let text = now_says(&ed, &c).unwrap();
        assert_eq!(text, "five.");
        let before = ed.p.clone();
        ed.read_texts(vec![(ReadAt::Instead(c.id), reading(&text, Some(ids[0])))]);
        wait(&mut ed);
        let a = at(&ed, ids[0]);
        assert!(a.0 == 0 && (15..=18).contains(&a.1), "{a:?}");
        assert_eq!((ed.steps().0.last().copied(), ed.p.media.len()), (Some("Said “five.” again"), 2));
        ed.undo();
        assert!(ed.p.tracks == before.tracks && ed.p.media == before.media);
        assert!(ed.p.media.iter().all(|m| m.path.exists()));
        // whoever writes it as it is spoken keeps that until the text changes
        let c = ed.p.reads(ids[0]).unwrap().clone();
        ed.read_texts(vec![(ReadAt::Instead(c.id), reading("faiv.", Some(ids[0])))]);
        wait(&mut ed);
        assert_eq!(texts(&ed, What::Captions)[0].1, "faiv.");
        ed.edit().clip_mut(ids[0]).unwrap().write("six.".into());
        assert_eq!(texts(&ed, What::Captions)[0].1, "six.");
        drop(ed);
        clear(&d);
    }

    #[test]
    fn what_goes_wrong_or_is_stopped_leaves_nothing_behind() {
        let (mut ed, d) = editor("readstop");
        ed.read_texts(vec![(ReadAt::At(0), reading("fail", None))]);
        wait(&mut ed);
        assert!(ed.p.media.is_empty() && ed.toasts.iter().any(|t| t.1 && t.0 == "it failed"));
        ed.read_texts((0..50).map(|n| (ReadAt::At(n), reading("some words", None))).collect());
        ed.voice.run.as_ref().unwrap().stop.store(true, Relaxed);
        wait(&mut ed);
        assert!(ed.p.media.is_empty() && !ed.can_undo());
        assert!(std::fs::read_dir(d.join("Voices")).map_or(0, |d| d.count()) == 0);
        // in another project it is not wanted
        ed.read_texts(vec![(ReadAt::At(0), reading("some words", None))]);
        ed.replace_project(Project::default(), Some(d.join("q.rustcut")));
        assert!(ed.voice.run.is_none());
        for _ in 0..100 {
            std::thread::sleep(Duration::from_millis(5));
            ed.tick();
        }
        assert!(ed.p.media.is_empty());
        drop(ed);
        clear(&d);
    }

    #[test]
    fn a_film_full_of_captions_does_not_stop_the_window() {
        let (mut ed, d) = editor("readmany");
        let all: Vec<_> = (0..2000).map(|n| (n * 2000, n * 2000 + 1500, "some words")).collect();
        let ids = captions(&mut ed, &all);
        let sound = |id: Id| Media {
            path: format!("/none/{id}.wav").into(),
            dur: 1.0,
            audio: true,
            reading: Some(Box::new(reading("some words", Some(id)))),
            ..Default::default()
        };
        let begin = Instant::now();
        for _ in 0..2 {
            let all = ids.iter().map(|&id| (ReadAt::Text(id), sound(id))).collect();
            assert_eq!(ed.edit().read_out(all).clips.len(), 2000);
        }
        println!("put 2000 voices twice in {:?}", begin.elapsed());
        assert!(begin.elapsed().as_secs() < 20 && ed.p.media.len() == 2000);
        let begin = Instant::now();
        assert_eq!(texts(&ed, What::Captions).len(), 2000);
        println!("looked at them in {:?}", begin.elapsed());
        assert!(begin.elapsed().as_secs_f64() < 1.0);
        drop(ed);
        clear(&d);
    }

    #[test]
    fn the_voice_fits_the_language() {
        let mut all = vec![voice("en-US"), voice("ru-RU"), voice("en-GB")];
        all[2].id = "british".into();
        let mut c = Choice::default();
        let id = |c: &Choice, code| voice_for(&all, code, c).map(|v| v.lang.clone());
        assert_eq!((id(&c, "en"), id(&c, "ru"), id(&c, "de")), (Some("en-US".into()), Some("ru-RU".into()), None));
        c.voices.insert("en".into(), "british".into());
        c.voices.insert("ru".into(), "gone".into());
        assert_eq!((id(&c, "en"), id(&c, "ru")), (Some("en-GB".into()), Some("ru-RU".into())));
        assert_eq!(try_with("Hello you", Some("en"), "ru", "Milena"), "Привет, вот так я звучу.");
        assert_eq!(try_with(&"word ".repeat(100), Some("en"), "en", "Zira").len(), 119);
        assert_eq!(try_with("", None, "xx", "Zira"), "Zira");
    }
}
