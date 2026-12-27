use super::drafts::*;
use super::saver::{CHANGED, Known, Saver};
use crate::media::tests::dir;
use crate::model::{Clip, Kind, Motion, MotionKind, PLUG_OR_TICKER, Project, TextStyle, replace_file};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

fn work(path: Option<&Path>, w: u32) -> Work {
    Work { path: path.map(Into::into), project: Arc::new(Project { w, ..Default::default() }), apart: false }
}
/// a process that another test is just starting holds copies of our locks for a moment
fn soon<T>(mut f: impl FnMut() -> Option<T>) -> T {
    (0..100).find_map(|_| f().or_else(|| (std::thread::sleep(Duration::from_millis(20)), None).1)).unwrap()
}
fn files(d: &Path) -> usize {
    std::fs::read_dir(d).into_iter().flatten().flatten().filter(|e| e.path().extension().is_none_or(|x| x != "lock")).count()
}

#[test]
fn drafts_belong_to_one_window() {
    let d = dir("drafts");
    let (a, b) = (Slot::new(&d).unwrap(), Slot::new(&d).unwrap());
    a.write(&work(None, 100)).unwrap();
    b.write(&work(None, 200)).unwrap();
    assert_eq!(lost(&d).len(), 0, "both windows are still there");
    drop(a); // what the system does with the lock of a killed process
    let l = soon(|| Some(lost(&d)).filter(|l| !l.is_empty()));
    assert_eq!((l.len(), l[0].work.project.w), (1, 100));
    assert_eq!(lost(&d).len(), 0, "another window offers it already");
    l.into_iter().for_each(|l| l.slot.remove());
    drop(b);
    assert_eq!(soon(|| lost(&d).pop()).work.project.w, 200);
    let p = d.join("p.rustcut");
    let one = claim(&d, &p).unwrap();
    assert!(claim(&d, &p).is_none());
    drop(one);
    soon(|| claim(&d, &p));
    crate::media::tests::clear(&d);
}

#[test]
fn a_draft_that_can_not_be_opened_is_shown_all_the_same() {
    let d = dir("baddraft");
    let film = Path::new("/films/holiday.rustcut");
    let put = |n: u32, text: &str| std::fs::write(d.join(format!("9-{n}.json")), text).unwrap();
    let good = serde_json::to_string(&work(Some(film), 640)).unwrap();
    put(1, &good);
    put(2, &good.replace("\"fps\":{\"num\":30", "\"fps\":{\"num\":0"));
    put(3, &good.replace("\"version\":1,", "\"version\":999,\"unheard\":[],"));
    put(4, "{\"path\":");
    let mut all = lost(&d);
    all.sort_by_key(|l| l.slot.name());
    let name = |l: &Lost| l.work.path.as_deref() == Some(film);
    assert_eq!(all.iter().map(name).collect::<Vec<_>>(), [true, true, true, false]);
    let words: Vec<_> = all.iter().map(|l| l.trouble.clone().unwrap_or_default()).collect();
    assert_eq!(words, ["", "it is damaged", "it needs a newer rustcut", "it is damaged"]);
    drop(all);
    crate::media::tests::clear(&d);
}

#[test]
fn a_draft_says_which_rustcut_it_needs() {
    let d = dir("draftversion");
    let mut p = Project::default();
    let mut c = Clip::new(5, Kind::Text(TextStyle::default()), 0, 90);
    c.anim_loop = vec![Motion::new(MotionKind::Ticker, p.fps)];
    p.tracks[0].clips.push(c);
    let slot = Slot::new(&d).unwrap();
    slot.write(&Work { path: None, project: Arc::new(p), apart: false }).unwrap();
    let file = slot.name();
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(v["project"]["version"], PLUG_OR_TICKER);
    drop(slot);
    let back = soon(|| lost(&d).pop());
    assert_eq!((back.trouble.clone(), back.work.project.version), (None, 1), "without the ticker it needs no new one any more");
    drop(back);
    crate::media::tests::clear(&d);
}

