//! "From others" in the library: what people share, each thing with its picture, its author and its licence. Nothing is asked before
//! somebody opens it. What one takes goes through the same checks as a file that a friend has sent, into the same folder, so it
//! stands among one's own from then on. Stickers and sounds have no place of their own and stay here, a click adds them.
use crate::media::{cache_dir, cache_subdir, probe};
use crate::model::*;
use crate::packs::{Item, Kind, Shop, image, put_into};
use crate::ui::export::{open_page, size_name};
use crate::ui::files::name_trouble;
use crate::ui::library::{Far, freesound, luts};
use crate::ui::saved::{self, TextLook};
use crate::ui::settings::config_dir;
use crate::ui::widgets::{CARD_NAME, Card, big, chip, dropdown, elide, elided, empty, grid, icon_at, icons, main, seen, toggle, trust};
use crate::ui::{Drop, Editor, Msg, effect_files, theme};
use eframe::egui::{self, Color32, ColorImage, Painter, Rect, Sense, Spinner, TextEdit, TextureHandle, Ui, pos2, vec2};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// GitHub keeps its pages about as long, asking sooner brings the same
const FRESH: Duration = Duration::from_secs(600);
/// how high a new sticker is in the video
const STICKER: f32 = 0.4;

#[derive(Default)]
pub struct State {
    /// the tab of the library in which it is open
    open: Option<&'static str>,
    list: Vec<Item>,
    asked: Option<Instant>,
    waiting: bool,
    trouble: Option<String>,
    own: Vec<Own>,
    looked: Option<Instant>,
    pictures: HashMap<String, Option<TextureHandle>>,
    /// keys of those on their way
    coming: BTreeSet<String>,
    /// effects that wait for a yes
    ask: Vec<Item>,
    word: String,
    kind: Option<Kind>,
    mine: bool,
    #[cfg(test)]
    shop: Option<Shop>,
}

/// something that was taken from there, and its file below the folder with everything of one's own
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
struct Own {
    item: Item,
    file: PathBuf,
}

/// where what one has made or taken lies
fn home() -> PathBuf {
    config_dir().join("presets")
}
fn record(home: &Path) -> PathBuf {
    home.join("others.json")
}
/// those whose file is still there, it can be deleted in its own place too
fn owned(home: &Path) -> Vec<Own> {
    let all: Vec<Own> = std::fs::read(record(home)).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
    all.into_iter().filter(|o| home.join(&o.file).is_file()).collect()
}
/// Other windows write it too, so it is read again under a lock.
fn note(home: &Path, key: &str, new: Option<Own>) -> Result<(), String> {
    let write = || {
        std::fs::create_dir_all(home)?;
        let lock = std::fs::File::options().write(true).create(true).truncate(false).open(record(home).with_extension("lock"))?;
        lock.lock()?;
        let mut all = owned(home);
        all.retain(|o| o.item.key() != key);
        all.extend(new);
        replace_file(&record(home), &serde_json::to_vec(&all)?)
    };
    write().map_err(|e| plain(&e))
}

/// what is shown in this place, None where nothing of others can stand
fn kinds(place: &str) -> Option<&'static [Kind]> {
    Some(match place {
        "Text" => &[Kind::Text],
        "Elements" => &[Kind::Sticker],
        "Effects" => &[Kind::Effect, Kind::Animation],
        "Looks" => &[Kind::Look, Kind::Lut],
        "Transitions" => &[Kind::Transition],
        "Sound" => &[Kind::Sound],
        TEMPLATES => &[Kind::Template],
        _ => return None,
    })
}
/// the window with the templates, which is no tab
pub const TEMPLATES: &str = "Templates";

/// A name of a stranger as one of a file. The checks of `keep` and `adopt` take the name from there.
fn file_name(name: &str) -> Result<String, String> {
    let ok = |c: char| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' };
    let name = name.chars().map(ok).collect::<String>().trim().to_string();
    match name_trouble(&name) {
        Some(e) => Err(t!(e).into()),
        None => Ok(name),
    }
}

