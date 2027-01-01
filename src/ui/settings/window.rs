use super::light::or_light;
use super::{FREESOUND, HEIGHT, PROXIES, PROXY, SNOW, UseProxies, config_dir, keymap, portable, presets};
use crate::fetch::{self, FOOTAGE};
use crate::lang;
use crate::light::Light;
use crate::media::{HWACCEL, cache_at, cache_dir, cache_size, clean_cache, limit_cache, prepare_cache};
use crate::ui::files::Pick;
use crate::ui::widgets::{big, dropdown, icon_button, icons, main, modal, ring, room, scrolls, window};
use crate::ui::workspace::Panel;
use crate::ui::{Action, Editor, Settings, devices, export, fetching, keys, mcp, reach, theme, updating};
use crate::update::{self, Channel, State};
use eframe::egui::{self, Align, DragValue, Layout, RichText, TextEdit, Ui, vec2};
use std::cell::RefCell;
use std::io::ErrorKind;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, atomic::AtomicBool};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Section {
    #[default]
    General,
    Editing,
    Look,
    Easier,
    Playback,
    Storage,
    Updates,
    Ai,
    Shortcuts,
    Devices,
    Check,
}

impl Section {
    const ALL: [(Section, &'static str); 11] = [
        (Section::General, "General"),
        (Section::Editing, "Editing"),
        (Section::Look, "Look"),
        (Section::Easier, "Easier to use"),
        (Section::Playback, "Playback"),
        (Section::Storage, "Storage"),
        (Section::Updates, "Updates and internet"),
        (Section::Ai, mcp::NAME),
        (Section::Shortcuts, "Shortcuts"),
        (Section::Devices, "Gamepads and MIDI"),
        (Section::Check, "Check this computer"),
    ];
}

/// what the rows of a section are drawn for
#[derive(Clone, Copy, Default)]
struct Find<'a> {
    /// only those with these words, in small letters
    words: &'a str,
    /// draw nothing, write down name and explanation of every row
    list: Option<&'a RefCell<Vec<(String, String)>>>,
    spot: Option<(&'a str, bool)>,
}

/// Every setting: where it is, its name, and what is said about it.
pub fn all(ed: &mut Editor, ui: &mut Ui) -> Vec<(Section, String, String)> {
    let mut out = vec![];
    let v = View::default();
    let mut ui = ui.new_child(egui::UiBuilder::new().invisible());
    for (section, name) in Section::ALL {
        let list = RefCell::default();
        if !rows(section, ed, &v, Find { list: Some(&list), ..Default::default() }, &mut ui) {
            out.push((section, name.to_string(), "settings".to_string()));
        }
        out.extend(list.into_inner().into_iter().map(|(name, about)| (section, name, about)));
    }
    out
}

/// The rows of a section. Two have none, they draw themselves.
fn rows(section: Section, ed: &mut Editor, v: &View, find: Find, ui: &mut Ui) -> bool {
    match section {
        Section::General => general(ed, find, ui),
        Section::Editing => editing(ed, find, ui),
        Section::Look => look(ed, find, ui),
        Section::Easier => easier(ed, find, ui),
        Section::Playback => playback(ed, find, ui),
        Section::Storage => storage(ed, v, find, ui),
        Section::Updates => updates(ed, find, ui),
        Section::Ai => ai(ed, find, ui),
        Section::Devices => devices(ed, find, ui),
        Section::Shortcuts | Section::Check => return false,
    }
    true
}

pub const MY_WORDS: &str = "My words";
const SPOT: Duration = Duration::from_millis(2500);

/// Open the window at this setting.
pub fn go(ed: &mut Editor, section: Section, name: &str) {
    let v = &mut ed.settings_view;
    (v.section, v.spot) = (section, Some((name.into(), None)));
    v.search.clear();
    ed.show_settings = true;
}

#[derive(Default)]
pub struct View {
    /// see `go`, with the moment it was first seen
    spot: Option<(String, Option<Instant>)>,
    section: Section,
    was_open: bool,
    saved: Option<Settings>,
    search: String,
    recording: Option<Choosing>,
    conflict: Option<Conflict>,
    /// the menu of its plus is open
    adding: Option<Action>,
    cache: Arc<AtomicU64>,
    busy: Arc<AtomicBool>,
    folder: RefCell<Pick>,
    pub(super) import: Option<(String, serde_json::Value)>,
    check: super::check::Check,
}

impl View {
    /// this page is what one sees, when the window is open
    pub fn shows(&self, s: Section) -> bool {
        self.section == s && self.search.trim().is_empty()
    }
}

pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    let mut v = std::mem::take(&mut ed.settings_view);
    let mut open = ed.show_settings;
    if open && !v.was_open {
        v.saved = Some(ed.settings.clone());
        measure(&v, ctx, None);
        super::ask_calm(ctx);
    }
    if let Some(folder) = v.folder.get_mut().poll() {
        match prepare_cache(&folder, true) {
            Ok(_) => ed.settings.cache_folder = folder,
            Err(e) => ed.complain(match e.kind() {
                ErrorKind::AlreadyExists => t!("The existing rustcut-cache folder does not belong to rustcut.").into(),
                ErrorKind::InvalidInput => t!("Choose a valid folder with no links or unexpected folders inside rustcut-cache.").into(),
                _ => tf!("This folder can't be used: {e}", e = crate::model::plain(&e)),
            }),
        }
    }
    if open {
        window(ctx, "Settings", "settings", &mut open, 720.0, None, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(140.0);
                    ui.add(TextEdit::singleline(&mut v.search).hint_text(t!("Search")).desired_width(132.0));
                    ui.add_space(6.0);
                    for (s, name) in Section::ALL {
                        let on = v.section == s && v.search.is_empty();
                        let b = egui::Button::selectable(on, t!(name)).min_size(vec2(140.0, theme::BAR));
                        if ui.add(b).clicked() {
                            v.section = s;
                            v.search.clear();
                        }
                    }
                });
                // as high as the list beside it, or the window scrolls
                let high = room(ctx) - 12.0;
                let line = ui.allocate_exact_size(vec2(6.0, high), egui::Sense::hover()).0;
                ui.painter().vline(line.center().x, line.y_range(), ui.visuals().widgets.noninteractive.bg_stroke);
                scrolls(ui, "section", high, |ui| {
                    ui.set_min_height(430.0);
                    ui.set_width(ui.available_width().min(550.0));
                    let words = lang::low(v.search.trim());
                    if !words.is_empty() {
                        let find = Find { words: &words, ..Default::default() };
                        for (s, _) in Section::ALL {
                            rows(s, ed, &v, find, ui);
                        }
                        shortcuts(ed, &mut v, &words, ui);
                        return;
                    }
                    let first = v.spot.as_ref().is_some_and(|s| s.1.is_none());
                    if let Some((_, seen)) = &mut v.spot {
                        seen.get_or_insert(Instant::now());
                        ui.ctx().request_repaint_after(SPOT);
                    }
                    v.spot = v.spot.take().filter(|s| s.1.is_some_and(|t| t.elapsed() < SPOT));
                    let find = Find { spot: v.spot.as_ref().map(|s| (s.0.as_str(), first)), ..Default::default() };
                    match v.section {
                        Section::Shortcuts => shortcuts(ed, &mut v, "", ui),
                        Section::Check => v.check.show(ed, ui),
                        s => _ = rows(s, ed, &v, find, ui),
                    }
                });
            });
        });
        ed.show_settings &= open;
    }
    let mut imported = false;
    if let Some((name, file)) = &v.import {
        let r = modal(ctx, "import settings", 370.0, |ui| {
            ui.heading(t!("Import settings?"));
            ui.add(egui::Label::new(crate::ui::widgets::seen(name).as_ref()).truncate());
            ui.label(t!(
                "The preferences and shortcuts in this file will replace yours. Missing, invalid and conflicting entries stay as they are."
            ));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add(main("Import")).clicked() {
                    match portable::merge(&mut ed.settings, file, &config_dir().join("settings.json")) {
                        Err(e) => ed.complain(e),
                        Ok(false) => ed.say("Your settings already match."),
                        Ok(true) => {
                            imported = true;
                            v.conflict = None;
                            v.recording = None;
                        }
                    }
                    ui.close();
                }
                if ui.add(big("Cancel")).clicked() {
                    ui.close();
                }
            });
        });
        if r.should_close() {
            v.import = None;
        }
    }
    if !open {
        v.recording = None;
        v.conflict = None;
    }
    keys::RECORDING.store(v.recording.is_some() || ed.devices.learns(), Ordering::Relaxed);
    // at once, but not with every step of a drag
    let changed = v.saved.as_ref().is_some_and(|s| *s != ed.settings);
    if changed && (!open || !ctx.input(|i| i.pointer.any_down())) {
        let less = v.saved.as_ref().is_some_and(|s| s.cache_gb != ed.settings.cache_gb);
        HWACCEL.store(ed.settings.hwaccel, Ordering::Relaxed);
        theme::set_size(ctx, ed.settings.ui_scale, ed.settings.density);
        theme::set_accent(ed.settings.accent);
        theme::set_look(ed.settings.look);
        theme::set_apart(ed.settings.apart);
        let _ = update::set_proxy(&ed.settings.proxy);
        if v.saved.as_ref().is_some_and(|s| s.language != ed.settings.language) {
            ed.speak();
        }
        if imported {
            ed.say("Settings imported");
        } else {
            ed.save_settings();
        }
        if less {
            limit_cache(ed.settings.cache_gb << 30);
            measure(&v, ctx, Some(ed.settings.cache_gb << 30));
        }
        v.saved = Some(ed.settings.clone());
    }
    v.was_open = open;
    ed.settings_view = v;
}