#[test]
fn projects_save_themselves() {
    let d = dir("saver");
    let file = d.join("p.rustcut");
    let s = Saver::new(d.clone(), Known::default(), || ());
    let most = Duration::from_secs(20);
    // no name yet: a draft, gone once the project has a file
    s.keep(work(None, 100), most);
    s.flush();
    assert_eq!(files(&d.join("autosave")), 1);
    s.keep(work(Some(&file), 101), most);
    s.flush();
    assert_eq!((files(&d.join("autosave")), Project::load(&file).unwrap().w), (0, 101));
    // changes that keep coming do not put the write off for ever
    let begin = std::time::Instant::now();
    for w in 0.. {
        s.keep(work(Some(&file), 200 + w), Duration::from_millis(700));
        std::thread::sleep(Duration::from_millis(100));
        if Project::load(&file).unwrap().w >= 200 {
            break;
        }
        assert!(begin.elapsed().as_secs() < 20);
    }
    // the file can not be written: say so, and keep a draft
    let gone = d.join("gone/p.rustcut");
    s.flush(); // the last change from above may still be waiting
    s.written.try_iter().count();
    s.keep(work(Some(&gone), 300), most);
    s.flush();
    assert!(s.written.try_recv().unwrap().1.is_err());
    assert_eq!(files(&d.join("autosave")), 1);
    s.forget();
    s.flush();
    assert_eq!(files(&d.join("autosave")), 0);
    crate::media::tests::clear(&d);
}

#[test]
fn after_a_bug_the_file_stays_as_it_is() {
    use crate::render::{Gpu, Renderer};
    use crate::ui::Editor;
    let d = dir("afterbug");
    let file = d.join("p.rustcut");
    Project { w: 100, ..Default::default() }.save(&file).unwrap();
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    ed.replace_project(Project::load(&file).unwrap(), Some(file.clone()));
    ed.files.saver = Some(Saver::new(d.clone(), Known::default(), || ()));
    let on_disk = || Project::load(&file).unwrap().w;
    let width = |ed: &mut Editor, w| Arc::make_mut(&mut ed.p).w = w;

    // the last change was whole, but it may be what the next picture panics about: it must not get into the file any more
    width(&mut ed, 200);
    ed.hand_over();
    let (before, opened) = (ed.p.clone(), ed.opened());
    width(&mut ed, 201);
    ed.after_a_bug(before, opened);
    assert_eq!(ed.p.w, 200, "half a change is taken back");
    ed.flush();
    assert_eq!(on_disk(), 100);
    // and so with everything after it
    width(&mut ed, 300);
    assert!(!ed.write_now() && ed.files.trouble.is_none());
    assert_eq!(on_disk(), 100);
    ed.go(super::Then::New);
    ed.flush();
    let l = soon(|| lost(&d.join("autosave")).pop());
    assert!(l.work.apart && l.work.path.as_ref() == Some(&file) && l.work.project.w == 300);
    assert_eq!(on_disk(), 100, "both are there");

    // a project that was opened in the frame that went wrong stays, the one before it would land in its file
    let (before, opened) = (ed.p.clone(), ed.opened());
    ed.replace_project(Project::load(&file).unwrap(), Some(file.clone()));
    ed.after_a_bug(before, opened);
    assert_eq!(ed.p.w, 100);
    // saved on purpose it goes into the file, and saves itself again
    width(&mut ed, 400);
    assert!(ed.trust() && ed.write_now());
    assert_eq!(on_disk(), 400);
    width(&mut ed, 401);
    assert!(ed.write_now());
    assert_eq!(on_disk(), 401);
    crate::media::tests::clear(&d);
}

#[test]
fn ten_backups_per_project() {
    let d = dir("backups");
    std::fs::create_dir_all(d.join("other")).unwrap();
    let (a, b) = (d.join("p.rustcut"), d.join("other/p.rustcut"));
    std::fs::write(&b, "b").unwrap();
    backup(&d.join("b"), &b);
    for i in 0..14 {
        std::fs::write(&a, format!("{i}")).unwrap();
        backup(&d.join("b"), &a);
        backup(&d.join("b"), &a); // nothing new, no second copy
        std::thread::sleep(Duration::from_millis(2));
    }
    let mut all: Vec<String> =
        std::fs::read_dir(d.join("b/p")).unwrap().map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap()).collect();
    all.sort();
    assert_eq!(all, ["10", "11", "12", "13", "4", "5", "6", "7", "8", "9", "b"]);
    crate::media::tests::clear(&d);
}

