//! What keeps many files in order: folders, stars, colours and notes, and the filter that goes by them.
use super::media::picture;
use crate::model::*;
use crate::ui::timeline::colors;
use crate::ui::widgets::{self, elide, ghost, icon_button, icons, ring};
use crate::ui::{Action, Editor, theme};
use eframe::egui::{self, Color32, Painter, PopupCloseBehavior, Rect, Response, RichText, Sense, StrokeKind, Ui, pos2, vec2};
use std::collections::BTreeSet;

/// a folder that is dragged, files are only their number
#[derive(Clone, Copy)]
pub struct Carried(pub Id);

/// which files are shown besides those with the typed words
#[derive(Clone, Default, PartialEq)]
pub struct Filter {
    stars: u8,
    color: Option<[u8; 3]>,
    unused: bool,
    missing: bool,
}

impl Filter {
    pub fn fits(&self, ed: &Editor, m: &Media) -> bool {
        m.filed.stars >= self.stars
            && (self.color.is_none() || m.filed.color == self.color)
            && !(self.unused && ed.p.uses(m.id) > 0)
            && !(self.missing && !ed.is_gone(m))
    }

    pub fn button(&mut self, ui: &mut Ui) {
        let on = *self != Filter::default();
        let r = icon_button(ui, icons::FUNNEL, Some(on), "Filter").on_hover_text(t!("Filter"));
        egui::Popup::menu(&r).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.set_min_width(210.0);
            ui.weak(t!("At least"));
            if let Some(n) = stars(ui, self.stars) {
                self.stars = n;
            }
            ui.weak(t!("Colour"));
            if let Some(c) = colors(ui, Some(self.color)) {
                self.color = c;
            }
            ui.checkbox(&mut self.unused, t!("Not used on a timeline"));
            ui.checkbox(&mut self.missing, t!("Missing files"));
            if ui.add_enabled(on, egui::Button::new(t!("Show all files"))).clicked() {
                *self = Filter::default();
            }
        });
    }
}

/// Five stars to click, the one that is set already takes them away. Gives the new number.
pub fn stars(ui: &mut Ui, now: u8) -> Option<u8> {
    let mut hit = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let all: Vec<Response> = (1..=5).map(|_| ui.allocate_exact_size(vec2(theme::ROW, theme::ROW), Sense::click()).1).collect();
        let over = all.iter().position(|r| r.hovered()).map(|i| i as u8 + 1);
        for (n, r) in (1..).zip(all) {
            let on = n <= over.unwrap_or(now);
            let color = if on { theme::TEXT } else { theme::DIM };
            icons::paint(ui.painter(), r.rect.center(), icons::STAR, icons::SIZE, color, on);
            let words = if n == 1 { t!("1 star").to_string() } else { tf!("{n} stars") };
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, n == now, &words));
            if r.on_hover_text(if n == now { t!("No rating") } else { &words }).clicked() {
                hit = Some(if n == now { 0 } else { n });
            }
        }
    });
    hit
}

/// Colour, stars and a sign for a note, from `left` on or up to it. Gives how wide they are.
pub fn marks(paint: &Painter, filed: &Filed, at: egui::Pos2, on_picture: bool) -> f32 {
    let n = filed.stars as f32;
    let wide = filed.color.map_or(0.0, |_| 12.0) + n * 11.0 + if filed.note.is_empty() { 0.0 } else { 14.0 };
    if wide == 0.0 {
        return 0.0;
    }
    let left = if on_picture { at.x + 4.0 } else { at.x - wide };
    if on_picture {
        let back = Rect::from_min_size(pos2(at.x, at.y - 8.0), vec2(wide + 7.0, 16.0));
        paint.rect_filled(back, theme::ROUND, theme::PANEL);
    }
    let mut x = left;
    if let Some(c) = filed.color {
        paint.circle_filled(pos2(x + 5.0, at.y), 4.0, theme::rgb(c));
        x += 12.0;
    }
    for _ in 0..filed.stars {
        icons::paint(paint, pos2(x + 5.5, at.y), icons::STAR, 10.0, theme::TEXT, true);
        x += 11.0;
    }
    if !filed.note.is_empty() {
        icons::paint(paint, pos2(x + 7.0, at.y), icons::NOTE, 12.0, theme::TEXT, false);
    }
    wide
}

