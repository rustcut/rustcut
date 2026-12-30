//! The folder with effects and transitions that people wrote or got from others, one text file each. A thread looks into it all
//! the time, so what an editor saves is seen at once. Each new text is first tried in a rustcut of its own: a shader that makes
//! the driver hang or crash ends that one and not this. What a project brings along is tried in the same way, once the person
//! has said yes to it.
use crate::media::{cache_dir, probe, reel, within};
use crate::model::*;
use crate::render::Gpu;
use crate::ui::editor::Msg;
use crate::ui::export::{open_page, open_with_system, show_in_folder};
use crate::ui::library::{effects, transitions};
use crate::ui::settings::config_dir;
use crate::ui::widgets::{big, icon_at, icons, trust};
use crate::ui::{Editor, theme};
use eframe::egui::{self, ColorImage, RichText, Sense, TextureHandle, Ui};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

/// how long trying one may take. A driver that has more to think about than that would hold up the window too.
const PATIENCE: Duration = Duration::from_secs(20);
/// tried texts that are remembered
const KEPT: usize = 2000;
const HELP: &str = "https://github.com/rustcut/rustcut/blob/main/docs/EFFECTS.md";

fn folder() -> PathBuf {
    config_dir().join("presets").join("effects")
}

pub fn is_effect(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("wgsl"))
}

/// What the window has to know: which state it has shown, and the pictures that lie beside the files.
#[derive(Default)]
pub struct State {
    seen: Option<(usize, usize)>,
    /// the project whose missing effects were named
    told: Option<usize>,
    /// the project whose question was closed
    asked: Option<usize>,
    pictures: HashMap<PathBuf, Option<TextureHandle>>,
}

/// Has the folder been looked at since the start? Before that nobody knows what is in it already.
static LOOKED: AtomicBool = AtomicBool::new(cfg!(test));

struct Watch {
    /// this program as it was started, an update may put another one in its place
    exe: PathBuf,
    dir: PathBuf,
    backend: String,
    /// The time and the size each file had. None: it could not be read or tried and gets another chance
    seen: BTreeMap<PathBuf, Option<(Option<SystemTime>, u64)>>,
    /// how trying a text ended, also in earlier runs, or broken ones would hang the card at every start
    known: BTreeMap<String, Option<String>>,
}

impl Watch {
    fn new(gpu: &Gpu, dir: PathBuf) -> Option<Watch> {
        let known = std::fs::read(known_file()).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
        Some(Watch { exe: std::env::current_exe().ok()?, dir, backend: gpu.backend.to_string(), seen: BTreeMap::new(), known })
    }

    /// Looks once. `test` gets a text and says how trying it ended, `true` when nothing older may be believed. None: it could
    /// not be tried now.
    fn round(&mut self, mut test: impl FnMut(&mut Watch, &str, bool) -> Option<Result<(), String>>) {
        let mut all: Vec<PathBuf> = std::fs::read_dir(&self.dir).into_iter().flatten().flatten().map(|f| f.path()).collect();
        all.retain(|p| is_effect(p));
        all.sort();
        let gone: Vec<_> = self.seen.keys().filter(|p| !all.contains(p)).cloned().collect();
        for p in gone {
            self.seen.remove(&p);
            effect_file_gone(&p);
        }
        for path in all {
            let Ok(about) = path.metadata() else { continue };
            let now = (about.modified().ok(), about.len());
            // editors empty a file before they write it
            if self.seen.get(&path) == Some(&Some(now)) || now.1 == 0 && self.seen.contains_key(&path) {
                continue;
            }
            let again = matches!(self.seen.insert(path.clone(), Some(now)), Some(Some(_)));
            if now.1 > 2 * FILE_LETTERS as u64 {
                effect_file_unread(&path, t!("The file is too large, the limit is 64 KB").into());
                continue;
            }
            let Ok(bytes) = std::fs::read(&path) else {
                self.seen.insert(path.clone(), None);
                effect_file_unread(&path, t!("The file can't be read. Another program may have it open").into());
                continue;
            };
            match text_of(bytes).map(|text| (test(self, &text, again), text)) {
                Ok((Some(end), text)) => effect_file_tried(&text, Some(&path), end),
                Ok((None, _)) => {
                    self.seen.insert(path.clone(), None);
                    effect_file_unread(&path, t!("It couldn't be tested just now, rustcut keeps trying").into());
                }
                Err(e) => effect_file_unread(&path, e),
            }
        }
        LOOKED.store(true, Ordering::Relaxed);
        for f in effect_files().into_iter().filter(EffectFile::waits) {
            if let Some(end) = test(self, &f.text, false) {
                effect_file_tried(&f.text, None, end);
            }
        }
    }