#[test]
fn whatever_one_does_leaves_the_start_page() {
    use crate::render::{Gpu, Renderer};
    use crate::ui::{Action, Drop, Editor};
    let d = dir("leavestart");
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    ed.files.looked = true; // no drafts of a real window
    ed.settings.recent.clear();
    ed.start_page();
    assert!(!ed.starting(), "nothing to show to somebody new");
    ed.settings.recent = vec![d.join("a.rustcut")];
    ed.start_page();
    assert!(ed.starting() && ed.starting());
    // a dropped file, before it is even looked at
    ed.import(vec![d.join("film.mp4")], Some(Drop { row: None, frame: 0 }));
    assert!(!ed.starting());
    ed.importing = 0;
    for a in [Action::AddText, Action::Record, Action::Deselect] {
        ed.replace_project(Project::default(), None);
        ed.show_panel = None;
        ed.start_page();
        assert!(ed.starting());
        if a == Action::Record {
            ed.show_panel = Some(crate::ui::workspace::Panel::Record)
        } else {
            ed.act(a)
        }
        assert!(!ed.starting(), "{a:?}");
    }
    crate::media::tests::clear(&d);
}

/// What is kept of files belongs to the open project and the one before it, however many were open.
#[test]
fn many_projects_do_not_pile_up() {
    use crate::audio::Heard;
    use crate::media::{probe, tests::make};
    use crate::render::{Gpu, Renderer};
    use crate::ui::Editor;
    let d = dir("pileup");
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    ed.settings.proxies = crate::ui::settings::UseProxies::Never;
    ed.renderer.pool.keep = 1 << 30;
    let mut before = vec![];
    for i in 0..5 {
        let f = d.join(format!("{i}.mp4"));
        let sound = format!("sine={}:d=1", 200 + i * 100);
        make(&["-f", "lavfi", "-i", "testsrc=s=320x180:r=30:d=1", "-f", "lavfi", "-i", &sound, "-pix_fmt", "yuv420p"], &f);
        let mut p = Project::default();
        let id = p.id();
        p.media.push(crate::model::Media { id, ..probe(&f).unwrap() });
        let (kind, clip) = p.clip_from(id, 0).unwrap();
        p.place(kind, clip);
        ed.replace_project(p, None);
        assert_eq!(ed.renderer.pool.bytes, 0, "pictures of the project before");
        soon(|| {
            ed.tick();
            Some(()).filter(|_| ed.strips.get(&f).is_some_and(|s| s.is_some()))
        });
        assert!(ed.renderer.draw(&ed.p.clone(), 5, (320, 180), true) && ed.renderer.pool.bytes > 0);
        let m = ed.p.media[0].clone();
        soon(|| ed.bank.get(&ed.p, &m, Heard::plain()));
        before.push(m);
        assert!(ed.strips.len() <= 2, "{} files", ed.strips.len());
    }
    let heard: Vec<bool> = before.iter().map(|m| ed.bank.peek(m, Heard::plain()).is_some()).collect();
    assert_eq!(heard, [false, false, false, true, true]);
    crate::media::tests::clear(&d);
}

