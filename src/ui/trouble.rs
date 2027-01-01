//! When rustcut runs into a bug of its own: say so, go on, and make it easy to report.
use crate::checkup::tidy;
use crate::crash::{self, place};
use crate::lock::Mutex;
use crate::ui::tutorial::DISCORD;
use crate::ui::widgets::{big, main, modal};
use crate::ui::{Editor, config_dir, export, theme};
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

const FERRIS: &str = r"     |\                 /|
     \ '-._         _.-' /
      '-._ '-.   .-' _.-'
  .-''''-._ '-(o)-' _.-''''-.
.'  .--._ /\/\/^\/\/\ _.--.  '.
|  /   /\/           \/\   \  |
|  |  /     x     x     \  |  |
 \  \ |        _        | /  /
  '-.\|       / \       |/.-'
      \'-.___________.-'/
     /_/ /_/       \_\ \_\";

// stays English
/// for a report that everybody can read: no names, no folders. It looks like the note of a crash
fn report(errors: &[(String, String)]) -> String {
    let (version, os, arch) = (env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    let errors: Vec<String> = errors.iter().map(|(what, place)| format!("{}\n{place}", tidy(what))).collect();
    format!("rustcut {version}, {os} {arch}\nlast steps: {}\nlast panic:\n{}", crash::steps(), errors.join("\n"))
}

// stays English
/// what the system calls the end of a program, in words
fn in_words(how: &str) -> Option<&'static str> {
    let words = [
        ("SIGSEGV", "used memory that is not there"),
        ("SIGBUS", "used memory that is not there, or a file that got shorter"),
        ("SIGILL", "an instruction this processor does not know"),
        ("SIGABRT", "gave up by itself, often a library or a driver"),
        ("exception 0xc0000005", "used memory that is not there"),
        ("exception 0xc0000006", "could not read a file any more"),
        ("exception 0xc000001d", "an instruction this processor does not know"),
        ("exception 0xc00000fd", "needed more stack than there is"),
        ("exception 0xc0000374", "the memory was damaged before"),
        ("exception 0xc0000409", "gave up by itself, often a library or a driver"),
        ("exception 0xe06d7363", "an error in a C++ library, often a driver"),
    ];
    words.iter().find(|w| how.starts_with(w.0)).map(|w| w.1)
}

// stays English
/// What happened, where, after which commands and on which computer, a line for each, and below them the way there.
/// `note` is a `report` or what `crash` left. Returns what happened once more for a title.
fn facts(note: &str, card: &str) -> (String, String) {
    let (computer, rest) = note.split_once('\n').unwrap_or((note, ""));
    let (way, panic) = rest.split_once("last panic:").unwrap_or((rest, ""));
    let (mut how, mut calls, mut thread, mut steps) = ("", vec![], "", "");
    for l in way.lines().filter(|l| !l.trim().is_empty()) {
        match (l.strip_prefix("thread "), l.strip_prefix("last steps: ")) {
            (Some(t), _) => thread = t,
            (_, Some(s)) => steps = s,
            _ if l.starts_with(' ') => calls.push(l),
            _ => how = l,
        }
    }
    let panic: Vec<&str> = panic.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let (said, more) = panic.split_at(panic.iter().position(|l| l.starts_with("at ")).unwrap_or(panic.len()));
    let (place, more) = more.split_first().map_or(("", more), |(p, m)| (p.trim_start_matches("at "), m));
    let said: String = said.join("\n        ").chars().take(500).collect();
    let (mut what, mut place, mut earlier) = (said, place.to_string(), String::new());
    if !["", "ended by a panic"].contains(&how) {
        earlier =
            [std::mem::take(&mut what), std::mem::take(&mut place)].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", at ");
        what = in_words(how).map_or(how.into(), |w| format!("{w} ({how})"));
        place = calls.first().map_or(String::new(), |c| c.trim().into());
    }
    if what.is_empty() {
        what = "something unknown".into();
    }
    let on = format!("{computer}, {card}");
    let lines = [("what", what.as_str()), ("where", &place), ("earlier", &earlier), ("before", steps), ("thread", thread), ("on", &on)];
    let mut all: Vec<String> = lines.iter().filter(|l| !l.1.trim().is_empty()).map(|(name, t)| format!("{name:<8}{t}")).collect();
    for part in [more, &calls] {
        if !part.is_empty() {
            all.push(format!("\n{}", part.join("\n")));
        }
    }
    // Discord takes 2000 letters with everything around this, and long addresses do not get through everywhere
    (what.lines().next().unwrap_or_default().chars().take(80).collect(), all.join("\n").replace("```", "'''").chars().take(1250).collect())
}

// stays English
fn call(crashed: bool) -> String {
    let what = if crashed { "a crash" } else { "a bug" };
    format!("rah-oh! {what}! submit this on our discord server!\n{DISCORD}")
}

// stays English
/// Ready to paste. All of it is in one block, or Discord would make a large card of the address. Whoever pastes it goes on typing at
/// its end.
fn message(facts: &str, crashed: bool) -> String {
    format!("```\n{FERRIS}\n\n{}\n\n{facts}\n```\n{BEFORE_THAT}", call(crashed))
}
// stays English
const BEFORE_THAT: &str = "**What I did just before:** ";

