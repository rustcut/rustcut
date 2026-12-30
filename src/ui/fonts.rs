//! The list to choose a font from, with those one likes on top, and fonts from files. They are copied into a folder next to the
//! settings, so they are there in every project.
use crate::model::*;
use crate::ui::editor::Msg;
use crate::ui::library::text_texture;
use crate::ui::settings::config_dir;
use crate::ui::widgets::{icon_at, icons};
use crate::ui::{Editor, picked, theme};
use eframe::egui::{self, Align2, Button, Color32, Rect, ScrollArea, Sense, TextEdit, Ui, pos2, vec2};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const ENDINGS: [&str; 3] = ["ttf", "otf", "ttc"];
/// how many of those used last are shown
const LAST: usize = 5;
pub const DEFAULT: &str = "Default";

/// Was the folder read? Before that nobody knows which fonts are missing.
static LOADED: AtomicBool = AtomicBool::new(false);

fn folder() -> PathBuf {
    config_dir().join("presets").join("fonts")
}

pub fn is_font(path: &Path) -> bool {
    path.extension().is_some_and(|e| ENDINGS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

fn read(path: &Path) -> Result<FontFile, String> {
    if std::fs::metadata(path).map_err(|e| plain(&e))?.len() > FONT_BYTES as u64 {
        return Err(t!("the file is too large").into());
    }
    read_font(std::fs::read(path).map_err(|e| plain(&e))?)
}

/// Those in the folder. Takes a while when there are many.
pub fn load() {
    let all = std::fs::read_dir(folder()).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| is_font(p));
    all.for_each(|p| read(&p).into_iter().for_each(|f| add_font(f, &p)));
    LOADED.store(true, Ordering::Relaxed);
}

/// Copies a file into the folder, unless it is in there already.
fn keep(from: &Path, dir: &Path) -> Result<(FontFile, PathBuf), String> {
    let name = from.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let font = read(from).map_err(|e| format!("{name}: {e}"))?;
    let ending = from.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let write = || -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(dir)?;
        for i in 1.. {
            let to = dir.join(if i == 1 { format!("{name}.{ending}") } else { format!("{name} {i}.{ending}") });
            if !to.exists() {
                replace_file(&to, &font.bytes)?;
                return Ok(to);
            }
            if std::fs::read(&to)? == *font.bytes {
                return Ok(to);
            }
        }
        unreachable!()
    };
    let path = write().map_err(|e| format!("{name}: {}", plain(&e)))?;
    Ok((font, path))
}

/// Fonts from these files, for good. The texts `on` get the first one.
pub fn add(ed: &mut Editor, files: Vec<PathBuf>, on: BTreeSet<Id>) {
    ed.spawn_here(move || {
        let (good, bad): (Vec<_>, Vec<_>) = files.iter().map(|f| keep(f, &folder())).partition(|r| r.is_ok());
        let good: Vec<_> = good.into_iter().flatten().collect();
        good.iter().for_each(|(f, path)| add_font(f.clone(), path));
        Msg::Do(Box::new(move |ed| {
            // a folder full of something else would fill the window
            bad.into_iter().filter_map(|b| b.err()).take(3).for_each(|e| ed.complain(e));
            let Some((first, _)) = good.first() else { return };
            let name = first.names[0].clone();
            match good.len() {
                1 if first.travels => ed.say(tf!("{name} is in the list of fonts now. Projects that use it take it along")),
                1 => ed.say(tf!("{name} is in the list of fonts now. It may not be passed on, so projects only remember its name")),
                n => ed.say(tf!("{n} fonts are in the list now")),
            }
            if !on.is_empty() {
                used(ed, &name);
                put(ed, &on, &name);
            }
        }))
    });
}

pub fn put(ed: &mut Editor, on: &BTreeSet<Id>, name: &str) {
    let part = picked::now(ed).filter(|n| *on == [n.0].into()).map(|n| n.1);
    for c in ed.edit().tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| on.contains(&c.id) && c.is_written()) {
        if let Kind::Text(s) = &mut c.kind {
            s.give(part.as_ref(), |s| s.font = name.into(), |o, mine| o.font = mine.then(|| name.into()));
        }
    }
}

fn used(ed: &mut Editor, name: &str) {
    if name.is_empty() {
        return;
    }
    let last = &mut ed.settings.used_fonts;
    last.retain(|f| f != name);
    last.insert(0, name.into());
    last.truncate(LAST);
    ed.save_settings();
}

/// In every picture, before anything is drawn: takes in what came or went, and says once which fonts a project lacks.
pub fn tick(ed: &mut Editor) {
    ed.renderer.renew_fonts();
    if ed.fonts_told == Some(ed.opened()) || !LOADED.load(Ordering::Relaxed) {
        return;
    }
    ed.fonts_told = Some(ed.opened());
    let p = ed.p.clone();
    let wanted = p.font_names();
    if wanted.is_empty() {
        return;
    }
    let have = ed.renderer.fonts();
    let lost: Vec<&str> = wanted.into_iter().filter(|f| !have.iter().any(|h| h == f)).collect();
    match lost[..] {
        [] => {}
        [name] => ed.complain(tf!("The font {name} is not on this computer. Another one stands in for it until you add its file")),
        _ => {
            let names = lost.join(", ");
            ed.complain(tf!("These fonts are not on this computer: {names}. Others stand in for them until you add their files"));
        }
    }
}

