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
            if text.contains("broken") { Err("Line 9: no".into()) } else { Ok(()) }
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
        assert!(w.tried("some text", false).unwrap_err().contains("driver"));
    }
    assert_eq!(count(), 1);
    // saved again
    assert!(w.tried("some text", true).is_err());
    assert_eq!(count(), 2);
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
