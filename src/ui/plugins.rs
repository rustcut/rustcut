//! The plugins for sound on this computer: looking for them, the window with all of them, and the menu that puts one on a strip or
//! a clip. How they run is in plugins/.
use crate::audio::Whose;
use crate::lock::Mutex;
use crate::model::*;
use crate::plugins::{self, About, Hold, No, Param};
use crate::ui::editor::Msg;
use crate::ui::fetching::bar;
use crate::ui::settings::config_dir;
use crate::ui::widgets::{big, empty, icons, main, seen, window};
use crate::ui::{Editor, mixer, theme};
use eframe::egui::containers::menu::{MenuConfig, SubMenuButton};
use eframe::egui::{self, Align, Button, Context, Layout, PopupCloseBehavior, RichText, ScrollArea, TextEdit, Ui, vec2};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// What is known of plugins.json.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    /// where to look besides the usual places
    folders: Vec<PathBuf>,
    files: Vec<File>,
}

/// a file, how large and how old it was when somebody looked into it, and what came of that
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct File {
    path: PathBuf,
    stamp: (u64, u64),
    plugins: Vec<About>,
    /// Why it can not be used. It is not opened again before it changes, or somebody says so.
    wrong: Option<String>,
}

static KNOWN: Mutex<Known> = Mutex::new(Known { folders: vec![], files: vec![] });

struct Search {
    going: AtomicBool,
    stop: AtomicBool,
    done: AtomicUsize,
    all: AtomicUsize,
}
static SEARCH: Search =
    Search { going: AtomicBool::new(false), stop: AtomicBool::new(false), done: AtomicUsize::new(0), all: AtomicUsize::new(0) };

fn file() -> PathBuf {
    config_dir().join("plugins.json")
}

/// Read the list, at the start.
pub fn load() {
    let all: Known = std::fs::read(file()).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
    all.files.iter().for_each(know);
    *KNOWN.lock().unwrap() = all;
}
fn know(f: &File) {
    f.plugins.iter().for_each(|p| plugins::know(&p.id, &f.path));
}
fn change(f: impl FnOnce(&mut Known)) {
    let mut k = KNOWN.lock().unwrap();
    f(&mut k);
    _ = serde_json::to_vec_pretty(&*k).map(|t| replace_file(&file(), &t));
}

/// every plugin that can be used, by its name
pub fn all() -> Vec<About> {
    let mut all: Vec<About> = KNOWN.lock().unwrap().files.iter().flat_map(|f| f.plugins.clone()).collect();
    all.sort_by_key(|a| (a.name.to_lowercase(), a.id.clone()));
    all.dedup_by(|a, b| a.id == b.id);
    all
}

/// where plugins of both kinds lie on every system
fn places() -> Vec<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let mut all = vec![];
    // stays English
    let kinds = if cfg!(target_os = "linux") { ["clap", "vst3"] } else { ["CLAP", "VST3"] };
    if cfg!(windows) {
        let both = [var("COMMONPROGRAMFILES"), var("LOCALAPPDATA").map(|d| d.join("Programs").join("Common"))];
        all.extend(both.into_iter().flatten().flat_map(|d| kinds.map(|k| d.join(k))));
    } else if cfg!(target_os = "macos") {
        let library = |d: PathBuf| kinds.map(|k| d.join("Library").join("Audio").join("Plug-Ins").join(k));
        all.extend([Some(PathBuf::from("/")), var("HOME")].into_iter().flatten().flat_map(library));
    } else {
        all.extend(var("HOME").into_iter().flat_map(|h| kinds.map(|k| h.join(format!(".{k}")))));
        all.extend(["/usr/lib", "/usr/lib64", "/usr/local/lib"].into_iter().flat_map(|d| kinds.map(|k| Path::new(d).join(k))));
    }
    all.extend(std::env::var_os("CLAP_PATH").iter().flat_map(std::env::split_paths));
    all
}