/// count the cache in the background, and clean it down to `max` before
fn measure(v: &View, ctx: &egui::Context, max: Option<u64>) {
    let (size, busy, ctx) = (v.cache.clone(), v.busy.clone(), ctx.clone());
    busy.store(true, Ordering::Relaxed);
    std::thread::spawn(move || {
        if let Some(m) = max {
            clean_cache(m);
        }
        size.store(cache_size(), Ordering::Relaxed);
        busy.store(false, Ordering::Relaxed);
        ctx.request_repaint();
    });
}

/// The name over rows that belong together. A search shows only what it found.
fn group(ui: &mut Ui, find: Find, name: &str) {
    if find.list.is_some() || !find.words.is_empty() {
        return;
    }
    if ui.cursor().top() > ui.min_rect().top() + 1.0 {
        ui.add_space(10.0);
    }
    ui.label(RichText::new(t!(name)).font(theme::strong(15.0)));
    let line = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), egui::Sense::hover()).0;
    ui.painter().hline(line.x_range(), line.center().y, ui.visuals().widgets.noninteractive.bg_stroke);
    ui.add_space(6.0);
}

/// One setting, left out when it does not fit the search
fn row(ui: &mut Ui, find: Find, name: &str, about: &str, add: impl FnOnce(&mut Ui)) {
    if let Some(list) = find.list {
        return list.borrow_mut().push((name.into(), about.into()));
    }
    if !lang::both(name).contains(find.words) && !lang::both(about).contains(find.words) {
        return;
    }
    let top = ui.cursor().top();
    // what there is to set comes first, the words get the room that is left
    let words = |ui: &mut Ui| {
        ui.vertical(|ui| {
            ui.set_max_width(ui.available_width().min(370.0));
            ui.label(t!(name));
            ui.weak(t!(about));
        })
    };
    egui::Sides::new().height(theme::BAR).spacing(16.0).shrink_left().wrap_mode(egui::TextWrapMode::Wrap).show(ui, words, add);
    reach::called(ui, egui::Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.cursor().top()), t!(name));
    if let Some((_, first)) = find.spot.filter(|s| s.0 == name) {
        let rect = egui::Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.cursor().top() - ui.spacing().item_spacing.y)
            .expand2(vec2(4.0, 3.0));
        ring(ui.painter(), rect, true);
        if first {
            ui.scroll_to_rect(rect, Some(Align::Center));
        }
    }
    ui.add_space(8.0);
}

