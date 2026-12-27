use super::*;
use crate::media::tests::{clear, dir, make};
use crate::render::{Gpu, Renderer};
use std::time::{Duration, Instant};

fn editor(folder: &Path) -> Editor {
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    let mut p = Project::default();
    p.tracks[0].clips = vec![Clip::new(1, Kind::Adjust, 0, 300)];
    p.next_id = 2;
    ed.replace_project(p, Some(folder.join("p.rustcut")));
    ed
}
fn copied(ed: &mut Editor, what: impl Fn() -> Copied + Send + Sync + 'static) {
    ed.look = Arc::new(what);
}
fn wait(ed: &mut Editor, done: impl Fn(&Editor) -> bool) {
    let start = Instant::now();
    while !done(ed) {
        assert!(start.elapsed() < Duration::from_secs(60), "{:?}", ed.toasts);
        std::thread::sleep(Duration::from_millis(5));
        ed.tick();
        ed.settle();
    }
}
fn picture(rgba: &[[u8; 4]], width: usize) -> ImageData<'static> {
    ImageData { width, height: rgba.len() / width, bytes: rgba.concat().into() }
}
fn half() -> ImageData<'static> {
    picture(&[[255, 0, 0, 255], [0, 200, 40, 128], [9, 8, 7, 1], [1, 2, 3, 0]], 2)
}
fn pixels(path: &Path) -> Vec<u8> {
    image::ImageReader::open(path).unwrap().decode().unwrap().into_rgba8().into_raw()
}
fn files(folder: &Path) -> usize {
    std::fs::read_dir(folder.join("Pasted")).map_or(0, |d| d.count())
}
fn says(ed: &Editor, text: &str) -> bool {
    ed.toasts.iter().any(|t| t.0.contains(text))
}

#[test]
fn a_picture_becomes_a_file_and_a_clip() {
    let d = dir("pastepicture");
    let mut ed = editor(&d);
    copied(&mut ed, || Copied::Picture(half()));
    ed.seek(40);
    let before = ed.p.clone();
    ed.act(Action::Paste);
    // the playhead goes on while the picture is written
    ed.seek(90);
    wait(&mut ed, |ed| ed.p.media.len() == 1);
    let (id, m) = (*ed.sel.first().unwrap(), ed.p.media[0].clone());
    let (t, i) = ed.p.find(id).unwrap();
    assert_eq!((t, ed.p.tracks[t].clips[i].start, ed.sel.len()), (ed.p.tracks.len() - 1, 40, 1));
    assert_eq!(ed.p.tracks[0], before.tracks[0], "what was there stays as it was");
    assert_eq!((m.w, m.h, m.still, m.path.parent()), (2, 2, true, Some(d.join("Pasted").as_path())));
    assert_eq!(pixels(&m.path), &half().bytes[..]);
    ed.undo();
    assert!(*ed.p == *before && !ed.can_undo());

    // the second one takes no file away
    let first = write(&half(), &d.join("Pasted")).unwrap();
    let second = write(&picture(&[[5; 4]], 1), &d.join("Pasted")).unwrap();
    assert!(first != second && files(&d) == 3 && pixels(&first) == &half().bytes[..] && pixels(&second) == [5; 4]);
    drop(ed);
    clear(&d);
}

#[test]
fn a_picture_stays_out_of_the_next_project() {
    let d = dir("pastelate");
    let mut ed = editor(&d);
    copied(&mut ed, || Copied::Picture(half()));
    // while the clipboard is read, and while the file is written
    ed.act(Action::Paste);
    ed.put_copied(Copied::Picture(half()), 0);
    let next = Project { next_id: 7, ..Default::default() };
    ed.replace_project(next.clone(), None);
    let end = Instant::now() + Duration::from_secs(1);
    wait(&mut ed, |_| Instant::now() > end);
    assert_eq!((&*ed.p, ed.importing), (&next, 0));
    assert!(says(&ed, "other project"));
    drop(ed);
    clear(&d);
}

#[test]
fn it_says_when_the_picture_can_not_be_written() {
    let d = dir("pastefull");
    let mut ed = editor(&d);
    std::fs::write(d.join("Pasted"), "a file, and no folder").unwrap();
    let before = ed.p.clone();
    ed.put_copied(Copied::Picture(half()), 0);
    wait(&mut ed, |ed| ed.importing == 0);
    assert!(says(&ed, "Could not write to") && ed.p == before, "{:?}", ed.toasts);
    #[cfg(target_os = "linux")]
    {
        // every write to it says that the disk is full
        std::fs::remove_file(d.join("Pasted")).unwrap();
        let e = encode(&half(), &mut std::fs::File::options().write(true).open("/dev/full").unwrap()).unwrap_err();
        assert_eq!(plain(&e), "the disk is full");
    }
    drop(ed);
    clear(&d);
}

