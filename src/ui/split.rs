//! "Split the song": asks which parts somebody wants, says what it takes, and lays them under the clip. audio/split.rs does it.
use crate::audio::{apart, song_of, span_of, write_parts};
use crate::fetch::{self, SONGS, State as File};
use crate::model::*;
use crate::speech::{self, Progress, engine};
use crate::ui::speech::card;
use crate::ui::widgets::{big, choice, clock, elide, main, window};
use crate::ui::{Editor, Msg, fetching, theme};
use eframe::egui::{self, RichText, Sense, Ui, vec2};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

const TITLE: &str = "Split the song";

/// how it was used last
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub into: Into,
    /// how many seconds a second of sound took the last time on this computer, 0 when nobody has tried it
    pub pace: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Into {
    #[default]
    Four,
    Two,
    Voice,
    Music,
}

const WAYS: [(Into, &str, &str); 4] = [
    (Into::Four, "Four parts", "Voice, drums, bass and the rest"),
    (Into::Two, "Voice and music", "Two parts, to set how loud each is"),
    (Into::Voice, "Only the voice", "For a remix or to understand the words"),
    (Into::Music, "Only the music", "To sing or speak over it"),
];

impl Into {
    fn parts(self) -> &'static [SongPart] {
        match self {
            Into::Four => &[SongPart::Voice, SongPart::Drums, SongPart::Bass, SongPart::Rest],
            Into::Two => &[SongPart::Voice, SongPart::Music],
            Into::Voice => &[SongPart::Voice],
            Into::Music => &[SongPart::Music],
        }
    }
}

#[derive(Default)]
pub struct State {
    open: bool,
    of: Option<Of>,
    /// all of the file although the clip uses less of it
    whole: bool,
    run: Option<Run>,
}

/// What is taken apart: a clip, or a file that need not be on the timeline.
#[derive(Clone)]
struct Of {
    /// as it was when somebody asked. For a file it is one that is nowhere
    clip: Clip,
    file: bool,
}

struct Run {
    prog: Arc<Progress>,
    opened: usize,
}

/// for the clip that is selected or at the playhead
pub fn open(ed: &mut Editor) {
    let ids: Vec<Id> = if ed.sel.is_empty() { ed.under_head(ed.head()) } else { ed.selected().into_iter().collect() };
    let heard = ids.iter().filter_map(|id| ed.p.clip(*id)).find(|c| ed.p.sounds(c)).cloned();
    match heard {
        Some(clip) => open_for(ed, Of { clip, file: false }),
        None if ed.split.run.is_some() => ed.split.open = true,
        None => ed.say("Select a clip with sound first"),
    }
}
pub fn open_file(ed: &mut Editor, media: Id) {
    open_for(ed, Of { clip: Clip::new(0, Kind::Media(media), 0, 1), file: true });
}
fn open_for(ed: &mut Editor, of: Of) {
    let st = &mut ed.split;
    st.open = true;
    if st.run.is_none() {
        (st.of, st.whole) = (Some(of), false);
    }
}

impl State {
    /// another project is opened
    pub fn forget(&mut self) {
        self.run.iter().for_each(|r| r.prog.stop.store(true, Relaxed));
        *self = Default::default();
    }
}

/// a small line in the bar at the top while the window is closed
pub fn progress(ed: &mut Editor, ui: &mut Ui) {
    let Some(r) = ed.split.run.as_ref().filter(|_| !ed.split.open) else { return };
    let part = (r.prog.part() * 100.0).floor();
    if ui.add(big(&tf!("Splitting {part:.0}%"))).on_hover_text(t!("Splits a song into its parts. Click to see more")).clicked() {
        ed.split.open = true;
    }
    ui.ctx().request_repaint_after(Duration::from_millis(500));
}

pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    if !ed.split.open {
        return;
    }
    let mut st = std::mem::take(&mut ed.split);
    let mut open = true;
    window(ctx, TITLE, "split", &mut open, 440.0, None, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        if st.run.is_some() {
            // what it still says after that nobody hears
            if let Some(r) = st.run.take_if(|r| running(ui, &r.prog)) {
                r.prog.stop.store(true, Relaxed);
            }
        } else if !speech::ready() {
            ui.label(t!("This copy of rustcut was built without the part that splits songs. The ones from the download page have it."));
        } else {
            ask(ed, ui, &mut st);
        }
    });
    st.open &= open;
    ed.split = st;
}

