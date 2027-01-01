//! What is said on the timeline as text. Deleting words there cuts the video, see model/talk.rs. The text is laid out when
//! something changes, and only the paragraphs in sight are drawn.
mod carry;
mod tidy;

use crate::audio::level;
use crate::fetch::State as File;
use crate::model::*;
use crate::speech::{self, MODELS, Order, Progress, Voice, Who};
use crate::ui::widgets::{self, clock, icon_at, icons, main};
use crate::ui::{Editor, Msg, fetching, reach, settings, theme};
use carry::Carry;
use eframe::egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use eframe::egui::text_edit::TextEditState;
use eframe::egui::{
    self, Align, Button, Context, CursorIcon, Event, EventFilter, Galley, Key, Layout, Modifiers, Popup, Pos2, Rect, ScrollArea, Sense,
    Stroke, TextEdit, Ui, UiBuilder, pos2, vec2,
};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tidy::Tidy;

const HIDE: &str = "Hide the jumps";
const HIDE_HOW: &str = "Where words are cut out, the picture flows on instead of jumping. Cuts between different shots stay as they are";
/// room for the time above a paragraph, and between two of them
const HEAD: f32 = 18.0;
const APART: f32 = 10.0;
const SIDE: f32 = 4.0;
/// lines a little further apart than elsewhere, this is for reading
const LINE: f32 = 19.0;

#[derive(Default)]
pub struct State {
    sheet: Option<Sheet>,
    /// Two places between words, the selection is what lies between them. The second one moves with Shift.
    sel: Option<(usize, usize)>,
    /// what was cut out is not shown
    plain: bool,
    find: String,
    run: Option<Arc<Progress>>,
    /// it listens as soon as its model is here
    wanted: bool,
    /// somebody wants to listen anew, in another language for example
    again: bool,
    language: String,
    /// a word that is corrected, by its place, and what is typed
    fixing: Option<(usize, String)>,
    /// somebody wants a beep over what is chosen, or none any more
    pub beep: bool,
    /// what was corrected last: its place, how it was heard, and how it is written
    fixed: Option<(usize, String, String)>,
    /// keys that were meant for the text
    keys: Vec<(Key, Modifiers)>,
    tidy: Option<Tidy>,
    carry: Carry,
    /// the mouse has not moved since a cut, so nothing is said about what lies under it
    still: Option<Pos2>,
    /// words of somebody else that go too when the chosen ones are cut, by their place in the transcript, and for which choice
    also: (u64, Vec<usize>),
    /// this word comes into view
    reveal: Option<usize>,
    /// somebody has scrolled away while it plays, so the text does not follow
    away: bool,
    played: bool,
    /// where the text began in the last picture
    #[cfg(test)]
    top: Pos2,
}

/// The text as it is laid out.
struct Sheet {
    p: Arc<Project>,
    key: u64,
    t: Transcript,
    /// the words that are shown, by their place in the transcript
    items: Vec<usize>,
    parts: Vec<Part>,
    high: f32,
    /// the heard words of each track in time: from, to, and place among the shown ones
    lanes: Vec<Vec<(f64, f64, usize)>>,
    unheard: Vec<Voice>,
    /// the picture jumps somewhere, or would if nothing hid it
    jumps: bool,
}

struct Part {
    items: Range<usize>,
    /// where each word begins and ends, in letters
    spans: Vec<Range<usize>>,
    /// the marks of pauses in it: where they stand in letters, and which one
    pauses: Vec<(Range<usize>, usize)>,
    job: LayoutJob,
    label: String,
    y: f32,
    high: f32,
}

/// what the keyboard is on while the text is used
fn focus() -> egui::Id {
    egui::Id::unique("transcript")
}

impl State {
    /// another project is opened
    pub fn forget(&mut self) {
        self.run.iter().for_each(|r| r.stop.store(true, Ordering::Relaxed));
        *self = Default::default();
    }
    pub fn part(&self) -> Option<f32> {
        self.run.as_ref().map(|r| r.part())
    }
    fn chosen(&self) -> Range<usize> {
        self.sel.map_or(0..0, |(a, b)| a.min(b)..a.max(b))
    }
}

/// Keys that mean something in the text while it has the keyboard. They are taken away before the shortcuts see them.
pub fn keys(ed: &mut Editor, ctx: &Context) {
    if !ctx.memory(|m| m.has_focus(focus())) || ed.transcript.fixing.is_some() {
        return;
    }
    // the menu of a word is open: Delete is still meant for the word
    let menu = Popup::is_any_open(ctx);
    let st = &mut ed.transcript;
    let some = !st.chosen().is_empty();
    ctx.input_mut(|i| {
        let held = i.modifiers;
        i.events.retain(|e| {
            let (key, m) = match e {
                Event::Copy if some => (Key::C, Modifiers::COMMAND),
                Event::Cut if some => (Key::X, Modifiers::COMMAND),
                Event::Paste(text) if st.carry.holds(text) => (Key::V, Modifiers::COMMAND),
                // held down it would eat the whole text
                Event::Key { key: Key::Delete | Key::Backspace, repeat: true, .. } => return false,
                Event::Key { key, pressed: true, modifiers, .. } => (*key, *modifiers),
                _ => return true,
            };
            let mine = match key {
                Key::Delete | Key::Backspace => !m.command && !m.alt,
                _ if menu && !matches!(key, Key::C | Key::X) => false,
                Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown | Key::Home | Key::End => !m.alt,
                Key::A => m.command && !m.shift && !m.alt,
                Key::C | Key::X => matches!(e, Event::Copy | Event::Cut),
                Key::V => matches!(e, Event::Paste(_)),
                Key::Enter | Key::Escape => !m.any() && some,
                _ => false,
            };
            if mine {
                st.keys.push((key, if matches!(e, Event::Copy | Event::Cut) { held } else { m }));
            }
            !mine
        });
    });
}

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let mut st = std::mem::take(&mut ed.transcript);
    let was = ed.p.clone();
    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
    if std::mem::take(&mut st.wanted) {
        match MODELS[super::speech::model(&ed.settings.speech)].item.state() {
            File::Here if st.run.is_none() => begin(ed, &mut st),
            File::Loading(_) | File::Checking => st.wanted = true,
            _ => {}
        }
    }
    // the one before the drag that is going on, or a clip that is pulled would lay out everything anew all the time
    let p = ed.base.clone();
    refresh(ed, ui, &mut st, &p);
    let sheet = st.sheet.take().expect("it was just made");
    if let Some(prog) = st.run.clone() {
        let hint = t!("You can keep editing. The words appear here when it's done.");
        if super::speech::how_far(ui, &prog, hint) {
            prog.stop.store(true, Ordering::Relaxed);
            st.run = None;
        }
    } else if sheet.t.words.is_empty() || st.again {
        nothing(ed, ui, &mut st, &sheet);
    } else {
        text(ed, ui, &mut st, &sheet);
    }
    if std::mem::take(&mut st.beep) {
        match st.chosen() {
            r if r.is_empty() => ed.say("Select words in the transcript first"),
            r => act(ed, ui, &mut st, &sheet, Do::Beep(r.clone(), !sheet.beeped(r))),
        }
    }
    st.sheet = Some(sheet);
    st.keys.clear();
    ed.transcript = st;
    if ed.p.hide_jumps && was.hide_jumps && !Arc::ptr_eq(&was, &ed.p) {
        ed.hide_new_jumps(&was);
    }
}

