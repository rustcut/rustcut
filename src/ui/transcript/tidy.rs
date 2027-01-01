//! "Clean up": what could go is marked in the text and counted, a click keeps it, and one button cuts all that is left.
use super::{Do, Sheet, State};
use crate::audio::level;
use crate::lang::text_in;
use crate::model::*;
use crate::ui::widgets::{self, icon_at, icons, length};
use crate::ui::{Editor, theme};
use eframe::egui::{Align, Checkbox, DragValue, Label, Layout, RichText, ScrollArea, Ui, vec2};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// a kind of thing to clean up
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Find(Why),
    Pause,
    Swear,
}
const KINDS: [(Kind, &str, &str); 5] = [
    (Kind::Find(Why::Filler), "Filler sounds", "Um, uh and the like"),
    (Kind::Find(Why::Maybe), "Words that may be fillers", "Like, you know. Only you can tell, so none is chosen until you do it"),
    (Kind::Swear, "Swear words", "They get a beep, and stars in the captions. None is chosen until you do it"),
    (Kind::Find(Why::Twice), "Said twice", "A sentence that was started again. The last time stays"),
    (Kind::Pause, "Pauses", "They get shorter and never go completely. One in which something can be heard is marked and stays"),
];

#[derive(Default)]
pub struct Tidy {
    p: Option<Arc<Project>>,
    finds: Vec<Find>,
    pauses: Vec<Pause>,
    swears: Vec<usize>,
    /// switched off as a whole, or on
    off: HashSet<Kind>,
    /// single ones that are the other way than their kind, by their first word
    turned: HashSet<(Kind, WordId)>,
    asked: Option<(f64, f64, bool)>,
    /// counts up with every change, so the text knows when to be laid out
    pub version: usize,
    /// what is marked in the text: words and whether they go, and after which word a pause stands: which, how long,
    /// and how long it will be
    pub words: HashMap<usize, bool>,
    /// words that can get a beep, and whether they do
    pub beeps: HashMap<usize, bool>,
    pub after: HashMap<usize, (usize, f64, Option<f64>)>,
    pub cuts: Vec<(i64, i64)>,
    places: usize,
}

impl Tidy {
    /// `swears`: only those are chosen
    pub fn new(swears: bool) -> Tidy {
        let off = |k: &Kind| if swears { *k != Kind::Swear } else { matches!(k, Kind::Swear | Kind::Find(Why::Maybe)) };
        Tidy { off: KINDS.iter().map(|k| k.0).filter(off).collect(), ..Default::default() }
    }
    pub fn marks(&self, word: usize) -> bool {
        self.words.contains_key(&word) || self.beeps.contains_key(&word)
    }
    /// a click on the word is about its beep, not about cutting it
    pub fn turns_beep(&self, word: usize) -> bool {
        self.beeps.contains_key(&word) && self.words.get(&word) != Some(&true)
    }
    fn goes(&self, t: &Transcript, kind: Kind, first: usize, usual: bool) -> bool {
        (!self.off.contains(&kind) && usual) != self.turned.contains(&(kind, t.words[first].word))
    }

