//! One field for everything: commands, all that can be added, the files and clips of the project, settings. Enter does it, the
//! same way its key, its card or a click on it would.
use crate::lang;
use crate::media::{Moment, Sought, footage_fits};
use crate::model::*;
use crate::ui::find_footage::{self, Answer};
use crate::ui::inspector::{Sel, sound};
use crate::ui::layouts::{self, LAYOUTS, Layout};
use crate::ui::library::{
    edits, effects, emoji, folders, freesound, looks, luts, materials, media, shapes, space, text, titles, transitions, visuals, yours,
};
use crate::ui::settings::{self, Section};
use crate::ui::widgets::{self, icons};
use crate::ui::workspace::Panel;
use crate::ui::{
    Action, Editor, Msg, inspector_animation, keys, plugins, reach,
    saved::{self, TextLook},
    speech_files, theme,
};
use eframe::egui::{
    self, Align2, Color32, Key, Modifiers, Painter, Rect, Role, ScrollArea, Sense, TextEdit, TextureHandle, Ui, pos2, vec2,
};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

/// what one finds
#[derive(Clone)]
enum What {
    Panel(Panel),
    Run(Action),
    /// a clip, and where it begins
    Clip(Id, i64),
    /// a marker, and the clip it is on
    Marker(i64, Option<Id>),
    File(Id),
    Effect(effects::Item),
    Edit(&'static Edit),
    /// a ready-made animation
    Motion(MotionKind, When),
    Look(String, Vec<VisualEffect>),
    Lut(String, PathBuf),
    /// out of the library
    Yours(Arc<yours::Kept>),
    Turn(&'static TransKind),
    Text(usize),
    Title(&'static titles::Title),
    /// a style somebody saved
    OwnText(String, Arc<Project>),
    Solid(&'static SolidPreset),
    Shape(&'static ShapePreset),
    Material(&'static MaterialPreset),
    Scene(&'static SpacePreset),
    Layout(&'static Layout),
    Visual(usize),
    Voice(&'static str),
    Plugin(crate::plugins::About),
    Sound(&'static str),
    Emoji(&'static Emoji),
    Setting(Section, String),
    /// what was typed, at freesound.org
    Freesound,
}

/// In this order when two are as good.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Group {
    Commands,
    Clips,
    Markers,
    Files,
    Said,
    Effects,
    Looks,
    Transitions,
    Edits,
    Animations,
    Loops,
    Texts,
    Shapes,
    Materials,
    Space,
    Layouts,
    Visualisers,
    Voices,
    Sounds,
    Emoji,
    Settings,
    Seen,
    Elsewhere,
}

impl Group {
    fn name(self) -> &'static str {
        match self {
            Group::Files => "Files, onto the timeline",
            Group::Texts => "Text styles",
            Group::Space => "3D",
            Group::Voices => "Voices, for the selected clip",
            Group::Sounds => "Sound effects, for the selected clip",
            Group::Commands => "Commands",
            Group::Clips => "Clips on the timeline",
            Group::Markers => "Markers",
            Group::Effects => "Effects",
            Group::Looks => "Looks",
            Group::Edits => "Edits",
            Group::Animations => "Animations",
            Group::Loops => "Looping animations",
            Group::Transitions => "Transitions",
            Group::Shapes => "Shapes",
            Group::Materials => "Materials",
            Group::Layouts => "Layouts",
            Group::Visualisers => "Visualisers",
            Group::Emoji => "Emoji",
            Group::Settings => "Settings",
            Group::Said => "Said in your files",
            Group::Seen => "Seen in your files, the closest there is",
            Group::Elsewhere => "Not here? On the internet",
        }
    }
}

impl What {
    fn group(&self) -> Group {
        match self {
            What::Panel(_) | What::Run(_) => Group::Commands,
            What::Clip(..) => Group::Clips,
            What::Marker(..) => Group::Markers,
            What::File(_) | What::Yours(_) => Group::Files,
            What::Effect(_) => Group::Effects,
            What::Edit(_) => Group::Edits,
            What::Motion(_, When::Loop) => Group::Loops,
            What::Motion(..) => Group::Animations,
            What::Look(..) | What::Lut(..) => Group::Looks,
            What::Turn(_) => Group::Transitions,
            What::Text(_) | What::Title(_) | What::OwnText(..) => Group::Texts,
            What::Shape(_) => Group::Shapes,
            What::Material(_) => Group::Materials,
            What::Scene(_) | What::Solid(_) => Group::Space,
            What::Layout(_) => Group::Layouts,
            What::Visual(_) => Group::Visualisers,
            What::Voice(_) => Group::Voices,
            What::Plugin(_) => Group::Sounds,
            What::Sound(_) => Group::Sounds,
            What::Emoji(_) => Group::Emoji,
            What::Setting(..) => Group::Settings,
            What::Freesound => Group::Elsewhere,
        }
    }
    /// what it is called in the list of those used last, None for what belongs to one project
    fn key(&self, name: &str) -> Option<String> {
        match self {
            What::Clip(..) | What::Marker(..) | What::File(_) | What::Freesound => None,
            What::Run(a) => Some(format!("Run {a:?}")),
            _ => Some(format!("{:?} {name}", self.group())),
        }
    }
}

/// one thing that can be found
struct Entry {
    what: What,
    /// in English when it belongs to rustcut, that is what it is remembered by
    name: String,
    shown: String,
    /// at the right: its key, what kind it is, or where it lies
    hint: String,
    /// the name in small letters, and what it is in English when that is another word
    low: Vec<String>,
    /// what else it is found by, in small letters
    words: String,
}

impl Entry {
    /// something of rustcut, `words` are other words for it
    fn new(what: What, name: &str, words: &[&str], hint: &str) -> Entry {
        let words = words.iter().map(|w| lang::both(w)).collect::<Vec<_>>().join(" ");
        let shown = t!(name).to_string();
        let mut low = vec![lang::low(&shown), lang::low(name)];
        low.dedup();
        Entry { low, words, hint: t!(hint).into(), name: name.into(), shown, what }
    }
    /// something somebody gave a name to
    fn own(what: What, name: String, words: &str, hint: String) -> Entry {
        Entry { low: vec![lang::low(&name)], words: lang::low(words), hint, shown: name.clone(), name, what }
    }
}

/// and what else people call them, the others have a command
const PANELS: [(Panel, &str); 7] = [
    (Panel::Keyframes, "curves graph editor animation dope sheet"),
    (Panel::Mixer, "audio faders volume tracks"),
    (Panel::Library, "effects media browser project bin"),
    (Panel::Source, "viewer monitor clip"),
    (Panel::Player, "preview program monitor viewer"),
    (Panel::Details, "inspector effect controls properties"),
    (Panel::Timeline, "sequence tracks"),
];

fn panels() -> impl Iterator<Item = Entry> {
    PANELS.into_iter().map(|(p, words)| {
        let mut e = Entry::new(What::Panel(p), &(p.name().to_string() + " panel"), &[p.name(), words, "show open"], "");
        e.shown = tf!("{} panel", t!(p.name()));
        e.low.insert(0, lang::low(&e.shown));
        e
    })
}

/// what lies on the timeline, and its markers
fn timeline(p: &Project) -> Vec<Entry> {
    let mut out = vec![];
    let one_line = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    for t in &p.tracks {
        for c in &t.clips {
            let extra = c.words().or(p.media_of(c).map(|m| m.name.as_str())).unwrap_or("");
            let hint = format!("{}, {}", crate::lang::given(&t.name), widgets::clock(p.fps.secs(c.start)));
            out.push(Entry::own(What::Clip(c.id, c.start), one_line(&p.shown(c)), &one_line(extra), hint));
        }
    }
    for (frame, mark, m) in p.marks() {
        let clip = match mark {
            Mark::Line(_) => None,
            Mark::Clip(id, _) => Some(id),
        };
        let name = if m.name.is_empty() { t!("Marker") } else { &m.name };
        let name = if m.note.is_empty() { name.to_string() } else { format!("{name}: {}", one_line(&m.note)) };
        out.push(Entry::own(What::Marker(frame, clip), name, &lang::both("marker"), widgets::clock(p.fps.secs(frame))));
    }
    out.sort_by_key(|e| match e.what {
        What::Clip(_, t) | What::Marker(t, _) => t,
        _ => 0,
    });
    out
}

/// what people from other programs call a setting
const SETTINGS: [(&str, &str); 23] = [
    ("High contrast", "accessibility a11y vision eyes black white theme low vision"),
    (
        "Colours that are easy to tell apart",
        "accessibility color blind colorblind colour blindness deuteranopia protanopia red green scopes",
    ),
    ("Less movement", "accessibility reduced reduce motion animation animations vestibular"),
    ("Size of everything", "accessibility zoom larger bigger text font"),
    ("Everything with the keyboard", "accessibility focus tab without mouse navigation"),
    ("Clips with the keyboard", "accessibility nudge move trim without mouse"),
    ("Screen readers", "accessibility blind narrator nvda jaws voiceover orca speak read aloud"),
    ("Save at least every", "autosave auto-save"),
    ("Size of texts and buttons", "ui interface scale zoom font"),
    ("Accent colour", "theme color"),
    ("Theme", "light mode dark mode bright white black skin"),
    ("Density", "compact spacing rows small dense"),
    ("Snow around New Year", "christmas winter holiday snowflakes off"),
    ("Your defaults", "default values presets start settings of new clips"),
    ("For weak computers", "low end performance slow weak old laptop computer pc memory ram lag speed power saving"),
    ("Preview quality", "playback resolution"),
    ("Smooth before sharp", "playback stutter lag slow adaptive quality"),
    ("Use the graphics card to read videos", "gpu hardware acceleration decoding"),
    ("Sound while moving the playhead", "audio scrubbing"),
    ("Use at most", "cache disk space"),
    ("Show rustcut in Discord", "rpc rich presence status activity"),
    (
        crate::ui::devices::SWITCH,
        "stream deck control surface joystick joypad xbox playstation midi knob fader pedal foot switch shuttle hardware learn",
    ),
    ("Shortcuts", "keyboard keys hotkeys keymap"),
];

/// for the layouts with a small picture in a large one
const SMALL: [&str; 2] = ["picture in picture pip facecam", "layout"];

/// everything there is, `settings` as `settings::all` says it
fn everything(ed: &mut Editor, settings: Vec<(Section, String, String)>) -> Vec<Entry> {
    let mut out: Vec<Entry> = panels().collect();
    let at = ed.in_use();
    for &a in Action::ALL.iter().filter(|a| **a != Action::Search) {
        let all: Vec<String> = keys::of(&ed.settings, a, &at).map(|k| keys::typed_out(k.1)).collect();
        out.push(Entry::new(What::Run(a), a.info().0, &[a.words(), &all.join(" ")], &ed.key(a)));
    }
    out.extend(timeline(&ed.p));
    for m in &ed.p.media {
        let (kind, long) = (t!(media::kind(m)), if m.still { String::new() } else { format!(", {}", widgets::length(m.dur)) });
        let more = format!("{} {} {}", lang::both(media::kind(m)), m.filed.note, folders::path(&ed.p, m.filed.folder));
        out.push(Entry::own(What::File(m.id), m.shown().into(), &more, format!("{kind}{long}")));
    }
    for k in yours::list(ed).iter() {
        out.push(Entry::own(
            What::Yours(k.clone().into()),
            k.media.name.clone(),
            &[lang::both("yours library"), lang::both(k.kind())].join(" "),
            t!("Yours").into(),
        ));
    }
    out.extend(effects::Item::all().map(|i| {
        let (k, more) = (i.kind, i.ready.map_or("", |r| r.search));
        Entry::new(What::Effect(i), i.name(), &[k.group, if i.ready.is_some() { more } else { k.search }, "effect"], k.group)
    }));
    out.extend(Edit::ALL.iter().map(|e| Entry::new(What::Edit(e), e.name, &[e.search, "edit combo amv montage velocity beat"], e.hint)));
    let ins = MotionKind::IN.iter().map(|k| (*k, When::In, t!("Comes in")));
    for (kind, when, hint) in ins.chain(MotionKind::LOOP.iter().map(|k| (*k, When::Loop, t!("All the time")))) {
        let words = if kind.info().letters { t!("animation motion text title letters") } else { t!("animation motion") };
        out.push(Entry::new(What::Motion(kind, when), kind.info().name, &[words], hint));
    }
    for l in Look::ALL {
        out.push(Entry::new(What::Look(l.key.into(), l.effects()), l.name, &[l.group, l.search, "look filter"], l.group));
    }
    for item in saved::all::<Vec<VisualEffect>>(&ed.ctx).iter() {
        let (key, effects) = looks::mine(item);
        out.push(Entry::own(What::Look(key, effects), item.name.clone(), &lang::both("yours saved look preset"), t!("Yours").into()));
    }
    for (name, path) in luts::all(ed) {
        out.push(Entry::own(What::Lut(name.clone(), path), name, &lang::both("lut look cube grade"), "LUT".into()));
    }
    out.extend(TransKind::every().map(|k| Entry::new(What::Turn(k), k.look.name, &[k.look.search, "transition"], k.look.group)));
    out.extend(text::styles().iter().enumerate().map(|(i, s)| Entry::new(What::Text(i), s.0, &[&s.1.text, "text title style"], "")));
    out.extend(titles::TITLES.iter().map(|t| Entry::new(What::Title(t), t.name, &[t.search, "text title style"], "Animated")));
    for item in saved::all::<TextLook>(&ed.ctx).iter() {
        let what = What::OwnText(item.name.clone(), Arc::new(item.what.0.clone()));
        out.push(Entry::own(what, item.name.clone(), &lang::both("yours saved text title style"), t!("Yours").into()));
    }
    out.extend(SHAPE_PRESETS.iter().map(|s| Entry::new(What::Shape(s), s.name, &[s.search, "shape"], "")));
    for m in &MATERIAL_PRESETS {
        out.push(Entry::new(What::Material(m), m.name, &[m.kind().name, m.search, "material background"], m.kind().name));
    }
    out.extend(SPACE_PRESETS.iter().map(|s| Entry::new(What::Scene(s), s.name, &[s.search, "3d space"], "Scene")));
    out.extend(SOLID_PRESETS.iter().map(|s| Entry::new(What::Solid(s), s.name, &[s.search, "3d thick title text"], "Thick")));
    for l in &LAYOUTS {
        let small: &[&str] = if l.name.starts_with("Small") { &SMALL } else { &[t!("split screen"), "layout"] };
        out.push(Entry::new(What::Layout(l), l.name, &[&[l.hint], small].concat(), ""));
    }
    let visuals = visuals::styles();
    out.extend(
        visuals.iter().enumerate().map(|(i, v)| Entry::new(What::Visual(i), v.0, &["visualiser visualizer music sound spectrum"], "")),
    );
    out.extend(voices().map(|v| Entry::new(What::Voice(v), v, &["voice changer sound"], "")));
    for (group, names) in GROUPS {
        let hint = |n: &str| Fx::by_name(n).map_or("", |f| f.hint());
        out.extend(names.iter().map(|n| Entry::new(What::Sound(n), n, &[group, hint(n), "sound effect audio"], group)));
    }
    for a in plugins::all() {
        let hint = format!("{}, {}", a.maker, plugins::kind(&a));
        // stays English
        let words = lang::low(&format!("{hint} plugin vst sound effect"));
        out.push(Entry::own(What::Plugin(a.clone()), a.name, &words, hint));
    }
    let all = crate::model::emoji().iter();
    out.extend(all.map(|e| {
        let mut found = Entry::new(What::Emoji(e), &capital(e.name), &[&e.found_by(), e.sign, "emoji"], e.group);
        found.shown = e.shown();
        found.low.insert(0, lang::low(&found.shown));
        found
    }));
    out.push(Entry::new(What::Freesound, "Search sounds at freesound.org", &[], ""));
    for (section, name, about) in settings {
        let words = SETTINGS.iter().find(|s| s.0 == name).map_or("", |s| s.1);
        out.push(Entry::new(What::Setting(section, name.clone()), &name, &[words, &about], ""));
    }
    out
}

fn split(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}

/// How well this fits, 0 is best. None when a word is nowhere in it.
fn fit(e: &Entry, whole: &str) -> Option<u32> {
    let command = e.what.group() == Group::Commands;
    let word = |w: &str| {
        let (mut best, begins) = (None, |text: &str| split(text).any(|t| t.starts_with(w)));
        let mut say = |n: u32, yes: bool| best = best.or(yes.then_some(n));
        // what people call a command elsewhere is as good as its name
        say(2, command && split(&e.words).any(|t| t == w));
        say(3, e.low.iter().any(|l| begins(l)));
        say(4, split(&e.words).chain(e.words.split_whitespace()).any(|t| t == w));
        say(5, begins(&e.words));
        // a letter or two are in the middle of everything
        say(6, w.chars().count() > 2 && e.low.iter().any(|l| l.contains(w)));
        // signs, like those of emoji and of keys
        say(6, !w.chars().all(char::is_alphanumeric) && e.words.contains(w));
        best
    };
    let all = whole.split_whitespace().try_fold(0, |worst, w| Some(worst.max(word(w)?)))?;
    let n = match e.what {
        _ if e.low.iter().any(|l| l == whole) => 1,
        // the plain one of several: "blur" is the Gaussian one
        What::Effect(i) if i.ready.is_none() && i.kind.key == whole => 1,
        _ if e.low.iter().any(|l| l.starts_with(whole)) => 2,
        _ if whole.contains(' ') && e.words.contains(whole) => 3,
        _ => all,
    };
    // who types a word that is a command wants that, rather than an effect that has the same name
    Some(n - command as u32)
}

/// How many letters are wrong, missing, too many or swapped until `typed` is how `word` begins.
fn wrong(typed: &[char], word: &str) -> usize {
    let word: Vec<char> = word.chars().take(typed.len() + 2).collect();
    let (mut before, mut last): (Vec<usize>, Vec<usize>) = (vec![], (0..=word.len()).collect());
    for i in 1..=typed.len() {
        let mut row = vec![i];
        for j in 1..=word.len() {
            let same = typed[i - 1] == word[j - 1];
            let mut n = (last[j - 1] + !same as usize).min(last[j] + 1).min(row[j - 1] + 1);
            if i > 1 && j > 1 && typed[i - 1] == word[j - 2] && typed[i - 2] == word[j - 1] {
                n = n.min(before[j - 2] + 1);
            }
            row.push(n);
        }
        before = std::mem::replace(&mut last, row);
    }
    last.into_iter().min().unwrap_or(usize::MAX)
}

/// The same with typing mistakes, for when nothing fits as it is written.
fn nearly(e: &Entry, whole: &str) -> Option<u32> {
    whole.split_whitespace().try_fold(0, |sum, w| {
        let w: Vec<char> = w.chars().collect();
        let most = [0, 1, 2][(w.len() / 4).min(2)];
        let long = |t: &&str| t.chars().count() + most >= w.len();
        let close = |text: &str| split(text).filter(long).map(|t| wrong(&w, t)).min().filter(|n| *n <= most);
        let n = e.low.iter().filter_map(|l| close(l)).min().map(|n| 2 * n).or(close(&e.words).map(|n| 2 * n + 1))?;
        Some(sum + n as u32)
    })
}

/// a line of the list
#[derive(Clone, Copy, PartialEq, Debug)]
enum Line {
    Head(&'static str),
    Hit(usize),
    /// something that was said, by its place in the list of those
    Quote(usize),
    /// there are files nobody has listened to
    Unheard,
    /// something that is seen in a file, by its place in the answer
    Moment(usize),
    /// nobody has asked yet that files are looked through
    Unseen,
    /// so many more in this group
    More(Group, usize),
}

/// as many of a group are shown until somebody wants to see the others
const FEW: usize = 5;
/// letters of a description, a shorter one means nothing
const LEAST: usize = 3;

/// How well a sentence fits. Who types one word more likely means a thing that is called so, and a sentence comes before those
/// that only have to do with it. Several words that were said in a row are rarely anything else.
fn said_fits(whole: &str, first: &Quote) -> u32 {
    match (whole.contains(' '), first.whole) {
        (true, _) => 3,
        (_, true) => 4,
        _ => 6,
    }
}

/// The lines for what was typed. `said` are the sentences with it, and whether there are files nobody has listened to. `last` are
/// the ones used last, `open` the groups that show everything.
/// `seen`: how many moments come closest to it, None when nobody has looked through the files.
fn find(all: &[Entry], typed: &str, said: (&[Quote], bool), seen: Option<usize>, last: &[String], open: &BTreeSet<Group>) -> Vec<Line> {
    let whole = lang::low(typed.trim());
    let mut out = vec![];
    // the later it was used the smaller, so the last one comes first
    let used = |e: &Entry| e.what.key(&e.name).and_then(|k| last.iter().position(|l| *l == k)).unwrap_or(last.len());
    // it is there whatever was typed, and always last
    let sounds = all.iter().position(|e| matches!(e.what, What::Freesound));
    if whole.is_empty() {
        let mut recent: Vec<(usize, usize)> = all.iter().enumerate().map(|(i, e)| (used(e), i)).filter(|r| r.0 < last.len()).collect();
        recent.sort();
        if !recent.is_empty() {
            out.push(Line::Head(t!("Recently used")));
            out.extend(recent.into_iter().map(|r| Line::Hit(r.1)));
        }
        out.push(Line::Head(Group::Commands.name()));
        let commands = |panel: bool| {
            let mine = move |e: &Entry| e.what.group() == Group::Commands && matches!(e.what, What::Panel(_)) == panel;
            all.iter().enumerate().filter(move |(_, e)| mine(e)).map(|(i, _)| Line::Hit(i))
        };
        out.extend(commands(false).chain(commands(true)));
        return out;
    }
    let rate = |fit: fn(&Entry, &str) -> Option<u32>| -> Vec<(u32, usize, usize)> {
        let mut hits: Vec<_> =
            all.iter().enumerate().filter(|(i, _)| Some(*i) != sounds).filter_map(|(i, e)| Some((fit(e, &whole)?, used(e), i))).collect();
        // somebody who used it before means it again rather than something new that fits a little better
        hits.iter_mut().filter(|h| h.1 < last.len()).for_each(|h| h.0 = h.0.saturating_sub(1));
        hits.sort();
        hits
    };
    let mut hits = rate(fit);
    // several words that are nowhere are a description and no slip of the finger
    if hits.is_empty() && said.0.is_empty() && !(seen.is_some_and(|n| n > 0) && whole.contains(' ')) {
        hits = rate(nearly);
        // the closest ones only, or a slip of the finger finds half of the emoji
        let best = hits.first().map_or(0, |h| h.0);
        hits.retain(|h| h.0 <= best + 1);
    }
    let mut groups: Vec<(u32, Group)> = vec![];
    for (n, _, i) in &hits {
        let g = all[*i].what.group();
        if !groups.iter().any(|o| o.1 == g) {
            groups.push((*n, g));
        }
    }
    groups.extend(said.0.first().map(|q| (said_fits(&whole, q), Group::Said)));
    groups.sort();
    for (_, g) in &groups {
        let mine: Vec<Line> = match g {
            Group::Said => (0..said.0.len()).map(Line::Quote).collect(),
            _ => hits.iter().map(|h| h.2).filter(|i| all[*i].what.group() == *g).map(Line::Hit).collect(),
        };
        // one more line that says "1 more" would be no shorter. Nobody would scroll down to find that files can be listened to
        let few = if groups.len() == 1 && !said.1 || open.contains(g) || mine.len() == FEW + 1 { mine.len() } else { FEW };
        out.push(Line::Head(g.name()));
        out.extend(mine.iter().take(few));
        if mine.len() > few {
            out.push(Line::More(*g, mine.len() - few));
        }
        if *g == Group::Said && said.1 {
            out.push(Line::Unheard);
        }
    }
    // There is always something that comes closest. Behind all that fits by its name, so nothing moves when it comes a moment later
    if let Some(n) = seen.filter(|n| *n > 0) {
        out.push(Line::Head(Group::Seen.name()));
        out.extend((0..n.min(FEW)).map(Line::Moment));
        if n > FEW {
            out.push(Line::More(Group::Seen, n - FEW));
        }
    }
    if said.1 && said.0.is_empty() {
        out.extend([Line::Head(Group::Said.name()), Line::Unheard]);
    }
    if seen.is_none() {
        out.extend([Line::Head(Group::Seen.name()), Line::Unseen]);
    }
    if let Some(i) = sounds {
        out.extend([Line::Head(Group::Elsewhere.name()), Line::Hit(i)]);
    }
    out
}

/// All that was said in a project, looked up beside the window: with ten hours of it that takes a moment.
struct Talks {
    p: Arc<Project>,
    all: AllSaid,
    places: Places,
    unheard: usize,
}

#[derive(Default)]
pub struct Search {
    typed: String,
    /// made when it opens, and again when the project is another one
    all: Vec<Entry>,
    of: Option<Arc<Project>>,
    /// those of the project before, until the new ones are there
    talks: Option<Talks>,
    quotes: Vec<Quote>,
    lines: Vec<Line>,
    open: BTreeSet<Group>,
    /// what is seen in the files, None while nobody has looked or there are none
    footage: Option<Answer>,
    moments: Vec<(Moment, Media)>,
    /// the answer that `moments` are from
    shown: usize,
    /// there is something to look through, and nobody has asked for it
    offers: bool,
    /// the line Enter is for
    at: usize,
    seen: bool,
}

/// how high a line is, and one with a sentence
const HIGH: f32 = 30.0;
const TALL: f32 = 46.0;
const HEAD: f32 = 24.0;

impl Search {
    fn again(&mut self, last: &[String]) {
        let talks = self.talks.as_ref();
        self.quotes = talks.map_or(vec![], |t| t.places.once(t.all.find(&self.typed)));
        let said = (&self.quotes[..], talks.is_some_and(|t| t.unheard > 0));
        let some = self.typed.trim().chars().count() >= LEAST;
        let seen = if self.footage.is_some() && some { Some(self.moments.len()) } else { (!self.offers || !some).then_some(0) };
        self.lines = find(&self.all, &self.typed, said, seen, last, &self.open);
    }
    /// The project is another one. What was said in it comes a moment later.
    fn listen(&mut self, ed: &Editor) {
        let p = ed.p.clone();
        ed.spawn_here(move || {
            let (all, places, unheard) = (AllSaid::new(&p), Places::new(&p), crate::speech::unheard_files(&p).len());
            Msg::Do(Box::new(move |ed| {
                let Some(s) = ed.search.as_mut().filter(|s| s.of.as_ref().is_some_and(|o| Arc::ptr_eq(o, &p))) else { return };
                // who has not chosen a line yet stays on the first
                let was = s.lines.get(s.at).copied().filter(|_| s.at > 1);
                s.talks = Some(Talks { p, all, places, unheard });
                s.again(&ed.settings.searched);
                s.at = was.and_then(|w| s.lines.iter().position(|l| *l == w)).unwrap_or(0);
                s.step(0);
            }))
        });
    }
    /// Ask what comes closest to what was typed, and show it once that is known.
    fn look(&mut self, ed: &Editor) {
        let (words, Some(a)) = (self.typed.trim(), &mut self.footage) else { return };
        if words.chars().count() >= LEAST {
            a.ask(ed, |ed| ed.search.as_mut()?.footage.as_mut(), &Sought::Words(words.into()), true);
        }
        if a.edition != self.shown {
            self.take_moments(ed);
        }
    }
    fn take_moments(&mut self, ed: &Editor) {
        let Some(a) = &self.footage else { return };
        self.shown = a.edition;
        self.moments = a.found.iter().filter_map(|f| Some((f.clone(), ed.media_of_moment(f)?.clone()))).collect();
        // who has not chosen a line yet stays on the first
        let at = self.lines.get(self.at).copied().filter(|_| self.at > 1);
        self.again(&ed.settings.searched);
        self.at = at.and_then(|l| self.lines.iter().position(|o| *o == l)).unwrap_or(0);
        self.step(0);
    }
    /// to the next line somebody can choose, `by` lines on
    fn step(&mut self, by: i64) {
        let can: Vec<usize> = (0..self.lines.len()).filter(|i| !matches!(self.lines[*i], Line::Head(_))).collect();
        let now = can.iter().position(|i| *i >= self.at).unwrap_or(0) as i64;
        self.at = can.get((now + by).clamp(0, (can.len() as i64 - 1).max(0)) as usize).copied().unwrap_or(0);
    }
    /// to the first line of the next group or the one before
    fn jump(&mut self, on: bool) {
        let mut heads = (0..self.lines.len()).filter(|i| matches!(self.lines[*i], Line::Head(_)));
        let to = if on { heads.find(|i| *i > self.at) } else { heads.rfind(|i| *i + 1 < self.at) };
        self.at = to.map_or(self.at, |i| i + 1);
    }
    /// how high the lines before this one are
    fn top(&self, line: usize) -> f32 {
        self.lines[..line].iter().map(high).sum()
    }
}

fn high(l: &Line) -> f32 {
    match l {
        Line::Head(_) => HEAD,
        Line::Quote(_) | Line::Moment(_) => TALL,
        _ => HIGH,
    }
}

/// the window, open while `ed.search` is there
pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    let Some(mut s) = ed.search.take() else { return };
    let back_again = !s.seen && ed.quoted.is_some();
    if let Some(old) = ed.quoted.take_if(|_| back_again) {
        s = Search { seen: false, ..old };
    }
    // the key that opened it closes it
    let own: Vec<&str> = keys::of(&ed.settings, Action::Search, &[]).map(|k| k.1).collect();
    let again = |e: &egui::Event, m| keys::typed(e, m).is_some_and(|(m, k)| own.contains(&&*keys::write(m, k)));
    let mut close = s.seen && ctx.input(|i| i.events.iter().any(|e| again(e, i.modifiers)));
    let take = |m, key| ctx.input_mut(|i| i.count_and_consume_key(m, key)) as i64;
    let none = Modifiers::NONE;
    close |= take(none, Key::Escape) > 0;
    let enter = take(none, Key::Enter) > 0;
    let by = take(none, Key::ArrowDown) - take(none, Key::ArrowUp) + 8 * (take(none, Key::PageDown) - take(none, Key::PageUp));
    reach::keep_tab(ctx);
    // the one with Shift first, or the other takes both
    let (back, on) = (take(Modifiers::SHIFT, Key::Tab) > 0, take(none, Key::Tab) > 0);
    let mut chosen = None;
    let wide = (ctx.content_rect().width() - 64.0).clamp(220.0, 600.0);
    let r = widgets::modal(ctx, "search", wide, |ui| {
        let new = !s.seen;
        if s.of.as_ref().is_none_or(|p| !Arc::ptr_eq(p, &ed.p)) {
            let settings = settings::all(ed, ui);
            s.all = everything(ed, settings);
            s.of = Some(ed.p.clone());
            s.listen(ed);
            let looks = ed.finds_footage();
            s.offers = !looks && ed.p.media.iter().any(footage_fits);
            if !looks {
                s.footage = None;
            } else if s.footage.is_none() {
                s.footage = Some(Answer::default());
            }
            s.again(&ed.settings.searched);
        }
        let hint = t!("Search commands, effects, clips, settings, or what was said");
        let r = ui.add(
            TextEdit::singleline(&mut s.typed)
                .id(egui::Id::unique("search field"))
                .font(theme::strong(theme::TITLE))
                .hint_text(hint)
                .desired_width(f32::INFINITY)
                .margin(8.0),
        );
        if !r.has_focus() {
            r.request_focus();
        }
        if back_again {
            // typing replaces what was searched before
            let mut state = egui::text_edit::TextEditState::load(ui.ctx(), r.id).unwrap_or_default();
            let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(s.typed.chars().count()));
            state.cursor.set_char_range(Some(all));
            state.store(ui.ctx(), r.id);
        }
        if r.changed() || new && !back_again {
            s.open.clear();
            s.again(&ed.settings.searched);
            s.at = 0;
            s.step(0);
        }
        s.look(ed);
        if by != 0 {
            s.step(by);
        }
        if on || back {
            s.jump(on);
        }
        ui.add_space(6.0);
        let room = (ctx.content_rect().height() - 190.0).clamp(HIGH * 2.0, 440.0);
        let area = ui.allocate_exact_size(vec2(ui.available_width(), room), Sense::hover()).0;
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(area));
        let moved = r.changed() || new || by != 0 || on || back;
        chosen = list(ed, &mut inner, &mut s, moved);
        ui.add_space(6.0);
        ui.weak(t!("Up and Down to choose, Enter to run it, Tab for the next group"));
        if enter {
            chosen = Some(s.at);
        }
        if chosen.is_some() || close {
            // or the next key would still go to a field that is not there any more
            r.surrender_focus();
        }
    });
    s.seen = true;
    match chosen.and_then(|i| s.lines.get(i).copied()) {
        Some(Line::Hit(i)) => {
            let e = &s.all[i];
            if matches!(e.what, What::Freesound) {
                return freesound::look_for(ed, &s.typed);
            }
            remember(ed, e);
            return run(ed, e);
        }
        Some(Line::Quote(i)) => {
            if let Some(t) = &s.talks {
                go_to(ed, t, &s.quotes[i]);
            }
            ed.quoted = Some(s);
            return;
        }
        Some(Line::Unheard) => return speech_files::open(ed),
        Some(Line::Moment(i)) => {
            ed.show_moment(&s.moments[i].0);
            ed.quoted = Some(s);
            return;
        }
        Some(Line::Unseen | Line::More(Group::Seen, _)) => return ed.find_footage(Some(s.typed)),
        Some(Line::More(g, _)) => {
            s.open.insert(g);
            s.again(&ed.settings.searched);
        }
        _ => {}
    }
    if !close && !r.should_close() {
        ed.search = Some(s);
    }
}

/// The lines, only those on screen are drawn. Says which one was clicked.
fn list(ed: &mut Editor, ui: &mut Ui, s: &mut Search, moved: bool) -> Option<usize> {
    let (mut hit, mut left) = (None, 2);
    // a mouse that only lies there does not choose anything
    let mouse = ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO);
    ScrollArea::vertical().auto_shrink(false).show_viewport(ui, |ui, view| {
        let wide = ui.available_width() - 10.0;
        ui.set_height(s.top(s.lines.len()));
        let from = ui.max_rect().min;
        if moved {
            // with the heading above it
            let first = s.at > 0 && matches!(s.lines[s.at - 1], Line::Head(_));
            let top = s.top(s.at) - if first { HEAD } else { 0.0 };
            ui.scroll_to_rect(Rect::from_min_max(from + vec2(0.0, top), from + vec2(wide, s.top(s.at) + HIGH)), None);
        }
        let mut y = 0.0;
        for n in 0..s.lines.len() {
            let line = s.lines[n];
            let rect = Rect::from_min_size(from + vec2(0.0, y), vec2(wide, high(&line)));
            y += rect.height();
            if y < view.top() || y - rect.height() > view.bottom() {
                continue;
            }
            let name = match line {
                Line::Head(name) => {
                    ui.painter().text(rect.left_bottom() + vec2(8.0, -5.0), Align2::LEFT_BOTTOM, t!(name), theme::SMALL, theme::DIM);
                    continue;
                }
                Line::Hit(i) => s.all[i].shown.clone(),
                Line::Quote(i) => s.talks.as_ref().map_or(String::new(), |t| t.p.quoted(&s.quotes[i]).concat()),
                Line::Moment(i) => s.moments[i].1.shown().to_string(),
                Line::Unseen => t!("Find moments by describing what is seen in them").to_string(),
                Line::Unheard => unheard(ed, s.talks.as_ref().map_or(0, |t| t.unheard)),
                Line::More(_, n) => tf!("{n} more"),
            };
            let r = ui.interact(rect, ui.scope_id().with(n), Sense::click());
            r.widget_info(|| egui::WidgetInfo::selected(Role::Button, true, n == s.at, &name));
            if r.hovered() && mouse {
                s.at = n;
            }
            if r.clicked() {
                hit = Some(n);
            }
            if n == s.at {
                ui.painter().rect_filled(rect, theme::ROUND, theme::ON);
            }
            if let (Line::Quote(i), Some(t)) = (line, &s.talks) {
                sentence(ed, ui.painter(), rect, t, &s.quotes[i]);
                continue;
            }
            if let Line::Moment(i) = line {
                let mut st = std::mem::take(&mut ed.footage);
                seen(ed, &mut st, ui.painter(), rect, &s.moments[i]);
                ed.footage = st;
                continue;
            }
            if let Line::Unheard | Line::Unseen = line {
                let sign = if line == Line::Unheard { icons::WAVEFORM } else { icons::BINOCULARS };
                icons::paint(ui.painter(), rect.min + vec2(29.5, 15.0), sign, icons::SIZE, theme::DIM, false);
                widgets::elide(ui.painter(), rect.left_center() + vec2(64.0, 0.0), wide - 74.0, &name, theme::BODY, theme::TEXT);
                continue;
            }
            let Line::Hit(i) = line else {
                ui.painter().text(rect.left_center() + vec2(64.0, 0.0), Align2::LEFT_CENTER, name, theme::BODY, theme::DIM);
                continue;
            };
            let pic = Rect::from_min_size(rect.min + vec2(8.0, 3.0), vec2(43.0, 24.0));
            picture(ed, ui, pic, &s.all[i].what, &mut left);
            let e = &s.all[i];
            let can = !matches!(e.what, What::Run(a) if !ed.can(a));
            let hint = widgets::elided(ui.painter(), wide * 0.4, &e.hint, theme::SMALL, theme::DIM);
            let start = rect.right() - 10.0 - hint.size().x;
            ui.painter().galley(pos2(start, rect.center().y - hint.size().y / 2.0), hint, theme::DIM);
            let at = rect.left_center() + vec2(64.0, 0.0);
            widgets::elide(ui.painter(), at, start - 10.0 - at.x, &e.shown, theme::BODY, if can { theme::TEXT } else { theme::DIM });
        }
    });
    hit
}

fn unheard(ed: &Editor, n: usize) -> String {
    match ed.speech.files.left() {
        0 => tf!("Recognise speech in files nobody has listened to yet: {n}"),
        left => tf!("Recognising speech, files left: {left}"),
    }
}

/// Where Enter goes from here with something that was said: which of its places is the next one.
fn next(ed: &Editor, places: &[Site]) -> Option<usize> {
    let on = places.iter().position(|s| s.line != ed.p.open || s.at > ed.head());
    on.or((!places.is_empty()).then_some(0))
}

fn go_to(ed: &mut Editor, t: &Talks, q: &Quote) {
    let places = t.places.of(q);
    let Some(i) = next(ed, &places) else {
        return ed.source_show(q.media, q.start as f64 / 1000.0, t.p.sentence_part(q));
    };
    if places[i].line != ed.p.open {
        ed.open_line(places[i].line);
    }
    if places.len() > 1 {
        let n = i + 1;
        ed.say(tf!("Use {n} of {}", places.len()));
    }
    go(ed, places[i].at, Some(places[i].clip));
}

/// the words that were typed among those around them, and below which file it is and where it is used
fn sentence(ed: &Editor, paint: &Painter, rect: Rect, t: &Talks, q: &Quote) {
    let Some(m) = t.p.media(q.media) else { return };
    let secs = q.start as f64 / 1000.0;
    let pic = Rect::from_min_size(rect.min + vec2(8.0, 11.0), vec2(43.0, 24.0));
    match ed.strip_of(m).filter(|s| s.aspect > 0.0) {
        Some(s) => still(paint, pic, s, secs),
        None => icons::paint(paint, pic.center(), icons::WAVEFORM, icons::SIZE, theme::DIM, false),
    }
    let (left, wide) = (rect.left() + 64.0, rect.width() - 74.0);
    let [before, hit, after] = t.p.quoted(q);
    let mut job = egui::text::LayoutJob::default();
    for (text, font, color) in
        [(before, theme::BODY, theme::DIM), (hit, theme::strong(theme::BODY.size), theme::TEXT), (after, theme::BODY, theme::DIM)]
    {
        job.append(&text, 0.0, egui::TextFormat { font_id: font, color, valign: egui::Align::Center, ..Default::default() });
    }
    job.wrap = egui::text::TextWrapping::truncate_at_width(wide);
    let g = paint.layout_job(job);
    paint.galley(pos2(left, rect.top() + 15.0 - g.size().y / 2.0), g, theme::DIM);

    let places = t.places.of(q);
    let time = |s: &Site| {
        let fps = t.p.media(s.line).and_then(|m| m.line.as_ref()).filter(|_| s.line != t.p.open).map_or(t.p.fps, |l| l.0.fps);
        widgets::clock(fps.secs(s.at))
    };
    let place = match next(ed, &places).map(|i| (places.len(), &places[i])) {
        None => t!("Not on the timeline").to_string(),
        Some((_, s)) if s.line != t.p.open => tf!("In “{}” at {}", t.p.media(s.line).map_or("".into(), |m| m.shown()), time(s)),
        Some((1, s)) => tf!("On the timeline at {}", time(s)),
        Some((n, s)) => tf!("{n} times on the timeline, next at {}", time(s)),
    };
    let place = widgets::elided(paint, wide * 0.6, &place, theme::SMALL, theme::DIM);
    let (start, y) = (rect.right() - 10.0 - place.size().x, rect.top() + 33.0);
    paint.galley(pos2(start, y - place.size().y / 2.0), place, theme::DIM);
    let time = widgets::elided(paint, 80.0, &format!(", {}", widgets::clock(secs)), theme::SMALL, theme::DIM);
    let name = widgets::elided(paint, start - 12.0 - left - time.size().x, &m.shown(), theme::SMALL, theme::DIM);
    let at = pos2(left, y - name.size().y / 2.0);
    paint.galley(at + vec2(name.size().x, 0.0), time, theme::DIM);
    paint.galley(at, name, theme::DIM);
}

/// a moment with its picture, file and time
fn seen(ed: &Editor, st: &mut find_footage::State, paint: &Painter, rect: Rect, (f, m): &(Moment, Media)) {
    let pic = Rect::from_min_size(rect.min + vec2(8.0, 3.0), vec2(71.0, 40.0));
    st.picture(ed, paint, pic, m, f.at);
    let (left, wide) = (pic.right() + 12.0, rect.right() - pic.right() - 22.0);
    widgets::elide(paint, pos2(left, rect.top() + 15.0), wide, &m.shown(), theme::BODY, theme::TEXT);
    let time = if m.still { t!("Picture").to_string() } else { tf!("{} to {}", widgets::clock(f.from), widgets::clock(f.to)) };
    widgets::elide(paint, pos2(left, rect.top() + 33.0), wide, &time, theme::SMALL, theme::DIM);
}

/// What it looks like, the same pictures as on its card. They are made one after the other.
fn picture(ed: &mut Editor, ui: &Ui, rect: Rect, what: &What, left: &mut u32) {
    let paint = &ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let icon = |sign: &str| icons::paint(paint, rect.center(), sign, icons::SIZE, theme::DIM, false);
    let show = |tex: Option<TextureHandle>| {
        let Some(t) = tex else {
            paint.rect_filled(rect, theme::ROUND, theme::BACK);
            return;
        };
        let k = (rect.size() / t.resolution_vec2()).min_elem();
        let uv = Rect::from_min_max(egui::Pos2::ZERO, pos2(1.0, 1.0));
        paint.image(t.id(), Rect::from_center_size(rect.center(), t.resolution_vec2() * k), uv, Color32::WHITE);
    };
    match what {
        What::Panel(_) => icon(icons::LAYOUT),
        What::Run(_) => icon(icons::CARET_RIGHT),
        What::Setting(..) => icon(icons::GEAR_SIX),
        What::Marker(..) => icon(icons::FLAG_PENNANT),
        What::Sound(_) => icon(icons::EQUALIZER),
        What::Voice(v) => icon(sound::sign(v)),
        What::Plugin(_) => icon(icons::EQUALIZER),
        What::Lut(..) => icon(icons::PALETTE),
        What::Freesound => icon(icons::MAGNIFYING_GLASS),
        What::Clip(id, _) => {
            let p = ed.p.clone();
            let Some(c) = p.clip(*id) else { return };
            match ed.strip(c) {
                Some(s) if s.aspect > 0.0 => still(paint, rect, s, c.moment(c.len as f64 / 3.0, p.fps)),
                _ if matches!(c.kind, Kind::Text(_)) => icon(icons::TEXT_T),
                _ if p.sounds(c) => icon(icons::WAVEFORM),
                _ => icon(icons::FILM_STRIP),
            }
        }
        What::File(id) => {
            let p = ed.p.clone();
            p.media(*id).into_iter().for_each(|m| media::picture(ed, paint, rect, m, None));
        }
        What::Yours(k) => yours::picture(ed, paint, rect, k, 0.0),
        What::Effect(i) => {
            effects::film(ed);
            let what = effects::example(i.kind).unwrap_or_else(|| i.shown(ed));
            show(effects::still(ed, ui, i.name(), &what, left));
        }
        What::Edit(e) => {
            effects::film(ed);
            show(edits::picture(ed, ui, e, false, left));
        }
        What::Motion(kind, when) => inspector_animation::sketch(ui, rect, *kind, *when, ed.p.fps),
        What::Look(key, all) => {
            effects::film(ed);
            show(effects::still(ed, ui, &format!("look {key}"), all, left));
        }
        What::Turn(k) => show(transitions::small(ed, ui, k, left)),
        What::Text(i) => {
            paint.rect_filled(rect, theme::ROUND, theme::STAGE);
            let tex = text::pictures(ed, ui).get(i).cloned();
            show(tex);
        }
        What::Title(t) => {
            paint.rect_filled(rect, theme::ROUND, theme::STAGE);
            show(titles::picture(ed, ui, t, false, left));
        }
        What::OwnText(name, look) => {
            paint.rect_filled(rect, theme::ROUND, theme::LINE);
            show(text::saved_picture(ed, ui, name, look));
        }
        What::Shape(s) => {
            paint.rect_filled(rect, theme::ROUND, theme::STAGE);
            show(Some(shapes::picture(ed, ui, s, false)));
        }
        What::Material(m) => show(materials::still(ed, ui, m, left)),
        What::Scene(s) => show(space::scene_picture(ed, ui, s, left)),
        What::Solid(s) => show(space::solid_picture(ed, ui, s, left)),
        What::Layout(l) => layouts::sketch(paint, rect.shrink2(vec2(2.0, 0.0)), l, &ed.layouts.looks, 16.0 / 9.0),
        What::Visual(i) => {
            paint.rect_filled(rect, theme::ROUND, theme::BACK);
            visuals::styles().get(*i).into_iter().for_each(|v| visuals::draw(paint, rect, &v.1, 0.0));
        }
        What::Emoji(e) => show(emoji::picture(ed, ui, e.sign, left)),
    }
}

fn still(paint: &Painter, rect: Rect, s: &crate::ui::thumbs::Strip, secs: f64) {
    let k = (rect.width() / s.aspect).min(rect.height());
    paint.image(s.tex.id(), Rect::from_center_size(rect.center(), vec2(k * s.aspect, k)), s.uv(secs), Color32::WHITE);
}

/// what was used last is first the next time
fn remember(ed: &mut Editor, e: &Entry) {
    const KEPT: usize = 8;
    let Some(key) = e.what.key(&e.name) else { return };
    let last = &mut ed.settings.searched;
    last.retain(|l| *l != key);
    last.insert(0, key);
    last.truncate(KEPT);
    ed.save_settings();
}

fn run(ed: &mut Editor, e: &Entry) {
    match &e.what {
        What::Panel(p) => ed.show_panel = Some(*p),
        What::Run(a) => {
            let (can, said) = (ed.can(*a), ed.toasts.len());
            ed.act(*a);
            if !can && *a != Action::Paste && ed.toasts.len() == said {
                let missing = match a {
                    Action::PasteSettings => t!("Copy something first"),
                    Action::LeaveTimeline => t!("This is the outermost timeline"),
                    _ => t!("Select a clip for it first"),
                };
                ed.say(format!("{}: {}", e.shown, t!(missing).to_lowercase()));
            }
        }
        What::Clip(id, at) => go(ed, *at, Some(*id)),
        What::Marker(at, clip) => go(ed, *at, *clip),
        What::File(id) if ed.p.media(*id).is_some_and(|m| m.is_line()) => ed.open_line(*id),
        What::File(id) => media::add(ed, *id),
        What::Yours(k) => yours::put(ed, k, None),
        What::Effect(i) => effects::put(ed, *i),
        What::Edit(e) => edits::put(ed, e),
        What::Motion(kind, when) => inspector_animation::put(ed, *kind, *when),
        What::Look(_, all) => {
            let ids = looks::clips(ed);
            looks::wear(ed, ids, all)
        }
        What::Lut(name, path) => {
            let ids = looks::clips(ed);
            luts::wear(ed, ids, name.clone(), path.clone())
        }
        What::Turn(k) => transitions::add_one(ed, k),
        What::Text(i) => text::put(ed, &text::styles()[*i]),
        What::Title(t) => titles::put(ed, t),
        What::OwnText(_, look) => text::put_saved(ed, look),
        What::Solid(s) => space::thicken(ed, s),
        What::Shape(s) => shapes::put(ed, s.clip(ed.p.fps)),
        What::Material(m) => materials::put(ed, m),
        What::Scene(s) => space::put(ed, s),
        What::Layout(l) => layouts::choose(ed, l),
        What::Visual(i) => visuals::put(ed, &visuals::styles()[*i].1, visuals::styles()[*i].2),
        What::Voice(v) => {
            if let Some(sel) = heard(ed) {
                sound::wear_voice(ed, &sel, Some(v));
            }
        }
        What::Plugin(a) => {
            if let Some(sel) = heard(ed) {
                plugins::put(ed, a, sel.ids.iter().copied().map(crate::audio::Whose::Clip).collect());
            }
        }
        What::Sound(name) => {
            if let (Some(sel), Some(fx)) = (heard(ed), ed.settings.defaults().sound(name)) {
                sel.change(ed, |c| _ = c.add_sound_effect(Effect::new(fx.clone())));
            }
        }
        What::Emoji(e) => emoji::add(ed, e),
        What::Setting(section, name) => settings::go(ed, *section, name),
        What::Freesound => {} // `show` has the words for it
    }
}

/// The playhead goes there. A clip on a locked track is shown, but not selected.
fn go(ed: &mut Editor, at: i64, clip: Option<Id>) {
    ed.play(0.0);
    ed.sel = clip.into_iter().filter(|id| ed.p.find(*id).is_some_and(|(t, _)| !ed.p.tracks[t].lock)).collect();
    ed.seek(at);
}

/// The selected clips with sound, or those at the playhead. They are selected then, and the details show what was done.
fn heard(ed: &mut Editor) -> Option<Sel> {
    let ids = if ed.sel.is_empty() { ed.under_head(ed.head()).into_iter().collect() } else { ed.selected() };
    let sel = Sel::new(&ed.p, &ids, sound::fits);
    if sel.ids.is_empty() {
        ed.say("This is for a clip with sound. Select one, or move the playhead over it.");
        return None;
    }
    (ed.sel, ed.open_tab) = (sel.ids.clone(), Some("Sound"));
    Some(sel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Gpu, Renderer};
    use eframe::egui::{Context, Event, RawInput};

    fn editor(p: Project) -> Editor {
        let ctx = Context::default();
        theme::apply(&ctx);
        let mut ed = Editor::new(ctx, Renderer::new(Gpu::headless().unwrap()));
        ed.settings = Default::default();
        ed.replace_project(p, None);
        ed
    }
    fn all_of(ed: &mut Editor) -> Vec<Entry> {
        let (ctx, mut all) = (ed.ctx.clone(), vec![]);
        ctx.run_ui(RawInput::default(), |ui| all = settings::all(ed, ui)).textures_delta.clear();
        everything(ed, all)
    }
    fn film() -> Project {
        let mut p = Project { magnetic: false, ..Default::default() };
        p.media.push(Media { id: 1, name: "Evening walk.mp4".into(), dur: 60.0, video: true, audio: true, ..Default::default() });
        p.media.push(Media { id: 2, name: "Drums.wav".into(), dur: 60.0, audio: true, ..Default::default() });
        let mut walk = Clip::new(3, Kind::Media(1), 0, 300);
        walk.marks.push(Marker { t: 40, name: "Dog".into(), ..Default::default() });
        let mut title = Clip::new(4, Kind::Text(TextStyle { text: "Zażółć\ngęślą".into(), ..Default::default() }), 300, 90);
        title.name = "Opening".into();
        p.tracks[0].clips = vec![walk, title];
        p.markers.push(Marker { t: 200, name: "Chorus".into(), note: "louder here".into(), ..Default::default() });
        p.next_id = 10;
        p
    }
    fn names(all: &[Entry], typed: &str) -> Vec<String> {
        let hit = |l| {
            if let Line::Hit(i) = l
                && !matches!(all[i].what, What::Freesound)
            {
                Some(format!("{:?}: {}", all[i].what.group(), all[i].name))
            } else {
                None
            }
        };
        find(all, typed, (&[], false), Some(0), &[], &Default::default()).into_iter().filter_map(hit).collect()
    }

    #[test]
    fn words_find_what_people_mean() {
        let mut ed = editor(film());
        let all = all_of(&mut ed);
        let mut bad = vec![];
        for (typed, first) in [
            ("cover", "Commands: New thumbnail"),
            ("blade", "Commands: Blade: click to cut"),
            ("razor", "Commands: Blade: click to cut"),
            ("crop", "Commands: Crop in the player"),
            ("lut", "Effects: LUT"),
            ("keyframe", "Commands: Keyframes panel"),
            ("keyframes", "Commands: Keyframes panel"),
            ("picture in picture", "Layouts: Small picture"),
            ("pip", "Layouts: Small picture"),
            ("nest", "Commands: Make a compound clip"),
            ("precompose", "Commands: Make a compound clip"),
            ("render", "Commands: Export"),
            ("subtitles", "Commands: Import captions"),
            ("voiceover", "Commands: Record your voice"),
            ("time remapping", "Commands: Speed curve on the clip"),
            ("vectorscope", "Commands: Scopes: measure the colours"),
            ("preferences", "Commands: Settings"),
            ("chroma key", "Effects: Green screen"),
            ("stabilize", "Effects: Shake reduction"),
            ("split", "Commands: Split at playhead"),
            ("highlights", "Commands: Find highlights"),
            ("shorts", "Commands: Find highlights"),
            ("SPLIT at", "Commands: Split at playhead"),
            (if cfg!(target_os = "macos") { "cmd+b" } else { "ctrl+b" }, "Commands: Split at playhead"),
            ("gaussian", "Effects: Gaussian blur"),
            ("blur", "Effects: Gaussian blur"),
            ("noir", "Looks: Noir"),
            ("whip pan", "Transitions: Whip pan"),
            ("arrow", "Shapes: Arrow"),
            ("effect on timeline", "Commands: Add adjustment layer"),
            ("adjustment", "Commands: Add adjustment layer"),
            ("fire", "Emoji: Fire"),
            ("🔥", "Emoji: Fire"),
            ("lower third", "Texts: Lower third"),
            ("helium", "Voices: Helium"),
            ("reverb", "Sounds: Reverb"),
            ("autosave", "Settings: Save at least every"),
            ("one click", "Settings: One click adds from the library"),
            ("size of texts", "Settings: Size of texts and buttons"),
            ("evening", "Clips: Evening walk.mp4"),
            ("opening", "Clips: Opening"),
            ("zażółć gęślą", "Clips: Opening"),
            ("dog", "Markers: Dog"),
            ("louder", "Markers: Chorus: louder here"),
            ("drums", "Files: Drums.wav"),
            ("trasnition", "Transitions: Dissolve"),
            ("gausian", "Effects: Gaussian blur"),
            ("vingette", "Effects: Vignette"),
        ] {
            let found = names(&all, typed);
            if found.first().map(|s| s.as_str()) != Some(first) {
                bad.push(format!("{typed}: {:?} instead of {first}", &found[..found.len().min(4)]));
            }
        }
        assert!(bad.is_empty(), "\n{}", bad.join("\n"));
        assert_eq!(names(&all, "qwxzy"), [""; 0]);
    }

    #[test]
    fn every_command_and_setting_is_there() {
        let mut ed = editor(film());
        let all = all_of(&mut ed);
        for a in Action::ALL.iter().filter(|a| **a != Action::Search) {
            let hits = find(&all, a.info().0, (&[], false), Some(0), &[], &Default::default());
            let first = hits.iter().find_map(|l| if let Line::Hit(i) = l { Some(&all[*i].what) } else { None });
            assert!(matches!(first, Some(What::Run(b)) if b == a), "{a:?}");
        }
        let settings: Vec<&str> = all.iter().filter(|e| matches!(e.what, What::Setting(..))).map(|e| e.name.as_str()).collect();
        assert!(SETTINGS.iter().all(|s| settings.contains(&s.0)), "{settings:?}");
        for name in ["One click adds from the library", "Accent colour", "Proxies", "Use at most", "Shortcuts"] {
            assert!(settings.contains(&name), "{settings:?}");
        }
        let mut seen = BTreeSet::new();
        for k in all.iter().filter_map(|e| e.what.key(&e.name)) {
            assert!(seen.insert(k.clone()), "{k}");
        }
    }

    #[test]
    fn groups_show_a_few_and_what_was_used_last_comes_first() {
        let mut ed = editor(film());
        let all = all_of(&mut ed);
        let find = |typed: &str, last: &[&str], open: &[Group]| {
            let last: Vec<String> = last.iter().map(|s| s.to_string()).collect();
            super::find(&all, typed, (&[], false), Some(0), &last, &open.iter().copied().collect())
        };
        let name = |l: Line| if let Line::Hit(i) = l { all[i].name.as_str() } else { "" };
        let lines = find("", &["Emoji Fire", "Run Split", "Look Gone"], &[]);
        assert_eq!((lines[0], name(lines[1]), name(lines[2])), (Line::Head("Recently used"), "Fire", "Split at playhead"));
        assert_eq!(lines[3], Line::Head("Commands"));
        assert!(lines.len() > Action::ALL.len());
        assert_eq!(find("", &[], &[])[0], Line::Head("Commands"));
        let hearts = |last: &[&str]| {
            let lines = find("heart", last, &[]);
            let at = lines.iter().position(|l| *l == Line::Head("Emoji")).unwrap();
            name(lines[at + 1]).to_string()
        };
        assert_ne!(hearts(&[]), "Blue heart");
        assert_eq!(hearts(&["Emoji Blue heart"]), "Blue heart");
        let few = find("heart", &[], &[]);
        let more = few.iter().find_map(|l| if let Line::More(Group::Emoji, n) = l { Some(*n) } else { None }).unwrap();
        assert_eq!(find("heart", &[], &[Group::Emoji]).len(), few.len() + more - 1);
    }

    #[test]
    fn what_is_seen_comes_behind_what_has_that_name() {
        let mut ed = editor(film());
        let all = all_of(&mut ed);
        let lines = |typed: &str, unheard: bool, seen: Option<usize>, open: &[Group]| {
            super::find(&all, typed, (&[], unheard), seen, &[], &open.iter().copied().collect())
        };
        let head = |g: Group| Line::Head(g.name());
        let place = |l: &[Line], g: Group| l.iter().position(|l| *l == head(g));
        let evening = lines("evening", true, Some(30), &[]);
        let at = place(&evening, Group::Seen).unwrap();
        assert_eq!(evening[0], head(Group::Clips));
        assert_eq!(
            evening[at + 1..at + 7],
            [0, 1, 2, 3, 4].map(Line::Moment).into_iter().chain([Line::More(Group::Seen, 25)]).collect::<Vec<_>>()
        );
        assert_eq!(evening[at + 7..at + 9], [head(Group::Said), Line::Unheard], "an answer comes before an offer");
        // a description is no slip of the finger, without an answer it may be one
        assert_eq!(lines("trasnition blurr", false, Some(3), &[])[0], head(Group::Seen));
        assert!(place(&lines("trasnition", false, Some(3), &[]), Group::Transitions).is_some());
        assert!(place(&lines("evening", false, Some(0), &[]), Group::Seen).is_none());
        assert!(lines("evening", false, None, &[]).contains(&Line::Unseen));
    }

    #[test]
    fn it_is_quick_with_everything_in_it() {
        let mut p = film();
        for i in 0..500 {
            p.tracks[1]
                .clips
                .push(Clip { name: format!("Take {i} of the evening"), ..Clip::new(1000 + i, Kind::Media(2), i as i64 * 20, 20) });
        }
        p.next_id = 5000;
        let mut ed = editor(p);
        let start = std::time::Instant::now();
        let all = all_of(&mut ed);
        let made = start.elapsed();
        assert!(all.len() > 2600, "{}", all.len());
        let mut worst = std::time::Duration::ZERO;
        for typed in ["e", "ev", "evening take 4", "heart", "gausian", "qwertyuiop", ""] {
            let start = std::time::Instant::now();
            find(&all, typed, (&[], false), Some(0), &[], &Default::default());
            worst = worst.max(start.elapsed());
            println!("{typed}: {:?}", start.elapsed());
        }
        println!("{} things: {made:?} to open, at most {worst:?} for a letter", all.len());
        assert!(made.as_secs_f64() < 3.0 && worst.as_secs_f64() < 2.0);
    }

    /// what the window does with these keys, one list for each frame
    fn press(ed: &mut Editor, frames: Vec<Vec<Event>>) {
        let ctx = ed.ctx.clone();
        for events in frames {
            let screen_rect = Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1100.0, 650.0)));
            ctx.run_ui(RawInput { events, screen_rect, ..Default::default() }, |_| show(ed, &ctx)).textures_delta.clear();
        }
    }
    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
    }

    #[test]
    fn enter_does_it_and_one_undo_takes_it_back() {
        let mut ed = editor(film());
        let before = ed.p.clone();
        let go = |ed: &mut Editor, typed: &str, keys: &[Key]| {
            ed.act(Action::Search);
            let keys = keys.iter().map(|k| vec![key(*k, Modifiers::NONE)]);
            press(
                ed,
                [vec![], vec![Event::Text(typed.into())]].into_iter().chain(keys).chain([vec![key(Key::Enter, Modifiers::NONE)]]).collect(),
            );
            assert!(ed.search.is_none(), "{typed}");
            ed.settle();
        };
        ed.sel = [3].into();
        go(&mut ed, "gaussian blur", &[]);
        assert_eq!(ed.p.clip(3).unwrap().effects[0].kind, "blur");
        ed.undo();
        assert_eq!(*ed.p, *before);
        go(&mut ed, "opening", &[]);
        assert_eq!((ed.head(), ed.sel.clone()), (300, [4].into()));
        go(&mut ed, "chorus louder", &[]);
        assert_eq!(ed.head(), 200);
        go(&mut ed, "split at", &[]);
        assert_eq!(ed.p.tracks[0].clips.len(), 3);
        ed.undo();
        go(&mut ed, "helium", &[]);
        assert!(ed.p.clip(3).unwrap().worn_voice().is_some());
        ed.undo();
        assert_eq!(*ed.p, *before);
        let texts = |p: &Project| p.tracks.iter().flat_map(|t| &t.clips).filter_map(|c| c.words()).map(String::from).collect::<Vec<_>>();
        go(&mut ed, "red heart", &[Key::ArrowDown, Key::ArrowUp]);
        assert!(texts(&ed.p).contains(&"❤️".to_string()), "{:?}", texts(&ed.p));
        assert_eq!(ed.settings.searched[0], "Emoji Red heart");
        go(&mut ed, "proxies", &[]);
        assert!(ed.show_settings);
    }

    fn said(text: &str) -> Vec<Talk> {
        let word = |(i, w): (usize, &str)| Said { text: w.into(), start: 1000 + 400 * i as i64, end: 1300 + 400 * i as i64, sure: 90 };
        vec![Talk { words: Arc::new(text.split(' ').enumerate().map(word).collect()), ..Default::default() }]
    }
    /// open it, type that, and wait until it knows what was said
    fn look_for(ed: &mut Editor, typed: &str) {
        ed.act(Action::Search);
        press(ed, vec![vec![], vec![Event::Text(typed.into())]]);
        let start = std::time::Instant::now();
        while ed.search.as_ref().unwrap().talks.as_ref().is_none_or(|t| !Arc::ptr_eq(&t.p, &ed.p)) {
            assert!(start.elapsed().as_secs() < 60);
            std::thread::sleep(std::time::Duration::from_millis(5));
            ed.take_news();
        }
    }
    fn enter(ed: &mut Editor) {
        press(ed, vec![vec![key(Key::Enter, Modifiers::NONE)]]);
        assert!(ed.search.is_none());
    }

    #[test]
    fn a_sentence_is_found_wherever_it_is() {
        let mut p = film();
        p.media[0].talks = said("We split the fire wood. Then the mountain called us.");
        p.media[1].talks = said("Nobody listens to drums at night");
        p.tracks[0].clips.push(Clip::new(5, Kind::Media(1), 900, 300));
        let mut ed = editor(p);
        let before = ed.p.clone();

        look_for(&mut ed, "the mountain");
        let s = ed.search.as_ref().unwrap();
        assert_eq!(s.lines[..2], [Line::Head("Said in your files"), Line::Quote(0)]);
        assert_eq!(s.at, 1);
        // word 6 is at 1000 + 6 * 400 ms
        enter(&mut ed);
        assert_eq!((ed.head(), ed.sel.clone(), ed.source), (102, [3].into(), None));
        for (at, clip) in [(1002, 5), (102, 3)] {
            ed.act(Action::Search);
            press(&mut ed, vec![vec![]]);
            assert_eq!(ed.search.as_ref().unwrap().typed, "the mountain");
            enter(&mut ed);
            assert_eq!((ed.head(), ed.sel.clone()), (at, [clip].into()), "its key and Enter go to the next place");
        }
        // typing is a new search
        look_for(&mut ed, "listens to");
        assert_eq!(ed.search.as_ref().unwrap().typed, "listens to");
        enter(&mut ed);
        ed.source_tick();
        let (from, to) = ed.viewer.marks();
        assert_eq!((ed.source, ed.head(), from, to.map(|t| (t * 100.0).round())), (Some(2), 102, Some(0.85), Some(345.0)));
        assert_eq!((ed.source_head() as f64 / before.fps.f64() * 10.0).round(), 14.0);
        assert!(*ed.p == *before, "looking changes nothing");
    }

    #[test]
    fn commands_do_not_drown_in_sentences() {
        let mut p = film();
        p.media[0].talks = said(&"We split the fire and the vignette at dawn. ".repeat(50).trim());
        let mut ed = editor(p);
        let first = |ed: &mut Editor, typed: &str| {
            look_for(ed, typed);
            let s = ed.search.take().unwrap();
            let heads: Vec<&str> = s.lines.iter().filter_map(|l| if let Line::Head(h) = l { Some(*h) } else { None }).collect();
            let quotes = s.lines.iter().filter(|l| matches!(l, Line::Quote(_))).count();
            (heads[0], quotes, s.quotes.len())
        };
        assert_eq!(first(&mut ed, "split"), ("Commands", FEW, 50));
        assert_eq!(first(&mut ed, "fire"), ("Emoji", FEW, 50));
        assert_eq!(first(&mut ed, "split the fire").0, "Said in your files");
        assert_eq!(first(&mut ed, "vingette"), ("Effects", 0, 0), "a slip of the finger still finds the effect");
    }

    #[test]
    fn files_nobody_listened_to_are_offered_and_never_begun() {
        let d = crate::media::tests::dir("search_unheard");
        let mut p = film();
        for m in &mut p.media {
            m.path = d.join(&m.name);
            std::fs::write(&m.path, "").unwrap();
        }
        let mut ed = editor(p);
        look_for(&mut ed, "qwxzy");
        let s = ed.search.as_ref().unwrap();
        assert_eq!(s.lines[..2], [Line::Head("Said in your files"), Line::Unheard]);
        assert_eq!(s.talks.as_ref().unwrap().unheard, 2);
        enter(&mut ed);
        assert!(ed.speech.files.is_open() && ed.speech.files.part().is_none(), "the window asks first");
        crate::media::tests::clear(&d);
    }

    #[test]
    fn it_opens_and_closes_with_its_key_in_every_set() {
        for (name, keys) in settings::sets() {
            assert_eq!(keys::bound(&keys, Action::Search), "Ctrl+P", "{name}");
        }
        let mut ed = editor(film());
        let before = ed.p.clone();
        for out in [vec![key(Key::Escape, Modifiers::NONE)], vec![key(Key::P, Modifiers::COMMAND | Modifiers::CTRL)]] {
            ed.act(Action::Search);
            press(&mut ed, vec![vec![key(Key::P, Modifiers::COMMAND)], vec![Event::Text("spl".into())]]);
            assert_eq!(ed.search.as_ref().unwrap().typed, "spl");
            press(&mut ed, vec![out]);
            assert!(ed.search.is_none() && *ed.p == *before && ed.ctx.memory(|m| m.focused()).is_none());
        }
    }
}