/// Fetches it and puts it among one's own, in the place of the version before when there is one.
fn install(shop: &Shop, item: &Item, home: &Path) -> Result<Own, String> {
    static N: AtomicUsize = AtomicUsize::new(0);
    let name = file_name(&item.name)?;
    let whole = shop.fetch(item)?;
    // stays English
    let dir = cache_dir().join(format!("taking-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let made = cache_subdir(&dir).map_err(|e| plain(&e)).and_then(|_| {
        let from = dir.join(format!("{name}.{}", item.ending()));
        std::fs::copy(whole, &from).map_err(|e| plain(&e))?;
        if item.kind.runs() {
            shop.picture(item).iter().for_each(|p| _ = std::fs::copy(p, from.with_extension("png")));
        }
        take(item.kind, &from, home)
    });
    let _ = std::fs::remove_dir_all(dir);
    let mut at = made?;
    if let Some(old) = owned(home).into_iter().find(|o| o.item.key() == item.key()).map(|o| home.join(o.file)).filter(|o| *o != at) {
        for end in [item.ending(), "png"] {
            let _ = std::fs::rename(at.with_extension(end), old.with_extension(end));
        }
        at = old;
    }
    let own = Own { item: item.clone(), file: at.strip_prefix(home).map_err(|e| e.to_string())?.into() };
    note(home, &item.key(), Some(own.clone()))?;
    Ok(own)
}

/// Looks at a file as closely as at one from anybody else, and gives its place in the folder for its kind.
fn take(kind: Kind, from: &Path, home: &Path) -> Result<PathBuf, String> {
    let name = from.file_stem().unwrap_or_default().to_string_lossy();
    let to = |folder: &str| home.join(folder);
    let bad = || tf!("{name} is not what it says it is, so it was not used");
    match kind {
        Kind::Template => crate::ui::templates::keep(from, &to("templates")),
        Kind::Effect | Kind::Transition => {
            let text = std::fs::read_to_string(from).map_err(|_| bad())?;
            let turn = matches!(read_effect(&text).map_err(|e| format!("{name}: {e}"))?, Made::Turn(_));
            if turn != (kind == Kind::Transition) {
                return Err(bad());
            }
            // stays English
            effect_files::keep(from, &to("effects")).map(|n| to("effects").join(format!("{n}.wgsl")))
        }
        Kind::Lut => luts::keep(from, &to("luts")).map(|(n, _)| to("luts").join(format!("{n}.cube"))),
        Kind::Animation => saved::adopt::<Project>(from, home),
        Kind::Text => saved::adopt::<TextLook>(from, home),
        Kind::Look => saved::adopt::<Vec<VisualEffect>>(from, home),
        Kind::Sticker | Kind::Sound => {
            let m = probe(from).map_err(|_| bad())?;
            if m.video != (kind == Kind::Sticker) || m.audio != (kind == Kind::Sound) {
                return Err(bad());
            }
            let folder = to(if kind == Kind::Sticker { "stickers" } else { "sounds" });
            put_into(from, &folder, &name, &from.extension().unwrap_or_default().to_string_lossy()).map_err(|e| plain(&e))
        }
    }
}

fn remove(own: &Own, home: &Path) -> Result<(), String> {
    let at = home.join(&own.file);
    std::fs::remove_file(&at).map_err(|e| plain(&e))?;
    if own.item.kind.runs() {
        let _ = std::fs::remove_file(at.with_extension("png"));
    }
    note(home, &own.item.key(), None)
}

