//! "Control by an AI": the open window as the place where the tools of crate::mcp work. Calls come from threads of their own and
//! wait here until nobody holds the mouse. What an assistant does is a step of undo like any other.
use crate::lock::Mutex;
use crate::mcp::alone::{settled, tried};
use crate::mcp::door::Door;
use crate::mcp::tools::{Change, Desk, Kit, Learn, MOVED_ON, Now, Wishes, list};
use crate::mcp::{Answer, Call};
use crate::model::Project;
use crate::ui::files::Pick;
use crate::ui::settings::{Section, Settings, config_dir, go};
use crate::ui::widgets::{self, big, icon_button, icons, main, modal};
use crate::ui::{Action, Editor, theme};
use eframe::egui::{self, Popup, RichText, Ui, pos2};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::SeqCst};
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};

pub const NAME: &str = "Control by an AI";
pub const SWITCH: &str = "Let it see and edit the open project";
/// Programs give up on an answer after a minute.
const PATIENCE: Duration = Duration::from_secs(50);
/// so long after the last key somebody is still writing
const WRITES: f64 = 1.5;

// stays English
const BUSY: &str = "The person is using rustcut right now, or a question is open there. Nothing was done. Try again in a moment.";
// stays English
const ASKED: &str = "rustcut has asked the person whether you may edit, and there is no answer yet. Nothing was done. Tell them to answer in the window of rustcut, then try again.";
// stays English
const NOTHING_MINE: &str =
    "There is nothing of yours to take back, or the person has changed something since. They can undo it themselves.";
// stays English
const NOT_ALLOWED: &str =
    "The person does not want you to edit this project. You may still read it. Do not try again until they ask you to.";

/// what a call wants of the window, and whether somebody still waits for it
struct Task {
    /// 0 waits, 1 is being done, 2 is not wanted any more
    at: Arc<AtomicU8>,
    work: Box<dyn FnOnce(&mut Editor) + Send>,
}

#[derive(Clone, Copy, PartialEq)]
enum Said {
    Asked,
    Yes,
    No,
}

struct Window {
    ctx: egui::Context,
    now: Mutex<Now>,
    tasks: Mutex<Vec<Task>>,
    /// it was switched off, nobody looks at the tasks any more
    shut: AtomicBool,
    /// by program: what it calls itself, and what it may do
    known: Mutex<HashMap<String, (String, Option<Said>)>>,
}

#[derive(Default)]
pub struct State {
    door: Option<Door>,
    kit: Option<Kit>,
    window: Option<Arc<Window>>,
    /// the window has the keyboard, and how many programs are connected, both as they were last
    front: bool,
    guests: usize,
    /// it could not listen
    trouble: Option<String>,
    /// the project after each change of an assistant, for its own undo
    mine: Vec<Arc<Project>>,
    folder: Pick,
}

/// what the tools need to know of the settings
pub fn wishes(s: &Settings) -> Wishes {
    Wishes {
        language: s.speech.language.clone(),
        all_languages: s.speech.all,
        words: s.words.clone(),
        folders: s.ai_folders.clone(),
        exports: crate::ui::files::videos(),
    }
}

impl Window {
    /// Have this done in the thread of the window, as soon as nobody is in the middle of something.
    fn ask<T: Send + 'static>(&self, c: Option<&Call>, work: impl FnOnce(&mut Editor) -> T + Send + 'static) -> Result<T, String> {
        let (tx, rx) = sync_channel(1);
        let at = Arc::<AtomicU8>::default();
        let task = Task { at: at.clone(), work: Box::new(move |ed| _ = tx.send(work(ed))) };
        self.tasks.lock().unwrap().push(task);
        self.ctx.request_repaint();
        let begin = Instant::now();
        loop {
            if let Ok(r) = rx.recv_timeout(Duration::from_millis(50)) {
                return Ok(r);
            }
            let over = self.shut.load(SeqCst) || begin.elapsed() > PATIENCE || c.is_some_and(|c| c.stop.load(SeqCst));
            // it is done now or never, or something would happen that nobody hears of
            if over && at.compare_exchange(0, 2, SeqCst, SeqCst).is_ok() {
                return Err(BUSY.into());
            }
        }
    }
    fn may(&self, run: &str) -> Option<Said> {
        self.known.lock().unwrap().get(run).and_then(|k| k.1)
    }
}