/// A disk was not plugged in: once it is, everything that needed its file works, without a restart.
#[test]
fn a_file_that_comes_back_is_whole_again() {
    use crate::audio::Heard;
    use crate::media::{camera_progress, camera_way, people_at, people_going, probe, tests::make};
    use crate::model::{EffectKind, Media};
    use crate::render::{Gpu, Renderer};
    use crate::ui::Editor;
    let d = dir("comesback");
    let (f, away) = (d.join("film.mp4"), d.join("elsewhere.mp4"));
    make(&["-f", "lavfi", "-i", "testsrc=s=64x36:r=30:d=1", "-f", "lavfi", "-i", "sine=440:d=1", "-pix_fmt", "yuv420p"], &f);
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    ed.settings.proxies = crate::ui::settings::UseProxies::Never;
    let mut p = Project::default();
    let id = p.id();
    p.media.push(Media { id, ..probe(&f).unwrap() });
    let (kind, clip) = p.clip_from(id, 0).unwrap();
    p.place(kind, clip);
    p.tracks[0].clips[0].add_effect(EffectKind::find("people").unwrap());
    let m = p.media[0].clone();
    std::fs::rename(&f, &away).unwrap();
    p.save(&d.join("p.rustcut")).unwrap();
    ed.replace_project(Project::default(), None);
    ed.open(&d.join("p.rustcut"));
    let wait = |ed: &mut Editor, done: &dyn Fn(&mut Editor) -> bool, what: &str| {
        let start = std::time::Instant::now();
        while !done(ed) {
            assert!(start.elapsed().as_secs() < 60, "{what}");
            std::thread::sleep(Duration::from_millis(10));
            ed.tick();
        }
    };
    let sound = |ed: &Editor| ed.bank.get(&ed.p, &m, Heard::plain()).is_some();
    let part = (0.0, 1.0);
    let broken = |ed: &mut Editor| {
        camera_way(&m, false);
        let _ = people_at(&m, 0.0, part);
        sound(ed);
        let known = ed.bank.error(&m, Heard::plain()).is_some() && camera_progress(&m.path) == Some(Err(()));
        known && people_going(&m, part).failed.is_some() && ed.has_missing()
    };
    wait(&mut ed, &broken, "nobody noticed");
    assert!(ed.files.show_missing, "the window that helps to find it");
    assert!(ed.toasts.iter().all(|t| !t.1), "a file that is away says so by itself: {:?}", ed.toasts);
    std::fs::rename(&away, &f).unwrap();
    let whole = |ed: &mut Editor| {
        let seen = ed.strips.get(&f).is_some_and(|s| s.is_some()) && camera_way(&m, false).is_some();
        sound(ed) && seen && people_going(&m, part).failed.is_none() && !ed.has_missing()
    };
    wait(&mut ed, &whole, "it is still broken");

    // one that is there and can not be heard says so, once
    let bad = d.join("bad.wav");
    std::fs::write(&bad, "x").unwrap();
    let id = ed.edit().id();
    let new = Media { id, path: bad.clone(), name: "bad.wav".into(), audio: true, dur: 2.0, ..Default::default() };
    ed.edit().media.push(new.clone());
    let told = |ed: &Editor| ed.toasts.iter().filter(|t| t.0.starts_with("bad.wav has no sound")).count();
    wait(&mut ed, &|ed| told(ed) + ed.bank.get(&ed.p, &new, Heard::plain()).iter().count() > 0, "nobody says why it is silent");
    ed.try_again(false);
    wait(&mut ed, &|ed| ed.bank.get(&ed.p, &new, Heard::plain()).is_none() && ed.bank.error(&new, Heard::plain()).is_some(), "again");
    ed.tick();
    assert_eq!(told(&ed), 1);
    crate::media::tests::clear(&d);
}

#[test]
fn what_somebody_else_wrote_is_not_lost() {
    let d = dir("clash");
    let file = d.join("p.rustcut");
    let (mine, theirs) = (Known::default(), Project { w: 640, ..Default::default() });
    let s = Saver::new(d.clone(), mine.clone(), || ());
    let write = |w| {
        s.keep(work(Some(&file), w), Duration::from_secs(20));
        s.flush();
        s.written.try_iter().last().unwrap().1
    };
    work(None, 100).project.save(&file).unwrap();
    mine.set(Some(&file));
    write(101).unwrap();
    write(102).unwrap();
    theirs.save(&file).unwrap();
    assert_eq!(write(103).unwrap_err(), CHANGED);
    assert_eq!((Project::load(&file).unwrap().w, files(&d.join("autosave"))), (640, 1), "theirs is in the file, ours is a draft");
    // written again without a change is still the same
    work(None, 102).project.save(&file).unwrap();
    write(104).unwrap();
    theirs.save(&file).unwrap();
    assert!(write(105).is_err());
    mine.set(None);
    write(106).unwrap();
    let kept = std::fs::read_dir(d.join("backups/p")).unwrap().map(|e| Project::load(&e.unwrap().path()).unwrap().w);
    assert!(kept.collect::<Vec<_>>().contains(&640), "theirs can be found again");
    assert_eq!((Project::load(&file).unwrap().w, files(&d.join("autosave"))), (106, 0));
    crate::media::tests::clear(&d);
}