/// A sticker or a sound for a project: a copy next to it, so nothing is missing when the one of the library goes.
fn bring(own: &Own, home: &Path, dir: &Path) -> Result<Media, String> {
    let from = home.join(&own.file);
    let name = from.file_stem().unwrap_or_default().to_string_lossy();
    let at = put_into(&from, dir, &name, own.item.ending()).map_err(|e| tf!("Could not write to {}: {}", dir.display(), plain(&e)))?;
    Ok(Media { name: own.item.name.clone(), credit: own.item.credit(), ..probe(&at)? })
}

impl Item {
    /// a number for the player, none that Freesound would give
    fn number(&self) -> u64 {
        u64::from_str_radix(&self.sha256[..15], 16).unwrap_or(0) | 1 << 63
    }
    fn fits(&self, word: &str) -> bool {
        let all = [&self.name, &self.by, &self.pack_name, &self.words, t!(self.kind.name())].map(|s: &str| s.to_lowercase()).join(" ");
        word.to_lowercase().split_whitespace().all(|w| all.contains(w))
    }
}

impl Editor {
    fn packs_shop(&self) -> Shop {
        #[cfg(test)]
        if let Some(s) = &self.packs.shop {
            return s.clone();
        }
        Shop::new()
    }

    /// Opens it in the tab that is open, or in the one with the effects.
    pub fn show_packs(&mut self) {
        self.show_panel = Some(crate::ui::workspace::Panel::Library);
        let tab = crate::ui::library::at(&self.ctx);
        // stays English, it is looked up
        let tab = if kinds(tab).is_some() { tab } else { "Effects" };
        crate::ui::library::show_tab(&self.ctx, tab);
        self.packs.open = Some(tab);
    }

    pub fn show_animations_of_others(&mut self) {
        crate::ui::library::show_tab(&self.ctx, t!("Effects"));
        self.show_packs();
        (self.packs.kind, self.packs.mine) = (Some(Kind::Animation), false);
    }

    fn own(&self, item: &Item) -> Option<&Own> {
        self.packs.own.iter().find(|o| o.item.key() == item.key())
    }

    /// Takes these, after a yes for those that are programs. A sticker or a sound goes to `at` as well.
    fn take_shared(&mut self, items: Vec<Item>, at: Option<Drop>) {
        let (ask, rest): (Vec<_>, Vec<_>) = items.into_iter().partition(|i| i.kind.runs());
        self.packs.ask.extend(ask);
        self.fetch_shared(rest, at);
    }
    fn fetch_shared(&mut self, items: Vec<Item>, at: Option<Drop>) {
        let items: Vec<_> = items.into_iter().filter(|i| self.packs.coming.insert(i.key())).collect();
        if items.is_empty() {
            return;
        }
        let (shop, now) = (self.packs_shop(), self.opened());
        self.spawn(move || {
            let all: Vec<_> = items.iter().map(|i| install(&shop, i, &home())).collect();
            Msg::Do(Box::new(move |ed| {
                items.iter().for_each(|i| _ = ed.packs.coming.remove(&i.key()));
                ed.packs.looked = None;
                all.iter().filter_map(|r| r.as_ref().err()).take(3).for_each(|e| ed.complain(e.clone()));
                let good: Vec<&Own> = all.iter().flatten().collect();
                match (&good[..], at) {
                    ([one], Some(at)) if ed.opened() == now => ed.put_shared((*one).clone(), at),
                    ([one], _) => ed.say(arrived(&one.item)),
                    ([], _) => {}
                    (many, _) => ed.say(tf!("{n} things are yours now", n = many.len())),
                }
            }))
        });
    }