/// what a click in the library does to folders
#[derive(Clone, Copy)]
pub enum Do {
    Open(Id),
    Name(Id),
    /// a rough cut of what is in it
    Rough(Id),
    /// an empty one, in the one that is open
    New,
    /// a new one with these files in it
    NewFor(Id),
    Remove(Id),
    /// a folder into another one
    Into(Id, Id),
    /// a file, and what is chosen with it, into a folder
    File(Id, Id),
    /// files from another program were let go over it
    Drop(Id),
}

pub fn run(ed: &mut Editor, what: Do) {
    match what {
        Do::Open(id) => {
            ed.folder = id;
            ed.lit = None;
            ed.multicam.picked.clear();
        }
        Do::Name(id) => ed.name_line(id),
        Do::Rough(id) => ed.rough_cut_of_folder(id),
        Do::New | Do::NewFor(_) => {
            let inside = ed.folder;
            let mine = if let Do::NewFor(m) = what { ed.those(m) } else { BTreeSet::new() };
            let names: BTreeSet<&str> = ed.p.folders.iter().map(|f| f.name.as_str()).collect();
            // stays English, a name is
            let name = (1..).map(|n| format!("Folder {n}")).find(|n| !names.contains(n.as_str())).unwrap();
            let id = ed.edit().add_folder(&name, inside);
            put(ed, &mine, id);
            ed.name_line(id);
        }
        Do::Remove(id) => ed.edit().remove_folder(id),
        Do::Into(id, into) => {
            if ed.p.folder_fits(id, into) {
                ed.edit().folders.iter_mut().filter(|f| f.id == id).for_each(|f| f.inside = into);
            }
        }
        Do::File(m, into) => {
            let mine = ed.those(m);
            put(ed, &mine, into);
        }
        Do::Drop(into) => {
            let files = std::mem::take(&mut ed.dropped);
            let was = std::mem::replace(&mut ed.folder, into);
            ed.import(files, None);
            ed.folder = was;
        }
    }
}

fn put(ed: &mut Editor, files: &BTreeSet<Id>, into: Id) {
    ed.edit().media.iter_mut().filter(|m| files.contains(&m.id)).for_each(|m| m.filed.folder = into);
    if !files.is_empty() {
        // they are not in sight any more
        ed.multicam.picked.clear();
    }
}

impl Editor {
    /// this file, or all that are chosen when it is one of them
    pub fn those(&self, m: Id) -> BTreeSet<Id> {
        let picked = &self.multicam.picked;
        if picked.contains(&m) { picked.clone() } else { [m].into() }
    }

    /// the folder the library shows, 0 when it is gone
    pub fn open_folder(&self) -> Id {
        self.p.folder(self.folder).map_or(0, |f| f.id)
    }
}

/// what was let go over a place that stands for the folder `into`
fn landed(ed: &Editor, ui: &Ui, r: &Response, into: Id, paint: &Painter) -> Option<Do> {
    let folder = r.dnd_hover_payload::<Carried>().filter(|c| ed.p.folder_fits(c.0, into));
    let outside = r.contains_pointer() && ui.input(|i| !i.raw.hovered_files.is_empty());
    if folder.is_some() || r.dnd_hover_payload::<Id>().is_some() || outside {
        paint.rect_stroke(r.rect, theme::ROUND, egui::Stroke::new(2.0, theme::accent()), StrokeKind::Inside);
    }
    // asking for the wrong kind throws away what is carried
    if r.dnd_hover_payload::<Carried>().is_some() {
        return r.dnd_release_payload::<Carried>().map(|c| Do::Into(c.0, into));
    }
    if r.dnd_hover_payload::<Id>().is_some() {
        return r.dnd_release_payload::<Id>().map(|m| Do::File(*m, into));
    }
    let over = ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| r.rect.contains(p));
    (over && !ed.dropped.is_empty()).then_some(Do::Drop(into))
}

