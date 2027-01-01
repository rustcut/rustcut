//! "Yours" in the tabs Elements and Sound: logos, stickers, music and sounds that somebody uses in many videos. rustcut has a copy
//! of each in the folder with everything of one's own, and a project gets a copy of that one beside it. So nothing is missing
//! anywhere when the original is moved or the one in the library is removed. What was taken from packs is shown here too.
use super::{Far, freesound, show_tab};
use crate::audio::Bank;
use crate::fetch::sha256;
use crate::media::{film, free_space, probe_as};
use crate::model::*;
use crate::packs::{Kind, put_into};
use crate::ui::editor::unfold;
use crate::ui::export::size_name;
use crate::ui::files::name_trouble;
use crate::ui::packs::{self, Own, home};
use crate::ui::thumbs::Strip;
use crate::ui::widgets::{self, CARD_NAME, Card, big, chip, drop_frame, dropdown, elided, empty, grid, icon_at, icons, main, modal, seen};
use crate::ui::{Drop, Editor, Msg, theme};
use eframe::egui::{self, Color32, Key, Painter, Rect, Sense, Spinner, TextEdit, Ui, pos2, vec2};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// seconds from which on a sound is music, until somebody says something else
const MUSIC: f64 = 30.0;
/// bytes from which on somebody is asked before there are two of it
const LARGE: u64 = 200_000_000;
/// how high a new sticker is in the video
pub const STICKER: f32 = 0.4;
const NAME: usize = 60;

/// one of them, `media.path` is below `home` in the list on the disk and whole everywhere else
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub media: Media,
    sha256: String,
    size: u64,
    music: bool,
    /// how its wave looks
    bars: Vec<u8>,
    /// it is from a pack, which has a list of its own
    #[serde(skip)]
    pack: Option<Own>,
}

impl Kept {
    pub(in crate::ui) fn taken(own: &Own, home: &Path) -> Kept {
        let i = &own.item;
        let sticker = i.kind == Kind::Sticker;
        let media = Media {
            path: home.join(&own.file),
            name: i.name.clone(),
            credit: i.credit(),
            video: sticker,
            still: sticker,
            alpha: sticker,
            audio: !sticker,
            w: 512,
            h: 512,
            ..Default::default()
        };
        Kept { media, sha256: i.sha256.clone(), size: i.size, pack: Some(own.clone()), ..Default::default() }
    }
    fn fits(&self, word: &str) -> bool {
        let by = self.media.credit.as_ref().map_or("", |c| &c.by);
        let all = format!("{} {by} {}", self.media.name, self.media.path.extension().unwrap_or_default().to_string_lossy()).to_lowercase();
        word.to_lowercase().split_whitespace().all(|w| all.contains(w))
    }
    /// what it is called in a list
    pub fn kind(&self) -> &'static str {
        match (self.media.video, self.music) {
            _ if is_film(&self.media) => "Video",
            (true, _) => "Sticker",
            (_, true) => "Music",
            _ => "Sound",
        }
    }
}

/// A number for the player, none that Freesound would give.
pub fn number(sha256: &str) -> u64 {
    sha256.get(..15).and_then(|s| u64::from_str_radix(s, 16).ok()).unwrap_or(0) | 1 << 63
}

/// A name as every system takes it for a file.
pub fn safe(name: &str) -> String {
    let bad = |c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c);
    let s: String = name.chars().take(NAME).map(|c| if bad(c) { '_' } else { c }).collect();
    let s = s.trim().trim_end_matches(['.', ' ']);
    if s.is_empty() || name_trouble(s).is_some() { format!("_{s}") } else { s.into() }
}

// the files and the list of them

