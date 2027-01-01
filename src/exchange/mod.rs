//! A timeline as a file for another editor. `Cutting` reads a project into plain cuts, each writer turns those into what one
//! program reads, and `Lost` names what does not go along. Which program reads what is in docs/DECISIONS.md.
mod edl;
mod fcpxml;
mod send;
#[cfg(test)]
mod tests;
mod xmeml;
mod xml;

pub use send::{Preview, Progress, Wish, preview, renderer, send};

use crate::media::began;
use crate::model::*;
use crate::render::{Renderer, Uniform};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Program {
    #[default]
    Premiere,
    Resolve,
    FinalCut,
    /// a cut list, one for each track
    Edl,
}

impl Program {
    pub const ALL: [(Program, &'static str); 4] = [
        (Program::Premiere, "Premiere Pro"),
        (Program::Resolve, "DaVinci Resolve"),
        (Program::FinalCut, "Final Cut Pro"),
        (Program::Edl, "Another one (EDL)"),
    ];
    pub fn ext(self) -> &'static str {
        match self {
            Program::Premiere | Program::Resolve => "xml",
            Program::FinalCut => "fcpxml",
            Program::Edl => "edl",
        }
    }
    /// What to click there.
    pub fn how(self) -> &'static str {
        match self {
            Program::Premiere => "In Premiere Pro, choose File, Import and open the new sequence.",
            Program::Resolve => "In DaVinci Resolve, choose File, Import, Timeline.",
            Program::FinalCut => "In Final Cut Pro, choose File, Import, XML.",
            Program::Edl => "Look for \"Import EDL\" in the other program. Every track is a list of its own.",
        }
    }
}

/// What a clip has that another program does not get, or not in this way.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Lost {
    Hidden,
    Missing,
    Effects,
    Masks,
    Matte,
    Made,
    Adjust,
    Space,
    Globe,
    Motion,
    Stretched,
    Mirrored,
    Blend,
    Reading,
    Curve,
    Hold,
    Title,
    Look,
    Turn,
    Short,
    Between,
    Blur,
    Place,
    Nested,
    Off,
    SoundEffects,
    Pan,
    Volume,
    Loud,
    Tracks,
    Cameras,
    Takes,
    Colours,
    Ends,
    Captions,
}

impl Lost {
    pub fn text(self) -> &'static str {
        match self {
            Lost::Hidden => "Words under a beep. They can be heard again there",
            Lost::Missing => "Files that aren't there",
            Lost::Effects => "Effects",
            Lost::Masks => "Masks",
            Lost::Matte => "Cutouts by another track",
            Lost::Made => "Shapes, colours and other pictures made in rustcut",
            Lost::Adjust => "Adjustment layers",
            Lost::Space => "3D",
            Lost::Globe => "360° views",
            Lost::Motion => "Animations that do more than move, turn, scale or fade",
            Lost::Stretched => "Stretching in one direction",
            Lost::Mirrored => "Mirroring",
            Lost::Blend => "Blend modes",
            Lost::Reading => "Files that other programs read differently",
            Lost::Curve => "Changing speed. The clip gets its average speed",
            Lost::Hold => "Long freeze frames. They move very slowly there",
            Lost::Title => "Titles",
            Lost::Look => "The look of titles. Words, font, size and colour stay",
            Lost::Turn => "Special transitions. They become crossfades",
            Lost::Short => "Crossfades without enough frames in the file. They get shorter or become cuts",
            Lost::Between => "Generated frames in slow motion",
            Lost::Blur => "Motion blur",
            Lost::Place => "Position, size, rotation, crop and opacity",
            Lost::Nested => "Compound clips",
            Lost::Off => "Clips that are switched off, and hidden tracks",
            Lost::SoundEffects => "Sound effects and repairs",
            Lost::Pan => "Panning and changed channels",
            Lost::Volume => "Volume and fades",
            Lost::Loud => "Volume above +12 dB. That's the most there",
            Lost::Tracks => "Effects, ducking, panning and groups of whole tracks, and the volume of the master",
            Lost::Cameras => "Switching cameras. Every cut keeps the camera it shows",
            Lost::Takes => "Other takes",
            Lost::Colours => "Colours of clips and markers",
            Lost::Ends => "Music ends with the last frame, as in an export",
            Lost::Captions => "Captions are saved as SRT files next to it",
        }
    }
    /// Is it still there in a video or sound file of the clip?
    fn bakes(self, kind: TrackKind) -> bool {
        use Lost::*;
        match kind {
            TrackKind::Video => matches!(
                self,
                Effects | Masks | Matte | Made | Space | Globe | Motion | Stretched | Mirrored | Reading | Title | Look | Nested
            ),
            TrackKind::Audio => matches!(self, Hidden | SoundEffects | Pan | Nested),
        }
    }
    /// something to know and nothing that is missing
    pub fn fine(self) -> bool {
        matches!(self, Lost::Ends | Lost::Captions)
    }
    fn of(self, to: Program) -> bool {
        use Lost::*;
        match to {
            Program::Premiere | Program::Resolve => match self {
                Colours => to == Program::Resolve,
                _ => !matches!(self, Title | Place | Nested | Volume | Off),
            },
            Program::FinalCut => !matches!(self, Stretched | Mirrored | Curve | Hold | Title | Place | Nested | Volume | Off),
            Program::Edl => !matches!(self, Look | Loud | Stretched | Mirrored | Hold),
        }
    }
}