/// True when somebody wants no more of it.
fn running(ui: &mut Ui, prog: &Progress) -> bool {
    let part = prog.part();
    ui.label(RichText::new(format!("{:.0}%", (part * 100.0).floor())).font(theme::strong(theme::BIG)));
    fetching::bar(ui, part, ui.available_width());
    ui.label(match prog.left() {
        Some(secs) => tf!("{} left", clock(secs.max(1.0))),
        None if prog.all.load(Relaxed) == 0 => t!("Preparing the sound").into(),
        None if part >= 1.0 => t!("Writing the files").into(),
        None => t!("Listening to the first seconds").into(),
    });
    ui.weak(t!("You can close this window and keep editing. The parts appear when it is done."));
    ui.ctx().request_repaint_after(Duration::from_millis(250));
    ui.add(big("Cancel")).clicked()
}

/// How long a second of sound takes where nobody has tried it yet, for the processor: the time of one core that counts.
const CORE: f32 = 25.0;
/// Before it begins it reads 1.8 GB from the disk, and it listens to some seconds around the part.
const BEFORE: f32 = 10.0;
const AROUND: f32 = 4.0;

fn ask(ed: &mut Editor, ui: &mut Ui, st: &mut State) {
    let found = st.of.clone().and_then(|of| Some((ed.p.media_of(&of.clip)?.clone(), of)));
    let Some((m, of)) = found else {
        ui.label(t!("The song is not in the project any more"));
        return;
    };
    let all = (0.0, m.dur);
    let used = if of.file { all } else { part_of(&of.clip, &m, ed.p.fps) };
    let longer = m.dur - (used.1 - used.0) > 2.0;
    let part = if st.whole { all } else { used };
    let secs = part.1 - part.0;

    let rect = ui.allocate_exact_size(vec2(ui.available_width(), theme::ROW), Sense::hover()).0;
    let name = tf!("{}, {}", m.shown(), clock(secs));
    elide(ui.painter(), rect.left_center(), rect.width(), &name, theme::BODY, theme::DIM);
    let c = &mut ed.settings.split;
    let was = c.into;
    for (into, name, about) in WAYS {
        if card(ui, t!(name), t!(about), "", c.into == into, true) {
            c.into = into;
        }
    }
    let pace = if c.pace > 0.0 { c.pace } else { CORE / engine::threads() as f32 };
    let known = c.pace > 0.0;
    if was != c.into {
        ed.save_settings();
    }
    if longer {
        let rect = ui.allocate_exact_size(vec2(ui.available_width(), theme::ROW), Sense::hover()).0;
        let (some, every) = (tf!("What the clip uses, {}", clock(used.1 - used.0)), tf!("The whole file, {}", clock(m.dur)));
        let parts = [(&some[..], "", !st.whole), (&every[..], t!("Then the clips can be made longer afterwards"), st.whole)];
        if let Some(i) = choice(ui, rect, &parts) {
            st.whole = i == 1;
        }
    }

    ui.add_space(2.0);
    if fetch::together(&SONGS) == File::Here {
        if ui.add(main(TITLE).min_size(vec2(ui.available_width().min(260.0), theme::BAR))).clicked() {
            begin(ed, st, of, part);
            return;
        }
    } else {
        fetching::show_all(ed, ui, &SONGS);
    }
    let time = clock(((secs as f32 + AROUND) * pace + BEFORE) as f64);
    ui.weak(if known {
        tf!("It takes about {time} on this computer. You can keep editing meanwhile.")
    } else {
        tf!("It takes about {time} with the processor of this computer, and far less with a good graphics card. You can keep editing meanwhile.")
    });
    ui.weak(t!("Traces of the other instruments stay in every part. Nothing leaves this computer."));
    let made = t!("Made with Stem Fission by Meta (MIT licence). rustcut is not a product of Meta.");
    ui.hyperlink_to(RichText::new(made).size(theme::SMALL.size), "https://github.com/facebookresearch/stem-fission");
}

/// the seconds of the file that a clip uses
fn part_of(c: &Clip, m: &Media, fps: Fps) -> (f64, f64) {
    let (from, to) = c.part(fps);
    (from.clamp(0.0, m.dur), to.clamp(0.0, m.dur))
}

fn begin(ed: &mut Editor, st: &mut State, of: Of, part: (f64, f64)) {
    let prog = Arc::new(Progress::default());
    st.run = Some(Run { prog: prog.clone(), opened: ed.opened() });
    let (p, bank, folder, parts) = (ed.p.clone(), ed.bank.clone(), ed.beside("Split songs"), ed.settings.split.into.parts());
    ed.spawn_here(move || {
        let done = work(&p, &bank, &of, part, parts, &folder, &prog);
        // from the first piece on, before that it reads the model from the disk
        let pace = prog.first.lock().unwrap().filter(|_| done.is_ok()).and_then(|(at, done)| {
            let secs = (prog.done.load(Relaxed) - done) as f32 / 1000.0;
            (secs > 20.0).then(|| at.elapsed().as_secs_f32() / secs)
        });
        Msg::Do(Box::new(move |ed| {
            let mine = |r: &mut Run| Arc::ptr_eq(&r.prog, &prog) && r.opened == ed.opened;
            if ed.split.run.take_if(mine).is_none() {
                return;
            }
            if let Some(pace) = pace {
                ed.settings.split.pace = pace;
                ed.save_settings();
            }
            match done {
                Ok(apart) => ed.came_apart(&p, &of, apart),
                Err(e) => ed.complain(e),
            }
        }))
    });
}