    /// Look again when the project, a choice or a number is another one.
    pub fn look(&mut self, ed: &Editor, p: &Arc<Project>, t: &Transcript) {
        let new = self.p.as_ref().is_none_or(|o| !Arc::ptr_eq(o, p));
        let c = &ed.settings.speech;
        let voices: BTreeSet<Id> = t.words.iter().map(|w| w.clip).collect();
        // until its sound is there nobody knows how quiet a pause is
        let ready =
            voices.iter().all(|id| p.clip(*id).is_none_or(|c| p.media_of(c).is_none_or(|m| ed.bank.sound(p, m, c, false).is_some())));
        let asked = Some((c.longer, c.keep, ready));
        if !ready {
            ed.ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
        if !new && self.asked == asked {
            return;
        }
        if new {
            (self.p, self.finds, self.swears) = (Some(p.clone()), t.finds(p), t.swears(p));
        }
        self.asked = asked;
        self.version += 1;
        let near = |c: &Clip, k: f64| level(p, &ed.bank, c, k);
        (self.words, self.after) = Default::default();
        self.places = 0;
        for f in &self.finds {
            let on = self.goes(t, Kind::Find(f.why), f.words[0], !f.over);
            self.places += on as usize;
            self.words.extend(f.words.iter().map(|w| (*w, on)));
        }
        self.beeps = self.swears.iter().map(|i| (*i, self.goes(t, Kind::Swear, *i, true))).collect();
        let out: HashSet<usize> = self.words.iter().filter(|w| *w.1).map(|w| *w.0).collect();
        let is = |i: usize| out.contains(&i);
        self.pauses = t.pauses(p, &is, c.longer.max(c.keep + 0.1), &near);
        self.cuts = t.without(p, &is, false, &near);
        for (n, x) in self.pauses.iter().enumerate() {
            let on = self.goes(t, Kind::Pause, x.after, x.quiet);
            let part = t.shorten(p, x, c.keep, &near).filter(|_| on);
            self.places += part.is_some() as usize;
            self.after.insert(x.after, (n, x.secs, part.map(|_| c.keep)));
            self.cuts.extend(part);
        }
        self.cuts = in_order(std::mem::take(&mut self.cuts));
    }

    fn turn(&mut self, kind: Kind, word: WordId) {
        if !self.turned.remove(&(kind, word)) {
            self.turned.insert((kind, word));
        }
        self.asked = None;
    }
    pub fn turn_word(&mut self, t: &Transcript, word: usize) {
        if self.turns_beep(word) {
            self.turn(Kind::Swear, t.words[word].word);
        } else if let Some(f) = self.finds.iter().find(|f| f.words.contains(&word)) {
            self.turn(Kind::Find(f.why), t.words[f.words[0]].word);
        }
    }
    pub fn turn_pause(&mut self, t: &Transcript, n: usize) {
        if let Some(x) = self.pauses.get(n) {
            self.turn(Kind::Pause, t.words[x.after].word);
        }
    }
    /// how many of a kind there are, and how many of them go
    fn count(&self, kind: Kind) -> (usize, usize) {
        let all: Vec<bool> = match kind {
            Kind::Pause => self.after.values().map(|a| a.2.is_some()).collect(),
            Kind::Swear => self.beeps.values().copied().collect(),
            Kind::Find(why) => self.finds.iter().filter(|f| f.why == why).map(|f| self.words[&f.words[0]]).collect(),
        };
        (all.len(), all.iter().filter(|on| **on).count())
    }
}

/// The kinds with their numbers, instead of the search.
pub fn head(ed: &mut Editor, ui: &mut Ui, st: &mut State, sheet: &Sheet) {
    let Some(tidy) = &mut st.tidy else { return };
    let mut close = false;
    ui.horizontal(|ui| {
        ui.strong(text_in("transcript", "Clean up"));
        let saved: i64 = tidy.cuts.iter().map(|c| c.1 - c.0).sum();
        if saved > 0 {
            ui.weak(tf!("{} shorter", length(sheet.p.fps.secs(saved))));
        }
        if let Some(text) = super::also(st.also.1.len()) {
            ui.add(Label::new(RichText::new(text).color(theme::BAD)).truncate());
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (id, rect) = ui.allocate_space(vec2(28.0, theme::ROW));
            close = icon_at(ui, rect, id, icons::X, None, "Close").clicked();
        });
    });
    let was = ed.settings.speech.clone();
    if ui.available_width() < 440.0 {
        // in a low panel they scroll, or nothing would be seen of the marks in the text
        let most = (ui.available_height() - 140.0).max(2.0 * (theme::ROW + 4.0));
        ScrollArea::vertical().id_salt("kinds").max_height(most).show(ui, |ui| KINDS.iter().for_each(|k| kind(ed, ui, tidy, k)));
    } else {
        // beside each other, the text below needs the room
        let near = std::mem::replace(&mut ui.spacing_mut().item_spacing.x, 32.0);
        ui.columns(2, |ui| {
            for (i, k) in KINDS.iter().enumerate() {
                ui[i / 3].spacing_mut().item_spacing.x = near;
                kind(ed, &mut ui[i / 3], tidy, k);
            }
        });
        ui.spacing_mut().item_spacing.x = near;
    }
    let mut flow = ed.p.hide_jumps;
    if ui.checkbox(&mut flow, t!(super::HIDE)).on_hover_text(t!(super::HIDE_HOW)).changed() {
        ed.hide_word_jumps(flow);
    }
    if was != ed.settings.speech {
        ed.save_settings();
    }
    ui.add_space(4.0);
    if close {
        st.tidy = None;
    }
}

