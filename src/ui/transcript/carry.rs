//! Words that go to another place in the transcript, with the mouse or with Ctrl+X and Ctrl+V. See model/rearrange.rs.
use super::*;
use eframe::egui::{LayerId, Order as Layer, Response, StrokeKind};

#[derive(Default)]
pub struct Carry {
    on: bool,
    /// what Ctrl+X took last, and as which text it went to the clipboard
    cut: Vec<WordId>,
    text: String,
    /// words that were put somewhere, to be selected there
    put: Vec<WordId>,
}

impl Carry {
    /// Is this text of the clipboard what was cut here?
    pub fn holds(&self, text: &str) -> bool {
        self.full() && self.text == text
    }
    pub fn full(&self) -> bool {
        !self.cut.is_empty()
    }
    pub fn busy(&self) -> bool {
        self.on
    }
    pub fn keep(&mut self, words: Vec<WordId>, text: String) {
        (self.cut, self.text) = (words, text);
    }
    /// where the words that were moved are in the new text
    pub fn landed(&mut self, new: &Sheet) -> Option<(usize, usize)> {
        let all = std::mem::take(&mut self.put);
        let heard = (0..new.items.len()).filter(|i| new.told(*i).gone.is_none() && all.contains(&new.told(*i).word));
        let (from, to) = heard.fold((usize::MAX, 0), |(a, b), i| (a.min(i), b.max(i + 1)));
        // what was cut out between them is among them
        (from < to).then_some((from, to))
    }
}

/// The mouse takes hold of what is selected and lets it go between two other words.
pub(super) fn drag(
    ui: &Ui,
    st: &mut State,
    sheet: &Sheet,
    r: &Response,
    seen: &[(&Part, Arc<Galley>)],
    body: &dyn Fn(&Part) -> Pos2,
    hit: &dyn Fn(Pos2) -> Option<Hit>,
) -> Option<Do> {
    let shift = ui.input(|i| i.modifiers.shift);
    if r.drag_started_by(egui::PointerButton::Primary) && !shift && st.tidy.is_none() {
        let from = ui.input(|i| i.pointer.press_origin()).and_then(hit);
        let heard = st.chosen().any(|i| sheet.told(i).gone.is_none());
        if heard && matches!(from, Some(Hit::Word(i)) if st.chosen().contains(&i)) {
            st.carry.on = true;
        }
    }
    if !st.carry.on {
        return None;
    }
    st.carry.on = r.dragged();
    let end = r.drag_stopped();
    // Escape ends it too, and egui takes that key for itself
    let mouse = ui.input(|i| i.pointer.latest_pos().filter(|_| !end || i.pointer.any_released()))?;
    ui.set_cursor_icon(CursorIcon::Grabbing);
    let word = match hit(mouse) {
        Some(Hit::Word(i)) => i,
        Some(Hit::Pause(_)) => return None,
        // below all of the text
        None => sheet.items.len() - 1,
    };
    let (part, g) = seen.iter().find(|s| s.0.items.contains(&word))?;
    let at = place(g, part, word).translate(body(part).to_vec2());
    let after = mouse.y > at.bottom() + APART || mouse.x > at.center().x;
    let to = word + after as usize;
    let chosen = st.chosen();
    let same = (chosen.start..=chosen.end).contains(&to);
    if end {
        return (!same).then_some(Do::Move(word, after));
    }
    if !same {
        let x = if after { at.right() + 1.0 } else { at.left() - 1.0 };
        ui.painter().vline(x, at.expand2(vec2(0.0, 2.0)).y_range(), Stroke::new(2.0, theme::accent()));
    }
    // the first words of it hang on the mouse
    let paint = ui.ctx().layer_painter(LayerId::new(Layer::Tooltip, r.id.with("carried")));
    let mut job = LayoutJob::simple(sheet.words(chosen), theme::SMALL, theme::TEXT, 180.0);
    job.wrap.max_rows = 2;
    let text = ui.painter().layout_job(job);
    let label = Rect::from_min_size(mouse + vec2(14.0, 14.0), text.size() + vec2(12.0, 8.0));
    paint.rect(label, theme::ROUND, theme::RAISED, Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
    paint.galley(label.min + vec2(6.0, 4.0), text, theme::TEXT);
    ui.ctx().request_repaint();
    None
}

fn go(ed: &mut Editor, st: &mut State, p: Project, words: Vec<WordId>) {
    let told = p.transcript();
    let first = told.words.iter().filter(|w| w.gone.is_none() && words.contains(&w.word)).map(|w| w.from as i64).min();
    st.sel = None;
    st.still = ed.ctx.input(|i| i.pointer.latest_pos());
    st.carry.put = words;
    *ed.edit() = p;
    first.into_iter().for_each(|f| ed.seek(f));
}

pub(super) fn put(ed: &mut Editor, st: &mut State, sheet: &Sheet, to: usize, after: bool) {
    let mut some: Vec<usize> = sheet.items[st.chosen()].to_vec();
    some.sort();
    let level = |c: &Clip, t: f64| level(&sheet.p, &ed.bank, c, t);
    let parts = sheet.t.to_move(&sheet.p, &|i| some.binary_search(&i).is_ok(), (sheet.items[to], after), &level);
    let mut p = (*sheet.p).clone();
    match parts.and_then(|parts| parts.map(|parts| p.change_places(parts)).transpose()) {
        Ok(Some(())) => {
            let words = some.iter().map(|i| &sheet.t.words[*i]).filter(|w| w.gone.is_none()).map(|w| w.word).collect();
            go(ed, st, p, words);
        }
        Ok(None) => {}
        Err(why) => ed.complain(why),
    }
}

/// The words come back where they were cut out, and go from there to the new place. That is one step.
pub(super) fn paste(ed: &mut Editor, st: &mut State, sheet: &Sheet, to: usize, after: bool) {
    let cut: std::collections::HashSet<WordId> = st.carry.cut.iter().copied().collect();
    let gone = |w: &Told| w.gone.is_some() && cut.contains(&w.word);
    if !sheet.t.words.iter().any(gone) {
        return ed.say("These words are back already. Drag them to move them again");
    }
    let mut p = (*sheet.p).clone();
    p.bring_back(&sheet.t, &|i| gone(&sheet.t.words[i]));
    let told = p.transcript();
    let was = sheet.told(to);
    let near = |w: &&(usize, &Told)| ((w.1.from - was.from).abs() * 1000.0) as i64;
    let same: Vec<(usize, &Told)> =
        told.words.iter().enumerate().filter(|(_, w)| w.word == was.word && w.gone.is_some() == was.gone.is_some()).collect();
    let chosen = |i: usize| told.words[i].gone.is_none() && cut.contains(&told.words[i].word);
    let parts = match same.iter().min_by_key(near) {
        Some((to, _)) => told.to_move(&p, &chosen, (*to, after), &|c, t| level(&p, &ed.bank, c, t)),
        None => Ok(None),
    };
    match parts.and_then(|parts| parts.map_or(Ok(()), |parts| p.change_places(parts))) {
        Ok(()) => {
            let words = st.carry.cut.clone();
            go(ed, st, p, words);
        }
        Err(why) => ed.complain(why),
    }
}
