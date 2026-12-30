use crate::model::*;
use crate::ui::saved::{self, TextLook};
use crate::ui::widgets::{CARD_NAME, Card, grid, icons};
use crate::ui::{Action, Editor, theme};
use eframe::egui::{self, Button, Color32, Painter, Rect, TextureHandle, Ui, pos2, vec2};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

const WHITE: [u8; 4] = [255; 4];
const BLACK: [u8; 4] = [0, 0, 0, 255];
const YELLOW: [u8; 4] = [255, 222, 60, 255];

/// name, look, and where it sits on the canvas. All in English, `written` has it for the video
pub fn styles() -> Vec<Style<&'static str>> {
    let s = |text: &str, size: f32, bold: bool| TextStyle { text: text.into(), size, bold, ..Default::default() };
    vec![
        ("Plain", s("Your text", 90.0, false), 0.0, 0.0),
        ("Title", TextStyle { shadow: 8.0, ..s("TITLE", 190.0, true) }, 0.0, 0.0),
        ("Subtitle", TextStyle { back: Some([0, 0, 0, 170]), ..s("What was said", 54.0, false) }, 0.0, 0.38),
        ("Caption", TextStyle { outline: 7.0, outline_color: BLACK, ..s("Say it loud", 84.0, true) }, 0.0, 0.3),
        ("Yellow caption", TextStyle { color: YELLOW, outline: 7.0, outline_color: BLACK, ..s("Say it loud", 84.0, true) }, 0.0, 0.3),
        ("Lower third", TextStyle { align: -1, back: Some([18, 19, 20, 225]), ..s("Name\nWhat they do", 50.0, true) }, -0.3, 0.32),
        ("Name tag", TextStyle { color: [18, 19, 20, 255], back: Some(WHITE), ..s("Name", 64.0, true) }, 0.0, 0.34),
        ("Quote", TextStyle { italic: true, shadow: 6.0, ..s("\u{201c}Something\nworth quoting\u{201d}", 84.0, false) }, 0.0, 0.0),
        ("Meme", TextStyle { outline: 12.0, outline_color: BLACK, ..s("TOP TEXT", 150.0, true) }, 0.0, -0.36),
        ("Alert", TextStyle { back: Some([208, 48, 44, 255]), ..s("WATCH THIS", 96.0, true) }, 0.0, 0.0),
        ("Comic", TextStyle { color: YELLOW, outline: 14.0, outline_color: [178, 34, 40, 255], ..s("BOOM!", 190.0, true) }, 0.0, 0.0),
        ("Soft shadow", TextStyle { shadow: 26.0, ..s("Good morning", 110.0, true) }, 0.0, 0.0),
    ]
}

/// the text without a style of its own, and what is pasted or written by a command
pub fn is_plain(s: &TextStyle) -> bool {
    [TextStyle::default(), styles()[0].1.clone()].into_iter().any(|one| TextStyle { text: s.text.clone(), ..one } == *s)
}

fn written(look: &TextStyle) -> TextStyle {
    TextStyle { text: crate::lang::sample(&look.text), ..look.clone() }
}

/// What the styles look like. One is drawn per frame, so opening them does not stop the window.
pub fn pictures(ed: &mut Editor, ui: &Ui) -> BTreeMap<usize, TextureHandle> {
    let id = egui::Id::unique(("text styles", crate::lang::now().code));
    let mut all: BTreeMap<usize, TextureHandle> = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let styles = styles();
    if let Some(i) = (0..styles.len()).find(|i| !all.contains_key(i)) {
        all.insert(i, draw(ed, ui, &written(&styles[i].1)));
        ui.data_mut(|d| d.insert_temp(id, all.clone()));
        ui.ctx().request_repaint();
    }
    all
}

fn draw(ed: &mut Editor, ui: &Ui, look: &TextStyle) -> TextureHandle {
    let f = ed.renderer.text_picture(look, 960, 540);
    let image = egui::ColorImage::from_rgba_unmultiplied([f.w as usize, f.h as usize], &f.data);
    ui.ctx().load_texture("text", image, Default::default())
}

/// words as a picture, drawn again only when they change. `slot` keeps one picture.
pub fn text_texture(ed: &mut Editor, ui: &Ui, slot: egui::Id, look: &TextStyle) -> TextureHandle {
    let old: Option<(TextStyle, TextureHandle)> = ui.data(|d| d.get_temp(slot));
    if let Some((_, tex)) = old.filter(|o| o.0 == *look) {
        return tex;
    }
    let tex = draw(ed, ui, look);
    ui.data_mut(|d| d.insert_temp(slot, (look.clone(), tex.clone())));
    tex
}