/// the way back, over the files of a folder
pub fn way(ed: &Editor, ui: &mut Ui) -> Option<Do> {
    let here = ed.p.folder(ed.open_folder())?;
    let line = ui.allocate_space(vec2(ui.available_width() - 4.0, theme::ROW)).1;
    let r = ui.interact(line, egui::Id::unique("folder way"), Sense::click());
    let up = ed.p.folder(here.inside).map(|f| tf!("Back to the folder {}", widgets::seen(&f.name)));
    let hint = up.unwrap_or(t!("Back to all files").into());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("Back")));
    let paint = ui.painter().with_clip_rect(line);
    widgets::under(&paint, line, &r, false, theme::PANEL);
    icons::paint(&paint, line.left_center() + vec2(12.0, 0.0), icons::ARROW_LEFT, icons::SIZE, theme::TEXT, false);
    let names: Vec<String> = ed.p.way_to(here.id).iter().filter_map(|id| ed.p.folder(*id)).map(|f| f.name.clone()).collect();
    elide(
        &paint,
        line.left_center() + vec2(26.0, 0.0),
        line.width() - 30.0,
        &names.join(" / "),
        theme::strong(theme::BODY.size),
        theme::TEXT,
    );
    let hit = landed(ed, ui, &r, here.inside, &paint);
    hit.or(r.on_hover_text(hint).clicked().then_some(Do::Open(here.inside)))
}

/// all files in it and in the folders inside
fn files(p: &Project, id: Id) -> Vec<&Media> {
    p.media.iter().filter(|m| m.filed.folder != 0 && p.way_to(m.filed.folder).contains(&id) && !p.stands_in(m.id)).collect()
}

pub fn card(ed: &Editor, ui: &mut Ui, f: &Folder, list: bool, rect: Rect) -> Option<Do> {
    let r = ui.interact(rect, egui::Id::unique(("folder", f.id)), Sense::click_and_drag());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &f.name));
    let paint = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let mine = files(&ed.p, f.id);
    let count = match mine.len() {
        0 => t!("Empty").to_string(),
        1 => t!("1 file").into(),
        n => tf!("{n} files"),
    };
    let small = theme::SMALL;
    if list {
        if r.contains_pointer() {
            paint.rect_filled(rect, theme::ROUND, theme::RAISED);
        }
        icons::paint(&paint, rect.left_center() + vec2(23.5, 0.0), icons::FOLDER, 18.0, theme::TEXT, true);
        let right = paint.text(rect.right_center() - vec2(4.0, 0.0), egui::Align2::RIGHT_CENTER, count, small, theme::DIM).left() - 8.0;
        elide(&paint, rect.left_center() + vec2(52.0, 0.0), right - rect.left() - 52.0, &f.name, theme::BODY, theme::TEXT);
    } else {
        let pic = Rect::from_min_size(rect.min, vec2(rect.width(), rect.height() - 34.0));
        inside(ed, &paint, pic, &mine);
        if r.contains_pointer() {
            ring(&paint, pic, false);
        }
        icons::paint(&paint, pos2(pic.left() + 7.0, pic.bottom() + 10.0), icons::FOLDER, 14.0, theme::DIM, true);
        elide(&paint, pos2(pic.left() + 18.0, pic.bottom() + 10.0), rect.width() - 18.0, &f.name, theme::BODY, theme::TEXT);
        paint.text(pos2(pic.left(), pic.bottom() + 25.0), egui::Align2::LEFT_CENTER, count, small, theme::DIM);
    }
    r.dnd_set_drag_payload(Carried(f.id));
    if r.dragged()
        && let Some(p) = ui.ctx().pointer_latest_pos()
    {
        ghost(ui.ctx(), p, &f.name, |paint, r| inside(ed, paint, r, &mine));
    }
    let mut run = landed(ed, ui, &r, f.id, &paint);
    if r.double_clicked() {
        run = Some(Do::Open(f.id));
    }
    r.context_menu(|ui| {
        for (name, what) in [(t!("Open"), Do::Open(f.id)), (t!("Rename"), Do::Name(f.id)), (Action::RoughCut.name(), Do::Rough(f.id))] {
            if ui.button(name).clicked() {
                run = Some(what);
                ui.close();
            }
        }
        if let Some(into) = choose(ed, ui, f.inside, |into| ed.p.folder_fits(f.id, into)) {
            run = Some(Do::Into(f.id, into));
        }
        if ui.button(t!("Remove folder")).on_hover_text(t!("What is in it stays in the project")).clicked() {
            run = Some(Do::Remove(f.id));
            ui.close();
        }
    });
    run
}