fn record(home: &Path) -> PathBuf {
    home.join("yours.json")
}
/// None when there is a list that nobody can read
fn read(home: &Path) -> std::io::Result<Option<Vec<Kept>>> {
    match std::fs::read(record(home)) {
        Ok(t) => Ok(serde_json::from_slice(&t).ok()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Some(vec![])),
        Err(e) => Err(e),
    }
}
/// Other windows write it too, so it is read again under a lock.
fn change(home: &Path, how: impl FnOnce(&mut Vec<Kept>)) -> Result<(), String> {
    let write = || {
        std::fs::create_dir_all(home)?;
        let lock = File::options().write(true).create(true).truncate(false).open(record(home).with_extension("lock"))?;
        lock.lock()?;
        let mut all = match read(home)? {
            Some(all) => all,
            None => {
                rename_file(&record(home), &record(home).with_extension("damaged"))?;
                vec![]
            }
        };
        how(&mut all);
        replace_file(&record(home), &serde_json::to_vec(&all)?)
    };
    write().map_err(|e| plain(&e))
}
/// Those whose file is there, the newest first, and then those from packs.
fn all(home: &Path) -> Vec<Kept> {
    let mut all = read(home).ok().flatten().unwrap_or_default();
    all.iter_mut().for_each(|k| k.media.path = home.join(&k.media.path));
    all.retain(|k| k.media.path.is_file());
    let packs = packs::owned(home).into_iter().filter(|o| o.item.kind.is_media()).map(|o| Kept::taken(&o, home));
    let packs: Vec<_> = packs.filter(|p| all.iter().all(|k| k.sha256 != p.sha256)).collect();
    all.extend(packs);
    all
}

/// why this one is nothing for the library
pub fn refuses(m: &Media) -> Option<&'static str> {
    m.is_line().then_some("a compound clip can't be kept in the library")
}

/// A file for the library, and what the project knows about it.
#[derive(Clone)]
struct Wish {
    from: PathBuf,
    like: Option<Media>,
}

/// Copies it, unless the same is there already: then that one and false. Takes long.
fn keep(wish: &Wish, home: &Path, bank: &Bank) -> Result<(Kept, bool), String> {
    let (from, like) = (&wish.from, wish.like.as_ref());
    let m = probe_as(from, like.map(|m| m.treat.chosen()).unwrap_or_default())?;
    let whole = like.map_or(&m.name, |l| &l.name);
    let ending = from.extension().unwrap_or_default().to_string_lossy().into_owned();
    let name = whole.strip_suffix(&format!(".{ending}")).unwrap_or(whole);
    let name = Some(one_line(name, NAME)).filter(|n| !n.is_empty()).unwrap_or_else(|| t!("Unnamed").into());
    if let Some(why) = refuses(&m) {
        return Err(format!("{name}: {}", t!(why)));
    }
    let bad = |e: std::io::Error| format!("{name}: {}", plain(&e));
    let size = std::fs::metadata(from).map_err(bad)?.len();
    let sum = File::open(from).and_then(sha256).map_err(bad)?;
    let there = || all(home).into_iter().find(|k| k.sha256 == sum);
    if let Some(old) = there() {
        return Ok((old, false));
    }
    let bars = if m.video {
        vec![]
    } else {
        freesound::ready(bank, Media { id: 1, ..m.clone() }, Project::default().fps).map_err(|e| format!("{name}: {e}"))?.1
    };
    let folder = home.join(if m.video { "stickers" } else { "sounds" });
    let at = put_into(from, &folder, &safe(&name), &ending.to_lowercase()).map_err(bad)?;
    let path = at.strip_prefix(home).map_err(|e| e.to_string())?.into();
    let music = !m.video && m.dur > MUSIC;
    let media = Media { path, name: name.clone(), credit: like.and_then(|l| l.credit.clone()), ..m };
    let new = Kept { media, sha256: sum.clone(), size, music, bars, pack: None };
    // another window may have been faster
    let put = |all: &mut Vec<Kept>| {
        if all.iter().all(|k| k.sha256 != sum) {
            all.insert(0, new);
        }
    };
    if let Err(e) = change(home, put) {
        let _ = std::fs::remove_file(at);
        return Err(format!("{name}: {e}"));
    }
    there().map(|k| (k, true)).ok_or_else(|| bad(std::io::ErrorKind::NotFound.into()))
}

