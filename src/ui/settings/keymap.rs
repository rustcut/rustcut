use super::{Settings, window::GROUPS};
use crate::ui::{Action, keys};

/// A custom shortcut takes precedence over a new default, as in keys::pressed.
pub(super) fn bound(settings: &Settings, a: Action) -> &str {
    let k = keys::bound(&settings.keys, a);
    let chosen = |k| settings.keys.values().any(|o| o == k) || settings.more_keys.iter().any(|m| m.panel.is_none() && m.key == k);
    if !settings.keys.contains_key(&a) && chosen(k) { "" } else { k }
}

/// Plain text for printing in a fixed-width font, without the icon font of the window.
pub(super) fn printable(settings: &Settings) -> String {
    let mut rows = Vec::new();
    let mut width = 0;
    for &a in Action::ALL {
        let key = bound(settings, a);
        let mark = if key == a.info().1 { " " } else { "*" };
        let more: Vec<_> = settings.more_keys.iter().filter(|m| m.action == a && !keys::spelled(&m.key).is_empty()).collect();
        let label = keys::spelled(key);
        let main = if label.is_empty() { t!("no key").to_string() } else { label };
        // one that only has keys older versions can not read
        let none = keys::parse(key).is_none() && more.iter().any(|m| m.panel.is_none());
        let all = (!none).then(|| (mark, main, a.name().to_string())).into_iter();
        let all = all.chain(more.iter().map(|m| {
            let place = m.panel.map_or(String::new(), |p| format!(" ({})", t!(p.name())));
            ("*", keys::spelled(&m.key), a.name().to_string() + &place)
        }));
        for (i, (mark, label, name)) in all.enumerate() {
            width = width.max(label.chars().count());
            rows.push((a, i == 0, mark, label, name));
        }
    }

    // stays English: the labels are translated separately
    let mut text = format!("rustcut — {}     * {}\n", t!("Shortcuts"), t!("My own"));
    for (a, first, mark, label, what) in rows {
        if let Some((_, name)) = GROUPS.iter().find(|g| first && g.0 == a) {
            text += &format!("\n[{}]\n", t!(name));
        }
        text += &format!("{mark} {label:<width$}  {what}\n");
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

#[test]
fn sequences_and_panels_are_printed() {
    let mut s = super::Settings::default();
    let time = Some(crate::ui::workspace::Panel::Timeline);
    super::presets::change(&mut s, Action::Split, None, Action::Split.info().1, "Ctrl+K, S");
    super::presets::change(&mut s, Action::Split, time, "", "Extra1");
    let text = printable(&s);
    let lines: Vec<String> =
        text.lines().filter(|l| l.contains(" Split")).map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
    let ctrl = keys::CTRL;
    assert!(
        lines.contains(&format!("* {ctrl}+K, S Split at playhead")) && lines.contains(&"* Mouse back Split at playhead (Timeline)".into()),
        "{lines:?}"
    );
    assert_eq!(text.matches("[Clips]").count(), 1);
}
