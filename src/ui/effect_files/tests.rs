use super::*;
use crate::media::tests::{clear, dir};

fn find(path: &Path) -> Option<EffectFile> {
    effect_files().into_iter().find(|f| f.path.as_deref() == Some(path))
}

#[test]
fn what_an_editor_saves_is_seen() {
    let d = dir("effect-files");
    let mut w = Watch { exe: PathBuf::new(), dir: d.clone(), backend: String::new(), seen: BTreeMap::new(), known: BTreeMap::new() };
    let mut asked = vec![];
    let mut round = |w: &mut Watch| {
        asked.clear();
        w.round(|_, text, again| {
            if text.contains("//! by: me") {
                asked.push((text.len(), again));
            }
            Some(if text.contains("broken") { Err("Line 9: no".into()) } else { Ok(()) })
        });
        asked.clone()
    };
    let path = begin(&d, false).unwrap();
    let text = std::fs::read_to_string(&path).unwrap().replace("//! words", "//! by: me\n//! words");
    std::fs::write(&path, &text).unwrap();
    assert_eq!((round(&mut w), round(&mut w)), (vec![(text.len(), false)], vec![]));
    let first = find(&path).unwrap();
    assert!(first.name == "My effect" && EffectKind::find(&first.key).is_some() && EffectKind::every().any(|k| k.key == first.key));

    std::fs::write(&path, "").unwrap();
    assert_eq!(round(&mut w), []);
    std::fs::write(&path, text.clone() + "\n// broken").unwrap();
    assert_eq!(round(&mut w), [(text.len() + 10, true)]);
    let now = find(&path).unwrap();
    assert!(now.wrong.as_deref() == Some("Line 9: no") && now.made.is_some());

    // a second one gets another name and another id
    std::thread::sleep(Duration::from_millis(2));
    let other = begin(&d, false).unwrap();
    assert_eq!(other.file_name().unwrap(), "My effect 2.wgsl");
    round(&mut w);
    let second = find(&other).unwrap();
    assert!(second.made.is_some() && second.key != first.key && second.name == "My effect 2");

    std::fs::write(d.join("large.wgsl"), "x".repeat(200_000)).unwrap();
    std::fs::write(d.join("odd.wgsl"), [0xff, 0xfe, 0]).unwrap();
    std::fs::remove_file(&path).unwrap();
    round(&mut w);
    assert!(find(&path).is_none() && EffectKind::find(&first.key).is_some());
    assert!(find(&d.join("large.wgsl")).unwrap().wrong.unwrap().contains("64 KB"));
    assert!(find(&d.join("odd.wgsl")).unwrap().wrong.unwrap().contains("no text"));
    clear(&d);
}

