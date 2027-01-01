mod behind;

use super::row::{self, GAP, Row, changed, color, group, line, reset, take};
use super::{Sel, space};
use crate::model::*;
use crate::ui::library::{self, pictures, styles};
use crate::ui::saved::{self, TextLook};
use crate::ui::speech::{HOWS, say};
use crate::ui::widgets::{choice, elide, icon_at, icons, ring, toggle};
use crate::ui::{Editor, Msg, fonts, picked, spelling, theme};
use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::text_selection::visuals::paint_text_selection;
use eframe::egui::{self, Color32, Popup, PopupCloseBehavior, Rect, Response, Sense, TextEdit, Ui, pos2, vec2};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Arc;

/// what others open it by
pub const TAB: &str = "Text";

pub fn fits(_: &Track, c: &Clip, _: Option<&Media>) -> bool {
    matches!(c.kind, Kind::Text(_))
}

const COLORS: [[u8; 4]; 5] = [[255; 4], [0, 0, 0, 255], [255, 222, 60, 255], [208, 48, 44, 255], [70, 150, 230, 255]];
const RECENT: usize = 4;

pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let Some(sel) = sel.only(fits) else { return };
    let was = ed.p.clone();
    if sel.clips().all(is_emoji) {
        sticker(ed, ui, &sel);
        around(ed, ui, &sel);
        return crate::ui::library::space::keep_standing(ed, &was, &sel.ids);
    }
    ui.add_space(8.0);
    words(ed, ui, &sel);
    crate::ui::library::space::keep_edges(ed, &was, &sel.ids);
    if ui.button(t!("Read it aloud")).on_hover_text(t!("A voice of this computer reads the text")).clicked() {
        ed.act(crate::ui::Action::ReadAloud);
    }
    let one = Sel { p: sel.p.clone(), ids: sel.ids.clone() };
    let sel = whole_list(ed, ui, sel);
    letters(ed, ui, &sel, &one);
    spoken(ed, ui, &sel);
    around(ed, ui, &sel);
    crate::ui::library::space::keep_standing(ed, &was, &sel.ids);
}

/// What happens to a word while it is said. For captions, a title is not spoken.
fn spoken(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let (now, mixed) = look(sel, |s| s.say);
    let captions = ed.p.tracks.iter().any(|t| t.captions && t.clips.iter().any(|c| sel.ids.contains(&c.id)));
    if !captions && now.is_none() {
        return;
    }
    if group(ui, "Spoken word", now.is_some()) {
        style(ed, sel, |s| s.say = None);
    }
    let parts = HOWS.map(|h| (crate::lang::text_in("speech", h.1), h.2, !mixed && now.map(|n| n.how) == h.0));
    let rect = line(ui, theme::ROW);
    if let Some(i) = choice(ui, rect, &parts) {
        style(ed, sel, |s| s.say = HOWS[i].0.map(say));
    }
    let Some(now) = now else { return };
    let mut row = Row::new(ui, if now.how == How::Box { t!("Box") } else { t!("Colour") });
    let dot = Rect::from_min_size(row.wide().min, vec2(24.0, theme::ROW));
    if let Some(c) = row.color(dot, now.color) {
        style(ed, sel, |s| s.say = Some(Say { color: c, ..now }));
    }
}

/// Captions look alike, so what is changed about one is changed about its whole list, until somebody says otherwise.
pub fn whole_list(ed: &Editor, ui: &mut Ui, sel: Sel) -> Sel {
    let mine = |t: &&Track| t.captions && t.clips.iter().any(|c| sel.ids.contains(&c.id));
    let names: Vec<&str> = ed.p.tracks.iter().filter(mine).map(|t| &t.name[..]).collect();
    let lists = ed.p.tracks.iter().filter(|t| t.captions && names.contains(&&t.name[..]));
    let ids: BTreeSet<Id> = lists.flat_map(|t| &t.clips).map(|c| c.id).chain(sel.ids.iter().copied()).collect();
    let more = Sel::new(&ed.p, &ids, fits);
    if more.ids.len() == sel.ids.len() {
        return sel;
    }
    let id = egui::Id::unique("captions look alike");
    let mut on = ui.data(|d| d.get_temp(id)).unwrap_or(true);
    let text = tf!("Same look for all {} captions", more.ids.len());
    if ui.checkbox(&mut on, text).on_hover_text(t!("What you change below changes the whole list, but not the words")).changed() {
        ui.data_mut(|d| d.insert_temp(id, on));
    }
    if on { more } else { sel }
}

