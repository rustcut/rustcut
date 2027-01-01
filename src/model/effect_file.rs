//! Effects and transitions that somebody wrote as one text file, see docs/EFFECTS.md. Lines with `//!` at its top say what the
//! tables in `effects/` say about ours, the rest is the shader. Here they are read and known by their key, for as long as the
//! program runs. Whether a shader may run is found out in render/effect_file.rs, and ui/effect_files.rs looks into the folder.
//!
//! What lies in the folder somebody has put there. What a project brings along does not run before the person has said yes to it,
//! which counts for exactly this text.
use crate::lang::foreign;
use crate::lock::Mutex;
use crate::model::*;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// In front of the id, in projects too. Those of transitions begin with `to_` like all of them.
pub const FROM_FILE: &str = "file:";
const TURN_FROM_FILE: &str = "to_file:";
/// what is called "rustcut effect 1" in the first line
const NEWEST: u32 = 1;
pub const FILE_LETTERS: usize = 64 << 10;
const VALUES_MOST: usize = 32;
const PASSES_MOST: usize = 8;
/// trying one ends sooner than this, see ui/effect_files.rs
const NOTHING_HAPPENS: Duration = Duration::from_secs(60);

#[derive(Clone, Copy)]
pub enum Made {
    Effect(&'static EffectKind),
    Turn(&'static TransKind),
}

impl Made {
    pub fn look(self) -> &'static EffectKind {
        match self {
            Made::Effect(k) => k,
            Made::Turn(t) => &t.look,
        }
    }
}

/// what is wrong with a file, and in which of its lines when that is known
#[derive(Clone, PartialEq, Debug)]
pub struct Wrong {
    pub line: Option<usize>,
    pub says: String,
}

impl std::fmt::Display for Wrong {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self.line {
            Some(line) => f.write_str(&tf!("Line {line}: {}", self.says)),
            None => f.write_str(&self.says),
        }
    }
}

/// One in the folder, or one that a project brought. There can be both with the same key, see `rank`.
#[derive(Clone)]
pub struct EffectFile {
    /// as in projects. Empty when the file does not say it.
    pub key: String,
    pub name: String,
    /// The file as it was when it worked last, otherwise as it is. This is what goes into projects.
    pub text: Arc<str>,
    pub made: Option<Made>,
    /// why the file does not work as it is now
    pub wrong: Option<String>,
    /// where it lies in the folder. None: a project brought it, or it was deleted
    pub path: Option<PathBuf>,
    /// it came with a project, and nobody has said yes to it
    pub asks: bool,
}

impl EffectFile {
    /// nobody has tried it yet
    pub fn waits(&self) -> bool {
        self.made.is_none() && self.wrong.is_none() && !self.asks
    }
    /// The highest of those with the same key is used: the one in the folder when it works, then the one of the project.
    fn rank(&self) -> u8 {
        match (self.made.is_some(), self.path.is_some()) {
            (true, true) => 4,
            (true, false) => 3,
            _ if self.wrong.is_none() => 2,
            (false, here) => here as u8,
        }
    }
}

fn best<'a>(all: &'a [EffectFile], key: &str) -> Option<&'a EffectFile> {
    all.iter().filter(|f| f.key == key).max_by_key(|f| f.rank())
}

/// What is known about the effect or the transition with this key.
pub fn effect_file(key: &str) -> Option<EffectFile> {
    seen(|a| best(a, key).cloned())
}
/// the files as this thread sees them, see `Held`
fn seen<T>(f: impl FnOnce(&[EffectFile]) -> T) -> T {
    HELD.with_borrow(|h| match h {
        Some(h) => f(h),
        None => all(|a| f(a)),
    })
}

