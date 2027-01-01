use super::*;
use crate::ui::keys;

/// Empty when the tests begin, and another one for each checkout.
pub fn own_dir() -> PathBuf {
    use std::hash::{Hash, Hasher};
    static DIR: std::sync::LazyLock<PathBuf> = std::sync::LazyLock::new(|| {
        let mut h = std::hash::DefaultHasher::new();
        std::env::current_exe().unwrap().hash(&mut h);
        let dir = std::env::temp_dir().join(format!("rustcut-test-{:x}", h.finish()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    });
    DIR.clone()
}

#[test]
fn cache_folder_survives_another_window_and_can_be_reset() {
    let d = crate::media::tests::dir("cache-setting");
    let file = d.join("settings.json");
    let mut s = read(r#"{"cache_gb":4}"#).0;
    assert!(s.cache_folder.as_os_str().is_empty());
    let mut one = Was::now(&s);
    s.cache_folder = d.join("Кэш");
    one.save(&file, &s, |_, _, _, _| None).unwrap();
    let load = || read(&std::fs::read_to_string(&file).unwrap()).0;
    let mut other = load();
    assert_eq!(other.cache_folder, s.cache_folder);
    let mut two = Was::now(&other);
    s.cache_folder.clear();
    one.save(&file, &s, |_, _, _, _| None).unwrap();
    other.cache_gb = 8;
    two.save(&file, &other, |_, _, _, _| None).unwrap();
    assert_eq!(load(), Settings { cache_gb: 8, ..Default::default() });
    crate::media::tests::clear(&d);
}

#[test]
fn broken_files_keep_what_can_be_read() {
    let mut s = Settings { undo_steps: 77, ui_scale: 1.25, recent: vec!["/a/b.rustcut".into()], ..Default::default() };
    s.keys.insert(Action::Split, "S".into());
    s.export.quality = 33;
    let text = serde_json::to_string_pretty(&s).unwrap();
    assert_eq!(read(&text), (s.clone(), true));

    let odd = r#"{"undo_steps": "many", "ui_scale": 1.25, "autosave_secs": 0, "cache_gb": 99999999999999,
        "keys": {"Split": "S", "Fly": "F", "Play": "Ctrl+Foo", "Stop": "", "Loop": 3}, "tomorrow": [1]}"#;
    let (r, whole) = read(odd);
    assert!(!whole);
    assert_eq!((r.undo_steps, r.ui_scale, r.autosave_secs, r.cache_gb), (200, 1.25, 1, 2000));
    assert_eq!(r.keys, [(Action::Split, "S".into()), (Action::Stop, String::new())].into());
    assert!(serde_json::to_string(&r).unwrap().contains("tomorrow"), "a newer rustcut wants it back");

    for t in [&text[..text.find("ui_scale").unwrap() + 15], &text.replace("\"keys\"", ",\"keys\"")] {
        let (r, whole) = read(t);
        assert!(!whole);
        assert_eq!((r.undo_steps, r.keys), (77, s.keys.clone()), "{t}");
    }
    assert_eq!(read("no json at all"), (Settings::default(), false));
}

#[test]
fn presets_have_no_double_keys() {
    for (name, keys) in presets::all() {
        let mut seen = std::collections::BTreeMap::new();
        for &a in Action::ALL {
            let k = keys::bound(&keys, a);
            if k.is_empty() {
                continue;
            }
            let s = keys::parse(k).unwrap_or_else(|| panic!("{name}: {k}"));
            assert_eq!(keys::write(s.modifiers, s.logical_key), k, "{name}");
            assert_eq!(seen.insert(k.to_string(), a), None, "{name}: {k}");
        }
    }
    let mut k = Default::default();
    presets::bind(&mut k, Action::Play, "Ctrl+B");
    assert_eq!((keys::bound(&k, Action::Split), presets::user_of(&k, "Ctrl+B", Action::Split)), ("", Some(Action::Play)));
    presets::bind(&mut k, Action::Split, "Ctrl+B");
    presets::bind(&mut k, Action::Play, "Space");
    assert!(k.is_empty(), "{k:?}");
}

#[test]
fn shortcuts_are_in_groups() {
    let at: Vec<_> = window::GROUPS.iter().map(|g| Action::ALL.iter().position(|a| *a == g.0).unwrap()).collect();
    assert!(at[0] == 0 && at.is_sorted(), "{at:?}");
}

#[test]
fn a_damaged_file_is_kept_without_secrets() {
    let full = Settings { freesound_key: "k3y".into(), proxy: "http://me:pass@host:1".into(), language: "ru".into(), ..Default::default() };
    let text = serde_json::to_string_pretty(&full).unwrap();
    for text in [text.clone(), text[..text.len() - 9].into(), serde_json::to_string(&full).unwrap() + "x"] {
        let left = without_secrets(&text);
        assert!(!left.contains("k3y") && !left.contains("pass") && left.contains("\"ru\""), "{left}");
    }
}

#[test]
fn a_yes_in_one_window_outlives_the_other() {
    let d = crate::media::tests::dir("settings-yes");
    let file = d.join("settings.json");
    let yes = |from: usize, n: usize| (from..from + n).map(|i| format!("{i}")).collect::<Vec<_>>();
    let mut one = Settings { effects: yes(0, 30), computers: yes(0, 30), ..Default::default() };
    one.save_to(&file, |_, _| Ok(())).unwrap();
    let start = || {
        let mut s = read(&std::fs::read_to_string(&file).unwrap()).0;
        s.was = Was::now(&s);
        s
    };
    let (mut one, mut two) = (start(), start());
    (one.effects.push("a".into()), one.computers.push("nas".into()));
    one.save_to(&file, |_, _| Ok(())).unwrap();
    two.effects.push("b".into());
    two.save_to(&file, |_, _| Ok(())).unwrap();
    two.computers.push("other".into());
    two.save_to(&file, |_, _| Ok(())).unwrap();
    let s = start();
    assert!(s.effects.len() == 32 && ["a", "b"].iter().all(|e| s.effects.iter().any(|x| x == e)), "{:?}", s.effects);
    assert!(s.computers.len() == 32 && ["nas", "other"].iter().all(|e| s.computers.iter().any(|x| x == e)), "{:?}", s.computers);
    crate::media::tests::clear(&d);
}

/// a system that keeps secrets, for each test its own. None: there is nobody
pub(super) mod fake {
    use super::super::secrets::Gone;
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    thread_local!(pub static KEPT: RefCell<Option<BTreeMap<String, String>>> = const { RefCell::new(None) });

    pub fn keep(name: &str, value: &str) -> Option<String> {
        KEPT.with_borrow_mut(|k| k.as_mut().map(|k| _ = k.insert(name.into(), value.into())).map(|_| "kept".into()))
    }
    pub fn open(name: &str, _: &str) -> Result<String, Gone> {
        KEPT.with_borrow(|k| k.as_ref().map_or(Err(Gone::Closed), |k| k.get(name).cloned().ok_or(Gone::Strange)))
    }
    pub fn forget(name: &str) {
        KEPT.with_borrow_mut(|k| k.as_mut().and_then(|k| k.remove(name)));
    }
}

#[test]
fn the_key_and_the_password_are_not_in_the_file() {
    use fake::KEPT;
    let d = crate::media::tests::dir("secrets");
    let file = d.join("settings.json");
    let text = || std::fs::read_to_string(&file).unwrap();
    let open = || {
        let mut s = read(&text()).0;
        s.was = Was::now(&s);
        if s.open_kept() {
            s.save_to(&file, |_, _| Ok(())).unwrap();
        }
        s
    };
    let (key, proxy) = ("k3y", "http://me:pass@host:1");
    let old = r#"{"freesound_key": "k3y", "proxy": "http://me:pass@host:1", "undo_steps": 77, "tomorrow": 1}"#;
    std::fs::write(&file, old).unwrap();

    // nobody is there to keep them
    let s = open();
    assert!((s.freesound_key.as_str(), s.proxy.as_str()) == (key, proxy) && s.in_the_file() && text() == old);

    KEPT.set(Some(Default::default()));
    let s = open();
    assert!((s.freesound_key.as_str(), s.proxy.as_str()) == (key, proxy) && !s.in_the_file());
    assert!(!text().contains(key) && !text().contains("pass") && text().contains("77") && text().contains("tomorrow"), "{}", text());
    let mut s = open();
    assert_eq!((s.freesound_key.as_str(), s.proxy.as_str(), s.undo_steps), (key, proxy, 77));
    s.proxy = "socks5://host:1".into();
    s.save_to(&file, |_, _| Ok(())).unwrap();
    assert!(text().contains("socks5://host:1") && KEPT.with_borrow(|k| k.as_ref().unwrap().len()) == 1);

    // on another computer
    let mine = KEPT.replace(Some(Default::default()));
    let mut s = open();
    assert!(s.freesound_key.is_empty() && s.gone(FREESOUND).is_some() && s.gone(PROXY).is_none() && s.undo_steps == 77);
    s.undo_steps = 78;
    s.save_to(&file, |_, _| Ok(())).unwrap();
    KEPT.set(mine);
    let mut s = open();
    assert_eq!((s.freesound_key.as_str(), s.undo_steps), (key, 78), "it is not thrown away because it did not open");

    s.freesound_key.clear();
    s.save_to(&file, |_, _| Ok(())).unwrap();
    assert!(KEPT.with_borrow(|k| k.as_ref().unwrap().is_empty()) && open().gone(FREESOUND).is_none());

    // nobody any more
    KEPT.set(None);
    s = open();
    s.freesound_key = "new".into();
    s.save_to(&file, |_, _| Ok(())).unwrap();
    assert!(s.in_the_file() && open().freesound_key == "new");
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&file.metadata().unwrap().permissions()) & 0o777, 0o600);
    crate::media::tests::clear(&d);
}

