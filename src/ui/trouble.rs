//! When rustcut runs into a bug of its own: say so, go on, and make it easy to report.
use crate::checkup::tidy;
use crate::crash::{self, place};
use crate::lock::Mutex;
use crate::ui::widgets::{big, main, modal};
use crate::ui::{Editor, config_dir, export, mark, theme};
use eframe::egui::{self, Align, Layout, RichText, ScrollArea};

/// what went wrong and was not shown yet, with the place in the code
static SEEN: Mutex<Vec<(String, String)>> = Mutex::new(vec![]);
/// what the last run died of
static BEFORE: Mutex<Option<String>> = Mutex::new(None);
const ISSUES: &str = "https://github.com/rustcut/rustcut/issues/new";

// stays English
/// From here on every panic is noted, on whatever thread. Without this one in the background ends in silence.
pub fn watch(ctx: &egui::Context) {
    *BEFORE.lock().unwrap() = crash::left(&config_dir());
    #[cfg(target_os = "macos")]
    crash::learn(); // the graphics have brought more libraries
    let (before, ctx) = (std::panic::take_hook(), ctx.clone());
    std::panic::set_hook(Box::new(move |p| {
        before(p);
        let what = p.payload_as_str().unwrap_or("something unknown");
        note(what.into(), p.location().map_or(String::new(), |l| place(l.file(), l.line())));
        // asking for a new picture takes locks of the window, and this may be in the middle of one
        let ctx = ctx.clone();
        std::thread::spawn(move || ctx.request_repaint());
    }));
}

fn note(what: String, place: String) {
    let mut seen = SEEN.lock().unwrap();
    // one that comes back with every picture is one
    if seen.len() < 10 && !seen.iter().any(|s| s.1 == place) {
        seen.push((what, place));
    }
}

// stays English
/// for a report that everybody can read: no names, no folders
fn report(errors: &[(String, String)]) -> String {
    let (version, os, arch) = (env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    let errors: Vec<String> = errors.iter().map(|(what, place)| format!("{}\n{place}", tidy(what))).collect();
    format!("rustcut {version}, {os} {arch}\n{}", errors.join("\n\n"))
}

// stays English
/// The computer in one line, and what went wrong with the reason first. `note` is a `report` or what `crash` left.
fn told(note: &str, card: &str) -> (String, String) {
    let (computer, rest) = note.split_once('\n').unwrap_or((note, ""));
    let (way, why) = rest.split_once("last panic:").unwrap_or((rest, ""));
    let why = why.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
    let all = [why.as_str(), way.trim()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n");
    // Discord takes 2000 letters, and long addresses do not get through everywhere
    (format!("{computer}, {card}"), all.replace("```", "'''").chars().take(1200).collect())
}

// stays English
/// Ready to paste, Discord and GitHub show it alike. Whoever pastes it goes on typing at its end.
fn message((computer, what): &(String, String), crashed: bool) -> String {
    let title = if crashed { "rustcut crashed" } else { "Something went wrong in rustcut" };
    format!("**{title}**\n{computer}\n```\n{what}\n```\n**What I did just before:** ")
}

// stays English
/// a new issue with everything filled in, the user still has to send it
fn issue(told: &(String, String), crashed: bool) -> String {
    let code = |s: &str| {
        s.bytes().fold(String::new(), |out, b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => out + &(b as char).to_string(),
            _ => out + &format!("%{b:02X}"),
        })
    };
    let title: String = told.1.lines().next().unwrap_or("a problem").chars().take(80).collect();
    format!("{ISSUES}?title={}&body={}", code(&title), code(&message(told, crashed)))
}

pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    let seen = SEEN.lock().unwrap().clone();
    // what is left of the work goes first, two questions at once are one too many
    let busy = ed.files.asks() && !ed.files.start.open;
    let before = BEFORE.lock().unwrap().clone().filter(|_| seen.is_empty() && !busy);
    if seen.is_empty() && before.is_none() {
        return;
    }
    let crashed = before.is_some();
    let told = told(&before.clone().unwrap_or_else(|| report(&seen)), &ed.renderer.gpu.name);
    let r = modal(ctx, "trouble", 500.0, |ui| {
        ui.horizontal(|ui| {
            mark::large(ui, 72.0);
            ui.add_space(8.0);
            ui.vertical(|ui| {
                if crashed {
                    ui.heading(t!("rustcut crashed last time"));
                    ui.add_space(4.0);
                    ui.label(t!("Your projects save themselves, so at most the last few seconds are lost."));
                } else {
                    ui.heading(t!("Oops, something went wrong"));
                    ui.add_space(4.0);
                    ui.label(t!("rustcut will do its best to keep working, but some things may not work right."));
                    ui.label(t!("It is best to undo your last change and restart rustcut."));
                }
            });
        });
        ui.add_space(10.0);
        egui::Frame::new().fill(theme::BACK).inner_margin(10.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(&told.0);
            ui.add_space(4.0);
            ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(&told.1).monospace().color(theme::DIM));
            });
        });
        ui.add_space(4.0);
        ui.label(RichText::new(t!("No names, files or folders in it. Paste it to us on Discord or GitHub.")).color(theme::DIM));
        ui.add_space(10.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add(main("Copy report")).clicked() {
                ui.ctx().copy_text(message(&told, crashed));
                ed.say("Copied");
            }
            if ui
                .add(big("Open issue"))
                .on_hover_text(t!("Opens the page in your browser. Nothing is sent before you press the button there"))
                .clicked()
            {
                export::open_page(&issue(&told, crashed));
            }
            if ui.add(big("Close")).clicked() {
                ui.close();
            }
        });
    });
    if r.should_close() {
        match before {
            Some(_) => *BEFORE.lock().unwrap() = None,
            None => SEEN.lock().unwrap().clear(),
        }
    }
}

