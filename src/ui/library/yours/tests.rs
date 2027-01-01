use super::*;
use crate::media::probe;
use crate::media::tests::{clear, dir, make};
use crate::render::{Gpu, Renderer};

fn wish(from: &Path) -> Wish {
    Wish { from: from.into(), like: None }
}
fn png(to: &Path, color: &str, size: &str) {
    make(&["-f", "lavfi", "-i", &format!("color={color}:s={size}"), "-frames:v", "1"], to);
}
fn sine(to: &Path, secs: u32) {
    make(&["-f", "lavfi", "-i", &format!("sine=440:d={secs}")], to);
}
fn until(ed: &mut Editor, done: impl Fn(&Editor) -> bool) {
    let begin = Instant::now();
    while !done(ed) {
        assert!(begin.elapsed().as_secs() < 30, "{:?}", ed.toasts.iter().map(|t| &t.0).collect::<Vec<_>>());
        std::thread::sleep(Duration::from_millis(5));
        ed.tick();
    }
}

#[test]
fn a_copy_is_kept_once_and_the_original_can_go() {
    let d = dir("yours");
    let (home, bank) = (d.join("home"), Bank::default());
    let logo = d.join("Мой логотип №1.png");
    png(&logo, "red", "64x32");
    std::fs::copy(&logo, d.join("same.png")).unwrap();
    let (k, new) = keep(&wish(&logo), &home, &bank).unwrap();
    assert!(new && k.media.path == home.join("stickers/Мой логотип №1.png"), "{:?}", k.media.path);
    assert_eq!((k.media.name.as_str(), k.size), ("Мой логотип №1", std::fs::metadata(&logo).unwrap().len()));
    let (again, new) = keep(&wish(&d.join("same.png")), &home, &bank).unwrap();
    assert!(!new && again == k, "the same content is one entry");
    // another picture under the same name
    std::fs::create_dir(d.join("b")).unwrap();
    let other = d.join("b/Мой логотип №1.png");
    png(&other, "blue", "64x32");
    let (other, new) = keep(&wish(&other), &home, &bank).unwrap();
    assert!(new && other.media.path == home.join("stickers/Мой логотип №1 2.png"));
    std::fs::remove_file(&logo).unwrap();
    assert_eq!(all(&home), [other.clone(), k.clone()], "the newest first");

    edit(&k, &home, |k| k.media.name = "AC/DC: live? <1>".into()).unwrap();
    let k = all(&home).remove(1);
    let m = bring(&k, &d.join("project")).unwrap();
    assert_eq!((m.name.as_str(), m.path), ("AC/DC: live? <1>", d.join("project/AC_DC_ live_ _1_.png")));
    remove(&k, &home).unwrap();
    assert!(!k.media.path.exists() && probe(&d.join("project/AC_DC_ live_ _1_.png")).is_ok());
    assert_eq!(all(&home), [other]);
    clear(&d);
}

#[test]
fn an_intro_is_kept_and_fills_the_picture() {
    let d = dir("yours-film");
    make(&["-f", "lavfi", "-i", "testsrc=s=64x64:d=1,format=yuv420p"], &d.join("intro.mp4"));
    let (k, new) = keep(&wish(&d.join("intro.mp4")), &d.join("home"), &Bank::default()).unwrap();
    assert!(new && k.kind() == "Video" && k.media.path.is_file());
    assert!(covers(&k.media, &Project::default()) && !covers(&Media { alpha: true, ..k.media.clone() }, &Project::default()));
    clear(&d);
}

#[test]
fn names_are_ones_for_every_system() {
    let long = "я".repeat(300);
    assert_eq!(["a/b", "con", "...", " x. ", "Ёж 🦔", ""].map(safe), ["a_b", "_con", "_", "x", "Ёж 🦔", "_"]);
    assert_eq!(safe(&long).chars().count(), NAME);
}

#[test]
fn long_sounds_are_music_and_know_their_author() {
    let d = dir("yours-sound");
    let (home, bank) = (d.join("home"), Bank::default());
    sine(&d.join("song.wav"), 31);
    sine(&d.join("pop.wav"), 1);
    let (song, _) = keep(&wish(&d.join("song.wav")), &home, &bank).unwrap();
    let credit = Credit { id: 7, name: "Pop".into(), by: "Ann".into(), licence: Licence::By, version: "4.0".into(), ..Default::default() };
    let like = Media { name: "Pop".into(), credit: Some(credit.clone()), ..Default::default() };
    let (pop, _) = keep(&Wish { from: d.join("pop.wav"), like: Some(like) }, &home, &bank).unwrap();
    assert_eq!((song.music, pop.music, song.bars.len()), (true, false, crate::freesound::BARS));
    assert!(song.bars.iter().all(|b| *b > 10), "{:?}", song.bars);
    assert_eq!(bring(&pop, &d.join("p")).unwrap().credit, Some(credit));
    edit(&song, &home, |k| k.music = false).unwrap();
    assert!(all(&home).iter().all(|k| !k.music));
    clear(&d);
}