    /// Has another rustcut try it, or remembers how that ended. None when no other could be started.
    fn tried(&mut self, text: &str, again: bool) -> Option<Result<(), String>> {
        let key = effect_sum(&format!("{} {} {}\n{text}", self.backend, crate::lang::now().code, env!("CARGO_PKG_VERSION")));
        if let Some(end) = self.known.get(&key).filter(|_| !again) {
            return Some(end.clone().map_or(Ok(()), Err));
        }
        let end = self.ask(text).ok()?;
        if self.known.len() >= KEPT {
            self.known.clear();
        }
        self.known.insert(key, end.clone().err());
        _ = serde_json::to_vec(&self.known).map(|t| replace_file(&known_file(), &t));
        Some(end)
    }

    fn ask(&self, text: &str) -> std::io::Result<Result<(), String>> {
        static N: AtomicUsize = AtomicUsize::new(0);
        // stays English
        let file = cache_dir().join(format!("trying-{}-{}.wgsl", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::write(&file, text)?;
        let mut c = Command::new(&self.exe);
        c.arg("effect").arg(&file).env("RUSTCUT_SPEAK", crate::lang::now().code).env("WGPU_BACKEND", &self.backend);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // no console window
        let out = within(c, PATIENCE);
        _ = std::fs::remove_file(&file);
        let out = out?;
        if out.status.success() {
            return Ok(Ok(()));
        }
        let said = String::from_utf8_lossy(&out.stderr);
        let said = said.lines().rev().find_map(|l| l.strip_prefix("error: ")).filter(|_| out.status.code() == Some(1));
        Ok(Err(said.map_or_else(|| t!("The graphics driver hangs or crashes with it, so it isn't used").into(), Into::into)))
    }
}

fn known_file() -> PathBuf {
    cache_dir().join("effects-tried.json")
}

fn read(path: &Path) -> Result<String, String> {
    text_of(std::fs::read(path).map_err(|_| t!("The file can't be read. Another program may have it open"))?)
}
fn text_of(bytes: Vec<u8>) -> Result<String, String> {
    String::from_utf8(bytes).map_err(|_| t!("This isn't a text file").into())
}

/// Look into the folder for as long as the program runs.
pub fn watch(ed: &Editor) {
    let Some(mut w) = Watch::new(&ed.renderer.gpu, folder()) else { return };
    let ctx = ed.ctx.clone();
    std::thread::spawn(move || {
        loop {
            let before = effect_files_changed();
            w.round(Watch::tried);
            if effect_files_changed() != before {
                ctx.request_repaint();
            }
            std::thread::sleep(Duration::from_millis(400));
        }
    });
}

/// For the command line: the ones in the folder and those of this project that somebody has said yes to, tried before it goes on.
pub fn now(p: &Project, gpu: &Gpu) {
    bring_effect_files(&p.effect_files);
    if let Some(mut w) = Watch::new(gpu, folder()) {
        w.round(Watch::tried);
    }
}

/// For a picture of a project that is not open: as long as this is there, its thread sees what the project brings and somebody has
/// said yes to, beside what is in the folder. Can take long, they are tried first.
pub fn lend(p: &Project, gpu: &Gpu) -> Option<Held> {
    if p.effect_files.is_empty() {
        return None;
    }
    let start = Instant::now();
    while !LOOKED.load(Ordering::Relaxed) && start.elapsed() < 3 * PATIENCE {
        std::thread::sleep(Duration::from_millis(50));
    }
    let mut w = Watch::new(gpu, folder())?;
    let works = p.effect_files.iter().filter(|t| effect_allowed(t) && w.tried(t, false) == Some(Ok(())));
    Some(hold_effect_files_with(works.cloned()))
}

/// In every picture: forgets what was drawn with an older version, and says once what a project lacks.
pub fn tick(ed: &mut Editor) {
    let now = (effect_files_changed(), ed.opened());
    if ed.effect_files.seen.replace(now) == Some(now) {
        return;
    }
    ed.reel.forget();
    ed.cut.forget();
    ed.effect_files.pictures.clear();
    // One that was in the folder until now is no stranger. Projects bring it back when rustcut starts again.
    let own = effect_files().into_iter().filter(|f| f.made.is_some() && f.path.is_none());
    allow(ed, own.map(|f| f.text));
    let names: Vec<_> = ed.p.missing_effects().into_iter().filter(|m| m.1 == Missing::Broken).map(|m| m.0).collect();
    if ed.effect_files.told != Some(now.1) && !names.is_empty() {
        ed.effect_files.told = Some(now.1);
        let names = names.join(", ");
        ed.complain(tf!("These effects don't work here: {names}. Their clips are shown without them, and they stay in the project"));
    }
}

/// Effects with these texts run on this computer from now on, in every project.
fn allow(ed: &mut Editor, texts: impl Iterator<Item = Arc<str>>) {
    let known = ed.settings.effects.len();
    for sum in texts.map(|t| effect_sum(&t)) {
        allow_effect(&sum);
        if !ed.settings.effects.contains(&sum) {
            ed.settings.effects.push(sum);
        }
    }
    if ed.settings.effects.len() > known {
        ed.save_settings();
    }
}

/// the effects of strangers that somebody still has to be asked about
pub fn waiting(ed: &Editor) -> Vec<EffectFile> {
    let asks = ed.effect_files.asked != Some(ed.opened()) && LOOKED.load(Ordering::Relaxed);
    if asks { ed.p.strange_effects() } else { vec![] }
}
pub fn answer(ed: &mut Editor, all: Vec<EffectFile>, yes: bool) {
    if yes {
        allow(ed, all.into_iter().map(|f| f.text));
    } else {
        ed.effect_files.asked = Some(ed.opened());
    }
}

/// Asks about the effects of strangers. With plugins in the project their question is about both.
pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    let all = waiting(ed);
    if all.is_empty() || ed.plugins.asks {
        return;
    }
    let names: Vec<_> = all.iter().map(|f| (f.name.as_str(), "")).collect();
    let title = t!("This project brings its own effects");
    let why = t!(
        "They're small programs for your graphics card, made by someone else. They can't read your files or go online, but a bad one can slow your computer down. Switch them on if you trust the person who sent you the project."
    );
    let without = t!("Clips are shown without them, and they stay in the project");
    if let Some(yes) = trust(ctx, title, "strange effects", &names, why, [t!("Switch them on"), t!("Leave them off"), without]) {
        answer(ed, all, yes);
    }
}

/// Why the effect or the transition with this key is not shown, or not as it is in its file now. `who` is its clip and its number.
pub fn why(ed: &Editor, key: &str, who: (Id, Id)) -> Option<String> {
    let f = effect_file(key)?;
    if let Some(e) = f.wrong {
        return Some(e);
    }
    if f.asks {
        return Some(t!("It came with the project and is off until you allow it").into());
    }
    let c = ed.renderer.crowded().iter().find(|c| (c.clip, c.effect) == who)?;
    Some(if c.out {
        t!("There are too many heavy effects from files in this frame, so this one is left out").into()
    } else {
        t!("There are many heavy effects from files in this frame, so this one may stop early").into()
    })
}

/// The same as a line below it, with what one can do.
pub fn trouble(ed: &mut Editor, ui: &mut Ui, key: &str, who: (Id, Id)) {
    let Some(f) = effect_file(key) else { return };
    if f.waits() {
        ui.weak(t!("It's being tested on this computer"));
    }
    if let Some(why) = why(ed, key, who) {
        ui.label(RichText::new(why).color(theme::KEY));
    }
    if f.asks && ui.add(big("Switch it on")).clicked() {
        allow(ed, [f.text].into_iter());
    }
}

/// a name nobody has in this folder
// stays English
fn free(dir: &Path, name: &str) -> PathBuf {
    let of = |i: usize| dir.join(if i == 1 { format!("{name}.wgsl") } else { format!("{name} {i}.wgsl") });
    (1..).map(of).find(|p| !p.exists()).unwrap()
}

/// Writes an effect that works, to be changed.
fn begin(dir: &Path, turn: bool) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let (name, text) = if turn {
        (t!("My transition"), include_str!("effect_files/transition.wgsl"))
    } else {
        (t!("My effect"), include_str!("effect_files/effect.wgsl"))
    };
    let path = free(dir, name);
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    // it has to differ from those of all other people
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos() as u64;
    // stays English
    let id = format!("my-{since:x}");
    replace_file(&path, text.replace("ID", &id).replace("NAME", &name).as_bytes())?;
    Ok(path)
}