/// All files with plugins below these folders. On some systems such a file is a folder itself.
fn files_in(folders: Vec<PathBuf>) -> BTreeSet<PathBuf> {
    const DEEP: usize = 6;
    let (mut found, mut seen) = (BTreeSet::new(), BTreeSet::new());
    // the nearest first, so a link never stands for a folder that is looked at anyway
    let mut todo: std::collections::VecDeque<(PathBuf, usize)> = folders.into_iter().map(|f| (f, 0)).collect();
    while let Some((dir, deep)) = todo.pop_front() {
        // a link can lead back
        if deep > DEEP || !dir.canonicalize().is_ok_and(|d| seen.insert(d)) {
            continue;
        }
        for path in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path()) {
            let kind = path.extension().map(|e| e.to_string_lossy().to_lowercase());
            if matches!(kind.as_deref(), Some("clap" | "vst3")) && (path.is_file() || path.join("Contents").is_dir()) {
                found.insert(path);
            } else if path.is_dir() {
                todo.push_back((path, deep + 1));
            }
        }
    }
    found
}
fn stamp(path: &Path) -> (u64, u64) {
    let of = |m: std::fs::Metadata| {
        let secs = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        (secs, m.len())
    };
    plugins::program(path).metadata().map(of).unwrap_or_default()
}

/// Looks for plugins and into each that is new or was changed, a few at a time. What one of them does then only kills its own process.
fn look(ed: &Editor) {
    if SEARCH.going.swap(true, Relaxed) {
        return;
    }
    let ctx = ed.ctx.clone();
    ed.spawn(move || {
        SEARCH.stop.store(false, Relaxed);
        SEARCH.done.store(0, Relaxed);
        SEARCH.all.store(0, Relaxed);
        let before = KNOWN.lock().unwrap().clone();
        let found = files_in(places().into_iter().chain(before.folders).collect());
        let new = |p: &&PathBuf| !before.files.iter().any(|f| f.path == **p && f.stamp == stamp(p));
        let new: Vec<PathBuf> = found.iter().filter(new).cloned().collect();
        change(|k| k.files.retain(|f| found.contains(&f.path)));
        SEARCH.all.store(new.len(), Relaxed);
        let next = AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 4) {
                s.spawn(|| {
                    while let Some(path) = new.get(next.fetch_add(1, Relaxed)).filter(|_| !SEARCH.stop.load(Relaxed)) {
                        look_into(path);
                        SEARCH.done.fetch_add(1, Relaxed);
                        ctx.request_repaint();
                    }
                });
            }
        });
        SEARCH.going.store(false, Relaxed);
        Msg::Said(Ok(match all().len() {
            0 => t!("No plugins were found. Add the folder where yours are").into(),
            1 => t!("One plugin is there").into(),
            n => tf!("{n} plugins are there"),
        }))
    });
}

/// Looks into one file and writes down what came of it.
fn look_into(path: &Path) {
    let put = |f: File| {
        change(|k| {
            k.files.retain(|o| o.path != f.path);
            k.files.push(f);
        })
    };
    let now = File { path: path.into(), stamp: stamp(path), ..Default::default() };
    // when the whole computer stops now, this one is not tried again by itself
    put(File { wrong: Some(t!("The plugin hangs or crashes when it is opened").into()), ..now.clone() });
    let f = match plugins::look_into(path) {
        Ok(plugins) => File { plugins, ..now },
        // some systems begin the reason with the path, which the window shows anyway
        Err(e) => File { wrong: Some(e.replace(&format!("{}: ", plugins::program(path).display()), "")), ..now },
    };
    know(&f);
    put(f);
}

/// Loads a plugin and puts it there. One that does not work says why, and the list stays as it is.
pub fn put(ed: &Editor, a: &About, whose: Vec<Whose>) {
    let p = Plugin::new(&a.id, &a.name, &a.maker);
    ed.spawn_here(move || match plugins::ready(p) {
        Ok(e) => Msg::Do(Box::new(move |ed| whose.into_iter().for_each(|w| mixer::put_effect(ed, w, e.clone())))),
        Err(e) => Msg::Said(Err(e)),
    });
}

/// with more there is a field to search them
const FEW: usize = 12;

