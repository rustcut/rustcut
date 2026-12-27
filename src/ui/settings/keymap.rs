use super::{Settings, window::GROUPS};
use crate::ui::{Action, keys};

/// A custom shortcut takes precedence over a new default, as in keys::pressed.
pub(super) fn bound(settings: &Settings, a: Action) -> &str {
    let k = keys::bound(&settings.keys, a);
    if !settings.keys.contains_key(&a) && settings.keys.values().any(|other| other == k) { "" } else { k }
}

/// Plain text for printing in a fixed-width font, without the icon font of the window.
pub(super) fn printable(settings: &Settings) -> String {
    let mut rows = Vec::new();
    let mut width = 0;
    for &a in Action::ALL {
        let key = bound(settings, a);
        let mark = if key == a.info().1 { " " } else { "*" };
        let label = match keys::parse(key) {
            Some(k) => {
                // stays English: these are the names in settings files
                let modifiers = keys::held(k.modifiers).replace("Ctrl", keys::CTRL).replace("Alt", keys::ALT);
                modifiers + &keys::pretty(k.logical_key.name())
            }
            None => t!("no key").to_string(),
        };
        width = width.max(label.chars().count());
        rows.push((a, mark, label));
    }

    // stays English: the labels are translated separately
    let mut text = format!("rustcut — {}     * {}\n", t!("Shortcuts"), t!("My own"));
    for (a, mark, label) in rows {
        if let Some((_, name)) = GROUPS.iter().find(|g| g.0 == a) {
            text += &format!("\n[{}]\n", t!(name));
        }
        text += &format!("{mark} {label:<width$}  {}\n", a.name());
    }
    text
}

#[test]
fn printed_shortcuts_follow_the_groups_and_current_keys() {
    use Action::*;
    let mut settings = super::Settings::default();
    settings.keys.insert(Split, "1".into());
    settings.keys.insert(Play, String::new());
    settings.keys.insert(Stop, "invalid\nsecret".into());
    let text = printable(&settings);
    assert!(!text.contains("secret"));
    let mut lines = text.lines().skip(1).filter(|l| !l.is_empty());
    for &a in Action::ALL {
        if let Some((_, name)) = GROUPS.iter().find(|g| g.0 == a) {
            assert_eq!(lines.next().unwrap(), format!("[{}]", t!(name)));
        }
        let key = lines.next().unwrap().strip_suffix(a.name()).unwrap().trim();
        match a {
            New => assert_eq!(key, format!("{}+N", keys::CTRL)),
            Split => assert_eq!(key, "* 1"),
            Play | Stop | Camera1 => assert_eq!(key, format!("* {}", t!("no key"))),
            Templates => assert_eq!(key, t!("no key")),
            _ => {}
        }
    }
    assert_eq!(lines.next(), None);
}