fn edit(k: &Kept, home: &Path, how: impl Fn(&mut Kept)) -> Result<(), String> {
    change(home, |all| all.iter_mut().filter(|o| o.sha256 == k.sha256).for_each(how))
}

fn remove(k: &Kept, home: &Path) -> Result<(), String> {
    if let Some(own) = &k.pack {
        return packs::remove(own, home);
    }
    match std::fs::remove_file(&k.media.path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(plain(&e)),
        _ => {}
    }
    change(home, |all| all.retain(|o| o.sha256 != k.sha256))
}

/// One for a project: a copy next to it, so nothing is missing when the one of the library goes.
fn bring(k: &Kept, dir: &Path) -> Result<Media, String> {
    let m = &k.media;
    let ending = m.path.extension().unwrap_or_default().to_string_lossy();
    let at = put_into(&m.path, dir, &safe(&m.name), &ending).map_err(|e| tf!("Could not write to {}: {}", dir.display(), plain(&e)))?;
    Ok(Media { name: m.name.clone(), credit: m.credit.clone(), ..probe_as(&at, m.treat.chosen())? })
}

/// an intro or something before a green screen, and no sticker
fn is_film(m: &Media) -> bool {
    m.video && !m.still && !m.loops && !m.alpha && !m.is_lottie()
}

/// Films, and something with the shape of the video and large enough, were made for all of it, like a frame or a lower third.
fn covers(m: &Media, p: &Project) -> bool {
    if is_film(m) {
        return true;
    }
    let shape = |w: u32, h: u32| w as f32 / h.max(1) as f32;
    m.w.max(m.h) >= 1280 && (shape(m.w, m.h) / shape(p.w, p.h) - 1.0).abs() < 0.01
}

// the window

#[derive(Default)]
pub struct State {
    all: Arc<Vec<Kept>>,
    pub looked: Option<Instant>,
    word: String,
    /// only music, or only sounds
    only: Option<bool>,
    /// files on their way into it
    coming: usize,
    /// large ones that wait for a yes, their size, and the disk has so much room
    ask: Option<(Vec<Wish>, u64, Option<u64>, bool)>,
    name: Option<(Kept, String)>,
    remove: Option<Kept>,
    strips: HashMap<String, Option<Film>>,
    making: usize,
}

/// it moves while the mouse is on it
struct Film {
    strip: Strip,
    /// it would not be seen on our dark ground
    dark: bool,
}

pub fn list(ed: &mut Editor) -> Arc<Vec<Kept>> {
    let s = &mut ed.packs.yours;
    if s.looked.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
        let new = all(&home());
        if new != *s.all {
            s.all = new.into();
        }
        s.looked = Some(Instant::now());
    }
    s.all.clone()
}
pub fn any(ed: &mut Editor, sound: bool) -> bool {
    list(ed).iter().any(|k| k.media.video != sound)
}