/// Nothing can be opened without ffmpeg, so it is told before somebody drops ten videos.
pub fn no_ffmpeg(ed: &mut Editor, ctx: &egui::Context) {
    let Some(l) = ed.lacks.clone() else { return };
    let r = modal(ctx, "no ffmpeg", 460.0, |ui| {
        ui.heading(t!("rustcut can't open videos yet"));
        ui.add_space(4.0);
        ui.label(&l.why);
        ui.add_space(6.0);
        ui.label(&l.what_to_do);
        if let Some(c) = l.command {
            ui.add_space(4.0);
            egui::Frame::new().fill(theme::BACK).inner_margin(8.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(c).selectable(true));
            });
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.add(main("Try again")).on_hover_text(t!("Closes this window if it works now")).clicked() {
                ed.look_for_ffmpeg();
            }
            if let Some(c) = l.command
                && ui.add(big("Copy the line")).clicked()
            {
                ui.ctx().copy_text(c.into());
                ed.say("Copied");
            }
            if ui.add(big("Close")).clicked() {
                ui.close();
            }
        });
    });
    if r.should_close() {
        ed.lacks = None;
    }
}

#[test]
fn reports_can_be_public() {
    let lib = "/home/somebody/.cargo/registry/src/index.crates.io-1/wgpu-30.0.0/src/a.rs";
    assert_eq!(
        (place(lib, 3).as_str(), place("src\\ui\\x.rs", 7).as_str()),
        ("at index.crates.io-1/wgpu-30.0.0/src/a.rs:3", "at src/ui/x.rs:7")
    );
    let e = [("C:\\Users\\Some One\\Videos\\a.mp4: broken & gone".to_string(), "at src/x.rs:7".to_string())];
    let all = told(&report(&e), "A card");
    let r = message(&all, false);
    assert!(r.contains("broken") && r.contains("src/x.rs:7") && r.contains(", A card\n") && !r.contains("Some One"), "{r}");
    let url = issue(&all, false);
    assert!(url.starts_with(&format!("{ISSUES}?title=")) && !url.contains([' ', '\n', '"', '`']));
    assert_eq!(url.matches('&').count(), 1, "{url}");
}

#[test]
fn a_report_can_be_pasted() {
    let note = "rustcut 1.0, linux x86_64\nended by a panic\nthread main\n  rustcut+0x1\nlast panic:\n  a ``` in it\n  at src/x.rs:7";
    let want = "**rustcut crashed**\nrustcut 1.0, linux x86_64, A card\n```\na ''' in it\nat src/x.rs:7\n\nended by a panic\nthread main\n  rustcut+0x1\n```\n**What I did just before:** ";
    assert_eq!(message(&told(note, "A card"), true), want);
    assert!(issue(&told(note, "A card"), true).starts_with(&format!("{ISSUES}?title=a%20%27%27%27%20in%20it&")));
    let long = message(&told(&format!("rustcut 1.0, x\n{}", "long ".repeat(2000)), "A card"), true);
    assert!(long.len() < 1500 && long.ends_with("\n```\n**What I did just before:** "), "Discord takes 2000");
    assert!(message(&told("half a note", "A card"), true).contains("half a note, A card"));
}