/// The part of the menu "+ Effect".
pub fn menu(ed: &mut Editor, ui: &mut Ui, whose: Whose) {
    // or the click into the field closes it
    let stays = MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    SubMenuButton::new(t!("Plugins")).config(stays).ui(ui, |ui| {
        ui.set_min_width(240.0);
        let all = all();
        let find = field(ui, all.len(), 230.0);
        ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for a in all.iter().filter(|a| fits(a, &find)) {
                let b = Button::new(seen(&a.name)).right_text(RichText::new(kind(a)).weak().small());
                if ui.add(b).on_hover_text(seen(&a.maker)).clicked() {
                    put(ed, a, vec![whose]);
                    ui.close();
                }
            }
        });
        if !all.is_empty() {
            ui.separator();
        }
        if ui.button(if all.is_empty() { t!("Look for plugins") } else { t!("All plugins...") }).clicked() {
            ed.plugins.shows = true;
            ui.close();
        }
    });
}
/// Where one types what a long list shows. Empty again each time the list is opened.
fn field(ui: &mut Ui, len: usize, width: f32) -> String {
    if len <= FEW {
        return String::new();
    }
    let (id, now) = (ui.scope_id().with("find a plugin"), ui.ctx().cumulative_pass_nr());
    let before: Option<(String, u64)> = ui.data(|d| d.get_temp(id)).filter(|b: &(_, u64)| b.1 + 2 > now);
    let new = before.is_none();
    let mut find = before.unwrap_or_default().0;
    let r = ui.add(TextEdit::singleline(&mut find).hint_text(t!("Search plugins")).margin(vec2(8.0, 5.0)).desired_width(width));
    if new {
        r.request_focus();
    }
    ui.data_mut(|d| d.insert_temp(id, (find.clone(), now)));
    find
}
pub fn kind(a: &About) -> &'static str {
    if a.id.starts_with("vst3:") { "VST3" } else { "CLAP" }
}
fn fits(a: &About, find: &str) -> bool {
    has(&format!("{} {} {}", a.name, a.maker, kind(a)), find)
}
fn has(all: &str, find: &str) -> bool {
    let all = crate::lang::low(all);
    crate::lang::low(find).split_whitespace().all(|w| all.contains(w))
}

/// The window with all plugins, where to look for them, and what does not work.
fn list_window(ed: &mut Editor, ctx: &Context) {
    let mut open = true;
    window(ctx, t!("Plugins for sound"), "all plugins", &mut open, 560.0, None, |ui| {
        ui.weak(t!("CLAP and VST3 plugins for sound. Each is a program of somebody else, so install only those you trust. One that crashes takes only its own sound with it."));
        ui.add_space(6.0);
        let going = SEARCH.going.load(Relaxed);
        let (here, whole) = (SEARCH.done.load(Relaxed), SEARCH.all.load(Relaxed));
        ui.horizontal(|ui| {
            if going {
                if ui.add(big("Stop")).clicked() {
                    SEARCH.stop.store(true, Relaxed);
                }
                bar(ui, here as f32 / whole.max(1) as f32, 200.0);
                ui.label(tf!("{here} of {whole}"));
                return;
            }
            if ui.add(main("Look for plugins")).on_hover_text(t!("In the folders where they are installed, and in yours")).clicked() {
                look(ed);
            }
            if ui.add(big("Another folder...")).clicked() {
                ed.spawn(|| {
                    let folder = rfd::FileDialog::new().pick_folder();
                    Msg::Do(Box::new(move |ed| {
                        if let Some(f) = folder {
                            change(|k| k.folders.extend((!k.folders.contains(&f)).then_some(f)));
                            look(ed);
                        }
                    }))
                });
            }
        });
        let known = KNOWN.lock().unwrap().clone();
        for f in &known.folders {
            ui.horizontal(|ui| {
                ui.label(RichText::new(seen(&f.display().to_string())).weak());
                if ui.small_button(t!("Remove")).clicked() {
                    change(|k| k.folders.retain(|o| o != f));
                    look(ed);
                }
            });
        }
        ui.add_space(6.0);
        if known.files.is_empty() {
            let area = ui.allocate_exact_size(vec2(ui.available_width(), 120.0), egui::Sense::hover()).0;
            return empty(ui, area, icons::EQUALIZER, "No plugins yet", "Install some, then look for them here");
        }
        let all = self::all();
        let find = field(ui, all.len(), 200.0);
        ui.add_space(4.0);
        ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show(ui, |ui| {
            // each counts as broken as long as somebody looks into it
            let wrong = |f: &&File| !going && f.wrong.is_some() && has(&f.path.to_string_lossy(), &find);
            for f in known.files.iter().filter(wrong) {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(420.0);
                        ui.label(seen(&f.path.file_name().unwrap_or_default().to_string_lossy()))
                            .on_hover_text(f.path.display().to_string());
                        ui.label(RichText::new(f.wrong.as_deref().unwrap_or("")).color(theme::KEY));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(big("Try again")).clicked() {
                            let path = f.path.clone();
                            ed.spawn(move || {
                                look_into(&path);
                                Msg::Do(Box::new(|_| ()))
                            });
                        }
                    });
                });
                ui.add_space(4.0);
            }
            for a in all.iter().filter(|a| fits(a, &find)) {
                ui.horizontal(|ui| {
                    ui.label(seen(&a.name));
                    ui.weak(seen(&a.maker));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.weak(kind(a)));
                });
            }
        });
    });
    ed.plugins.shows &= open;
}