/// The name of a saved style, written the way it looks. The first word is the one that is said.
pub fn saved_picture(ed: &mut Editor, ui: &Ui, name: &str, look: &Project) -> Option<TextureHandle> {
    let c = look.look()?;
    let Kind::Text(s) = &c.kind else { return None };
    let lit = s.say.map(|_| Lit { at: 0..name.find(' ').unwrap_or(name.len()), grown: 4 });
    let s = TextStyle { text: name.into(), wide: None, lit, ..s.clone() };
    let slot = egui::Id::unique(("saved text style", name));
    if !c.is_solid() {
        return Some(text_texture(ed, ui, slot, &s));
    }
    let mut p = Project { magnetic: false, ..Default::default() };
    let mut new = Clip { space: c.space, body: c.body.clone(), ..Clip::new(1, Kind::Text(TextStyle { size: 300.0, ..s }), 0, 2) };
    [Param::TurnX, Param::TurnY].into_iter().for_each(|t| new.anim(t).v = c.get(t, 0.0));
    p.place_on_top(new);
    let old: Option<(Project, TextureHandle)> = ui.data(|d| d.get_temp(slot));
    if let Some((_, tex)) = old.filter(|o| o.0 == p) {
        return Some(tex);
    }
    let f = ed.renderer.project_picture(&p, 0, SOLID_CARD);
    let image = egui::ColorImage::from_rgba_unmultiplied([f.w as usize, f.h as usize], &f.data);
    let tex = ui.ctx().load_texture("text", image, Default::default());
    ui.data_mut(|d| d.insert_temp(slot, (p, tex.clone())));
    Some(tex)
}

const SOLID_CARD: (u32, u32) = (320, 180);

/// In the middle of `r`, a text of `long` pixels as wide as that. Small ones stay smaller than titles, wide ones have to fit.
pub fn paint_style(paint: &Painter, r: Rect, t: &TextureHandle, long: f32) {
    let size = t.resolution_vec2();
    let k = if t.resolution() == [SOLID_CARD.0 as usize, SOLID_CARD.1 as usize] {
        r.width() / size.x
    } else {
        (r.width() / long).min((r.width() - 12.0) / size.x).min((r.height() - 8.0) / size.y)
    };
    paint.image(t.id(), Rect::from_center_size(r.center(), size * k), whole(), Color32::WHITE);
}

/// a new text that looks like a saved one
fn like(p: &Project, look: &Project) -> Option<Clip> {
    let mut c = p.look_from(look)?;
    c.write(t!("Your text").into());
    c.len = (p.fps.f64() * 3.0).round() as i64;
    Some(c)
}

pub fn put_saved(ed: &mut Editor, look: &Project) {
    if let Some(c) = like(&ed.p, look) {
        add_new(ed, c);
    }
}