/// Nothing is known yet: what this is for, and the button that listens.
fn nothing(ed: &mut Editor, ui: &mut Ui, st: &mut State, sheet: &Sheet) {
    let all = ui.available_rect_before_wrap();
    if sheet.unheard.is_empty() && !st.again {
        let silent = !ed.p.media.iter().any(|m| !m.talks.is_empty()) || ed.p.end() == 0;
        let (what, hint) = if silent {
            (t!("No speech on the timeline yet"), t!("Put a video or a recording there. Then you can cut it by deleting words"))
        } else {
            (t!("No words were recognised"), t!("Nobody seems to speak in the clips on the timeline"))
        };
        widgets::empty(ui, all, icons::TEXT_T, what, hint);
        let low = all.with_min_y((all.center().y + 50.0).min(all.bottom() - theme::BAR));
        ui.scope_builder(UiBuilder::new().max_rect(low).layout(Layout::top_down(Align::Center)), |ui| {
            st.again = !silent && ui.add(widgets::big("Recognise again")).clicked();
        });
        return;
    }
    // both parts together in the middle, or as low as the buttons need it
    let high = if st.again { 5.0 } else { 4.0 } * theme::BAR + 16.0;
    let low = all.with_min_y((all.center().y + 10.0).min(all.bottom() - high).max(all.top()));
    let above = all.with_max_y(low.top()).with_min_y((low.top() - 130.0).max(all.top()));
    let (what, hint) = if st.again {
        (t!("Recognise again"), t!("The new text replaces the old one, and the words you've corrected in it. Your cuts stay"))
    } else {
        let hint = t!("Turn what is said into text. Delete a word or a sentence there, and it's cut out of the video");
        (t!("Cut the video by its words"), hint)
    };
    widgets::empty(ui, above, icons::TEXT_T, what, hint);
    ui.scope_builder(UiBuilder::new().max_rect(low).layout(Layout::top_down(Align::Center)), |ui| {
        listen(ed, ui, st);
        if st.again && ui.add(widgets::big("Cancel")).clicked() {
            (st.again, st.wanted) = (false, false);
        }
    });
}

/// The language, and the button that listens or that gets what listens.
fn listen(ed: &mut Editor, ui: &mut Ui, st: &mut State) {
    if !speech::ready() {
        ui.label(t!("This copy of rustcut was built without speech recognition. The ones from the download page have it."));
        return;
    }
    let wide = ui.available_width().min(260.0);
    let rect = ui.allocate_exact_size(vec2(wide, theme::ROW), Sense::hover()).0;
    let was = ed.settings.speech.language.clone();
    super::speech::languages(ui, rect, &mut ed.settings.speech, &mut st.language);
    if was != ed.settings.speech.language {
        ed.save_settings();
    }
    let item = MODELS[super::speech::model(&ed.settings.speech)].item;
    if item.state() == File::Here {
        if ui.add(main("Recognise speech").min_size(vec2(wide, theme::BAR))).clicked() {
            begin(ed, st);
        }
        ui.weak(t!("Everything stays on this computer."));
    } else {
        st.wanted |= fetching::show(ed, ui, item);
        ui.weak(t!("Nothing of your video leaves this computer."));
    }
}

fn begin(ed: &mut Editor, st: &mut State) {
    let p = ed.base.clone();
    let there = |v: &Voice| p.media(v.0).is_some_and(|m| m.path.is_file());
    let voices: Vec<Voice> = speech::unheard(&p, st.again).into_iter().filter(there).collect();
    if MODELS[super::speech::model(&ed.settings.speech)].item.path().is_none() {
        return;
    }
    if voices.is_empty() {
        return ed.complain("The files on the timeline are missing");
    }
    st.again = false;
    let prog = Arc::new(Progress::default());
    st.run = Some(prog.clone());
    listen_to(ed, voices, prog.clone(), move |ed, r| {
        if ed.transcript.run.take_if(|r| Arc::ptr_eq(r, &prog)).is_none() {
            return;
        }
        match r {
            Ok(false) => ed.complain("No speech was recognised"),
            Ok(true) => {}
            Err(e) => ed.complain(e),
        }
    });
}

/// Listen to these sounds in the background and keep what is heard, unless somebody stopped it. `then` gets whether anybody spoke.
pub(super) fn listen_to(
    ed: &Editor,
    voices: Vec<Voice>,
    prog: Arc<Progress>,
    then: impl FnOnce(&mut Editor, Result<bool, String>) + Send + 'static,
) {
    let c = ed.settings.speech.clone();
    let which = super::speech::model(&c);
    let item = MODELS[which].item;
    let (p, bank) = (ed.base.clone(), ed.bank.clone());
    ed.spawn_here(move || {
        let order = |model| Order { who: Who::Tracks([0].into()), model, language: c.language, card: which == 1 };
        let r = match item.path().filter(|_| item.right()) {
            Some(path) => speech::listen_to(&p, &voices, &bank, &order(path), &prog),
            None => Err(t!("The speech recognition file was damaged and has been deleted. Download it again").into()),
        };
        Msg::Do(Box::new(move |ed| {
            let r = r.map(|mut talks| {
                let known = speech::Known::read(&ed.settings.words);
                talks.iter_mut().for_each(|t| known.fix(Arc::make_mut(&mut t.words)));
                if !prog.stop.load(Ordering::Relaxed) {
                    heard(ed, &p, &voices, &talks);
                }
                talks.iter().any(|t| !t.words.is_empty())
            });
            then(ed, r)
        }))
    });
}

/// The words are there. They belong to every state of the project, so undo never takes them away.
fn heard(ed: &mut Editor, was: &Project, voices: &[Voice], talks: &[Talk]) {
    ed.in_every_step(|p| {
        let mut p = p.clone();
        for (v, talk) in voices.iter().zip(talks) {
            let same = |m: &Media| m.id == v.0 && was.media(v.0).is_some_and(|o| o.path == m.path);
            for m in p.media.iter_mut().filter(|m| same(m)) {
                let mut talk = talk.clone();
                m.talks.iter().filter(|t| (t.sound, t.side) == (v.1, v.2)).for_each(|old| talk.hide_like(old));
                m.talks.retain(|t| (t.sound, t.side) != (v.1, v.2));
                m.talks.push(talk);
            }
        }
        Some(p)
    });
}

// the sheet

