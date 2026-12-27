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