/// A value over time: frames of the clip and what it is there, with straight lines between. One that stands still has one.
type Keys<const N: usize> = Vec<(i64, [f32; N])>;

#[derive(Clone, PartialEq, Debug)]
struct File {
    path: PathBuf,
    name: String,
    /// pictures a second, or samples of a sound
    rate: Fps,
    /// how long it is in these
    len: i64,
    /// its first one, counted from midnight by the clock in it
    begins: i64,
    drops: bool,
    size: (u32, u32),
    video: bool,
    still: bool,
    /// of each sound in it
    channels: Vec<u8>,
}

impl File {
    fn secs(&self) -> f64 {
        self.rate.secs(self.len)
    }
}

#[derive(Clone, PartialEq, Debug)]
enum What {
    File(usize),
    /// another timeline, its number in `Cuts::lines`
    Line(usize),
    Text(Box<TextStyle>),
    /// it can not go along, its name keeps the place
    Nothing,
}

#[derive(Clone, PartialEq, Debug)]
struct Look {
    /// how far its middle is from that of the canvas, in pixels to the right and down
    place: Keys<2>,
    /// how large a pixel of its file is on the canvas, across and down. Below 0 it is mirrored
    size: Keys<2>,
    /// degrees to the right
    turn: Keys<1>,
    alpha: Keys<1>,
    /// what is cut off at the left, top, right and bottom, from 0 to 1
    crop: Keys<4>,
    blend: Blend,
}

#[derive(Clone, PartialEq, Debug)]
struct Heard {
    /// which sound of the file
    nth: usize,
    /// its channels, counted from 1 over all sounds of the file
    channels: Vec<usize>,
    level: Keys<1>,
    /// frames of a crossfade with the sound before it, around its start
    turn: (i64, i64),
}

#[derive(Clone, PartialEq, Debug)]
struct Item {
    name: String,
    start: i64,
    len: i64,
    off: bool,
    what: What,
    /// second of the source at its first frame. Backwards that is the later end of this frame
    at: f64,
    /// source seconds in one second, below 0 backwards, 0 for a picture that stands still
    speed: f64,
    /// frames of the clip and seconds of the source, when the speed changes
    curve: Vec<(i64, f64)>,
    /// frames of a crossfade with the item before it, around its start
    turn: (i64, i64),
    look: Option<Look>,
    heard: Option<Heard>,
    marks: Vec<Marker>,
}

impl Item {
    fn end(&self) -> i64 {
        self.start + self.len
    }
    /// The source at a frame of the clip, also before its start and behind its end.
    fn source(&self, k: i64, fps: Fps) -> f64 {
        let c = &self.curve;
        if c.len() < 2 {
            return self.at + fps.secs(k) * self.speed;
        }
        let i = c.partition_point(|p| p.0 <= k).clamp(1, c.len() - 1);
        let (a, b) = (c[i - 1], c[i]);
        a.1 + (b.1 - a.1) * (k - a.0) as f64 / (b.0 - a.0) as f64
    }
}

#[derive(Clone, PartialEq, Debug)]
struct Row {
    name: String,
    /// not seen, or not heard on a track for sound
    off: bool,
    /// the sound of its clips is off, on a track for pictures
    quiet: bool,
    lock: bool,
    /// below the main track
    under: bool,
    items: Vec<Item>,
}

impl Row {
    /// How many frames item `i` is needed before its start and behind its end, for the crossfades there.
    fn hands(&self, i: usize, turn: impl Fn(&Item) -> (i64, i64)) -> (i64, i64) {
        let next = self.items.get(i + 1).filter(|n| n.start == self.items[i].end());
        (turn(&self.items[i]).0, next.map_or(0, |n| turn(n).1))
    }
}

#[derive(Clone, PartialEq, Debug)]
struct Cut {
    name: String,
    size: (u32, u32),
    fps: Fps,
    len: i64,
    /// bottom to top
    video: Vec<Row>,
    audio: Vec<Row>,
    marks: Vec<Marker>,
}

impl Cut {
    /// Does its clock leave numbers out, so that it stays with the real one?
    fn drops(&self) -> bool {
        drops(self.fps)
    }
}

fn drops(fps: Fps) -> bool {
    fps.den == 1001 && matches!(fps.num, 30000 | 60000)
}

/// All a writer needs. The last line is the one that goes out, the others lie in it.
#[derive(Clone, PartialEq, Debug, Default)]
struct Cuts {
    files: Vec<File>,
    lines: Vec<Cut>,
}

/// Which clip it is, in which timeline, by which camera.
type Spot = (Id, Option<Id>, Id);

/// A clip that can go along as a file of its own. Its picture or its sound alone, in a project that has nothing else.
struct Bake {
    spot: Spot,
    kind: TrackKind,
    name: String,
    p: Project,
    range: (i64, i64),
    /// so many frames of it are for the crossfade before the clip
    lead: i64,
}

/// a file instead of a clip, and how many frames of it come before the clip
struct Baked {
    path: PathBuf,
    lead: i64,
}

