//! Edits with one click, and the ready-made animations, on the selected clips. What an edit is made of says model/edits.rs.
use super::{choose, effects, looks, ready};
use crate::media::Frame;
use crate::model::*;
use crate::ui::inspector::effects::targets;
use crate::ui::inspector::row::{self, Num};
use crate::ui::widgets::{self, CARD_NAME, Card, empty, grid, icon_at, icons, ring};
use crate::ui::{Action, Editor, fitting, inspector_animation, theme};
use eframe::egui::{self, Color32, ColorImage, Painter, Rect, RichText, Sense, TextEdit, TextureHandle, Ui, pos2, vec2};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

type Show = fn(&mut Editor, &mut Ui);
const PARTS: [(&str, &str, &str, Show); 2] = [
    ("Edits", icons::LIGHTNING, "Zoom, shake, flashes and speed in one click, on the beat of your music", cards),
    ("Animations", icons::WIND, "How a clip or a title comes in, goes out, and moves in between", animations),
];

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let (open, _) = choose(ui, "edits", &PARTS.map(|p| (p.0, p.1, p.2)));
    ui.push_id(open, |ui| PARTS[open].3(ed, ui));
}

fn animations(ed: &mut Editor, ui: &mut Ui) {
    match targets(ed).first() {
        Some(id) => inspector_animation::show(ed, ui, *id),
        None => {
            let area = ui.available_rect_before_wrap();
            empty(ui, area, icons::WIND, "Nothing to animate yet", "Select a clip or a title, or put the playhead on one")
        }
    }
}

/// Clips an edit goes to. One for titles means the title over the video, all others the video below it.
fn wearers(ed: &Editor, e: Option<&Edit>) -> BTreeSet<Id> {
    let mut ids = if e.is_some_and(|e| e.key == "slam") { targets(ed) } else { looks::clips(ed) };
    ids.retain(|id| ed.p.clip(*id).is_some_and(|c| ed.p.can_wear(c)));
    if ids.is_empty() {
        // only the song is selected
        ids.extend(looks::at_head(ed));
    }
    ids
}

/// the one they all have on
fn worn(ed: &Editor, ids: &BTreeSet<Id>) -> Option<Worn> {
    let mut all = ids.iter().filter_map(|id| ed.p.clip(*id)).map(|c| c.edit.as_ref());
    let first = all.next()??;
    all.all(|w| w.is_some_and(|w| w.key == first.key)).then(|| first.clone())
}