static USUAL: LazyLock<Settings> = LazyLock::new(Settings::default);

/// a button beside a setting that is not as rustcut comes with it, to have it so again
fn usual<T: PartialEq + Clone>(ui: &mut Ui, now: &mut T, usual: &T) {
    if now != usual
        && icon_button(ui, icons::ARROW_COUNTER_CLOCKWISE, None, "Back to the usual").on_hover_text(t!("Back to the usual")).clicked()
    {
        *now = usual.clone();
    }
}

/// The same for one that light mode changes too: as it comes and not chosen by anybody.
fn left_alone<T: PartialEq + Copy>(ui: &mut Ui, s: &mut Settings, name: &str, of: fn(&mut Settings) -> &mut T, comes: T) {
    let mut now = (*of(s), s.chosen.contains(name));
    usual(ui, &mut now, &(comes, false));
    if !now.1 {
        *of(s) = now.0;
        s.chosen.remove(name);
    }
}

fn pick<T: PartialEq + Copy>(ui: &mut Ui, id: &str, value: &mut T, all: &[(T, &str)]) {
    let name = all.iter().find(|a| a.0 == *value).map_or(t!("Own value"), |a| a.1);
    dropdown(id, 150.0, t!(name)).show_ui(ui, |ui| {
        for (v, name) in all {
            ui.selectable_value(value, *v, t!(name));
        }
    });
}

fn general(ed: &mut Editor, find: Find, ui: &mut Ui) {
    let s = &mut ed.settings;
    row(ui, find, "Language", "The language of rustcut. Your projects and files stay as they are", |ui| {
        let mut all = vec![(0, t!("Same as system"))];
        all.extend(lang::ALL.iter().enumerate().map(|(i, l)| (i + 1, l.name)));
        let was = lang::ALL.iter().position(|l| l.code == s.language).map_or(0, |i| i + 1);
        let mut now = was;
        // each in its own words, so everybody finds back from a language they can not read
        dropdown("language", 150.0, all[was].1).show_ui(ui, |ui| {
            for (i, name) in &all {
                ui.selectable_value(&mut now, *i, *name);
            }
        });
        if now != was {
            s.language = now.checked_sub(1).map_or("", |i| lang::ALL[i].code).into();
        }
        usual(ui, &mut s.language, &USUAL.language);
    });
    row(
        ui,
        find,
        "Start with the last projects",
        "When you open rustcut, choose which one to continue. Off: it opens an empty project",
        |ui| {
            ui.checkbox(&mut s.start_page, "");
            usual(ui, &mut s.start_page, &USUAL.start_page);
        },
    );
    let about = t!("Your profile there says what you are doing, how long the video is, and since when. Never its name or a picture of it");
    row(ui, find, "Show rustcut in Discord", about, |ui| {
        ui.checkbox(&mut s.discord, "");
        usual(ui, &mut s.discord, &USUAL.discord);
    });
    row(
        ui,
        find,
        "Export or import settings",
        "Language, appearance, editing, playback, prompter, audio sync, shortcuts and what is set on gamepads, MIDI devices and jog wheels. Credentials, network settings, history, folders and hardware stay here.",
        |ui| {
            if ui.button(t!("Import")).clicked() {
                portable::import(ed);
            }
            if ui.button(t!("Export")).clicked() {
                portable::save(ed, "rustcut-settings.json", "json", portable::export(&ed.settings));
            }
        },
    );
    row(ui, find, "Printable key map", "Save all shortcuts in a text file. Print it with a fixed-width font.", |ui| {
        if ui.button(t!("Save")).clicked() {
            portable::save(ed, "rustcut-shortcuts.txt", "txt", keymap::printable(&ed.settings));
        }
    });
}

fn editing(ed: &mut Editor, find: Find, ui: &mut Ui) {
    let speech = ed.settings.speech.language.clone();
    let spelling = match ed.spell.languages(&ed.ctx, || vec![speech]) {
        None => t!("Looking for dictionaries").into(),
        Some([]) if cfg!(target_os = "linux") => {
            t!("There is no dictionary. Install hunspell and one for your language, on Ubuntu for example hunspell-en-us").into()
        }
        Some([]) => t!("Your system has no dictionary for your languages. You can add one in its language settings").into(),
        Some(all) => {
            tf!("Underlines words in titles and captions that no dictionary has. A right click corrects them. In use: {}", all.join(", "))
        }
    };
    let s = &mut ed.settings;
    group(ui, find, "Library and timeline");
    row(
        ui,
        find,
        "One click adds from the library",
        "Effects, texts, shapes, transitions and all other cards. Off: a click only selects one, a double click or its + adds it",
        |ui| {
            ui.checkbox(&mut s.one_click, "");
            usual(ui, &mut s.one_click, &USUAL.one_click);
        },
    );
    row(ui, find, "Remove tracks that become empty", "When their last clip is moved away or deleted. Tracks you add yourself stay", |ui| {
        ui.checkbox(&mut s.drop_empty_tracks, "");
        usual(ui, &mut s.drop_empty_tracks, &USUAL.drop_empty_tracks);
    });
    let own = s.own_defaults.names();
    let about = t!(
        "What new clips, effects and transitions begin with. Right click one and choose \"Make this the default\". Here you can take each of them back"
    );
    let mut gone = None;
    row(ui, find, "Your defaults", about, |ui| {
        ui.add_enabled_ui(!own.is_empty(), |ui| {
            ui.menu_button(if own.is_empty() { t!("None yet") } else { t!("Show") }, |ui| {
                for (name, key) in &own {
                    if ui.button(format!("{}  {name}", icons::X)).clicked() {
                        gone = Some(key.clone());
                    }
                }
            });
        });
    });
    if let Some(key) = gone {
        ed.forget_default(&key);
    }
    let (s, mut set_up) = (&mut ed.settings, false);
    let about = t!(
        "Videos and pictures of a project are looked through once, in the background, and can be found by describing what is in them. Nothing leaves this computer"
    );
    row(ui, find, "Look through footage", about, |ui| {
        if s.footage || FOOTAGE.state() == fetch::State::Here {
            ui.checkbox(&mut s.footage, "");
        } else if ui.button(t!("Set up")).clicked() {
            set_up = true;
        }
    });
    if set_up {
        ed.show_settings = false;
        ed.find_footage(None);
    }
    let s = &mut ed.settings;
    group(ui, find, "Speech and spelling");
    let about =
        t!("Names and terms, one on each line. Recognised speech is written like this. A line such as Jon = John always writes John");
    row(ui, find, MY_WORDS, about, |ui| {
        let rect = ui.allocate_exact_size(vec2(200.0, 110.0), egui::Sense::hover()).0;
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            egui::ScrollArea::vertical().id_salt("my words").show(ui, |ui| {
                ui.add(TextEdit::multiline(&mut s.words).desired_width(180.0).desired_rows(6));
            });
        });
    });
    row(ui, find, "Check spelling", &spelling, |ui| {
        ui.checkbox(&mut s.check_spelling, "");
        usual(ui, &mut s.check_spelling, &USUAL.check_spelling);
    });
    group(ui, find, "Saving and undo");
    row(
        ui,
        find,
        "Save at least every",
        "Every change is saved at once. While you keep dragging something, it is saved this often",
        |ui| {
            ui.add(DragValue::new(&mut s.autosave_secs).range(1..=600).suffix(t!(" s")));
            usual(ui, &mut s.autosave_secs, &USUAL.autosave_secs);
        },
    );
    row(ui, find, "Steps to undo", "More steps need more memory", |ui| {
        ui.add(DragValue::new(&mut s.undo_steps).range(10..=10_000));
        usual(ui, &mut s.undo_steps, &USUAL.undo_steps);
    });
    row(ui, find, "Older versions of projects", "The last 10 versions of every project are kept in case something went wrong", |ui| {
        if ui.button(t!("Show folder")).clicked() {
            let dir = config_dir().join("backups");
            let _ = std::fs::create_dir_all(&dir);
            export::open_with_system(&dir);
        }
    });
}