/// What was found in a project on the way.
pub struct Cutting<'a> {
    to: Program,
    r: &'a mut Renderer,
    cuts: Cuts,
    lost: BTreeMap<Lost, Vec<String>>,
    bakes: Vec<Bake>,
    /// by their clip, and whether it is the sound of it
    baked: HashMap<(Spot, bool), Baked>,
    known: HashMap<(Id, Option<Id>), usize>,
    files: HashMap<PathBuf, usize>,
    /// sounds of clips whose picture has another file, until their track is done
    apart: Vec<Item>,
    /// make files of what can not go along, and of titles too
    bake: bool,
    titles: bool,
}

impl<'a> Cutting<'a> {
    fn new(to: Program, r: &'a mut Renderer) -> Self {
        Cutting {
            to,
            r,
            cuts: Cuts::default(),
            lost: BTreeMap::new(),
            bakes: vec![],
            baked: HashMap::new(),
            known: HashMap::new(),
            files: HashMap::new(),
            apart: vec![],
            bake: false,
            titles: false,
        }
    }

    fn lose(&mut self, what: Lost, name: &str) {
        if what.of(self.to) {
            self.lost.entry(what).or_default().push(name.into());
        }
    }

    /// The whole video, with everything that lies in it. Slow, it looks into every file.
    fn read(&mut self, p: &Project, name: &str) {
        let ended = p.ended();
        if ended.is_some() {
            self.lose(Lost::Ends, "");
        }
        for (name, ..) in p.caption_names() {
            self.lose(Lost::Captions, &name);
        }
        let plain = |t: &&Track| {
            let quiet = t.sends.is_empty() && t.duck.by.is_empty() && t.effects.iter().all(|e| e.off) && t.out == 0;
            quiet && t.pan == 0.0 && t.auto.pan.keys.is_empty() && t.auto.back.keys.is_empty()
        };
        let strips = p.tracks.iter().filter(|t| !plain(t));
        for name in strips.map(|t| t.name.clone()).collect::<Vec<_>>() {
            self.lose(Lost::Tracks, &name);
        }
        if p.master.volume != 1.0 {
            self.lose(Lost::Tracks, "Master");
        }
        p.markers.iter().for_each(|m| self.lose(Lost::Colours, &m.name));
        self.line(ended.as_ref().unwrap_or(p), name, (p.open, None));
    }

    fn line(&mut self, p: &Project, name: &str, key: (Id, Option<Id>)) -> usize {
        if let Some(n) = self.known.get(&key) {
            return *n;
        }
        let order = p.tracks.iter().filter(|t| t.under).chain(p.tracks.iter().filter(|t| !t.under));
        let (mut video, mut audio) = (vec![], vec![]);
        for t in order.filter(|t| !t.captions) {
            let items = self.items(p, t, key);
            let sound = t.kind == TrackKind::Audio;
            let off = if sound { !p.hears(t) } else { t.hide };
            if off && !items.is_empty() {
                self.lose(Lost::Off, &t.name);
            }
            let row = Row { name: t.name.clone(), off, quiet: !p.hears(t), lock: t.lock, under: t.under, items };
            let apart = std::mem::take(&mut self.apart);
            if !apart.is_empty() {
                audio.push(Row { off: !p.hears(t), items: apart, ..row.clone() });
            }
            if sound { &mut audio } else { &mut video }.push(row);
        }
        let ends = video.iter().chain(&audio).flat_map(|r| &r.items).map(Item::end).max().unwrap_or(0);
        let marks = p.markers.iter().filter(|m| m.t >= 0).cloned().collect();
        self.cuts.lines.push(Cut { name: name.into(), size: (p.w, p.h), fps: p.fps, len: ends, video, audio, marks });
        self.known.insert(key, self.cuts.lines.len() - 1);
        self.cuts.lines.len() - 1
    }

    fn file(&mut self, m: &Media, fps: Fps) -> usize {
        if let Some(n) = self.files.get(&m.path) {
            return *n;
        }
        let there = away::free(&m.path) && m.path.is_file();
        let (secs, drops) = Some(()).filter(|_| there && !m.still).and_then(|_| began(&m.path)).unwrap_or((0.0, false));
        let near = Fps::nearest(m.fps);
        let rate = match () {
            _ if m.still => fps,
            _ if !m.video => Fps { num: SR as u32, den: 1 },
            _ if (m.fps / near.f64() - 1.0).abs() < 0.002 => near,
            _ => Fps { num: (m.fps.clamp(1.0, 1000.0) * 1000.0).round() as u32, den: 1000 },
        };
        let units = |secs: f64| (secs * rate.f64()).round() as i64;
        let channels = if m.audio { m.sounds.iter().map(|s| s.channels.max(1)).collect() } else { vec![] };
        self.cuts.files.push(File {
            path: m.path.clone(),
            name: m.name.clone(),
            rate,
            len: units(m.dur).max(1),
            begins: units(secs),
            drops,
            size: (m.w.max(1), m.h.max(1)),
            video: m.video || m.still,
            still: m.still,
            channels: if m.audio && m.sounds.is_empty() { vec![2] } else { channels },
        });
        self.files.insert(m.path.clone(), self.cuts.files.len() - 1);
        self.cuts.files.len() - 1
    }