fn cards(ed: &mut Editor, ui: &mut Ui) {
    let id = ui.scope_id().with("find");
    let mut word: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    ui.add_sized([ui.available_width() - 4.0, theme::ROW], TextEdit::singleline(&mut word).hint_text(t!("Search edits")));
    let ids = wearers(ed, None);
    let on = worn(ed, &ids);
    settings(ed, ui, &ids, on.as_ref());
    beat(ed, ui);
    ui.add_space(4.0);
    let none = word.trim().is_empty();
    let all: Vec<Option<&'static Edit>> = none.then_some(None).into_iter().chain(Edit::found(&word).map(Some)).collect();
    ui.data_mut(|d| d.insert_temp(id, word));
    if all.is_empty() {
        let area = ui.available_rect_before_wrap();
        return empty(ui, area, "", "No edit with that name", "Try another word, such as zoom, slow or flash");
    }
    effects::film(ed);
    let (mut add, mut over) = (None, None);
    let mut left = 2;
    grid(ui, all.len(), 104.0, |w| (w * 9.0 / 16.0).round() + CARD_NAME, &mut |ui, i, rect| {
        let e = all[i];
        let card = Card::new(ui, rect, e.map_or(t!("None"), |e| t!(e.name)));
        let tex = e.and_then(|e| picture(ed, ui, e, card.over, &mut left));
        let draw = |paint: &Painter, r: Rect| {
            if let Some(t) = &tex {
                paint.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        };
        draw(ui.painter(), card.pic);
        if e.is_none() {
            icons::paint(ui.painter(), card.pic.center(), icons::PROHIBIT, 20.0, theme::DIM, false);
        }
        if on.as_ref().map(|w| w.key.as_str()) == e.map(|e| e.key) && !ids.is_empty() {
            ring(ui.painter(), card.pic, true);
        }
        let Some(e) = e else {
            if card.plus(ui, true, "Take the edit off") {
                add = Some(None);
            }
            return;
        };
        if card.over {
            over = Some(e);
        }
        if card.plus(ui, ed.settings.one_click, e.hint) {
            add = Some(Some(e));
        }
        card.drag(ui, e, t!(e.name), draw);
        // these move the picture of a clip, and a layer has none
        if !["card", "slam", "photo_move"].contains(&e.key) {
            card.r.context_menu(|ui| {
                if effects::offer(ui) {
                    layer(ed, e);
                }
            });
        }
        card.r.on_hover_text(t!(e.hint));
    });
    match add {
        Some(Some(e)) => put(ed, e),
        Some(None) => take_off(ed, &ids),
        None => {
            if let Some(e) = over.filter(|_| !ui.input(|i| i.pointer.any_down())) {
                try_on(ed, e);
            }
        }
    }
}

/// the player shows it on the clip itself while the mouse is on its card
fn try_on(ed: &mut Editor, e: &'static Edit) {
    let ids = wearers(ed, Some(e));
    if ids.is_empty() {
        return;
    }
    let mut p = (*ed.p).clone();
    let every = p.usual_every(e);
    p.put_edit(&ids, e, 1.0, every);
    ed.trial = Some(Arc::new(p));
    if !ed.tried {
        ed.ctx.request_repaint();
    }
}

pub fn knows_beats(p: &Project) -> bool {
    !p.beat_frames(&BTreeSet::new(), 1).is_empty()
}

/// Put an edit on what is selected, or what is at the playhead. When there is a song whose beat nobody knows, that is looked for first.
pub fn put(ed: &mut Editor, e: &'static Edit) {
    let ids = wearers(ed, Some(e));
    if ids.is_empty() {
        return ed.say(if ed.p.duration() == 0 { t!("Add a video or a photo first") } else { t!("Select a clip for it first") });
    }
    if e.counts() && !knows_beats(&ed.p) && ed.has_song() {
        ed.say("Listening for the beat first");
        return ed.with_beats(move |ed| wear(ed, &ids, e));
    }
    wear(ed, &ids, e);
}

fn wear(ed: &mut Editor, ids: &BTreeSet<Id>, e: &'static Edit) {
    let alone = ed.sel.is_empty();
    let every = ed.p.usual_every(e);
    if ed.edit().put_edit(ids, e, 1.0, every) == 0 {
        return;
    }
    let more = |id: &Id| ed.p.find(*id).is_some_and(|(t, _)| ed.p.tracks[t].clips.len() > 1);
    if alone && ids.iter().any(more) {
        let key = ed.key(Action::SelectAll);
        ed.say(tf!("It's on the clip at the playhead. To put it on all of them, press {key} first"));
    }
    ed.sel = ids.clone();
    see(ed, ids);
}

/// play what it did to the first of these clips
fn see(ed: &mut Editor, ids: &BTreeSet<Id>) {
    let first = ids.iter().filter_map(|id| ed.p.clip(*id)).min_by_key(|c| c.start).map(|c| (c.id, c.start, c.len));
    let Some((id, start, len)) = first.filter(|_| ed.rate == 0.0) else { return };
    let some = (ed.p.fps.f64() * 4.0) as i64;
    let moment = ed.p.first_moment(id).unwrap_or(0);
    ed.play_part((start + moment - some / 2).max(start), start + len.min((moment - some / 2).max(0) + some));
}

pub fn take_off(ed: &mut Editor, ids: &BTreeSet<Id>) {
    if ids.iter().any(|id| ed.p.clip(*id).is_some_and(|c| c.edit.is_some())) {
        ed.edit().take_edit_off(ids);
    } else {
        ed.say("There's no edit on it");
    }
}

/// as a clip of its own over all others
fn layer(ed: &mut Editor, e: &'static Edit) {
    if ed.p.duration() == 0 {
        return ed.say("Add a video or a photo first, an effect needs something below it");
    }
    ed.add_layer(Clip::layer(ed.p.fps, &[]), None);
    let ids = ed.sel.clone();
    let every = ed.p.usual_every(e);
    ed.edit().put_edit(&ids, e, 1.0, every);
    ed.say("It is a clip of its own and works on everything below it. Drag its ends to where it should start and stop.");
}

/// Strength and beats of the edit these clips have on. Always in their place, or the cards would jump.
fn settings(ed: &mut Editor, ui: &mut Ui, ids: &BTreeSet<Id>, on: Option<&Worn>) {
    let now = on.map_or(1.0, |w| w.strength);
    let n = Num { min: 0.0, max: 200.0, slide: (0.0, 200.0), log: false, step: 1.0, decimals: 0, unit: "%" };
    ui.add_enabled_ui(on.is_some(), |ui| {
        if let Some(v) = row::plain(ui, "Strength", ((now * 100.0) as f64, false), &n, 100.0) {
            ed.edit().change_edit(ids, |w| w.strength = v as f32 / 100.0);
        }
    });
    let counts = on.and_then(|w| w.edit()).is_some_and(|e| e.counts());
    ui.add_enabled_ui(counts, |ui| {
        let mut rest = row::line(ui, theme::ROW);
        let wide = row::label(rest.width());
        let name = row::take(&mut rest, wide);
        widgets::elide(ui.painter(), name.left_center(), name.width(), t!("On every"), theme::BODY, theme::DIM);
        let every = on.map_or(0, |w| w.every);
        let all = [
            (1, t!("Beat"), t!("Every beat")),
            (2, t!("2nd"), t!("Every second beat")),
            (4, t!("4th"), t!("Every fourth beat")),
            (8, t!("8th"), t!("Every eighth beat")),
        ];
        let shown = all.map(|(n, name, hint)| (name, hint, counts && n == every));
        if let Some(i) = widgets::choice(ui, rest.with_max_x(rest.right() - 4.0), &shown) {
            ed.edit().change_edit(ids, |w| w.every = all[i].0);
        }
    });
}

/// one line about the beat, when there is something to say
fn beat(ed: &mut Editor, ui: &mut Ui) {
    if knows_beats(&ed.p) || ed.p.duration() == 0 {
        return;
    }
    if !ed.has_song() {
        let text = t!("Add music, and edits go with its beat");
        ui.add(egui::Label::new(RichText::new(text).weak()).truncate());
        return;
    }
    ui.horizontal(|ui| {
        ui.weak(t!("No beats are known yet"));
        if ui.button(t!("Find them")).on_hover_text(t!("Then edits go with the beat of your music")).clicked() {
            ed.with_beats(|_| {});
        }
    });
}

/// The edit of the selected clips, for the details: its name, what can be set, and the way to take it off.
pub fn bar(ed: &mut Editor, ui: &mut Ui, ids: &BTreeSet<Id>) {
    let Some(w) = worn(ed, ids) else { return };
    let Some(e) = w.edit() else { return };
    let all = row::line(ui, theme::BAR);
    ui.painter().rect_filled(all, theme::ROUND, theme::RAISED);
    icons::paint(ui.painter(), all.left_center() + vec2(13.0, 0.0), icons::LIGHTNING, icons::SIZE, theme::TEXT, true);
    let cross = all.with_min_x(all.right() - 26.0).shrink2(vec2(0.0, 2.0));
    widgets::elide(ui.painter(), all.left_center() + vec2(26.0, 0.0), all.width() - 56.0, t!(e.name), theme::BODY, theme::TEXT);
    let name = t!("Remove this edit");
    let r = icon_at(ui, cross, ui.scope_id().with("edit off"), icons::X, None, name);
    if r.on_hover_text(t!("Takes off everything the edit added, and nothing else")).clicked() {
        return take_off(ed, ids);
    }
    settings(ed, ui, ids, Some(&w));
    fitting::button(ed, ui, ids, Happens::Edit);
    ui.interact(all.with_max_x(cross.left()), ui.scope_id().with("edit name"), Sense::hover())
        .on_hover_text(t!("It's made of what you see below and in the tabs Animation and Speed. You can change all of it by hand"));
    ui.add_space(6.0);
}

const CARD: (u32, u32) = (320, 180);
const LEN: i64 = 60;

/// Two seconds of this footage with the edit on.
fn film(frames: &[Arc<Frame>], e: &Edit) -> Project {
    let mut p = Project { w: 1920, h: 1080, fps: Fps { num: 30, den: 1 }, magnetic: false, ..Default::default() };
    let (w, h) = frames.first().map_or(CARD, |f| (f.w, f.h));
    let id = p.id();
    p.media.push(Media { id, path: "card".into(), dur: 3.0, w, h, fps: 12.0, video: true, ..Default::default() });
    let parts = if e.goes == Goes::Ends { 2 } else { 1 };
    let mut ids = BTreeSet::new();
    for i in 0..parts {
        let len = LEN / parts;
        // the other side of a cut has to be another picture
        ids.insert(p.id());
        let c = Clip { flip_h: i == 1, ..Clip::new(p.next_id - 1, Kind::Media(id), i * len, len) };
        p.tracks[0].clips.push(c);
    }
    if e.key == "slam" {
        let text = p.id();
        let style = TextStyle { text: t!("Your text").into(), size: 210.0, ..Default::default() };
        p.place_above(Clip::new(text, Kind::Text(style), 0, LEN));
        ids = [text].into();
    }
    p.put_edit(&ids, e, 1.0, e.every);
    p
}

/// The picture of a card. Under the mouse it plays, None while others are drawn.
pub fn picture(ed: &mut Editor, ui: &Ui, e: &'static Edit, over: bool, left: &mut u32) -> Option<TextureHandle> {
    if ed.reel.frames.is_empty() {
        return None;
    }
    let first = Arc::as_ptr(&ed.reel.frames[0]) as usize;
    let id = egui::Id::unique(("edits", crate::lang::now().code));
    let (of, mut all): (usize, HashMap<&'static str, TextureHandle>) = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    if of != first {
        all.clear();
    }
    let since = id.with(e.key);
    let start = if over {
        let now = ui.input(|i| i.time);
        Some(ui.data_mut(|d| *d.get_temp_mut_or(since, now)))
    } else {
        ui.data_mut(|d| d.remove_temp::<f64>(since));
        None
    };
    let done = all.get(e.key).cloned();
    if done.is_some() && !over {
        return done;
    }
    let film = film(&ed.reel.frames, e);
    if done.is_none() {
        let kinds: Vec<_> = film.tracks.iter().flat_map(|t| &t.clips).flat_map(|c| &c.effects).filter_map(|e| e.kind()).collect();
        if !ready(ed, ui, kinds.into_iter()) {
            return None;
        }
        if *left == 0 {
            ui.ctx().request_repaint();
            return None;
        }
        *left -= 1;
    }
    let frame = match start.filter(|_| done.is_some()) {
        Some(from) => (((ui.input(|i| i.time) - from) * film.fps.f64()) as i64) % LEN,
        None => (e.shown * LEN as f32) as i64,
    };
    let frames = ed.reel.frames.clone();
    let mut f = ed.renderer.film_picture(&frames, &film, frame, CARD);
    f.data.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    let image = ColorImage::from_rgba_unmultiplied([f.w as usize, f.h as usize], &f.data);
    // one more that all cards under the mouse share
    let name = if done.is_some() { "" } else { e.key };
    let tex = match all.get(name).cloned() {
        Some(mut t) => {
            t.set(image, Default::default());
            t
        }
        None => ui.ctx().load_texture("edit", image, Default::default()),
    };
    all.insert(name, tex.clone());
    ui.data_mut(|d| d.insert_temp(id, (first, all)));
    if done.is_some() {
        ui.ctx().request_repaint();
    }
    Some(tex)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Gpu, Renderer};

    fn editor() -> Editor {
        let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
        let mut p = Project { magnetic: false, ..Default::default() };
        p.media.push(Media { id: 9, dur: 10.0, w: 64, h: 36, fps: 30.0, video: true, ..Default::default() });
        for id in [1, 2] {
            p.tracks[0].clips.push(Clip { src_in: 1.0, ..Clip::new(id, Kind::Media(9), (id as i64 - 1) * 50, 50) });
        }
        let title = p.add_track(TrackKind::Video);
        p.tracks[title].clips.push(Clip::new(3, Kind::Text(TextStyle::default()), 0, 50));
        p.next_id = 10;
        ed.replace_project(p, None);
        ed
    }

    #[test]
    fn one_click_is_one_undo() {
        let mut ed = editor();
        let before = ed.p.clone();
        let on = |ed: &Editor| [1, 2, 3].map(|id| ed.p.clip(id).unwrap().edit.as_ref().map(|w| w.key.clone()).unwrap_or_default());
        // without a selection the footage at the playhead, and the title for what is made for titles
        put(&mut ed, Edit::find("velocity").unwrap());
        ed.settle();
        assert_eq!(on(&ed), ["velocity", "", ""]);
        ed.undo();
        assert!(ed.p.tracks == before.tracks);
        ed.sel.clear();
        put(&mut ed, Edit::find("slam").unwrap());
        ed.settle();
        assert_eq!(on(&ed), ["", "", "slam"]);
        ed.undo();
        ed.sel = [1, 2, 3].into();
        for key in ["phonk", "heavy_hit"] {
            put(&mut ed, Edit::find(key).unwrap());
            ed.settle();
            assert_eq!(on(&ed), [key; 3]);
        }
        let ids = ed.sel.clone();
        take_off(&mut ed, &ids);
        ed.settle();
        assert!(ed.p.tracks == before.tracks);
        ed.undo();
        ed.undo();
        assert_eq!(on(&ed), ["phonk"; 3]);
        ed.undo();
        assert!(ed.p.tracks == before.tracks && !ed.can_undo());
    }

    #[test]
    fn every_card_moves() {
        let mut ed = editor();
        let frames: Vec<Arc<Frame>> = effects::stand_in(false).into_iter().map(Arc::new).collect();
        let mut plain = film(&frames, Edit::find("dreamy").unwrap());
        let id = plain.tracks[0].clips[0].id;
        plain.take_edit_off(&[id].into());
        let plain = ed.renderer.film_picture(&frames, &plain, 0, CARD).data;
        for e in Edit::ALL {
            let p = film(&frames, e);
            let at = (e.shown * LEN as f32) as i64;
            let [a, b] = [at, (at + 17) % LEN].map(|f| ed.renderer.film_picture(&frames, &p, f, CARD).data);
            let far = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / a.len() as f64;
            assert!(far(&a, &b) > 1.0, "{} stands still", e.key);
            assert!(a.iter().any(|v| *v > 20) && far(&a, &plain) > 1.0, "{} shows nothing", e.key);
        }
    }
}