impl Desk for Window {
    fn now(&self) -> Result<Now, String> {
        Ok(self.now.lock().unwrap().clone())
    }
    fn allow(&self, c: &Call) -> Result<(), String> {
        let begin = Instant::now();
        loop {
            match self.may(&c.run) {
                Some(Said::Yes) => return Ok(()),
                Some(Said::No) => return Err(NOT_ALLOWED.into()),
                Some(Said::Asked) => {}
                None => {
                    self.known.lock().unwrap().entry(c.run.clone()).or_default().1 = Some(Said::Asked);
                    self.ctx.request_repaint();
                    let look = egui::UserAttentionType::Informational;
                    self.ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(look));
                }
            }
            if self.shut.load(SeqCst) || begin.elapsed() > PATIENCE || c.stop.load(SeqCst) {
                return Err(ASKED.into());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    fn change(&self, c: &Call, seen: Option<u64>, change: Change) -> Result<(String, Now), String> {
        self.ask(Some(c), move |ed| ed.change_for_ai(seen, change))?
    }
    fn learn(&self, learn: Learn) {
        // without the patience of a call: speech that took minutes must not get lost because somebody holds a clip
        let learn: Arc<Learn> = Arc::new(learn);
        let opened = self.now.lock().unwrap().opened;
        while !self.shut.load(SeqCst) {
            let learn = learn.clone();
            if self.ask(None, move |ed| ed.learn_from_ai(&learn, opened)).is_ok() {
                return;
            }
        }
    }
    fn undo(&self, c: &Call) -> Result<Now, String> {
        self.ask(Some(c), |ed| ed.undo_for_ai())?
    }
}

impl Editor {
    /// what the tools see from now on
    fn publish(&mut self) -> Option<Now> {
        let w = self.mcp.window.clone()?;
        let mut now = w.now.lock().unwrap();
        // the one before a drag that is going on
        if !Arc::ptr_eq(&now.p, &self.base) {
            now.state += (now.opened != self.opened() || *now.p != *self.base) as u64;
            now.p = self.base.clone();
        }
        if now.opened != self.opened() {
            now.opened = self.opened();
            self.mcp.mine.clear();
        }
        (now.path, now.head, now.sel) = (self.path.clone(), Some(self.head()), self.sel.clone());
        let new = wishes(&self.settings);
        if *now.wishes != new {
            now.wishes = new.into();
        }
        Some(now.clone())
    }

    fn change_for_ai(&mut self, seen: Option<u64>, change: Change) -> Result<(String, Now), String> {
        // what somebody did by hand just now is a step of its own
        self.commit();
        let now = self.publish().ok_or(BUSY)?;
        if seen.is_some_and(|s| s != now.state) {
            return Err(MOVED_ON.into());
        }
        let (said, new) = tried(&self.p, change)?;
        if let Some(p) = new {
            let (head, drop_empty) = (self.head(), self.settings.drop_empty_tracks);
            let renderer = &mut self.renderer;
            // `commit` takes back what can not be saved, but only the one who asked for it can do it better
            settled(&now.p, p.clone(), drop_empty, |base, p| renderer.orphans(base, p, head))?;
            self.p = Arc::new(p);
            self.commit();
            self.mcp.mine.push(self.p.clone());
            let many = self.mcp.mine.len().saturating_sub(self.settings.undo_steps.max(1));
            self.mcp.mine.drain(..many);
            if self.files.start.open {
                self.leave_start();
            }
        }
        Ok((said, self.publish().ok_or(BUSY)?))
    }

    /// The same as what the transcript and the music find out: it belongs to every step, so no undo takes it away.
    fn learn_from_ai(&mut self, learn: &Learn, opened: usize) {
        if opened != self.opened() {
            return;
        }
        let with = |p: &Project| {
            let mut p = p.clone();
            learn(&mut p);
            p
        };
        self.in_every_step(|p| Some(with(p)));
        // no id and no time is another one now, so the state stays
        self.mcp.window.iter().for_each(|w| w.now.lock().unwrap().p = self.base.clone());
        self.mcp.mine.iter_mut().for_each(|p| *p = Arc::new(with(p)));
        self.publish();
    }

    fn undo_for_ai(&mut self) -> Result<Now, String> {
        self.commit();
        let Some(n) = self.mcp.mine.iter().rposition(|p| **p == *self.p).filter(|_| self.can_undo()) else {
            return Err(NOTHING_MINE.into());
        };
        self.mcp.mine.truncate(n);
        self.undo();
        self.publish().ok_or(BUSY.into())
    }

    /// Before every picture, and also while the window is hidden: opens and closes the door, and does what the tools ask for.
    pub fn mcp_tick(&mut self) {
        if self.settings.ai != self.mcp.door.is_some() && self.mcp.trouble.is_none() {
            if self.settings.ai { self.open_door() } else { self.close_door() }
        }
        if !self.settings.ai {
            self.mcp.trouble = None;
        }
        let Some(w) = self.mcp.window.clone() else { return };
        self.publish();
        // of several windows the one that is used is the one a new program comes to
        let front = self.ctx.input(|i| i.focused);
        if front
            && !std::mem::replace(&mut self.mcp.front, front)
            && let Some(Err(e)) = self.mcp.door.as_ref().map(|d| d.announce())
        {
            self.complain(crate::model::plain(&e));
        }
        self.mcp.front = front;
        let guests = self.mcp.door.as_ref().map_or(0, |d| d.guests().len());
        if std::mem::replace(&mut self.mcp.guests, guests) > guests
            && guests == 0
            && let Some(kit) = self.mcp.kit.clone()
        {
            // its memory on the graphics card, and it may still be drawing
            std::thread::spawn(move || *kit.renderer.lock().unwrap() = None);
        }
        if w.tasks.lock().unwrap().is_empty() {
            return;
        }
        let writes = self.ctx.text_edit_focused();
        let holds = self.ctx.input(|i| i.pointer.any_down() || writes && i.time - self.busy < WRITES);
        if holds || self.recording() {
            return self.ctx.request_repaint_after(Duration::from_millis(200));
        }
        let tasks = std::mem::take(&mut *w.tasks.lock().unwrap());
        for t in tasks {
            if t.at.compare_exchange(0, 1, SeqCst, SeqCst).is_ok() {
                (t.work)(self);
            }
        }
        self.ctx.request_repaint();
        // saved and drawn is only what is shown once
        self.ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
    }

    fn open_door(&mut self) {
        let w = Arc::new(Window {
            ctx: self.ctx.clone(),
            now: Mutex::default(),
            tasks: Mutex::default(),
            shut: Default::default(),
            known: Mutex::default(),
        });
        w.now.lock().unwrap().p = self.base.clone();
        let kit = Kit::new(w.clone(), self.renderer.gpu.clone(), self.bank.clone());
        let (k, win) = (kit.clone(), w.clone());
        let take = move |c: Call| -> Answer {
            win.known.lock().unwrap().entry(c.run.clone()).or_default().0 = c.client.clone();
            win.ctx.request_repaint();
            k.call(c)
        };
        match Door::open(&config_dir(), list(), Arc::new(take)) {
            Ok(d) => (self.mcp.door, self.mcp.kit, self.mcp.window) = (Some(d), Some(kit), Some(w)),
            Err(e) => {
                let e = tf!("Programs can't reach rustcut: {e}", e = crate::model::plain(&e));
                self.mcp.trouble = Some(e.clone());
                self.complain(e);
            }
        }
    }

    pub fn close_door(&mut self) {
        let old = std::mem::take(&mut self.mcp);
        old.window.iter().for_each(|w| w.shut.store(true, SeqCst));
        // waits for what is half written, and nobody has to see that
        std::thread::spawn(move || {
            drop(old.door);
            old.kit.iter().for_each(|k| k.jobs.end());
        });
    }

    /// an assistant is writing a video
    pub fn ai_exports(&self) -> bool {
        self.mcp.kit.as_ref().is_some_and(|k| k.jobs.running().iter().any(|j| j.what == "export"))
    }
}

/// what a program calls itself, with a word for one that does not say
fn called(w: &Window, run: &str) -> String {
    let name = w.known.lock().unwrap().get(run).map_or(String::new(), |k| k.0.clone());
    let short: String = name.chars().take(24).collect();
    match name.len() > short.len() {
        _ if name.is_empty() => t!("An AI").into(),
        true => short + "…",
        false => name,
    }
}

/// The sign at the top while somebody is connected: who it is, what it does, and a click that ends it.
pub fn sign(ed: &mut Editor, ui: &mut Ui) {
    let (Some(door), Some(w)) = (&ed.mcp.door, ed.mcp.window.clone()) else { return };
    let mut end = None;
    for run in door.guests() {
        let name = called(&w, &run);
        let hint = tf!("End the connection to {name}", name = widgets::seen(&name));
        // from right to left: the way out, and who it is
        if icon_button(ui, icons::X, None, "End the connection").on_hover_text(hint).clicked() {
            end = Some(run.clone());
        }
        let jobs = ed.mcp.kit.iter().flat_map(|k| k.jobs.running()).collect::<Vec<_>>();
        let part = jobs.first().map(|j| (j.part() * 100.0).floor()).filter(|p| *p > 0.0).map_or(String::new(), |p| format!(" {p:.0}%"));
        // room for the sign in front of the name
        let r = ui.add(big(&format!("      {}{part}", widgets::seen(&name))));
        icons::paint(ui.painter(), pos2(r.rect.left() + 20.0, r.rect.center().y), icons::ROBOT, icons::SIZE, theme::accent(), false);
        ui.add_space(-6.0);
        r.clone()
            .on_hover_text(tf!("This AI sees the open project and can edit it. {key} takes back what it does", key = ed.key(Action::Undo)));
        Popup::menu(&r).show(|ui| {
            ui.set_min_width(240.0);
            for j in &jobs {
                ui.horizontal(|ui| {
                    ui.label(format!("{} {:.0}%", t!(job_name(j.what)), (j.part() * 100.0).floor()));
                    if ui.button(t!("Stop")).clicked() {
                        j.stop();
                    }
                });
            }
            if ui.button(t!("End the connection")).clicked() {
                end = Some(run.clone());
                ui.close();
            }
            if ui.button(t!("Settings")).clicked() {
                go(ed, Section::Ai, SWITCH);
                ui.close();
            }
        });
        if !jobs.is_empty() {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
    }
    if let (Some(run), Some(door)) = (end, &ed.mcp.door) {
        let name = called(&w, &run);
        door.end(&run);
        // what it has begun ends with it
        if door.guests().len() < 2 {
            ed.mcp.kit.iter().flat_map(|k| k.jobs.running()).for_each(|j| j.stop());
        }
        ed.say(tf!("{name} has no access any more", name = widgets::seen(&name)));
    }
}

fn job_name(what: &str) -> &'static str {
    match what {
        "export" => "Exporting",
        "speech recognition" => "Listening",
        _ => "Looking through the video",
    }
}

/// The question before the first change of every program.
pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    let Some(w) = ed.mcp.window.clone() else { return };
    let here = ed.mcp.door.as_ref().map(|d| d.guests()).unwrap_or_default();
    let asks = |run: &&String| w.may(run) == Some(Said::Asked);
    let Some(run) = here.iter().find(asks).cloned() else { return };
    let (name, undo, mut said) = (called(&w, &run), ed.key(Action::Undo), None);
    let r = modal(ctx, "ai asks", 400.0, |ui| {
        ui.heading(tf!("May {name} edit this project?", name = widgets::seen(&name)));
        ui.add_space(4.0);
        ui.label(tf!("It cuts, adds and exports until it's done or you end it with the button at the top. You see every change, and {key} takes it back. It can't delete or replace files.", key = undo));
        ui.add_space(4.0);
        ui.weak(t!("The name is what the program calls itself."));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add(main("Allow")).clicked() {
                said = Some(Said::Yes);
            }
            if ui.add(big("Only let it read")).clicked() {
                said = Some(Said::No);
            }
        });
    });
    let said = said.or(r.should_close().then_some(Said::No));
    if let (Some(s), Some(k)) = (said, w.known.lock().unwrap().get_mut(&run)) {
        k.1 = Some(s);
    }
}