static ALLOWED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// By this the settings remember a text somebody has said yes to. A stranger can not make another one with the same.
pub fn effect_sum(text: &str) -> String {
    crate::fetch::sha256(text.as_bytes()).unwrap_or_default()
}
/// From now on the text with this sum is tried and used like those in the folder.
pub fn allow_effect(sum: &str) {
    ALLOWED.lock().unwrap().insert(sum.into());
    if all(|a| a.iter().any(|f| f.asks)) {
        change(|all| all.iter_mut().filter(|f| f.asks).for_each(|f| f.asks = !effect_allowed(&f.text)));
    }
}
pub fn effect_allowed(text: &str) -> bool {
    ALLOWED.lock().unwrap().contains(&effect_sum(text))
}

#[cfg(not(feature = "testing"))]
static ALL: Mutex<Vec<EffectFile>> = Mutex::new(Vec::new());
// tests run side by side, each has its own
#[cfg(feature = "testing")]
thread_local!(static ALL: Mutex<Vec<EffectFile>> = const { Mutex::new(Vec::new()) });

fn all<T>(f: impl FnOnce(&mut Vec<EffectFile>) -> T) -> T {
    #[cfg(not(feature = "testing"))]
    return f(&mut ALL.lock().unwrap());
    #[cfg(feature = "testing")]
    ALL.with(|a| f(&mut a.lock().unwrap()))
}
static CHANGES: AtomicUsize = AtomicUsize::new(0);

/// Another number whenever something in `effect_files` changed, for whoever keeps pictures.
pub fn effect_files_changed() -> usize {
    CHANGES.load(Ordering::Relaxed)
}

pub fn effect_files() -> Vec<EffectFile> {
    all(|a| a.clone())
}

thread_local!(static HELD: RefCell<Option<Vec<EffectFile>>> = const { RefCell::new(None) });

/// As long as this is there its thread sees the files as they were: a video must not change in the middle because somebody
/// saves an effect while it is exported.
pub struct Held(());
pub fn hold_effect_files() -> Held {
    HELD.set(Some(effect_files()));
    Held(())
}
/// The same for a project that is not the open one, with what it brings: `works` are those that were tried and may run.
pub fn hold_effect_files_with(works: impl Iterator<Item = Arc<str>>) -> Held {
    let mut all = effect_files();
    for text in works {
        let Ok(made) = read_effect(&text) else { continue };
        let (key, name) = (made.look().key.to_string(), made.look().name.to_string());
        if !all.iter().any(|f| f.key == key && f.path.is_some() && f.made.is_some()) {
            all.retain(|f| f.key != key || f.path.is_some());
            all.push(EffectFile { key, name, text, made: Some(made), wrong: None, path: None, asks: false });
        }
    }
    HELD.set(Some(all));
    Held(())
}
impl Drop for Held {
    fn drop(&mut self) {
        HELD.set(None);
    }
}

pub(super) fn made_from_file(key: &str) -> Option<Made> {
    seen(|a| best(a, key)?.made)
}

/// for lists: those that are in the folder or came with the open project, and work
pub fn made_from_files() -> Vec<Made> {
    all(|a| a.iter().filter(|f| best(a, &f.key).is_some_and(|b| std::ptr::eq(b, *f))).filter_map(|f| f.made).collect())
}

fn change(f: impl FnOnce(&mut Vec<EffectFile>)) {
    all(f);
    CHANGES.fetch_add(1, Ordering::Relaxed);
}