/// What can be around the letters. Thick ones have an edge instead, and what they do not show is not offered (`Clip::style`).
fn around(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let solid = sel.clips().all(|c| c.is_solid());
    if solid {
        let slots = sel.clips().next().and_then(|c| c.body.as_ref()).map_or(vec![], |b| b.slots());
        if group(ui, "Thickness", changed(sel, &slots)) {
            reset(ed, sel, &slots);
        }
        space::body(ed, ui, sel, &["thick", "edge", "cut", "stuff", "polish", "side", "side_colour", "glow"]);
        if front(ed, sel).is_some() {
            return;
        }
    }
    const AROUND: [Param; 3] = [Param::Outline, Param::OutlineR, Param::Shadow];
    let some = look(sel, |s| !s.dress.around.is_empty()).0;
    if group(ui, "Around it", some || changed(sel, &AROUND)) {
        reset(ed, sel, &AROUND);
        style(ed, sel, |s| s.dress.around = vec![]);
    }
    row::show(ed, ui, sel, "Outline", Param::Outline);
    if row::now(ed, sel, Param::Outline).0 > 0.0 || changed(sel, &[Param::Outline]) {
        row::show(ed, ui, sel, "", Param::OutlineR);
    }
    if !solid {
        row::show(ed, ui, sel, "Shadow", Param::Shadow);
    }
    more_around(ed, ui, sel, solid);
    behind::show(ed, ui, sel);
}

/// Outlines, shadows and glows besides the first ones, and what adds another. Thick letters only have outlines.
fn more_around(ed: &mut Editor, ui: &mut Ui, sel: &Sel, solid: bool) {
    let (all, mixed) = look(sel, |s| s.dress.around.clone());
    if mixed {
        let rect = line(ui, theme::ROW);
        elide(ui.painter(), rect.left_center(), rect.width(), t!("More outlines and shadows differ"), theme::BODY, theme::DIM);
    } else {
        for (i, a) in all.iter().enumerate().filter(|(_, a)| !solid || a.is_outline()) {
            ui.push_id(("around", i), |ui| one_around(ed, ui, sel, i, *a, all.len()));
        }
    }
    let mut row = Row::new(ui, "Add another");
    let mut rest = row.all();
    let full = all.len() >= AROUND_MOST.most;
    let parts = [(t!("Outline"), Around::OUTLINE), (t!("Shadow"), Around::SHADOW), (t!("Glow"), Around::GLOW)];
    let parts: Vec<_> = parts.into_iter().filter(|p| !solid || p.1.is_outline()).collect();
    let paint = ui.painter().clone();
    let wide = |name: &str| paint.layout_no_wrap(name.into(), theme::BODY, theme::TEXT).size().x + 14.0;
    if parts.iter().map(|p| wide(p.0) + GAP).sum::<f32>() > rest.width() + GAP {
        rest = line(ui, theme::ROW);
    }
    for (name, new) in parts {
        let wide = wide(name);
        let button = egui::Button::new(name).min_size(vec2(wide, theme::ROW));
        if row.ui.add_enabled_ui(!full, |ui| ui.put(take(&mut rest, wide), button)).inner.clicked() {
            // the first one is the one with the slider above
            let first = match new.what {
                AroundKind::Outline { .. } => Some((Param::Outline, 6.0)),
                AroundKind::Shadow { .. } => Some((Param::Shadow, 10.0)),
                AroundKind::Glow { .. } => None,
            };
            match first.filter(|(p, _)| row::now(ed, sel, *p) == (0.0, false)) {
                Some((p, v)) => row::set(ed, sel, p, v),
                None => style(ed, sel, |s| s.dress.around.push(new)),
            }
        }
    }
}

/// One of them: its name and buttons, then a row for each of its values.
fn one_around(ed: &mut Editor, ui: &mut Ui, sel: &Sel, i: usize, a: Around, count: usize) {
    let name = match a.what {
        AroundKind::Outline { .. } => t!("Outline"),
        AroundKind::Shadow { .. } => t!("Shadow"),
        AroundKind::Glow { .. } => t!("Glow"),
    };
    let change = |ed: &mut Editor, f: &dyn Fn(&mut Around)| style(ed, sel, |s| s.dress.around.get_mut(i).into_iter().for_each(f));
    let mut row = Row::new(ui, name);
    let mut rest = row.all();
    let id = row.ui.scope_id();
    let wide = ((rest.width() - 24.0) / 4.0 - GAP).min(26.0);
    if let Some(c) = row.color(take(&mut rest, 24.0), a.color) {
        change(ed, &|a| a.color = c);
    }
    let sign = if a.on { icons::EYE } else { icons::EYE_SLASH };
    let hint = if a.on { t!("Switch off") } else { t!("Switch on") };
    if icon_at(&row.ui, take(&mut rest, wide), id.with("on"), sign, None, hint).on_hover_text(hint).clicked() {
        change(ed, &|a| a.on = !a.on);
    }
    let kin = |j: usize| look(sel, |s| s.dress.before(j)).0;
    let next = (i + 1..count).find(|j| kin(*j) == Some(i));
    let ways = [(icons::ARROW_UP, t!("Closer to the letters"), kin(i)), (icons::ARROW_DOWN, t!("Further out"), next)];
    for (sign, hint, with) in ways {
        let rect = take(&mut rest, wide);
        let r = row.ui.add_enabled_ui(with.is_some(), |ui| icon_at(ui, rect, id.with(sign), sign, None, hint)).inner;
        if let Some(j) = with.filter(|_| r.on_hover_text(hint).clicked()) {
            style(ed, sel, |s| s.dress.around.swap(i, j));
        }
    }
    if icon_at(&row.ui, take(&mut rest, wide), id.with("gone"), icons::TRASH, None, "Remove").on_hover_text(t!("Remove")).clicked() {
        style(ed, sel, |s| _ = s.dress.around.remove(i));
        return;
    }
    if !a.on {
        return;
    }
    let mut a = a;
    let names = a.values().len();
    for n in 0..names {
        let (name, v, most) = a.values().into_iter().map(|(name, v, most)| (name, *v, most)).nth(n).expect("counted above");
        let new = ui.push_id(n, |ui| row::plain(ui, name, (v as f64, false), &number(most), standard(a, n))).inner;
        if let Some(v) = new {
            change(ed, &|a| *a.values().swap_remove(n).1 = v as f32);
        }
    }
}

