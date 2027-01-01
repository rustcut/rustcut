//! Only preferences that can go to another computer. Never serialize the local settings to share them.
use super::{Action, Settings, keymap, keys};
use crate::model::plain;
use crate::ui::{Editor, Msg, files};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

fn language(code: &str) -> bool {
    code.is_empty() || crate::lang::ALL.iter().any(|l| l.code == code)
}

fn shortcut(k: &str) -> bool {
    if k.is_empty() {
        return true;
    }
    // one key the editor can actually receive, as it writes it
    let Some(s) = keys::parse(k) else { return false };
    let event = egui::Event::Key { key: s.logical_key, physical_key: None, pressed: true, repeat: false, modifiers: s.modifiers };
    keys::typed(&event, s.modifiers).is_some_and(|(m, key)| keys::write(m, key) == k)
}

/// The same for what stands in `Settings::more_keys`.
fn possible(k: &str) -> bool {
    let button = |k: &str| keys::parse(k).is_none() && keys::clean(k).as_deref() == Some(k);
    keys::clean(k).as_deref() == Some(k) && k.split(", ").all(|k| shortcut(k) || button(k))
}

pub(super) fn export(s: &Settings) -> String {
    // Use the same lasting choices as Settings::save, even while the editor lends temporary defaults.
    let mut own;
    let s = if s.own.is_some() {
        own = s.clone();
        own.take_back();
        &own
    } else {
        s
    };
    // All bindings, including defaults: a fresh set must also undo changes on the receiving computer.
    let keys: BTreeMap<_, _> = Action::ALL.iter().map(|&a| (a, keymap::bound(s, a))).filter(|(_, k)| shortcut(k)).collect();
    let mut file = json!({
        "rustcut_settings": 1,
        "keys": keys,
        "more_keys": s.more_keys.iter().filter(|m| possible(&m.key)).collect::<Vec<_>>(),
        "devices": s.devices, "controls": s.controls,
        "start_page": s.start_page, "ui_scale": s.ui_scale, "accent": s.accent, "look": s.look, "toolbar": s.toolbar, "density": s.density, "snow": s.snow,
        "one_click": s.one_click, "drop_empty_tracks": s.drop_empty_tracks, "transition": s.transition,
        "autosave_secs": s.autosave_secs, "undo_steps": s.undo_steps,
        "preview_height": s.preview_height, "smooth": s.smooth, "scrub_sound": s.scrub_sound, "show_twice": s.show_twice,
        "prompter": {"speed": s.prompter.speed, "size": s.prompter.size, "mirror": s.prompter.mirror, "with_recording": s.prompter.with_recording},
        "tools": {"sync_mute": s.tools.sync_mute, "sync_group": s.tools.sync_group, "sync_clock": s.tools.sync_clock}
    });
    if language(&s.language) {
        file["language"] = json!(s.language);
    }
    format!("{file:#}")
}

/// Keep swaps, but never take a key from an omitted action. Each rejected change may put another key back in use.
fn shortcuts(s: &mut Settings, file: &Value) -> bool {
    let Some(map) = file.as_object() else { return false };
    let mut next: BTreeMap<Action, &str> = map
        .iter()
        .filter_map(|(name, key)| {
            let a = serde_json::from_value(Value::String(name.clone())).ok()?;
            Some((a, key.as_str().filter(|k| shortcut(k))?))
        })
        .collect();
    loop {
        let mut seen = BTreeSet::new();
        let mut conflicts = BTreeSet::new();
        for &a in Action::ALL {
            let k = next.get(&a).copied().unwrap_or_else(|| keys::bound(&s.keys, a));
            let more = |m: &keys::More| m.action != a && m.panel.is_none() && m.key == k;
            if !k.is_empty() && (!seen.insert(k) || s.more_keys.iter().any(more)) {
                conflicts.insert(k);
            }
        }
        let before = next.len();
        next.retain(|_, k| !conflicts.contains(k));
        if next.len() == before {
            break;
        }
    }
    for (&a, &k) in &next {
        if k == a.info().1 {
            s.keys.remove(&a);
        } else {
            s.keys.insert(a, k.into());
        }
    }
    !next.is_empty()
}