fn updates(ed: &mut Editor, find: Find, ui: &mut Ui) {
    group(ui, find, "Updates");
    let state = ed.update.lock().unwrap().clone();
    let about = match &state {
        State::Idle => tf!("This is version {}", env!("CARGO_PKG_VERSION")),
        State::Looking => t!("Looking for a new version").into(),
        State::Newest => tf!("Version {} is the newest", env!("CARGO_PKG_VERSION")),
        State::Ready(r) => tf!("Version {} is ready and will be installed when you close rustcut", r.version),
        State::Found(o) => tf!("Version {} is out", o.version),
        State::Loading(o) => updating::progress(&o.version, crate::update::progress(o)).1,
        State::Failed(e) => e.clone(),
    };
    row(ui, find, "Version", &about, |ui| match state {
        State::Found(o) => {
            if ui.button(t!("Update")).clicked() {
                ed.accept_update(o);
            }
        }
        State::Looking => _ = ui.spinner(),
        State::Loading(o) => updating::bar(ui, &o, 150.0),
        State::Ready(_) => {}
        _ => {
            if ui.button(t!("Look for updates")).clicked() {
                ed.look_for_update(false);
            }
        }
    });
    let mut channel = ed.channel();
    row(ui, find, "Update channel", channel.about(), |ui| pick(ui, "channel", &mut channel, &Channel::ALL));
    if channel != ed.channel() {
        ed.settings.channel = Some(channel);
        // what was found may not be on the new one
        ed.declined = None;
        ed.look_for_update(false);
    }
    row(ui, find, "Ask about updates", "When there is a new version. Important security fixes are always announced", |ui| {
        ui.checkbox(&mut ed.settings.ask_update, "");
        usual(ui, &mut ed.settings.ask_update, &USUAL.ask_update);
    });
    row(ui, find, "Keep looking for updates", "While rustcut is open. Off: only when it starts", |ui| {
        let s = &mut ed.settings;
        ui.add_enabled(s.poll_update, DragValue::new(&mut s.poll_minutes).range(5..=1440).prefix(t!("every ")).suffix(t!(" min")));
        ui.checkbox(&mut s.poll_update, "");
        let (mut now, was) = ((s.poll_update, s.poll_minutes), (USUAL.poll_update, USUAL.poll_minutes));
        usual(ui, &mut now, &was);
        (s.poll_update, s.poll_minutes) = now;
    });
    group(ui, find, "Internet");
    let wrong = update::proxy(&ed.settings.proxy).err();
    let gone = |which: usize| ed.settings.gone(which);
    let hint = wrong.or(gone(PROXY).map(String::from)).unwrap_or(
        t!("For updates, models and Freesound, when their address is slow or blocked for you. Empty: uses the settings of your system")
            .into(),
    );
    let about = t!("To search sounds in the library, under Sound. You get one for free at freesound.org/apiv2/apply");
    let about = gone(FREESOUND).unwrap_or(about);
    row(ui, find, "Proxy for downloads", &hint, |ui| {
        let id = ui.scope_id().with("proxy");
        let hide = ed.settings.proxy.contains('@') && !ui.memory(|m| m.has_focus(id));
        let field = TextEdit::singleline(&mut ed.settings.proxy).id(id).password(hide);
        ui.add(field.hint_text("socks5://127.0.0.1:1080").desired_width(190.0));
    });
    row(ui, find, "Freesound key", about, |ui| {
        ui.add(TextEdit::singleline(&mut ed.settings.freesound_key).password(true).hint_text(t!("Paste the key")).desired_width(190.0));
    });
    if find.list.is_none() && ed.settings.in_the_file() {
        ui.weak(t!("Your system has no keyring for these, so they are in the settings file, which only you can read"));
    }
}