    fn put_shared(&mut self, own: Own, at: Drop) {
        let sticker = own.item.kind == Kind::Sticker;
        // stays English
        let dir = self.beside(if sticker { "Stickers" } else { "Sounds" });
        self.spawn_here(move || {
            let m = bring(&own, &home(), &dir);
            Msg::Do(Box::new(move |ed| match m {
                Ok(m) if sticker => ed.put_sticker(m, at),
                m => ed.receive(Msg::Imported(vec![m], Some(at))),
            }))
        });
    }
    fn put_sticker(&mut self, m: Media, at: Drop) {
        let loops = m.loops;
        let id = self.adopt(m);
        let p = self.edit();
        let Some((kind, mut c)) = p.clip_from(id, at.frame) else { return };
        if loops {
            // one round of it is over in a moment
            c.len = c.len.max((p.fps.f64() * 5.0).round() as i64);
        }
        c.anim(Param::Scale).v = STICKER;
        let new = c.id;
        match at.row {
            Some((_, row)) => _ = p.drop_in(kind, c, row, at.frame, Landing::Fit),
            None => p.place_on_top(c),
        }
        self.sel = [new].into();
        self.go_see(&[new].into());
    }

    fn forget_shared(&mut self, own: &Own) {
        if let Err(e) = remove(own, &home()) {
            self.complain(tf!("Could not delete {}: {e}", own.item.name));
        }
        self.packs.looked = None;
    }

    fn load_packs(&mut self) {
        let shop = self.packs_shop();
        (self.packs.waiting, self.packs.trouble) = (true, None);
        // those that failed get another chance, the others are in the cache
        self.packs.pictures.clear();
        self.spawn(move || {
            let list = shop.list();
            Msg::Do(Box::new(move |ed| {
                let s = &mut ed.packs;
                (s.waiting, s.asked) = (false, Some(Instant::now()));
                match list {
                    Ok(list) => s.list = list,
                    Err(e) => s.trouble = Some(e),
                }
            }))
        });
    }
}

/// where it is now
fn arrived(i: &Item) -> String {
    let name = &i.name;
    match i.kind {
        Kind::Effect | Kind::Transition | Kind::Look => tf!("{name} is in the library now, under Yours"),
        Kind::Lut => tf!("{name} is in Looks now, under LUTs"),
        Kind::Template => tf!("{name} is with your templates now"),
        Kind::Text => tf!("{name} is with the text styles now"),
        Kind::Animation => tf!("{name} is in the details of every clip now, under Animation, Yours"),
        Kind::Sticker | Kind::Sound => tf!("{name} is in your library now"),
    }
}

/// Asks before an effect of somebody else is used for the first time.
pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    if ed.packs.ask.is_empty() {
        return;
    }
    let names: Vec<_> = ed.packs.ask.iter().map(|i| (tf!("{} by {}", i.name, i.by), "")).collect();
    let names: Vec<_> = names.iter().map(|n| (n.0.as_str(), n.1)).collect();
    let (title, why, yes) = if names.len() == 1 {
        (
            t!("An effect that someone else wrote"),
            t!(
                "It's a small program for your graphics card. It can't read your files or go online, but a bad one can slow your computer down. rustcut tests it before you use it."
            ),
            t!("Take it"),
        )
    } else {
        (
            t!("Effects that someone else wrote"),
            t!(
                "They're small programs for your graphics card. They can't read your files or go online, but a bad one can slow your computer down. rustcut tests each one before you use it."
            ),
            t!("Take them"),
        )
    };
    match trust(ctx, title, "shared-effects", &names, why, [yes, t!("No, thanks"), t!("Nothing is downloaded")]) {
        Some(true) => {
            let all = std::mem::take(&mut ed.packs.ask);
            ed.fetch_shared(all, None);
        }
        Some(false) => ed.packs.ask.clear(),
        None => {}
    }
}

/// A tab of the library with the way to what others share at its lower edge, or that instead of the tab. A low panel needs its room
/// for the cards, there the command "What others share" opens it.
pub fn over(ed: &mut Editor, ui: &mut Ui, tab: &'static str, inside: impl FnOnce(&mut Editor, &mut Ui)) {
    let (all, open) = (ui.available_rect_before_wrap(), ed.packs.open == Some(tab));
    if kinds(tab).is_none() || all.height() < 280.0 && !open {
        return inside(ed, ui);
    }
    let strip = all.with_min_y(all.bottom() - theme::BAR);
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(all.with_max_y(strip.top() - 4.0)).id_salt("above others"));
    if open {
        view(ed, &mut inner, tab);
    } else {
        inside(ed, &mut inner);
    }
    if way(ui, strip.with_max_x(strip.right() - 4.0), open) {
        ed.packs.open = (!open).then_some(tab);
    }
    ui.advance_cursor_after_rect(all);
}