/// Say how trying a file ended. `path` is None for one that a project brought.
pub fn effect_file_tried(text: &str, path: Option<&Path>, end: Result<(), String>) {
    let (key, name) = key_and_name(text);
    let end = end.and_then(|()| read_effect(text).map_err(|e| e.to_string()));
    let Some(path) = path else {
        return change(|all| {
            let Some(f) = all.iter_mut().find(|f| f.path.is_none() && f.key == key && *f.text == *text) else { return };
            match end {
                Ok(made) => f.made = Some(made),
                Err(e) => f.wrong = Some(e),
            }
        });
    };
    let name = name.unwrap_or_else(|| stem(path));
    change(|all| {
        let twin = all.iter().find(|f| !key.is_empty() && f.key == key && f.path.as_deref().is_some_and(|p| p != path));
        let (key, end) = match twin {
            Some(t) => (String::new(), Err(tf!("It has the same id as {}. Give one of them a different id", t.name))),
            None => (key, end),
        };
        // with another id it is another effect, clips may still use the one before
        let_go(all, path, |f| f.key != key);
        let old = all.iter().position(|f| f.path.as_deref() == Some(path)).map(|i| all.remove(i));
        let new = EffectFile { key, name, text: text.into(), made: None, wrong: None, path: Some(path.into()), asks: false };
        let now = match (end, old) {
            (Ok(made), _) => {
                // the one of the project is still in the project
                all.retain(|f| f.key != new.key);
                EffectFile { made: Some(made), ..new }
            }
            // it goes on as it was until the mistake is repaired
            (Err(e), Some(old)) if old.made.is_some() => EffectFile { wrong: Some(e), ..old },
            (Err(e), _) => EffectFile { wrong: Some(e), ..new },
        };
        all.push(now);
        all.sort_by_key(|f| f.name.to_lowercase());
    });
}