fn ai(ed: &mut Editor, find: Find, ui: &mut Ui) {
    let alone = find.list.is_none() && find.words.is_empty();
    if alone {
        mcp::heading(ui);
    }
    let about = t!(
        "An assistant such as Claude works on it while you watch. What it asks for, words and pictures of your video, goes to the company behind it. Nothing else does, and while this is off nothing can connect"
    );
    row(ui, find, mcp::SWITCH, about, |ui| {
        ui.checkbox(&mut ed.settings.ai, "");
        usual(ui, &mut ed.settings.ai, &USUAL.ai);
    });
    let about = t!("It may add videos, pictures and sounds from the folders of the project and of its files. Here you allow it others");
    row(ui, find, "Folders for the AI", about, |ui| mcp::add_folder(ed, ui));
    if alone {
        mcp::folders(ed, ui);
        group(ui, find, "Connect a program");
        mcp::help(ed, ui);
    }
}

fn devices(ed: &mut Editor, find: Find, ui: &mut Ui) {
    let about = t!("While the window of rustcut is in front, and never behind a question. Nothing runs while none is connected");
    row(ui, find, devices::SWITCH, about, |ui| {
        ui.checkbox(&mut ed.settings.devices, "");
        usual(ui, &mut ed.settings.devices, &USUAL.devices);
    });
    if find.list.is_none() && find.words.is_empty() {
        devices::page(ed, ui);
    }
}

fn look(ed: &mut Editor, find: Find, ui: &mut Ui) {
    let s = &mut ed.settings;
    row(ui, find, "Theme", "Greys without any tint, so the colours of your video look right beside them", |ui| {
        pick(ui, "theme", &mut s.look, &theme::Look::ALL);
        usual(ui, &mut s.look, &USUAL.look);
    });
    row(ui, find, "Density", "How close rows and buttons are. The letters stay as large as they are", |ui| {
        pick(ui, "density", &mut s.density, &theme::Density::ALL);
        usual(ui, &mut s.density, &USUAL.density);
    });
    let about = or_light(s, SNOW, t!("It falls from 20 December to 14 January, never over your video and not while it plays"));
    row(ui, find, "Snow around New Year", about, |ui| {
        let mut now = s.snows();
        if ui.checkbox(&mut now, "").changed() {
            s.snow = now;
            s.chosen.insert(SNOW.into());
        }
        left_alone(ui, s, SNOW, |s| &mut s.snow, USUAL.snow);
    });
    row(ui, find, "Size of texts and buttons", "Larger is easier to read, smaller leaves more room for the timeline", |ui| scale(ui, s));
    row(ui, find, "Accent colour", "Playhead, selection and the export button. Dark colours are made lighter so they stay visible", |ui| {
        theme::keep(theme::rgb(s.accent), ui.max_rect());
        ui.color_edit_button_srgb(&mut s.accent).on_hover_text(t!("Any other colour"));
        for (c, name) in theme::ACCENTS.iter().rev() {
            let (rect, r) = ui.allocate_exact_size(vec2(18.0, theme::BAR), egui::Sense::click());
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, s.accent == *c, t!(name)));
            theme::keep(theme::rgb(*c), rect);
            ui.painter().circle_filled(rect.center(), 6.0, theme::rgb(*c));
            if s.accent == *c || r.hovered() || r.has_focus() {
                ui.painter().circle_stroke(rect.center(), 8.0, egui::Stroke::new(1.5, theme::TEXT));
            }
            if r.on_hover_text(t!(name)).clicked() {
                s.accent = *c;
            }
        }
        usual(ui, &mut s.accent, &USUAL.accent);
    });
    let mut change = false;
    row(ui, find, "Toolbar over the timeline", "Which buttons it has, and in which order", |ui| {
        change = ui.button(t!("Change")).clicked();
    });
    if change {
        ed.show_settings = false;
        crate::ui::timeline::change_toolbar(ui.ctx());
    }
    row(
        ui,
        find,
        "Pages and panels",
        "Right click a page at the top to rename, copy, move or remove it. View > Arrange panels lets you drag every panel",
        |_| {},
    );
}

/// For eyes that need more, and for hands without a mouse.
fn easier(ed: &mut Editor, find: Find, ui: &mut Ui) {
    let key = |a| ed.key(a);
    let (next, before) = (key(Action::NextPart), key(Action::PrevPart));
    let (moves, trims) = ([Action::MoveBack, Action::MoveForward].map(key), [Action::EndBack, Action::EndForward].map(key));
    let s = &mut ed.settings;
    group(ui, find, "To see better");
    row(ui, find, "High contrast", "Black ground, white letters, and a line around every button. The same as the theme in Look", |ui| {
        let mut on = s.look == theme::Look::Contrast;
        if ui.checkbox(&mut on, "").changed() {
            s.look = if on { theme::Look::Contrast } else { USUAL.look };
        }
    });
    row(
        ui,
        find,
        "Colours that are easy to tell apart",
        "For eyes that take red for green. Good is blue then, and the histogram shows red, green and blue below each other",
        |ui| _ = ui.checkbox(&mut s.apart, ""),
    );
    row(ui, find, "Less movement", "Menus, lists and the cursor stand still, and no snow falls. Nothing changes in your videos", |ui| {
        pick(ui, "calm", &mut s.calm, &[(None, t!("As the system")), (Some(true), t!("On")), (Some(false), t!("Off"))]);
        usual(ui, &mut s.calm, &USUAL.calm);
    });
    row(ui, find, "Size of everything", "Larger is easier to read, smaller leaves more room for the timeline", |ui| scale(ui, s));
    group(ui, find, "Without a mouse");
    let about = tf!(
        "Tab goes to the next thing, arrows move in lists and from clip to clip, Enter does it, Escape goes back. {next} goes to the next part of the window, {before} to the one before. Shift+F10 is the right mouse button"
    );
    row(ui, find, "Everything with the keyboard", &about, |_| {});
    let about = tf!(
        "{} and {} move what is selected, {} and {} change where it ends. Enter on a card of the library puts it at the playhead",
        moves[0],
        moves[1],
        trims[0],
        trims[1]
    );
    row(ui, find, "Clips with the keyboard", &about, |_| {});
    row(
        ui,
        find,
        "Screen readers",
        "Buttons, values, clips and tracks say what they are. A screen reader finds them by itself, there is nothing to switch on here",
        |_| {},
    );
}