/// The secret with which this computer knows its own projects again, see model/plugin.rs. Before one is opened.
pub fn secret() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    // another one in the middle of a test would make its projects those of a stranger
    if cfg!(test) {
        return;
    }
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
    /// the window with all of them
    pub shows: bool,
    /// one that only answers questions, for the settings that are open. Which plugin with which state, and when it was needed last
    desk: Option<((Plugin, Option<u64>), Hold, Instant)>,
}

/// all values of a plugin, None when there is none to ask, or not yet
pub fn list(ed: &mut Editor, e: &Effect) -> Option<Arc<Vec<Param>>> {
    let which = (Plugin { delay: 0, ..*e.plugin()? }, e.state.as_ref().map(PluginState::id));
    if ed.plugins.desk.as_ref().is_none_or(|d| d.0 != which) {
        ed.plugins.desk = Some((which, plugins::desk(&which.0, e.state.as_ref()).ok()?, Instant::now()));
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
}

pub fn show(ed: &mut Editor, ctx: &Context) {
    if ed.plugins.asks {
        question(ed, ctx);
    }
    if ed.plugins.shows {
        list_window(ed, ctx);
    }
}

fn question(ed: &mut Editor, ctx: &Context) {
    let all = ed.p.strange_plugins();
    let (mut open, mut yes) = (!all.is_empty(), false);
    window(ctx, t!("This project uses plugins"), "strange plugins", &mut open, 460.0, None, |ui| {
        ScrollArea::vertical().max_height(200.0).show(ui, |ui| {
            all.iter().for_each(|p| _ = ui.label(seen(&p.of.name)).on_hover_text(seen(&p.of.maker)));
        });
        ui.add_space(6.0);
        ui.label(t!("The project was made on another computer. It has settings in it that your plugins would read, and a plugin can do what any program can. Switch them on if you trust whoever sent it."));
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

#[test]
fn plugins_are_found_where_they_lie() {
    let d = crate::media::tests::dir("find-plugins");
    let bundle = d.join("a").join("Big.VST3").join("Contents").join("x86_64-linux");
    std::fs::create_dir_all(&bundle).unwrap();
    std::fs::create_dir_all(d.join("b").join("empty.clap")).unwrap();
    // what is inside of one is not another
    for f in ["a/Big.VST3/Contents/x86_64-linux/Big.vst3", "b/One.clap", "b/readme.txt"] {
        std::fs::write(d.join(f), "x").unwrap();
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&d, d.join("b").join("round")).unwrap();
    let found = files_in(vec![d.clone(), d.join("b"), d.join("not there")]);
    assert_eq!(found, [d.join("a").join("Big.VST3"), d.join("b").join("One.clap")].into());
    let one = d.join("b").join("One.clap");
    let old = stamp(&one);
    std::fs::write(&one, "another").unwrap();
    assert!(old.1 == 1 && stamp(&one).1 == 7);
    crate::media::tests::clear(&d);
}