/// what a double click on the name of its `n`th value goes back to
fn standard(a: Around, n: usize) -> f64 {
    let mut new = match a.what {
        AroundKind::Outline { .. } => Around::OUTLINE,
        AroundKind::Shadow { .. } => Around::SHADOW,
        AroundKind::Glow { .. } => Around::GLOW,
    };
    *new.values().swap_remove(n).1 as f64
}

/// a slider from 0 to `most`, which is 360 for an angle
fn number(most: f32) -> row::Num {
    let fine = most < 10.0;
    row::Num {
        min: 0.0,
        max: most as f64,
        slide: (0.0, most as f64),
        log: false,
        step: if fine { 0.02 } else { 0.5 },
        decimals: if fine { 2 } else { 1 },
        unit: if most == 360.0 { "°" } else { "" },
    }
}

/// Below the colour: one for all, a second one it goes over to, or a picture.
fn filling(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let (fill, mixed) = look(sel, |s| s.dress.fill.clone());
    let kind = |f: &Fill| match f {
        Fill::Plain => 0,
        Fill::Gradient { .. } => 1,
        Fill::Picture(_) => 2,
    };
    let is = |i: usize| !mixed && kind(&fill) == i;
    let parts = [
        (t!("One colour"), "", is(0)),
        (t!("Gradient"), t!("From this colour to another"), is(1)),
        (t!("Picture"), t!("A picture or a texture in the letters"), is(2)),
    ];
    let rect = line(ui, theme::ROW);
    match choice(ui, rect, &parts) {
        Some(0) => style(ed, sel, |s| s.dress.fill = Fill::Plain),
        Some(1) => style(ed, sel, |s| s.dress.fill = Fill::Gradient { to: [208, 48, 44, 255], angle: 90.0 }),
        Some(_) => choose_picture(ed, sel),
        None => {}
    }
    match &fill {
        _ if mixed => {}
        Fill::Plain => {}
        Fill::Gradient { to, angle } => {
            let mut row = Row::new(ui, "Second colour");
            let dot = Rect::from_min_size(row.wide().min, vec2(24.0, theme::ROW));
            if let Some(c) = row.color(dot, *to) {
                style(ed, sel, |s| s.dress.fill = Fill::Gradient { to: c, angle: *angle });
            }
            if let Some(v) = row::plain(ui, "Angle", (*angle as f64, false), &number(360.0), 90.0) {
                style(ed, sel, |s| s.dress.fill = Fill::Gradient { to: *to, angle: v as f32 });
            }
        }
        Fill::Picture(f) => {
            let mut row = Row::new(ui, "");
            let area = row.wide();
            let name = if f.picture.is_some() { t!("Another picture...") } else { t!("The picture is missing, choose one") };
            let button = egui::Button::new(name).truncate();
            if row.ui.put(area, button).clicked() {
                choose_picture(ed, sel);
            }
        }
    }
}

fn choose_picture(ed: &mut Editor, sel: &Sel) {
    let ids = sel.ids.clone();
    ed.spawn_here(move || {
        let path = rfd::FileDialog::new().pick_file();
        Msg::Do(Box::new(move |ed| path.into_iter().for_each(|p| fill_with(ed, p, ids.clone()))))
    });
}

/// this picture in the letters of these texts
pub fn fill_with(ed: &mut Editor, path: std::path::PathBuf, ids: BTreeSet<Id>) {
    ed.spawn_here(move || {
        let made = crate::media::fill_picture(&path);
        Msg::Do(Box::new(move |ed| match made {
            Ok(p) => {
                let p = Arc::new(p);
                for c in ed.edit().tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| ids.contains(&c.id)) {
                    if let Kind::Text(s) = &mut c.kind {
                        s.dress.fill = Fill::Picture(p.clone().into());
                    }
                }
            }
            Err(e) => ed.complain(e),
        }))
    });
}

/// The chosen words, or the whole text when there are none.
type Words = Option<Range<usize>>;

/// What they have, and whether that differs.
fn have<T: PartialEq>(sel: &Sel, words: &Words, whole: impl Fn(&TextStyle) -> T, own: impl Fn(&Own) -> Option<T>) -> (T, bool) {
    let ((v, inside), others) = look(sel, |s| s.in_part(&words.clone().unwrap_or(0..s.text.len()), whole(s), &own));
    (v, inside || others)
}