    fn items(&mut self, p: &Project, track: &Track, line: (Id, Option<Id>)) -> Vec<Item> {
        let sound = track.kind == TrackKind::Audio;
        let mut out: Vec<Item> = vec![];
        for (i, c) in track.clips.iter().enumerate().filter(|(_, c)| !c.unseen()) {
            let (name, shown) = (p.called(c).to_string(), p.shown(c).into_owned());
            let spot = (line.0, line.1, c.id);
            let media = p.media_of(c);
            let seen = !sound && media.is_none_or(|m| m.video || m.still);
            let clip = Clipped { p, track, i, c, name: &name, shown: &shown, seen };
            let marked = c.marks.iter().any(|m| !m.found);
            let others = media.is_some_and(|m| m.cams);
            for (on, what) in [
                (c.off, Lost::Off),
                (c.color.is_some() || marked, Lost::Colours),
                (others, Lost::Cameras),
                (c.takes.len() > 1, Lost::Takes),
            ] {
                if on {
                    self.lose(what, &shown);
                }
            }
            let (turn, tail) = (self.turn(&clip, i), if i + 1 < track.clips.len() { self.turn(&clip, i + 1).1 } else { 0 });
            let mut item = self.cut(&clip, line);
            let hands = (turn.0, tail);
            item.turn = turn;
            if seen {
                self.look(&clip, &mut item, hands, spot);
            }
            // one without a sound is switched off on a track for sounds, beside a picture it is left out
            let silent = c.muted || c.freeze;
            item.off |= sound && silent;
            if media.is_some_and(|m| m.audio) && (sound || !silent) {
                self.sound(&clip, &mut item, spot);
            }
            if seen || item.heard.is_some() {
                out.push(item);
            }
        }
        // Nobody fades into a clip whose partner went elsewhere.
        for i in 0..out.len() {
            let before = i.checked_sub(1).map(|b| &out[b]).filter(|b| b.end() == out[i].start);
            let (seen, heard) = (before.is_some_and(|b| b.look.is_some()), before.is_some_and(|b| b.heard.is_some()));
            let item = &mut out[i];
            if !seen || item.look.is_none() {
                item.turn = (0, 0);
            }
            item.heard.iter_mut().filter(|_| !heard).for_each(|h| h.turn = (0, 0));
        }
        out
    }

    /// Frames of the crossfade into clip `i` that both files have pictures for.
    fn turn(&mut self, c: &Clipped, i: usize) -> (i64, i64) {
        let Some(from) = c.track.touching(i).filter(|b| !b.unseen()) else { return (0, 0) };
        let to = &c.track.clips[i];
        let wish = c.track.around(i);
        // a clip that stands still, or was made here, never ends
        let short = c.p.missing(c.track, i);
        let have = ((wish.0 - short.0).max(0), (wish.1 - short.1).max(0));
        if i == c.i && wish != (0, 0) {
            if have != wish {
                self.lose(Lost::Short, c.shown);
            }
            let plain = to.trans.as_ref().is_some_and(|t| t.kind().look.key == "to_dissolve");
            let sound = |c: &&Clip| c.media().is_some();
            if !plain && have != (0, 0) && c.seen && (sound(&from) || sound(&to)) {
                self.lose(Lost::Turn, c.shown);
            }
        }
        have
    }

    /// Where the clip is and which part of its source it shows.
    fn cut(&mut self, x: &Clipped, line: (Id, Option<Id>)) -> Item {
        let (p, c) = (x.p, x.c);
        let what = match &c.kind {
            Kind::Media(_) => match p.media_of(c) {
                Some(m) if m.is_line() => {
                    let camera = c.camera.filter(|_| m.cams);
                    // a file of a stranger can have a line that lies in itself
                    let inner = p.inside_seen(m, camera).filter(|_| m.id != line.0 && self.to != Program::Edl);
                    inner.map_or(What::Nothing, |q| What::Line(self.line(&q, &m.name, (m.id, camera))))
                }
                Some(m) => {
                    if !away::free(&m.path) || !m.path.is_file() {
                        self.lose(Lost::Missing, &m.name);
                    }
                    What::File(self.file(m, p.fps))
                }
                None => What::Nothing,
            },
            Kind::Text(_) => c.style(0.0).map_or(What::Nothing, |s| What::Text(Box::new(s.into_owned()))),
            _ => What::Nothing,
        };
        // the picture that is seen first is the same there, so its source begins at the edge of a picture
        let grid = match &what {
            What::File(f) => Some(&self.cuts.files[*f]).filter(|f| f.video && !f.still).map(|f| f.rate),
            What::Line(n) => Some(self.cuts.lines[*n].fps),
            _ => None,
        };
        let still = matches!(&what, What::File(f) if self.cuts.files[*f].still) || matches!(what, What::Text(_) | What::Nothing);
        let mut curve = vec![];
        let (mut at, mut speed) = (c.moment(0.0, p.fps), if c.reverse { -c.speed } else { c.speed });
        if still {
            (at, speed) = (0.0, 1.0);
        } else if c.freeze {
            speed = 0.0;
        } else if c.bent() {
            let (from, to) = (-x.track.lead(x.i), c.len + x.track.tail(x.i));
            let all: Vec<(i64, [f64; 1])> = (from..=to).map(|k| (k, [c.moment(k as f64, p.fps)])).collect();
            curve = thin(&all, [0.002]).into_iter().map(|(k, [s])| (k, s)).collect();
            speed = (c.moment(c.len as f64, p.fps) - at) / p.fps.secs(c.len);
            let taken = self.to != Program::Edl && xmeml::goes_on(&curve) || self.to == Program::FinalCut;
            if !taken {
                self.lose(Lost::Curve, x.shown);
            }
        }
        if let Some(grid) = grid.filter(|_| curve.is_empty()) {
            let first = ((c.source_at(0.0, p.fps) + 0.001) * grid.f64()).floor().max(0.0) as i64;
            at = grid.secs(first) + if c.freeze { grid.secs(1) / 2.0 } else { p.fps.secs(1) * (-speed).max(0.0) };
        }
        if c.freeze && !still && p.fps.secs(c.len) * xmeml::SLOWEST * grid.map_or(0.0, |g| g.f64()) > 0.5 {
            self.lose(Lost::Hold, x.shown);
        }
        if c.between != Between::Repeat && speed.abs() < 1.0 && !still {
            self.lose(Lost::Between, x.shown);
        }
        let marks = c.marks.iter().filter(|m| (0..c.len).contains(&m.t)).cloned().collect();
        Item {
            name: x.name.into(),
            start: c.start,
            len: c.len,
            off: c.off,
            what,
            at,
            speed,
            curve,
            turn: (0, 0),
            look: None,
            heard: None,
            marks,
        }
    }