/// Looks how large they are first. `show`: the first of them is brought to the front.
fn take(ed: &mut Editor, all: Vec<Wish>, show: bool) {
    if all.is_empty() {
        return;
    }
    ed.chosen(&all.iter().map(|w| w.from.clone()).collect::<Vec<_>>());
    ed.spawn(move || {
        let of = |w: Wish| unfold(vec![w.from]).into_iter().map(move |from| Wish { from, like: w.like.clone() });
        let all: Vec<Wish> = all.into_iter().flat_map(of).collect();
        let bytes = all.iter().filter_map(|w| std::fs::metadata(&w.from).ok()).map(|m| m.len()).sum();
        let free = free_space(&home());
        Msg::Do(Box::new(move |ed| {
            if bytes > LARGE {
                ed.packs.yours.ask = Some((all, bytes, free, show));
            } else {
                copy(ed, all, show);
            }
        }))
    });
}
fn copy(ed: &mut Editor, all: Vec<Wish>, show: bool) {
    let (n, bank) = (all.len(), ed.bank.clone());
    ed.packs.yours.coming += n;
    ed.spawn(move || {
        let done: Vec<_> = all.iter().map(|w| keep(w, &home(), &bank)).collect();
        Msg::Do(Box::new(move |ed| {
            let s = &mut ed.packs.yours;
            s.coming -= n;
            s.looked = None;
            done.iter().filter_map(|r| r.as_ref().err()).take(3).for_each(|e| ed.complain(e.clone()));
            let good: Vec<&(Kept, bool)> = done.iter().flatten().collect();
            let Some((first, new)) = good.first() else { return };
            // stays English, it is looked up
            let (name, tab) = (&first.media.name, if first.media.video { "Elements" } else { "Sound" });
            match good.len() {
                1 if *new => ed.say(tf!("{name} is in the library now: {}, Yours", t!(tab))),
                1 => ed.say(tf!("{name} is in the library already: {}, Yours", t!(tab))),
                _ => ed.say(tf!("{n} files are in the library now, under Yours", n = good.len())),
            }
            if show {
                open(ed, tab);
            }
        }))
    });
}

fn open(ed: &mut Editor, tab: &'static str) {
    ed.packs.close();
    ed.packs.yours.word.clear();
    ed.packs.yours.only = None;
    show_tab(&ed.ctx, tab);
    for parts in ["elements", "sound"] {
        ed.ctx.data_mut(|d| d.insert_temp(egui::Id::unique(parts), 0usize));
    }
}

/// Files let go over the library while this tab is open. The list with the files of the project takes sounds into the project.
pub fn dropped(ed: &mut Editor, tab: &str) {
    // stays English, it is looked up
    if !["Elements", "Sound"].contains(&tab) || tab == "Sound" && super::part(&ed.ctx, "sound") == 1 {
        return;
    }
    let other = |p: &Path| {
        let project = p.extension().is_some_and(|e| e == "rustcut");
        project || crate::template::is_template(p) || crate::export::captions::is_captions(p) || crate::ui::fonts::is_font(p)
    };
    let all = ed.dropped.extract_if(.., |p| !other(p)).map(|from| Wish { from, like: None }).collect();
    take(ed, all, true);
}

pub fn keep_files(ed: &mut Editor, files: &BTreeSet<Id>) {
    let good = ed.p.media.iter().filter(|m| files.contains(&m.id) && refuses(m).is_none());
    let all = good.map(|m| Wish { from: m.path.clone(), like: Some(m.clone()) }).collect();
    take(ed, all, false);
}
fn files(ed: &Editor) -> BTreeSet<Id> {
    let of = |id: &Id| ed.p.clip(*id).and_then(|c| ed.p.media_of(c)).filter(|m| refuses(m).is_none() && !ed.is_gone(m));
    ed.selected().iter().filter_map(of).map(|m| m.id).collect()
}
pub fn can_keep(ed: &Editor) -> bool {
    !files(ed).is_empty()
}
pub fn keep_clips(ed: &mut Editor) {
    let files = files(ed);
    if files.is_empty() {
        return ed.say("Only files can be kept in the library");
    }
    keep_files(ed, &files);
}