/// Says what the rows below are for: the chosen words, or everything.
fn meant(ed: &mut Editor, ui: &mut Ui, sel: &Sel, words: &Words) {
    let rect = line(ui, 18.0);
    let Some(at) = words else {
        if sel.ids.len() == 1 {
            let hint = t!("Select a word to change only that one");
            elide(ui.painter(), rect.left_center(), rect.width(), hint, theme::SMALL, theme::DIM);
        }
        return;
    };
    let text = sel.clips().next().and_then(|c| c.words()?.get(at.clone())).unwrap_or("").replace('\n', " ");
    let cross = rect.with_min_x(rect.right() - 18.0);
    let only = tf!("Only for “{text}”");
    elide(ui.painter(), rect.left_center(), rect.width() - 24.0, &only, theme::strong(theme::SMALL.size), theme::accent());
    let name = t!("Back to the whole text");
    if icon_at(ui, cross, ui.scope_id().with("whole text"), icons::X, None, name).on_hover_text(name).clicked() {
        ed.picked.forget();
    }
}

/// `one` is the text that is selected, `all` are also those that look like it. Chosen words are only in the first.
fn letters(ed: &mut Editor, ui: &mut Ui, all: &Sel, one: &Sel) {
    ready(ed, ui, all);
    let words = picked::now(ed).filter(|n| one.ids == [n.0].into()).map(|n| n.1);
    let sel = if words.is_some() { one } else { all };

    let new = TextStyle::default();
    const NUMBERS: [Param; 4] = [Param::TextSize, Param::LetterGap, Param::LineGap, Param::Bend];
    let letters = |s: &TextStyle| (s.font.clone(), s.bold, s.italic, s.align, s.wide, s.flow);
    let own = |o: &Own| Some(Own { color: None, ..o.clone() });
    let alike = have(sel, &words, |_| LIKE_THE_REST.clone(), own) == (LIKE_THE_REST.clone(), false);
    let whole = words.is_none() && (look(sel, letters) != (letters(&new), false) || changed(sel, &NUMBERS));
    if group(ui, "Letters", whole || !alike) {
        let back = |s: &mut TextStyle| (s.font, s.bold, s.italic, s.align, s.wide, s.flow) = letters(&new);
        style(ed, sel, |s| s.give(words.as_ref(), back, |o, _| *o = Own { color: o.color, ..LIKE_THE_REST.clone() }));
        if words.is_none() {
            reset(ed, sel, &NUMBERS);
        }
    }
    meant(ed, ui, one, &words);
    font(ed, ui, sel, &words);
    let top = ui.cursor().left_top();
    match &words {
        Some(at) => own_size(ed, ui, sel, at),
        None => row::show(ed, ui, sel, "Size", Param::TextSize),
    }
    crate::ui::tutorial::spot(ui, "text_size", Rect::from_min_size(top, vec2(ui.available_width(), theme::ROW)));
    // lines belong to all of it
    let on = ui.is_enabled();
    ui.add_enabled_ui(on && words.is_none(), |ui| lines(ed, ui, sel));
    shape(ed, ui, sel, &words);

    let colour = front(ed, sel).unwrap_or(Slot::Clip(Param::TextR));
    let flat = colour == Slot::Clip(Param::TextR);
    let filled = words.is_none() && (look(sel, |s| s.dress.fill != Fill::Plain).0 || changed(sel, &[colour]));
    let own = flat && have(sel, &words, |_| None, |o| Some(o.color)) != (None, false);
    if group(ui, "Colour", filled || own) {
        if words.is_none() {
            reset(ed, sel, &[colour]);
        }
        style(ed, sel, |s| s.give(words.as_ref(), |s| s.dress.fill = Fill::Plain, |o, _| o.color = None));
    }
    let on = ui.is_enabled();
    let colours = ui.add_enabled_ui(on && (flat || words.is_none()), |ui| swatches(ed, ui, sel, colour, &words));
    colours.response.on_disabled_hover_text(t!("In this style all letters have the same colour"));
    if flat {
        ui.add_enabled_ui(on && words.is_none(), |ui| filling(ed, ui, sel));
    }
}

/// how long they are, and the room between them and between their letters
fn lines(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let (wide, mixed) = look(sel, |s| s.wide);
    let all = row::Num {
        min: LINES_FROM as f64 * 100.0,
        max: LINES_TO as f64 * 100.0,
        slide: (5.0, 100.0),
        log: false,
        step: 0.5,
        decimals: 1,
        unit: "%",
    };
    if let Some(v) = row::plain(ui, "Line length", (wide.map_or(90.0, |w| w as f64 * 100.0), mixed), &all, 90.0) {
        style(ed, sel, |s| s.wide = Some(v as f32 / 100.0));
    }
    row::show(ed, ui, sel, "Letter gap", Param::LetterGap);
    row::show(ed, ui, sel, "Line gap", Param::LineGap);
    flow(ed, ui, sel);
}

/// The size of the chosen words in the numbers of the whole text, which they grow with.
fn own_size(ed: &mut Editor, ui: &mut Ui, sel: &Sel, at: &Range<usize>) {
    let (whole, _) = row::now(ed, sel, Param::TextSize);
    let (k, mixed) = look(sel, |s| s.in_part(at, 1.0, |o| o.size)).0;
    let size = (whole * k as f64 * 10.0).round() / 10.0;
    if let Some(v) = row::plain(ui, "Size", (size, mixed), &row::num(Param::TextSize), whole) {
        let k = if v == whole { 1.0 } else { ((v / whole) as f32).clamp(PART_SIZES.0, PART_SIZES.1) };
        style(ed, sel, |s| s.change_part(at, |o| o.size = Some(k)));
    }
}