/// The switch between one's own things and those of others, true when it was clicked. While it is on, how to share something stands beside it.
fn way(ui: &mut Ui, rect: Rect, open: bool) -> bool {
    let wide = if open { (rect.width() * 0.5).min(170.0) } else { 0.0 };
    if open {
        share(ui, |ui, b| ui.put(rect.with_min_x(rect.right() - wide + 4.0), b));
    }
    let r = toggle(ui, rect.with_max_x(rect.right() - wide), icons::USERS, "From others", open);
    let hint = if open {
        t!("Back to what was here")
    } else {
        t!("Free things that people share. The list comes from github.io when you open this")
    };
    r.on_hover_text(hint).clicked()
}

fn share(ui: &mut Ui, put: impl FnOnce(&mut Ui, egui::Button) -> egui::Response) {
    if put(ui, big("Share yours")).on_hover_text(t!("How to add something of your own, on github.com")).clicked() {
        open_page(PACKS);
    }
}

/// the same for a window without tabs, at its upper right
pub fn button(ed: &mut Editor, ui: &mut Ui) {
    let open = ed.packs.open == Some(TEMPLATES);
    if open {
        share(ui, |ui, b| ui.add(b));
    }
    if ui.add(big(if open { t!("Back") } else { t!("From others") })).clicked() {
        ed.packs.open = (!open).then_some(TEMPLATES);
    }
}
pub fn is_open(ed: &Editor, place: &str) -> bool {
    ed.packs.open == Some(place)
}

fn tools(ed: &mut Editor, ui: &mut Ui, kinds: &[Kind]) {
    let row = ui.allocate_exact_size(vec2(ui.available_width() - 4.0, theme::ROW), Sense::hover()).0;
    let list = row.with_min_x(row.right() - (row.width() * 0.4).min(150.0)).with_max_x(row.right() - 28.0);
    ui.put(row.with_max_x(list.left() - 6.0), TextEdit::singleline(&mut ed.packs.word).hint_text(t!("Search")));
    let s = &mut ed.packs;
    let now = if s.mine { t!("Already mine") } else { s.kind.map_or(t!("All"), |k| t!(k.name())) };
    let mut side = ui.new_child(egui::UiBuilder::new().max_rect(list).id_salt("kinds"));
    dropdown("kinds", list.width() - 8.0, now).show_ui(&mut side, |ui| {
        if ui.selectable_label(s.kind.is_none() && !s.mine, t!("All")).clicked() {
            (s.kind, s.mine) = (None, false);
        }
        for k in kinds.iter().filter(|_| kinds.len() > 1) {
            if ui.selectable_label(s.kind == Some(*k) && !s.mine, t!(k.name())).clicked() {
                (s.kind, s.mine) = (Some(*k), false);
            }
        }
        if ui.selectable_label(s.mine, t!("Already mine")).clicked() {
            (s.kind, s.mine) = (None, true);
        }
    });
    let again = row.with_min_x(row.right() - 24.0);
    if s.waiting {
        ui.put(again.shrink(4.0), Spinner::new());
    } else if icon_at(ui, again, ui.scope_id().with("again"), icons::ARROW_CLOCKWISE, None, t!("Load the list again")).clicked() {
        ed.load_packs();
    }
    ui.add_space(4.0);
}