/// what to paste, with a button that copies it
fn copied(ui: &mut Ui, about: &str, text: &str) {
    ui.label(about);
    egui::Frame::new().fill(theme::BACK).corner_radius(theme::ROUND).inner_margin(8.0).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if icon_button(ui, icons::COPY, None, "Copy").clicked() {
                    ui.ctx().copy_text(text.into());
                }
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.add(egui::Label::new(RichText::new(text).monospace()).selectable(true).wrap());
                });
            });
        });
    });
    ui.add_space(8.0);
}

/// how a shell takes this path
fn quoted(path: &str) -> String {
    let plain = |c: char| c.is_alphanumeric() || "/\\:._-+".contains(c);
    match path.chars().all(plain) && !(path.contains('\\') && !cfg!(windows)) {
        true => path.into(),
        false if cfg!(windows) => format!("\"{path}\""),
        false => format!("'{}'", path.replace('\'', r"'\''")),
    }
}

/// what goes into the settings of other programs, a command and a block of JSON
fn to_paste(exe: &str) -> [String; 2] {
    // stays English
    let command = format!("claude mcp add rustcut -- {} mcp", quoted(exe));
    let exe = serde_json::json!(exe);
    // stays English
    let json = format!("{{\n  \"mcpServers\": {{\n    \"rustcut\": {{ \"command\": {exe}, \"args\": [\"mcp\"] }}\n  }}\n}}");
    [command, json]
}

