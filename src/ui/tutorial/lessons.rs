//! Short lessons for whoever has done the first course, each on the same example.
use super::course::{Make, Moment, Part, Thing};
use super::{At, CUTTING, Say, Step, Tour, act, find, first, say};
use crate::model::*;
use crate::ui::widgets::icons;
use crate::ui::workspace::Panel;
use crate::ui::{Action, Editor, inspector, library};

pub struct Lesson {
    /// what the settings remember it by
    pub key: &'static str,
    pub name: &'static str,
    pub steps: &'static [Step],
    /// of a course that is data, instead of `steps`
    pub parts: &'static [Part],
}

use Step::*;
pub static LESSONS: [Lesson; 10] = [
    Lesson { key: "first", name: "The first steps", steps: &[], parts: first::PARTS },
    Lesson { key: "text", name: "Change a text and how it looks", steps: &[Rewrite, Restyle, Appear], parts: &[] },
    Lesson { key: "layers", name: "Photos and videos on top of each other", steps: &[Above, Shrink, Corner], parts: &[] },
    Lesson { key: "effects", name: "Transitions and effects", steps: &[Turn, Effect], parts: &[] },
    Lesson { key: "speed", name: "Faster, slower, and a moment that stands still", steps: &[Faster, Still], parts: &[] },
    Lesson { key: "captions", name: "Captions from speech", steps: &[Captions, Listen], parts: &[] },
    Lesson { key: "beat", name: "Cut to the beat of the music", steps: &[FindBeat, CutBeat], parts: &[] },
    Lesson { key: "person", name: "Remove the background behind a person", steps: &[Person], parts: &[] },
    Lesson { key: "record", name: "Record the screen, the webcam and your voice", steps: &[Recorder, Sources], parts: &[] },
    Lesson { key: "keys", name: "Make something move from here to there", steps: &[KeyOn, KeyTime, KeyMove, KeyPlay], parts: &[] },
];

const LIBRARY: &[Panel] = &[Panel::Library, Panel::Timeline];
const DETAILS: &[Panel] = &[Panel::Details, Panel::Player];
const PLAYER: &[Panel] = &[Panel::Player];

impl Tour {
    /// The example with the grey part cut out, and what a lesson needs on top of it: a title, the balloon, and the music under it.
    pub(super) fn prepare(&mut self, lesson: &Lesson) -> Project {
        let mut p = (*self.start).clone();
        let tune = Thing::Tune;
        let all = [
            Make::Put(Thing::Film),
            Make::Cut(Moment::Cut1),
            Make::Cut(Moment::Cut2),
            Make::Remove(Thing::Snail),
            Make::Put(tune),
            Make::Begin(tune, Moment::CountEnd),
            Make::Move(tune, Moment::Start),
            Make::End(tune, Moment::FilmEnd),
        ];
        let own = match lesson.key {
            "keys" => Some(Thing::Balloon),
            "text" => Some(Thing::Title),
            _ => None,
        };
        all.into_iter().chain(own.map(Make::Put)).for_each(|m| self.make(&mut p, m));
        let none = Default::default();
        self.balloon = self.thing(&p, &none, Thing::Balloon).unwrap_or(0);
        self.title_clip = self.thing(&p, &none, Thing::Title).unwrap_or(0);
        p
    }
}

fn film_clip(p: &Project, c: &Clip) -> bool {
    p.media_of(c).is_some_and(|m| m.video)
}

/// The film that lies on a track above the others.
fn above(p: &Project) -> Option<&Clip> {
    let video = p.of_kind(TrackKind::Video);
    video.iter().skip(1).flat_map(|t| &p.tracks[*t].clips).find(|c| film_clip(p, c))
}

/// The one clip of the film that is selected.
fn chosen(ed: &Editor) -> Option<&Clip> {
    let c = ed.p.clip(*ed.sel.first()?)?;
    (ed.sel.len() == 1 && film_clip(&ed.p, c)).then_some(c)
}

