//! What an assistant can do, and how it is told so. Every tool works on a `Desk`: the project of an open window or of a file.
use super::jobs::Jobs;
use super::{Answer, Call, choices, edit, files, jobs, look, report, shape, speech, text};
use crate::audio::Bank;
use crate::lock::Mutex;
use crate::model::*;
use crate::render::{Gpu, Renderer};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

/// The project as it is right now, with what the tools have to know of the settings.
#[derive(Clone, Default)]
pub struct Now {
    pub p: Arc<Project>,
    /// another number whenever something is different
    pub state: u64,
    pub path: Option<PathBuf>,
    /// where the playhead is, and what is selected. None without a window
    pub head: Option<i64>,
    pub sel: BTreeSet<Id>,
    /// which project this is, of all a window had open
    pub opened: usize,
    pub wishes: Arc<Wishes>,
}

#[derive(Clone, Default, PartialEq)]
pub struct Wishes {
    /// of the speech, a code or "auto"
    pub language: String,
    /// the slower model that knows all languages
    pub all_languages: bool,
    /// names and terms, as `Known::read` takes them
    pub words: String,
    /// folders whose files may be taken in, besides those of the project
    pub folders: Vec<PathBuf>,
    /// where exports go when the project has no folder yet
    pub exports: PathBuf,
}

/// Changes the project, or says why not. The text is for the assistant.
pub type Change = Box<dyn FnOnce(&mut Project) -> Result<String, String> + Send>;
/// what was found out about the files, nobody wants to undo that
pub type Learn = Box<dyn Fn(&mut Project) + Send + Sync>;

/// Where the project is. Nothing of this may be called in the thread of a window.
pub trait Desk: Send + Sync {
    fn now(&self) -> Result<Now, String>;
    /// May this program change something and make files? Asks the person the first time.
    fn allow(&self, c: &Call) -> Result<(), String>;
    /// All of it or nothing, as one undo. Only when the project is still `seen`, if that is given. Gives the text and the project after.
    fn change(&self, c: &Call, seen: Option<u64>, change: Change) -> Result<(String, Now), String>;
    /// The state stays the same.
    fn learn(&self, learn: Learn);
    /// take back what an assistant did last
    fn undo(&self, c: &Call) -> Result<Now, String>;
}

/// What the tools need besides the project.
#[derive(Clone)]
pub struct Kit {
    pub desk: Arc<dyn Desk>,
    pub gpu: Gpu,
    pub bank: Bank,
    pub jobs: Jobs,
    /// its own, the one of the player has to be quick
    pub renderer: Arc<Mutex<Option<Renderer>>>,
}

pub const MOVED_ON: &str =
    "Somebody has changed the project since that state. Nothing was done. Call `project` (or `words`) again and use the new ids and times.";

pub(super) fn read<T: DeserializeOwned>(args: &Value) -> Result<T, String> {
    serde_json::from_value(args.clone()).map_err(|e| e.to_string())
}

impl Kit {
    pub fn new(desk: Arc<dyn Desk>, gpu: Gpu, bank: Bank) -> Kit {
        Kit { desk, gpu, bank, jobs: Jobs::default(), renderer: Arc::default() }
    }

    pub fn call(&self, c: Call) -> Answer {
        let says = |r: Result<String, String>| r.map(|t| vec![text(t)]);
        match c.tool.as_str() {
            "project" => says(report::project(&self.desk.now()?, &c.args)),
            "look" => look::look(self, &c),
            "words" => says(speech::words(self, &c)),
            "choices" => says(choices::choices(&c.args)),
            "edit" => says(edit::edit(self, &c)),
            "cut_words" => says(speech::cut(self, &c)),
            "captions" => says(speech::captions(self, &c)),
            "analyse" => says(jobs::analyse(self, &c)),
            "add_media" => says(files::add(self, &c)),
            "timeline" => says(shape::timeline(self, &c)),
            "export" => says(files::export(self, &c)),
            "job" => says(jobs::job(self, &c)),
            "undo" => says(self.undo(&c)),
            other => Err(format!("There is no tool {other}")),
        }
    }

