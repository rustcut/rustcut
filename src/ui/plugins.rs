//! The plugins for sound that somebody has added, and the menu that puts them on a strip or a clip. How they run is in plugins/.
use crate::audio::Whose;
use crate::lock::Mutex;
use crate::model::*;
use crate::plugins::{self, About, Hold, No, Param};
use crate::ui::editor::Msg;
use crate::ui::settings::config_dir;
use crate::ui::widgets::{big, main, seen, window};
use crate::ui::{Editor, mixer, theme};
use eframe::egui::{RichText, Ui};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Serialize, Deserialize)]
struct File {
    path: PathBuf,
    plugins: Vec<About>,
}

static ALL: Mutex<Vec<File>> = Mutex::new(vec![]);

fn file() -> PathBuf {
    config_dir().join("plugins.json")
}

/// "clap:" and what its maker calls it, that is how projects name it
// stays English
fn whole(id: &str) -> String {
    format!("clap:{id}")
}

/// Read the list, at the start.
pub fn load() {
    let all: Vec<File> = std::fs::read(file()).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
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
            replace_file(&file(), &text).map_err(|e| plain(&e))?;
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
                    Ok(e) => Msg::Do(Box::new(move |ed| mixer::put_effect(ed, whose, e))),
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

/// The secret with which this computer knows its own projects again, see model/plugin.rs. Before one is opened.
pub fn secret() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let file = config_dir().join("plugins.key");
        let two = |t: String| t.trim().split_once(' ').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
        let there = std::fs::read_to_string(&file).ok().and_then(two);
        set_secret(there.unwrap_or_else(|| {
            let new = new_secret();
            // the folder is closed to others. Without the file the projects of today are those of a stranger tomorrow
            _ = replace_file(&file, format!("{} {}", new.0, new.1).as_bytes());
            new
        }));
    });
}

#[derive(Default)]
pub struct State {
    /// the project that was looked at, and whether its question is open
    seen: usize,
    asks: bool,
    /// one that only answers questions, for the settings that are open. Which plugin with which state, and when it was needed last
    desk: Option<((Plugin, Option<u64>), Hold, Instant)>,
}

/// all values of a plugin, None when there is none to ask, or not yet
pub fn list(ed: &mut Editor, e: &Effect) -> Option<Arc<Vec<Param>>> {
    let which = (Plugin { delay: 0, ..*e.plugin()? }, e.state.as_ref().map(PluginState::id));
    if ed.plugins.desk.as_ref().is_none_or(|d| d.0 != which) {
        ed.plugins.desk = Some((which, plugins::hold(&which.0, e.state.as_ref(), &[]).ok()?, Instant::now()));
    }
    let desk = ed.plugins.desk.as_mut()?;
    desk.2 = Instant::now();
    let list = desk.1.list();
    if list.is_none() && !matches!(desk.1.state(), Err(No::Broken(_))) {
        ed.ctx.request_repaint_after(Duration::from_millis(50));
    }
    list
}
/// what the plugin of `list` writes for a value
pub fn words(ed: &Editor, of: &Value, v: f32) -> Option<String> {
    let words = ed.plugins.desk.as_ref()?.1.words(of.key.parse().ok()?, v);
    if words.is_none() {
        ed.ctx.request_repaint_after(Duration::from_millis(20));
    }
    words.filter(|w| !w.is_empty()).map(|w| tidy(&w))
}

/// Many write every number with six places.
fn tidy(words: &str) -> String {
    let end = words.find(|c: char| !c.is_ascii_digit() && !"-+.".contains(c)).unwrap_or(words.len());
    let (number, unit) = words.split_at(end);
    let places = number.split_once('.').map_or(0, |p| p.1.len());
    match number.parse::<f64>() {
        Ok(n) if places > 2 => {
            let short = format!("{n:.*}", if n.abs() < 10.0 { 2 } else { 1 });
            short.trim_end_matches('0').trim_end_matches('.').to_string() + unit
        }
        _ => words.into(),
    }
}

#[test]
fn numbers_of_a_plugin_are_short() {
    for (long, short) in [
        ("80.000000", "80"),
        ("0.400000", "0.4"),
        ("-12.34567 dB", "-12.3 dB"),
        ("16000.000000", "16000"),
        ("Sine", "Sine"),
        ("1.5 kHz", "1.5 kHz"),
        ("3.14159", "3.14"),
        ("C#4", "C#4"),
        ("", ""),
    ] {
        assert_eq!(tidy(long), short);
    }
}

/// In every picture: what went wrong with one, ending those nobody uses, and the question about those of a stranger.
pub fn tick(ed: &mut Editor) {
    plugins::news().into_iter().for_each(|n| ed.complain(n));
    plugins::tidy();
    if ed.plugins.desk.as_ref().is_some_and(|d| d.2.elapsed() > Duration::from_secs(5)) {
        ed.plugins.desk = None;
    }
    let now = ed.opened();
    if std::mem::replace(&mut ed.plugins.seen, now) != now {
        ed.plugins.asks = !ed.p.strange_plugins().is_empty();
    }
    if ed.plugins.asks {
        question(ed);
    }
}

fn question(ed: &mut Editor) {
    let all = ed.p.strange_plugins();
    let (mut open, mut yes) = (!all.is_empty(), false);
    window(&ed.ctx.clone(), t!("This project uses plugins"), "strange plugins", &mut open, 460.0, None, |ui| {
        for p in &all {
            ui.label(seen(&p.of.name)).on_hover_text(seen(&p.of.maker));
        }
        ui.add_space(6.0);
        ui.label(t!("The project was made on another computer. It has settings in it that your plugins would read, and a plugin can do what any program can. Switch them on when you trust whoever sent it."));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            yes = ui.add(main("Switch them on")).clicked();
            if ui.add(big("Leave them off")).on_hover_text(t!("You hear the project without them, and they stay in it")).clicked() {
                ed.plugins.asks = false;
            }
        });
    });
    if yes {
        ed.p.allow_plugins();
        // now it differs from its file, so the yes is saved with it
        ed.in_every_step(|p| Some(p.marked()));
    }
    ed.plugins.asks &= open && !yes;
}

/// Why the plugin with these settings is not heard, in the window of the effect.
pub fn trouble(ed: &mut Editor, ui: &mut Ui, e: &Effect) {
    let Some(p) = e.plugin() else { return };
    let Some(no) = plugins::trouble(p, e.state.as_ref()) else { return };
    let text = match no {
        No::Missing => t!("It is not installed here, so you hear the sound without it. It stays in the project."),
        No::Stranger => t!("The project comes from another computer, and nobody has switched its plugins on."),
        _ => t!("It has crashed or was too slow, so it is off while you play."),
    };
    ui.label(RichText::new(text).color(theme::KEY));
    if no == No::Stranger && ui.add(big("Switch them on...")).clicked() {
        ed.plugins.asks = true;
    }
}
