use super::*;

fn with(states: &[Option<PluginState>]) -> Project {
    let mut p = Project::default();
    let e = |s: &Option<PluginState>| Effect { state: s.clone(), ..Effect::new(Fx::Plugin(Plugin::new("clap:a.b", "B", "A"))) };
    p.tracks[0].effects = states.iter().map(e).collect();
    p
}
fn state(bytes: &[u8]) -> Option<PluginState> {
    PluginState::new(bytes.to_vec())
}

#[test]
fn only_what_was_allowed_here_is_known_here() {
    let read = |text: &str| Project::read(text, "a").unwrap();
    let strange = |p: &Project| p.strange_plugins().len();
    // two computers. What one has allowed is forgotten when it is not that one.
    let (one, two) = ((1, 2), (3, 4));
    let be = |secret: Secret| OTHER.set(Some(Known { secret, allowed: BTreeSet::new() }));
    be(one);
    let p = with(&[state(b"seven bytes"), None, state(b"")]);
    assert_eq!(strange(&p), 1);
    p.allow_plugins();
    assert_eq!(strange(&p), 0);
    let text = p.text().unwrap();
    be(one);
    let q = read(&text);
    assert_eq!((strange(&q), &q.tracks[0].effects), (0, &p.tracks[0].effects));
    assert_eq!(q.tracks[0].effects[0].state.as_ref().unwrap().bytes().unwrap(), b"seven bytes");
    assert!(q.plugins.states.is_empty() && q.plugins.marks.len() == 3);

    // somebody else opens it, looks, and saves it without a yes: at home it is still known
    be(two);
    let q = read(&text);
    assert_eq!(strange(&q), 1);
    let back = q.text().unwrap();
    q.allow_plugins();
    // the yes alone is a reason to save
    assert!(q.marked() != q && q.marked().marked() == q.marked());
    let both = q.marked().text().unwrap();
    for (t, marks) in [(&back, 3), (&both, 6)] {
        be(one);
        let q = read(t);
        assert_eq!((strange(&q), q.plugins.marks.len()), (0, marks));
    }
    be(two);
    assert_eq!(strange(&read(&both)), 0);

    // another state, another plugin or a mark from elsewhere is not what was allowed
    be(one);
    let changed = with(&[state(b"seven bytez"), None, state(b"")]);
    let mut q = Project { plugins: p.packed().plugins, ..changed.clone() };
    q.plugins.states.clear();
    let forged = q.text().unwrap();
    be(one);
    assert_eq!(strange(&read(&forged)), 1);
    be(one);
    assert_eq!(strange(&read(&text.replace("clap:a.b", "clap:a.c"))), 1);
    be(one);
    let salt = p.packed().plugins.salt;
    assert_ne!(salt, p.packed().plugins.salt, "two projects do not show that they are from one computer");
    let mut q = read(&text);
    let salt = q.plugins.salt;
    let other = text.replace(&salt.to_string(), &(salt ^ 2).to_string());
    assert_ne!(other, text);
    be(one);
    assert_eq!(strange(&read(&other)), 1);

    // what is not used any more is not kept
    q.tracks[0].effects.truncate(1);
    assert_eq!((q.packed().plugins.marks.len(), q.packed().plugins.states.len()), (1, 1));
    q.tracks[0].effects.clear();
    assert!(q.packed().plugins.none() && !q.text().unwrap().contains("\"plugins\""));
}

#[test]
fn a_damaged_state_is_missing_and_takes_nothing_with_it() {
    let p = with(&[state(b"some bytes here")]);
    let text = p.text().unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let data = v["plugins"]["states"][0]["data"].as_str().unwrap().to_string();
    for bad in [text.replace(&data, "AAAA"), text.replace(&data, "????????????????????"), text.replace("\"len\":15", "\"len\":99999999999")]
    {
        assert_ne!(bad, text);
        let q = Project::read(&bad, "a").unwrap();
        let s = q.tracks[0].effects[0].state.as_ref().unwrap();
        assert!(s.bytes().is_none());
        // nothing goes to the plugin, so there is nothing to ask
        assert!(q.strange_plugins().is_empty());
    }
    assert!(PluginState::new(vec![0; STATE_MOST + 1]).is_none());
}
