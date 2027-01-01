use super::*;
use crate::media::tests::{clear, dir};
use crate::render::{Gpu, Renderer};
use crate::update::tests::url;

/// what the website of packs/ would have, made as the repository does
#[cfg(unix)]
fn site(d: &Path) -> Shop {
    let out = std::process::Command::new("python3").args(["-I", "packs/check.py", "packs", "--to"]).arg(d.join("site")).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
    Shop::at(format!("{}/", url(&d.canonicalize().unwrap().join("site"))))
}

fn until(ed: &mut Editor, done: impl Fn(&Editor) -> bool) {
    let begin = Instant::now();
    while !done(ed) {
        assert!(begin.elapsed().as_secs() < 60);
        std::thread::sleep(Duration::from_millis(5));
        ed.tick();
    }
}

#[test]
#[cfg(unix)]
fn the_check_of_the_repository_checks() {
    let out = std::process::Command::new("python3").args(["-I", "packs/check.py", "--test"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

/// Every one of ours is taken, stands where its kind stands, works, and is gone again.
#[test]
#[cfg(unix)]
fn all_starter_packs_can_be_taken_and_removed() {
    let d = dir("packs");
    let (shop, home, gpu) = (site(&d), d.join("presets"), Gpu::headless().unwrap());
    let list = shop.list().unwrap();
    let written: usize = std::fs::read_dir("packs/packs")
        .unwrap()
        .map(|p| serde_json::from_slice::<serde_json::Value>(&std::fs::read(p.unwrap().path().join("pack.json")).unwrap()).unwrap())
        .map(|v| v["items"].as_array().unwrap().len())
        .sum();
    assert_eq!(list.len(), written, "rustcut and check.py do not agree");
    for i in &list {
        let own = install(&shop, i, &home).unwrap_or_else(|e| panic!("{}: {e}", i.key()));
        let at = home.join(&own.file);
        assert!(at.is_file() && at.file_stem().unwrap() == i.name.as_str(), "{at:?}");
        assert!(i.kind == Kind::Sound || image(&shop.picture(i).unwrap()).is_some(), "{} has no picture", i.key());
        if i.kind.runs() {
            assert!(at.with_extension("png").is_file());
            crate::render::try_effect(&gpu, &std::fs::read_to_string(&at).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", i.key()));
        }
    }
    let mut all = owned(&home);
    assert_eq!(all.len(), list.len());
    // one that was deleted in its own place is not one's own any more
    let gone = all.iter().position(|o| o.item.kind == Kind::Sound).unwrap();
    std::fs::remove_file(home.join(&all.remove(gone).file)).unwrap();
    assert_eq!(owned(&home).len(), list.len() - 1);
    all.iter().for_each(|o| remove(o, &home).unwrap());
    assert!(owned(&home).is_empty());
    let left: Vec<_> = std::fs::read_dir(&home).unwrap().flatten().filter(|f| f.path().is_dir()).collect();
    assert!(left.iter().all(|f| std::fs::read_dir(f.path()).unwrap().count() == 0));
    clear(&d);
}

#[test]
#[cfg(unix)]
fn a_newer_version_takes_the_place_of_the_old_one() {
    let d = dir("packs-newer");
    let (shop, home) = (site(&d), d.join("presets"));
    let list = shop.list().unwrap();
    let new = list.iter().find(|i| i.name == "Night vision").unwrap();
    let first = install(&shop, new, &home).unwrap();
    let at = home.join(&first.file);
    let text = std::fs::read_to_string(&at).unwrap();
    std::fs::write(&at, text.replace("0.6);", "0.5);")).unwrap();
    let again = install(&shop, new, &home).unwrap();
    assert_eq!((again.file, std::fs::read_to_string(&at).unwrap()), (first.file, text));
    assert_eq!((owned(&home).len(), std::fs::read_dir(home.join("effects")).unwrap().count()), (1, 2), "the file and its picture");
    clear(&d);
}

#[test]
fn a_file_has_to_be_what_the_list_says() {
    let d = dir("packs-kinds");
    let home = d.join("presets");
    let file = |name: &str, text: &str| {
        std::fs::write(d.join(name), text).unwrap();
        d.join(name)
    };
    let effect = include_str!("../effect_files/effect.wgsl").replace("ID", "a-b").replace("NAME", "One");
    for (kind, from) in [
        (Kind::Transition, file("a.wgsl", &effect)),
        (Kind::Effect, file("b.wgsl", "fn draw() {}")),
        (Kind::Lut, file("a.cube", "hello")),
        (Kind::Text, file("a.json", "{}")),
        (Kind::Animation, file("b.json", "[]")),
        (Kind::Sticker, file("a.png", "no picture")),
        (Kind::Sound, file("a.ogg", "no sound")),
        (Kind::Template, file("a.rustcut-template", "no tar")),
    ] {
        assert!(take(kind, &from, &home).is_err(), "{kind:?}");
    }
    assert!(take(Kind::Effect, &file("a.wgsl", &effect), &home).is_ok());
    assert_eq!(["../../x", " a.b ", "Pop 2"].map(|n| file_name(n).unwrap()), ["______x", "a_b", "Pop 2"]);
    assert!(file_name("con").is_err());
    clear(&d);
}

#[test]
#[cfg(unix)]
fn a_sticker_and_a_sound_go_into_the_video_with_their_authors() {
    let d = dir("packs-video");
    let shop = site(&d);
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    ed.replace_project(Project::default(), Some(d.join("p.rustcut")));
    ed.packs.shop = Some(shop.clone());
    ed.load_packs();
    until(&mut ed, |ed| !ed.packs.waiting);
    let find = |ed: &Editor, name: &str| ed.packs.list.iter().find(|i| i.name == name).unwrap().clone();
    ed.seek(30);
    for (name, folder, file) in
        [("Ferris cool", "Stickers", "Ferris cool.png"), ("Ferris snips", "Stickers", "Ferris snips.png"), ("Pop", "Sounds", "Pop.ogg")]
    {
        let i = find(&ed, name);
        act(&mut ed, i, Do::Main);
        until(&mut ed, |ed| ed.p.media.iter().any(|m| m.name == name));
        ed.settle();
        let m = ed.p.media.iter().find(|m| m.name == name).unwrap().clone();
        assert_eq!(m.path, d.join(folder).join(file));
        assert!(m.credit.as_ref().is_some_and(|c| c.pack.ends_with(&file.to_lowercase().replace(' ', "-"))));
        let c = ed.p.tracks.iter().flat_map(|t| &t.clips).find(|c| c.media() == Some(m.id)).unwrap();
        assert_eq!(c.start, 30);
        assert!(m.audio || (c.get(Param::Scale, 0.0), c.len) == (yours::STICKER, 150));
    }
    assert!(ed.credits().is_empty(), "CC0 asks for nothing");
    // gone from the library, still in the project
    ed.packs.own = owned(&home());
    for name in ["Ferris cool", "Ferris snips", "Pop"] {
        let own = ed.packs.own.iter().find(|o| o.item.name == name).unwrap().clone();
        ed.forget_shared(&own);
        assert!(!home().join(own.file).exists());
    }
    assert!(ed.p.media.iter().all(|m| m.path.is_file()));

    // an effect waits for a yes, and nothing of it is here before
    let i = find(&ed, "Melt");
    act(&mut ed, i.clone(), Do::Main);
    assert!(ed.packs.ask == [i.clone()] && ed.packs.coming.is_empty() && !owned(&home()).iter().any(|o| o.item == i));
    clear(&d);
}

/// Pictures for the cards, and the title and the movement of our packs, in shots/packs/. Copy them to packs/packs/.
/// `cargo test cards_of_our_packs -- --ignored`
#[test]
#[ignore]
fn cards_of_our_packs() {
    use eframe::{egui::IconData, icon_data::IconDataExt};
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let to = Path::new("shots/packs");
    std::fs::create_dir_all(to).unwrap();
    let film = probe(Path::new("assets/example/film.mp4")).unwrap();
    let scene = |at: f64, next: f64| {
        let mut p = Project { w: 1920, h: 1080, next_id: 10, ..Default::default() };
        p.media.push(Media { id: 1, ..film.clone() });
        for (n, secs) in [at, next].into_iter().enumerate() {
            let c = Clip { src_in: secs, ..Clip::new(2 + n as Id, crate::model::Kind::Media(1), n as i64 * 60, 60) };
            p.tracks[0].clips.push(c);
        }
        p
    };
    let mut draw = |p: &Project, frame: i64, name: &str| {
        assert!(r.draw(p, frame, (480, 270), true));
        let i = IconData { rgba: r.grab(false).read(&gpu).unwrap(), width: 480, height: 270 };
        std::fs::write(to.join(format!("{name}.png")), i.to_png_bytes().unwrap()).unwrap();
    };
    draw(&scene(3.0, 9.0), 20, "plain");
    draw(&scene(3.0, 9.0), 80, "plain-next");
    for pack in ["camera-views", "two-transitions"] {
        for f in std::fs::read_dir(Path::new("packs/packs").join(pack))
            .unwrap()
            .flatten()
            .map(|f| f.path())
            .filter(|f| effect_files::is_effect(f))
        {
            let text = std::fs::read_to_string(&f).unwrap();
            effect_file_tried(&text, Some(&f), Ok(()));
            let mut p = scene(3.0, 9.0);
            let name = f.file_stem().unwrap().to_string_lossy();
            match read_effect(&text).unwrap() {
                Made::Effect(k) => {
                    p.clip_mut(2).unwrap().add_effect(EffectKind::find(k.key).unwrap());
                    draw(&p, 20, &name);
                }
                Made::Turn(k) => {
                    p.clip_mut(3).unwrap().trans = Some(Trans { sits: Sits::After, ..Trans::new(k.look.key, 60) });
                    for (n, f) in [("", 27), ("-first", 0), ("-last", 59), ("-early", 14), ("-late", 44)] {
                        draw(&p, 60 + f, &format!("{name}{n}"));
                    }
                }
            }
        }
    }
    for f in ["evening-sea", "old-postcard", "silver"] {
        let mut p = scene(3.0, 9.0);
        let cube = Cube::load(&Path::new("packs/packs/evening-looks").join(format!("{f}.cube"))).unwrap();
        p.clip_mut(2).unwrap().effects.push(luts::effect(f, cube.into()));
        draw(&p, 20, f);
    }
    let mut p = scene(3.0, 9.0);
    let mut warm = TextStyle { text: "Evening".into(), size: 230.0, bold: true, color: [255, 232, 160, 255], ..Default::default() };
    warm.dress.fill = Fill::Gradient { to: [255, 116, 82, 255], angle: 90.0 };
    (warm.outline, warm.outline_color, warm.shadow) = (7.0, [70, 22, 46, 255], 14.0);
    p.place_on_top(Clip::new(5, crate::model::Kind::Text(warm), 0, 60));
    draw(&p, 20, "evening-title");
    std::fs::write(to.join("evening-title.json"), saved::Saved::text(&TextLook(p.look_of(5).unwrap())).unwrap()).unwrap();
    let c = p.clip_mut(2).unwrap();
    for (t, scale, x) in [(0, 1.06, -0.012), (59, 1.2, 0.012)] {
        for (what, v) in [(Param::Scale, scale), (Param::X, x)] {
            c.anim(what).keys.push(Key { t, v, ease: Ease::Linear });
        }
    }
    std::fs::write(to.join("slow-drift.json"), saved::Saved::text(&p.moves_of(2).unwrap()).unwrap()).unwrap();
    p.tracks.retain(|t| t.clips.iter().all(|c| c.id != 5));
    draw(&p, 59, "slow-drift");
}