/// The colour one sees on thick letters when it is not that of the text: gold is a colour of its own.
fn front(ed: &Editor, sel: &Sel) -> Option<Slot> {
    let slot = |key: &str| SOLID.values.iter().find(|v| v.key == key).map(|v| Slot::Effect(BODY, v, 0));
    slot("front_colour").filter(|_| sel.clips().all(|c| c.is_solid()) && slot("front").is_some_and(|s| row::now(ed, sel, s).0 >= 1.0))
}

pub fn is_emoji(c: &Clip) -> bool {
    matches!(&c.kind, Kind::Text(s) if s.font == EMOJI)
}

/// an emoji has no font and no colour to choose
fn sticker(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    group(ui, "Emoji", false);
    row::show(ed, ui, sel, "Size", Param::TextSize);
    let edge = |s: &TextStyle| s.outline > 0.0 && s.outline_color == [255; 4];
    let on = look(sel, edge) == (true, false);
    let rect = take(&mut line(ui, theme::ROW), 118.0);
    if toggle(ui, rect, icons::SMILEY, "White edge", on).on_hover_text(t!("As if it were cut out of paper")).clicked() {
        reset(ed, sel, &[Param::Outline, Param::OutlineR, Param::Shadow]);
        if !on {
            style(ed, sel, |s| (s.outline, s.outline_color, s.shadow) = (14.0, [255; 4], 10.0));
        }
    }
}

fn look<T: PartialEq>(sel: &Sel, get: impl Fn(&TextStyle) -> T) -> (T, bool) {
    sel.same(|c| match &c.kind {
        Kind::Text(s) => get(s),
        _ => unreachable!("only text clips are in here"),
    })
}
fn style(ed: &mut Editor, sel: &Sel, mut f: impl FnMut(&mut TextStyle)) {
    sel.change(ed, |c| {
        if let Kind::Text(s) = &mut c.kind {
            f(s)
        }
    });
}

fn words(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    if sel.ids.len() > 1 && ed.p.tracks.iter().any(|t| t.captions && t.clips.iter().any(|c| sel.ids.contains(&c.id))) {
        ui.weak(t!("Their words are in the list of captions."));
        return;
    }
    let p = ed.p.clone();
    if sel.clips().any(|c| p.clip(c.id).is_some_and(|c| ed.renderer.too_long(&p, c))) {
        let text = t!("This text is so long that it gets softer. Split it into several clips to keep it sharp.");
        ui.add(egui::Label::new(egui::RichText::new(text).color(theme::KEY)).wrap());
        ui.add_space(4.0);
    }
    let (text, mixed) = look(sel, |s| s.text.clone());
    let mut new = if mixed { String::new() } else { text };
    let id = ui.scope_id().with("words");
    let lines = spelling::lines(ed, id, &new, vec![]);
    // the field shows what is selected only while it has the keys
    let chosen = picked::now(ed).filter(|n| sel.ids == [n.0].into() && !ui.memory(|m| m.has_focus(id)));
    let mut layout = |ui: &Ui, text: &dyn egui::TextBuffer, wide: f32| {
        let mut all = spelling::laid(ui, text.as_str(), &lines, wide);
        if let Some((_, at)) = &chosen {
            let letter = |byte: usize| CCursor::new(text.as_str().char_indices().take_while(|c| c.0 < byte).count());
            let range = CCursorRange::two(letter(at.start), letter(at.end));
            paint_text_selection(&mut all, ui.visuals(), &range, None);
        }
        all
    };
    let out = TextEdit::multiline(&mut new)
        .layouter(&mut layout)
        .id(id)
        .desired_width(f32::INFINITY)
        .desired_rows(3)
        .hint_text(if mixed { t!("Different texts, typing replaces them all") } else { t!("Text") })
        .show(ui);
    crate::ui::tutorial::spot(ui, "words", out.response.rect);
    if out.response.has_focus() {
        ed.writing = Some((id, sel.ids.clone()));
    }
    if out.response.changed() {
        sel.ids.iter().for_each(|clip| picked::typed(ed, ui.ctx(), id, *clip, new.clone()));
        crate::ui::preview::typing::pasted(ed, ui, &sel.ids);
    } else if let Some(new) = spelling::menu(ed, ui, &out, &new, &lines) {
        style(ed, sel, |s| s.write(new.clone()));
    }
    if let Some(clip) = sel.ids.first().filter(|_| sel.ids.len() == 1) {
        let text = ed.p.clip(*clip).and_then(|c| c.words()).unwrap_or("").to_string();
        picked::see(ed, ui.ctx(), id, *clip, &text);
    }
    if ed.focus_text {
        ui.memory_mut(|m| m.request_focus(id));
        let mut state = out.state;
        state.cursor.set_char_range(Some(CCursorRange::select_all(&out.galley)));
        state.store(ui.ctx(), id);
    }
}