#[test]
fn what_was_copied_last_wins() {
    let d = dir("pasteorder");
    let mut ed = editor(&d);
    let clips = |ed: &Editor| ed.p.tracks.iter().map(|t| t.clips.len()).sum::<usize>();
    ed.sel = [1].into();
    ed.act(Action::Copy);
    ed.put_copied(Copied::Own, 300);
    assert_eq!((clips(&ed), ed.p.media.len()), (2, 0));
    // those stay copied here, and something else came after them
    ed.put_copied(Copied::Picture(half()), 0);
    wait(&mut ed, |ed| ed.p.media.len() == 1);
    assert_eq!(clips(&ed), 3);
    ed.put_copied(Copied::Text("Hello\r\nyou\n".into()), 60);
    let c = ed.p.clip(*ed.sel.first().unwrap()).unwrap();
    assert_eq!((c.words(), c.start, clips(&ed)), (Some("Hello\nyou"), 60, 4));
    ed.settle();

    // keyframes are copied by their panel, a text after them is a text all the same
    ed.sel = [1].into();
    ed.edit().clip_mut(1).unwrap().anim(Param::Opacity).keys.push(Key { t: 5, v: 0.5, ease: Ease::Linear });
    ed.settle();
    ed.keys.clipboard = crate::ui::keyframes::ops::copy(&ed.p, &[1], &[(1, Param::Opacity.into(), 5)].into());
    let keys = |ed: &Editor| ed.p.clip(1).unwrap().anim_at(Param::Opacity).unwrap().keys.len();
    ed.put_copied(Copied::Text("a".into()), 0);
    assert_eq!((clips(&ed), keys(&ed)), (5, 1));
    ed.settle();
    (ed.sel, _) = ([1].into(), ed.seek(50));
    ed.put_copied(Copied::Own, 50);
    assert_eq!((clips(&ed), keys(&ed)), (5, 2));
    ed.settle();

    let before = ed.p.clone();
    ed.put_copied(Copied::Theirs, 0);
    ed.put_copied(Copied::Text("a".repeat(LETTERS + 1)), 0);
    ed.put_copied(Copied::Far("nas".into()), 0);
    assert!(ed.p == before && says(&ed, "another rustcut window") && says(&ed, "too long") && says(&ed, "computer nas"));
    drop(ed);
    clear(&d);
}

#[test]
fn files_line_up_from_the_playhead() {
    let d = dir("pastefiles");
    let colour = |name: &str| make(&["-f", "lavfi", "-i", "color=red:s=64x36", "-frames:v", "1"], &d.join(name));
    ["b.png", "a.png"].iter().for_each(|n| _ = colour(n));
    let mut ed = editor(&d);
    // the second one begins where the main track has ended
    let len = (5.0 * ed.p.fps.f64()) as i64;
    let at = 300 - len;
    ed.seek(at);
    let all = ["b.png", "a.png"].map(|n| d.join(n)).to_vec();
    copied(&mut ed, move || Copied::Files(all.clone()));
    let before = ed.p.clone();
    ed.act(Action::Paste);
    wait(&mut ed, |ed| ed.p.media.len() == 2 && ed.importing == 0);
    let t = ed.p.tracks.last().unwrap();
    let shown: Vec<_> = t.clips.iter().map(|c| (ed.p.called(c), c.start)).collect();
    assert_eq!(shown, [("b.png".into(), at), ("a.png".into(), at + len)]);
    assert_eq!(ed.sel.len(), 2);
    ed.undo();
    assert!(*ed.p == *before);
    drop(ed);
    clear(&d);
}

#[test]
fn a_menu_knows_that_there_is_something() {
    let d = dir("pastemenu");
    let mut ed = editor(&d);
    assert!(!ed.can(Action::Paste));
    copied(&mut ed, || Copied::Text("a".into()));
    let ctx = ed.ctx.clone();
    let start = Instant::now();
    let mut drawn = 0;
    // a menu that is open asks once, one that is opened later asks again
    while !ed.elsewhere.is.load(Relaxed) {
        assert!(start.elapsed() < Duration::from_secs(20));
        ctx.run_ui(Default::default(), |_| ()).textures_delta.clear();
        ctx.run_ui(Default::default(), |_| _ = ed.can(Action::Paste)).textures_delta.clear();
        std::thread::sleep(Duration::from_millis(5));
        drawn += 1;
    }
    assert!(ed.can(Action::Paste), "after {drawn}");
    drop(ed);
    clear(&d);
}