/// On Linux by hand: `dbus-run-session -- sh -c 'echo | gnome-keyring-daemon --unlock; cargo test the_system_keeps -- --ignored'`
#[test]
#[cfg_attr(target_os = "linux", ignore)]
fn the_system_keeps_a_secret() {
    use secrets::{Gone, real};
    let name = "test";
    for value in ["пароль 1", "another one"] {
        let kept = real::keep(name, value).expect("the system keeps it");
        assert!(!kept.contains(value));
        assert_eq!(real::open(name, &kept).unwrap(), value);
    }
    real::forget(name);
    assert_eq!(real::open(name, "00"), Err(Gone::Strange));
}

#[test]
fn more_keys_are_beside_those_older_versions_read() {
    use Action::{Marker, Redo, Split, Undo};
    let mut s = Settings::default();
    let time = Some(crate::ui::workspace::Panel::Timeline);
    presets::change(&mut s, Split, None, Split.info().1, "G, M");
    presets::change(&mut s, Marker, time, "", "Extra1");
    presets::change(&mut s, Undo, None, "", "F9");
    assert_eq!((keys::bound(&s.keys, Split), s.keys.len()), ("", 1), "an older one has no key for it, and not a wrong one");
    assert_eq!(
        (presets::mine(&s, Split, None), presets::mine(&s, Undo, None)),
        (vec!["G, M".to_string()], vec!["Ctrl+Z".into(), "F9".into()])
    );
    assert_eq!(read(&serde_json::to_string_pretty(&s).unwrap()), (s.clone(), true));
    // a plain key goes where it can be read by all
    presets::change(&mut s, Split, None, "", "S");
    assert_eq!((keys::bound(&s.keys, Split), presets::mine(&s, Split, None).len()), ("S", 2));
    presets::change(&mut s, Undo, None, "Ctrl+Z", "");
    assert_eq!(presets::mine(&s, Undo, None), ["F9"]);
    [Split, Marker, Undo].iter().for_each(|a| presets::reset(&mut s, *a));
    assert_eq!(s, Settings::default());

    let (r, whole) = read(
        r#"{"keys": {"Split": "S"}, "more_keys": [{"action": "Fly", "key": "F"}, 3, {"action": "Undo", "key": "F+G"},
        {"action": "Undo", "panel": "Kitchen", "key": "F9"}, {"action": "Redo", "panel": "Source", "key": "Shift+Ctrl+F9"}]}"#,
    );
    assert!(whole && r.keys.len() == 1);
    assert_eq!(r.more_keys, [keys::More { action: Redo, panel: Some(crate::ui::workspace::Panel::Source), key: "Ctrl+Shift+F9".into() }]);
}

