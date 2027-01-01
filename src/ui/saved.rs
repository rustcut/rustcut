//! Things saved under a name to use again: effects, curves, animations, each a small file in the settings folder.
use crate::model::*;
use crate::ui::settings::config_dir;
use crate::ui::theme;
use crate::ui::widgets::{self, icon_at, icons};
use eframe::egui::containers::menu::{MenuConfig, SubMenuButton};
use eframe::egui::{self, Button, Context, Id as UiId, Rect, Response, TextEdit, Ui, vec2};
use serde::{Serialize, de::DeserializeOwned};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub trait Saved: Serialize + DeserializeOwned + Clone + Send + Sync + 'static {
    const FOLDER: &'static str;
    /// what is said about a file that is something else
    const NOT: &'static str;
    /// these files get handed around, so they are checked like a project
    fn check(&mut self) -> Result<(), String>;
    fn text(&self) -> serde_json::Result<Vec<u8>> {
        serde_json::to_vec(self)
    }
    /// the files of effects that came with it, `text` is all of its file
    fn files(&self, _text: &[u8]) -> Vec<Arc<str>> {
        vec![]
    }
}

impl Saved for Vec<VisualEffect> {
    const FOLDER: &'static str = "effects";
    const NOT: &'static str = "this is not a saved set of effects";
    fn check(&mut self) -> Result<(), String> {
        tidy_effects(self);
        Ok(())
    }
    /// here the table of a LUT and the file of an effect are part of the effect, there is no project that has them
    fn text(&self) -> serde_json::Result<Vec<u8>> {
        let mut all = serde_json::to_value(self)?;
        for (i, e) in self.iter().enumerate() {
            if let Some(table) = e.lut.as_ref().and_then(|l| l.table.as_ref()) {
                all[i]["lut"] = serde_json::to_value(table)?;
            }
            if let Some(f) = effect_file(&e.kind) {
                all[i]["file"] = serde_json::to_value(f.text)?;
            }
        }
        serde_json::to_vec(&all)
    }
    fn files(&self, text: &[u8]) -> Vec<Arc<str>> {
        #[derive(serde::Deserialize)]
        struct One {
            file: Option<Arc<str>>,
        }
        let all: Vec<One> = serde_json::from_slice(text).unwrap_or_default();
        all.into_iter().filter_map(|o| o.file).collect()
    }
}

impl Saved for Ease {
    const FOLDER: &'static str = "curves";
    const NOT: &'static str = "this is not a saved curve";
    fn check(&mut self) -> Result<(), String> {
        self.tidy();
        Ok(())
    }
}

/// an animation, see `Project::moves_of`
impl Saved for Project {
    const FOLDER: &'static str = "animations";
    const NOT: &'static str = "this is not a saved animation";
    fn check(&mut self) -> Result<(), String> {
        Project::check(self)?;
        self.moving_clip().map(|_| ()).ok_or(t!("nothing moves in it").into())
    }
    fn text(&self) -> serde_json::Result<Vec<u8>> {
        serde_json::to_vec(&self.packed())
    }
    fn files(&self, _: &[u8]) -> Vec<Arc<str>> {
        self.effect_files.clone()
    }
}

/// the look of a text, see `Project::look_of`
#[derive(Clone, PartialEq, Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct TextLook(pub Project);

impl Saved for TextLook {
    const FOLDER: &'static str = "texts";
    const NOT: &'static str = "this is not a saved text style";
    fn check(&mut self) -> Result<(), String> {
        self.0.check()?;
        self.0.look().map(|_| ()).ok_or(t!("there is no text in it").into())
    }
    fn text(&self) -> serde_json::Result<Vec<u8>> {
        self.0.text().map(String::into_bytes).map_err(serde::ser::Error::custom)
    }
}

pub struct Item<T> {
    pub name: String,
    pub path: PathBuf,
    pub what: T,
}

fn folder<T: Saved>() -> PathBuf {
    config_dir().join("presets").join(T::FOLDER)
}

/// a name that is a file name on every system
fn file(dir: &Path, name: &str) -> PathBuf {
    let ok = |c: char| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' };
    dir.join(format!("{}.json", name.trim().chars().take(80).map(ok).collect::<String>()))
}

fn write<T: Saved>(path: &Path, what: &T) -> Result<(), String> {
    let text = what.text().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(path.parent().unwrap_or(path)).and_then(|_| replace_file(path, &text)).map_err(|e| plain(&e))
}