impl Tour {
    /// What is left to do in a step of one of the short lessons. None: it is done.
    pub(super) fn lesson_now(&mut self, step: Step, ed: &Editor) -> Option<Say> {
        let p = &*ed.p;
        let found = self.found[self.step].clone();
        let clips = || p.tracks.iter().flat_map(|t| &t.clips);
        let undo = || super::undo(CUTTING);
        let selected = |id: Id| ed.sel.len() == 1 && ed.sel.contains(&id);
        let in_details = |tab: &'static str| inspector::at(&ed.ctx) == tab;
        let main = || p.of_kind(TrackKind::Video).first().map_or(&[][..], |t| &p.tracks[*t].clips[..]);
        let show_only = |s: Option<Say>| s.map(|s| Say { enough: true, ..s });
        match step {
            Rewrite | Restyle | Appear => {
                let Some(c) = p.clip(self.title_clip) else { return undo() };
                let (now, was) = (c, found.clip(self.title_clip).unwrap_or(c));
                let (Kind::Text(now_style), Kind::Text(was_style)) = (&now.kind, &was.kind) else { return None };
                match step {
                    Rewrite if now_style.text != was_style.text && !now_style.text.trim().is_empty() => None,
                    Rewrite => say(t!("Double-click the text in the player and type something else."), At::Seen(c.id), PLAYER),
                    Restyle if *now_style != (TextStyle { text: now_style.text.clone(), ..was_style.clone() }) => None,
                    Restyle if now.space != was.space => None,
                    Appear if now.anim_in != was.anim_in || now.anim_loop != was.anim_loop || now.anim_out != was.anim_out => None,
                    _ if !selected(c.id) => say(t!("Click the text."), At::Seen(c.id), PLAYER),
                    Restyle if !in_details("Text") => say(t!("Open the Text tab."), At::Details("Text"), DETAILS),
                    Restyle => say(t!("Everything about the text is here on the right. Try another style."), At::Named("styles"), DETAILS),
                    _ if !in_details("Animation") => {
                        say(t!("Text can move too, when it comes and goes. Open Animation."), At::Details("Animation"), DETAILS)
                    }
                    _ => say(
                        t!("Pick how it comes in, and you'll see it in the player right away."),
                        At::Named(Panel::Details.name()),
                        DETAILS,
                    ),
                }
            }
            Above => {
                if above(p).is_some() {
                    return None;
                }
                if library::at(&ed.ctx) != "Media" {
                    return say(t!("Open Media, that's where your files are."), At::Tab("Media"), LIBRARY);
                }
                let text = t!("Whatever's higher on the timeline covers what's below. Drag this film onto the free space above the clips.");
                say(text, At::File(self.film), LIBRARY)
            }
            Shrink | Corner => {
                let Some(c) = above(p) else { return undo() };
                let was = found.clip(c.id).unwrap_or(c);
                let differs = |a: Param| (c.get(a, 0.0) - was.get(a, 0.0)).abs() > 0.02;
                match step {
                    Shrink if c.get(Param::Scale, 0.0) < 0.9 => None,
                    Corner if differs(Param::X) || differs(Param::Y) => None,
                    _ if !selected(c.id) => say(t!("Click the film that's on top."), At::Clip(c.id), CUTTING),
                    Shrink => say(t!("Now it covers everything. Pull a corner to shrink it."), At::Named("picture"), PLAYER),
                    _ => say(t!("Drag it into a corner, and you can see both at once."), At::Named("picture"), PLAYER),
                }
            }
            Turn => {
                if clips().any(|c| c.trans.is_some()) {
                    return None;
                }
                if main().len() < 2 {
                    return undo();
                }
                if library::at(&ed.ctx) != "Transitions" {
                    return say(t!("A transition takes you from one clip to the next. Open Transitions."), At::Tab("Transitions"), LIBRARY);
                }
                say(t!("Drag one onto the cut between the clips, or press its +."), At::Named(Panel::Library.name()), LIBRARY)
            }
            Effect => {
                if clips().any(|c| !c.effects.is_empty()) {
                    return None;
                }
                if main().is_empty() {
                    return undo();
                }
                if library::at(&ed.ctx) != "Effects" {
                    return say(t!("Effects change how a clip looks. Open Effects."), At::Tab("Effects"), LIBRARY);
                }
                let text = t!("Drag one onto a clip, or press its +. You'll find its settings on the right.");
                say(text, At::Named(Panel::Library.name()), LIBRARY)
            }
            Faster | Still => {
                let Some(first) = main().first() else { return undo() };
                if step == Still {
                    if clips().any(|c| c.freeze) {
                        return None;
                    }
                    let text = t!("You can freeze a moment. Put the playhead anywhere you like and press the snowflake.");
                    return act(text, At::Named(Action::Freeze.info().0), CUTTING, Action::Freeze);
                }
                if clips().any(|c| c.speed != 1.0 || c.ramp.is_some()) {
                    return None;
                }
                if chosen(ed).is_none() {
                    return say(t!("Click a clip of the film."), At::Clip(first.id), CUTTING);
                }
                if !in_details("Speed") {
                    return say(t!("Open Speed."), At::Details("Speed"), DETAILS);
                }
                let text = t!("Pick 2x. The clip gets shorter, and whatever comes after it moves up.");
                say(text, At::Named("speeds"), &[Panel::Details, Panel::Timeline])
            }
            Captions => {
                if find(&ed.ctx, Panel::Captions.name()).is_some() {
                    return None;
                }
                if library::at(&ed.ctx) != "Text" {
                    return say(t!("rustcut can write down what's said in a video. Open Text."), At::Tab("Text"), &[Panel::Library]);
                }
                say(t!("Open Captions."), At::Job(icons::SUBTITLES), &[Panel::Library])
            }
            Listen => {
                if ed.speech.is_open() {
                    self.seen = true;
                    let text = t!(
                        "This is where it starts listening. It downloads what it needs once, and only if you say so. Nobody talks in our film, so just close this window."
                    );
                    return say(text, At::Named("speech"), &[]);
                }
                if self.seen {
                    return None;
                }
                say(t!("Press From speech and take a look."), At::Named("from_speech"), &[Panel::Captions])
            }
            FindBeat | CutBeat => {
                let Some(tune) = clips().find(|c| c.media() == Some(self.tune)) else { return undo() };
                let done = match step {
                    FindBeat => p.media(self.tune).is_some_and(|m| !m.beats.at.is_empty()),
                    _ => main().len() > found.of_kind(TrackKind::Video).first().map_or(0, |t| found.tracks[*t].clips.len()),
                };
                if done {
                    return None;
                }
                let Some(film) = main().first() else { return undo() };
                match step {
                    FindBeat if !selected(tune.id) => say(t!("Click the music on the timeline."), At::Clip(tune.id), CUTTING),
                    CutBeat if chosen(ed).is_none() => say(t!("Now click a clip of the film."), At::Clip(film.id), CUTTING),
                    _ if library::at(&ed.ctx) != "Sound" => say(t!("Open Sound."), At::Tab("Sound"), LIBRARY),
                    FindBeat => say(t!("rustcut can hear the beat. Press Find the beat."), At::Job(icons::WAVEFORM), LIBRARY),
                    _ => say(t!("Press Cut on the beat. The film gets a cut on every beat."), At::Job(icons::SCISSORS), LIBRARY),
                }
            }
            Person => {
                if library::at(&ed.ctx) != "Effects" {
                    return say(t!("Open Effects."), At::Tab("Effects"), &[Panel::Library]);
                }
                let text = t!(
                    "No background keeps only the person in a video, no green screen needed. There's nobody in our film, so just remember where it is."
                );
                show_only(say(text, At::Named("No background"), &[Panel::Library]))
            }
            Recorder => {
                if find(&ed.ctx, Panel::Record.name()).is_some() {
                    return None;
                }
                let text = t!("Open Tools and pick Record the screen. That just opens the panel, it isn't recording yet.");
                act(text, At::Named("Tools"), &[], Action::RecordScreen)
            }
            Sources => {
                let text = t!(
                    "Switch on what you want: the screen, the webcam, your voice, the computer's sound. Each one becomes its own clip. The button below starts and stops recording."
                );
                show_only(say(text, At::Named(Panel::Record.name()), &[Panel::Record]))
            }
            KeyOn | KeyTime | KeyMove | KeyPlay => self.keys_now(step, ed),
            _ => None,
        }
    }