#[test]
fn a_key_in_the_way_is_found_before_it_is_set() {
    use crate::ui::workspace::Panel::{Source, Timeline};
    use Action::{Camera1, Camera2, Camera3, Marker, Save, Split, Undo};
    use presets::{Note, User, change, notes, users};
    let mut s = Settings::default();
    let who = |s: &Settings, a, panel, key| users(s, a, panel, key).into_iter().map(|u| (u.action, u.panel, u.key)).collect::<Vec<_>>();
    assert_eq!(who(&s, Split, None, "1"), [(Camera1, None, "1".into())]);
    assert_eq!(who(&s, Split, None, "1, 2"), [(Camera1, None, "1".into())]);
    // the same key in one panel is what panels are for, half of a sequence is not
    assert_eq!(who(&s, Split, Some(Timeline), "1"), []);
    assert_eq!(who(&s, Split, Some(Timeline), "1, 2"), [(Camera1, None, "1".into())]);

    change(&mut s, Split, Some(Timeline), "", "1");
    assert_eq!(who(&s, Marker, Some(Timeline), "1"), [(Split, Some(Timeline), "1".into())]);
    assert_eq!(who(&s, Marker, Some(Source), "1"), []);
    assert_eq!(notes(&s, Split, Some(Timeline), "1"), [Note::Before(Camera1)]);
    assert_eq!(notes(&s, Camera1, None, "1"), [Note::Lost(Split, Some(Timeline))]);

    change(&mut s, Marker, Some(Source), "", "2, M");
    assert_eq!(notes(&s, Camera2, None, "2"), [Note::Waits("M", Marker, Some(Source))]);
    change(&mut s, Undo, None, "", "3, M");
    assert_eq!(notes(&s, Camera3, None, "3"), [Note::Waits("M", Undo, None)]);
    assert!(notes(&s, Undo, None, "3, M").is_empty());

    let all = users(&s, Save, None, "3");
    assert_eq!(all.iter().map(|u: &User| u.action).collect::<Vec<_>>(), [Undo, Camera3]);
    presets::take(&mut s, &all);
    change(&mut s, Save, None, "", "3");
    assert!(users(&s, Save, None, "3").is_empty() && presets::mine(&s, Undo, None) == ["Ctrl+Z"]);
    // nothing is in the way with the defaults
    let s = Settings::default();
    for &a in Action::ALL {
        let k = keys::bound(&s.keys, a);
        assert!(k.is_empty() || users(&s, a, None, k).is_empty() && notes(&s, a, None, k).is_empty(), "{a:?}");
    }
}