/// ready text styles, those somebody saved first
pub fn show(ed: &mut Editor, ui: &mut Ui) {
    if super::sound::job(ui, icons::SUBTITLES, "Captions", "From an SRT, VTT or ASS file, or written here") {
        ed.act(Action::ShowCaptions);
    }
    ui.add_space(4.0);
    let parts = [
        (t!("Flat"), icons::TEXT_T, t!("Titles, captions and names on the video")),
        (t!("Animated"), icons::SPARKLE, t!("Names, titles, numbers and credits that move")),
        ("3D", icons::CUBE, t!("Titles of gold, glass or neon, and one in a room")),
    ];
    match super::choose(ui, "texts", &parts).0 {
        0 => {}
        1 => return super::titles::show(ed, ui),
        _ => return super::space::titles(ed, ui),
    }
    saved::unread::<TextLook>(ui);
    let mine = saved::all::<TextLook>(ui.ctx());
    let (styles, pictures) = (styles(), pictures(ed, ui));
    let (mut add, wear) = (None, Cell::new(None));
    let texts: BTreeSet<Id> = ed.selected().into_iter().filter(|id| ed.p.clip(*id).is_some_and(Clip::is_written)).collect();
    grid(ui, mine.len() + styles.len(), 104.0, |w| (w * 9.0 / 16.0).round() + CARD_NAME, &mut |ui, i, rect| {
        let own = mine.get(i);
        let (name, clip, tex) = match own {
            Some(item) => {
                let Some(clip) = like(&ed.p, &item.what.0) else { return };
                (&item.name[..], clip, saved_picture(ed, ui, &item.name, &item.what.0))
            }
            None => {
                let (name, look, x, y) = &styles[i - mine.len()];
                crate::ui::tutorial::spot(ui, name, rect);
                (crate::lang::text_in("text style", name), clip(look, *x, *y, ed.p.fps), pictures.get(&(i - mine.len())).cloned())
            }
        };
        let card = ui.push_id(own.is_some(), |ui| Card::new(ui, rect, name)).inner;
        let draw = |paint: &Painter, r: Rect| tex.iter().for_each(|t| paint_style(paint, r, t, 430.0));
        // dark outlines and shadows would not show on black
        ui.painter().rect_filled(card.pic, theme::ROUND, theme::STAGE);
        if card.over {
            behind(ed, ui.painter(), card.pic);
        }
        draw(ui.painter(), card.pic);
        if card.plus(ui, ed.settings.one_click, "Add at the playhead") {
            add = Some(clip.clone());
        }
        if let Some(item) = own {
            let dots = Rect::from_min_max(pos2(rect.right() - 22.0, rect.bottom() - CARD_NAME), rect.max);
            saved::menu(ui, dots, &card.r, item, |ui| {
                if ui.add_enabled(!texts.is_empty(), Button::new(t!("Put it on the selected text"))).clicked() {
                    wear.set(Some(i));
                    ui.close();
                }
            });
        }
        card.drag(ui, (TrackKind::Video, clip), name, |paint, r| {
            paint.rect_filled(r, theme::ROUND, theme::STAGE);
            draw(paint, r)
        });
    });
    if let Some(i) = wear.get() {
        ed.edit().put_look(&texts, &mine[i].what.0, false);
    } else if let Some(c) = add {
        add_new(ed, c);
    }
    if mine.is_empty() {
        ui.add_space(4.0);
        let text = t!("Styles of your own come here: the bookmark in the details of a text saves how it looks.");
        ui.add(egui::Label::new(egui::RichText::new(text).weak()).wrap());
    }
}

/// its name is in English, others look for it
pub type Style<S = &'static str> = (S, TextStyle, f32, f32);

/// a new text at the playhead
pub fn put(ed: &mut Editor, (_, look, x, y): &Style) {
    add_new(ed, clip(look, *x, *y, ed.p.fps));
}

fn add_new(ed: &mut Editor, mut c: Clip) {
    c.start = ed.head();
    let p = ed.edit();
    c.id = p.id();
    // ready to type over it, or the letters would be shortcuts
    (ed.sel, ed.focus_text) = ([c.id].into(), true);
    ed.edit().place_above(c);
    ed.dress_new();
}

fn whole() -> Rect {
    Rect::from_min_max(egui::Pos2::ZERO, pos2(1.0, 1.0))
}

/// the video at the playhead, to see how a style looks on it
pub(super) fn behind(ed: &Editor, paint: &Painter, rect: Rect) {
    let head = ed.head();
    let clips = ed.p.tracks.iter().filter(|t| t.kind == TrackKind::Video).filter_map(|t| Some(&t.clips[t.at(head)?]));
    for c in clips {
        let Some(m) = ed.p.media_of(c) else { continue };
        let Some(s) = ed.strip_of(m) else { continue };
        let h = (rect.width() / s.aspect).max(rect.height());
        let secs = c.source_at((head - c.start) as f64, ed.p.fps);
        let paint = paint.with_clip_rect(rect.intersect(paint.clip_rect()));
        paint.image(s.tex.id(), Rect::from_center_size(rect.center(), vec2(h * s.aspect, h)), s.uv(secs), Color32::GRAY);
        return;
    }
}

fn clip(look: &TextStyle, x: f32, y: f32, fps: Fps) -> Clip {
    let mut c = Clip::new(0, Kind::Text(written(look)), 0, (fps.f64() * 3.0).round() as i64);
    for (p, v) in [(Param::X, x), (Param::Y, y)] {
        if v != 0.0 {
            c.anim(p).v = v;
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_never_lands_on_the_main_track() {
        let mut p = Project::default();
        for id in 1..=3 {
            let mut c = clip(&TextStyle::default(), 0.0, 0.3, p.fps);
            (c.id, c.start) = (id, if id == 3 { 500 } else { 0 });
            p.place_above(c);
        }
        let rows: Vec<usize> = p.of_kind(TrackKind::Video).iter().map(|&t| p.tracks[t].clips.len()).collect();
        assert_eq!(rows, [0, 2, 1]);
        assert_eq!(p.clip(1).unwrap().get(Param::Y, 0.0), 0.3);
    }
}