fn read<T: Saved>(path: &Path) -> Result<T, String> {
    // a huge file would stop the window
    if std::fs::metadata(path).map_err(|e| plain(&e))?.len() > 16 << 20 {
        return Err(t!("the file is too large").into());
    }
    let text = std::fs::read(path).map_err(|e| plain(&e))?;
    let mut what: T = serde_json::from_slice(&text).map_err(|_| t!(T::NOT))?;
    what.check()?;
    saved_effect_files(&what.files(&text));
    Ok(what)
}

/// Bring a file from somewhere else to the others of its kind below `home`, under a name that is still free. Gives its place there.
pub fn adopt<T: Saved>(from: &Path, home: &Path) -> Result<PathBuf, String> {
    let dir = &home.join(T::FOLDER);
    let what: T = read(from)?;
    let name = from.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let free = (1..).map(|i| file(dir, &if i == 1 { name.clone() } else { format!("{name} {i}") })).find(|p| !p.exists());
    let free = free.unwrap();
    write(&free, &what).map(|_| free)
}

fn id<T: Saved>(what: &str) -> UiId {
    UiId::unique(("saved", T::FOLDER, what))
}

struct Shelf<T> {
    looked: Instant,
    good: Arc<Vec<Item<T>>>,
    /// names of files that can not be read, and why
    bad: Arc<Vec<(String, String)>>,
}

impl<T> Clone for Shelf<T> {
    fn clone(&self) -> Self {
        Shelf { looked: self.looked, good: self.good.clone(), bad: self.bad.clone() }
    }
}

fn look<T: Saved>(dir: &Path) -> Shelf<T> {
    let (mut paths, mut good, mut bad): (Vec<PathBuf>, _, _) = (vec![], vec![], vec![]);
    match std::fs::read_dir(dir) {
        Ok(all) => paths = all.flatten().map(|f| f.path()).filter(|f| f.extension().is_some_and(|e| e == "json")).collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => bad.push((dir.display().to_string(), plain(&e))),
    }
    paths.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    for path in paths {
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        match read(&path) {
            Ok(what) => good.push(Item { name, path, what }),
            Err(e) => bad.push((name, e)),
        }
    }
    Shelf { looked: Instant::now(), good: good.into(), bad: bad.into() }
}

fn shelf<T: Saved>(ctx: &Context) -> Shelf<T> {
    let id = id::<T>("all");
    let known = ctx.data(|d| d.get_temp::<Shelf<T>>(id)).filter(|s| s.looked.elapsed() < Duration::from_secs(2));
    known.unwrap_or_else(|| {
        let new = look(&folder::<T>());
        ctx.data_mut(|d| d.insert_temp(id, new.clone()));
        new
    })
}

/// All that is there, by name. What can not be read is shown by `unread`.
pub fn all<T: Saved>(ctx: &Context) -> Arc<Vec<Item<T>>> {
    shelf(ctx).good
}

/// Says which files are there and can not be used, nothing when all can.
pub fn unread<T: Saved>(ui: &mut Ui) {
    let bad = shelf::<T>(ui.ctx()).bad;
    let Some((name, why)) = bad.first() else { return };
    let text = match bad.len() {
        1 => tf!("{name} is saved but can't be used: {why}", name = widgets::seen(name)),
        n => tf!("{n} saved ones can't be used"),
    };
    let r = ui.add(egui::Label::new(egui::RichText::new(text).color(theme::BAD)).wrap());
    r.on_hover_ui(|ui| {
        bad.iter().take(20).for_each(|(name, why)| _ = ui.label(format!("{}: {why}", widgets::seen(name))));
        ui.weak(tf!("Nothing was deleted, the files are in {}", folder::<T>().display()));
    });
}

/// look again, and say what went wrong until the next time something works
fn done<T: Saved>(ctx: &Context, r: Result<(), String>) {
    ctx.data_mut(|d| {
        d.remove::<Shelf<T>>(id::<T>("all"));
        d.insert_temp(id::<T>("problem"), r.err().unwrap_or_default());
    });
    ctx.request_repaint();
}

/// Write this one over, there is no undo for a file.
pub fn replace<T: Saved>(ctx: &Context, item: &Item<T>, what: &T) {
    done::<T>(ctx, write(&item.path, what).map_err(|e| tf!("could not save: {e}")));
}

/// The keyboard goes to the name in `field`, for a window that was just opened: letters are shortcuts otherwise.
pub fn type_name<T: Saved>(ctx: &Context) {
    ctx.memory_mut(|m| m.request_focus(id::<T>("field")));
}