    fn undo(&self, c: &Call) -> Result<String, String> {
        let before = self.desk.now()?;
        self.desk.allow(c)?;
        let after = self.desk.undo(c)?;
        Ok(format!("Taken back. {}", report::changed(&before.p, &after)))
    }

    /// Change the project and say what is different now.
    pub(super) fn change(&self, c: &Call, seen: Option<u64>, change: Change) -> Result<String, String> {
        self.desk.allow(c)?;
        let before = self.desk.now()?;
        let (said, after) = self.desk.change(c, seen, change)?;
        let said = if said.is_empty() { said } else { said + "\n" };
        Ok(said + &report::changed(&before.p, &after))
    }
}

/// The tools as the protocol lists them. Written for somebody who has never seen rustcut and pays for every word.
pub fn list() -> Value {
    let num = |about: &str| json!({ "type": "number", "description": about });
    let int = |about: &str| json!({ "type": "integer", "description": about });
    let word = |about: &str| json!({ "type": "string", "description": about });
    let yes = |about: &str| json!({ "type": "boolean", "description": about });
    let one = |all: &[&str], about: &str| json!({ "type": "string", "enum": all, "description": about });
    let state = int("The state you last read. The call is refused when somebody has changed the project since");
    let tool = |name: &str, title: &str, about: &str, reads: bool, needs: &[&str], of: Value| {
        json!({
            "name": name,
            "title": title,
            "description": about,
            "inputSchema": { "type": "object", "properties": of, "required": needs, "additionalProperties": false },
            "annotations": { "readOnlyHint": reads, "destructiveHint": false, "openWorldHint": false },
        })
    };
    json!([
        tool(
            "project",
            "Read the project",
            "The open timeline: size, length, tracks with their clips (id, from-to in seconds, what it shows, what is on it), files, markers. \
V1 is the main video track, higher V tracks lie over it, A tracks are sound.",
            true,
            &[],
            json!({
                "from": num("Only clips from this second on, for long timelines"),
                "to": num("and up to this one"),
                "clip": int("Everything about one clip: place, effects with their values, keyframes"),
            })
        ),
        tool(
            "look",
            "Look at the video",
            "One picture with up to 9 moments of the timeline, or of a file, each with its time below it. Use it to see what is in the footage and to check your changes.",
            true,
            &[],
            json!({
                "at": { "type": "array", "items": { "type": "number" }, "maxItems": 9, "description": "Seconds. Without it: moments spread evenly" },
                "from": num("Spread them from here"),
                "to": num("to here"),
                "count": int("How many, 6 if not given"),
                "media": int("A file by its id instead of the timeline, times are seconds of the file"),
            })
        ),
        tool(
            "words",
            "Read what is said",
            "What is said on the timeline, in phrases: `first-last id, from-to seconds: text`. Ids are numbers of words, for cut_words. Words that were cut out stay listed as [cut]. \
Needs `analyse` with what=words once.",
            true,
            &[],
            json!({
                "from": num("Only from this second on"),
                "to": num("and up to this one"),
                "find": word("Only phrases with these words"),
                "each": yes("Every word alone with its own id and time, to cut inside of a phrase. Use it with from and to"),
            })
        ),
        tool(
            "choices",
            "Find effects, edits, styles",
            "What there is to put on clips, with the exact names to use and the values with their ranges. Without `find` only the names.",
            true,
            &["kind"],
            json!({
                "kind": one(&choices::KINDS, "ready_edit: a whole look that moves, in one step (beat zoom, flash on the beat, velocity). look: colours. sound: effects for the sound and presets for voices"),
                "find": word("Words to search by, such as glow, shake, retro"),
            })
        ),
        tool("edit", "Edit the timeline", edit::ABOUT, false, &["steps"], json!({ "steps": edit::schema(), "state": state })),
        tool(
            "cut_words",
            "Cut by the words",
            "Cuts the video where words are said, on all tracks that belong together, and closes the gaps. The cuts go into quiet moments and nothing of the other words is lost. \
This is the way to remove fillers, pauses, sentences that were said twice, or whole passages.",
            false,
            &[],
            json!({
                "cut": { "type": "array", "items": { "type": "array", "items": { "type": "integer" }, "minItems": 2, "maxItems": 2 }, "description": "Words to cut, as [first id, last id], from `words`" },
                "back": { "type": "array", "items": { "type": "array", "items": { "type": "integer" }, "minItems": 2, "maxItems": 2 }, "description": "Words that were cut and shall come back, the same way" },
                "fillers": yes("Cut um, uh and the like"),
                "twice": yes("Cut sentences that were begun and said again, the last time stays"),
                "pauses": num("Shorten silent pauses longer than this many seconds, 0.6 is usual"),
                "keep": num("How much of such a pause stays, 0.25 if not given"),
                "hide_jumps": yes("Let the picture flow on where words were cut out instead of jumping"),
                "state": state,
            })
        ),
        tool(
            "captions",
            "Make captions",
            "Writes captions out of what is said on the timeline, in place of those it made before. Needs `analyse` with what=words once. Change their look later by calling it again.",
            false,
            &[],
            json!({
                "style": word("One of `choices` kind=text_style, such as \"Yellow caption\" or \"Subtitle\""),
                "amount": one(&["lines", "few", "one"], "lines: one or two lines as on television. few: a few large words for short videos. one: each word alone"),
                "spoken": one(&["none", "colour", "box", "pop"], "What happens to the word that is being said"),
                "color": word("Of the letters, as #rrggbb"),
                "size": num("Letter height in pixels of a picture 1080 high, 54 to 90 is usual"),
            })
        ),
        tool(
            "timeline",
            "Timelines and their shape",
            "Make a copy in another shape, a new empty timeline, change size, or open another one. The one it makes is open afterwards, and all other tools work on that. The others stay as they are.",
            false,
            &["do"],
            json!({
                "do": one(&["copy", "new", "open", "shape"], "copy: the open timeline once more, with `shape` for a 9:16 version. shape: change the open one itself"),
                "shape": word("Width to height, such as 9:16, 1:1, 4:5, 16:9"),
                "fill": yes("Clips of another shape fill the picture and lose their sides, which is the default. false: all of them is seen, with bars"),
                "name": word("Of the new timeline"),
                "id": int("Which one to open, see `project`"),
            })
        ),
        tool(
            "add_media",
            "Take in files",
            "Adds videos, pictures or sounds to the files of the project, not yet to the timeline. A folder is not added but listed. Only from the folders of the project and those the person has allowed.",
            false,
            &["paths"],
            json!({
                "paths": { "type": "array", "items": { "type": "string" }, "maxItems": 50, "description": "Full paths, or beside the project file" },
            })
        ),
        tool(
            "analyse",
            "Listen and look for something",
            "words: speech to text, needed before words, cut_words and captions. beats: of the music. scenes: where shots change. highlights: the liveliest moments of a long recording, by loudness and movement. Gives the result, or a job when it takes long.",
            false,
            &["what"],
            json!({
                "what": one(&["words", "beats", "scenes", "highlights"], ""),
                "clip": int("Of this clip"),
                "media": int("Of this file, for highlights also when it is not on the timeline"),
                "language": word("Of the speech, such as en or ru. Without it: found out by itself"),
                "count": int("How many highlights, 5 if not given"),
                "length": num("Seconds of each highlight, 15 if not given"),
            })
        ),
        tool(
            "export",
            "Write the video file",
            "Exports the open timeline next to the project file. Never replaces a file, a taken name gets a number. Gives a job.",
            false,
            &[],
            json!({
                "name": word("File name without a folder and ending"),
                "format": one(&files::FORMATS, "h264 (mp4) fits everywhere and is the default"),
                "height": int("Lines of the picture's shorter side, such as 1080. Without it: as the project"),
                "quality": int("0 to 100, 70 is usual"),
                "from": num("Only from this second"),
                "to": num("to this one"),
            })
        ),
        tool(
            "job",
            "Follow a job",
            "How far a job is, and its result. Waits up to 25 seconds for its end, so there is no need to sleep in between.",
            true,
            &[],
            json!({
                "id": int("Which one. Without it: all of them"),
                "stop": yes("End it, nothing is left behind"),
            })
        ),
        tool(
            "undo",
            "Take back your last change",
            "Takes back what you changed last, one call each. Refused when the person has changed something since.",
            false,
            &[],
            json!({})
        ),
    ])
}