/// Like a local read, take each field separately. Keep the current value where a local read would fall back.
fn apply(s: &mut Settings, file: &Value) -> bool {
    let more = super::known_more(file["more_keys"].clone()).ok();
    if more.is_some() {
        s.more_keys.clear();
    }
    let mut any = shortcuts(s, &file["keys"]) || more.is_some();
    for m in more.into_iter().flatten().filter(|m| possible(&m.key)) {
        let same = |u: &super::presets::User| u.key == m.key && u.panel == m.panel;
        if !super::presets::users(s, m.action, m.panel, &m.key).iter().any(same) && !s.more_keys.contains(&m) {
            s.more_keys.push(m);
        }
    }
    macro_rules! take {
        ($name:ident $(.$field:ident)? $(, $check:expr)?) => {
            if let Ok(value) = serde_json::from_value(file[stringify!($name)]$([stringify!($field)])?.clone())
                $(&& ($check)(&value))?
            {
                s.$name$(.$field)? = value;
                any = true;
            }
        };
    }
    if let Ok(c) = crate::ui::devices::bind::known(file["controls"].clone()) {
        s.controls = c;
        any = true;
    }
    take!(devices);
    take!(language, |s: &String| language(s));
    take!(start_page);
    take!(ui_scale, |x| (0.5..=3.0).contains(x));
    take!(accent);
    take!(look);
    take!(toolbar, |t: &Vec<String>| t.len() < 200);
    take!(density);
    take!(snow);
    take!(one_click);
    take!(drop_empty_tracks);
    take!(transition, |x| (0.04..=10.0).contains(x));
    take!(autosave_secs, |x| (1..=600).contains(x));
    take!(undo_steps, |x| (10..=10_000).contains(x));
    take!(preview_height, |x| (144..=4320).contains(x));
    take!(smooth);
    take!(scrub_sound);
    take!(show_twice);
    take!(prompter.speed, |x| (40.0..=320.0).contains(x));
    take!(prompter.size, |x| (20.0..=200.0).contains(x));
    take!(prompter.mirror);
    take!(prompter.with_recording);
    take!(tools.sync_mute);
    take!(tools.sync_group);
    take!(tools.sync_clock);
    any
}

/// Apply and persist together. An import that fails leaves this window unchanged too.
pub(super) fn merge(s: &mut Settings, file: &Value, path: &Path) -> Result<bool, String> {
    let mut new = s.clone();
    new.take_back();
    if !apply(&mut new, file) {
        return Err(t!("No usable settings in this file.").into());
    }
    if s.own.is_some() {
        // Leave temporary defaults in place, but keep any edits already made during the course.
        new.own = Some((new.one_click, new.transition));
        if s.one_click == super::LENT.0 {
            new.one_click = s.one_click;
        }
        if s.transition == super::LENT.1 {
            new.transition = s.transition;
        }
    }
    if new == *s {
        return Ok(false);
    }
    let changed = (&new.keys, &new.more_keys) != (&s.keys, &s.more_keys);
    new.save_to(path, |there, combined| {
        if changed {
            // An old shortcut can shadow a newer default. Check only bindings this write changes, including restored defaults.
            let before = super::known_keys(there["keys"].clone()).unwrap_or_default();
            let keys = super::known_keys(combined["keys"].clone()).unwrap_or_default();
            let more = |v: &Value| super::known_more(v["more_keys"].clone()).unwrap_or_default();
            let old = more(there);
            let all = Settings { keys, more_keys: more(combined), ..Default::default() };
            let taken = |a, panel, key: &str| super::presets::users(&all, a, panel, key).iter().any(|u| u.panel == panel && u.key == key);
            if Action::ALL.iter().any(|&a| before.get(&a) != all.keys.get(&a) && taken(a, None, keys::bound(&all.keys, a)))
                || all.more_keys.iter().any(|m| !old.contains(m) && taken(m.action, m.panel, &m.key))
            {
                return Err(std::io::Error::other(t!("Shortcut conflict with another window. Reopen rustcut and try again.")));
            }
        }
        Ok(())
    })?;
    *s = new;
    Ok(true)
}

