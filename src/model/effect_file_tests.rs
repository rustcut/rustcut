use super::*;

const HEAD: &str = "//! rustcut effect 1\n//! id: warm\n//! name: Warm edges\n";

fn values(lines: &str) -> &'static [Value] {
    read_effect(&format!("{HEAD}{lines}")).unwrap_or_else(|e| panic!("{lines}: {e}")).look().values
}

#[test]
fn a_file_says_what_our_tables_say() {
    let text = "\u{feff}//! rustcut effect 1\r\n// a remark\r\n//! id: warm-1\r\n//! name: Glow\r\n//! words: orange frame\r\n\
        //! value: size length max 20 % default 5 % name \"Size, or so\"\r\n//! pass: soften by size\r\n//! pass: mixed\r\n\
        //! room: open size 3\r\n\r\nfn soften(uv: vec2f) -> vec4f { return src_at(uv); } //! value: not read";
    let k = read_effect(text).unwrap().look();
    assert_eq!((k.key, k.name, k.search, k.group, k.values.len()), ("file:warm-1", "Glow", "orange frame", YOURS, 1));
    assert_eq!((k.passes[0].run, k.passes[1].run, k.shader), ("soften", "mixed", &text[3..]), "naga does not know a byte order mark");
    assert!(matches!(k.passes[0].size, PassSize::By("size")) && matches!(k.room, Room::Open(&[("size", 3.0)])));
    let v = &k.values[0];
    assert_eq!((v.name, v.max, v.default[0], v.unit, v.length), ("Size, or so", 0.2, 0.05, "%", true));
    // it is one of our words, but not here
    crate::lang::speak("ru");
    assert_eq!((t!(k.name), t!("Glow") != "Glow"), ("Glow", true));
    assert!(k.found("glow orange"));
    let slot = Slot::Effect(1, &values("//! value: a number name \"Size\"")[0], 0);
    assert_eq!((t!(&slot.name()), t!("Size") != "Size"), ("Size", true));
    crate::lang::speak("en");

    let all = values(
        "//! value: a number min -5 max 10 step 0.5 default 2 unit \"px\" more\n//! value: b percent default 60\n//! value: c angle default 45\n\
         //! value: d point default 10 -20\n//! value: e colour default #ff800080\n//! value: f switch default on\n\
         //! value: g choice \"Left\" \"Right side\" default \"Right side\"\n",
    );
    let of = |i: usize| (all[i].min, all[i].max, all[i].default);
    assert_eq!((of(0), all[0].step, all[0].unit, all[0].more), ((-5.0, 10.0, [2.0; 4]), 0.5, "px", true));
    assert_eq!((of(1).2[0], of(2).2[0], of(3).2[..2].to_vec(), of(5).2[0], of(6).2[0]), (0.6, 45.0, vec![0.1, -0.2], 1.0, 1.0));
    assert_eq!(of(4).2, [1.0, 128.0 / 255.0, 0.0, 128.0 / 255.0]);
    assert_eq!(all[6].kind, ValueKind::Choice(&["Left", "Right side"]));

    let Made::Turn(t) = read_effect("//! rustcut transition 1\n//! id: warm\n//! name: T\n//! ease: linear\n//! shown: 30\n").unwrap()
    else {
        panic!()
    };
    assert_eq!((t.look.key, t.ease, t.shown, t.picture, t.look.passes[0].run), ("to_file:warm", Ease::Linear, 0.3, false, "draw"));
}

#[test]
fn what_is_wrong_in_the_head_is_said_with_its_line() {
    let says = |text: &str, line: usize, what: &str| {
        let e = read_effect(text).err().unwrap_or_else(|| panic!("{text}"));
        assert!(e.line == Some(line) && e.says.contains(what), "{text}: {e}");
    };
    says("fn draw() {}", 1, "first line");
    says("//! rustcut effect 2\n", 1, "newer");
    says("//! rustcut effect 1\n//! name: A\n", 1, "id:");
    says("//! rustcut effect 1\n//! id: ab.c\n", 2, "3 to 64");
    // clips would get another one than the one that was tried
    says("//! rustcut effect 1\n//! id: first\n//! name: A\n//! id: second\n", 4, "second id");
    says("//! rustcut effect 1\n//! id: first\n//! name: A\n//! name: B\n", 4, "second name");
    let spaced = "//! rustcut   transition  1\n//! id : spaced\n//! name: A\n";
    assert_eq!(key_and_name(spaced).0, read_effect(spaced).unwrap().look().key);
    let value = |v: &str, what: &str| says(&format!("{HEAD}\n//! value: {v}\n"), 5, what);
    value("Size number", "small letters");
    value("mix number", "taken");
    value("size", "comes the kind");
    value("size number min 5 max 5", "less than");
    value("size number max nan", "between");
    value("size number max 1e9", "between");
    value("size number default 5", "between 0 and 1");
    value("size number max", "missing");
    value("size choice \"One\"", "2 to 32");
    value("size colour default red", "#ff8800");
    value("size number smooth", "“smooth”");
    says(&format!("{HEAD}//! value: a number\n//! value: a number\n"), 5, "two values");
    says(&format!("{HEAD}//! pass: a by size\n"), 4, "no value “size”");
    says(&format!("{HEAD}//! room: open size 99\n"), 4, "between");
    says(
        &format!(
            "{HEAD}{}",
            "//! value: a1 number\n".replace("a1", "a") + &(0..40).map(|i| format!("//! value: b{i} number\n")).collect::<String>()
        ),
        36,
        "32 values",
    );
}

