//! Red lines under words that are in no dictionary, and what a right click on one offers. src/spell.rs knows the words.
use crate::ui::{Editor, theme};
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::text_edit::{TextEditOutput, TextEditState};
use eframe::egui::{Color32, Galley, Id, Popup, Stroke, Ui};
use std::ops::Range;
use std::sync::Arc;

/// Words with a line under them, in bytes, and its colour.
pub type Lines = Vec<(Range<usize>, Color32)>;

/// a word that somebody has clicked on with the right button, and the field it is in
#[derive(Clone)]
struct Clicked(Id, String, Range<usize>);

/// The words of a text that are wrong, together with those that have a line for another reason. Not the one that is being typed in
/// the `field`.
pub fn lines(ed: &mut Editor, field: Id, text: &str, others: Lines) -> Lines {
    if !ed.settings.check_spelling {
        return others;
    }
    let speech = &ed.settings.speech.language;
    ed.spell.languages(&ed.ctx, || vec![speech.clone()]);
    let caret = ed.ctx.memory(|m| m.has_focus(field)).then(|| TextEditState::load(&ed.ctx, field)?.cursor.char_range()).flatten();
    let caret = caret.map(|c| text.char_indices().nth(c.primary.index.0).map_or(text.len(), |c| c.0));
    let wrong = ed.spell.wrong(text, &ed.settings.words).into_iter().filter(|r| Some(r.end) != caret);
    let mut all: Lines = wrong.map(|r| (r, theme::BAD)).collect();
    let free = |o: &Range<usize>| !all.iter().any(|(r, _)| r.start < o.end && o.start < r.end);
    let rest: Lines = others.into_iter().filter(|o| free(&o.0)).collect();
    all.extend(rest);
    all.sort_by_key(|l| l.0.start);
    all
}

pub fn laid(ui: &Ui, text: &str, lines: &Lines, wide: f32) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wide;
    let plain = TextFormat::simple(theme::BODY, theme::TEXT);
    let mut at = 0;
    // while somebody types the text can be another one already
    for (r, color) in lines.iter().filter(|l| text.get(l.0.clone()).is_some()) {
        job.append(&text[at..r.start], 0.0, plain.clone());
        job.append(&text[r.clone()], 0.0, TextFormat { underline: Stroke::new(1.5, *color), ..plain.clone() });
        at = r.end;
    }
    job.append(&text[at..], 0.0, plain);
    ui.ctx().fonts_mut(|f| f.layout_job(job))
}

/// The menu of a wrong word in a field. Gives the text with another word in its place.
pub fn menu(ed: &mut Editor, ui: &Ui, field: &TextEditOutput, text: &str, lines: &Lines) -> Option<String> {
    let r = &field.response.response;
    let key = Id::unique("spelling");
    if r.secondary_clicked() {
        let at = r.interact_pointer_pos().map(|p| field.galley.cursor_from_pos(p - field.galley_pos).index.0);
        let byte = at.map(|at| text.char_indices().nth(at).map_or(text.len(), |c| c.0));
        let word = byte.and_then(|b| lines.iter().find(|l| l.1 == theme::BAD && l.0.start <= b && b <= l.0.end));
        ui.data_mut(|d| match word {
            Some((range, _)) => _ = d.insert_temp(key, Clicked(r.id, text[range.clone()].into(), range.clone())),
            None => _ = d.remove::<Clicked>(key),
        });
    }
    let Clicked(_, word, range) = ui.data(|d| d.get_temp::<Clicked>(key)).filter(|c| c.0 == r.id)?;
    // the text can have changed since
    if text.get(range.clone()) != Some(&word[..]) {
        return None;
    }
    let mut new = None;
    Popup::context_menu(r).show(|ui| {
        ui.set_min_width(160.0);
        match ed.spell.tips(&word) {
            None => _ = ui.spinner(),
            Some([]) => _ = ui.weak(t!("No suggestions")),
            Some(tips) => {
                for tip in tips {
                    if ui.button(tip).clicked() {
                        new = Some(format!("{}{tip}{}", &text[..range.start], &text[range.end..]));
                    }
                }
            }
        }
        ui.separator();
        if ui.button(t!("Add to my words")).on_hover_text(t!("Names and terms, the list is in the settings")).clicked() {
            let words = &mut ed.settings.words;
            *words = format!("{}\n{word}", words.trim_end()).trim_start().into();
            ed.save_settings();
        }
    });
    new
}