/// All there are, by name.
pub fn all(ed: &Editor, ui: &Ui) -> Arc<Vec<String>> {
    let id = egui::Id::unique(("font list", font_files_changed()));
    ui.data(|d| d.get_temp(id)).unwrap_or_else(|| {
        let all = Arc::new(ed.renderer.fonts());
        ui.data_mut(|d| d.insert_temp(id, all.clone()));
        all
    })
}

enum Line<'a> {
    Head(&'static str),
    Font(&'a str),
}

/// What is in the list, those one looks for first on top.
fn lines<'a>(all: &'a [String], own: &[FontFile], liked: &[String], last: &[String], word: &str) -> Vec<Line<'a>> {
    let of = |some: &dyn Fn(&str) -> bool| all.iter().map(|f| &f[..]).filter(|f| some(f)).collect::<Vec<_>>();
    let likes = |f: &str| liked.iter().any(|l| l == f);
    let low = crate::lang::low(word.trim());
    if !low.is_empty() {
        let hits = |f: &str| crate::lang::low(f).contains(&low);
        let (first, rest) = (of(&|f| likes(f) && hits(f)), of(&|f| !likes(f) && hits(f)));
        return first.into_iter().chain(rest).map(Line::Font).collect();
    }
    let mut recent = of(&|f| last.iter().any(|l| l == f));
    recent.sort_by_key(|f| last.iter().position(|l| l == f));
    let files = of(&|f| own.iter().any(|o| o.names.iter().any(|n| n == f)));
    let parts = [(t!("Favourites"), of(&likes)), (t!("Recently used"), recent), (t!("From files"), files)];
    let mut out = vec![Line::Font("")];
    for (name, fonts) in parts.into_iter().filter(|p| !p.1.is_empty()) {
        out.push(Line::Head(name));
        out.extend(fonts.into_iter().map(Line::Font));
    }
    if out.len() > 1 {
        out.push(Line::Head(t!("All fonts")));
    }
    out.extend(all.iter().map(|f| Line::Font(f)));
    out
}

/// The inside of the menu of fonts, for the texts `on`. `now` is the one they have, None when they differ. `opened`: just now.
/// Returns the one that was clicked, empty for the default.
pub fn list(ed: &mut Editor, ui: &mut Ui, now: Option<&str>, on: &BTreeSet<Id>, opened: bool) -> Option<String> {
    ui.spacing_mut().button_padding = vec2(8.0, 4.0);
    let find = egui::Id::unique("font search");
    let mut word: String = ui.data(|d| d.get_temp(find)).filter(|_| !opened).unwrap_or_default();
    let r = ui.add(TextEdit::singleline(&mut word).hint_text(t!("Search fonts")).desired_width(f32::INFINITY));
    if opened {
        r.request_focus();
    }
    let (all, own) = (all(ed, ui), font_files());
    let lines = lines(&all, &own, &ed.settings.liked_fonts.clone(), &ed.settings.used_fonts.clone(), &word);
    ui.data_mut(|d| d.insert_temp(find, word));
    if lines.is_empty() {
        ui.weak(t!("No font with that name"));
    }
    let mut hit = None;
    ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show_rows(ui, theme::BAR, lines.len(), |ui, rows| {
        for i in rows {
            let font = match lines[i] {
                Line::Head(name) => {
                    let rect = ui.allocate_exact_size(vec2(ui.available_width(), theme::BAR), Sense::hover()).0;
                    let at = rect.left_bottom() + vec2(8.0, -6.0);
                    ui.painter().text(at, Align2::LEFT_BOTTOM, t!(name), theme::SMALL, theme::DIM);
                    continue;
                }
                Line::Font(f) => f,
            };
            if ui.push_id(i, |ui| line(ed, ui, font, now == Some(font), &own)).inner {
                hit = Some(font.to_string());
            }
        }
    });
    ui.separator();
    let hint = t!("A .ttf, .otf or .ttc file. Dropping it on the window works too");
    if ui.button(t!("Font from a file...")).on_hover_text(hint).clicked() {
        let on = on.clone();
        ed.spawn_here(move || {
            let files = rfd::FileDialog::new().add_filter(t!("Fonts"), &["ttf", "otf", "ttc", "TTF", "OTF", "TTC"]).pick_files();
            Msg::Do(Box::new(move |ed| files.into_iter().for_each(|f| add(ed, f, on.clone()))))
        });
        ui.close();
    }
    if let Some(f) = &hit {
        used(ed, f);
    }
    hit
}