fn work(
    p: &Project,
    bank: &crate::audio::Bank,
    of: &Of,
    part: (f64, f64),
    parts: &[SongPart],
    folder: &std::path::Path,
    prog: &Progress,
) -> Result<Apart, String> {
    let program = engine::program().ok_or(t!("This copy of rustcut was built without the part that splits songs"))?;
    let models = SONGS.map(|i| i.path().filter(|_| i.right()));
    let [Some(a), Some(b)] = models else {
        return Err(t!("The files of Stem Fission were damaged and have been deleted. Download them again").into());
    };
    let song = song_of(bank, p, &of.clip, &prog.stop)?;
    let span = span_of(&song, part).ok_or(t!("There is no sound in this part"))?;
    let three = apart(&program, [&a, &b], &song, span, prog)?;
    // it can also come from the cache, then nothing was said about it
    prog.all.fetch_max(1, Relaxed);
    prog.done.store(prog.all.load(Relaxed), Relaxed);
    let m = p.media_of(&of.clip).ok_or(t!("The song is not in the project any more"))?;
    let name = m.path.file_stem().filter(|_| !m.is_line()).map_or(m.shown().to_string(), |s| s.to_string_lossy().into_owned());
    let hidden = m.hidden(of.clip.sound, of.clip.side);
    let files = write_parts(&song, &three, span, parts, &hidden, (folder, &crate::export::tame(&name)), &prog.stop)?;
    Ok(Apart { from: span.0 as f64 / SR as f64, to: span.1 as f64 / SR as f64, files })
}

impl Editor {
    /// The parts are files now: put them where they belong, as one step.
    fn came_apart(&mut self, was: &Project, of: &Of, apart: Apart) {
        // one may have gone on to another timeline
        self.commit();
        self.split.open = false;
        if of.file {
            let many = apart.files.len();
            let song = of.clip.media().map(|media| PartOf { media, sound: of.clip.sound, from: apart.from });
            let ids = self.edit().add_apart(song, apart.files);
            self.lit = ids.first().copied();
            return self.say(tf!("The parts of the song are in your files ({many})"));
        }
        self.go_where_it_was(was, |name| tf!("The parts of the song are in {name}, which is open now"));
        let new = self.edit().lay_apart(&of.clip, apart);
        if new.is_empty() {
            return self.say("The clip with the song has changed, so its parts are only in your files");
        }
        self.say(t!("The song is split, its parts are under the clip"));
        // somebody may be at work elsewhere by now
        if self.sel.is_empty() || self.sel.iter().any(|id| self.p.clip(*id).is_some_and(|c| c.family() == of.clip.family())) {
            self.sel = new.into_iter().collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Gpu, Renderer};

    fn apart(all: &[SongPart]) -> Apart {
        let m = |s: &SongPart| (*s, Media { name: format!("{s:?}"), dur: 60.0, audio: true, ..Default::default() });
        Apart { from: 0.0, to: 60.0, files: all.iter().map(m).collect() }
    }

    #[test]
    fn one_undo_takes_the_parts_away() {
        let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
        let mut p = Project::default();
        p.media.push(Media { id: 100, name: "A song".into(), dur: 60.0, audio: true, ..Default::default() });
        p.next_id = 101;
        let t = p.add_track(TrackKind::Audio);
        let (_, clip) = p.clip_from(100, 30).unwrap();
        p.tracks[t].clips.push(clip.clone());
        ed.replace_project(p, None);
        let (was, head) = (ed.p.clone(), ed.head());
        let of = Of { clip: clip.clone(), file: false };
        ed.came_apart(&was, &of, apart(Into::Four.parts()));
        ed.settle();
        assert_eq!((ed.p.tracks.len(), ed.p.media.len(), ed.sel.len(), ed.head()), (was.tracks.len() + 4, 5, 4, head));
        assert!(ed.p.clip(clip.id).unwrap().muted);
        assert_eq!(ed.steps().0[1..], ["Added 4 clips"], "one step");
        ed.undo();
        assert!(ed.p.tracks == was.tracks && ed.p.media == was.media);
        // a file of the library gives files, and whoever selected something else keeps it
        ed.sel.clear();
        ed.came_apart(&was, &Of { file: true, ..of }, apart(Into::Two.parts()));
        ed.settle();
        assert!(ed.p.tracks == was.tracks && ed.p.media.len() == 3 && ed.sel.is_empty());
    }
}