fn stem(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// Nobody could even read this file in the folder. What it was before goes on.
pub fn effect_file_unread(path: &Path, why: String) {
    let here = |f: &EffectFile| f.path.as_deref() == Some(path);
    if all(|a| a.iter().any(|f| here(f) && f.wrong.as_ref() == Some(&why))) {
        return;
    }
    change(|all| match all.iter_mut().find(|f| here(f)) {
        Some(f) => f.wrong = Some(why),
        None => {
            let (key, name, text) = (String::new(), stem(path), "".into());
            all.push(EffectFile { key, name, text, made: None, wrong: Some(why), path: Some(path.into()), asks: false });
        }
    });
}

/// A file is no longer in the folder. Clips that use it keep it until the program ends, and projects have it anyway.
pub fn effect_file_gone(path: &Path) {
    change(|all| let_go(all, path, |_| true));
}
fn let_go(all: &mut Vec<EffectFile>, path: &Path, which: impl Fn(&EffectFile) -> bool) {
    let here = |f: &EffectFile| f.path.as_deref() == Some(path) && which(f);
    all.retain(|f| f.made.is_some() || !here(f));
    all.iter_mut().filter(|f| here(f)).for_each(|f| f.path = None);
}

/// Something saved brings these, and they ask like those of a project. One that is known stays as it is, the open project may use it.
pub fn saved_effect_files(texts: &[Arc<str>]) {
    let new: Vec<_> = texts.iter().filter(|t| effect_file(&key_and_name(t).0).is_none()).cloned().collect();
    bring_effect_files(&new);
}

/// The project that is open now brings these. They wait until somebody has said yes, and then until they were tried.
pub fn bring_effect_files(texts: &[Arc<str>]) {
    // when two have the same id the first one counts, as in `needed_files`
    let new: Vec<_> = texts.iter().rev().map(|t| (key_and_name(t), t.clone())).filter(|((key, _), _)| !key.is_empty()).collect();
    if new.is_empty() {
        return;
    }
    change(|all| {
        for ((key, name), text) in new {
            // one in the folder with a mistake in it does not stand in for the one that works in the project
            let known = |f: &EffectFile| f.key == key && if f.path.is_some() { f.made.is_some() } else { f.text == text };
            if all.iter().any(known) {
                continue;
            }
            all.retain(|f| f.key != key || f.path.is_some());
            let (name, asks) = (name.unwrap_or(key.clone()), !effect_allowed(&text));
            all.push(EffectFile { key, name, text, made: None, wrong: None, path: None, asks });
        }
    });
}

/// The key and the name in a file, also when nothing else in it can be read.
fn key_and_name(text: &str) -> (String, Option<String>) {
    let head: Vec<&str> = head(text).map(|l| l.1).collect();
    let find = |word: &str| Some(head.iter().find_map(|l| l.strip_prefix(word)?.trim_start().strip_prefix(':'))?.trim());
    let front =
        if head.first().is_some_and(|l| l.split_whitespace().take(2).eq(["rustcut", "transition"])) { TURN_FROM_FILE } else { FROM_FILE };
    let key = find("id").filter(|id| good_id(id)).map_or(String::new(), |id| format!("{front}{id}"));
    (key, find("name").map(|n| n.chars().take(60).collect::<String>()).filter(|n| !n.is_empty()))
}

fn good_id(id: &str) -> bool {
    (3..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// The lines at the top, with their numbers and without `//!`.
fn head(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let lines = text.trim_start_matches('\u{feff}').lines().map(str::trim);
    let lines = lines.enumerate().take_while(|(_, l)| l.is_empty() || l.starts_with("//"));
    lines.filter_map(|(i, l)| Some((i + 1, l.strip_prefix("//!")?.trim()))).filter(|l| !l.1.is_empty())
}

/// "a" 5 % min, with what stands in quotes as one word. They keep their first quote.
fn words(line: &str) -> Vec<String> {
    let (mut out, mut word, mut quoted) = (vec![], String::new(), false);
    for c in line.chars() {
        match c {
            '"' if quoted => {
                out.push(std::mem::take(&mut word));
                quoted = false;
            }
            '"' if word.is_empty() => {
                word.push(c);
                quoted = true;
            }
            c if !quoted && (c.is_whitespace() || c == ',') => {
                if !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// Reads all but the shader. What it gives lives as long as the program.
/// ponytail: every version of a file that works stays in memory, that is as much as the file is long
pub fn read_effect(text: &str) -> Result<Made, Wrong> {
    let mut lines = head(text);
    let Some((first, title)) = lines.next() else {
        return Err(Wrong { line: Some(1), says: t!("The first line has to be //! rustcut effect 1, or //! rustcut transition 1").into() });
    };
    let at = |line: usize| move |says: String| Wrong { line: Some(line), says };
    let (turn, version) = match title.split_whitespace().collect::<Vec<_>>()[..] {
        ["rustcut", "effect", v] => (false, v.parse::<u32>()),
        ["rustcut", "transition", v] => (true, v.parse()),
        _ => return Err(at(first)(t!("The first line has to be //! rustcut effect 1, or //! rustcut transition 1").into())),
    };
    if !version.is_ok_and(|v| (1..=NEWEST).contains(&v)) {
        return Err(at(first)(t!("This was made for a newer rustcut").into()));
    }
    if text.len() > FILE_LETTERS {
        return Err(Wrong { line: None, says: t!("The file is too large, the limit is 64 KB").into() });
    }
    let (mut id, mut name, mut search) = (None, None, String::new());
    let (mut values, mut passes, mut room): (Vec<Value>, Vec<(usize, Pass)>, _) = (vec![], vec![], (0, Room::No));
    let (mut ease, mut picture, mut shown) = (Ease::InOut, false, 0.5);
    for (n, line) in lines {
        let wrong = at(n);
        let (word, rest) = line.split_once(':').unwrap_or((line, ""));
        let (word, rest) = (word.trim(), rest.trim());
        let short = |most: usize| (1..=most).contains(&rest.chars().count());
        match word {
            // whoever only looks for the key stops at the first one
            "id" if id.is_some() => return Err(wrong(t!("There is a second id. An effect can only have one").into())),
            "name" if name.is_some() => return Err(wrong(t!("There is a second name. An effect can only have one").into())),
            "id" if good_id(rest) => id = Some(rest),
            "id" => return Err(wrong(t!("The id has 3 to 64 small letters from a to z, figures, - or _").into())),
            "name" if short(60) => name = Some(rest),
            "words" if rest.chars().count() <= 500 => search = rest.into(),
            // for people who read the file
            "by" | "licence" => {}
            "value" if values.len() == VALUES_MOST => return Err(wrong(tf!("There can be {VALUES_MOST} values"))),
            "value" => {
                let v = value(&words(rest)).map_err(&wrong)?;
                if values.iter().any(|o| o.key == v.key) {
                    return Err(wrong(tf!("There are two values called {}", v.key)));
                }
                values.push(v);
            }
            "pass" if passes.len() == PASSES_MOST => return Err(wrong(tf!("There can be {PASSES_MOST} passes"))),
            "pass" => passes.push((n, pass(&words(rest)).map_err(&wrong)?)),
            "room" if !turn => room = (n, room_of(&words(rest)).map_err(&wrong)?),
            "picture" if turn => picture = rest == "yes",
            "ease" if turn => {
                ease = match rest {
                    "linear" => Ease::Linear,
                    "smooth" => Ease::InOut,
                    _ => return Err(wrong(t!("The easing is linear or smooth").into())),
                }
            }
            "shown" if turn => shown = number(rest, 0.0, 100.0).map_err(&wrong)? / 100.0,
            _ => return Err(wrong(tf!("rustcut doesn't understand “{word}” here"))),
        }
    }
    let missing = |what: &str| Wrong { line: Some(first), says: tf!("A line “//! {what}:” is missing below this one", what = what) };
    let (id, name) = (id.ok_or_else(|| missing("id"))?, name.ok_or_else(|| missing("name"))?);
    let length = |key: &str| values.iter().any(|v| v.key == key && v.kind == ValueKind::Number);
    let lengths: &[_] = match room.1 {
        Room::No => &[],
        Room::Soft(l) | Room::Open(l) => l,
    };
    let of_passes = passes.iter().filter_map(|(n, p)| if let PassSize::By(l) = p.size { Some((*n, l)) } else { None });
    if let Some((n, l)) = lengths.iter().map(|l| (room.0, l.0)).chain(of_passes).find(|l| !length(l.1)) {
        return Err(at(n)(tf!("There is no value “{l}” that is a length")));
    }
    if passes.is_empty() {
        passes.push((0, Pass { run: "draw", size: PassSize::Full }));
    }
    let look = EffectKind {
        key: format!("{}{id}", if turn { TURN_FROM_FILE } else { FROM_FILE }).leak(),
        name: foreign(name),
        group: YOURS,
        search: foreign(&search),
        values: values.leak(),
        passes: passes.into_iter().map(|p| p.1).collect::<Vec<_>>().leak(),
        room: room.1,
        shader: text.trim_start_matches('\u{feff}').to_string().leak(),
    };
    Ok(if turn {
        Made::Turn(Box::leak(Box::new(TransKind { look, ease, picture, shown })))
    } else {
        Made::Effect(Box::leak(Box::new(look)))
    })
}

fn number(text: &str, min: f32, max: f32) -> Result<f32, String> {
    match text.trim_end_matches('%').parse::<f32>() {
        Ok(n) if (min..=max).contains(&n) => Ok(n),
        Ok(_) => Err(tf!("{text} is not between {min} and {max}")),
        Err(_) => Err(tf!("“{text}” isn't a number")),
    }
}

fn colour(text: &str) -> Option<[f32; 4]> {
    let hex = text.strip_prefix('#').filter(|h| h.is_ascii() && matches!(h.len(), 6 | 8))?;
    let part = |i: usize| hex.get(i * 2..i * 2 + 2).map_or(Some(255), |h| u8::from_str_radix(h, 16).ok());
    Some([part(0)?, part(1)?, part(2)?, part(3)?].map(|c| c as f32 / 255.0))
}

/// `size  length  max 20  default 5  name "Size"`
fn value(words: &[String]) -> Result<Value, String> {
    const MANY: f32 = 1e6;
    let mut words = words.iter().map(String::as_str).filter(|w| *w != "%").peekable();
    let key = words.next().unwrap_or("");
    let fine = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
    if !key.starts_with(|c: char| c.is_ascii_lowercase()) || !key.chars().all(fine) || key.len() > 32 {
        return Err(t!("A value begins with its word in the shader: small letters from a to z, figures and _").into());
    }
    if [MIX.key, SHOW, "none"].contains(&key) {
        return Err(tf!("“{key}” is taken, choose another word"));
    }
    let key: &'static str = key.to_string().leak();
    let kind = words.next().unwrap_or("");
    let mut v = match kind {
        "number" => Value::number(key, key, 0.0, 1.0, 0.0),
        "percent" => Value::share(key, key, 0.0),
        "length" => Value::length(key, key, 1.0, 0.0),
        "angle" => Value::angle(key, key, 0.0),
        "point" => Value::point(key, key),
        "colour" => Value::colour(key, key, [1.0; 4]),
        "switch" => Value::switch(key, key, false),
        "choice" => {
            let mut of: Vec<&'static str> = vec![];
            while let Some(name) = words.next_if(|w| w.starts_with('"')) {
                of.push(foreign(&name[1..]));
            }
            if !(2..=32).contains(&of.len()) || of.iter().any(|n| !(1..=60).contains(&n.chars().count())) {
                return Err(t!("After “choice” come 2 to 32 names in quotes").into());
            }
            Value::choice(key, key, of.leak())
        }
        _ => return Err(t!("After its word comes the kind: number, percent, length, angle, point, colour, switch or choice").into()),
    };
    let numbers = matches!(v.kind, ValueKind::Number);
    let mut default = None;
    while let Some(word) = words.next() {
        let mut next = || words.next().ok_or_else(|| tf!("After “{word}” something is missing"));
        match word {
            "min" if numbers && !v.length => v.min = number(next()?, -MANY, MANY)? / v.show,
            "max" if numbers => v.max = number(next()?, -MANY, MANY)? / v.show,
            "step" if numbers => v.step = number(next()?, 0.0, MANY)? / v.show,
            "unit" if kind == "number" => v.unit = foreign(next()?.trim_start_matches('"')),
            "name" => v.name = foreign(next()?.trim_start_matches('"')),
            "more" => v.more = true,
            "default" => match v.kind {
                ValueKind::Colour => v.default = colour(next()?).ok_or(t!("A colour is written like #ff8800"))?,
                ValueKind::Point => {
                    (v.default[0], v.default[1]) = (number(next()?, -200.0, 200.0)? / 100.0, number(next()?, -200.0, 200.0)? / 100.0)
                }
                ValueKind::Switch => v.default = [(next()? == "on") as u8 as f32; 4],
                ValueKind::Choice(of) => {
                    let name = next()?.trim_start_matches('"');
                    let i = of.iter().position(|o| *o == name).ok_or_else(|| tf!("“{name}” isn't one of the names"))?;
                    v.default = [i as f32; 4];
                }
                _ => default = Some(next()?),
            },
            _ => return Err(tf!("rustcut doesn't understand “{word}” here", word = word.trim_start_matches('"'))),
        }
    }
    if v.name.is_empty() || v.name.chars().count() > 60 || v.unit.chars().count() > 12 {
        return Err(t!("A name has 1 to 60 letters, a unit up to 12").into());
    }
    if v.min >= v.max {
        return Err(t!("The smallest number has to be less than the largest").into());
    }
    if matches!(v.kind, ValueKind::Number | ValueKind::Angle) {
        let (min, max) = (v.min * v.show, v.max * v.show);
        v.default = [default.map_or(Ok(0f32.clamp(min, max)), |d| number(d, min, max))? / v.show; 4];
    }
    Ok(v)
}

/// `soften half`, `soften by size`
fn pass(words: &[String]) -> Result<Pass, String> {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let (run, size) = match words[..] {
        [run] => (run, PassSize::Full),
        [run, "half"] => (run, PassSize::Half),
        [run, "by", length] => (run, PassSize::By(length.to_string().leak())),
        _ => return Err(t!("A pass is the name of a function, then “half”, or “by” and a length, if it needs less").into()),
    };
    let fine = |c: char| c.is_ascii_alphanumeric() || c == '_';
    if !run.starts_with(|c: char| c.is_ascii_alphabetic()) || !run.chars().all(fine) || run.len() > 40 {
        return Err(tf!("“{run}” can't be the name of a function"));
    }
    Ok(Pass { run: run.to_string().leak(), size })
}

/// `open size 3 blur 1`
fn room_of(words: &[String]) -> Result<Room, String> {
    let mut of = vec![];
    for pair in words.get(1..).unwrap_or(&[]).chunks(2) {
        let [length, times] = pair else { return Err(t!("After each length, say how many times it's needed").into()) };
        of.push((&*length.clone().leak(), number(times, 0.0, 10.0)?));
    }
    match words.first().map(String::as_str) {
        Some("soft") if !of.is_empty() => Ok(Room::Soft(of.leak())),
        Some("open") if !of.is_empty() => Ok(Room::Open(of.leak())),
        _ => Err(t!("Room is “soft” or “open”, then a length and how many times it's needed").into()),
    }
}

impl Project {
    fn keys_from_files(&self) -> std::collections::BTreeSet<&str> {
        let clips = || self.kept_tracks().flat_map(|t| &t.clips);
        let effects = clips().flat_map(|c| &c.effects).chain(clips().filter_map(|c| Some(&c.trans.as_ref()?.look)));
        effects.map(|e| e.kind.as_str()).filter(|k| k.starts_with(FROM_FILE) || k.starts_with(TURN_FROM_FILE)).collect()
    }
    pub(super) fn count_from_files(&self) -> usize {
        self.keys_from_files().len().max(self.effect_files.len())
    }
    /// The files of the effects this project uses, for the project file. One that works here goes first, it may have been
    /// changed. Otherwise the project keeps its own, whatever lies in the folder.
    pub(super) fn needed_files(&self) -> Vec<Arc<str>> {
        let own: Vec<_> = self.effect_files.iter().map(|t| (key_and_name(t).0, t)).collect();
        let find = |key: &str| {
            let (works, not) = match effect_file(key) {
                Some(f) if f.made.is_some() => (Some(f.text), None),
                f => (None, f.map(|f| f.text)),
            };
            works.or_else(|| own.iter().find(|o| o.0 == key).map(|o| o.1.clone())).or(not)
        };
        self.keys_from_files().into_iter().filter_map(find).collect()
    }
    /// Until those that came with it were tried, however many there are. Not for the ui thread.
    pub fn wait_for_effects(&self, stop: &AtomicBool) {
        self.wait_while(NOTHING_HAPPENS, || {
            std::thread::sleep(Duration::from_millis(50));
            !stop.load(Ordering::Relaxed)
        });
    }
    /// Trying each has an end, so it only gives up when nothing has changed for `most`, or `pause` says so.
    fn wait_while(&self, most: Duration, mut pause: impl FnMut() -> bool) {
        let (mut last, mut since) = (effect_files_changed(), Instant::now());
        while self.missing_effects().iter().any(|m| m.1 == Missing::Waits) && since.elapsed() < most && pause() {
            let now = effect_files_changed();
            if now != last {
                (last, since) = (now, Instant::now());
            }
        }
    }
    /// Names of the effects and transitions from files that are not shown.
    pub fn missing_effects(&self) -> Vec<(String, Missing)> {
        let lacks = |key: &str| match effect_file(key) {
            Some(f) if f.made.is_some() => None,
            Some(f) if f.waits() => Some((f.name, Missing::Waits)),
            Some(f) if f.wrong.is_none() => Some((f.name, Missing::Asks)),
            Some(f) => Some((f.name, Missing::Broken)),
            None => Some((key.trim_start_matches("to_").trim_start_matches(FROM_FILE).to_string(), Missing::Broken)),
        };
        self.keys_from_files().into_iter().filter_map(lacks).collect()
    }
    /// The effects it uses and brought along that wait for a yes.
    pub fn strange_effects(&self) -> Vec<EffectFile> {
        if !all(|a| a.iter().any(|f| f.asks)) {
            return vec![];
        }
        self.keys_from_files().into_iter().filter_map(effect_file).filter(|f| f.asks && f.made.is_none() && f.wrong.is_none()).collect()
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Missing {
    /// it is being tried
    Waits,
    /// nobody has said yes to it
    Asks,
    Broken,
}

#[cfg(test)]
#[path = "effect_file_tests.rs"]
mod tests;