/// Lay the text out when it is another one, or has another width.
fn refresh(ed: &mut Editor, ui: &Ui, st: &mut State, p: &Arc<Project>) {
    let mut h = DefaultHasher::new();
    let wide = (ui.available_width() - 2.0 * SIDE - 10.0).max(60.0);
    (wide.to_bits(), ui.pixels_per_point().to_bits(), st.plain, crate::lang::now().code).hash(&mut h);
    let mut old = st.sheet.take();
    let same = old.as_ref().is_some_and(|s| Arc::ptr_eq(&s.p, p));
    let new = if same { None } else { Some(p.transcript()) };
    if let Some(tidy) = &mut st.tidy {
        tidy.look(ed, p, new.as_ref().unwrap_or_else(|| &old.as_ref().unwrap().t));
        tidy.version.hash(&mut h);
    }
    let key = h.finish();
    if same && old.as_ref().is_some_and(|s| s.key == key) {
        st.sheet = old;
        return;
    }
    let parts = old.as_mut().map_or(vec![], |s| std::mem::take(&mut s.parts));
    let sheet = match (new, old) {
        (None, Some(s)) => {
            // only what is marked or shown is another, the places of the selection may be too
            let sel = st.sel.map(|s2| [s2.0, s2.1].map(|i| s.items.get(i).copied()));
            let new = lay(ui, p, key, s.t, s.unheard, st, wide, parts);
            let at = |word: Option<usize>| word.map_or(new.items.len(), |w| new.items.partition_point(|i| *i < w));
            st.sel = sel.map(|[a, b]| (at(a), at(b)));
            new
        }
        (new, old) => {
            let new = lay(ui, p, key, new.unwrap_or_default(), speech::unheard(p, false), st, wide, parts);
            let kept = st.sel.zip(old).and_then(|(sel, s)| {
                let at = |i| same_place(&s.t, &s.items, &new, i);
                at(sel.0).zip(at(sel.1))
            });
            st.sel = st.carry.landed(&new).or(kept);
            new
        }
    };
    st.sheet = Some(sheet);
    let n = st.sheet.as_ref().unwrap().items.len();
    st.sel = st.sel.filter(|s| s.0.max(s.1) <= n);
    st.fixing = st.fixing.take().filter(|f| same && f.0 < n);
}

/// where a place between two words is after a change
fn same_place(t: &Transcript, items: &[usize], new: &Sheet, at: usize) -> Option<usize> {
    let Some(word) = items.get(at).map(|i| &t.words[*i]) else { return Some(new.items.len()) };
    let all = new.items.iter().enumerate().map(|(i, k)| (i, &new.t.words[*k])).filter(|w| w.1.word == word.word);
    all.min_by(|a, b| (a.1.from - word.from).abs().total_cmp(&(b.1.from - word.from).abs())).map(|w| w.0)
}

#[expect(clippy::too_many_arguments)]
fn lay(ui: &Ui, p: &Arc<Project>, key: u64, t: Transcript, unheard: Vec<Voice>, st: &State, wide: f32, old: Vec<Part>) -> Sheet {
    let known: HashMap<u64, f32> = old.iter().map(|p| (print(&p.job), p.high)).collect();
    let media: HashMap<Id, &Media> = p.media.iter().map(|m| (m.id, m)).collect();
    let many = t.words.iter().any(|w| w.track != t.words[0].track);
    let plain = TextFormat { line_height: Some(LINE), ..TextFormat::simple(theme::BODY, theme::TEXT) };
    let line = |color| Stroke::new(1.0, color);
    let (mut items, mut parts, mut lanes, mut y) = (vec![], vec![], vec![], 0.0);
    for r in &t.parts {
        let from = items.len();
        let (mut job, mut spans, mut pauses, mut count) = (LayoutJob::default(), vec![], vec![], 0);
        job.wrap.max_width = wide;
        // neighbours that look alike go in as one piece
        let (mut run, mut look) = (String::new(), plain.clone());
        let mut add = |job: &mut LayoutJob, text: &str, format: TextFormat| {
            if format != look {
                job.append(&run, 0.0, std::mem::replace(&mut look, format));
                run.clear();
            }
            run += text;
        };
        let (mut tight, mut before) = (true, (plain.background, plain.strikethrough));
        for i in r.clone() {
            let w = &t.words[i];
            let talk = media.get(&w.word.media).and_then(|m| m.talks.get(w.word.talk));
            let said = talk.and_then(|t| t.words.get(w.word.n));
            let Some(said) = said.filter(|_| w.gone.is_none() || !st.plain) else { continue };
            let mark = st.tidy.as_ref().and_then(|t| t.words.get(&i));
            let beep = st.tidy.as_ref().and_then(|t| t.beeps.get(&i));
            let hidden = talk.is_some_and(|t| t.hides(w.word.n));
            let mut format = plain.clone();
            if w.gone.is_some() {
                (format.color, format.strikethrough) = (theme::DIM, line(theme::DIM));
            } else if let Some(on) = mark {
                format.background = theme::HOVER;
                format.strikethrough = if *on { Stroke::new(1.5, theme::KEY) } else { Stroke::NONE };
            } else if hidden || beep.is_some() {
                format.background = theme::HOVER;
                format.color = if beep == Some(&true) { theme::KEY } else { theme::TEXT };
            } else if said.sure < UNCLEAR {
                format.underline = line(theme::KEY);
            }
            let sign = |c: Option<char>| c.is_some_and(crate::model::tight);
            if !tight && !(sign(run_end(&said.text, false)) && count > 0) {
                // a line goes through the space only between two words that both have it
                let same = (format.background, format.strikethrough) == before;
                add(&mut job, " ", if same { TextFormat { underline: Stroke::NONE, ..format.clone() } } else { plain.clone() });
                count += 1;
            }
            tight = sign(run_end(&said.text, true));
            before = (format.background, format.strikethrough);
            // as many letters as the word
            let text = if hidden || beep == Some(&true) { starred(&said.text) } else { said.text.clone() };
            add(&mut job, &text, format);
            let end = count + said.text.chars().count();
            spans.push(count..end);
            count = end;
            if w.gone.is_none() {
                lanes.resize(lanes.len().max(w.track + 1), vec![]);
                lanes[w.track].push((w.from, w.to, items.len()));
            }
            items.push(i);
            if let Some(&(n, secs, keep)) = st.tidy.as_ref().and_then(|t| t.after.get(&i)) {
                let mark =
                    TextFormat { background: theme::HOVER, line_height: Some(LINE), ..TextFormat::simple(theme::SMALL, theme::TEXT) };
                add(&mut job, " ", plain.clone());
                let text = match keep {
                    Some(keep) => tf!("pause {secs:.1} → {keep:.1} s"),
                    None => tf!("pause {secs:.1} s"),
                };
                let text = format!(" {text} ").replace(' ', "\u{a0}");
                let long = text.chars().count();
                add(&mut job, &text, mark);
                pauses.push((count + 1..count + 1 + long, n));
                count += 1 + long;
                tight = false;
            }
        }
        job.append(&run, 0.0, look);
        if items.len() == from {
            continue;
        }
        let first = &t.words[items[from]];
        let mut label = clock(p.fps.secs(first.from as i64));
        if many {
            label += &format!("  {}", widgets::seen(&crate::lang::given(&p.tracks[first.track].name)));
        }
        let high = known.get(&print(&job)).copied().unwrap_or_else(|| ui.painter().layout_job(job.clone()).size().y);
        parts.push(Part { items: from..items.len(), spans, pauses, job, label, y, high });
        y += HEAD + high + APART;
    }
    lanes.iter_mut().for_each(|l| l.sort_by(|a, b| a.0.total_cmp(&b.0)));
    let jumps = p.hide_jumps || !p.word_jumps().is_empty();
    Sheet { p: p.clone(), key, t, items, parts, high: y, lanes, unheard, jumps }
}

fn run_end(text: &str, last: bool) -> Option<char> {
    if last { text.chars().next_back() } else { text.chars().next() }
}
fn print(job: &LayoutJob) -> u64 {
    let mut h = DefaultHasher::new();
    job.hash(&mut h);
    h.finish()
}