    /// Where it is seen in every frame, and what of its look stays here.
    fn look(&mut self, x: &Clipped, item: &mut Item, hands: (i64, i64), spot: Spot) {
        let (p, c) = (x.p, x.c);
        let mut lost = vec![];
        let on = |e: &VisualEffect| !e.off;
        if c.effects.iter().any(on) && c.kind != Kind::Adjust {
            lost.push(Lost::Effects);
        }
        if !c.masks.is_empty() {
            lost.push(Lost::Masks);
        }
        if c.matte.is_some() {
            lost.push(Lost::Matte);
        }
        if c.space.is_some() {
            lost.push(Lost::Space);
        }
        if c.globe.is_some() || p.globe {
            lost.push(Lost::Globe);
        }
        let media = p.media_of(c);
        let again = |m: &Media| m.loops && c.part(p.fps).1 > m.dur + 0.1;
        if media.is_some_and(|m| m.is_lottie() || m.treat.chosen() != Treat::default() || again(m)) {
            lost.push(Lost::Reading);
        }
        if media.is_some_and(|m| m.is_line()) {
            lost.push(Lost::Nested);
        }
        match &c.kind {
            Kind::Adjust => lost.push(Lost::Adjust),
            Kind::Text(_) => lost.push(Lost::Title),
            Kind::Media(_) => {}
            _ => lost.push(Lost::Made),
        }
        if let Kind::Text(s) = &c.kind {
            let plain = TextStyle { text: s.text.clone(), font: s.font.clone(), size: s.size, color: s.color, ..Default::default() };
            let same = TextStyle { bold: s.bold, italic: s.italic, align: s.align, wide: s.wide, ..plain } == *s;
            if !same || Param::TEXT.iter().any(|p| c.params.get(p).is_some_and(|a| !a.keys.is_empty())) {
                lost.push(Lost::Look);
            }
        }
        if c.shutter.unwrap_or(p.shutter) > 0.0 && moves(c) {
            self.lose(Lost::Blur, x.shown);
        }
        if c.blend != Blend::Normal && !has_blend(self.to, c.blend) {
            self.lose(Lost::Blend, x.shown);
        }

        let leads = self.r.leads(p, c).waiting(true);
        let natural = self.r.natural(p, c);
        // what a pixel of the file, or of letters at their own size, is
        let own = match &item.what {
            What::File(f) => self.cuts.files[*f].size,
            What::Line(n) => self.cuts.lines[*n].size,
            _ => (0, 0),
        };
        let own = if own.0 > 0 { (own.0 as f32, own.1 as f32) } else { natural };
        // from nothing into the clip: it gets more and more opaque
        let alone = if x.track.touching(x.i).is_none() { x.track.around(x.i).1 } else { 0 };
        let range = -hands.0..if moves(c) || alone > 0 { c.len + hands.1 } else { 1 - hands.0 };
        let mut all: [Vec<(i64, [f32; 4])>; 5] = Default::default();
        let (mut strange, mut turned) = (false, 0.0f32);
        for k in range {
            let row = crate::render::row(p, c, c.start + k, natural, &leads);
            let u = crate::render::nearest(&row).u;
            strange |= row.len() > 1 || is_strange(&u) || c.moves_letters(k as f64, hands.1);
            let [mid, left, right, top, low] = [[0.5, 0.5], [0.0, 0.5], [1.0, 0.5], [0.5, 0.0], [0.5, 1.0]].map(|[a, b]| u.at(a, b));
            let far = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
            let angle = (right[1] - left[1]).atan2(right[0] - left[0]).to_degrees();
            // on from the frame before, a clip can go around more than once
            turned += (angle - turned + 180.0).rem_euclid(360.0) - 180.0;
            let flip = |on: bool| if on { -1.0 } else { 1.0 };
            let size = [far(left, right) / own.0 * flip(c.flip_h), far(top, low) / own.1 * flip(c.flip_v)];
            let fade =
                c.fade((k as f64 + 0.5).clamp(0.0, c.len as f64 - 0.5)) * if k < alone { (k as f32 + 0.5) / alone as f32 } else { 1.0 };
            let [l, t, r, b] = u.crop;
            let v = [
                [mid[0] - p.w as f32 / 2.0, mid[1] - p.h as f32 / 2.0, 0.0, 0.0],
                [size[0], size[1], 0.0, 0.0],
                [turned, 0.0, 0.0, 0.0],
                [u.more[0] * fade, 0.0, 0.0, 0.0],
                [l, t, 1.0 - r, 1.0 - b],
            ];
            all.iter_mut().zip(v).for_each(|(all, v)| all.push((k, v)));
        }
        if strange {
            lost.push(Lost::Motion);
        }
        let [place, size, turn, alpha, crop] = all;
        let look = Look {
            place: keys(place, 0.1),
            size: keys(size, 0.0005),
            turn: keys(turn, 0.02),
            alpha: keys(alpha, 0.002),
            crop: keys(crop, 0.0005),
            blend: c.blend,
        };
        if look.size.iter().any(|(_, [x, y])| (x.abs() / y.abs().max(1e-6) - 1.0).abs() > 0.005) && !matches!(item.what, What::Text(_)) {
            lost.push(Lost::Stretched);
        }
        if c.flip_h || c.flip_v {
            lost.push(Lost::Mirrored);
        }
        let fit = crate::render::fit(own.0, own.1, (p.w as f32, p.h as f32)).0 / own.0;
        let plain = Look { size: vec![(look.size[0].0, [fit; 2])], ..Look::still(look.size[0].0, look.blend) };
        if !look.near(&plain) && c.kind != Kind::Adjust {
            self.lose(Lost::Place, x.shown);
        }
        item.look = Some(look);
        self.bake(x, item, lost, TrackKind::Video, hands, spot);
    }