/// On the timeline, at the playhead when nobody says where.
pub fn put(ed: &mut Editor, k: &Kept, at: Option<Drop>) {
    let at = at.unwrap_or(Drop { row: None, frame: ed.head() });
    let (k, sticker) = (k.clone(), k.media.video);
    // stays English
    let dir = ed.beside(if sticker { "Stickers" } else { "Sounds" });
    ed.spawn_here(move || {
        let m = bring(&k, &dir);
        Msg::Do(Box::new(move |ed| match m {
            Ok(m) if sticker => put_sticker(ed, m, at),
            m => ed.receive(Msg::Imported(vec![m], Some(at))),
        }))
    });
}
fn put_sticker(ed: &mut Editor, m: Media, at: Drop) {
    let (loops, covers) = (m.loops, covers(&m, &ed.p));
    let id = ed.adopt(m);
    let p = ed.edit();
    let Some((kind, mut c)) = p.clip_from(id, at.frame) else { return };
    if loops {
        // one round of it is over in a moment
        c.len = c.len.max((p.fps.f64() * 5.0).round() as i64);
    }
    if !covers {
        c.anim(Param::Scale).v = STICKER;
    }
    let new = c.id;
    match at.row {
        Some((_, row)) => _ = p.drop_in(kind, c, row, at.frame, Landing::Fit),
        None => p.place_on_top(c),
    }
    ed.sel = [new].into();
    ed.go_see(&[new].into());
}

fn choose_files(ed: &Editor) {
    ed.spawn(|| {
        let all = rfd::FileDialog::new().pick_files().unwrap_or_default();
        Msg::Do(Box::new(move |ed| take(ed, all.into_iter().map(|from| Wish { from, like: None }).collect(), true)))
    });
}

/// The button to listen to one on its card, and how far it is. True when it was clicked.
pub fn listen(ed: &mut Editor, ui: &Ui, card: &Card, id: u64) -> bool {
    let (now, paint) = (ed.player.frame(), ui.painter());
    let heard = ed.freesound.heard(id, now);
    let corner = Rect::from_min_size(card.pic.left_bottom() + vec2(4.0, -26.0), vec2(22.0, 22.0));
    let (sign, word) = if heard.is_some() { (icons::STOP, t!("Stop")) } else { (icons::PLAY, t!("Listen")) };
    let r = chip(ui, paint, corner, card.r.id.with("listen"), sign).on_hover_text(word);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, word));
    if let Some(at) = heard {
        let done = Rect::from_min_size(card.pic.left_bottom() - vec2(0.0, 2.0), vec2(card.pic.width() * at.min(1.0), 2.0));
        paint.rect_filled(done, 0.0, theme::TEXT);
    }
    r.clicked()
}

/// What it looks like, `secs` into it.
pub fn picture(ed: &mut Editor, paint: &Painter, rect: Rect, k: &Kept, secs: f64) {
    if !k.media.video {
        paint.rect_filled(rect, theme::ROUND, theme::BACK);
        return match k.bars.is_empty() {
            true if rect.width() < 60.0 => icons::paint(paint, rect.center(), icons::MUSIC_NOTES, icons::SIZE, theme::DIM, false),
            _ => {
                let bars = if k.bars.is_empty() { ed.freesound.wave(number(&k.sha256)) } else { Some(&k.bars) };
                // the button to listen has its place at the left
                let left = if rect.width() < 60.0 { 3.0 } else { 32.0 };
                freesound::wave(paint, rect.shrink2(vec2(3.0, 6.0)).with_min_x(rect.left() + left), bars, None)
            }
        };
    }
    let s = &mut ed.packs.yours;
    if !s.strips.contains_key(&k.sha256) && s.making < 3 {
        s.making += 1;
        s.strips.insert(k.sha256.clone(), None);
        let (m, sum, ctx) = (k.media.clone(), k.sha256.clone(), ed.ctx.clone());
        ed.spawn(move || {
            let made = film(&m, (m.dur / 60.0).max(1.0 / 12.0)).map(|t| {
                let seen = t.frames.iter().flat_map(|f| f.chunks_exact(4)).filter(|p| p[3] > 128);
                let (sum, n) = seen.fold((0u64, 0u64), |(s, n), p| (s + p[0].max(p[1]).max(p[2]) as u64, n + 1));
                let mut strip = Strip::new(&ctx, &t);
                strip.round = Some(m.dur).filter(|d| *d > 0.0);
                Film { strip, dark: m.alpha && n > 0 && sum / n < 90 }
            });
            Msg::Do(Box::new(move |ed| {
                ed.packs.yours.making -= 1;
                ed.packs.yours.strips.insert(sum, made);
            }))
        });
    }
    // a white logo and a black one are seen in every look
    let paint = paint.with_clip_rect(rect.intersect(paint.clip_rect()));
    theme::dark(paint.clip_rect());
    let ground = if k.media.alpha { theme::STAGE } else { theme::BACK };
    let Some(Some(f)) = ed.packs.yours.strips.get(&k.sha256) else {
        paint.rect_filled(rect, theme::ROUND, ground);
        return;
    };
    paint.rect_filled(rect, theme::ROUND, if f.dark { theme::TEXT } else { ground });
    let room = rect.shrink(if k.media.alpha { 4.0 } else { 0.0 });
    let high = (room.width() / f.strip.aspect).min(room.height());
    let at = Rect::from_center_size(rect.center(), vec2(high * f.strip.aspect, high));
    paint.image(f.strip.tex.id(), at, f.strip.uv(secs), Color32::WHITE);
}