/// the first four files of a folder
fn inside(ed: &Editor, paint: &Painter, rect: Rect, mine: &[&Media]) {
    paint.rect_filled(rect, theme::ROUND, theme::RAISED);
    if mine.is_empty() {
        return icons::paint(paint, rect.center(), icons::FOLDER, 28.0, theme::DIM, true);
    }
    let size = (rect.size() - vec2(9.0, 9.0)) / 2.0;
    for (i, m) in mine.iter().take(4).enumerate() {
        let at = rect.min + vec2(3.0 + (i % 2) as f32 * (size.x + 3.0), 3.0 + (i / 2) as f32 * (size.y + 3.0));
        picture(ed, paint, Rect::from_min_size(at, size), m, None);
    }
}

/// a menu with all folders, `now` is where it lies already
pub fn choose(ed: &Editor, ui: &mut Ui, now: Id, fits: impl Fn(Id) -> bool) -> Option<Id> {
    if ed.p.folders.is_empty() {
        return None;
    }
    let mut hit = None;
    ui.menu_button(t!("Move to folder"), |ui| {
        widgets::long_menu(ui, |ui| {
            ui.set_min_width(180.0);
            let mut all: Vec<(String, Id)> = ed.p.folders.iter().map(|f| (path(&ed.p, f.id), f.id)).collect();
            all.sort_by_cached_key(|f| f.0.to_lowercase());
            for (name, id) in [(t!("No folder").to_string(), 0)].into_iter().chain(all) {
                if ui.add_enabled(id != now && fits(id), egui::Button::new(widgets::seen(&name))).clicked() {
                    hit = Some(id);
                    ui.close();
                }
            }
        });
    });
    hit
}

/// "Day 1 / Camera A"
pub fn path(p: &Project, id: Id) -> String {
    p.way_to(id).iter().filter_map(|id| p.folder(*id)).map(|f| f.name.as_str()).collect::<Vec<_>>().join(" / ")
}

/// said where no file is left to show, with the way out
pub fn nothing(ui: &mut Ui, filtered: bool) -> bool {
    ui.add_space(8.0);
    ui.label(
        RichText::new(if filtered {
            t!("No file fits this search")
        } else {
            t!("This folder is empty. Drop files here, or drag some in from the list")
        })
        .weak()
        .color(Color32::PLACEHOLDER),
    );
    filtered && ui.button(t!("Show all files")).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Gpu, Renderer};

    #[test]
    fn chosen_files_go_into_a_folder_together_and_back_with_one_undo() {
        let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
        let mut p = Project::default();
        for (id, name) in [(1, "a.wav"), (2, "b.wav"), (3, "c.wav")] {
            p.media.push(Media { id, name: name.into(), path: name.into(), audio: true, dur: 1.0, ..Default::default() });
        }
        p.next_id = 4;
        ed.replace_project(p, None);
        ed.multicam.picked = [1, 3].into();
        run(&mut ed, Do::NewFor(3));
        ed.settle();
        let id = ed.p.folders[0].id;
        let lie = |ed: &Editor| ed.p.media.iter().map(|m| m.filed.folder).collect::<Vec<_>>();
        assert_eq!(lie(&ed), [id, 0, id]);
        run(&mut ed, Do::Open(id));
        run(&mut ed, Do::New);
        ed.settle();
        assert_eq!((ed.p.folders[1].inside, ed.p.folders[1].name.as_str()), (id, "Folder 2"));
        let within = ed.p.folders[1].id;
        run(&mut ed, Do::Into(id, within));
        run(&mut ed, Do::File(2, id));
        ed.settle();
        assert_eq!((ed.p.folder(id).unwrap().inside, lie(&ed)), (0, vec![id; 3]));
        assert_eq!(ed.steps().0.last().unwrap(), &"Moved b.wav into Folder 1");
        [(); 3].into_iter().for_each(|_| ed.undo());
        assert_eq!((lie(&ed), ed.p.folders.len(), ed.open_folder()), (vec![0; 3], 0, 0), "the open folder is gone as well");
    }
}