#[test]
fn light_mode_leaves_what_somebody_has_chosen() {
    use crate::light::{Light, Short, set};
    use crate::ui::settings::UseProxies::*;
    let weak = Short::of(8 << 30, true);
    let of = |s: &Settings| (s.player_lines(), s.use_proxies(), s.snows());
    let mut s = Settings::default();
    assert_eq!(of(&s), (720, Auto, true));
    set(Light::Auto, weak);
    assert_eq!(of(&s), (540, Always, false));
    // also when it is what rustcut comes with
    s.choose_lines(720);
    s.choose_proxies(Auto);
    assert_eq!(of(&s), (720, Auto, false));
    let old = Settings { preview_height: 1080, proxies: Never, snow: false, ..Default::default() };
    assert_eq!(of(&old), (1080, Never, false), "from a file without the names");
    let again = read(&serde_json::to_string_pretty(&s).unwrap()).0;
    assert!(again.chosen == s.chosen && of(&again) == of(&s));
    set(Light::Auto, Short::of(8 << 30, false));
    assert_eq!(of(&Settings::default()), (720, Auto, true), "a good card keeps its sharp picture");
    set(Light::Off, weak);
    assert_eq!(of(&Settings::default()), (720, Auto, true));
    set(Light::On, Short::default());
    assert_eq!(of(&Settings::default()), (540, Always, false));
}