/// A name field and a save button for `what`, and a way to bring in a file.
pub fn field<T: Saved>(ui: &mut Ui, what: Option<&T>) {
    unread::<T>(ui);
    let ctx = ui.ctx().clone();
    let typed = id::<T>("name");
    let mut name: String = ui.data(|d| d.get_temp(typed)).unwrap_or_default();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let wide = (ui.available_width() - 64.0 - 34.0).clamp(80.0, 200.0);
        ui.add_enabled_ui(what.is_some(), |ui| {
            let field = ui.add_sized(
                vec2(wide, theme::ROW),
                TextEdit::singleline(&mut name).id(id::<T>("field")).hint_text(t!("Name")).align(egui::Align2::LEFT_CENTER),
            );
            let path = file(&folder::<T>(), &name);
            let word = if path.exists() { t!("Replace") } else { t!("Save") };
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let on = !name.trim().is_empty();
            let click = ui.add_enabled(on, Button::new(word).min_size(vec2(60.0, theme::ROW))).clicked();
            if let (true, Some(what)) = (on && (click || enter), what) {
                done::<T>(&ctx, write(&path, what).map_err(|e| tf!("could not save: {e}")));
                name.clear();
            }
        });
        let (rid, rect) = ui.allocate_space(vec2(28.0, theme::ROW));
        let hint = t!("Add one from a file someone gave you");
        if icon_at(ui, rect, rid, icons::FOLDER_OPEN, None, hint).on_hover_text(hint).clicked() {
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                if let Some(from) = rfd::FileDialog::new().add_filter("rustcut", &["json"]).pick_file() {
                    done::<T>(&ctx, adopt::<T>(&from, &config_dir().join("presets")).map(|_| ()));
                }
            });
        }
    });
    ui.data_mut(|d| d.insert_temp(typed, name));
    let problem: String = ui.data(|d| d.get_temp(id::<T>("problem"))).unwrap_or_default();
    if !problem.is_empty() {
        ui.add(egui::Label::new(egui::RichText::new(problem).color(theme::BAD)).wrap());
    }
}

/// Share and delete: three dots at `dots`, and the same with a right click on the thing itself. `more` stands above.
pub fn menu<T: Saved>(ui: &mut Ui, dots: Rect, r: &Response, item: &Item<T>, more: impl Fn(&mut Ui)) {
    let choices = |ui: &mut Ui| {
        more(ui);
        choices(ui, item);
    };
    r.context_menu(choices);
    let what = tf!("Share or delete {}", item.name);
    let dots = icon_at(ui, dots, r.id.with("dots"), icons::DOTS_THREE, None, &what).on_hover_text(what);
    egui::Popup::menu(&dots).show(choices);
}

fn rename<T: Saved>(ui: &mut Ui, item: &Item<T>) {
    let typed = id::<T>(&item.path.to_string_lossy());
    let known: Option<String> = ui.data(|d| d.get_temp(typed));
    let first = known.is_none();
    let mut name = known.unwrap_or_else(|| item.name.clone());
    let field = ui.add(TextEdit::singleline(&mut name).id(id::<T>("rename")).desired_width(180.0));
    if first {
        field.request_focus();
    }
    let to = file(&folder::<T>(), &name);
    // "a" and "A" are the same file on some systems
    let low = |path: &Path| path.to_string_lossy().to_lowercase();
    let all = shelf::<T>(ui.ctx());
    let taken = all.good.iter().map(|i| i.path.clone()).chain(all.bad.iter().map(|b| file(&folder::<T>(), &b.0)));
    let taken = taken.filter(|p| *p != item.path).any(|p| low(&p) == low(&to));
    if taken {
        ui.colored_label(theme::BAD, t!("There is one with that name"));
    }
    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let click = ui.add_enabled(!taken && !name.trim().is_empty(), Button::new(t!("Rename"))).clicked();
    ui.data_mut(|d| d.insert_temp(typed, name.clone()));
    if (click || enter) && !taken && !name.trim().is_empty() {
        done::<T>(ui.ctx(), std::fs::rename(&item.path, &to).map_err(|e| plain(&e)));
        ui.data_mut(|d| d.remove::<String>(typed));
        ui.close();
    }
}