fn with(kind: &str) -> Project {
    let mut p = Project::default();
    let mut c = Clip::new(1, Kind::Text(TextStyle::default()), 0, 30);
    c.effects.push(VisualEffect { kind: kind.into(), ..VisualEffect::new(1, EffectKind::find("blur").unwrap()) });
    c.effects[0].values.insert("size".into(), vec![Anim { v: 0.5, ..Default::default() }]);
    p.tracks[0].clips.push(c);
    p
}

fn text(id: &str, name: &str) -> String {
    format!("//! rustcut effect 1\n//! id: {id}\n//! name: {name}\nfn draw() {{}}")
}
/// a project with one effect that brings its file, and somebody has said yes to it when `yes`
fn from_someone(id: &str, name: &str, yes: bool) -> Project {
    let mut p = with(&format!("file:{id}"));
    p.effect_files = vec![text(id, name).into()];
    if yes {
        allow_effect(&effect_sum(&text(id, name)));
    }
    p
}

#[test]
fn a_project_has_its_files_with_it_and_loses_none() {
    let text = |name: &str| text("goes-along", name);
    let mut p = with("file:goes-along");
    assert_eq!(p.missing_effects(), [("goes-along".to_string(), Missing::Broken)]);
    assert!(!p.text().unwrap().contains("effect_files") && p.text().unwrap().contains("\"size\""));

    // as it came from somebody, and nobody has tried it here: saving keeps it
    p.effect_files = vec![text("Old").into(), "//! rustcut effect 1\n//! id: not-used\n".into()];
    let q = Project::read(&p.text().unwrap(), "a").unwrap();
    assert_eq!(q.effect_files, [text("Old").into()]);
    assert_eq!(serde_json::from_str::<serde_json::Value>(&p.text().unwrap()).unwrap()["version"], OWN_EFFECTS);

    allow_effect(&effect_sum(&text("Old")));
    bring_effect_files(&q.effect_files);
    let find = || effect_file("file:goes-along").unwrap();
    assert!(find().waits() && q.missing_effects()[0].1 == Missing::Waits && EffectKind::find("file:goes-along").is_none());
    effect_file_tried(&text("Old"), None, Err("no".into()));
    assert_eq!((q.missing_effects(), find().wrong.as_deref()), (vec![("Old".to_string(), Missing::Broken)], Some("no")));
    assert_eq!(Project::read(&q.text().unwrap(), "a").unwrap().effect_files, q.effect_files);

    effect_file_tried("//! rustcut effect 1\n//! id: another\n//! name: A", Some(Path::new("/x/another.wgsl")), Ok(()));
    effect_file_gone(Path::new("/x/another.wgsl"));
    assert_eq!(q.missing_effects()[0].0, "Old");

    // the one in the folder goes first, and goes on when a change has a mistake
    let path = Path::new("/x/new.wgsl");
    effect_file_tried(&text("New"), Some(path), Ok(()));
    let kind = EffectKind::find("file:goes-along").unwrap();
    bring_effect_files(&q.effect_files);
    effect_file_tried(&text("Old"), None, Ok(()));
    effect_file_tried(&text("Newer"), Some(path), Err("Line 4: no".into()));
    assert_eq!((find().name.as_str(), find().wrong.as_deref()), ("New", Some("Line 4: no")));
    assert!(std::ptr::eq(EffectKind::find("file:goes-along").unwrap(), kind) && q.missing_effects().is_empty());
    assert_eq!(q.packed().effect_files, [text("New").into()]);
    effect_file_unread(path, "locked".into());
    assert_eq!((find().name.as_str(), find().wrong.as_deref(), find().made.is_some()), ("New", Some("locked"), true));

    // an export goes on with what it began with
    {
        let _held = hold_effect_files();
        effect_file_tried(&text("Later"), Some(path), Ok(()));
        assert!(std::ptr::eq(EffectKind::find("file:goes-along").unwrap(), kind));
    }
    assert_eq!((EffectKind::find("file:goes-along").unwrap().name, find().wrong), ("Later", None));

    // two with one id
    effect_file_tried(&text("Copy"), Some(Path::new("/x/copy.wgsl")), Ok(()));
    let copy = effect_files().into_iter().find(|f| f.path.as_deref() == Some(Path::new("/x/copy.wgsl"))).unwrap();
    assert!(copy.made.is_none() && copy.wrong.unwrap().contains("same id as Later"));
    effect_file_gone(Path::new("/x/copy.wgsl"));
    effect_file_gone(path);
    assert!(find().path.is_none() && EffectKind::find("file:goes-along").is_some());
    assert!(!effect_files().iter().any(|f| f.name == "Copy"));
}

