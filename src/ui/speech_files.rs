//! Recognise speech in all files nobody has listened to yet, one after the other, so that the search finds what is said in them.
use crate::fetch::State as File;
use crate::speech::{self, MODELS, Progress, Voice};
use crate::ui::speech::{how_far, languages, model, row};
use crate::ui::widgets::{clock, main, window};
use crate::ui::{Editor, fetching, theme, transcript};
use eframe::egui::{Context, RichText, Ui, vec2};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

#[derive(Default)]
pub struct State {
    open: bool,
    /// what there is to listen to, looked up when the window opens
    voices: Vec<Voice>,
    /// it begins as soon as its model is here
    wanted: bool,
    find: String,
    run: Option<Run>,
}

struct Run {
    /// with the seconds each of them lasts
    left: Vec<(Voice, f64)>,
    /// listens to the first of them, None between two
    prog: Option<Arc<Progress>>,
    all: usize,
    secs: f64,
    spoke: usize,
    /// how many did not work, and why the last one of them
    failed: usize,
    why: String,
}

impl State {
    #[cfg(test)]
    pub fn is_open(&self) -> bool {
        self.open
    }
    pub fn stop(&mut self) {
        let prog = self.run.take().and_then(|r| r.prog);
        prog.iter().for_each(|p| p.stop.store(true, Ordering::Relaxed));
    }
    /// how much of all files is done, None while it does not listen
    pub fn part(&self) -> Option<f32> {
        let r = self.run.as_ref()?;
        let now = r.left.first().zip(r.prog.as_ref()).map_or(0.0, |(v, p)| v.1 * p.part() as f64);
        let left: f64 = r.left.iter().map(|v| v.1).sum();
        Some(((r.secs - left + now) / r.secs.max(0.001)) as f32)
    }
    pub fn left(&self) -> usize {
        self.run.as_ref().map_or(0, |r| r.left.len())
    }
}

pub fn open(ed: &mut Editor) {
    let voices = speech::unheard_files(&ed.p);
    let st = &mut ed.speech.files;
    (st.open, st.voices) = (true, voices);
}

pub fn show(ed: &mut Editor, ctx: &Context) {
    let mut st = std::mem::take(&mut ed.speech.files);
    if st.wanted {
        match MODELS[model(&ed.settings.speech)].item.state() {
            File::Here => begin(ed, &mut st),
            File::Loading(_) | File::Checking => ctx.request_repaint_after(Duration::from_millis(300)),
            _ => st.wanted = false,
        }
    }
    let mut open = st.open;
    window(ctx, "Recognise speech in your files", "speech_files", &mut open, 440.0, None, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        if st.run.is_some() {
            running(ed, ui, &mut st);
        } else if !speech::ready() {
            ui.label(t!("This copy of rustcut was built without speech recognition. The ones from the download page have it."));
        } else if st.voices.is_empty() {
            ui.label(t!("All files have been listened to. The search finds what is said in them"));
        } else {
            ask(ed, ui, &mut st);
        }
    });
    st.open &= open;
    ed.speech.files = st;
    go_on(ed);
}

fn ask(ed: &mut Editor, ui: &mut Ui, st: &mut State) {
    let n = st.voices.len();
    let secs: f64 = st.voices.iter().filter_map(|v| ed.p.media(v.0)).map(|m| m.dur).sum();
    ui.label(tf!("Files to listen to: {n}, with {} of sound. Then the search finds every sentence in them.", clock(secs)));
    let was = ed.settings.speech.language.clone();
    let rect = row(ui, "Language", theme::ROW);
    languages(ui, rect, &mut ed.settings.speech, &mut st.find);
    if was != ed.settings.speech.language {
        ed.save_settings();
    }
    ui.add_space(2.0);
    let item = MODELS[model(&ed.settings.speech)].item;
    if item.state() == File::Here {
        if ui.add(main("Recognise speech").min_size(vec2(ui.available_width().min(260.0), theme::BAR))).clicked() {
            begin(ed, st);
        }
        ui.weak(t!("Everything stays on this computer."));
    } else {
        st.wanted |= fetching::show(ed, ui, item);
        ui.weak(t!("Nothing of your video leaves this computer."));
    }
}

fn running(ed: &Editor, ui: &mut Ui, st: &mut State) {
    let Some(r) = &st.run else { return };
    let name = r.left.first().and_then(|v| ed.p.media(v.0.0)).map_or("".into(), |m| m.shown());
    let n = r.all - r.left.len() + 1;
    ui.label(RichText::new(tf!("File {n} of {}: {name}", r.all)).color(theme::DIM));
    let idle = Progress::default();
    let hint = t!("You can close this window and keep editing. The search finds the words of each file as soon as it is done.");
    if how_far(ui, r.prog.as_deref().unwrap_or(&idle), hint) {
        st.stop();
        st.voices = speech::unheard_files(&ed.p);
    }
}

fn begin(ed: &Editor, st: &mut State) {
    let long = |v: &Voice| ed.p.media(v.0).map_or(0.0, |m| m.dur);
    let left: Vec<(Voice, f64)> = std::mem::take(&mut st.voices).into_iter().map(|v| (v, long(&v))).collect();
    let (all, secs) = (left.len(), left.iter().map(|v| v.1).sum());
    st.wanted = false;
    st.run = Some(Run { left, prog: None, all, secs, spoke: 0, failed: 0, why: String::new() });
}

/// Begin with the next file, or say how it went. One at a time, also beside the transcript.
fn go_on(ed: &mut Editor) {
    let busy = ed.transcript.part().is_some();
    let Some(r) = ed.speech.files.run.as_mut().filter(|r| r.prog.is_none() && !busy) else { return };
    let p = &ed.p;
    // somebody took it out of the project meanwhile, or the transcript has listened to it
    let wanted = |v: &Voice| p.media(v.0).is_some_and(|m| m.talk(v.1, v.2).is_none());
    while r.left.first().is_some_and(|v| !wanted(&v.0)) {
        r.left.remove(0);
    }
    let Some(&(voice, _)) = r.left.first() else {
        let Run { spoke, failed, why, .. } = ed.speech.files.run.take().unwrap();
        ed.speech.files.open = false;
        if failed > 0 {
            ed.complain(tf!("Files that could not be listened to: {failed}. {why}"));
        }
        if spoke > 0 {
            ed.say("Speech recognised. The search finds what is said in these files now");
        } else if failed == 0 {
            ed.complain("No speech was recognised");
        }
        return;
    };
    let prog = Arc::new(Progress::default());
    r.prog = Some(prog.clone());
    transcript::listen_to(ed, vec![voice], prog.clone(), move |ed, heard| {
        let here = MODELS[model(&ed.settings.speech)].item.path().is_some();
        let mine = |r: &&mut Run| r.prog.as_ref().is_some_and(|p| Arc::ptr_eq(p, &prog));
        let Some(r) = ed.speech.files.run.as_mut().filter(mine) else { return };
        (r.prog, _) = (None, r.left.remove(0));
        match heard {
            Ok(spoke) => r.spoke += spoke as usize,
            Err(e) => (r.failed, r.why) = (r.failed + 1, e),
        }
        if !here {
            r.left.clear();
        }
    });
}