impl Sheet {
    fn told(&self, item: usize) -> &Told {
        &self.t.words[self.items[item]]
    }
    fn said(&self, item: usize) -> &str {
        self.p.word(self.told(item).word).map_or("", |w| &w.text)
    }
    /// a word as others may see it
    fn shown(&self, w: WordId) -> String {
        let text = self.p.word(w).map_or("", |s| &s.text);
        if self.p.is_hidden(w) { starred(text) } else { text.into() }
    }
    /// is there a beep over all of these words that are heard
    fn beeped(&self, mut r: Range<usize>) -> bool {
        r.all(|i| self.told(i).gone.is_some() || self.p.is_hidden(self.told(i).word))
    }
    fn part_of(&self, item: usize) -> usize {
        self.parts.partition_point(|p| p.items.end <= item).min(self.parts.len().saturating_sub(1))
    }
    /// the frame a click on a word goes to
    fn frame(&self, item: usize) -> i64 {
        let w = self.told(item);
        (w.from.floor() as i64).max(self.p.clip(w.clip).filter(|_| w.gone.is_none()).map_or(0, |c| c.start))
    }
    /// where the video is cut when these words go
    fn cuts(&self, ed: &Editor, some: &[usize]) -> Vec<(i64, i64)> {
        self.t.without(&self.p, &|i| some.binary_search(&i).is_ok(), true, &|c, t| level(&self.p, &ed.bank, c, t))
    }
    /// the words that are said at a frame, one for each voice
    fn lit(&self, head: f64) -> Vec<usize> {
        let still = 0.3 * self.p.fps.f64();
        let now = |l: &Vec<(f64, f64, usize)>| {
            let i = l.partition_point(|w| w.0.floor() <= head).checked_sub(1)?;
            (head < l[i].1 + still).then_some(l[i].2)
        };
        self.lanes.iter().filter_map(now).collect()
    }
    /// all of a stretch that was cut out together
    fn stretch(&self, item: usize) -> Range<usize> {
        let of = |i: usize| (self.told(i).clip, self.told(i).gone.map(|g| g.after));
        let me = of(item);
        let a = (0..item).rev().take_while(|i| of(*i) == me).last().unwrap_or(item);
        a..(item..self.items.len()).take_while(|i| of(*i) == me).last().unwrap_or(item) + 1
    }
    fn words(&self, r: Range<usize>) -> String {
        let mut out = String::new();
        for i in r {
            let w = &self.shown(self.told(i).word);
            let both = run_end(&out, true).is_some_and(tight) || run_end(w, false).is_some_and(tight);
            out += if out.is_empty() || both { "" } else { " " };
            out += w;
        }
        out
    }
}

/// where a word stands in its paragraph
fn place(g: &Galley, part: &Part, item: usize) -> Rect {
    let at = &part.spans[item - part.items.start];
    let from = g.pos_from_cursor(CCursor { prefer_next_row: true, ..CCursor::new(at.start) });
    let to = g.pos_from_cursor(CCursor { prefer_next_row: false, ..CCursor::new(at.end) });
    let right = if to.top() == from.top() { to.left() } else { g.size().x.max(from.left()) };
    Rect::from_min_max(from.left_top(), pos2(right, from.bottom()))
}

// what one sees and does

enum Do {
    /// words by their place among the shown ones
    Cut(Range<usize>),
    Back(Range<usize>),
    /// a beep over them, or none any more
    Beep(Range<usize>, bool),
    Go(usize),
    Copy(Range<usize>),
    /// what was corrected last is always written like that
    Always,
    /// what is selected goes right before this word, or right after it
    Move(usize, bool),
    /// what was cut with Ctrl+X comes back there
    Paste(usize, bool),
    /// the picture flows on where words were cut out, or jumps
    Flow(bool),
}

fn text(ed: &mut Editor, ui: &mut Ui, st: &mut State, sheet: &Sheet) {
    match &mut st.tidy {
        Some(_) => tidy::head(ed, ui, st, sheet),
        None => head(ed, ui, st, sheet),
    }
    let foot = ui.available_height() - theme::BAR - 6.0;
    let area = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), foot.max(0.0)));
    let mut out = typed(ui, st, sheet);
    look_around(ed, ui, st, sheet);
    ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        ui.shrink_clip_rect(area);
        out = page(ed, ui, st, sheet).or(out.take());
    });
    ui.advance_cursor_after_rect(area);
    ui.add_space(2.0);
    let done = match st.tidy {
        Some(_) => tidy::foot(ed, ui, st, sheet),
        None => foot_line(ui, st, sheet),
    };
    if let Some(what) = done.or(out) {
        act(ed, ui, st, sheet, what);
    }
}

/// Whether what is chosen takes words of somebody else along. Not while the mouse is still choosing.
fn look_around(ed: &Editor, ui: &Ui, st: &mut State, sheet: &Sheet) {
    let mut h = DefaultHasher::new();
    let r = st.chosen();
    (sheet.key, Arc::as_ptr(&sheet.p), &r).hash(&mut h);
    let key = h.finish();
    if st.also.0 == key || ui.input(|i| i.pointer.any_down()) {
        return;
    }
    let found = match &st.tidy {
        Some(t) => sheet.t.others(&sheet.p, &t.cuts, &|i| t.words.get(&i) == Some(&true)),
        None => {
            let mut some: Vec<usize> = sheet.items[r].iter().copied().filter(|i| sheet.t.words[*i].gone.is_none()).collect();
            some.sort();
            sheet.t.others(&sheet.p, &sheet.cuts(ed, &some), &|i| some.binary_search(&i).is_ok())
        }
    };
    st.also = (key, found);
}

/// how many words of somebody else go too, None when there are none
fn also(n: usize) -> Option<String> {
    match n {
        0 => None,
        1 => Some(t!("and 1 of someone else").into()),
        n => Some(tf!("and {n} of someone else")),
    }
}

fn act(ed: &mut Editor, ui: &Ui, st: &mut State, sheet: &Sheet, what: Do) {
    let is = |r: &Range<usize>, gone: bool| {
        let mut all: Vec<usize> = sheet.items[r.clone()].iter().copied().filter(|i| sheet.t.words[*i].gone.is_some() == gone).collect();
        all.sort();
        all
    };
    let locked = |all: &[usize]| all.iter().all(|i| ed.p.tracks.get(sheet.t.words[*i].track).is_none_or(|t| t.lock));
    match what {
        Do::Go(i) => ed.seek(sheet.frame(i)),
        Do::Copy(r) => ui.ctx().copy_text(sheet.words(r)),
        Do::Always => {
            let Some((_, was, new)) = st.fixed.take() else { return };
            let line = format!("{was} = {new}");
            let words = &mut ed.settings.words;
            if !words.lines().any(|l| l.trim() == line) {
                *words = format!("{}\n{line}", words.trim_end()).trim_start().into();
                ed.save_settings();
            }
            let known = speech::Known::read(&line);
            let caption = |w: &str| {
                let mut one = vec![Said { text: w.into(), start: 0, end: 1, sure: 100 }];
                known.fix(&mut one);
                one.pop().map(|o| o.text).filter(|new| new != w)
            };
            let mut p = (*ed.p).clone();
            let more = p.in_all_talks(&|w| known.fix(w)) + p.in_captions(&caption);
            if more > 0 {
                // what was cut out is known by its place, and there can be fewer words now
                st.carry = Default::default();
                *ed.edit() = p;
            }
            ed.say(match more {
                0 => t!("Added to your words").to_string(),
                1 => t!("Added to your words. 1 more place was corrected").into(),
                n => tf!("Added to your words. {n} more places were corrected"),
            });
        }
        Do::Move(to, after) => carry::put(ed, st, sheet, to, after),
        Do::Paste(to, after) => carry::paste(ed, st, sheet, to, after),
        Do::Flow(on) => ed.hide_word_jumps(on),
        Do::Cut(r) => {
            let some = is(&r, false);
            if some.is_empty() {
                return;
            }
            if locked(&some) {
                return ed.say("The track is locked");
            }
            let cuts = sheet.cuts(ed, &some);
            ed.edit().cut_out(&cuts);
            Popup::close_all(ui.ctx());
            // the cursor stays before the next word, also when the text is another one
            st.sel = Some((r.end, r.end));
            st.still = ui.input(|i| i.pointer.latest_pos());
            if let Some(first) = cuts.first() {
                ed.seek(first.0);
            }
        }
        Do::Beep(r, on) => {
            let some = is(&r, false);
            if locked(&some) {
                return ed.say("The track is locked");
            }
            let some: Vec<WordId> = some.iter().map(|i| sheet.t.words[*i].word).collect();
            ed.edit().hide(&some, on);
        }
        Do::Back(r) => {
            let some = is(&r, true);
            if locked(&some) {
                return ed.say("The track is locked");
            }
            ed.edit().bring_back(&sheet.t, &|i| some.binary_search(&i).is_ok());
            ed.seek(sheet.frame(r.start));
        }
    }
}

