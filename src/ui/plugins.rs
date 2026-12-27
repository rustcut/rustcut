//! The plugins for sound that somebody has added, and the menu that puts them on a strip or a clip. How they run is in plugins/.
use crate::audio::Whose;
use crate::lock::Mutex;
use crate::model::*;
use crate::plugins::{self, About};
use crate::ui::editor::Msg;
use crate::ui::settings::config_dir;
use crate::ui::{Editor, mixer};
use eframe::egui::Ui;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Serialize, Deserialize)]
struct File {
    path: PathBuf,
    plugins: Vec<About>,
}

static ALL: Mutex<Vec<File>> = Mutex::new(vec![]);

fn list() -> PathBuf {
    config_dir().join("plugins.json")
}

/// "clap:" and what its maker calls it, that is how projects name it
// stays English
fn whole(id: &str) -> String {
    format!("clap:{id}")
}

/// Read the list, at the start.
pub fn load() {
    let all: Vec<File> = std::fs::read(list()).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
    all.iter().for_each(know);
    *ALL.lock().unwrap() = all;
}
fn know(f: &File) {
    f.plugins.iter().for_each(|p| plugins::know(&whole(&p.id), &p.id, &f.path));
}

fn add(ed: &Editor) {
    ed.spawn(|| {
        let Some(path) = rfd::FileDialog::new().add_filter("CLAP", &["clap"]).pick_file() else {
            return Msg::Do(Box::new(|_| ()));
        };
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        Msg::Said(plugins::look_into(&path).map_err(|e| format!("{name}: {e}")).and_then(|plugins| {
            let f = File { path, plugins };
            know(&f);
            let mut all = ALL.lock().unwrap();
            all.retain(|o| o.path != f.path);
            all.push(f);
            let text = serde_json::to_vec_pretty(&*all).map_err(|e| e.to_string())?;
            replace_file(&list(), &text).map_err(|e| plain(&e))?;
            Ok(tf!("{name} is among the plugins now"))
        }))
    });
}

/// The part of the menu "+ Effect". A click loads the plugin first, so nothing stands in the list that does not work.
pub fn menu(ed: &mut Editor, ui: &mut Ui, whose: Whose) {
    ui.menu_button(t!("Plugins"), |ui| {
        ui.set_min_width(190.0);
        let mut all: Vec<About> = ALL.lock().unwrap().iter().flat_map(|f| f.plugins.clone()).collect();
        all.sort_by_key(|a| a.name.to_lowercase());
        for a in all {
            if ui.button(&a.name).on_hover_text(&a.maker).clicked() {
                let p = Plugin::new(&whole(&a.id), &a.name, &a.maker);
                ed.spawn_here(move || match plugins::ready(p) {
                    Ok(p) => Msg::Do(Box::new(move |ed| mixer::put_effect(ed, whose, Fx::Plugin(p)))),
                    Err(e) => Msg::Said(Err(e)),
                });
                ui.close();
            }
        }
        if !ALL.lock().unwrap().is_empty() {
            ui.separator();
        }
        if ui.button(t!("Add a CLAP plugin...")).clicked() {
            add(ed);
            ui.close();
        }
        ui.weak(t!("A plugin is a program of somebody else. Add only those you trust."));
    });
}

/// In every picture: what went wrong with one, and ending those nobody uses.
pub fn tick(ed: &mut Editor) {
    plugins::news().into_iter().for_each(|n| ed.complain(n));
    plugins::tidy();
}
