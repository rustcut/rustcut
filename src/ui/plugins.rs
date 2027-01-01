//! The plugins for sound on this computer: looking for them, the window with all of them, and the menu that puts one on a strip or
//! a clip. How they run is in plugins/.
use crate::audio::Whose;
use crate::lock::Mutex;
use crate::model::*;
use crate::plugins::{self, About, Hold, No, Param, Seat};
use crate::ui::editor::Msg;
use crate::ui::fetching::bar;
use crate::ui::settings::config_dir;
use crate::ui::widgets::{big, empty, icons, main, seen, trust, window};
use crate::ui::{Editor, effect_files, mixer, theme};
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
    /// it is for a 32 bit program
    bits32: bool,
}

/// Makers put the 32 and the 64 bit file of a plugin beside each other. This is a 32 bit one whose other file works.
fn has_a_twin(f: &File, all: &[File]) -> bool {
    let name = |f: &File| plugins::without_bits(&f.path.file_stem().unwrap_or_default().to_string_lossy());
    let vst2 = |f: &File| f.plugins.iter().any(|p| p.id.starts_with("vst2:"));
    f.bits32 && all.iter().any(|o| vst2(o) && name(o) == name(f))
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
    f.plugins.iter().for_each(|p| plugins::know(&p.id, &f.path, f.bits32));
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

/// where plugins of all kinds lie on every system
fn places() -> Vec<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let mut all = vec![];
    // stays English
    let kinds = if cfg!(target_os = "linux") { ["clap", "vst3"] } else { ["CLAP", "VST3"] };
    if cfg!(windows) {
        let both = [var("COMMONPROGRAMFILES"), var("LOCALAPPDATA").map(|d| d.join("Programs").join("Common"))];
        all.extend(both.into_iter().flatten().flat_map(|d| kinds.map(|k| d.join(k))));
        // VST2 never had one place
        // stays English
        for programs in ["PROGRAMFILES", "PROGRAMFILES(X86)"].into_iter().filter_map(var) {
            all.extend(
                ["VstPlugins", "Steinberg/VSTPlugins", "Common Files/VST2", "Common Files/Steinberg/VST2"].map(|d| programs.join(d)),
            );
        }
        all.extend([false, true].into_iter().filter_map(vst2_folder));
    } else if cfg!(target_os = "macos") {
        let library = |d: PathBuf| kinds.map(|k| d.join("Library").join("Audio").join("Plug-Ins").join(k));
        let vst2 = |d: &PathBuf| d.join("Library/Audio/Plug-Ins/VST");
        let both: Vec<PathBuf> = [Some(PathBuf::from("/")), var("HOME")].into_iter().flatten().collect();
        all.extend(both.iter().map(vst2));
        all.extend(both.into_iter().flat_map(library));
    } else {
        all.extend(var("HOME").into_iter().flat_map(|h| kinds.map(|k| h.join(format!(".{k}")))));
        all.extend(["/usr/lib", "/usr/lib64", "/usr/local/lib"].into_iter().flat_map(|d| kinds.map(|k| Path::new(d).join(k))));
    }
    if cfg!(target_os = "linux") {
        let vst2 = ["vst", "lxvst"];
        all.extend(var("HOME").into_iter().flat_map(|h| vst2.map(|k| h.join(format!(".{k}")))));
        all.extend(["/usr/lib", "/usr/lib64", "/usr/local/lib"].into_iter().flat_map(|d| vst2.map(|k| Path::new(d).join(k))));
    }
    all.extend(std::env::var_os("CLAP_PATH").iter().flat_map(std::env::split_paths));
    all
}

/// What somebody has chosen for VST2 plugins when one was installed. Those for 32 bit see another part of the registry.
#[cfg_attr(not(windows), expect(unused_variables))]
fn vst2_folder(bits32: bool) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        #[link(name = "advapi32")]
        unsafe extern "system" {
            fn RegGetValueW(k: isize, sub: *const u16, value: *const u16, flags: u32, kind: *mut u32, data: *mut u16, len: *mut u32)
            -> i32;
        }
        let wide = |s: &str| std::ffi::OsStr::new(s).encode_wide().chain([0]).collect::<Vec<u16>>();
        // stays English
        let (sub, value) = (wide(r"SOFTWARE\VST"), wide("VSTPluginsPath"));
        let mut text = [0u16; 1024];
        let mut len = size_of_val(&text) as u32;
        const LOCAL_MACHINE: isize = 0x8000_0002u32 as i32 as isize;
        let a_text = 2 | if bits32 { 0x20000 } else { 0x10000 };
        // SAFETY: both names end with a zero, and it is told how much room there is
        let r =
            unsafe { RegGetValueW(LOCAL_MACHINE, sub.as_ptr(), value.as_ptr(), a_text, std::ptr::null_mut(), text.as_mut_ptr(), &mut len) };
        let n = text.iter().position(|c| *c == 0)?;
        (r == 0 && n > 0).then(|| std::ffi::OsString::from_wide(&text[..n]).into())
    }
    #[cfg(not(windows))]
    None
}