/// what is there of these kinds, in all the room there is
pub fn view(ed: &mut Editor, ui: &mut Ui, place: &str) {
    let kinds = kinds(place).unwrap_or_default();
    if ed.packs.looked.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
        (ed.packs.own, ed.packs.looked) = (owned(&home()), Some(Instant::now()));
    }
    if !ed.packs.waiting && ed.packs.asked.is_none_or(|t| t.elapsed() > FRESH) {
        ed.load_packs();
    }
    tools(ed, ui, kinds);
    let s = &ed.packs;
    let one = s.kind.filter(|k| kinds.contains(k));
    let of_here = |i: &&Item| one.map_or(kinds.contains(&i.kind), |k| i.kind == k);
    // what was taken stays usable without the internet, or when it is gone from the list
    let gone = s.own.iter().map(|o| &o.item).filter(|i| !s.list.iter().any(|l| l.key() == i.key()));
    let all: Vec<Item> = s.list.iter().chain(gone).filter(of_here).cloned().collect();
    let mine = |i: &Item| !s.mine || ed.own(i).is_some();
    let shown: Vec<Item> = all.iter().filter(|i| i.fits(&s.word) && mine(i)).cloned().collect();
    if let Some(e) = s.trouble.clone() {
        if shown.is_empty() {
            let area = ui.available_rect_before_wrap();
            empty(ui, area.with_max_y(area.bottom() - 60.0), icons::PROHIBIT, &e, "");
            let button = Rect::from_center_size(pos2(area.center().x, area.bottom() - 40.0), vec2(110.0, theme::BAR));
            if ui.put(button, main("Try again")).clicked() {
                ed.load_packs();
            }
            return;
        }
        ui.add(egui::Label::new(egui::RichText::new(e).font(theme::SMALL).color(theme::KEY)).wrap());
    }
    if shown.is_empty() {
        let area = ui.available_rect_before_wrap();
        return match () {
            _ if s.waiting => _ = ui.put(Rect::from_center_size(area.center(), vec2(24.0, 24.0)), Spinner::new()),
            _ if all.is_empty() => {
                empty(ui, area, icons::USERS, "Nobody has shared one yet", "Yours can be the first: Share yours says how")
            }
            _ if s.mine && s.word.trim().is_empty() => {
                empty(ui, area, icons::USERS, "You haven't taken any yet", "Choose All to see what there is")
            }
            _ => empty(ui, area, "", "Nothing found", "Try another word, or choose All"),
        };
    }
    const LINE: f32 = 15.0;
    let mut run = None;
    // a wave needs less room than a picture
    let high = |w: f32| if kinds == [Kind::Sound] { 48.0 } else { (w * 9.0 / 16.0).round() };
    grid(ui, shown.len(), 104.0, |w| high(w) + CARD_NAME + LINE, &mut |ui, i, rect| {
        run = ui.push_id(shown[i].key(), |ui| card(ed, ui, &shown[i], rect, LINE)).inner.or(run.take());
    });
    if let Some((i, what)) = run {
        act(ed, i, what);
    }
}

enum Do {
    /// what a click on the card does
    Main,
    Listen,
    Remove,
    Pack,
    Credit,
    Page,
}