enum Do {
    Add,
    Listen,
    Name,
    Music(bool),
    Credit,
    Remove,
}

pub fn show(ed: &mut Editor, ui: &mut Ui, sound: bool) {
    let all = list(ed);
    let here: Vec<&Kept> = all.iter().filter(|k| k.media.video != sound).collect();
    if here.is_empty() {
        return nothing(ed, ui, sound);
    }
    tools(ed, ui, sound);
    let s = &ed.packs.yours;
    let shown: Vec<&Kept> = here.into_iter().filter(|k| k.fits(&s.word) && (!sound || s.only.is_none_or(|m| m == k.music))).collect();
    if shown.is_empty() {
        let hint = if s.only.is_some() { t!("Try another word, or choose All") } else { t!("Try another word") };
        return empty(ui, ui.available_rect_before_wrap(), "", "Nothing found", hint);
    }
    let (high, line) = if sound { (48.0, 15.0) } else { (0.0, 0.0) };
    let high = |w: f32| if sound { high } else { (w * 9.0 / 16.0).round() };
    let mut run = None;
    grid(ui, shown.len(), 104.0, |w| high(w) + CARD_NAME + line, &mut |ui, i, rect| {
        let hit = ui.push_id(&shown[i].sha256, |ui| card(ed, ui, shown[i], rect, line)).inner;
        run = hit.map(|w| (i, w)).or(run.take());
    });
    let Some((i, what)) = run else { return };
    let k = shown[i];
    let done = match what {
        Do::Add => return put(ed, k, None),
        Do::Listen => {
            let m = k.media.clone();
            return freesound::hear(ed, number(&k.sha256), move || probe_as(&m.path, m.treat.chosen()));
        }
        Do::Name => return ed.packs.yours.name = Some((k.clone(), k.media.name.clone())),
        Do::Remove => return ed.packs.yours.remove = Some(k.clone()),
        Do::Credit => {
            k.media.credit.iter().for_each(|c| ed.ctx.copy_text(c.line()));
            return ed.say("Its credit was copied");
        }
        Do::Music(on) => edit(k, &home(), |k| k.music = on),
    };
    changed(ed, done);
}

fn changed(ed: &mut Editor, done: Result<(), String>) {
    ed.packs.yours.looked = None;
    if let Err(e) = done {
        ed.complain(tf!("Could not change the library: {e}"));
    }
}