fn make(ed: &mut Editor, turn: bool) {
    match begin(&folder(), turn) {
        Ok(path) => {
            show_in_folder(&path);
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            if turn {
                transitions::look_for(&ed.ctx, &name)
            } else {
                effects::look_for(&ed.ctx, &name)
            }
            ed.say("Here it is. Open the file in a text editor. Every time you save it, the card and your clips are updated");
        }
        Err(e) => ed.complain(plain(&e)),
    }
}

/// A copy in the folder, with the picture beside it. Gives its name there.
pub fn keep(from: &Path, dir: &Path) -> Result<String, String> {
    let name = from.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let wrong = |e: String| format!("{name}: {e}");
    if from.metadata().is_ok_and(|m| m.len() > FILE_LETTERS as u64) {
        return Err(wrong(t!("The file is too large, the limit is 64 KB").into()));
    }
    let text = read(from).map_err(wrong)?;
    read_effect(&text).map_err(|e| wrong(e.to_string()))?;
    // stays English
    let there = dir.join(format!("{name}.wgsl"));
    if read(&there).is_ok_and(|t| t == text) {
        return Ok(name);
    }
    let to = free(dir, &name);
    std::fs::create_dir_all(dir).and_then(|()| replace_file(&to, text.as_bytes())).map_err(|e| wrong(plain(&e)))?;
    for end in ["png", "jpg"] {
        _ = std::fs::copy(from.with_extension(end), to.with_extension(end));
    }
    Ok(to.file_stem().unwrap_or_default().to_string_lossy().into_owned())
}