fn head(ed: &mut Editor, ui: &mut Ui, st: &mut State, sheet: &Sheet) {
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let sign = |ui: &mut Ui, icon, on, name| {
                let (id, rect) = ui.allocate_space(vec2(28.0, theme::ROW));
                icon_at(ui, rect, id, icon, on, name)
            };
            let more = sign(ui, icons::DOTS_THREE, None, "More");
            Popup::menu(&more).show(|ui| {
                ui.set_min_width(200.0);
                if ui.button(t!("Create captions")).on_hover_text(t!("From these words, without listening again")).clicked() {
                    captions(ed, sheet);
                }
                if ui.button(t!("Find swear words")).on_hover_text(t!("Marks them, and you choose which get a beep")).clicked() {
                    (st.tidy, st.sel) = (Some(Tidy::new(true)), None);
                }
                if ui.button(t!("Recognise again")).on_hover_text(t!("When the language was the wrong one")).clicked() {
                    st.again = true;
                }
                if ui
                    .button(t!(settings::MY_WORDS))
                    .on_hover_text(t!("Names and terms that speech recognition should write rightly"))
                    .clicked()
                {
                    settings::go(ed, settings::Section::Editing, settings::MY_WORDS);
                }
                if ui.button(t!("Copy all of the text")).clicked() {
                    let all = sheet.t.parts.iter().map(|r| spoken(sheet, r.clone())).filter(|t| !t.is_empty());
                    ui.ctx().copy_text(all.collect::<Vec<_>>().join("\n\n"));
                }
            });
            let gone = sheet.t.words.iter().any(|w| w.gone.is_some());
            let eye = sign(ui, if st.plain { icons::EYE_SLASH } else { icons::EYE }, Some(!st.plain && gone), "Show what was cut out");
            if eye.on_hover_text(t!("Show words that were cut out, crossed out. Click one to bring it back")).clicked() {
                st.plain = !st.plain;
            }
            let clean = ui
                .button(crate::lang::text_in("transcript", "Clean up"))
                .on_hover_text(t!("Finds filler words, long pauses, sentences said twice and swear words"));
            if clean.clicked() {
                (st.tidy, st.sel) = (Some(Tidy::new(false)), None);
            }
            if ui.available_width() < 50.0 {
                return; // no room for the field, the buttons go first
            }
            let field = ui.add(TextEdit::singleline(&mut st.find).hint_text(t!("Search")).desired_width(ui.available_width() - 8.0));
            let next = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if field.changed() || next {
                search(ed, st, sheet, next);
            }
            if next {
                field.request_focus();
            }
        });
    });
    if !sheet.unheard.is_empty() {
        let n = sheet.unheard.len();
        ui.horizontal_wrapped(|ui| {
            ui.weak(if n == 1 { t!("1 recording has no text yet").into() } else { tf!("{n} recordings have no text yet") });
            let item = MODELS[super::speech::model(&ed.settings.speech)].item;
            if item.state() != File::Here {
                st.wanted |= fetching::show(ed, ui, item);
            } else if speech::ready() && ui.button(t!("Recognise speech")).clicked() {
                begin(ed, st);
            }
        });
    }
}

/// what is still heard of a paragraph
fn spoken(sheet: &Sheet, r: Range<usize>) -> String {
    let words = r.filter(|i| sheet.t.words[*i].gone.is_none()).map(|i| sheet.shown(sheet.t.words[i].word));
    words.collect::<Vec<_>>().join(" ")
}

fn captions(ed: &mut Editor, sheet: &Sheet) {
    let ms = |f: f64| (f * 1000.0 / sheet.p.fps.f64()).round() as i64;
    let heard = sheet.t.words.iter().filter(|w| w.gone.is_none());
    let mut words: Vec<Said> = heard
        .filter_map(|w| Some(Said { start: ms(w.from), end: ms(w.to).max(ms(w.from) + 1), ..sheet.p.word(w.word)?.clone() }))
        .collect();
    words.sort_by_key(|w| w.start);
    super::speech::write(ed, words);
}

/// The next place where the words begin with what is typed, from the selection on.
fn search(ed: &mut Editor, st: &mut State, sheet: &Sheet, next: bool) {
    let bare = |w: &str| crate::lang::low(w).chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let find: Vec<String> = st.find.split_whitespace().map(bare).filter(|w| !w.is_empty()).collect();
    let n = sheet.items.len();
    if find.is_empty() || n < find.len() {
        return;
    }
    let from = st.chosen().start + next as usize;
    let fits = |i: &usize| {
        let word = |k: usize| bare(sheet.said(i + k));
        let last = find.len() - 1;
        i + last < n && find.iter().enumerate().all(|(k, f)| if k == last { word(k).starts_with(f) } else { word(k) == *f })
    };
    if let Some(i) = (0..n).map(|i| (i + from) % n).find(fits) {
        (st.sel, st.reveal) = (Some((i, i + find.len())), Some(i));
        ed.seek(sheet.frame(i));
    }
}