fn kind(ed: &mut Editor, ui: &mut Ui, tidy: &mut Tidy, &(kind, name, hint): &(Kind, &'static str, &'static str)) {
    let (all, on) = tidy.count(kind);
    ui.horizontal(|ui| {
        let mut ticked = on > 0;
        let r = ui.add_enabled(all > 0, Checkbox::new(&mut ticked, t!(name)).indeterminate(on > 0 && on < all)).on_hover_text(t!(hint));
        if r.changed() {
            // all of them or none, whatever was clicked before
            tidy.turned.retain(|x| x.0 != kind);
            if on > 0 {
                tidy.off.insert(kind)
            } else {
                tidy.off.remove(&kind)
            };
            tidy.asked = None;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.weak(if on == all { all.to_string() } else { tf!("{on} of {all}") });
        });
    });
    if kind == Kind::Pause {
        let c = &mut ed.settings.speech;
        ui.horizontal_wrapped(|ui| {
            ui.add_space(22.0);
            ui.label(t!("Over"));
            ui.add(DragValue::new(&mut c.longer).speed(0.01).range(0.2..=30.0).fixed_decimals(1).suffix(t!(" s")));
            ui.label(t!("become"));
            ui.add(DragValue::new(&mut c.keep).speed(0.01).range(0.1..=5.0).fixed_decimals(1).suffix(t!(" s")));
        });
    }
}

/// The way from mark to mark, and the button that does it.
pub fn foot(ed: &mut Editor, ui: &mut Ui, st: &mut State, sheet: &Sheet) -> Option<Do> {
    let tidy = st.tidy.as_ref()?;
    let (mut go, mut cut) = (None, false);
    let beeps: Vec<WordId> = tidy.beeps.iter().filter(|b| *b.1).map(|b| sheet.t.words[*b.0].word).collect();
    ui.horizontal(|ui| {
        ui.set_min_height(theme::BAR);
        let marks = !tidy.words.is_empty() || !tidy.after.is_empty() || !tidy.beeps.is_empty();
        let next = if ui.available_width() < 240.0 {
            let (id, rect) = ui.allocate_space(vec2(theme::BAR, theme::BAR));
            icon_at(ui, rect, id, icons::ARROW_DOWN, None, "Go to the next mark")
        } else {
            ui.add_enabled(marks, widgets::big("Next")).on_hover_text(t!("Go to the next mark"))
        };
        if next.clicked() {
            let marked = |i: &usize| {
                let k = sheet.items[*i];
                let begins = tidy.marks(k) && !(*i > 0 && tidy.marks(sheet.items[i - 1]));
                begins || tidy.after.contains_key(&k)
            };
            let n = sheet.items.len();
            let from = st.sel.map_or(0, |s| s.0.min(s.1) + 1);
            go = (from..n).chain(0..from.min(n)).find(marked);
        }
        let text = match (tidy.places, beeps.len()) {
            (0, 0) => t!("Nothing to cut").to_string(),
            (1, 0) => t!("Cut 1 place").into(),
            (n, 0) => tf!("Cut {n} places"),
            (0, 1) => t!("Beep 1 word").into(),
            (0, n) => tf!("Beep {n} words"),
            (n, beeps) => tf!("Cut {n} and beep {beeps}"),
        };
        let wide = vec2(ui.available_width(), theme::BAR);
        cut = ui.add_enabled(tidy.places + beeps.len() > 0, widgets::main(&text).min_size(wide).truncate()).clicked();
    });
    if cut {
        if sheet.t.words.iter().all(|w| ed.p.tracks.get(w.track).is_none_or(|t| t.lock)) {
            ed.say("The track is locked");
            return None;
        }
        if !beeps.is_empty() {
            ed.edit().hide(&beeps, true);
        }
        if let Some(first) = tidy.cuts.first() {
            ed.edit().cut_out(&tidy.cuts);
            ed.seek(first.0);
        }
        (st.tidy, st.sel) = (None, None);
        return None;
    }
    go.map(|i| {
        (st.sel, st.reveal) = (Some((i, i + 1)), Some(i));
        Do::Go(i)
    })
}