/// Files somebody chose or dropped, copied into the folder.
pub fn add(ed: &mut Editor, files: Vec<PathBuf>) {
    for f in files {
        match keep(&f, &folder()) {
            Ok(name) => ed.say(tf!("{name} is in the library now, under Yours")),
            Err(e) => ed.complain(e),
        }
    }
}

/// The + beside the search, with everything about files of one's own.
pub fn button(ed: &mut Editor, ui: &mut Ui, turn: bool) {
    let rect = ui.allocate_exact_size(egui::vec2(26.0, theme::ROW), Sense::hover()).0;
    let hint = if turn { t!("Your own transitions") } else { t!("Your own effects") };
    let r = icon_at(ui, rect, ui.scope_id().with("own files"), icons::PLUS, None, hint).on_hover_text(hint);
    egui::Popup::menu(&r).show(|ui| {
        if ui.button(if turn { t!("New transition") } else { t!("New effect") }).clicked() {
            make(ed, turn);
        }
        if ui.button(t!("Add files...")).clicked() {
            ed.spawn_here(move || {
                let files = rfd::FileDialog::new().add_filter("wgsl", &["wgsl"]).pick_files().unwrap_or_default();
                Msg::Do(Box::new(move |ed| add(ed, files)))
            });
        }
        if ui.button(t!("Open the folder")).clicked() {
            match std::fs::create_dir_all(folder()) {
                Ok(()) => open_with_system(&folder()),
                Err(e) => ed.complain(plain(&e)),
            }
        }
        if ui.button(t!("How to write one")).clicked() {
            open_page(HELP);
        }
    });
}