/// how VST2 plugins end here, and many other files too
const VST2: &str = match () {
    _ if cfg!(windows) => "dll",
    _ if cfg!(target_os = "macos") => "vst",
    _ => "so",
};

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
            if kind.as_deref().is_some_and(|k| ["clap", "vst3", VST2].contains(&k)) && (path.is_file() || path.join("Contents").is_dir()) {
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
        // the program for 32 bit plugins may be there again
        let again = |f: &File| f.bits32 && f.wrong.is_some() && plugins::runs_bits32();
        let new = |p: &&PathBuf| !before.files.iter().any(|f| f.path == **p && f.stamp == stamp(p) && !again(f));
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
        Msg::Do(Box::new(|ed| {
            ed.bank.forget_failures(false);
            match all().len() {
                0 => ed.say("No plugins found. Add the folder yours are in"),
                1 => ed.say("Found one plugin"),
                n => ed.say(tf!("Found {n} plugins")),
            }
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
    let mut now = File { path: path.into(), stamp: stamp(path), ..Default::default() };
    // when the whole computer stops now, this one is not tried again by itself
    put(File { wrong: Some(t!("The plugin hangs or crashes when it's opened").into()), ..now.clone() });
    now.bits32 = plugins::is_bits32(path);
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
        Ok(e) => Msg::Do(Box::new(move |ed| {
            whose.iter().for_each(|w| mixer::put_effect(ed, *w, e.clone()));
            if let Some((w, l)) = whose.last().and_then(|w| Some((*w, w.effects(&ed.p)?.len()))) {
                open_window(ed, (w, l - 1), false);
            }
        })),
        Err(e) => Msg::Said(Err(e)),
    });
}

/// with more there is a field to search them
const FEW: usize = 12;

const NONE: &str = "No plugin is called that";

/// Asks for a folder and looks in it.
fn add_folder(ed: &mut Editor) {
    ed.plugins.shows = true;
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

/// The part of the menu "+ Effect".
pub fn menu(ed: &mut Editor, ui: &mut Ui, whose: Whose) {
    // or the click into the field closes it
    let stays = MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    SubMenuButton::new(t!("Plugins")).config(stays).ui(ui, |ui| {
        ui.set_min_width(240.0);
        let all = all();
        let find = field(ui, all.len(), 230.0);
        let fit: Vec<&About> = all.iter().filter(|a| fits(a, &find)).collect();
        if fit.is_empty() && !all.is_empty() {
            ui.weak(t!(NONE));
        }
        ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for a in &fit {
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
        // whoever finds nothing wants to look again or somewhere else
        if fit.is_empty() && ui.button(t!("Look for plugins")).clicked() {
            ed.plugins.shows = true;
            look(ed);
            ui.close();
        }
        if fit.is_empty() && ui.button(t!("Add a folder...")).clicked() {
            add_folder(ed);
            ui.close();
        }
        if !all.is_empty() && ui.button(t!("All plugins...")).clicked() {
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
    match a.id.split(':').next() {
        Some("vst3") => "VST3",
        Some("vst2") => "VST2",
        _ => "CLAP",
    }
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
        ui.weak(t!("CLAP, VST3 and VST2 plugins for sound. Each one is a program made by somebody else, so only install those you trust. If one crashes, you only lose its own sound."));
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
            if ui
                .add(main("Look for plugins"))
                .on_hover_text(t!("In the folders where plugins are usually installed, and in yours"))
                .clicked()
            {
                look(ed);
            }
            if ui.add(big("Add a folder...")).clicked() {
                add_folder(ed);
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
            let wrong = |f: &&File| !going && f.wrong.is_some() && !has_a_twin(f, &known.files) && has(&f.path.to_string_lossy(), &find);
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
            if !all.is_empty() && !all.iter().any(|a| fits(a, &find)) && !known.files.iter().any(|f| wrong(&f)) {
                ui.weak(t!(NONE));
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
    pub asks: bool,
    /// the window with all of them
    pub shows: bool,
    own: Vec<Own>,
    /// the window of rustcut is in use
    front: bool,
    /// when somebody looked last which plugins will be needed
    expected: Option<Instant>,
    desk: Option<Desk>,
    /// messages with a button that tries the plugin with this id again
    offers: Vec<(String, String)>,
}

/// One that only answers questions, for the settings that are open.
struct Desk {
    /// the plugin and its state
    which: (Plugin, Option<u64>),
    hold: Hold,
    /// what it has said last, so that nothing blinks while it is asked again
    last: Option<Arc<Vec<Param>>>,
    used: Instant,
}

/// the own window of a plugin
struct Own {
    seat: Seat,
    window: plugins::Window,
    /// Somebody has clicked for it. Otherwise it comes with a new plugin, and one without a window is nothing to talk about.
    asked: bool,
    name: &'static str,
}

pub fn open_window(ed: &mut Editor, seat: Seat, asked: bool) {
    let p = ed.p.clone();
    let Some((e, plugin)) = effect(&p, seat).and_then(|e| Some((e, e.plugin()?))) else { return };
    if let Some(o) = ed.plugins.own.iter().find(|o| o.seat == seat && o.window.is_for(plugin)) {
        return o.window.raise();
    }
    let name = plugin.of.name;
    let title = mixer::title(&p, seat.0, seat.1).unwrap_or_default();
    match plugins::show(plugin, e.state.as_ref(), seat, &title) {
        Ok(window) => ed.plugins.own.push(Own { seat, window, asked, name }),
        Err(no) => ed.complain(no.says(name)),
    }
}
fn effect(p: &Project, (whose, i): Seat) -> Option<&Effect> {
    whose.effects(p)?.get(i)
}

/// What a hand has just done in the windows is in the project after this. Before it is saved, exported or closed.
pub fn catch_up(ed: &mut Editor) {
    if !ed.plugins.own.is_empty() {
        ed.plugins.own.iter().for_each(|o| o.window.catch_up());
        windows(ed, ed.plugins.front);
    }
}

/// The windows and the project hear of each other.
fn windows(ed: &mut Editor, front: bool) {
    let mut all = std::mem::take(&mut ed.plugins.own);
    all.retain_mut(|o| {
        let p = ed.p.clone();
        let Some(e) = effect(&p, o.seat).filter(|e| e.plugin().is_some_and(|p| o.window.is_for(p))) else { return false };
        let open = match o.window.is_open() {
            Ok(open) => open,
            Err(why) => {
                if o.asked {
                    ed.complain(No::Broken(why).says(o.name));
                }
                return false;
            }
        };
        if let Some((turned, state)) = o.window.news() {
            // all that was not turned here is in the state, when it has one
            let ours = |of: &Value| state.is_none() || e.turned.iter().any(|t| t.of.key == of.key);
            let turned: Vec<_> = turned.into_iter().filter_map(|(id, v)| Some((o.window.value(id)?, v))).filter(|t| ours(t.0)).collect();
            if let (Some(p), Some(_)) = (e.plugin(), &state) {
                allow_plugin(p, state.as_ref());
            }
            let state = state.filter(|s| Some(s) != e.state.as_ref());
            if state.is_some() || !turned.is_empty() {
                mixer::by_window(ed, o.seat, &turned, state);
            }
        } else if open && ed.rate == 0.0 {
            o.window.tell(e.state.as_ref(), &e.turned_at(mixer::moment(&p, o.seat.0, ed.head()) as f64));
        }
        if front != ed.plugins.front {
            o.window.front(front);
        }
        open
    });
    ed.plugins.own = all;
    ed.plugins.front = front;
}

/// all values of a plugin, None when there is none to ask, or not yet
pub fn list(ed: &mut Editor, e: &Effect) -> Option<Arc<Vec<Param>>> {
    let which = (Plugin { delay: 0, ..*e.plugin()? }, e.state.as_ref().map(PluginState::id));
    if ed.plugins.desk.as_ref().is_none_or(|d| d.which != which) {
        let old = ed.plugins.desk.take().filter(|d| d.which.0 == which.0);
        let last = old.as_ref().and_then(|d| d.last.clone());
        let same = old.filter(|d| d.hold.ask_again(e.state.as_ref())).map(|d| d.hold);
        let hold = same.map_or_else(|| plugins::desk(&which.0, e.state.as_ref()).ok(), Some)?;
        ed.plugins.desk = Some(Desk { which, hold, last, used: Instant::now() });
    }
    let desk = ed.plugins.desk.as_mut()?;
    desk.used = Instant::now();
    let list = desk.hold.list();
    let waits = list.is_none();
    desk.last = list.or(desk.last.take());
    if waits && !matches!(desk.hold.state(), Err(No::Broken(_))) {
        ed.ctx.request_repaint_after(Duration::from_millis(50));
    }
    desk.last.clone()
}
/// what the plugin of `list` writes for a value
pub fn words(ed: &Editor, of: &Value, v: f32) -> Option<String> {
    let words = ed.plugins.desk.as_ref()?.hold.words(of.key.parse().ok()?, v);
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
    for (text, again) in plugins::news() {
        if let Some(id) = again {
            take_back(ed, &id);
            ed.plugins.offers.push((text.clone(), id));
        }
        ed.complain(text);
    }
    plugins::tidy();
    for (seat, of, delay) in plugins::later() {
        ed.in_every_step(|p| {
            let known = |e: &Effect| {
                e.plugin().is_some_and(|p| p.of.id == of.0 && p.delay < delay) && e.state.as_ref().map(PluginState::id) == of.1
            };
            effect(p, seat).filter(|e| known(e))?;
            let mut p = p.clone();
            if let Fx::Plugin(x) = &mut seat.0.effects_mut(&mut p)?.get_mut(seat.1)?.fx {
                x.delay = delay;
            }
            Some(p)
        });
    }
    if ed.plugins.desk.as_ref().is_some_and(|d| d.used.elapsed() > Duration::from_secs(5)) {
        ed.plugins.desk = None;
    }
    // so that they are there when somebody presses play
    if ed.rate == 0.0 && ed.plugins.expected.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
        ed.plugins.expected = Some(Instant::now());
        plugins::expect(crate::audio::coming(&ed.p, ed.p.fps.sample(ed.head()), 2 * SR, true), true);
    }
    let now = ed.opened();
    if std::mem::replace(&mut ed.plugins.seen, now) != now {
        ed.plugins.asks = !ed.p.strange_plugins().is_empty();
        ed.plugins.own.clear();
    }
    if !ed.plugins.own.is_empty() {
        windows(ed, ed.ctx.input(|i| i.focused));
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

/// One question for all that a project brings, also when it has effects from files.
fn question(ed: &mut Editor, ctx: &Context) {
    let all = ed.p.strange_plugins();
    if all.is_empty() {
        ed.plugins.asks = false;
        return;
    }
    let effects = effect_files::waiting(ed);
    let names: Vec<_> = all.iter().map(|p| (p.of.name, p.of.maker)).chain(effects.iter().map(|f| (f.name.as_str(), ""))).collect();
    let (title, why, without) = if effects.is_empty() {
        (
            t!("This project uses plugins"),
            t!(
                "This project was made on another computer. It contains settings that your plugins would read, and a plugin can do anything a program can. Switch them on if you trust the person who sent you the project."
            ),
            t!("You hear the project without them, and they stay in it"),
        )
    } else {
        (
            t!("This project uses plugins and brings its own effects"),
            t!(
                "This project was made on another computer. It contains settings that your plugins would read, and a plugin can do anything a program can. The effects are small programs for your graphics card, and a bad one can slow your computer down. Switch them on if you trust the person who sent you the project."
            ),
            t!("You see and hear the project without them, and they stay in it"),
        )
    };
    let Some(yes) = trust(ctx, title, "strange plugins", &names, why, [t!("Switch them on"), t!("Leave them off"), without]) else {
        return;
    };
    ed.plugins.asks = false;
    if !effects.is_empty() {
        effect_files::answer(ed, effects, yes);
    }
    if yes {
        ed.p.allow_plugins();
        // now it differs from its file, so the yes is saved with it
        ed.in_every_step(|p| Some(p.marked()));
        // compound clips were mixed without them
        ed.bank.forget_failures(false);
    }
}

/// Why the plugin with these settings is not heard.
pub fn why_silent(e: &Effect) -> Option<String> {
    Some(match plugins::trouble(e)? {
        No::Missing => t!("It isn't installed here, so you hear the sound without it. It stays in the project.").into(),
        No::Stranger => t!("The project comes from another computer, and nobody has switched on its plugins yet.").into(),
        No::Broken(why) => tf!("{why}. You hear the sound without it"),
        No::Slow => {
            t!("It can't keep up, so you hear the sound without it. Your export will have it. It can help to switch off other effects.")
                .into()
        }
        _ => t!("It crashed twice, so it's off until you try it again.").into(),
    })
}
/// The same in the window of the effect.
pub fn trouble(ed: &mut Editor, ui: &mut Ui, e: &Effect) {
    let Some(text) = why_silent(e) else { return };
    ui.label(RichText::new(text).color(theme::KEY));
    match (plugins::trouble(e), e.plugin()) {
        (Some(No::Stranger), _) if ui.add(big("Switch them on...")).clicked() => ed.plugins.asks = true,
        (Some(No::Slow | No::Off | No::Broken(_)), Some(p)) if ui.button(t!("Try again")).clicked() => try_again(ed, &p.of.id),
        _ => {}
    }
}
/// What was said about this one before is not true any more.
fn take_back(ed: &mut Editor, id: &str) {
    let old: Vec<_> = ed.plugins.offers.extract_if(.., |o| o.1 == id).collect();
    ed.toasts.retain(|t| !old.iter().any(|o| o.0 == t.0));
}
fn try_again(ed: &mut Editor, id: &str) {
    plugins::try_again(id);
    take_back(ed, id);
    // compound clips were mixed without it
    ed.bank.forget_failures(false);
}
pub fn offers(ed: &Editor, text: &str) -> bool {
    ed.plugins.offers.iter().any(|o| o.0 == text)
}
/// The button beside a message about a plugin, which goes away with it.
pub fn offer(ed: &mut Editor, ui: &mut Ui, text: &str) {
    let Some(id) = ed.plugins.offers.iter().find(|o| o.0 == text).map(|o| o.1.clone()) else { return };
    if ui.button(t!("Try again")).clicked() {
        try_again(ed, &id);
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

#[test]
fn a_32_bit_file_beside_the_other_one_is_not_shown() {
    let of = |kind: &str, name: &str, bits32: bool| File {
        path: Path::new("a").join(name),
        plugins: if bits32 { vec![] } else { vec![About { id: format!("{kind}:{name}"), name: name.into(), maker: String::new() }] },
        bits32,
        ..Default::default()
    };
    let file = |name: &str, bits32: bool| of("vst2", name, bits32);
    let all = [("Limiter6.dll", true), ("Limiter6-x64.dll", false), ("OTT_x64.dll", false), ("Glitch.dll", true)].map(|(n, b)| file(n, b));
    let twins: Vec<bool> = all.iter().map(|f| has_a_twin(f, &all)).collect();
    assert_eq!(twins, [true, false, false, false]);
    assert!(has_a_twin(&file("OTT.dll", true), &all) && !has_a_twin(&file("OTT2.dll", true), &all));
    // one of another kind can not take its place in a project
    assert!(!has_a_twin(&all[0], &[of("vst3", "Limiter6.vst3", false)]));
}

#[test]
#[ignore = "a process of its own, for the tests of plugins"]
fn the_other_side_of_a_plugin() {
    plugins::tests::other_side();
}

#[test]
fn what_is_turned_just_before_a_window_is_closed_is_kept() {
    use crate::audio::Whose;
    let mut ed = Editor::new(Default::default(), crate::render::Renderer::new(crate::render::Gpu::headless().unwrap()));
    let of = plugins::tests::plugin("closed", "hand");
    let set = |v: f32| PluginState::new(v.to_le_bytes().to_vec());
    ed.edit().tracks[0].effects = vec![Effect { state: set(0.5), ..Effect::new(Fx::Plugin(of)) }];
    ed.p.allow_plugins();
    open_window(&mut ed, (Whose::Strip(0), 0), true);
    ed.plugins.own[0].window.is_turned_and_closed();
    windows(&mut ed, false);
    assert!(ed.plugins.own.is_empty());
    assert_eq!(ed.p.tracks[0].effects[0].state, set(0.25));
}