#[test]
fn what_is_refused_says_why_and_leaves_nothing() {
    let d = dir("yours-bad");
    let (home, bank) = (d.join("home"), Bank::default());
    std::fs::write(d.join("bad.png"), "no picture").unwrap();
    std::fs::write(d.join("empty.wav"), "").unwrap();
    for name in ["bad.png", "empty.wav", "gone.png"] {
        let e = keep(&wish(&d.join(name)), &home, &bank).unwrap_err();
        assert!(e.starts_with(name.split('.').next().unwrap()) && e.len() > name.len() + 5, "{e}");
    }
    assert!(!home.exists());

    // where the folder should be is a file, as good as a disk that takes nothing
    png(&d.join("a.png"), "red", "16x16");
    std::fs::write(&home, "").unwrap();
    assert!(keep(&wish(&d.join("a.png")), &home, &bank).unwrap_err().starts_with("a: "));
    std::fs::remove_file(&home).unwrap();
    // the list can not be written: the copy goes again
    std::fs::create_dir_all(home.join("yours.json")).unwrap();
    assert!(keep(&wish(&d.join("a.png")), &home, &bank).is_err());
    assert_eq!(std::fs::read_dir(home.join("stickers")).unwrap().count(), 0);
    std::fs::remove_dir(home.join("yours.json")).unwrap();
    // one that nobody can read is put aside
    std::fs::write(home.join("yours.json"), "{").unwrap();
    assert!(keep(&wish(&d.join("a.png")), &home, &bank).unwrap().1);
    assert!(home.join("yours.damaged").is_file());
    clear(&d);
}

#[test]
#[cfg(unix)]
fn a_folder_that_takes_nothing_says_so() {
    let d = dir("yours-full");
    png(&d.join("a.png"), "red", "16x16");
    use std::os::unix::fs::PermissionsExt;
    let home = d.join("home");
    std::fs::create_dir_all(home.join("stickers")).unwrap();
    std::fs::set_permissions(home.join("stickers"), PermissionsExt::from_mode(0o555)).unwrap();
    // root may write everywhere
    if File::create(home.join("stickers/try")).is_err() {
        let e = keep(&wish(&d.join("a.png")), &home, &Bank::default()).unwrap_err();
        assert_eq!(e, "a: this folder can't be written to");
    }
    std::fs::set_permissions(home.join("stickers"), PermissionsExt::from_mode(0o755)).unwrap();
    assert!(all(&home).is_empty());
    clear(&d);
}

#[test]
fn from_one_project_into_the_next_and_removed_while_used() {
    let d = dir("yours-video");
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    ed.settings = Default::default();
    // numbers of this test only, all tests share one folder with everything of one's own
    png(&d.join("Arrow.png"), "0x123457", "62x34");
    png(&d.join("Frame.png"), "0x123458", "1920x1080");
    let mut p = Project::default();
    for (id, name) in [(1, "Arrow.png"), (2, "Frame.png")] {
        p.media.push(Media { id, ..probe(&d.join(name)).unwrap() });
    }
    p.next_id = 3;
    let (kind, c) = p.clip_from(1, 0).unwrap();
    p.place(kind, c);
    ed.replace_project(p, Some(d.join("first.rustcut")));
    ed.sel = ed.p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
    assert!(can_keep(&ed));
    keep_clips(&mut ed);
    keep_files(&mut ed, &[2].into());
    let mine = |ed: &Editor, name: &str| ed.packs.yours.all.iter().find(|k| k.media.name == name).cloned();
    let begin = Instant::now();
    while mine(&ed, "Arrow").is_none() || mine(&ed, "Frame").is_none() {
        assert!(begin.elapsed().as_secs() < 30);
        std::thread::sleep(Duration::from_millis(5));
        ed.tick();
        list(&mut ed);
    }

    std::fs::create_dir(d.join("two")).unwrap();
    ed.replace_project(Project::default(), Some(d.join("two/second.rustcut")));
    for (name, scale) in [("Arrow", STICKER), ("Frame", 1.0)] {
        let k = mine(&ed, name).unwrap();
        put(&mut ed, &k, None);
        until(&mut ed, |ed| ed.p.media.iter().any(|m| m.name == name));
        ed.settle();
        let m = ed.p.media.iter().find(|m| m.name == name).unwrap().clone();
        assert_eq!(m.path, d.join("two/Stickers").join(format!("{name}.png")));
        let c = ed.p.tracks.iter().flat_map(|t| &t.clips).find(|c| c.media() == Some(m.id)).unwrap();
        assert_eq!(c.get(Param::Scale, 0.0), scale, "{name}");
        remove(&k, &home()).unwrap();
        assert!(probe(&m.path).is_ok() && !k.media.path.exists());
    }
    let plan = crate::collect::plan(&ed.p);
    assert!(plan.files.len() == 2 && plan.missing.is_empty(), "{plan:?}");
    clear(&d);
}