/// one font in its own letters, with its star. True when it was clicked
fn line(ed: &mut Editor, ui: &mut Ui, font: &str, on: bool, own: &[FontFile]) -> bool {
    let r = ui.add(Button::selectable(on, "").min_size(vec2(ui.available_width(), theme::BAR)));
    let name = if font.is_empty() { t!(DEFAULT) } else { font };
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let rect = r.rect.shrink2(vec2(8.0, 0.0));
    if font.is_empty() {
        ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, name, theme::BODY, theme::TEXT);
        return r.on_hover_text(name).clicked();
    }
    sample(ed, ui, rect.with_max_x(rect.right() - 24.0), font);
    let liked = ed.settings.liked_fonts.iter().any(|f| f == font);
    let star = Rect::from_min_max(pos2(r.rect.right() - 26.0, r.rect.top()), r.rect.max);
    if liked || ui.rect_contains_pointer(r.rect) {
        let hint = if liked { t!("Remove from favourites") } else { t!("Add to favourites") };
        if icon_at(ui, star, r.id.with("star"), icons::STAR, Some(liked), &format!("{hint}: {font}")).on_hover_text(hint).clicked() {
            if liked {
                ed.settings.liked_fonts.retain(|f| f != font)
            } else {
                ed.settings.liked_fonts.push(font.into())
            }
            ed.save_settings();
        }
    }
    let Some(file) = own.iter().find(|f| f.names.iter().any(|n| n == font)) else { return r.on_hover_text(name).clicked() };
    if let Some(path) = &file.path {
        r.context_menu(|ui| {
            if ui.button(tf!("Delete {name} for good")).clicked() {
                match std::fs::remove_file(path) {
                    Ok(()) => remove_font(path),
                    Err(e) => ed.complain(tf!("Could not delete {name}: {}", plain(&e))),
                }
                ui.close();
            }
        });
    }
    let about = match (&file.path, file.travels) {
        (None, _) => t!("It came with a project"),
        (_, true) => t!("From a file, projects that use it take it along"),
        _ => t!("From a file. It may not be passed on, so projects only remember its name"),
    };
    r.on_hover_text(format!("{name}\n{about}")).clicked()
}

/// the name of a font in its own letters
pub fn sample(ed: &mut Editor, ui: &Ui, rect: Rect, font: &str) {
    let look = TextStyle { text: font.into(), font: font.into(), size: 80.0, bold: false, align: -1, ..Default::default() };
    let tex = text_texture(ed, ui, egui::Id::unique(("font sample", font, font_files_changed())), &look);
    // a line of 80 on a canvas 1080 high is 40 pixels here
    let size = tex.resolution_vec2() * (15.0 / 40.0);
    let size = size * (rect.width() / size.x).min((rect.height() + 6.0) / size.y).min(1.0);
    let at = Rect::from_min_size(pos2(rect.left(), rect.center().y - size.y / 2.0), size);
    ui.painter().image(tex.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::font_file::tests::font;

    #[test]
    fn a_font_is_kept_once_and_replaces_no_other() {
        let d = crate::media::tests::dir("fonts");
        let to = d.join("to");
        let file = d.join("Żółty.TTF");
        std::fs::write(&file, font("Keeped", 0)).unwrap();
        let path = keep(&file, &to).unwrap().1;
        assert_eq!((keep(&file, &to).unwrap().1, path.file_name().unwrap().to_str().unwrap()), (path.clone(), "Żółty.ttf"));
        std::fs::write(&file, font("Others", 0)).unwrap();
        let (f, second) = keep(&file, &to).unwrap();
        assert_eq!((&f.names[..], second.file_name().unwrap().to_str().unwrap()), (&["Others".to_string()][..], "Żółty 2.ttf"));
        assert_eq!(*read(&second).unwrap().bytes, font("Others", 0));
        std::fs::write(&file, "hello").unwrap();
        assert!(keep(&file, &to).unwrap_err().starts_with("Żółty: this is not a font"));
        assert_eq!(std::fs::read_dir(&to).unwrap().count(), 2);
        crate::media::tests::clear(&d);
    }

    #[test]
    fn what_one_likes_is_on_top() {
        let all: Vec<String> = ["Arial", "Bodoni", "Courier", "Didot"].map(Into::into).into();
        let some = |f: &[&str]| f.iter().map(|f| f.to_string()).collect::<Vec<_>>();
        let shown = |liked: &[&str], last: &[&str], word: &str| -> Vec<String> {
            let name = |l: &Line| match l {
                Line::Head(h) => format!("# {h}"),
                Line::Font(f) => f.to_string(),
            };
            lines(&all, &[], &some(liked), &some(last), word).iter().map(name).collect()
        };
        assert_eq!(shown(&[], &[], ""), ["", "Arial", "Bodoni", "Courier", "Didot"]);
        assert_eq!(
            shown(&["Didot", "gone"], &["Courier", "Arial"], ""),
            ["", "# Favourites", "Didot", "# Recently used", "Courier", "Arial", "# All fonts", "Arial", "Bodoni", "Courier", "Didot"]
        );
        assert_eq!(shown(&["Didot"], &["Arial"], " DO "), ["Didot", "Bodoni"]);
    }
}