fn tools(ed: &mut Editor, ui: &mut Ui, sound: bool) {
    let row = ui.allocate_exact_size(vec2(ui.available_width() - 4.0, theme::ROW), Sense::hover()).0;
    let add = row.with_min_x(row.right() - 24.0);
    let s = &mut ed.packs.yours;
    let mut right = add.left() - 6.0;
    if sound {
        let list = Rect::from_x_y_ranges(right - (row.width() * 0.35).min(110.0)..=right, row.y_range());
        right = list.left() - 6.0;
        let name = |o: Option<bool>| o.map_or(t!("All"), |m| if m { t!("Music") } else { t!("Sounds") });
        let mut side = ui.new_child(egui::UiBuilder::new().max_rect(list).id_salt("only"));
        dropdown("only", list.width() - 8.0, name(s.only)).show_ui(&mut side, |ui| {
            [None, Some(true), Some(false)].into_iter().for_each(|o| _ = ui.selectable_value(&mut s.only, o, name(o)));
        });
    }
    ui.put(row.with_max_x(right), TextEdit::singleline(&mut s.word).hint_text(t!("Search")));
    if s.coming > 0 {
        ui.put(add.shrink(4.0), Spinner::new()).on_hover_text(t!("Copying files into the library"));
    } else if icon_at(ui, add, ui.scope_id().with("add"), icons::FOLDER_OPEN, None, t!("Add files"))
        .on_hover_text(t!("Add files"))
        .clicked()
    {
        choose_files(ed);
    }
    ui.add_space(4.0);
}

/// the whole empty area is the button
fn nothing(ed: &mut Editor, ui: &mut Ui, sound: bool) {
    let area = ui.available_rect_before_wrap().shrink2(vec2(0.0, 6.0));
    let r = ui.allocate_rect(area, Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("Add files")));
    drop_frame(ui, area, r.hovered());
    let hint = t!("They stay here for every project. Or right click a file you already use: Keep in the library");
    if ed.packs.yours.coming > 0 {
        ui.put(Rect::from_center_size(area.center(), vec2(24.0, 24.0)), Spinner::new());
    } else if sound {
        empty(ui, area, icons::MUSIC_NOTES, "Drop your music and sounds here or click", hint);
    } else {
        empty(ui, area, icons::BOOKMARK_SIMPLE, "Drop your logos and stickers here or click", hint);
    }
    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        choose_files(ed);
    }
}

fn card(ed: &mut Editor, ui: &mut Ui, k: &Kept, rect: Rect, line: f32) -> Option<Do> {
    let m = &k.media;
    let card = Card::new(ui, rect.with_max_y(rect.bottom() - line), &m.name);
    let paint = ui.painter().clone();
    let moves = card.over && m.video && m.dur > 0.0;
    let secs = if moves { ui.input(|i| i.time) } else { m.dur * 0.1 };
    if moves {
        ui.ctx().request_repaint_after(Duration::from_millis(40));
    }
    picture(ed, &paint, card.pic, k, secs);
    if line > 0.0 {
        let y = rect.bottom() - line / 2.0 - 1.0;
        let small = |text: &str| elided(&paint, rect.width() * 0.6, text, theme::SMALL, theme::DIM);
        let (kind, long) = (small(t!(k.kind())), small(&if m.dur > 0.0 { widgets::length(m.dur) } else { String::new() }));
        paint.galley(pos2(rect.left(), y - kind.size().y / 2.0), kind, theme::DIM);
        paint.galley(pos2(rect.right() - long.size().x, y - long.size().y / 2.0), long, theme::DIM);
    }
    let mut run = card.plus(ui, ed.settings.one_click, "Add at the playhead").then_some(Do::Add);
    if !m.video && listen(ed, ui, &card, number(&k.sha256)) {
        run = Some(Do::Listen);
    }
    let mine = k.clone();
    let far = Far { soon: m.clone(), add: Box::new(move |ed, at| put(ed, &mine, Some(at))) };
    card.drag(ui, far, &m.name, |paint, r| picture(ed, paint, r, k, 0.0));
    let r = card.r.on_hover_ui(|ui| {
        ui.set_max_width(280.0);
        ui.label(seen(&m.name));
        if let Some(c) = &m.credit {
            ui.weak(format!("{}, {}", seen(&c.by), c.licence_name()));
        }
        ui.weak(size_name(k.size));
    });
    r.context_menu(|ui| {
        let mut line = |ui: &mut Ui, name: &str, what: Do| {
            if ui.button(name).clicked() {
                run = Some(what);
                ui.close();
            }
        };
        line(ui, t!("Add at the playhead"), Do::Add);
        // those of a pack keep the name their author gave them
        if k.pack.is_none() {
            line(ui, t!("Rename"), Do::Name);
        }
        if k.pack.is_none() && !m.video {
            line(ui, if k.music { t!("This is a sound, not music") } else { t!("This is music") }, Do::Music(!k.music));
        }
        if m.credit.as_ref().is_some_and(|c| c.licence != Licence::Zero) {
            line(ui, t!("Copy its credit"), Do::Credit);
        }
        ui.separator();
        line(ui, t!("Remove from the library"), Do::Remove);
    });
    run
}