/// what is selected, and what can be done with it
fn foot_line(ui: &mut Ui, st: &State, sheet: &Sheet) -> Option<Do> {
    let r = st.chosen();
    let mut out = None;
    ui.horizontal(|ui| {
        ui.set_min_height(theme::BAR);
        if r.is_empty() {
            let mut left = ui.max_rect();
            if sheet.jumps {
                let wide = widgets::toggle_room(ui, HIDE, 130.0).min(left.width());
                let side = left.with_min_x(left.right() - wide);
                left.max.x = side.left() - 8.0;
                if widgets::toggle(ui, side, icons::WAVES, HIDE, sheet.p.hide_jumps).on_hover_text(t!(HIDE_HOW)).clicked() {
                    out = Some(Do::Flow(!sheet.p.hide_jumps));
                }
            }
            let text = t!("Select words, then press Delete or drag them elsewhere");
            let whole = ui.painter().layout_no_wrap(text.into(), theme::SMALL, theme::DIM).size().x;
            // who has cut something knows how
            if !sheet.jumps || whole <= left.width() {
                widgets::elide(ui.painter(), left.left_center(), left.width(), text, theme::SMALL, theme::DIM);
            }
            return;
        }
        if let Some((_, was, new)) = st.fixed.as_ref().filter(|f| r == (f.0..f.0 + 1)) {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let always = ui.add(widgets::big("Always write it like this"));
                if always.on_hover_text(t!("Corrects it in all of the transcript and the captions, and whenever speech is recognised. Your words are in the settings")).clicked() {
                    out = Some(Do::Always);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let text = egui::RichText::new(widgets::seen(&format!("{was} → {new}")).as_ref()).color(theme::DIM);
                    ui.add(egui::Label::new(text).truncate());
                });
            });
            return;
        }
        let (gone, left): (Vec<usize>, Vec<usize>) = r.clone().partition(|i| sheet.told(*i).gone.is_some());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !left.is_empty() && ui.add(widgets::big("Cut out")).on_hover_text(t!("Closes the gap. Delete does the same")).clicked() {
                out = Some(Do::Cut(r.clone()));
            }
            if !gone.is_empty() && ui.add(widgets::big("Bring back")).clicked() {
                out = Some(Do::Back(r.clone()));
            }
            if !left.is_empty() {
                let on = !sheet.beeped(r.clone());
                let button = ui.add(widgets::big(if on { t!("Beep") } else { t!("Remove beep") }));
                if button.on_hover_text(t!("A beep instead of the word, and stars in the captions")).clicked() {
                    out = Some(Do::Beep(r.clone(), on));
                }
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let words = if r.len() == 1 { t!("1 word").into() } else { tf!("{} words", r.len()) };
                let secs: f64 = left.iter().map(|i| sheet.told(*i)).map(|w| w.to - w.from).sum::<f64>() / sheet.p.fps.f64();
                let words_of = words.clone();
                let text = if left.is_empty() { words } else { tf!("{words}, {secs:.1} s") };
                let (text, color) = also(st.also.1.len()).map_or((text, theme::DIM), |a| (format!("{words_of} {a}"), theme::BAD));
                let label = ui.add(egui::Label::new(egui::RichText::new(text).color(color)).truncate());
                if !st.also.1.is_empty() {
                    label.on_hover_text(t!("Another voice says something at the same time, crossed out in red. That goes too"));
                }
            });
        });
    });
    out
}

/// What the keys do that came since the last picture.
fn typed(ui: &Ui, st: &mut State, sheet: &Sheet) -> Option<Do> {
    let n = sheet.items.len();
    let mut out = None;
    for (key, m) in std::mem::take(&mut st.keys) {
        let r = st.chosen();
        let (from, at) = st.sel.unwrap_or((0, 0));
        let to = match key {
            Key::A => {
                st.sel = Some((0, n));
                continue;
            }
            Key::C => {
                out = Some(Do::Copy(r));
                continue;
            }
            Key::X => {
                let some = r.clone().filter(|i| sheet.told(*i).gone.is_none());
                st.carry.keep(some.map(|i| sheet.told(i).word).collect(), sheet.words(r.clone()));
                ui.ctx().copy_text(sheet.words(r.clone()));
                out = Some(Do::Cut(r));
                continue;
            }
            Key::V if n > 0 => {
                out = Some(if r.start < n { Do::Paste(r.start, false) } else { Do::Paste(n - 1, true) });
                continue;
            }
            Key::Escape => {
                st.sel = Some((at, at));
                continue;
            }
            Key::Enter => {
                fix(st, sheet, r.start);
                continue;
            }
            Key::Delete | Key::Backspace => {
                // without a selection the next word that is still there, or the one before
                let heard = |i: &usize| sheet.told(*i).gone.is_none();
                let one = if key == Key::Delete { (r.end..n).find(heard) } else { (0..r.start).rev().find(heard) };
                // nobody has clicked into the text yet: then nothing goes
                let one = one.filter(|_| st.sel.is_some());
                out = if r.is_empty() { one.map(|i| Do::Cut(i..i + 1)) } else { Some(Do::Cut(r)) };
                continue;
            }
            Key::ArrowLeft if !m.shift && !r.is_empty() => r.start,
            Key::ArrowRight if !m.shift && !r.is_empty() => r.end,
            Key::ArrowLeft => at.saturating_sub(1),
            Key::ArrowRight => (at + 1).min(n),
            Key::Home if m.command => 0,
            Key::End if m.command => n,
            Key::Home | Key::End | Key::ArrowUp | Key::ArrowDown => by_line(ui, sheet, at, key),
            _ => continue,
        };
        st.sel = Some((if m.shift { from } else { to }, to));
        st.reveal = Some(to.min(n.saturating_sub(1)));
        if !m.shift && to < n {
            out = Some(Do::Go(to));
        }
    }
    out
}

/// the place above, below, or at an end of the line
fn by_line(ui: &Ui, sheet: &Sheet, at: usize, key: Key) -> usize {
    let n = sheet.items.len();
    let k = sheet.part_of(at.min(n - 1));
    let (part, g) = (&sheet.parts[k], ui.painter().layout_job(sheet.parts[k].job.clone()));
    let here = place(&g, part, at.min(n - 1));
    let x = if at == n { here.right() } else { here.left() };
    let on = |k: usize, g: &Galley, y: f32, x: f32| {
        let part = &sheet.parts[k];
        let near = |i: &usize| {
            let r = place(g, part, *i);
            ((r.center().y - y).abs() * 1000.0 + (r.left() - x).abs()) as i64
        };
        part.items.clone().min_by_key(near).unwrap_or(at)
    };
    let row = here.height();
    match key {
        Key::Home => on(k, &g, here.center().y, 0.0),
        Key::End => on(k, &g, here.center().y, 1e6) + 1,
        Key::ArrowUp if here.top() > 1.0 => on(k, &g, here.center().y - row, x),
        Key::ArrowDown if here.bottom() < g.size().y - 1.0 => on(k, &g, here.center().y + row, x),
        Key::ArrowUp if k > 0 => {
            let g = ui.painter().layout_job(sheet.parts[k - 1].job.clone());
            on(k - 1, &g, g.size().y, x)
        }
        Key::ArrowDown if k + 1 < sheet.parts.len() => {
            let g = ui.painter().layout_job(sheet.parts[k + 1].job.clone());
            on(k + 1, &g, 0.0, x)
        }
        Key::ArrowUp => 0,
        _ => n,
    }
}

/// a word is written anew
fn fix(st: &mut State, sheet: &Sheet, item: usize) {
    if item < sheet.items.len() {
        (st.fixing, st.sel) = (Some((item, sheet.said(item).to_string())), Some((item, item + 1)));
    }
}

/// under the mouse
enum Hit {
    Word(usize),
    Pause(usize),
}