#[test]
fn a_clock_that_was_wrong_costs_no_backups() {
    let d = dir("clock");
    let p = d.join("p.rustcut");
    let all = || {
        let mut all: Vec<_> = std::fs::read_dir(d.join("b/p")).unwrap().map(|e| e.unwrap().path()).collect();
        all.sort();
        all
    };
    for i in 0..10 {
        std::fs::write(&p, format!("future {i}")).unwrap();
        backup(&d.join("b"), &p);
        let new = all().pop().unwrap();
        let name = new.file_name().unwrap().to_str().unwrap().to_string();
        let number = name.rsplit([' ', '.']).nth(1).unwrap();
        if i == 0 {
            std::fs::rename(&new, new.with_file_name(name.replace(number, "4000000000000"))).unwrap();
        }
    }
    for i in 0..4 {
        std::fs::write(&p, format!("now {i}")).unwrap();
        backup(&d.join("b"), &p);
    }
    let last: Vec<_> = all().iter().rev().take(4).map(|p| std::fs::read_to_string(p).unwrap()).collect();
    assert_eq!((last, all().len()), (vec!["now 3".into(), "now 2".into(), "now 1".into(), "now 0".into()], 10));
    crate::media::tests::clear(&d);
}

#[test]
fn odd_names_are_saved_and_backed_up() {
    let d = dir("names");
    let long = "Ж".repeat(120);
    for name in [long.as_str(), "%s 'a' $(x) #1", "-n", " .hidden", "日本語 🎬", "a.b.c"] {
        let p = d.join(format!("{name}.rustcut"));
        for w in [100, 200] {
            work(None, w).project.save(&p).unwrap();
            backup(&d.join("b"), &p);
        }
        assert_eq!(Project::load(&p).unwrap().w, 200);
    }
    let kept = std::fs::read_dir(d.join("b")).unwrap().map(|f| files(&f.unwrap().path())).collect::<Vec<_>>();
    assert_eq!(kept, [2; 6]);
    assert_eq!(files(&d), 7, "nothing unfinished is left");
    crate::media::tests::clear(&d);
}

#[cfg(unix)]
#[test]
fn a_link_and_its_rights_stay() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let d = dir("link");
    let (real, link) = (d.join("real.rustcut"), d.join("link.rustcut"));
    replace_file(&real, b"a").unwrap();
    std::fs::set_permissions(&real, PermissionsExt::from_mode(0o600)).unwrap();
    symlink(&real, &link).unwrap();
    replace_file(&link, b"b").unwrap();
    assert_eq!((std::fs::read(&real).unwrap(), link.is_symlink()), (b"b".to_vec(), true));
    assert_eq!(real.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    let one = claim(&d, &link).unwrap();
    assert!(claim(&d, &real).is_none(), "the same project under another name");
    drop(one);
    std::fs::set_permissions(&d, PermissionsExt::from_mode(0o500)).unwrap();
    if std::fs::File::create(d.join("x")).is_err() {
        assert!(replace_file(&real, b"c").is_err());
        assert_eq!(std::fs::read(&real).unwrap(), b"b");
    }
    std::fs::set_permissions(&d, PermissionsExt::from_mode(0o700)).unwrap();
    crate::media::tests::clear(&d);
}