/// What it asks, whichever panel is open.
pub fn windows(ed: &mut Editor, ctx: &egui::Context) {
    large(ed, ctx);
    rename(ed, ctx);
    confirm(ed, ctx);
}

fn two(ui: &mut Ui, yes: &str) -> bool {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let yes = ui.add(main(yes)).clicked();
        if ui.add(big("Cancel")).clicked() || yes {
            ui.close();
        }
        yes
    })
    .inner
}

fn large(ed: &mut Editor, ctx: &egui::Context) {
    let Some((all, bytes, free, show)) = ed.packs.yours.ask.clone() else { return };
    let room = free.is_none_or(|f| f > bytes);
    let mut yes = false;
    let r = modal(ctx, "large for the library", 340.0, |ui| {
        ui.heading(tf!("Copy {} into the library?", size_name(bytes)));
        ui.weak(t!("rustcut keeps a copy of its own, so it is still there when the original is moved or deleted."));
        if let Some(f) = free {
            let text = egui::RichText::new(tf!("Free on that disk: {}", size_name(f)));
            ui.label(if room { text.weak() } else { text.color(theme::BAD) });
        }
        yes = two(ui, t!("Copy"));
    });
    if yes {
        copy(ed, all, show);
    }
    if yes || r.should_close() {
        ed.packs.yours.ask = None;
    }
}

fn rename(ed: &mut Editor, ctx: &egui::Context) {
    let Some((k, mut name)) = ed.packs.yours.name.take() else { return };
    let mut yes = false;
    let r = modal(ctx, "rename in the library", 300.0, |ui| {
        ui.heading(t!("Rename"));
        let field = ui.add(TextEdit::singleline(&mut name).char_limit(NAME).desired_width(f32::INFINITY));
        let id = field.id.with("begun");
        if !ui.data(|d| d.get_temp(id).unwrap_or(false)) {
            field.request_focus();
            ui.data_mut(|d| d.insert_temp(id, true));
        }
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        yes = two(ui, t!("Rename")) || enter;
        if yes {
            ui.close();
        }
        if yes || ui.should_close() {
            ui.data_mut(|d| d.remove::<bool>(id));
        }
    });
    let new = one_line(&name, NAME);
    if yes && !new.is_empty() {
        let done = edit(&k, &home(), |k| k.media.name = new.clone());
        return changed(ed, done);
    }
    if !r.should_close() {
        ed.packs.yours.name = Some((k, name));
    }
}

fn confirm(ed: &mut Editor, ctx: &egui::Context) {
    let Some(k) = ed.packs.yours.remove.clone() else { return };
    let mut yes = false;
    let r = modal(ctx, "remove from the library", 320.0, |ui| {
        ui.heading(tf!("Remove {} from the library?", seen(&k.media.name)));
        ui.weak(t!("Projects that use it have a copy of their own and stay as they are."));
        yes = two(ui, t!("Remove"));
    });
    if yes {
        let done = remove(&k, &home());
        ed.packs.yours.strips.remove(&k.sha256);
        ed.packs.looked_again();
        changed(ed, done);
    }
    if yes || r.should_close() {
        ed.packs.yours.remove = None;
    }
}

#[cfg(test)]
#[path = "yours/tests.rs"]
mod tests;