fn scale(ui: &mut Ui, s: &mut Settings) {
    let all = [0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];
    let names = all.map(|x| format!("{:.0}%", x * 100.0));
    let all: Vec<(f32, &str)> = all.into_iter().zip(names.iter().map(|n| n.as_str())).collect();
    pick(ui, "scale", &mut s.ui_scale, &all);
    usual(ui, &mut s.ui_scale, &USUAL.ui_scale);
}

fn playback(ed: &mut Editor, find: Find, ui: &mut Ui) {
    let about = super::light::about(ed);
    let s = &mut ed.settings;
    row(ui, find, "For weak computers", &about, |ui| {
        pick(ui, "light", &mut s.light, &[(Light::Auto, t!("Automatic")), (Light::On, t!("On")), (Light::Off, t!("Off"))]);
        usual(ui, &mut s.light, &USUAL.light);
    });
    group(ui, find, "Player");
    let about = or_light(s, HEIGHT, t!("Lower plays more smoothly on a slow PC. The exported video is not affected"));
    row(ui, find, "Preview quality", about, |ui| {
        let all =
            [(360, t!("360p, fastest")), (540, "540p"), (720, "720p"), (1080, "1080p"), (1440, "1440p"), (2160, t!("2160p, sharpest"))];
        let was = s.player_lines();
        let mut now = was;
        pick(ui, "preview", &mut now, &all);
        if now != was {
            s.choose_lines(now);
        }
        left_alone(ui, s, HEIGHT, |s| &mut s.preview_height, USUAL.preview_height);
    });
    row(ui, find, "Smooth before sharp", "The player gets less sharp when your computer can't keep up, until you stop", |ui| {
        ui.checkbox(&mut s.smooth, "");
        usual(ui, &mut s.smooth, &USUAL.smooth);
    });
    row(ui, find, "Sound while moving the playhead", "A short piece wherever the playhead goes, silence as soon as it rests", |ui| {
        ui.checkbox(&mut s.scrub_sound, "");
        usual(ui, &mut s.scrub_sound, &USUAL.scrub_sound);
    });
    group(ui, find, "Reading videos");
    let about = or_light(s, PROXIES, t!("Small copies of your videos, so scrubbing through them is instant. Exports never use them"));
    row(ui, find, "Proxies", about, |ui| {
        let all = [(UseProxies::Auto, t!("Automatic")), (UseProxies::Always, t!("Always play them")), (UseProxies::Never, t!("Off"))];
        let was = s.use_proxies();
        let mut now = was;
        pick(ui, "proxies", &mut now, &all);
        if now != was {
            s.choose_proxies(now);
        }
        left_alone(ui, s, PROXIES, |s| &mut s.proxies, USUAL.proxies);
    });
    row(ui, find, "Use the graphics card to read videos", "Faster. Switch it off when the picture flickers or shows wrong colours", |ui| {
        ui.checkbox(&mut s.hwaccel, "");
        usual(ui, &mut s.hwaccel, &USUAL.hwaccel);
    });
}

fn storage(ed: &mut Editor, v: &View, find: Find, ui: &mut Ui) {
    group(ui, find, "Cache");
    if find.words.is_empty() && find.list.is_none() {
        let about =
            t!("rustcut keeps the sound of your files and small copies of your videos ready. It makes them again when they are needed.");
        ui.weak(about);
        ui.add_space(8.0);
    }
    let busy = v.busy.load(Ordering::Relaxed);
    let size = export::size_name(v.cache.load(Ordering::Relaxed));
    row(ui, find, "Space used now", "Files of the open project are never deleted", |ui| {
        if ui.add_enabled(!busy, egui::Button::new(t!("Clear"))).clicked() {
            measure(v, &ed.ctx, Some(0));
        }
        ui.label(if busy { t!("counting").into() } else { size });
    });
    row(ui, find, "Use at most", "Whatever has gone unused the longest is deleted first", |ui| {
        ui.add(DragValue::new(&mut ed.settings.cache_gb).range(1..=2000).suffix(t!(" GB")));
        usual(ui, &mut ed.settings.cache_gb, &USUAL.cache_gb);
    });
    let dir = cache_dir();
    let next = cache_at(&ed.settings.cache_folder);
    let mut about = dir.display().to_string();
    if next != dir {
        about.push('\n');
        about.push_str(&tf!("After restart: {}", next.display()));
    }
    row(ui, find, "Cache folder", &about, |ui| {
        if ui.button(t!("Show folder")).clicked() {
            export::open_with_system(&dir);
        }
        if ui.button(t!("Change")).on_hover_text(t!("Restart to use the new folder. Old files stay where they are.")).clicked() {
            v.folder.borrow_mut().start(ui.ctx(), |d| d.pick_folder());
        }
        if !ed.settings.cache_folder.as_os_str().is_empty() && ui.button(t!("Reset")).clicked() {
            ed.settings.cache_folder.clear();
        }
    });
    let here: Vec<_> = fetch::ALL.iter().filter(|i| i.state() != fetch::State::Absent).collect();
    let about = if here.is_empty() {
        t!("Some tools need a large file. They only download it when you say so, none is here yet")
    } else {
        t!("Large files that tools have downloaded. If you delete one, it only has to be downloaded again")
    };
    group(ui, find, "Downloaded files");
    row(ui, find, "Models", about, |ui| {
        if ui.button(t!("Show folder")).clicked() {
            export::open_with_system(&fetch::folder());
        }
    });
    for i in here {
        row(ui, find, i.name, i.about, |ui| fetching::manage(ed, ui, i));
    }
}

/// Where a group in the list of shortcuts begins, in the order of `Action::ALL`
pub const GROUPS: [(Action, &str); 9] = [
    (Action::New, "File"),
    (Action::Undo, "Edit"),
    (Action::Split, "Clips"),
    (Action::Play, "Playing"),
    (Action::Marker, "Markers and range"),
    (Action::ZoomIn, "Timeline"),
    (Action::Fullscreen, "Player"),
    (Action::Record, "Recording, music and beat"),
    (Action::ShowTones, "Panels and tools"),
];