fn act(ed: &mut Editor, i: Item, what: Do) {
    let own = ed.own(&i).cloned();
    match (what, own) {
        (Do::Main, Some(o)) if i.kind.is_media() && o.item.sha256 == i.sha256 => {
            let at = Drop { row: None, frame: ed.head() };
            ed.put_shared(o, at);
        }
        (Do::Main, _) if i.kind.is_media() => {
            let at = Drop { row: None, frame: ed.head() };
            ed.take_shared(vec![i], Some(at));
        }
        (Do::Main, Some(o)) if o.item.sha256 == i.sha256 => {
            // it stands where all of its kind stand
            match i.kind {
                Kind::Animation => ed.say(arrived(&i)),
                Kind::Effect => crate::ui::library::effects::look_for(&ed.ctx, &i.name),
                Kind::Transition => crate::ui::library::transitions::look_for(&ed.ctx, &i.name),
                _ => {}
            }
            ed.packs.open = None;
        }
        (Do::Main, _) => ed.take_shared(vec![i], None),
        (Do::Listen, own) => {
            let (shop, id) = (ed.packs_shop(), i.number());
            freesound::hear(ed, id, move || probe(&own.map_or_else(|| shop.fetch(&i), |o| Ok(home().join(o.file)))?));
        }
        (Do::Remove, Some(o)) => ed.forget_shared(&o),
        (Do::Remove, None) => {}
        (Do::Pack, _) => {
            let rest: Vec<Item> = ed.packs.list.iter().filter(|x| x.pack == i.pack && ed.own(x).is_none()).cloned().collect();
            ed.take_shared(rest, None);
        }
        (Do::Credit, _) => {
            i.credit().iter().for_each(|c| ed.ctx.copy_text(c.line()));
            ed.say("Its credit was copied");
        }
        (Do::Page, _) => open_page(&i.page()),
    }
}

fn picture(ed: &mut Editor, i: &Item) -> Option<TextureHandle> {
    let key = i.key();
    if let Some(known) = ed.packs.pictures.get(&key) {
        return known.clone();
    }
    ed.packs.pictures.insert(key.clone(), None);
    let (shop, item, ctx) = (ed.packs_shop(), i.clone(), ed.ctx.clone());
    ed.spawn(move || {
        let made = shop.picture(&item).and_then(|p| image(&p)).map(|i| {
            let image = ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba);
            ctx.load_texture("shared", image, Default::default())
        });
        Msg::Do(Box::new(move |ed| _ = ed.packs.pictures.insert(key, made)))
    });
    None
}