/// The paragraphs in sight, the selection, and what the mouse does with them.
fn page(ed: &mut Editor, ui: &mut Ui, st: &mut State, sheet: &Sheet) -> Option<Do> {
    let mut out = None;
    let playing = ed.rate != 0.0;
    if playing != std::mem::replace(&mut st.played, playing) {
        st.away = false;
    }
    let lit = sheet.lit(ed.head() as f64);
    let wheel = ui.rect_contains_pointer(ui.max_rect()) && ui.input(|i| i.smooth_scroll_delta().y != 0.0);
    st.away |= playing && wheel;
    ScrollArea::vertical().id_salt("page").auto_shrink(false).show_viewport(ui, |ui, view| {
        ui.set_height(sheet.high.max(view.height()));
        let (left, top, width) = (ui.max_rect().left() + SIDE, ui.max_rect().top(), ui.available_width());
        let r = ui.interact(
            Rect::from_min_size(ui.max_rect().min, vec2(width, sheet.high.max(view.height()))),
            focus(),
            Sense::click_and_drag(),
        );
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, t!("Transcript")));
        #[cfg(test)]
        (st.top = pos2(left, top));
        let body = |p: &Part| pos2(left, top + p.y + HEAD);
        let first = sheet.parts.partition_point(|p| p.y + HEAD + p.high < view.top());
        let seen: Vec<(&Part, Arc<Galley>)> = sheet.parts[first.min(sheet.parts.len())..]
            .iter()
            .take_while(|p| p.y < view.bottom())
            .map(|p| (p, ui.painter().layout_job(p.job.clone())))
            .collect();

        // a word comes into view
        let mut show = st.reveal.take().map(|i| (i, false));
        if let Some(i) = lit.first().filter(|_| playing) {
            show = Some((*i, true));
        }
        if let Some((i, calm)) = show {
            let part = &sheet.parts[sheet.part_of(i)];
            let g = ui.painter().layout_job(part.job.clone());
            let word = place(&g, part, i).translate(body(part).to_vec2());
            let inside = ui.clip_rect().shrink2(vec2(0.0, 24.0));
            let out = word.top() < inside.top() || word.bottom() > inside.bottom();
            // whoever has scrolled away is followed again once the word is back in sight
            st.away &= out;
            if out && !(calm && st.away) {
                // the text goes on by most of a page and then stands still for a while
                let at = if calm { Align::Min } else { Align::Center };
                let more = Rect::from_min_max(word.min - vec2(0.0, 40.0), word.max);
                ui.scroll_to_rect_animation(more, Some(at), egui::style::ScrollAnimation::none());
                ui.ctx().request_repaint();
            }
        }

        let hit = |pos: Pos2| -> Option<Hit> {
            let (part, g) = seen.iter().find(|(p, _)| pos.y < top + p.y + HEAD + p.high + APART)?;
            let own = pos - body(part);
            let at = g.cursor_from_pos(own).index.0;
            let over = |r: Rect| r.expand2(vec2(2.0, 0.0)).contains(own.to_pos2());
            for (r, n) in &part.pauses {
                let (a, b) = (
                    g.pos_from_cursor(CCursor { prefer_next_row: true, ..CCursor::new(r.start) }),
                    g.pos_from_cursor(CCursor { prefer_next_row: false, ..CCursor::new(r.end) }),
                );
                if over(a.union(b)) {
                    return Some(Hit::Pause(*n));
                }
            }
            let near = part.spans.partition_point(|s| s.start <= at).saturating_sub(1).min(part.items.len() - 1);
            let k = (near.saturating_sub(1)..=near).find(|k| over(place(g, part, part.items.start + k))).unwrap_or(near);
            Some(Hit::Word(part.items.start + k))
        };
        let mouse = r.interact_pointer_pos().or(r.hover_pos());
        let under = mouse.and_then(&hit);
        let shift = ui.input(|i| i.modifiers.shift);
        let extend = |st: &mut State, i: usize| {
            let from = st.sel.map_or(i, |s| s.0);
            st.sel = Some(if i >= from { (from, i + 1) } else { (from, i) });
        };
        // a quick click is pressed and let go in one picture
        if r.is_pointer_button_down_on() && ui.input(|i| i.pointer.any_pressed()) || r.clicked() || r.secondary_clicked() {
            ui.memory_mut(|m| m.request_focus(focus()));
        }
        if let Some(what) = carry::drag(ui, st, sheet, &r, &seen, &body, &hit) {
            out = Some(what);
        } else if st.carry.busy() {
        } else if let Some(Hit::Word(i)) = under {
            let gone = sheet.told(i).gone.is_some();
            let marked = st.tidy.as_ref().is_some_and(|t| t.marks(sheet.items[i]));
            let beep = st.tidy.as_ref().is_some_and(|t| t.turns_beep(sheet.items[i]));
            if r.drag_started_by(egui::PointerButton::Primary) {
                // from where it was pressed, not from where the mouse is by now
                let from = ui.input(|i| i.pointer.press_origin()).and_then(&hit);
                let from = if let Some(Hit::Word(k)) = from { k } else { i };
                if !shift || st.sel.is_none() {
                    st.sel = Some((from, from + 1));
                }
            }
            if r.dragged_by(egui::PointerButton::Primary) {
                let from = st.sel.map_or(i, |s| if s.1 > s.0 { s.0 } else { s.0 - 1 });
                st.sel = Some(if i >= from { (from, i + 1) } else { (from + 1, i) });
            } else if r.double_clicked() && !gone && !marked {
                fix(st, sheet, i);
            } else if r.clicked() && shift && st.sel.is_some() {
                extend(st, i);
            } else if r.clicked() && gone && st.tidy.is_none() {
                out = Some(Do::Back(sheet.stretch(i)));
            } else if r.clicked() && marked {
                st.tidy.as_mut().unwrap().turn_word(&sheet.t, sheet.items[i]);
            } else if r.clicked() {
                st.sel = Some((i, i + 1));
                out = Some(Do::Go(i));
            } else if r.secondary_clicked() && !st.chosen().contains(&i) {
                st.sel = Some((i, i + 1));
            }
            let doubt = sheet.p.word(sheet.told(i).word).is_some_and(|w| w.sure < UNCLEAR);
            let held = st.tidy.is_none() && st.chosen().contains(&i);
            let icon = match () {
                _ if gone || marked => CursorIcon::PointingHand,
                _ if held => CursorIcon::Grab,
                _ => CursorIcon::Text,
            };
            let hint = match () {
                _ if gone => t!("Was cut out. Click to bring it back"),
                _ if beep => t!("Click for a beep, or to leave the word"),
                _ if marked => t!("Click to keep it or to cut it out"),
                _ if sheet.beeped(i..i + 1) => t!("Nobody hears this word. Select it to remove the beep"),
                _ if doubt => t!("Not understood well. Double click to correct it"),
                _ => "",
            };
            let r = r.clone().on_hover_cursor(icon);
            if !hint.is_empty() && !r.dragged() && mouse != st.still {
                r.on_hover_text_at_pointer(hint);
            }
        } else if let Some(Hit::Pause(n)) = under {
            if r.clicked() {
                st.tidy.as_mut().into_iter().for_each(|t| t.turn_pause(&sheet.t, n));
            }
            r.clone().on_hover_cursor(CursorIcon::PointingHand).on_hover_text_at_pointer(t!("Click to keep it or to shorten it"));
        }
        if r.dragged()
            && let Some(y) = ui.input(|i| i.pointer.latest_pos()).map(|p| p.y)
        {
            let past = (y - ui.clip_rect().bottom()).max(0.0) - (ui.clip_rect().top() - y).max(0.0);
            if past != 0.0 {
                ui.scroll_with_delta(vec2(0.0, -past.clamp(-30.0, 30.0)));
                ui.ctx().request_repaint();
            }
        }
        if r.clicked_elsewhere() {
            ui.memory_mut(|m| m.surrender_focus(focus()));
        }
        let mine = ui.memory(|m| m.has_focus(focus()));
        reach::keep_arrows(&r, true, true, true);
        if mine {
            let filter = EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: false };
            ui.memory_mut(|m| m.set_focus_lock_filter(focus(), filter));
        }
        let menu = Popup::context_menu(&r).show(|ui| {
            ui.set_min_width(180.0);
            let c = st.chosen();
            let (gone, left) = (c.clone().any(|i| sheet.told(i).gone.is_some()), c.clone().any(|i| sheet.told(i).gone.is_none()));
            if ui.add_enabled(left, Button::new(t!("Cut out"))).clicked() {
                out = Some(Do::Cut(c.clone()));
            }
            let beep = !left || !sheet.beeped(c.clone());
            if ui.add_enabled(left, Button::new(if beep { t!("Beep") } else { t!("Remove beep") })).clicked() {
                out = Some(Do::Beep(c.clone(), beep));
            }
            if ui.add_enabled(gone, Button::new(t!("Bring back"))).clicked() {
                out = Some(Do::Back(c.clone()));
            }
            if ui.add_enabled(c.len() == 1, Button::new(t!("Correct the word"))).clicked() {
                fix(st, sheet, c.start);
            }
            if ui.add_enabled(!c.is_empty(), Button::new(t!("Copy"))).clicked() {
                out = Some(Do::Copy(c.clone()));
            }
            if st.carry.full()
                && !c.is_empty()
                && ui.button(t!("Paste before it")).on_hover_text(t!("What you cut out last, with its video")).clicked()
            {
                out = Some(Do::Paste(c.start, false));
            }
        });
        if menu.is_some_and(|m| m.response.clicked() || out.is_some()) {
            ui.memory_mut(|m| m.request_focus(focus()));
        }

        let sel = st.chosen();
        for (part, g) in &seen {
            let at = body(part);
            let paint = ui.painter();
            widgets::elide(paint, at - vec2(0.0, HEAD / 2.0), width - 2.0 * SIDE, &part.label, theme::SMALL, theme::DIM);
            let here = |r: &Range<usize>| r.start.max(part.items.start)..r.end.min(part.items.end);
            for i in here(&sel) {
                let mut word = place(g, part, i);
                if i + 1 < sel.end.min(part.items.end) {
                    let next = place(g, part, i + 1);
                    if next.top() == word.top() {
                        word.max.x = next.left();
                    }
                }
                paint.rect_filled(word.translate(at.to_vec2()), 0.0, if mine { theme::ON } else { theme::RAISED });
            }
            for i in lit.iter().filter(|i| part.items.contains(i)) {
                let word = place(g, part, *i).translate(at.to_vec2());
                paint.rect_filled(Rect::from_min_max(word.left_bottom() - vec2(0.0, 2.0), word.right_bottom()), 0.0, theme::accent());
                if playing && !sel.contains(i) {
                    paint.rect_filled(word, 0.0, theme::HOVER);
                    paint.rect_filled(Rect::from_min_max(word.left_bottom() - vec2(0.0, 2.0), word.right_bottom()), 0.0, theme::accent());
                }
            }
            paint.galley(at, g.clone(), theme::TEXT);
            // what somebody else says there, and goes too
            for i in part.items.clone().filter(|i| st.also.1.binary_search(&sheet.items[*i]).is_ok()) {
                let word = place(g, part, i).translate(at.to_vec2());
                paint.hline(word.x_range(), word.center().y + 1.0, Stroke::new(1.5, theme::BAD));
            }
            // the cursor between two words
            if let Some((_, c)) = st.sel.filter(|s| mine && s.0 == s.1) {
                let last = c == sheet.items.len() && part.items.end == c;
                if part.items.contains(&c) || last {
                    let word = place(g, part, c.min(sheet.items.len() - 1)).translate(at.to_vec2());
                    let x = if last { word.right() + 1.0 } else { word.left() - 1.0 };
                    paint.vline(x, word.y_range(), Stroke::new(1.5, theme::TEXT));
                }
            }
        }
        if let Some((i, _)) = st.fixing {
            fixing(ed, ui, st, sheet, i, &seen, body);
        }
    });
    if playing {
        ui.ctx().request_repaint_after(Duration::from_millis(30));
    }
    out
}