/// A mistake in the folder never costs the version that works in the project, whichever of them is seen first.
#[test]
fn a_mistake_in_the_folder_leaves_the_project_what_it_has() {
    for folder_first in [true, false] {
        let id = if folder_first { "folder-first" } else { "project-first" };
        let (key, path) = (format!("file:{id}"), Path::new("/x/mine.wgsl"));
        let p = from_someone(id, "Works", true);
        let broken = || effect_file_tried(&text(id, "Broken"), Some(path), Err("Line 4: no".into()));
        if folder_first {
            broken();
        }
        bring_effect_files(&p.effect_files);
        assert_eq!(p.packed().effect_files, p.effect_files, "saved before it was tried");
        effect_file_tried(&text(id, "Works"), None, Ok(()));
        if !folder_first {
            broken();
        }
        assert_eq!((p.packed().effect_files, p.missing_effects()), (p.effect_files.clone(), vec![]), "{id}");
        assert_eq!((EffectKind::find(&key).unwrap().name, effect_file(&key).unwrap().path), ("Works", None));
        assert_eq!(made_from_files().iter().filter(|m| m.look().key == key).count(), 1);
        let there = || effect_files().into_iter().find(|f| f.path.as_deref() == Some(path)).unwrap();
        assert_eq!((there().name.as_str(), there().wrong.as_deref()), ("Broken", Some("Line 4: no")), "and it is said");
        // repaired, it is the one that counts again
        effect_file_tried(&text(id, "Repaired"), Some(path), Ok(()));
        assert_eq!((EffectKind::find(&key).unwrap().name, p.packed().effect_files), ("Repaired", vec![text(id, "Repaired").into()]));
        effect_file_gone(path);
    }
}

#[test]
fn what_a_project_brings_waits_for_a_yes_that_counts_for_this_text() {
    let p = from_someone("of-a-stranger", "One", false);
    bring_effect_files(&p.effect_files);
    let names = |p: &Project| p.strange_effects().into_iter().map(|f| f.name).collect::<Vec<_>>();
    assert!(!effect_files().iter().any(EffectFile::waits), "nobody may try it");
    assert_eq!((names(&p), p.missing_effects()), (vec!["One".to_string()], vec![("One".to_string(), Missing::Asks)]));
    assert_eq!(p.packed().effect_files, p.effect_files);
    allow_effect(&effect_sum(&text("of-a-stranger", "One")));
    assert!(names(&p).is_empty() && p.missing_effects()[0].1 == Missing::Waits);
    effect_file_tried(&text("of-a-stranger", "One"), None, Ok(()));
    assert!(p.missing_effects().is_empty());

    let q = from_someone("of-a-stranger", "Another", false);
    bring_effect_files(&q.effect_files);
    assert_eq!(names(&q), ["Another"]);
    assert!(EffectKind::find("file:of-a-stranger").is_none());
    // the same in the folder is one's own
    effect_file_tried(&text("of-a-stranger", "Another"), Some(Path::new("/x/own.wgsl")), Ok(()));
    assert!(names(&q).is_empty() && q.missing_effects().is_empty());
}

#[test]
fn an_export_waits_for_as_long_as_effects_are_being_tried() {
    let mut p = with("file:slow-0");
    let texts: Vec<Arc<str>> = (0..6).map(|i| text(&format!("slow-{i}"), "Slow").into()).collect();
    for i in 1..6 {
        let c = &mut p.tracks[0].clips[0];
        c.effects.push(VisualEffect { id: i + 1, kind: format!("file:slow-{i}"), ..c.effects[0].clone() });
    }
    texts.iter().for_each(|t| allow_effect(&effect_sum(t)));
    bring_effect_files(&texts);
    let (start, most) = (Instant::now(), Duration::from_millis(400));
    let mut left = texts.iter();
    p.wait_while(most, || {
        std::thread::sleep(most / 2);
        effect_file_tried(left.next().unwrap(), None, Ok(()));
        true
    });
    assert!(start.elapsed() > 2 * most && p.missing_effects().is_empty(), "all together may take longer than one");

    let p = from_someone("never-tried", "Never", true);
    bring_effect_files(&p.effect_files);
    p.wait_while(most, || false);
    assert_eq!(p.missing_effects(), [("Never".to_string(), Missing::Waits)], "an export names it");
}

#[test]
fn a_project_of_a_stranger_can_not_bring_too_many() {
    let mut p = with("blur");
    p.effect_files = (0..200).map(|i| format!("//! rustcut effect 1\n//! id: many-{i}\n").into()).collect();
    p.effect_files.insert(0, " ".repeat(FILE_LETTERS + 1).into());
    let lost = p.check_and_tell().unwrap();
    assert!(lost[0].contains("100 different effects"), "{lost:?}");
    assert_eq!(p.effect_files.len(), 100);
    assert!(p.effect_files.iter().all(|t| t.len() < 100));
}