/// The two that `New effect` writes, and those in the documentation.
#[test]
fn every_example_works() {
    let gpu = Gpu::headless().unwrap();
    let docs = include_str!("../../../docs/EFFECTS.md");
    let blocks = docs.split("```wgsl\n").skip(1).map(|b| b.split("```").next().unwrap().to_string());
    let new = [include_str!("effect.wgsl"), include_str!("transition.wgsl")].map(|t| t.replace("ID", "new").replace("NAME", "New"));
    let all: Vec<_> = blocks.filter(|b| b.starts_with("//! rustcut")).chain(new).collect();
    assert!(all.len() >= 4, "{}", all.len());
    for text in all {
        crate::render::try_effect(&gpu, &text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    }
}

#[test]
#[cfg(unix)]
fn a_try_that_dies_is_a_sentence_and_is_not_repeated() {
    let d = dir("effect-dies");
    let program = d.join("dies.sh");
    std::fs::write(&program, "#!/bin/sh\necho once >> \"$0.count\"\nkill -SEGV $$\n").unwrap();
    std::fs::set_permissions(&program, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let backend = d.display().to_string();
    let mut w = Watch { exe: program.clone(), dir: d.clone(), backend, seen: BTreeMap::new(), known: BTreeMap::new() };
    let count = || std::fs::read_to_string(d.join("dies.sh.count")).unwrap().lines().count();
    for _ in 0..3 {
        assert!(w.tried("some text", false).unwrap().unwrap_err().contains("driver"));
    }
    assert_eq!(count(), 1);
    // saved again
    assert!(w.tried("some text", true).unwrap().is_err());
    assert_eq!(count(), 2);
    // that it could not be started says nothing about the text
    w.exe = d.join("not there");
    assert!(w.tried("another text", false).is_none());
    w.exe = program;
    assert!(w.tried("another text", false).unwrap().is_err());
    clear(&d);
}

/// Another program holds a file for a moment, or it is on a disk that sleeps.
#[test]
#[cfg(unix)]
fn a_file_that_can_not_be_read_is_read_later() {
    let d = dir("effect-later");
    let mut w = Watch { exe: PathBuf::new(), dir: d.clone(), backend: String::new(), seen: BTreeMap::new(), known: BTreeMap::new() };
    // a link to nothing yet has no time and size, one to a folder can not be read, not even by root
    let path = begin(&d, false).unwrap();
    let text = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let real = d.join("real");
    std::fs::create_dir(&real).unwrap();
    std::os::unix::fs::symlink(&real, &path).unwrap();
    let round = |w: &mut Watch, end: Option<Result<(), String>>| w.round(|_, _, _| end.clone());
    round(&mut w, Some(Ok(())));
    assert_eq!(find(&path).unwrap().wrong.as_deref(), Some("The file can not be read. Maybe another program has it open"));
    let changes = |w: &mut Watch| w.seen[&path].is_none();
    assert!(changes(&mut w), "it is looked at again though its time and size stay");
    std::fs::remove_dir(&real).unwrap();
    std::fs::write(&real, text).unwrap();
    round(&mut w, None);
    assert!(find(&path).unwrap().wrong.unwrap().contains("keeps trying"));
    round(&mut w, Some(Ok(())));
    let f = find(&path).unwrap();
    assert!(f.made.is_some() && f.wrong.is_none(), "{:?}", f.wrong);
    clear(&d);
}

#[test]
fn files_of_others_are_copied_with_their_picture() {
    let d = dir("effect-keep");
    let (from, to) = (d.join("from"), d.join("to"));
    let file = begin(&from, true).unwrap();
    std::fs::write(file.with_extension("png"), "picture").unwrap();
    assert_eq!(keep(&file, &to).unwrap(), "My transition");
    assert_eq!(keep(&file, &to).unwrap(), "My transition");
    assert_eq!(std::fs::read(to.join("My transition.png")).unwrap(), b"picture");
    std::fs::write(&file, std::fs::read_to_string(&file).unwrap() + "// changed").unwrap();
    assert_eq!(keep(&file, &to).unwrap(), "My transition 2");
    assert!(to.join("My transition 2.png").is_file());
    std::fs::write(&file, "fn main() {}").unwrap();
    assert!(keep(&file, &to).unwrap_err().starts_with("My transition: Line 1"));
    clear(&d);
}

/// From a project of a stranger to the yes, with the settings.
#[test]
fn an_effect_out_of_a_project_waits_for_a_yes() {
    use crate::render::Renderer;
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    // the settings of the tests stay on the disk
    let id = format!("strange-{}", std::process::id());
    let text: Arc<str> =
        format!("//! rustcut effect 1\n//! id: {id}\n//! name: Strange\nfn draw(uv: vec2f) -> vec4f {{ return src_at(uv); }}").into();
    let mut c = Clip::new(1, Kind::Text(TextStyle::default()), 0, 30);
    c.effects.push(VisualEffect { kind: format!("file:{id}"), ..VisualEffect::new(1, EffectKind::find("blur").unwrap()) });
    let mut p = Project { effect_files: vec![text.clone()], next_id: 5, ..Default::default() };
    p.tracks[0].clips.push(c);
    ed.replace_project(p, None);
    let mut w =
        Watch { exe: PathBuf::new(), dir: "/not/there".into(), backend: String::new(), seen: BTreeMap::new(), known: BTreeMap::new() };
    w.round(|_, _, _| panic!("nobody has said yes"));
    let strange = ed.p.strange_effects();
    assert_eq!(strange.len(), 1);
    allow(&mut ed, strange.into_iter().map(|f| f.text));
    assert!(ed.settings.effects.contains(&effect_sum(&text)));
    let mut tried = 0;
    w.round(|_, t, _| {
        tried += (*t == *text) as u32;
        Some(Ok(()))
    });
    assert!(tried == 1 && EffectKind::find(&format!("file:{id}")).is_some());

    // one that was in the folder and is deleted there is no stranger the next time
    let own = text.replace("Strange", "Own").replace(&id, &format!("own-{id}"));
    effect_file_tried(&own, Some(Path::new("/x/own.wgsl")), Ok(()));
    effect_file_gone(Path::new("/x/own.wgsl"));
    tick(&mut ed);
    assert!(ed.settings.effects.contains(&effect_sum(&own)));
}