    fn keys_now(&mut self, step: Step, ed: &Editor) -> Option<Say> {
        let Some(c) = ed.p.clip(self.balloon) else { return super::undo(CUTTING) };
        let keys: Vec<i64> = [Param::X, Param::Y].iter().filter_map(|a| c.params.get(a)).flat_map(|a| &a.keys).map(|k| k.t).collect();
        let (first, last) = (keys.iter().min().copied(), keys.iter().max().copied());
        let selected = ed.sel.len() == 1 && ed.sel.contains(&c.id);
        match step {
            KeyPlay => {
                self.seen |= ed.rate != 0.0;
                let text = t!("Press play and watch it fly.");
                (!self.seen || ed.rate != 0.0).then(|| act(text, At::Named(Action::Play.info().0), PLAYER, Action::Play)).flatten()
            }
            KeyMove if first < last => None,
            KeyTime if first < last => None,
            KeyTime if first.is_some_and(|f| ed.head() - c.start - f >= 30 && ed.head() < c.end()) => None,
            KeyOn if first.is_some() => None,
            KeyTime if first.is_some() => say(t!("Now move on in time: drag the playhead to the right."), At::Frame(c.end() - 12), CUTTING),
            _ if !selected => say(t!("Click the balloon."), At::Seen(c.id), PLAYER),
            KeyMove if first.is_some() => {
                let text =
                    t!("Drag the balloon somewhere else. rustcut remembers that spot too and moves the balloon from one to the other.");
                say(text, At::Named("picture"), PLAYER)
            }
            _ if inspector::at(&ed.ctx) != "Position" => say(t!("Open Position."), At::Details("Position"), DETAILS),
            _ => {
                let text = t!("This diamond remembers where the balloon is right now. Press it.");
                say(text, At::Named("key_place"), DETAILS)
            }
        }
    }
}