/// Flat on the canvas or in 3D, with the looks for each. A click gives one to the words that are there.
fn ready(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    group(ui, "Style", false);
    let (deep, mixed) = sel.same(|c| c.space.is_some());
    let row = line(ui, theme::ROW);
    let parts = [
        (t!("Flat"), t!("On the canvas, with outline, shadow and box"), !deep && !mixed),
        ("3D", t!("Thick letters of gold, glass or neon, turned any way"), deep && !mixed),
    ];
    keep(ed, ui, sel, row.with_min_x(row.right() - 26.0));
    if let Some(i) = choice(ui, row.with_max_x(row.left() + row.width().min(160.0)), &parts) {
        space::stand(ed, sel, i == 1);
        return;
    }
    mine(ed, ui, sel, deep);
    if deep {
        solids(ed, ui, sel)
    } else {
        flats(ed, ui, sel)
    }
    let end = ui.cursor().top();
    crate::ui::tutorial::spot(ui, "styles", egui::Rect::from_min_max(row.left_bottom(), egui::pos2(row.right(), end)));
}

/// The bookmark that saves how the text looks.
fn keep(ed: &mut Editor, ui: &mut Ui, sel: &Sel, rect: Rect) {
    let name = t!("Save this style to use it again");
    let r = icon_at(ui, rect, ui.scope_id().with("keep style"), icons::BOOKMARK_SIMPLE, None, name).on_hover_text(name);
    Popup::menu(&r).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(260.0);
        let text = t!("Keeps the font, size, colours, place and ready-made animations for every project. Not the words.");
        ui.horizontal_wrapped(|ui| ui.weak(text));
        let before = saved::all::<TextLook>(ui.ctx()).len();
        let look = sel.ids.first().and_then(|id| ed.p.look_of(*id)).map(TextLook);
        saved::field(ui, look.as_ref());
        if r.clicked() {
            saved::type_name::<TextLook>(ui.ctx());
        }
        if saved::all::<TextLook>(ui.ctx()).len() > before {
            ui.close();
        }
    });
}

/// Styles somebody saved, those in 3D when `deep`.
fn mine(ed: &mut Editor, ui: &mut Ui, sel: &Sel, deep: bool) {
    let all = saved::all::<TextLook>(ui.ctx());
    let all: Vec<&saved::Item<TextLook>> = all.iter().filter(|i| i.what.0.look().is_some_and(|c| c.space.is_some() == deep)).collect();
    if all.is_empty() {
        return;
    }
    let caption = |c: &Clip| sel.p.tracks.iter().any(|t| t.captions && t.clips.iter().any(|x| x.id == c.id));
    let captions = sel.clips().all(caption);
    let (now, mixed) = look(sel, |s| TextStyle { text: String::new(), parts: vec![], ..s.clone() });
    let is = all.iter().position(|i| {
        let Some(Kind::Text(s)) = ed.p.look_from(&i.what.0).map(|c| c.kind) else { return false };
        !mixed && now == TextStyle { text: String::new(), ..s }
    });
    let names: Vec<&str> = all.iter().map(|i| &i.name[..]).collect();
    let (place, over) = (Cell::new(None), Cell::new(None));
    let (_, hit) = tiles(ui, &names, is, &mut |ui, i, rect, r| {
        if let Some(t) = library::text::saved_picture(ed, ui, &all[i].name, &all[i].what.0) {
            library::text::paint_style(ui.painter(), rect, &t, 250.0);
        }
        let dots = Rect::from_min_size(rect.right_top() + vec2(-20.0, 1.0), vec2(19.0, 14.0));
        saved::menu(ui, dots, r, all[i], |ui| {
            if !(captions && all[i].what.0.look_is_of_captions()) && ui.button(t!("Use it at its place")).clicked() {
                place.set(Some(i));
                ui.close();
            }
            if ui.button(t!("Replace it with how this text looks")).clicked() {
                over.set(Some(i));
                ui.close();
            }
        });
    });
    if let Some((i, there)) = place.get().map(|i| (i, true)).or(hit.map(|i| (i, captions && all[i].what.0.look_is_of_captions()))) {
        ed.edit().put_look(&sel.ids, &all[i].what.0, there);
    }
    if let Some(i) = over.get()
        && let Some(look) = sel.ids.first().and_then(|id| ed.p.look_of(*id))
    {
        saved::replace(ui.ctx(), all[i], &TextLook(look));
    }
    ui.add_space(4.0);
}

/// Small pictures, all of them in sight. `is` says which one it is now, returned are the ones under the mouse and clicked.
fn tiles(
    ui: &mut Ui,
    names: &[&str],
    is: Option<usize>,
    draw: &mut dyn FnMut(&mut Ui, usize, Rect, &Response),
) -> (Option<usize>, Option<usize>) {
    let (mut over, mut hit) = (None, None);
    let wide = ui.available_width();
    let columns = ((wide + GAP) / (60.0 + GAP)).floor().max(1.0);
    let w = ((wide + GAP) / columns - GAP).floor();
    let mut rest = Rect::NOTHING;
    for (i, name) in names.iter().enumerate() {
        if i % columns as usize == 0 {
            rest = line(ui, (w * 9.0 / 16.0).round());
        }
        let rect = take(&mut rest, w);
        let r = ui.interact(rect, ui.scope_id().with(("style", i, name)), Sense::click());
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, is == Some(i), name));
        ui.painter().rect_filled(rect, theme::ROUND, theme::STAGE);
        draw(ui, i, rect, &r);
        if is == Some(i) || r.hovered() || r.has_focus() {
            ring(ui.painter(), rect, is == Some(i));
        }
        over = over.or(r.hovered().then_some(i));
        hit = hit.or(r.on_hover_text(*name).clicked().then_some(i));
    }
    (over, hit)
}