    fn sound(&mut self, x: &Clipped, item: &mut Item, spot: Spot) {
        let (p, c) = (x.p, x.c);
        let Some(m) = p.media_of(c) else { return };
        let mut lost = vec![];
        if !m.hidden(c.sound, c.side).is_empty() {
            lost.push(Lost::Hidden);
        }
        if c.sound_effects.iter().any(|e| !e.off) || !c.repairs.is_empty() {
            lost.push(Lost::SoundEffects);
        }
        if m.is_line() {
            lost.push(Lost::Nested);
        }
        let pan = c.params.get(&Param::Pan).is_some_and(|a| a.v != 0.0 || !a.keys.is_empty());
        if pan || !c.route.is_empty() {
            lost.push(Lost::Pan);
        }
        let (nth, channels) = match &item.what {
            What::File(f) => {
                let all = &self.cuts.files[*f].channels;
                let nth = (c.sound as usize).min(all.len().saturating_sub(1));
                let before: usize = all[..nth].iter().map(|n| *n as usize).sum();
                let n = all.get(nth).map_or(2, |n| *n as usize);
                let one = |k: usize| vec![before + 1 + k.min(n - 1)];
                (
                    nth,
                    match c.side {
                        Channel::Both => (before + 1..=before + n).collect(),
                        Channel::Left => one(0),
                        Channel::Right => one(1),
                    },
                )
            }
            _ => (0, vec![1, 2]),
        };
        // one that fades into silence, or out of it, has no partner for a crossfade
        let partner = |i: usize| x.track.touching(i).filter(|b| p.sounds(b) && p.sounds(&x.track.clips[i])).is_some();
        let next = x.i + 1;
        let (into, out) = (x.track.around(x.i), if next < x.track.clips.len() { x.track.around(next) } else { (0, 0) });
        let into = Some(into).filter(|t| t.0 + t.1 > 0 && x.track.touching(x.i).is_some() && !partner(x.i));
        let out = Some(out).filter(|t| t.0 + t.1 > 0 && x.track.touching(next).is_some() && !partner(next));
        let quarter = |k: i64, (a, b): (i64, i64)| (k as f32 / (a + b) as f32).clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
        let turn = if partner(x.i) { item.turn } else { (0, 0) };
        let tail = if next < x.track.clips.len() && partner(next) { self.turn(x, next).1 } else { 0 };
        let gain = from_db(c.gain);
        let moves = c.params.get(&Param::Volume).is_some_and(|a| !a.keys.is_empty()) || !c.drives.is_empty() || c.fade_in + c.fade_out > 0;
        let moves = moves || !x.track.auto.volume.keys.is_empty() || into.is_some() || out.is_some();
        let range = -turn.0..if moves { c.len + tail + 1 } else { 1 - turn.0 };
        let level = range.map(|k| {
            let mut v = p.value(c, Param::Volume, k as f64, &|_, _| None) * c.fade((k as f64).clamp(0.0, c.len as f64)) * gain;
            v *= x.track.value(Lane::Volume, (c.start + k) as f64);
            v *= into.map_or(1.0, |t| quarter(k + t.0, t).sin()) * out.map_or(1.0, |t| quarter(k - c.len + t.0, t).cos());
            (k, [v, 0.0, 0.0, 0.0])
        });
        let level: Keys<1> = keys(level.collect(), 0.002);
        if level.iter().any(|l| l.1[0] > LOUDEST_THERE) {
            self.lose(Lost::Loud, x.shown);
        }
        if level.len() > 1 || (level[0].1[0] - 1.0).abs() > 0.002 {
            self.lose(Lost::Volume, x.shown);
        }
        item.heard = Some(Heard { nth, channels, level, turn });
        self.bake(x, item, lost, TrackKind::Audio, (turn.0, tail), spot);
    }