#[cfg(windows)]
#[test]
fn a_file_that_is_held_for_a_moment_is_saved() {
    let d = dir("moment");
    let p = d.join("p.rustcut");
    replace_file(&p, b"a").unwrap();
    let held = std::os::windows::fs::OpenOptionsExt::share_mode(std::fs::File::options().read(true), 1).open(&p).unwrap();
    let let_go = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        drop(held);
    });
    replace_file(&p, b"b").unwrap();
    let_go.join().unwrap();
    assert_eq!(std::fs::read(&p).unwrap(), b"b");
    let deep = (0..12).fold(d.clone(), |d, _| d.join("a folder with a long name"));
    std::fs::create_dir_all(&deep).unwrap();
    replace_file(&deep.join("p.rustcut"), b"c").unwrap();
    assert_eq!(std::fs::read(deep.join("p.rustcut")).unwrap(), b"c");
    crate::media::tests::clear(&d);
}

#[test]
fn a_yes_to_a_computer_counts_everywhere() {
    use crate::model::{Media, away::held};
    use crate::render::{Gpu, Renderer};
    use crate::ui::Editor;
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    // the settings of the tests stay on the disk
    let computer = format!("far-away-{}", std::process::id());
    let far = &format!(r"\\{computer}\films\a.mp4");
    let mut p =
        Project { media: vec![Media { id: 1, path: far.into(), dur: 1.0, ..Default::default() }], next_id: 5, ..Default::default() };
    p.check().unwrap();
    ed.replace_project(p, None);
    ed.edit().w = 640;
    ed.commit();
    ed.look_for_missing();
    assert!(held(&ed.p.media[0].path) && ed.files.show_missing);
    ed.connect(&computer);
    assert_eq!((ed.p.media[0].path.as_path(), ed.saved.media[0].path.as_path()), (Path::new(far), Path::new(far)));
    ed.undo();
    assert_eq!((ed.p.w, ed.p.media[0].path.as_path()), (1920, Path::new(far)));
    assert!(ed.settings.computers.contains(&computer));
}

/// Not a test: `everything_is_on_the_disk_before_it_gets_its_name` looks at what this asks of the system.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "it is started by another test"]
fn saves_once() {
    let Some(d) = std::env::var_os("RUSTCUT_TRACED").map(std::path::PathBuf::from) else { return };
    replace_file(&d.join("p.rustcut"), b"a").unwrap();
    crate::update::tests::fetch_one();
}

#[cfg(target_os = "linux")]
#[test]
fn everything_is_on_the_disk_before_it_gets_its_name() {
    let d = dir("traced");
    let log = d.join("log");
    let mut c = std::process::Command::new("strace");
    c.args(["-f", "-qq", "-y", "-e", "trace=fsync,rename,renameat,renameat2", "-o"]).arg(&log).arg(std::env::current_exe().unwrap());
    c.args(["--exact", "ui::files::tests::saves_once", "--ignored"]).env("RUSTCUT_TRACED", &d);
    if !c.output().is_ok_and(|o| o.status.success()) {
        return println!("no strace here, nothing was looked at");
    }
    let log = std::fs::read_to_string(log).unwrap();
    let at =
        |what: &[&str]| log.lines().position(|l| what.iter().all(|w| l.contains(w))).unwrap_or_else(|| panic!("no {what:?} in\n{log}"));
    let (file, name, folder) = (at(&["fsync(", ".tmp>"]), at(&["rename", "p.rustcut"]), at(&["fsync(", &format!("{}>", d.display())]));
    assert!(file < name && name < folder, "{log}");
    at(&["fsync(", "/new/rustcut>"]);
    crate::media::tests::clear(&d);
}