fn flats(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let (all, pictures) = (styles(), pictures(ed, ui));
    let bare = |s: &TextStyle| TextStyle { text: String::new(), font: String::new(), say: None, parts: vec![], ..s.clone() };
    let (mine, mixed) = look(sel, bare);
    let is = all.iter().position(|s| !mixed && bare(&s.1) == mine);
    let names: Vec<&str> = all.iter().map(|s| crate::lang::text_in("text style", s.0)).collect();
    let (_, hit) = tiles(ui, &names, is, &mut |ui, i, rect, _| {
        let Some(t) = pictures.get(&i) else { return };
        library::text::paint_style(ui.painter(), rect, t, 250.0);
    });
    if let Some(i) = hit {
        // its colours count, not the keys of the ones before
        reset(ed, sel, &Param::TEXT_ROWS);
        style(ed, sel, |s| {
            let (font, say) = (std::mem::take(&mut s.font), s.say);
            s.look_like(&TextStyle { font, say, ..all[i].1.clone() });
        });
    }
}

/// What letters in space are made of. Only that changes, their words, place and movement stay.
fn solids(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let names: Vec<&str> = [THIN].into_iter().chain(SOLID_PRESETS.iter().map(|s| s.name)).collect();
    let (now, mixed) = sel.same(|c| if c.is_solid() { c.solid_name() } else { Some(THIN) });
    let is = names.iter().position(|n| !mixed && now == Some(n));
    let names: Vec<&str> = names.into_iter().map(|n| t!(n)).collect();
    let mut left = 1;
    let (over, hit) = tiles(ui, &names, is, &mut |ui, i, rect, _| match i.checked_sub(1) {
        None => _ = ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, t!("Abc"), theme::strong(theme::TITLE), theme::TEXT),
        Some(i) => {
            if let Some(t) = library::space::solid_picture(ed, ui, &SOLID_PRESETS[i], &mut left) {
                ui.painter().image(t.id(), rect, WHOLE, Color32::WHITE);
            }
        }
    });
    let put = |i: usize, c: &mut Clip| match i.checked_sub(1) {
        None => c.thicken(false),
        Some(i) => SOLID_PRESETS[i].put(c),
    };
    if let Some(i) = hit {
        sel.change(ed, |c| put(i, c));
    } else if let Some(i) = over {
        ed.try_on(&sel.ids, |c| put(i, c));
    }
}

/// letters in space that are a sheet
const THIN: &str = "Thin";

const WHOLE: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));

fn shape(ed: &mut Editor, ui: &mut Ui, sel: &Sel, words: &Words) {
    let mut row = Row::new(ui, " ");
    let mut rest = row.all();
    let ui = &mut row.ui;
    let id = ui.scope_id();
    // when only some of it is bold, the button makes all of it bold
    let on = |(v, mixed): (bool, bool)| v && !mixed;
    let bold = on(have(sel, words, |s| s.bold, |o| o.bold));
    let italic = on(have(sel, words, |s| s.italic, |o| o.italic));
    if icon_at(ui, take(&mut rest, 26.0), id.with("bold"), icons::TEXT_B, Some(bold), "Bold").on_hover_text(t!("Bold")).clicked() {
        style(ed, sel, |s| s.give(words.as_ref(), |s| s.bold = !bold, |o, mine| o.bold = mine.then_some(!bold)));
    }
    if icon_at(ui, take(&mut rest, 26.0), id.with("italic"), icons::TEXT_ITALIC, Some(italic), "Italic")
        .on_hover_text(t!("Italic"))
        .clicked()
    {
        style(ed, sel, |s| s.give(words.as_ref(), |s| s.italic = !italic, |o, mine| o.italic = mine.then_some(!italic)));
    }
    rest.min.x += 10.0;
    let (align, mixed) = look(sel, |s| s.align.clamp(-1, 1));
    let all = if look(sel, |s| s.flow == Flow::Across).0 {
        [(icons::TEXT_ALIGN_LEFT, t!("Left")), (icons::TEXT_ALIGN_CENTER, t!("Middle")), (icons::TEXT_ALIGN_RIGHT, t!("Right"))]
    } else {
        [(icons::ALIGN_TOP, t!("Top")), (icons::ALIGN_CENTER_VERTICAL, t!("Middle")), (icons::ALIGN_BOTTOM, t!("Bottom"))]
    };
    for (i, (sign, name)) in all.into_iter().enumerate() {
        let to = i as i8 - 1;
        let on = Some(to == align && !mixed);
        let rect = take(&mut rest, 26.0);
        let r =
            ui.push_id(name, |ui| ui.add_enabled_ui(words.is_none(), |ui| icon_at(ui, rect, id.with(name), sign, on, name)).inner).inner;
        if r.on_hover_text(name).clicked() {
            style(ed, sel, |s| s.align = to);
        }
    }
}