impl Editor {
    /// Puts selection, playhead and library where a step begins.
    pub(super) fn enter_step(&mut self, step: Step, title: Id, balloon: Id) {
        let film = above(&self.p).map(|c| c.id);
        let start = |ed: &Editor, id: Id| ed.p.clip(id).map_or(0, |c| c.start + 20.min(c.len / 2));
        match step {
            Rewrite => self.seek(start(self, title)),
            Restyle | Appear => {
                self.seek(start(self, title));
                self.sel = [title].into();
            }
            Above => {
                library::open_first(&self.ctx, "Media");
                self.seek(0);
            }
            Shrink | Corner => {
                self.sel = film.into_iter().collect();
                self.go_see(&self.sel.clone());
            }
            Turn => self.seek(super::GREY.0 - 20),
            Effect => {
                library::effects::look_for(&self.ctx, "");
                self.seek(super::GREY.0 + 30);
            }
            Person => library::effects::look_for(&self.ctx, t!("No background")),
            Still => self.seek(20),
            FindBeat | CutBeat => library::open_part(&self.ctx, "Sound", "sound", 3),
            KeyOn | KeyPlay => {
                self.seek(start(self, balloon) - 15);
                self.sel = [balloon].into();
            }
            KeyTime | KeyMove => self.sel = [balloon].into(),
            _ => {}
        }
    }
}
