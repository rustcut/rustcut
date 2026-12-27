//! Files that every window writes: the settings and the layout of the pages. Each puts in only what it changed,
//! so two of them do not take anything away from each other.
use crate::model::replace_file;
use serde::Serialize;
use serde_json::{Map, Value};
use std::path::Path;

/// What a window has read or written last. Not a part of the settings, so it makes no two of them different.
#[derive(Clone, Default, Debug)]
pub struct Was(Value);

impl PartialEq for Was {
    fn eq(&self, _: &Was) -> bool {
        true
    }
}

/// what two windows made of the same list, given as it was, as it is in the file and as it is here
pub type Lists = fn(&str, &[Value], &[Value], &[Value]) -> Option<Vec<Value>>;

impl Was {
    pub fn now(what: &impl Serialize) -> Was {
        // by way of a text: 0.1 is another number as `Value`
        Was(serde_json::to_vec(what).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default())
    }

    /// Write `what` into `file` with what others have written there since. `lists` knows those that are more than one value.
    pub fn save(&mut self, file: &Path, what: &impl Serialize, lists: Lists) -> std::io::Result<()> {
        self.save_checked(file, what, lists, |_, _| Ok(()))
    }

    /// Compare the file with the combined result under the lock, before replacing anything.
    pub fn save_checked(
        &mut self,
        file: &Path,
        what: &impl Serialize,
        lists: Lists,
        check: impl FnOnce(&Value, &Value) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        let lock = std::fs::File::options().write(true).create(true).truncate(false).open(file.with_extension("lock"))?;
        lock.lock()?;
        let there = match std::fs::read(file) {
            Ok(t) => serde_json::from_slice(&t).unwrap_or_default(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Value::Null,
            // what others have written would be gone
            Err(e) => return Err(e),
        };
        let mine = Was::now(what);
        let combined = merge(&self.0, &there, &mine.0, 2, lists);
        check(&there, &combined)?;
        replace_file(file, &serde_json::to_vec_pretty(&combined)?)?;
        *self = mine;
        Ok(())
    }
}

/// `deep` is how many objects inside of each other are looked into, those below are one value.
pub fn merge(was: &Value, there: &Value, mine: &Value, deep: usize, lists: Lists) -> Value {
    if mine == was && !there.is_null() {
        return there.clone();
    }
    let (Value::Object(there), Value::Object(mine), 1..) = (there, mine, deep) else { return mine.clone() };
    let mut out = Map::new();
    for k in there.keys().chain(mine.keys().filter(|k| !there.contains_key(*k))) {
        let new = match (was.get(k), there.get(k), mine.get(k)) {
            (Some(Value::Array(w)), Some(Value::Array(t)), Some(Value::Array(m))) if m != w && t != w => {
                Some(lists(k, w, t, m).map_or_else(|| m.clone().into(), Value::Array))
            }
            (w, Some(t), Some(m)) => Some(merge(w.unwrap_or(&Value::Null), t, m, deep - 1, lists)),
            (None, Some(new), None) | (None, None, Some(new)) => Some(new.clone()),
            (Some(_), Some(_), None) => None,
            (Some(w), None, Some(m)) => (m != w).then(|| m.clone()),
            (_, None, None) => None,
        };
        new.into_iter().for_each(|v| _ = out.insert(k.clone(), v));
    }
    out.into()
}

/// A list of things used last: mine first, then what others have added.
pub fn both(was: &[Value], there: &[Value], mine: &[Value]) -> Vec<Value> {
    let mut all = all_of(was, there, mine);
    all.truncate(20);
    all
}
/// The same for a list where nothing may get lost.
pub fn all_of(was: &[Value], there: &[Value], mine: &[Value]) -> Vec<Value> {
    let added = there.iter().filter(|v| !was.contains(v) && !mine.contains(v));
    mine.iter().chain(added).cloned().collect()
}

#[test]
fn two_windows_keep_what_each_has_changed() {
    use serde_json::json;
    let lists: Lists = |k, w, t, m| (k == "recent").then(|| both(w, t, m));
    let d = crate::media::tests::dir("shared");
    let file = d.join("s.json");
    let start = json!({"scale": 1, "colour": [1, 2, 3], "keys": {"a": "A", "b": "B"}, "recent": ["x", "y"]});
    let (mut one, mut two) = (Was::now(&start), Was::now(&start));
    one.save(&file, &json!({"scale": 1, "colour": [9, 2, 3], "keys": {"a": "1", "c": "C"}, "recent": ["z", "x", "y"]}), lists).unwrap();
    let mine = json!({"scale": 2, "colour": [1, 2, 8], "keys": {"a": "A", "b": "B", "d": "D"}, "recent": ["w", "x"]});
    two.save(&file, &mine, lists).unwrap();
    let read = || serde_json::from_slice::<Value>(&std::fs::read(&file).unwrap()).unwrap();
    let want = json!({"scale": 2, "colour": [1, 2, 8], "keys": {"a": "1", "c": "C", "d": "D"}, "recent": ["w", "x", "z"]});
    assert_eq!(read(), want);
    two.save(&file, &mine, lists).unwrap();
    assert_eq!(read(), want);
    crate::media::tests::clear(&d);
}