/// a key that is being chosen
#[derive(Clone, PartialEq, Debug)]
pub struct Choosing {
    action: Action,
    panel: Option<Panel>,
    /// the key it comes in place of, empty for one more
    old: String,
    /// was pressed already, a second stroke may follow
    first: Option<(String, Instant)>,
}

/// this key is wanted there, and these have it
struct Conflict {
    at: Choosing,
    key: String,
    users: Vec<presets::User>,
    /// back to the default, which takes the other keys of the action away
    reset: bool,
}

fn shortcuts(ed: &mut Editor, v: &mut View, words: &str, ui: &mut Ui) {
    let s = &mut ed.settings;
    let fits = |a: Action, s: &Settings| {
        let more = s.more_keys.iter().filter(|m| m.action == a).map(|m| &*m.key);
        let mut keys = [keys::bound(&s.keys, a)].into_iter().chain(more);
        lang::both(a.info().0).contains(words) || keys.any(|k| keys::typed_out(k).to_lowercase().contains(words))
    };
    if words.is_empty() {
        ui.horizontal(|ui| {
            ui.label(t!("Same keys as in"));
            let all = presets::all();
            let now = all.iter().find(|p| p.1 == s.keys && s.more_keys.is_empty()).map_or(t!("My own"), |p| p.0);
            dropdown("preset", 130.0, now).show_ui(ui, |ui| {
                for (name, map) in &all {
                    if ui.selectable_label(now == *name, *name).clicked() {
                        (s.keys, s.more_keys) = (map.clone(), vec![]);
                        v.conflict = None;
                    }
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(12.0);
                let own = !s.keys.is_empty() || !s.more_keys.is_empty();
                if ui.add_enabled(own, egui::Button::new(t!("Reset all"))).clicked() {
                    s.keys.clear();
                    s.more_keys.clear();
                    v.conflict = None;
                }
            });
        });
    } else if !Action::ALL.iter().any(|&a| fits(a, s)) {
        return;
    } else {
        ui.weak(t!("Shortcuts"));
    }
    ui.add_space(4.0);
    record(s, v, ui);

    // to the window's lower edge, or a list among the found things
    let high = if words.is_empty() { (ui.clip_rect().bottom() - ui.cursor().top() - 4.0).max(200.0) } else { 390.0 };
    egui::ScrollArea::vertical().max_height(high).auto_shrink(false).show(ui, |ui| {
        for &a in Action::ALL {
            if let Some((_, name)) = GROUPS.iter().find(|g| g.0 == a) {
                group(ui, Find { words, ..Default::default() }, name);
            }
            if !fits(a, s) {
                continue;
            }
            let mut all = presets::mine(s, a, None);
            if all.is_empty() {
                all.push(String::new());
            }
            let mut lines: Vec<(Option<Panel>, String)> = all.into_iter().map(|k| (None, k)).collect();
            lines.extend(s.more_keys.iter().filter(|m| m.action == a && m.panel.is_some()).map(|m| (m.panel, m.key.clone())));
            // a new one gets its line while it is pressed
            let new = [v.recording.as_ref(), v.conflict.as_ref().map(|c| &c.at)];
            if let Some(c) = new.into_iter().flatten().find(|c| c.action == a && !lines.iter().any(|l| (l.0, &l.1) == (c.panel, &c.old))) {
                lines.push((c.panel, c.old.clone()));
            }
            for (i, (panel, key)) in lines.into_iter().enumerate() {
                shortcut(s, v, ui, (a, panel), &key, i == 0);
            }
        }
    });
}

/// What is pressed goes to the action that waits for it.
fn record(s: &mut Settings, v: &mut View, ui: &Ui) {
    let Some(c) = &mut v.recording else { return };
    let (typed, click) = ui.input(|i| {
        let stroke = |e| keys::typed(e, i.modifiers).map(|(m, k)| keys::write(m, k)).or_else(|| keys::clicked(e, i));
        let held = |e: &&egui::Event| matches!(e, egui::Event::Key { repeat: true, .. });
        (i.events.iter().filter(|e| !held(e)).find_map(stroke), i.pointer.primary_pressed() || i.pointer.secondary_pressed())
    });
    let key = match (typed, c.first.take()) {
        // Escape gets out, except where Escape is the key to set
        (Some(k), first) if k == "Escape" && (first.is_some() || c.action != Action::Deselect) => return v.recording = None,
        (Some(k), _) if k == "Escape" => k,
        (Some(k), Some((first, _))) => format!("{first}, {k}"),
        (Some(k), None) => {
            c.first = Some((k, Instant::now()));
            return ui.ctx().request_repaint_after(keys::PAUSE);
        }
        (None, Some((first, at))) if click || at.elapsed() >= keys::PAUSE => first,
        (None, Some(first)) => {
            ui.ctx().request_repaint_after(keys::PAUSE.saturating_sub(first.1.elapsed()));
            c.first = Some(first);
            return;
        }
        (None, None) if click => return v.recording = None,
        (None, None) => return,
    };
    let at = v.recording.take().unwrap();
    let users = if key == at.old { vec![] } else { presets::users(s, at.action, at.panel, &key) };
    if users.is_empty() {
        presets::change(s, at.action, at.panel, &at.old, &key);
    } else {
        v.conflict = Some(Conflict { at, key, users, reset: false });
    }
}

/// One key of an action. The first line has the name, the others say what they are for.
fn shortcut(s: &mut Settings, v: &mut View, ui: &mut Ui, (a, panel): (Action, Option<Panel>), key: &str, first: bool) {
    let line = egui::Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 26.0));
    let near = ui.rect_contains_pointer(line);
    let here = Choosing { action: a, panel, old: key.into(), first: None };
    ui.horizontal(|ui| {
        ui.set_min_height(26.0);
        if first {
            ui.label(a.name());
        } else {
            ui.add_space(18.0);
            let text = match panel.map(|p| t!(p.name())) {
                None => t!("or").into(),
                // its general keys do not work there
                Some(p) if presets::mine(s, a, None).is_empty() => tf!("Only in {p}"),
                Some(p) => tf!("In {p} instead"),
            };
            let room = (ui.available_width() - 320.0).max(60.0);
            ui.scope(|ui| {
                ui.set_max_width(room);
                ui.add(egui::Label::new(RichText::new(text).color(theme::DIM)).truncate());
            });
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(12.0);
            let own = first && (s.keys.contains_key(&a) || s.more_keys.iter().any(|m| m.action == a));
            let hint = match a.info().1 {
                "" => t!("Back to no key").into(),
                k => tf!("Back to {}", keys::pretty(k)),
            };
            ui.scope(|ui| {
                if !own {
                    ui.set_invisible();
                }
                if ui.add(egui::Button::new(t!("Reset")).small()).on_hover_text(hint).clicked() {
                    let key = a.info().1.to_string();
                    let mut alone = s.clone();
                    presets::reset(&mut alone, a);
                    let users = if key.is_empty() { vec![] } else { presets::users(&alone, a, None, &key) };
                    if users.is_empty() {
                        *s = alone;
                        v.conflict = None;
                    } else {
                        v.conflict = Some(Conflict { at: here.clone(), key, users, reset: true });
                    }
                }
            });
            ui.scope(|ui| {
                if key.is_empty() || !near {
                    ui.set_invisible();
                }
                let hint = if first { t!("Leave this action without a key") } else { t!("Take this key away") };
                if ui.add(egui::Button::new(t!("Remove")).small()).on_hover_text(hint).clicked() {
                    presets::change(s, a, panel, key, "");
                    v.conflict = None;
                }
            });
            ui.scope(|ui| {
                if !first || !near && v.adding != Some(a) {
                    ui.set_invisible();
                }
                let b = icon_button(ui, icons::PLUS, None, "Another key for this action");
                let menu = egui::Popup::menu(&b).show(|ui| {
                    let mut add = |panel| {
                        v.recording = Some(Choosing { action: a, panel, old: String::new(), first: None });
                        v.conflict = None;
                    };
                    if ui.button(t!("One more key")).clicked() {
                        add(None);
                    }
                    ui.separator();
                    ui.weak(t!("Another key in one panel"));
                    for (p, name) in Panel::ALL {
                        if ui.button(t!(name)).clicked() {
                            add(Some(p));
                        }
                    }
                });
                if menu.is_some() {
                    v.adding = Some(a);
                } else if v.adding == Some(a) {
                    v.adding = None;
                }
            });
            let text = match v.recording.as_ref().filter(|c| (c.action, c.panel, &*c.old) == (a, panel, key)) {
                Some(Choosing { first: Some((k, _)), .. }) => RichText::new(keys::pretty(k) + ", ...").color(theme::KEY),
                Some(_) => {
                    let held = keys::held(ui.input(|i| i.modifiers));
                    RichText::new(if held.is_empty() { t!("Press a key").into() } else { held }).color(theme::KEY)
                }
                None if key.is_empty() => RichText::new(t!("no key")).weak(),
                None => RichText::new(keys::pretty(key)),
            };
            let b = ui
                .add(egui::Button::new(text).min_size(vec2(130.0, theme::ROW)))
                .on_hover_text(t!("Click, then press the new key. Two keys after each other or a button of the mouse work too"));
            if b.clicked() {
                v.recording = Some(here.clone());
                v.conflict = None;
                // a focused button would react to the space bar
                ui.memory_mut(|m| m.surrender_focus(b.id));
            }
        });
    });
    if v.conflict.as_ref().is_some_and(|c| c.at == here) {
        conflict(s, v, ui);
    } else if !key.is_empty() {
        for n in presets::notes(s, a, panel, key) {
            let key = keys::pretty(key);
            let (text, color) = match n {
                presets::Note::Lost(b, None) => (tf!("{key} is used by \"{}\".", b.name()), theme::KEY),
                presets::Note::Lost(b, Some(p)) => (tf!("In the panel {} {key} is \"{}\".", t!(p.name()), b.name()), theme::DIM),
                presets::Note::Waits(k, b, _) => {
                    let long = keys::pretty(k);
                    (tf!("Waits a moment, because {key}, {long} is \"{}\".", b.name()), theme::KEY)
                }
                presets::Note::Before(b) => (tf!("Elsewhere {key} is \"{}\".", b.name()), theme::DIM),
            };
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                ui.label(RichText::new(text).color(color));
            });
        }
    }
}