fn card(ed: &mut Editor, ui: &mut Ui, i: &Item, rect: Rect, line: f32) -> Option<(Item, Do)> {
    let card = Card::new(ui, rect.with_max_y(rect.bottom() - line), &i.name);
    let own = ed.own(i).cloned();
    let old = own.as_ref().is_some_and(|o| o.item.sha256 != i.sha256);
    let (licence, about) = i.licence();
    let paint = ui.painter().clone();
    let small = elided(&paint, rect.width() * 0.5, licence, theme::SMALL, theme::DIM);
    let at = pos2(rect.right() - small.size().x, rect.bottom() - line / 2.0 - 1.0);
    elide(&paint, pos2(rect.left(), at.y), at.x - 6.0 - rect.left(), &i.by, theme::SMALL, theme::DIM);
    paint.galley(at - vec2(0.0, small.size().y / 2.0), small, theme::DIM);

    let tex = picture(ed, i);
    let sound = i.kind == Kind::Sound;
    let wave = ed.freesound.wave(i.number()).cloned();
    let draw = |paint: &Painter, r: Rect| match &tex {
        Some(t) => {
            let own = t.resolution_vec2();
            let edge = if i.kind == Kind::Sticker { 6.0 } else { 0.0 };
            let at = Rect::from_center_size(r.center(), own * ((r.size() - vec2(edge, edge)) / own).min_elem());
            paint.image(t.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None if sound => freesound::wave(paint, r.shrink2(vec2(32.0, 8.0)), wave.as_ref(), None),
        None => icons::paint(paint, r.center(), icons::USERS, 24.0, theme::DIM, false),
    };
    draw(&paint, card.pic);
    let mut run = None;
    if ed.packs.coming.contains(&i.key()) {
        ui.put(Rect::from_center_size(card.pic.center(), vec2(24.0, 24.0)), Spinner::new());
    } else {
        let (icon, hint) = match () {
            _ if i.kind.is_media() => (icons::PLUS, t!("Add at the playhead")),
            _ if old => (icons::ARROW_CLOCKWISE, t!("There is a newer version, take it")),
            _ if own.is_some() => (icons::ARROW_RIGHT, t!("It's yours already, show where it is")),
            _ => (icons::ARROW_DOWN, t!("Take it, it's free")),
        };
        if card.sign(ui, ed.settings.one_click, icon, hint) {
            run = Some(Do::Main);
        }
    }
    if own.is_some() {
        let at = card.pic.left_top() + vec2(12.0, 12.0);
        paint.circle_filled(at, 9.0, theme::BACK.gamma_multiply(0.85));
        icons::paint(&paint, at, icons::CHECK, 12.0, theme::TEXT, false);
    }
    if sound {
        let id = i.number();
        let now = ed.player.frame();
        let heard = ed.freesound.heard(id, now);
        let corner = Rect::from_min_size(card.pic.left_bottom() + vec2(4.0, -26.0), vec2(22.0, 22.0));
        let (sign, word) = if heard.is_some() { (icons::STOP, t!("Stop")) } else { (icons::PLAY, t!("Listen")) };
        let r = chip(ui, &paint, corner, card.r.id.with("listen"), sign).on_hover_text(word);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, word));
        if r.clicked() {
            run = Some(Do::Listen);
        }
        if let Some(at) = heard {
            let done = Rect::from_min_size(card.pic.left_bottom() - vec2(0.0, 2.0), vec2(card.pic.width() * at.min(1.0), 2.0));
            paint.rect_filled(done, 0.0, theme::TEXT);
        }
    }
    if i.kind.is_media() {
        let (item, soon) = (i.clone(), soon(i));
        card.drag(ui, Far { soon, add: Box::new(move |ed, at| ed.drop_shared(item.clone(), at)) }, &i.name, draw);
    }
    let r = card.r.on_hover_ui(|ui| {
        ui.set_max_width(280.0);
        ui.label(seen(&i.name));
        ui.weak(tf!("by {}, from the pack {}", seen(&i.by), seen(&i.pack_name)));
        ui.label(format!("{licence}: {}.", t!(about)));
        ui.weak(size_name(i.size));
    });
    let rest = ed.packs.list.iter().filter(|x| x.pack == i.pack && ed.own(x).is_none()).count();
    r.context_menu(|ui| {
        let mut line = |ui: &mut Ui, name: &str, what: Do| {
            if ui.button(name).clicked() {
                run = Some(what);
                ui.close();
            }
        };
        if i.kind.is_media() {
            line(ui, t!("Add at the playhead"), Do::Main);
        } else if own.is_none() || old {
            line(ui, t!("Take it"), Do::Main);
        }
        if rest > 1 {
            line(ui, &tf!("Take all {rest} from {}", i.pack_name), Do::Pack);
        }
        if i.credit().is_some_and(|c| c.licence != Licence::Zero) {
            line(ui, t!("Copy its credit"), Do::Credit);
        }
        line(ui, t!("Show its page"), Do::Page);
        if own.is_some() {
            line(ui, t!("Remove from the library"), Do::Remove);
        }
    });
    run.map(|w| (i.clone(), w))
}

/// what it will be in a project, to show where it goes before it is there
fn soon(i: &Item) -> Media {
    let still = i.kind == Kind::Sticker;
    let sounds = if still { vec![] } else { vec![Sound { name: String::new(), channels: 2 }] };
    let (w, h) = if still { (512, 512) } else { (0, 0) };
    // stays English
    let path = format!("{} on its way", i.key()).into();
    Media {
        path,
        name: i.name.clone(),
        dur: if still { 0.0 } else { 2.0 },
        still,
        video: still,
        audio: !still,
        w,
        h,
        sounds,
        ..Default::default()
    }
}

impl Editor {
    fn drop_shared(&mut self, i: Item, at: Drop) {
        match self.own(&i).cloned() {
            Some(o) => self.put_shared(o, at),
            None => self.take_shared(vec![i], Some(at)),
        }
    }
}

#[cfg(test)]
#[path = "packs/tests.rs"]
mod tests;