/// Somebody exports a clip from another program again, under the same name.
#[test]
fn a_file_that_is_written_over_is_read_anew() {
    use crate::audio::{Bank, Heard};
    use crate::media::tests::make;
    use crate::media::{camera_way, probe};
    use crate::model::{Clip, Kind, Part};
    use crate::render::{Gpu, Renderer};
    use crate::ui::Editor;
    let d = dir("over");
    let film = |colour: &str, hz: u32, secs: u32, size: &str, to: &str| {
        let (v, a) = (format!("color={colour}:s={size}:r=30:d={secs}"), format!("sine={hz}:r=48000:d={secs}"));
        let to = d.join(to);
        make(&["-f", "lavfi", "-i", &v, "-f", "lavfi", "-i", &a, "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"], &to);
        to
    };
    let path = film("blue", 440, 4, "320x180", "a.mp4");
    let other = film("red", 880, 2, "640x360", "b.mp4");

    let gpu = Gpu::headless().unwrap();
    let mut ed = Editor::new(Default::default(), Renderer::new(gpu.clone()));
    ed.renderer.pool.keep = 1 << 26;
    let mut m = probe(&path).unwrap();
    (m.id, m.name) = (1, "My intro".into());
    m.parts.push(Part { name: "good".into(), from: 0.5, to: 1.0 });
    let mut p = Project { media: vec![m], next_id: 9, ..Default::default() };
    p.tracks[0].clips.push(Clip::new(5, Kind::Media(1), 0, 120));
    ed.replace_project(p, None);
    ed.edit().w = 1280;
    ed.commit();
    ed.look_at_files();

    let wait = |ed: &mut Editor, until: &dyn Fn(&Editor) -> bool| {
        let start = std::time::Instant::now();
        while !until(ed) {
            assert!(start.elapsed().as_secs() < 60, "that never came");
            ed.take_news();
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let seen = |r: &mut Renderer, p: &Project| {
        r.draw(p, 30, (64, 36), true);
        r.grab(false).read(&r.gpu.clone()).unwrap()[..3].to_vec()
    };
    let heard = |bank: &Bank, p: &Project| {
        let pcm = bank.sound(p, &p.media[0], &p.tracks[0].clips[0], true).unwrap();
        let all = pcm.samples();
        (all.len(), all[24000..48000].windows(2).filter(|w| w[0][0] < 0.0 && w[1][0] >= 0.0).count())
    };
    let blue = seen(&mut ed.renderer, &ed.p.clone());
    let low = heard(&ed.bank, &ed.p);
    let way = camera_way(&ed.p.media[0], true).unwrap();
    assert!(blue[2] > 200 && blue[0] < 60 && (430..450).contains(&(low.1 * 2)), "{blue:?} {low:?}");
    let export = ed.bank.fork();

    // the other program has only begun
    std::fs::write(&path, b"not yet").unwrap();
    for _ in 0..3 {
        ed.look_at_files();
        std::thread::sleep(Duration::from_millis(300));
        ed.take_news();
    }
    assert!((ed.p.media[0].dur - 4.0).abs() < 0.1 && ed.toasts.is_empty() && ed.editions.is_empty(), "nobody is told about half a file");

    std::fs::copy(&other, &path).unwrap();
    ed.look_at_files();
    assert!(ed.editions.is_empty(), "it may still be written");
    ed.look_at_files();
    wait(&mut ed, &|ed| !ed.editions.is_empty());
    let m = &ed.p.media[0];
    assert!((m.dur - 2.0).abs() < 0.1 && (m.w, m.h) == (640, 360), "{m:?}");
    assert_eq!((m.id, m.name.as_str(), m.parts.len()), (1, "My intro", 1));
    assert_eq!(ed.p.tracks[0].clips[0].len, 120, "the clip stays as it is");
    assert_eq!(ed.toasts.len(), 1, "that the clip goes on after the end");

    // the same as in a window that never saw the old one
    let p = ed.p.clone();
    let (red, new) = (seen(&mut ed.renderer, &p), seen(&mut Renderer::new(gpu), &p));
    assert!(red == new && red[0] > 200 && red[2] < 60, "{red:?} {new:?}");
    let high = heard(&ed.bank, &p);
    assert_eq!(high, heard(&Bank::default(), &p));
    assert!((860..900).contains(&(high.1 * 2)) && high.0 < low.0, "{high:?}");
    assert!(!Arc::ptr_eq(&way, &camera_way(&p.media[0], true).unwrap()));
    assert!(export.peek(&p.media[0], Heard::plain()).is_some_and(|s| s.samples().len() == low.0), "an export keeps what it has");
    ed.undo();
    assert!((ed.p.media[0].dur - 2.0).abs() < 0.1 && ed.p.w == 1920 && !ed.can_undo(), "it is no step, and every step has the new one");
    ed.look_at_files();
    ed.look_at_files();
    assert_eq!(ed.editions.values().sum::<usize>(), 1, "once is enough");
    crate::media::tests::clear(&d);
}