fn choices<T: Saved>(ui: &mut Ui, item: &Item<T>) {
    if ui.button(t!("Save as a file to share")).clicked() {
        let (what, name) = (item.what.clone(), format!("{}.json", item.name));
        let ctx = ui.ctx().clone();
        std::thread::spawn(move || {
            if let Some(to) = rfd::FileDialog::new().add_filter("rustcut", &["json"]).set_file_name(name).save_file() {
                done::<T>(&ctx, write(&to, &what).map_err(|e| tf!("could not save: {e}")));
            }
        });
        ui.close();
    }
    // a click into the name must not close it
    let stays = MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    if SubMenuButton::new(t!("Rename")).config(stays).ui(ui, |ui| rename(ui, item)).0.clicked() {
        // it has opened under the mouse already, and the click took the keyboard away
        ui.memory_mut(|m| m.request_focus(id::<T>("rename")));
    }
    // there is no undo for a file, so it takes one more click
    ui.menu_button(t!("Delete"), |ui| {
        if ui.button(tf!("Delete {} for good", item.name)).clicked() {
            done::<T>(ui.ctx(), std::fs::remove_file(&item.path).map_err(|e| plain(&e)));
            ui.close();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effects_from_files_bring_them_along() {
        let text: std::sync::Arc<str> =
            include_str!("effect_files/effect.wgsl").replace("id: ID", "id: mine").replace("NAME", "Mine").into();
        bring_effect_files(&[text.clone()]);
        let key = effect_files()[0].key.clone();
        let d = crate::media::tests::dir("presets-with-files");
        let path = d.join("mine.json");
        let mut one = Clip::new(1, Kind::Text(TextStyle::default()), 0, 10);
        one.effects = vec![serde_json::from_value(serde_json::json!({"id": 1, "kind": key})).unwrap()];
        write(&path, &one.effects).unwrap();
        // on another computer nobody knows it, and it does not run before somebody has said yes
        let there = path.clone();
        std::thread::spawn(move || {
            assert!(effect_files().is_empty());
            let back: Vec<VisualEffect> = read(&there).unwrap();
            let f = effect_file(&back[0].kind).unwrap();
            assert!(f.asks && f.text == text);
            // one that is known stays
            let other: std::sync::Arc<str> = format!("{text}\n").into();
            saved_effect_files(&[other]);
            assert!(effect_file(&back[0].kind).unwrap().text == text);
        })
        .join()
        .unwrap();
        crate::media::tests::clear(&d);
    }

    #[test]
    fn saved_things_come_back_checked() {
        let d = crate::media::tests::dir("presets");
        let path = file(&d.join("new"), " ../My: look ");
        assert_eq!(path, d.join("new").join("___My_ look.json"));
        let mut c = Clip::new(1, Kind::Text(TextStyle::default()), 0, 10);
        let id = c.add_effect(EffectKind::find("blur").unwrap());
        let s = c.effect(id).unwrap().slot("radius", 0).unwrap();
        c.anim_mut(s).unwrap().keys = [9, 2].map(|t| Key { t, v: 0.1, ease: Ease::Linear }).into();
        write(&path, &c.effects).unwrap();
        let back: Vec<VisualEffect> = read(&path).unwrap();
        assert_eq!(back[0].values["radius"][0].keys.iter().map(|k| k.t).collect::<Vec<_>>(), [2, 9]);

        assert_eq!(read::<Ease>(&path).unwrap_err(), "this is not a saved curve");
        assert_eq!(read::<Project>(&path).unwrap_err(), "this is not a saved animation");
        std::fs::write(&path, "{").unwrap();
        assert!(read::<Vec<VisualEffect>>(&path).is_err());
        write(&path.with_file_name("Good.json"), &c.effects).unwrap();
        let found = look::<Vec<VisualEffect>>(path.parent().unwrap());
        assert_eq!((found.good.len(), &found.good[0].name[..]), (1, "Good"));
        assert_eq!(found.bad[..], [("___My_ look".to_string(), "this is not a saved set of effects".to_string())]);
        assert!(look::<Ease>(&d.join("none")).bad.is_empty());

        std::fs::write(&path, r#"{"Bezier":[9.0,0.0,0.5,99.0]}"#).unwrap();
        assert_eq!(read::<Ease>(&path).unwrap(), Ease::Bezier(1.0, 0.0, 0.5, 4.0));
        adopt::<Ease>(&path, &d).unwrap();
        adopt::<Ease>(&path, &d).unwrap();
        let there = d.join("curves");
        assert!(there.join("___My_ look.json").exists() && there.join("___My_ look 2.json").exists());

        let mut p = Project::default();
        write(&path, &p).unwrap();
        assert_eq!(read::<Project>(&path).unwrap_err(), "nothing moves in it");
        c.add_motion(When::In, Motion::new(MotionKind::Pop, p.fps));
        p.tracks[0].clips.push(c);
        write(&path, &p.moves_of(1).unwrap()).unwrap();
        assert_eq!(read::<Project>(&path).unwrap().moving_clip().unwrap().anim_in.len(), 1);
        let look = TextLook(p.look_of(1).unwrap());
        write(&path, &look).unwrap();
        let back = read::<TextLook>(&path).unwrap();
        assert_eq!(back.0.look().unwrap(), look.0.look().unwrap());
        write(&path, &TextLook(Project::default())).unwrap();
        assert_eq!(read::<TextLook>(&path).err().unwrap(), "there is no text in it");
        crate::media::tests::clear(&d);
    }
}