fn read(path: &Path) -> Result<Value, String> {
    const LIMIT: u64 = 256 * 1024;
    let bad = t!("Choose a settings file exported by rustcut.");
    if !path.metadata().map_err(|e| plain(&e))?.is_file() {
        return Err(bad.into());
    }
    let mut bytes = vec![];
    File::open(path).and_then(|f| f.take(LIMIT + 1).read_to_end(&mut bytes)).map_err(|e| plain(&e))?;
    if bytes.len() as u64 > LIMIT {
        return Err(t!("the file is too large").into());
    }
    let file: Value = serde_json::from_slice(&bytes).map_err(|_| bad)?;
    if file["rustcut_settings"] != 1 {
        return Err(bad.into());
    }
    Ok(file)
}

pub(super) fn import(ed: &Editor) {
    ed.spawn(|| {
        let Some(path) = rfd::FileDialog::new().add_filter("rustcut", &["json"]).pick_file() else {
            return Msg::Do(Box::new(|_| ()));
        };
        match read(&path) {
            Ok(file) => Msg::Do(Box::new(move |ed| {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                ed.settings_view.import.get_or_insert((name, file));
            })),
            Err(e) => Msg::Said(Err(e)),
        }
    });
}

fn write(path: &Path, extension: &str, text: &str) -> Result<(), String> {
    if !path.extension().is_some_and(|x| x.eq_ignore_ascii_case(extension)) {
        return Err(tf!("Choose a file name ending in .{extension}"));
    }
    if let Some(reason) = files::name_trouble(&path.file_name().unwrap_or_default().to_string_lossy()) {
        return Err(t!(reason).into());
    }
    // Never replace a project, local settings or the target of a link, even if the dialog did not ask.
    let mut f = File::create_new(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => t!("That file already exists. Choose a new name.").into(),
        _ => plain(&e),
    })?;
    f.write_all(text.as_bytes()).and_then(|_| f.sync_all()).map_err(|e| plain(&e))
}