    /// The sound of a clip from a file that was made of it. Beside a picture it becomes a clip of its own.
    fn sound_from(&mut self, x: &Clipped, item: &mut Item, file: What, at: f64, hands: (i64, i64)) {
        let level = (-hands.0..=x.c.len + hands.1).map(|k| (k, [x.track.value(Lane::Volume, (x.c.start + k) as f64), 0.0, 0.0, 0.0]));
        let heard = item.heard.take().map(|h| Heard { nth: 0, channels: vec![1, 2], level: keys(level.collect(), 0.002), turn: h.turn });
        let own = Item { what: file, at, speed: 1.0, curve: vec![], look: None, heard, marks: vec![], ..item.clone() };
        if item.look.is_some() {
            self.apart.push(own);
        } else {
            *item = own;
        }
    }

    /// Takes the file that was made of a clip, or puts it on the list of those that could be.
    fn bake(&mut self, x: &Clipped, item: &mut Item, lost: Vec<Lost>, kind: TrackKind, hands: (i64, i64), spot: Spot) {
        let words = |l: &Lost| matches!(l, Lost::Title | Lost::Look);
        let lost: Vec<Lost> = lost.into_iter().filter(|l| words(l) || l.of(self.to)).collect();
        if let Some(b) = self.baked.get(&(spot, kind == TrackKind::Audio)) {
            let (path, lead) = (b.path.clone(), x.p.fps.secs(b.lead));
            let Ok(m) = crate::media::probe(&path) else { return };
            // the one of a picture has a sound that says nothing
            let m = Media { audio: m.audio && kind == TrackKind::Audio, ..m };
            let fit = x.p.w as f32 / m.w.max(1) as f32;
            let file = What::File(self.file(&m, x.p.fps));
            if kind == TrackKind::Audio {
                return self.sound_from(x, item, file, lead, hands);
            }
            (item.what, item.at, item.speed) = (file, lead, 1.0);
            item.curve.clear();
            item.look = item.look.take().map(|l| Look { size: vec![(-hands.0, [fit; 2])], ..Look::still(-hands.0, l.blend) });
            return;
        }
        let as_text = lost.iter().all(words) && !self.titles && self.to != Program::Edl;
        let can = !lost.is_empty() && !as_text && !x.c.off && lost.iter().all(|l| l.bakes(kind));
        if can {
            let range = (x.c.start - hands.0, x.c.end() + hands.1);
            self.bakes.push(Bake { spot, kind, name: x.name.into(), p: x.alone(kind, hands), range, lead: hands.0 });
        }
        if !(can && self.bake) {
            lost.into_iter().for_each(|l| self.lose(l, x.shown));
        }
    }
}

/// a clip in its track, with the name people know it by
struct Clipped<'a> {
    p: &'a Project,
    track: &'a Track,
    i: usize,
    c: &'a Clip,
    name: &'a str,
    /// the same in the language of the window
    shown: &'a str,
    seen: bool,
}

impl Clipped<'_> {
    /// The project with nothing seen or heard but this clip, which is longer by what the crossfades at its ends need.
    fn alone(&self, kind: TrackKind, hands: (i64, i64)) -> Project {
        let mut q = self.p.clone();
        (q.linked, q.magnetic, q.range, q.sound_end) = (false, false, None, true);
        (q.master, q.buses) = (Master::default(), vec![]);
        // others stay where they are, this one may follow them or be cut by them
        q.tracks.iter_mut().for_each(|t| (t.hide, t.mute, t.solo, t.lock) = (true, true, false, false));
        q.tracks.iter_mut().for_each(|t| t.clips.retain(|c| c.id != self.c.id));
        let mut c = Clip { trans: None, group: None, blend: Blend::Normal, ..self.c.clone() };
        if self.track.touching(self.i).is_none() {
            c.fade_in = c.fade_in.max(self.track.around(self.i).1);
        }
        c.muted = kind == TrackKind::Video;
        let n = q.add_track(kind);
        q.tracks[n].clips.push(c);
        q.trim_start(self.c.id, self.c.start - hands.0, false);
        q.trim_end(self.c.id, self.c.end() + hands.1, false);
        q
    }
}

impl Look {
    /// in the middle and as it is, from frame `k` on
    fn still(k: i64, blend: Blend) -> Look {
        Look {
            place: vec![(k, [0.0; 2])],
            size: vec![(k, [1.0; 2])],
            turn: vec![(k, [0.0])],
            alpha: vec![(k, [1.0])],
            crop: vec![(k, [0.0; 4])],
            blend,
        }
    }
    /// one cannot see the difference, both stand still
    fn near(&self, o: &Look) -> bool {
        fn same<const N: usize>(a: &Keys<N>, b: &Keys<N>, by: f32) -> bool {
            a.len() == 1 && b.len() == 1 && a[0].1.iter().zip(b[0].1).all(|(a, b)| (a - b).abs() < by)
        }
        same(&self.place, &o.place, 0.1)
            && same(&self.size, &o.size, 0.001)
            && same(&self.turn, &o.turn, 0.02)
            && same(&self.alpha, &o.alpha, 0.002)
            && same(&self.crop, &o.crop, 0.0005)
    }
}