/// The heading of the section in the settings, with the word people search for.
pub fn heading(ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(t!(NAME)).font(theme::strong(theme::TITLE)));
        ui.label(RichText::new("MCP").font(theme::SMALL).weak());
    });
    ui.add_space(6.0);
}

/// what stands below the switch in the settings
pub fn help(ed: &mut Editor, ui: &mut Ui) {
    if let Some(e) = &ed.mcp.trouble {
        ui.label(RichText::new(e).color(theme::BAD));
    }
    let exe = std::env::current_exe().map(|e| e.to_string_lossy().into_owned()).unwrap_or("rustcut".into());
    let [command, json] = to_paste(&exe);
    copied(ui, t!("Claude Code: run this once in a terminal, then start Claude Code again"), &command);
    copied(ui, t!("Claude Desktop and other programs: put this into their file for MCP servers"), &json);
    ui.weak(t!(
        "Then open your project here and ask it for something, for example: \"Take out the pauses and put captions on it\". Leave rustcut open while it works."
    ));
}

/// The button that allows it another folder.
pub fn add_folder(ed: &mut Editor, ui: &mut Ui) {
    let new = ed.mcp.folder.poll();
    ed.settings.ai_folders.extend(new.filter(|n| !ed.settings.ai_folders.contains(n)));
    if ui.button(t!("Add a folder")).clicked() {
        ed.mcp.folder.start(ui.ctx(), |d| d.pick_folder());
    }
}
/// those that are allowed, each with a sign to take it back
pub fn folders(ed: &mut Editor, ui: &mut Ui) {
    ed.settings.ai_folders.retain(|f| {
        ui.horizontal(|ui| {
            let gone = icon_button(ui, icons::X, None, "Remove").clicked();
            let name = f.to_string_lossy();
            ui.add(egui::Label::new(widgets::seen(&name).as_ref()).truncate()).on_hover_text(name);
            !gone
        })
        .inner
    });
}

#[cfg(test)]
mod tests;