#[test]
fn what_the_clipboard_means() {
    use arboard::Error::{ContentNotAvailable, ConversionFailure};
    let d = dir("pastemeans");
    let file = d.join("my film 1%.png");
    std::fs::write(&file, "x").unwrap();
    let name = |c: Copied| match c {
        Copied::Nothing => "nothing".to_string(),
        Copied::Own => "own".into(),
        Copied::Theirs => "theirs".into(),
        Copied::Files(f) => format!("{} files {}", f.len(), f[0].file_name().unwrap().display()),
        Copied::Far(name) => format!("far {name}"),
        Copied::Text(t) => format!("text {t}"),
        Copied::Picture(p) => format!("picture {:?}", &p.bytes[..4]),
        Copied::Broken => "broken".into(),
    };
    let with = |text: &str| name(choose(vec![], text.into(), || Ok(half())));
    let without = |text: &str| name(choose(vec![], text.into(), || Err(ContentNotAvailable)));
    assert_eq!(without(&mark()), "own");
    assert_eq!(without(&format!("{MARK}0")), "theirs");
    assert_eq!(
        (without(""), without("Hi  "), without("https://a.b/c.png")),
        ("nothing".into(), "text Hi  ".into(), "text https://a.b/c.png".into())
    );

    // a browser with a copied picture, and a table with some cells
    let red = "picture [255, 0, 0, 255]";
    for address in ["", " \n", "https://a.b/c.png", "data:image/png;base64,AAAA", "file:///no/such/file.png"] {
        assert_eq!(with(address), red, "{address}");
    }
    assert_eq!((with("1\t2\n3\t4"), with("Hello")), ("text 1\t2\n3\t4".into(), "text Hello".into()));
    let clear_one = || Ok(picture(&[[7, 8, 9, 0]; 4], 2));
    assert_eq!(name(choose(vec![], String::new(), clear_one)), "picture [7, 8, 9, 255]");
    assert_eq!(name(choose(vec![], String::new(), || Err(ConversionFailure))), "broken");

    // files go before the names of them that stand beside them
    let both = vec![file.clone(), d.join("b.mp4")];
    assert_eq!(name(choose(both, "names".into(), || panic!("nobody needs it"))), "2 files my film 1%.png");
    assert_eq!(name(choose(vec!["nas/films/a.mp4".into()], "a".into(), || Err(ContentNotAvailable))), "text a");
    let path = file.to_str().unwrap();
    let slashes = path.replace('\\', "/").replace(' ', "%20").replace("1%", "1%25");
    let address = format!("file://{}{slashes}", if cfg!(windows) { "/" } else { "" });
    for text in [path.to_string(), format!("\"{path}\""), format!("'{path}'\n"), address] {
        assert_eq!(with(&text), "1 files my film 1%.png", "{text}");
    }
    // a folder, a relative path, two lines and what is not there are texts
    for text in [d.to_str().unwrap(), "my film 1%.png", &format!("{path}\n{path}"), "/no/such/file"] {
        assert_eq!(without(text), format!("text {text}"));
    }
    for far in [r"\\paste-one\films\a.mp4", "file://paste-one/films/a%20b.mp4", r"\\?\UNC\paste-one\films\a.mp4"] {
        assert_eq!(without(far), "far paste-one", "{far}");
    }
    for joke in [r"\\o/ hooray", r"\\.\pipe\a", r"\\"] {
        assert_eq!(without(joke), format!("text {joke}"));
    }
    clear(&d);
}

/// Only on the machines at GitHub, nobody wants to lose what they have copied to a test.
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn the_clipboard_of_this_system() {
    if std::env::var_os("CI").is_none() {
        return;
    }
    let d = dir("pastesystem");
    let mut board = arboard::Clipboard::new().unwrap();
    board.set_text("Hello").unwrap();
    assert!(matches!(look(), Copied::Text(t) if t == "Hello"));
    assert_eq!(text().as_deref(), Some("Hello"));
    board.set_image(half()).unwrap();
    let Copied::Picture(p) = look() else { panic!("no picture") };
    assert_eq!((p.width, p.height), (2, 2));
    let alpha: Vec<u8> = p.bytes.chunks_exact(4).map(|c| c[3]).collect();
    assert!(alpha.iter().zip([255u8, 128, 1, 0]).all(|(a, b)| a.abs_diff(b) <= 2), "{alpha:?}");
    std::fs::write(d.join("my film.mp4"), "x").unwrap();
    board.set().file_list(&[d.join("my film.mp4")]).unwrap();
    assert!(matches!(look(), Copied::Files(f) if f.len() == 1 && f[0].is_file()));
    clear(&d);
}