/// the same +12 dB as in rustcut, the others stop there
const LOUDEST_THERE: f32 = LOUDEST + 0.001;

/// Can anything that is seen of it be different in another frame?
fn moves(c: &Clip) -> bool {
    let still = |p: &Param| matches!(p, Param::Time | Param::Volume | Param::Pan);
    c.params.iter().any(|(p, a)| !still(p) && !a.keys.is_empty())
        || !c.drives.is_empty()
        || c.follow.is_some()
        || c.aim.is_some()
        || c.orient
        || c.space.is_some()
        || !(c.anim_in.is_empty() && c.anim_out.is_empty() && c.anim_loop.is_empty())
        || c.fade_in + c.fade_out > 0
}

/// more than moved, turned, scaled and see-through: in perspective, behind an edge, blurred or torn
fn is_strange(u: &Uniform) -> bool {
    let [l, t, r, b] = u.mask;
    let straight = u.ax[0] * u.ax[2] + u.ax[1] * u.ax[3];
    let sides = u.ax[0].hypot(u.ax[1]) * u.ax[2].hypot(u.ax[3]);
    u.depth[0] != 0.0
        || u.depth[1] != 0.0
        || straight.abs() > sides * 0.002
        || l > 0.0
        || t > 0.0
        || r < 1.0
        || b < 1.0
        || u.iris[2] < 1e6
        || u.fx[0] != 0.0
        || u.fx[1] != 0.0
        || u.blur != [0.0; 4]
}

fn has_blend(to: Program, b: Blend) -> bool {
    match to {
        Program::Premiere | Program::Resolve => xmeml::blend(b).is_some(),
        Program::FinalCut => fcpxml::blend(b).is_some(),
        Program::Edl => false,
    }
}

/// The fewest points with straight lines between them that are never off by more than `most`, both ends are kept.
fn thin<const N: usize>(all: &[(i64, [f64; N])], most: [f64; N]) -> Vec<(i64, [f64; N])> {
    let Some(last) = all.len().checked_sub(1) else { return vec![] };
    let mut keep = std::collections::BTreeSet::from([0, last]);
    let mut todo = vec![(0, last)];
    while let Some((a, b)) = todo.pop() {
        let (from, to) = (all[a], all[b]);
        let off = |i: usize| {
            let x = (all[i].0 - from.0) as f64 / (to.0 - from.0) as f64;
            (0..N).map(|n| (from.1[n] + (to.1[n] - from.1[n]) * x - all[i].1[n]).abs() / most[n]).fold(0.0, f64::max)
        };
        if let Some((i, far)) = (a + 1..b).map(|i| (i, off(i))).max_by(|a, b| a.1.total_cmp(&b.1))
            && far > 1.0
        {
            keep.insert(i);
            todo.extend([(a, i), (i, b)]);
        }
    }
    keep.into_iter().map(|i| all[i]).collect()
}

/// The first `N` numbers of each frame as keys. One is enough for what stands still.
fn keys<const N: usize>(all: Vec<(i64, [f32; 4])>, most: f32) -> Keys<N> {
    let all: Vec<(i64, [f64; N])> = all.into_iter().map(|(k, v)| (k, std::array::from_fn(|n| v[n] as f64))).collect();
    let same = all.iter().all(|a| a.1.iter().zip(all[0].1).all(|(a, b)| (a - b).abs() <= most as f64 / 2.0));
    let all = if same { all[..1].to_vec() } else { thin(&all, [most as f64; N]) };
    all.into_iter().map(|(k, v)| (k, v.map(|v| v as f32))).collect()
}

/// A count of frames as a clock shows it. One that drops leaves out numbers, not frames.
fn clock(frames: i64, base: i64, drops: bool) -> String {
    let mut n = frames.max(0);
    if drops {
        let (out, minute) = (base / 15, base * 60 - base / 15);
        let (tens, rest) = (n / (minute * 10 + out), n % (minute * 10 + out));
        n += out * 9 * tens + if rest >= base * 60 { out * (1 + (rest - base * 60) / minute) } else { 0 };
    }
    let (s, mark) = (n / base, if drops { ';' } else { ':' });
    format!("{:02}:{:02}:{:02}{mark}{:02}", s / 3600 % 24, s / 60 % 60, s % 60, n % base)
}

/// pictures in a second of the clock: 30 for 29.97
fn base(fps: Fps) -> i64 {
    (fps.f64().round() as i64).max(1)
}

/// A path as an address, whatever letters are in it. `host` stands before a path on this computer.
fn address(path: &Path, host: &str) -> String {
    let text = path.as_os_str().as_encoded_bytes();
    let windows = text.get(1) == Some(&b':') || text.starts_with(br"\\");
    let mut out = String::from("file://");
    let slashed: Vec<u8> = text.iter().map(|b| if windows && *b == b'\\' { b'/' } else { *b }).collect();
    let rest = match slashed.strip_prefix(b"//") {
        // a folder that another computer shares has the name of that in front
        Some(shared) if windows => shared,
        _ => {
            out += host;
            if !slashed.starts_with(b"/") {
                out.push('/');
            }
            &slashed
        }
    };
    for b in rest {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => out.push(*b as char),
            b => out += &format!("%{b:02X}"),
        }
    }
    out
}
