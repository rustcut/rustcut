//! The words somebody has selected in a text. Font, size and colour are meant for them, so they stay chosen when the mouse goes
//! from the text to a button, which takes the keys from the field.
use crate::model::*;
use crate::render::Caret;
use crate::ui::Editor;
use eframe::egui::text_edit::TextEditState;
use eframe::egui::{self, Context, Event, Key};
use std::ops::Range;

#[derive(Default)]
pub struct Picked {
    /// in which clip, which bytes, and of what text
    now: Option<(Id, Range<usize>, String)>,
    /// Texts and their parts from before each change by hand. A field takes back only the letters.
    before: Vec<(Id, String, Vec<TextPart>)>,
    places: Option<(TextStyle, Vec<Caret>)>,
}

const REMEMBERED: usize = 300;

impl Picked {
    /// True when something was chosen.
    pub fn forget(&mut self) -> bool {
        self.now.take().is_some()
    }
}

/// The place of the selection of a field in its text, in bytes, and where its cursor is.
fn selected(ctx: &Context, field: egui::Id, text: &str) -> Option<(Range<usize>, usize)> {
    let range = TextEditState::load(ctx, field)?.cursor.char_range()?;
    let byte = |c: egui::text::CCursor| text.char_indices().nth(c.index.0).map_or(text.len(), |c| c.0);
    let (from, to) = (byte(range.secondary), byte(range.primary));
    Some((from.min(to)..from.max(to), to))
}

/// Called for every field that shows the words of a clip: what is selected there is chosen. All of it is the same as nothing.
pub fn see(ed: &mut Editor, ctx: &Context, field: egui::Id, clip: Id, text: &str) {
    if ctx.memory(|m| m.has_focus(field))
        && let Some((at, _)) = selected(ctx, field, text)
    {
        ed.picked.now = (!at.is_empty() && at != (0..text.len())).then(|| (clip, at, text.into()));
    }
}

/// The chosen words of the clip that is selected.
pub fn now(ed: &mut Editor) -> Option<(Id, Range<usize>)> {
    let fits =
        |n: &(Id, Range<usize>, String)| ed.sel.len() == 1 && ed.sel.contains(&n.0) && ed.p.clip(n.0).and_then(|c| c.words()) == Some(&n.2);
    ed.picked.now = ed.picked.now.take().filter(fits);
    ed.picked.now.as_ref().map(|n| (n.0, n.1.clone()))
}

/// Somebody has typed into a field with the words of a clip.
pub fn typed(ed: &mut Editor, ctx: &Context, field: egui::Id, clip: Id, new: String) {
    let cursor = selected(ctx, field, &new).map(|s| s.1);
    let takes_back = |e: &Event| matches!(e, Event::Key { key: Key::Z | Key::Y, pressed: true, modifiers, .. } if modifiers.command);
    let back = ctx.input(|i| i.events.iter().any(takes_back));
    let mut before = std::mem::take(&mut ed.picked.before);
    if let Some(Clip { kind: Kind::Text(s), .. }) = ed.edit().clip_mut(clip) {
        let was = (clip, s.text.clone(), s.parts.clone());
        s.write_at(new, cursor);
        if let Some(old) = before.iter().rfind(|b| back && (b.0, &b.1) == (clip, &s.text)) {
            s.parts = old.2.clone();
        }
        before.push(was);
        before.drain(..before.len().saturating_sub(REMEMBERED));
    }
    ed.picked.before = before;
}

/// Where the cursor can stand in this clip.
pub fn places(ed: &mut Editor, clip: Id) -> Vec<Caret> {
    let p = crate::ui::preview::typing::written(ed);
    let Some((c, Kind::Text(s))) = p.clip(clip).map(|c| (c, &c.kind)) else { return vec![] };
    if ed.picked.places.as_ref().is_none_or(|k| k.0 != *s) {
        ed.picked.places = Some((s.clone(), ed.renderer.places(&p, c)));
    }
    ed.picked.places.as_ref().map_or(vec![], |k| k.1.clone())
}
