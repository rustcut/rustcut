//! After an export: the way to the upload pages, with title and description ready to paste. rustcut sends nothing itself, the
//! browser does, so it needs no account and no key. docs/UPLOAD.md has what a real upload would take.
use super::{open_page, show_in_folder};
use crate::export::Settings;
use crate::model::{Project, credit_text, youtube};
use crate::ui::{Editor, theme};
use eframe::egui::Ui;
use std::path::Path;

const SITES: [(&str, &str); 3] = [
    ("YouTube", "https://www.youtube.com/upload"),
    ("TikTok", "https://www.tiktok.com/tiktokstudio/upload"),
    // it has no page of its own for that, only a button on this one
    ("Instagram", "https://www.instagram.com/"),
];

/// Chapters as YouTube reads them, when it would take them, and who has to be named. Often empty.
fn description(p: &Project, range: Option<(i64, i64)>) -> String {
    let (from, to) = range.unwrap_or((0, p.duration()));
    let (chapters, trouble) = youtube(&p.chapters(from, to), to - from, p.fps);
    let credits = p.credits(p.open);
    let credits = if credits.is_empty() { String::new() } else { credit_text(&credits) };
    let parts = [if trouble.is_none() { chapters } else { String::new() }, credits];
    parts.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n")
}

pub(super) fn row(ed: &mut Editor, ui: &mut Ui, p: &Project, set: &Settings, path: &Path) {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    ui.horizontal_wrapped(|ui| {
        ui.set_min_height(theme::ROW);
        ui.weak(t!("Upload it to"));
        for (site, page) in SITES {
            let hint = t!("Opens the upload page in your browser and shows the file in its folder. rustcut itself sends nothing");
            if ui.button(site).on_hover_text(hint).clicked() {
                show_in_folder(path);
                open_page(page);
                ed.say(if site == "Instagram" {
                    tf!("Press Create in Instagram, then drag {name} from the folder into the page")
                } else {
                    tf!("Drag {name} from the folder into the page")
                });
            }
        }
        ui.add_space(12.0);
        if ui.button(t!("Copy title")).clicked() {
            ui.ctx().copy_text(path.file_stem().unwrap_or_default().to_string_lossy().into_owned());
            ed.say("Copied");
        }
        let text = description(p, set.range);
        let r = ui.add_enabled(!text.is_empty(), eframe::egui::Button::new(t!("Copy description")));
        let r = r.on_disabled_hover_text(t!("Markers become chapters in it, three or more, and sounds that need credit are named"));
        if r.on_hover_text(&text).clicked() {
            ui.ctx().copy_text(text);
            ed.say("Copied");
        }
    });
}

#[test]
fn the_description_has_chapters_and_credits() {
    use crate::model::*;
    let mut p = Project { magnetic: false, next_id: 10, ..Default::default() };
    p.tracks[0].clips.push(Clip::new(1, Kind::Text(TextStyle::default()), 0, 1800));
    assert_eq!(description(&p, None), "");
    let marker = |t: i64, name: &str| Marker { t, name: name.into(), ..Default::default() };
    p.markers = vec![marker(0, "Start"), marker(600, "Middle")];
    assert_eq!(description(&p, None), "", "two chapters are none for YouTube");
    p.markers.push(marker(1200, "End"));
    let credit =
        Credit { pack: "a/b.ogg".into(), name: "Hum".into(), by: "Bea".into(), licence: Licence::By, version: "4.0".into(), id: 0 };
    p.media = vec![Media { id: 5, path: "/none.ogg".into(), dur: 2.0, audio: true, credit: Some(credit), ..Default::default() }];
    let (kind, c) = p.clip_from(5, 0).unwrap();
    p.place(kind, c);
    let all = description(&p, None);
    assert!(all.starts_with("0:00 Start\n0:20 Middle\n0:40 End\n\nShared for rustcut:\n\"Hum\" by Bea, https://github.com/"), "{all}");
    // of a part only the credits are left
    assert!(description(&p, Some((0, 900))).starts_with("Shared for rustcut:"));
}