/// What is wrong with files in the folder, above the cards. A click opens the file.
pub fn mistakes(ui: &mut Ui, turn: bool) {
    let all = effect_files();
    let turns =
        |f: &EffectFile| f.key.starts_with("to_") || f.key.is_empty() && f.text.lines().next().is_some_and(|l| l.contains("transition"));
    let here = |f: &&EffectFile| f.path.is_some() && turns(f) == turn;
    for f in all.iter().filter(here) {
        let Some(e) = &f.wrong else { continue };
        let text = RichText::new(format!("{}: {e}", f.name)).size(theme::SMALL.size).color(theme::KEY);
        let r = ui.add(egui::Label::new(text).wrap().sense(Sense::click())).on_hover_text(t!("Click to open the file"));
        if let Some(path) = f.path.as_ref().filter(|_| r.clicked()) {
            open_with_system(path);
        }
    }
}

/// what the menu of a card has for one from a file
pub fn menu(ed: &mut Editor, ui: &mut Ui, key: &str) {
    let Some(f) = effect_file(key) else { return };
    // the file can have a mistake while the one of the project works
    let Some(path) = effect_files().into_iter().filter(|f| f.key == key).find_map(|f| f.path) else {
        if ui.button(t!("Keep it for other projects")).on_hover_text(t!("It came with this project")).clicked() {
            let name: String = f.name.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' }).collect();
            let write = || {
                std::fs::create_dir_all(folder())?;
                replace_file(&free(&folder(), name.trim()), f.text.as_bytes())
            };
            _ = write().map_err(|e| ed.complain(plain(&e)));
        }
        return;
    };
    if ui.button(t!("Open the file")).clicked() {
        open_with_system(&path);
    }
    if ui.button(t!("Show in folder")).clicked() {
        show_in_folder(&path);
    }
    let name = f.name;
    ui.menu_button(t!("Delete"), |ui| {
        if ui.button(tf!("Delete {name} for good")).on_hover_text(t!("Projects that use it keep their copy")).clicked() {
            if let Err(e) = std::fs::remove_file(&path) {
                ed.complain(tf!("Could not delete {name}: {}", plain(&e)));
            }
            ui.close();
        }
    });
}

/// The picture somebody put beside the file under the same name, for its card.
pub fn picture(ed: &mut Editor, key: &str) -> Option<TextureHandle> {
    let path = effect_file(key)?.path?;
    if let Some(known) = ed.effect_files.pictures.get(&path) {
        return known.clone();
    }
    ed.effect_files.pictures.insert(path.clone(), None);
    let from = ["png", "jpg"].map(|e| path.with_extension(e)).into_iter().find(|p| p.is_file())?;
    ed.spawn(move || {
        let made = probe(&from).ok().filter(|m| m.still).and_then(|m| reel(&m, 0.0, 1.0).into_iter().next());
        Msg::Do(Box::new(move |ed| {
            let Some(f) = made else { return };
            let image = ColorImage::from_rgba_unmultiplied([f.w as usize, f.h as usize], &f.data);
            let tex = ed.ctx.load_texture("card of an effect", image, Default::default());
            ed.effect_files.pictures.insert(path, Some(tex));
        }))
    });
    None
}

#[cfg(test)]
#[path = "effect_files/tests.rs"]
mod tests;