// stays English
/// a new issue with everything filled in, the user still has to send it
fn issue((title, facts): &(String, String)) -> String {
    let code = |s: &str| {
        s.bytes().fold(String::new(), |out, b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => out + &(b as char).to_string(),
            _ => out + &format!("%{b:02X}"),
        })
    };
    format!("{ISSUES}?title={}&body={}", code(title), code(&format!("```\n{facts}\n```\n{BEFORE_THAT}")))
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
    let all = facts(&before.clone().unwrap_or_else(|| report(&seen)), &ed.renderer.gpu.name);
    let r = modal(ctx, "trouble", 600.0, |ui| {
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
        ui.add_space(10.0);
        egui::Frame::new().fill(theme::BACK).inner_margin(12.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let room = (ui.ctx().content_rect().height() - 320.0).clamp(120.0, 420.0);
            ScrollArea::vertical().max_height(room).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 12.0;
                let (large, small) = (theme::BODY.size, theme::SMALL.size);
                for (text, size, color) in
                    [(FERRIS, large, theme::accent()), (&call(crashed), large, theme::TEXT), (&all.1, small, theme::DIM)]
                {
                    ui.label(RichText::new(text).font(theme::code(size)).color(color));
                }
            });
        });
        ui.add_space(4.0);
        ui.label(RichText::new(t!("No names, files or folders in it. Paste it to us on Discord or GitHub.")).color(theme::DIM));
        ui.add_space(10.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let discord = ui.add(main("Copy and open Discord")).clicked();
            if ui.add(big("Copy")).clicked() || discord {
                ui.ctx().copy_text(message(&all.1, crashed));
                ed.say("Copied");
            }
            if discord {
                export::open_page(DISCORD);
            }
            if ui
                .add(big("Open issue"))
                .on_hover_text(t!("Opens the page in your browser. Nothing is sent before you press the button there"))
                .clicked()
            {
                export::open_page(&issue(&all));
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
    let all = facts(&report(&e), "A card");
    let r = message(&all.1, false);
    assert!(r.contains("broken") && r.contains("\nwhere   src/x.rs:7\n") && r.contains(", A card\n") && !r.contains("Some One"), "{r}");
    assert!(r.contains("rah-oh! a bug! submit this on our discord server!"));
    let url = issue(&all);
    assert!(url.starts_with(&format!("{ISSUES}?title=")) && !url.contains([' ', '\n', '"', '`']));
    assert_eq!(url.matches('&').count(), 1, "{url}");
}

#[test]
fn a_report_says_what_and_where() {
    let head = "rustcut 1.0, linux x86_64";
    let panic = format!(
        "{head}\nended by a panic\nthread main\n  rustcut+0x1\nlast steps: Split > Undo\nlast panic:\n  a ``` in it\n  left: 1\n  at src/x.rs:7"
    );
    let want = "what    a ''' in it\n        left: 1\nwhere   src/x.rs:7\nbefore  Split > Undo\nthread  main\non      rustcut 1.0, linux x86_64, A card\n\n  rustcut+0x1";
    assert_eq!(facts(&panic, "A card"), ("a ``` in it".into(), want.into()));
    assert!(issue(&facts(&panic, "A card")).starts_with(&format!("{ISSUES}?title=a%20%60%60%60%20in%20it&")));

    let driver = format!(
        "{head}\nexception 0xc0000005 at the address 0x18\nthread main\n  nvoglv64.dll+0x1\n  rustcut.exe+0x2\nlast panic:\n  an old one\n  at src/y.rs:1"
    );
    let all = facts(&driver, "A card").1;
    assert!(all.starts_with("what    used memory that is not there (exception 0xc0000005 at the address 0x18)\nwhere   nvoglv64.dll+0x1\nearlier an old one, at src/y.rs:1\nthread"), "{all}");
    assert!(facts(&format!("{head}\nexception 0x87d\nthread main"), "A card").1.starts_with("what    exception 0x87d\nthread"));
    // a program that is still there says so without a way, and a second error comes below
    let two = facts(&report(&[("one".into(), "at a.rs:1".into()), ("two".into(), "at b.rs:2".into())]), "A card").1;
    assert!(two.starts_with("what    one\nwhere   a.rs:1\n") && two.ends_with("\n\ntwo\nat b.rs:2"), "{two}");
    assert_eq!(facts("half a note", "A card").1, "what    something unknown\non      half a note, A card");
}

#[test]
fn a_report_can_be_pasted() {
    let long = facts(
        &format!(
            "rustcut 1.0, x\nended by a panic\n{}last panic:\n  {}\n  at src/x.rs:7",
            "  some.dll+0x1234567\n".repeat(200),
            "long ".repeat(2000)
        ),
        "A card",
    )
    .1;
    let all = message(&long, true);
    assert!(all.chars().count() < 1900 && long.contains("\nwhere   src/x.rs:7\n"), "Discord takes 2000, {}", all.len());
    assert!(all.starts_with("```\n     |\\") && all.ends_with("\n```\n**What I did just before:** ") && all.matches("```").count() == 2);
    assert!(all.contains("\n\nrah-oh! a crash! submit this on our discord server!\nhttps://discord.gg/"));
    // scissors whose halves are not alike would look broken
    let turned = |c: char| match c {
        '/' => '\\',
        '\\' => '/',
        '(' => ')',
        ')' => '(',
        c => c,
    };
    for l in FERRIS.lines() {
        let l: Vec<char> = format!("{l:<31}").chars().collect();
        assert!(l.iter().zip(l.iter().rev()).all(|(a, b)| *a == turned(*b)), "{l:?}");
    }
}