fn conflict(s: &mut Settings, v: &mut View, ui: &mut Ui) {
    let Some(c) = &v.conflict else { return };
    for u in &c.users {
        let (key, other, name) = (keys::pretty(&c.key), keys::pretty(&u.key), u.action.name());
        let mut text = if c.key == u.key {
            tf!("{key} is used by \"{}\".", name)
        } else if c.key.len() > u.key.len() {
            tf!("{key} begins with {other}, which is \"{name}\".")
        } else {
            tf!("{other} for \"{name}\" begins with {key}.")
        };
        if let Some(p) = u.panel.filter(|_| u.panel != c.at.panel) {
            text += &format!(" ({})", t!(p.name()));
        }
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            ui.add(egui::Label::new(RichText::new(text).color(theme::KEY)).wrap());
        });
    }
    let (mut done, mut taken) = (false, false);
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(12.0);
            done |= ui.button(t!("Leave it")).clicked();
            if c.users.iter().all(|u| u.key != c.key)
                && ui.button(t!("Keep both")).on_hover_text(t!("The shorter one then waits a moment for a second key")).clicked()
            {
                (done, taken) = (true, true);
            }
            if ui.button(t!("Use it here")).on_hover_text(t!("The other action is left without a key")).clicked() {
                presets::take(s, &c.users);
                (done, taken) = (true, true);
            }
        });
    });
    if taken && c.reset {
        presets::reset(s, c.at.action);
    } else if taken {
        presets::change(s, c.at.action, c.at.panel, &c.at.old, &c.key);
    }
    if done {
        v.conflict = None;
    }
}