/// The field over a word that is corrected. Enter keeps it, Escape does not.
fn fixing(
    ed: &mut Editor,
    ui: &mut Ui,
    st: &mut State,
    sheet: &Sheet,
    i: usize,
    seen: &[(&Part, Arc<Galley>)],
    body: impl Fn(&Part) -> Pos2,
) {
    let Some((part, g)) = seen.iter().find(|s| s.0.items.contains(&i)) else {
        st.fixing = None;
        return;
    };
    let word = place(g, part, i).translate(body(part).to_vec2());
    let wide = (word.width() + 40.0).max(90.0);
    let left = word.left().min(ui.max_rect().right() - wide).max(ui.max_rect().left());
    let field = Rect::from_min_size(pos2(left - 4.0, word.center().y - theme::ROW / 2.0), vec2(wide, theme::ROW));
    let text = &mut st.fixing.as_mut().unwrap().1;
    let id = ui.scope_id().with("fix");
    let new = ui.memory(|m| !m.has_focus(id)) && ui.data(|d| d.get_temp::<usize>(id)) != Some(i);
    let r = ui.put(field, TextEdit::singleline(text).id(id).desired_width(wide - 8.0).background_color(theme::BACK));
    if new {
        r.request_focus();
        // what is typed takes its place
        let mut all = TextEditState::load(ui.ctx(), id).unwrap_or_default();
        all.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(sheet.said(i).chars().count()))));
        all.store(ui.ctx(), id);
        ui.data_mut(|d| d.insert_temp(id, i));
        return;
    }
    if r.lost_focus() || !r.has_focus() {
        let (_, text) = st.fixing.take().unwrap();
        ui.data_mut(|d| d.remove::<usize>(id));
        if !ui.input(|i| i.key_pressed(Key::Escape)) && text.trim() != sheet.said(i) {
            let bare = |w: &str| w.trim().trim_matches(|c: char| !c.is_alphanumeric()).to_string();
            let (was, new) = (bare(sheet.said(i)), bare(&text));
            st.fixed = (!was.is_empty() && !new.is_empty() && was != new).then_some((i, was, new));
            ed.edit().correct(sheet.told(i).word, &text);
        }
        ui.memory_mut(|m| m.request_focus(focus()));
    }
}

/// Where the first word with this text stands in the window, for tests that click on it.
#[cfg(test)]
pub fn find_word(ed: &Editor, text: &str) -> Option<Pos2> {
    let s = ed.transcript.sheet.as_ref()?;
    let item = (0..s.items.len()).find(|i| s.said(*i) == text)?;
    let part = &s.parts[s.part_of(item)];
    let g = ed.ctx.fonts_mut(|f| f.layout_job(part.job.clone()));
    Some(ed.transcript.top + vec2(0.0, part.y + HEAD) + place(&g, part, item).center().to_vec2())
}
/// Says whether the text was laid out anew since the last time.
#[cfg(test)]
pub fn layout(ed: &Editor) -> usize {
    ed.transcript.sheet.as_ref().map_or(0, |s| s.parts.as_ptr() as usize)
}
