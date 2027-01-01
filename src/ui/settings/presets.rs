//! Shortcut sets of other editors, and how a key is given to an action.
use crate::ui::workspace::Panel;
use crate::ui::{Action, Settings, keys};
use std::collections::BTreeMap;

type Keys = BTreeMap<Action, String>;

/// Shortcuts of other editors for what rustcut can do too, as their makers ship them, Cmd read as Ctrl.
/// Our own defaults are CapCut's. Actions without a counterpart keep our key, unless it is taken.
pub fn all() -> [(&'static str, Keys); 6] {
    use Action::*;
    let premiere = [
        (New, "Ctrl+Alt+N"),
        (Export, "Ctrl+M"),
        (SaveAs, "Ctrl+Shift+S"),
        (RippleDelete, "Shift+Delete"),
        (Split, "Ctrl+K"),
        (DetachAudio, "Ctrl+L"),
        (RangeClear, "Ctrl+Shift+X"),
        (ZoomIn, "Equals"),
        (ZoomOut, "Minus"),
        (ZoomFit, "Backslash"),
        (Snap, "S"),
        (Blade, "C"),
        (Select, "V"),
        (Ripple, "B"),
        (Fullscreen, "Ctrl+Backtick"),
        (OnOff, "Shift+E"),
        (MatchBack, "Shift+R"),
        (SelectBefore, "Shift+A"),
        (SelectAfter, "A"),
    ];
    let resolve = [
        (SaveAs, "Ctrl+Shift+S"),
        (RippleDelete, "Shift+Delete"),
        (TrimStart, "Shift+OpenBracket"),
        (TrimEnd, "Shift+CloseBracket"),
        (Freeze, "Shift+R"),
        (DetachAudio, "Ctrl+Alt+L"),
        (RangeClear, "Alt+X"),
        (Loop, "Ctrl+Slash"),
        (Fullscreen, "Shift+F"),
        (OnOff, "D"),
        (SelectAfter, "Alt+Y"),
        (SelectBefore, "Ctrl+Alt+Y"),
        (SelectAfterHere, "Y"),
        (SelectBeforeHere, "Ctrl+Y"),
    ];
    let final_cut = [
        (Delete, "Shift+Delete"),
        (RippleDelete, "Delete"),
        (TrimStart, "Alt+OpenBracket"),
        (TrimEnd, "Alt+CloseBracket"),
        (Freeze, "Alt+F"),
        (MatchFrame, "Shift+F"),
        (MakeCompound, "Alt+G"),
        (RangeClear, "Alt+X"),
        (Fullscreen, "Ctrl+Shift+F"),
    ];
    let vegas = [
        (SaveAs, "Ctrl+Shift+S"),
        (Split, "S"),
        (TrimStart, "Alt+OpenBracket"),
        (TrimEnd, "Alt+CloseBracket"),
        (Group, "G"),
        (Ungroup, "U"),
        (PrevCut, "Ctrl+Alt+Left"),
        (NextCut, "Ctrl+Alt+Right"),
        (Start, "Ctrl+Home"),
        (End, "Ctrl+End"),
        (Loop, "Q"),
        (ZoomIn, "Up"),
        (ZoomOut, "Down"),
        (Snap, "F8"),
        (Ripple, "Ctrl+L"),
    ];
    let after_effects = [
        (New, "Ctrl+Alt+N"),
        (SaveAs, "Ctrl+Shift+S"),
        (Export, "Ctrl+M"),
        (Settings, "Ctrl+Alt+Semicolon"),
        (Split, "Ctrl+Shift+D"),
        (TrimStart, "Alt+OpenBracket"),
        (TrimEnd, "Alt+CloseBracket"),
        (Group, "Ctrl+Shift+C"),
        (StepBack, "PageUp"),
        (StepForward, "PageDown"),
        (JumpBack, "Shift+PageUp"),
        (JumpForward, "Shift+PageDown"),
        (RangeIn, "B"),
        (RangeOut, "N"),
        (ZoomIn, "Equals"),
        (ZoomOut, "Minus"),
        (Select, "V"),
    ];
    [
        ("CapCut", Keys::new()),
        ("Premiere", with(&premiere)),
        ("Resolve", with(&resolve)),
        ("Final Cut", with(&final_cut)),
        ("Vegas", with(&vegas)),
        ("After Effects", with(&after_effects)),
    ]
}

fn with(list: &[(Action, &str)]) -> Keys {
    let mut m = Keys::new();
    for &(a, k) in list {
        bind(&mut m, a, k);
    }
    m
}

pub fn user_of(keys: &Keys, key: &str, not: Action) -> Option<Action> {
    Action::ALL.iter().copied().find(|&a| a != not && !key.is_empty() && keys::bound(keys, a) == key)
}

/// Give an action a key and take it from whoever had it.
pub fn bind(keys: &mut Keys, a: Action, key: &str) {
    while let Some(other) = user_of(keys, key, a) {
        keys.insert(other, String::new());
    }
    if key == a.info().1 {
        keys.remove(&a)
    } else {
        keys.insert(a, key.into())
    };
}

/// The keys of an action in one panel, or those for everywhere else.
pub fn mine(s: &Settings, a: Action, panel: Option<Panel>) -> Vec<String> {
    let main = panel.is_none().then(|| keys::bound(&s.keys, a)).filter(|k| !k.is_empty());
    let more = s.more_keys.iter().filter(|m| m.action == a && m.panel == panel);
    main.into_iter().chain(more.map(|m| &*m.key)).map(String::from).collect()
}

/// one is the other, or its first stroke
fn meet(a: &str, b: &str) -> bool {
    let begins = |a: &str, b: &str| a.strip_prefix(b).is_some_and(|r| r.is_empty() || r.starts_with(", "));
    begins(a, b) || begins(b, a)
}

/// Another action that gets in the way of a key: it has the same one in the same place, or one of the two begins with the other.
#[derive(Clone, PartialEq, Debug)]
pub struct User {
    pub action: Action,
    pub panel: Option<Panel>,
    pub key: String,
}

pub fn users(s: &Settings, a: Action, panel: Option<Panel>, key: &str) -> Vec<User> {
    let own = |a, panel: Option<Panel>| panel.is_some() && !mine(s, a, panel).is_empty();
    let mut out = vec![];
    for &b in Action::ALL.iter().filter(|b| **b != a) {
        let places = s.more_keys.iter().filter(|m| m.action == b).filter_map(|m| m.panel);
        let mut places: Vec<_> = [None].into_iter().chain(places.map(Some)).collect();
        places.dedup();
        for at in places {
            // a key for one panel may be another one elsewhere, but must not be half of a sequence there
            let apart = match (panel, at) {
                (Some(p), Some(q)) => p != q,
                (None, None) => false,
                (Some(_), None) => own(b, panel),
                (None, Some(_)) => own(a, at),
            };
            if !apart {
                let meets = |k: &String| meet(k, key) && (at == panel || k != key);
                out.extend(mine(s, b, at).into_iter().filter(meets).map(|key| User { action: b, panel: at, key }));
            }
        }
    }
    out
}

fn put(s: &mut Settings, a: Action, panel: Option<Panel>, mut all: Vec<String>) {
    s.more_keys.retain(|m| m.action != a || m.panel != panel);
    if panel.is_none() {
        // where older versions look
        let main = all.iter().position(|k| keys::parse(k).is_some()).map_or(String::new(), |i| all.remove(i));
        if main == a.info().1 {
            s.keys.remove(&a)
        } else {
            s.keys.insert(a, main)
        };
    }
    s.more_keys.extend(all.into_iter().map(|key| keys::More { action: a, panel, key }));
}

/// `key` in the place of the key `old` of an action, one more without an `old`, none at all with an empty `key`.
pub fn change(s: &mut Settings, a: Action, panel: Option<Panel>, old: &str, key: &str) {
    let mut all = mine(s, a, panel);
    all.retain(|k| k != key || k == old);
    match all.iter().position(|k| k == old) {
        Some(i) if key.is_empty() => _ = all.remove(i),
        Some(i) => all[i] = key.into(),
        None if key.is_empty() => {}
        None => all.push(key.into()),
    }
    put(s, a, panel, all);
}

pub fn take(s: &mut Settings, from: &[User]) {
    from.iter().for_each(|u| change(s, u.action, u.panel, &u.key, ""));
}

/// only the default again, in every panel
pub fn reset(s: &mut Settings, a: Action) {
    s.keys.remove(&a);
    s.more_keys.retain(|m| m.action != a);
}

/// What somebody who sees this key in the list would not expect.
#[derive(PartialEq, Debug)]
pub enum Note<'a> {
    /// does this instead, in that panel or everywhere
    Lost(Action, Option<Panel>),
    /// waits for a second stroke, of this key and action
    Waits(&'a str, Action, Option<Panel>),
    /// in its panel it goes before this one
    Before(Action),
}

pub fn notes<'a>(s: &'a Settings, a: Action, panel: Option<Panel>, key: &str) -> Vec<Note<'a>> {
    let mut places = vec![panel];
    for m in s.more_keys.iter().filter(|m| panel.is_none() && m.action != a) {
        if m.panel.is_some() && !places.contains(&m.panel) && mine(s, a, m.panel).is_empty() {
            places.push(m.panel);
        }
    }
    let mut out: Vec<Note> = vec![];
    for at in places {
        let here: Vec<Panel> = at.into_iter().collect();
        let (first, second) = key.split_once(", ").map_or((key, None), |k| (k.0, Some(k.1)));
        let (single, leads) = keys::meant(s, &here, first);
        let other = match second {
            Some(second) if leads.contains(&(second, a)) => None,
            Some(second) => single.first().copied().or(leads.iter().find(|l| l.0 == second).map(|l| l.1)),
            None => single.iter().copied().find(|b| *b != a),
        };
        let lead = leads.first().filter(|_| second.is_none() && single.contains(&a));
        let new = other.map(|b| Note::Lost(b, at)).or(lead.map(|l| Note::Waits(l.0, l.1, at)));
        // what is so everywhere is so in each panel
        let known = |n: &Note| {
            out.iter().any(
                |o| matches!((o, n), (Note::Lost(b, None), Note::Lost(c, _)) | (Note::Waits(_, b, None), Note::Waits(_, c, _)) if b == c),
            )
        };
        out.extend(new.filter(|n| !known(n)));
        if at.is_some() && at == panel {
            out.extend(keys::meant(s, &[], key).0.into_iter().filter(|b| *b != a && mine(s, *b, at).is_empty()).map(Note::Before));
        }
    }
    out
}