/// Across, around a circle, or down.
fn flow(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let (now, mixed) = look(sel, |s| s.flow);
    let is = |f: Flow| now == f && !mixed;
    let parts = [
        (t!("Horizontal"), t!("Lines from side to side"), is(Flow::Across)),
        (t!("Vertical"), t!("Upright letters below each other. Chinese and Japanese go from right to left"), is(Flow::Down)),
        (t!("Turned"), t!("The whole text turned by 90 degrees"), is(Flow::Turned)),
    ];
    let row = Row::new(ui, "Direction");
    if let Some(i) = choice(&row.ui, row.all(), &parts) {
        style(ed, sel, |s| s.flow = [Flow::Across, Flow::Down, Flow::Turned][i]);
    }
    if now == Flow::Across {
        row::show(ed, ui, sel, "Bend", Param::Bend);
    }
}

fn swatches(ed: &mut Editor, ui: &mut Ui, sel: &Sel, slot: Slot, words: &Words) {
    let (rest, differ) = row::colour(ed, sel, slot);
    let flat = slot == Slot::Clip(Param::TextR);
    let (own, mixed) = if flat { have(sel, words, |_| rest, |o| o.color) } else { (rest, false) };
    let (now, mixed) = (own, mixed || differ && words.is_none());
    let id = egui::Id::unique("recent colours");
    let mut recent: Vec<[u8; 4]> = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let all = line(ui, theme::ROW);
    crate::ui::tutorial::spot(ui, "text_colour", all);
    let mut rest = all;
    let size = 22.0;
    let mut hit = None;
    for (i, c) in COLORS.iter().chain(&recent).enumerate() {
        let rect = take(&mut rest, size).shrink2(vec2(0.0, 1.0));
        let r = ui.interact(rect, ui.scope_id().with(("swatch", i)), Sense::click());
        let name = tf!("Colour {}, {}, {}", c[0], c[1], c[2]);
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, *c == now, &name));
        let [red, green, blue, a] = *c;
        theme::keep(theme::rgb([red, green, blue]), rect);
        ui.painter().rect_filled(rect, theme::ROUND, Color32::from_rgba_unmultiplied(red, green, blue, a));
        ring(ui.painter(), if *c == now && !mixed { rect.expand(1.0) } else { rect }, *c == now && !mixed);
        if r.clicked() {
            hit = Some(*c);
        }
    }
    rest.min.x += GAP;
    let own = take(&mut rest, 34.0);
    if let Some(c) = color(ui, own, now) {
        hit = Some(c);
    }
    let dark = now[0] as u32 * 3 + now[1] as u32 * 6 + now[2] as u32 > 1300;
    icons::paint(ui.painter(), own.center(), icons::PLUS, 14.0, if dark { Color32::BLACK } else { Color32::WHITE }, false);
    ui.interact(own, ui.scope_id().with("own"), Sense::HOVER).on_hover_text(t!("Any other colour"));
    // once the mouse is up, not every colour on the way
    if !mixed && !COLORS.contains(&now) && recent.first() != Some(&now) && !ui.input(|i| i.pointer.any_down()) && !recent.contains(&now) {
        recent.insert(0, now);
        recent.truncate(RECENT);
        ui.data_mut(|d| d.insert_temp(id, recent));
    }
    if let Some(c) = hit {
        if words.is_none() {
            row::set_colour(ed, sel, slot, c);
        }
        if flat {
            style(ed, sel, |s| s.give(words.as_ref(), |_| {}, |o, mine| o.color = mine.then_some(c)));
        }
    }
    if words.is_some() {
        return;
    }
    let room = if rest.width() >= 60.0 { 60.0 } else { 18.0 };
    row::keys(ed, ui, take(&mut rest, room), all, sel, &[slot]);
}

fn font(ed: &mut Editor, ui: &mut Ui, sel: &Sel, words: &Words) {
    let (font, mixed) = have(sel, words, |s| s.font.clone(), |o| o.font.clone());
    let mut row = Row::new(ui, "Font");
    let area = row.wide();
    let shown = if mixed {
        t!("mixed")
    } else if font.is_empty() {
        t!(fonts::DEFAULT)
    } else {
        &font
    };
    let button = row.opener(area, shown);
    let inside = area.shrink2(vec2(8.0, 0.0));
    let lost = !mixed && !font.is_empty() && !fonts::all(ed, &row.ui).contains(&font);
    if mixed || font.is_empty() || lost {
        row.text(inside, shown)
    } else {
        fonts::sample(ed, &row.ui, inside.with_max_x(area.right() - 22.0), &font)
    }
    if lost {
        let place = line(ui, 18.0).with_min_x(inside.left());
        elide(ui.painter(), place.left_center(), place.width(), t!("Not on this computer"), theme::SMALL, theme::KEY);
    }
    Popup::menu(&button).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(area.width().max(240.0));
        let now = Some(&font[..]).filter(|_| !mixed);
        if let Some(f) = fonts::list(ed, ui, now, &sel.ids, button.clicked()) {
            style(ed, sel, |s| s.give(words.as_ref(), |s| s.font = f.clone(), |o, mine| o.font = mine.then(|| f.clone())));
            ui.close();
        }
    });
}