pub(super) fn save(ed: &Editor, name: &'static str, extension: &'static str, text: String) {
    ed.spawn(move || {
        let dialog = rfd::FileDialog::new().add_filter(extension, &[extension]).set_file_name(name);
        let Some(path) = dialog.save_file() else { return Msg::Do(Box::new(|_| ())) };
        Msg::Said(write(&path, extension, &text).map(|()| tf!("Saved {}", path.display())).map_err(|e| tf!("Not saved: {}", e)))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::tests::{clear, dir};
    use crate::ui::shared::Was;

    #[test]
    fn only_portable_preferences_and_current_keys_travel() {
        let d = dir("portable-settings");
        let p = d.join("Мои настройки.json");
        let mut source = Settings {
            language: "ru".into(),
            one_click: false,
            accent: [3, 5, 7],
            ui_scale: 1.1,
            undo_steps: 52,
            freesound_key: "secret".into(),
            proxy: "http://secret:pass@host".into(),
            cache_folder: "secret".into(),
            recent: vec!["secret".into()],
            computers: vec!["secret".into()],
            discord: true,
            hwaccel: false,
            ..Default::default()
        };
        source.other.insert("access_token".into(), json!("secret"));
        source.export.folder = "secret".into();
        source.prompter.speed = 125.0;
        source.tools.sync_group = false;
        source.devices = false;
        source.controls = serde_json::from_value(json!([{"device": "K", "control": "cc 1 7", "does": {"Act": "Split"}}])).unwrap();
        for (_, keys) in super::super::presets::all() {
            source.keys = keys;
            let text = export(&source);
            assert!(!text.contains("secret") && !text.contains("pass@") && !text.contains("token"));
            let mut s = Settings { proxy: "local".into(), ..Default::default() };
            s.keys.insert(Action::Open, "".into());
            assert!(apply(&mut s, &serde_json::from_str(&text).unwrap()));
            assert_eq!((&s.keys, s.devices, &s.controls), (&source.keys, false, &source.controls));
            assert_eq!(s.proxy, "local");
            assert!(s.hwaccel && !s.discord);
            assert_eq!(export(&s), text);
        }
        source.language = "secret".into();
        source.keys.insert(Action::Split, "secret".into());
        write(&p, "json", &export(&source)).unwrap();
        assert!(!read(&p).unwrap().to_string().contains("secret"));
        assert!(write(&p, "json", "replace").is_err());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), export(&source));
        assert!(write(&d.join("project.rustcut"), "json", "oops").is_err());
        assert!(!d.join("project.rustcut").exists());
        #[cfg(unix)]
        {
            let link = d.join("link.json");
            std::os::unix::fs::symlink(&p, &link).unwrap();
            assert!(write(&link, "json", "replace").is_err() && read(&link).is_ok());
        }
        for bad in ["{", "[]", "{}", r#"{"rustcut_settings":2,"ui_scale":2}"#, &" ".repeat(262145)] {
            std::fs::write(&p, bad).unwrap();
            assert!(read(&p).is_err());
        }
        clear(&d);
    }

    #[test]
    fn temporary_defaults_stay_out_of_transfers() {
        let d = dir("portable-lent");
        let path = d.join("settings.json");
        let mut s = Settings { one_click: false, transition: 2.0, ..Default::default() };
        let original = export(&s);
        s.lend();
        assert_eq!(export(&s), original);
        assert_eq!(merge(&mut s, &json!({"one_click":true,"keys":{"Play":"F24"}}), &path), Ok(true));
        assert_eq!((s.one_click, s.transition), super::super::LENT);
        assert_eq!(super::super::read(&std::fs::read_to_string(&path).unwrap()).0.transition, 2.0);
        s.transition = 3.0;
        assert_eq!(merge(&mut s, &json!({"undo_steps":45}), &path), Ok(true));
        assert_eq!(s.transition, 3.0);
        s.take_back();
        assert_eq!((s.one_click, s.transition), (true, 3.0));
        assert_eq!(super::super::read(&std::fs::read_to_string(&path).unwrap()).0, s);
        clear(&d);
    }

    #[test]
    fn a_custom_key_can_keep_shadowing_a_newer_default() {
        let d = dir("portable-shadow");
        let path = d.join("settings.json");
        let mut s = Settings::default();
        s.keys.insert(Action::Split, "1".into()); // chosen before Camera1 had this default
        s.save_to(&path, |_, _| Ok(())).unwrap();

        assert_eq!(merge(&mut s, &json!({"keys":{"Play":"F24"}}), &path), Ok(true));
        assert_eq!(keymap::bound(&s, Action::Split), "1");
        assert_eq!(keymap::bound(&s, Action::Camera1), "");
        assert_eq!(keymap::bound(&s, Action::Play), "F24");
        assert_eq!(super::super::read(&std::fs::read_to_string(&path).unwrap()).0, s);

        // Restoring a default still has to check who took it while this window was open.
        let mut other = s.clone();
        other.keys.insert(Action::Stop, "Ctrl+B".into());
        other.save_to(&path, |_, _| Ok(())).unwrap();
        let before = std::fs::read(&path).unwrap();
        let same = s.clone();
        assert!(merge(&mut s, &json!({"keys":{"Split":"Ctrl+B"},"undo_steps":45}), &path).is_err());
        assert_eq!(s, same);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        clear(&d);
    }

    #[test]
    fn a_partial_import_preserves_other_fields_and_the_other_window() {
        let d = dir("portable-merge");
        let path = d.join("settings.json");
        let mut s = Settings { language: "en".into(), undo_steps: 34, preview_height: 1080, ui_scale: 1.25, ..Default::default() };
        s.other.insert("future".into(), json!("keep"));
        s.prompter.size = 82.0;
        s.was = Was::now(&s);
        let mut two = s.was.clone();
        let mut other = s.clone();
        other.cache_folder = d.join("local");
        other.freesound_key = "local".into();
        other.proxy = "http://local:password@host".into();
        other.keys.insert(Action::Play, "F24".into());
        two.save(&path, &other, |_, _, _, _| None).unwrap();

        let before = std::fs::read(&path).unwrap();
        let same = s.clone();
        assert!(merge(&mut s, &json!({"keys":{"Split":"F24"},"undo_steps":45}), &path).is_err());
        assert_eq!(s, same);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let data = json!({
            "language":"http://x:y@host", "ui_scale":0, "autosave_secs":0, "undo_steps":false, "preview_height":9000,
            "cache_folder":"../../other", "cache_gb":1, "hwaccel":false, "recent":["file"], "computers":["server"],
            "freesound_key":"bad", "proxy":"socks5://bad:bad@host", "token":"bad", "password":"bad", "cookies":["bad"],
            "future":false, "discord":true, "channel":"Beta", "poll_update":false, "export":{"folder":"/x"},
            "prompter":{"speed":170,"size":"bad","secret":"bad"}, "smooth":false,
            "keys":{"Unknown":"Q","Loop":"A+B","New":"bad","Split":"Ctrl+Z","CloseGaps":"Ctrl+B",
                    "Delete":"F22","Open":"F22","Select":"ShiftLeft","Undo":"Plus","Stop":5,"Save":"Ctrl+I","Import":"Ctrl+S","PlayBack":""}
        });
        assert_eq!(merge(&mut s, &data, &path), Ok(true));
        other.prompter.speed = 170.0;
        other.smooth = false;
        other.keys.extend([(Action::Save, "Ctrl+I".into()), (Action::Import, "Ctrl+S".into()), (Action::PlayBack, "".into())]);
        assert_eq!(super::super::read(&std::fs::read_to_string(&path).unwrap()).0, other);
        assert!(!apply(&mut s, &json!({"password": "no", "keys":{"Split":"Ctrl+Z"}})));
        clear(&d);
    }

    #[test]
    fn sequences_and_panels_travel_too() {
        use crate::ui::workspace::Panel;
        let more = |action, panel, key: &str| keys::More { action, panel, key: key.into() };
        let mut source = Settings::default();
        source.keys.insert(Action::Split, "".into());
        source.more_keys = vec![more(Action::Split, None, "G, M"), more(Action::Marker, Some(Panel::Timeline), "Extra1")];
        let file: Value = serde_json::from_str(&export(&source)).unwrap();
        let mut s = Settings { more_keys: vec![more(Action::Undo, None, "F9")], ..Default::default() };
        assert!(apply(&mut s, &file));
        assert_eq!((&s.keys, &s.more_keys), (&source.keys, &source.more_keys));
        // a file of an older version has none and leaves them, but takes no key from them
        s.more_keys.push(more(Action::Undo, None, "F9"));
        apply(&mut s, &json!({"keys": {"Play": "F9", "Stop": "F10"}}));
        assert_eq!((keys::bound(&s.keys, Action::Play), keys::bound(&s.keys, Action::Stop), s.more_keys.len()), ("Space", "F10", 3));
        // one key twice in a file: the first one has it
        let two =
            json!({"more_keys": [{"action": "Undo", "key": "F8"}, {"action": "Redo", "key": "F8"}, {"action": "Redo", "key": "F10"}]});
        apply(&mut s, &two);
        assert_eq!(s.more_keys, [more(Action::Undo, None, "F8")]);
    }
}
