//! "Add a sound": what one has that suits a transition, an edit or a title, to be heard together with the picture and put there with
//! one click. What suits is in model/fitting.rs.
use crate::audio::{Frame, Heard, MADE_SOUNDS, MadeSound, again_and_again, decode, traits, write_to};
use crate::freesound::BARS;
use crate::media::{cache_dir, probe};
use crate::model::*;
use crate::packs::put_into;
use crate::ui::inspector::row;
use crate::ui::library::{freesound, yours};
use crate::ui::widgets::{big, choice, elide, elided, icon_at, icons, length, window};
use crate::ui::{Editor, Msg, rough, theme};
use eframe::egui::{self, Rect, Sense, Ui, WidgetInfo, pos2, vec2};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// seconds, what is longer is music or a recording
const LONGEST: f64 = 15.0;
const MOST: usize = 6;

/// Where a sound is from. In this order when two suit as well.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Source {
    Project,
    Yours,
    Made,
}

#[derive(Clone, Debug)]
struct Sound {
    source: Source,
    name: String,
    path: PathBuf,
    credit: Option<Credit>,
}

/// what is known of a file, None for one that is silent, too long or can not be read
type Known = HashMap<PathBuf, Option<(Traits, Vec<u8>)>>;

struct Open {
    clip: Id,
    /// which of its moments, and the kind of sound when somebody chose one
    nth: usize,
    wants: Option<Wants>,
    /// the song gets loud there
    lets_go: bool,
}

#[derive(Default)]
pub struct State {
    open: Option<Open>,
    known: Known,
    asked: HashSet<PathBuf>,
    looking: usize,
    /// the sound that is tried, what the project was then, and with it
    tried: Option<(PathBuf, Arc<Project>, Arc<Project>)>,
    /// on its way, to be played or to stay
    coming: Option<PathBuf>,
}

impl State {
    /// another project is opened, what was measured stays
    pub fn forget(&mut self) {
        (self.open, self.tried, self.coming) = (None, None, None);
    }
    /// The project as it plays: with the sound that is tried, as long as nobody changes anything.
    pub fn with(&self, p: &Arc<Project>) -> Arc<Project> {
        self.tried.as_ref().filter(|t| Arc::ptr_eq(&t.1, p)).map_or_else(|| p.clone(), |t| t.2.clone())
    }
}

/// Our own sounds are files in the cache. The number changes when one of them is made in another way.
// stays English
fn made_path(m: &MadeSound) -> PathBuf {
    cache_dir().join(format!("made-1-{}.wav", m.name.to_lowercase().replace(' ', "-")))
}
fn made() -> Known {
    let there = |m: &MadeSound| {
        let (path, samples) = (made_path(m), m.samples());
        (path.exists() || write_to(&samples, &path).is_ok()).then(|| (path, known(&samples)))
    };
    MADE_SOUNDS.iter().filter_map(there).collect()
}

fn known(sound: &[Frame]) -> Option<(Traits, Vec<u8>)> {
    let t = traits(sound)?;
    let n = sound.len();
    let loudest = |part: &[Frame]| part.iter().flatten().fold(0f32, |a, v| a.max(v.abs()));
    let bars = (0..BARS).map(|i| (loudest(&sound[i * n / BARS..((i + 1) * n).div_ceil(BARS)]) * 255.0) as u8).collect();
    Some((t, bars))
}
fn measure(path: &Path) -> Option<(Traits, Vec<u8>)> {
    let m = probe(path).ok().filter(|m| m.audio && m.dur <= LONGEST)?;
    let pcm = decode(path, Heard::plain(), m.sounds.first().map_or(2, |s| s.channels), &[]).ok()?;
    known(pcm.samples())
}

impl Editor {
    /// For the selected clip, or the one at the playhead.
    pub fn fit_sound(&mut self) {
        let fits = |id: &Id| !self.p.moments(*id).is_empty();
        let first = self.sel.iter().copied().filter(fits).min_by_key(|id| self.p.clip(*id).map(|c| c.start));
        let Some(id) = first.or_else(|| self.under_head(self.head()).into_iter().rev().find(fits)) else {
            return self.say("Select a clip with a transition, an edit or an animation first");
        };
        self.fit_sound_to(id, None);
    }

    fn fit_sound_to(&mut self, clip: Id, what: Option<Happens>) {
        let all = self.p.moments(clip);
        let nth = what.and_then(|w| all.iter().position(|m| m.what == w)).unwrap_or(0);
        self.fitting.tried = None;
        self.fitting.open = Some(Open { clip, nth, wants: None, lets_go: false });
        self.fitting_gather();
        // where does the song get loud?
        let Some(at) = self.p.clip(clip).map(|c| c.start).filter(|_| !all.is_empty()) else { return };
        let here = |c: &&Clip| (c.start..c.end()).contains(&at) && self.p.sounds(c);
        let songs = self.p.tracks.iter().filter(|t| t.kind == TrackKind::Audio).flat_map(|t| &t.clips).filter(here);
        let song = songs.filter_map(|c| Some((c.clone(), self.p.media_of(c).filter(|m| !m.beats.at.is_empty())?.clone()))).next();
        let Some((c, m)) = song else { return };
        let (bank, p) = (self.bank.clone(), self.p.clone());
        self.spawn_here(move || {
            let secs = rough::listen(&bank, &p, &m).and_then(|t| t.drop().map(|i| t.beats.at[i]));
            let near = secs.and_then(|s| c.frame_at(s, p.fps)).is_some_and(|k| (c.start as f64 + k - at as f64).abs() < p.fps.f64() * 0.12);
            Msg::Do(Box::new(move |ed| {
                if let Some(o) = ed.fitting.open.as_mut().filter(|o| o.clip == clip) {
                    o.lets_go = near;
                }
            }))
        });
    }

    /// everything one has that is short enough, without ours
    fn own_sounds(&mut self) -> Vec<Sound> {
        let short = |m: &&Media| m.audio && !m.video && !m.is_line() && m.dur <= LONGEST && m.reading.is_none();
        let mut out: Vec<Sound> = vec![];
        for m in self.p.media.iter().filter(short).filter(|m| !self.is_gone(m)) {
            out.push(Sound { source: Source::Project, name: m.name.clone(), path: m.path.clone(), credit: m.credit.clone() });
        }
        // stays English, it is no text
        for k in yours::list(self).iter().filter(|k| k.kind() == "Sound" && k.media.dur <= LONGEST) {
            if out.iter().all(|s| !same_name(&s.name, &k.media.name)) {
                out.push(Sound {
                    source: Source::Yours,
                    name: k.media.name.clone(),
                    path: k.media.path.clone(),
                    credit: k.media.credit.clone(),
                });
            }
        }
        out
    }

    /// Measure what nobody has measured yet, a few at a time so that the list fills while one looks.
    fn fitting_gather(&mut self) {
        let mut all: Vec<PathBuf> = self.own_sounds().into_iter().map(|s| s.path).collect();
        all.retain(|p| !self.fitting.asked.contains(p));
        self.fitting.asked.extend(all.iter().cloned());
        let first = self.fitting.asked.insert("ours".into());
        let mut jobs: Vec<Option<Vec<PathBuf>>> = all.chunks(8).map(|c| Some(c.to_vec())).collect();
        if first {
            jobs.insert(0, None);
        }
        if jobs.is_empty() {
            return;
        }
        self.fitting.looking += 1;
        let (tx, ctx) = (self.tx(), self.ctx.clone());
        self.spawn(move || {
            for job in jobs {
                let each = |p: PathBuf| (p.clone(), crate::lock::caught(|| measure(&p)).flatten());
                let some: Known = job.map_or_else(made, |files| files.into_iter().map(each).collect());
                let _ = tx.send(Msg::Do(Box::new(move |ed| ed.fitting.known.extend(some))));
                ctx.request_repaint();
            }
            Msg::Do(Box::new(|ed| ed.fitting.looking -= 1))
        });
    }

    /// Has the file of a sound made ready for a moment, then plays it there or leaves it there.
    fn try_sound(&mut self, s: Sound, m: Suited, wants: Wants, stay: bool) {
        let Some(clip) = self.fitting.open.as_ref().map(|o| o.clip) else { return };
        let Some(t) = self.fitting.known.get(&s.path).cloned().flatten().map(|k| k.0) else { return };
        self.play(0.0);
        self.fitting.tried = None;
        self.fitting.coming = Some(s.path.clone());
        let (bank, p, dir) = (self.bank.clone(), self.p.clone(), self.beside("Sounds"));
        self.spawn_here(move || {
            let ready = prepare(&s, &m, wants, t, &p, stay.then_some(&*dir)).inspect(|r| {
                // decoded before it plays, or its beginning is missing
                let c = Clip::new(0, Kind::Media(r.0.id), 0, 1);
                bank.sound(&p, &r.0, &c, true);
            });
            Msg::Do(Box::new(move |ed| {
                if ed.fitting.coming.take_if(|c| *c == s.path).is_none() {
                    return;
                }
                let (media, t) = match ready {
                    Ok(r) => r,
                    Err(e) => return ed.complain(e),
                };
                let gain = wants.gain(&t);
                if stay {
                    let id = ed.adopt(media);
                    if ed.edit().add_fitting(id, wants.moment(&t), m.at, gain, clip).is_none() {
                        return ed.say("The clip has changed in the meantime, try again");
                    }
                    ed.fitting.open = None;
                    let text = if wants == Wants::Riser {
                        t!("The sound is there and ends at that moment")
                    } else {
                        t!("The sound is there, its loudest moment is where it happens")
                    };
                    return ed.say(text);
                }
                let mut q = (*ed.p).clone();
                let id = q.id();
                q.media.push(Media { id, ..media });
                if q.add_fitting(id, wants.moment(&t), m.at, gain, clip).is_none() {
                    return;
                }
                let second = ed.p.fps.f64();
                let before = (wants.moment(&t) + 0.3).clamp(1.0, 4.0);
                let after = (t.secs - wants.moment(&t)).clamp(1.2, 2.5);
                let (from, to) = ((m.at as f64 - before * second) as i64, (m.at as f64 + after * second) as i64);
                ed.fitting.tried = Some((s.path, ed.p.clone(), Arc::new(q)));
                ed.play_part(from.max(0), to);
            }))
        });
    }
}

fn same_name(a: &str, b: &str) -> bool {
    let bare = |s: &str| Path::new(s).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    bare(a) == bare(b)
}

/// The file that is put on the timeline and what was measured of it: the sound itself, or for letters one that has it for each of
/// them. `keep` is the folder for a sound that stays, others lie in the cache.
fn prepare(s: &Sound, m: &Suited, wants: Wants, t: Traits, p: &Project, keep: Option<&Path>) -> Result<(Media, Traits), String> {
    let (mut path, mut t, mut name) = (s.path.clone(), t, s.name.clone());
    if wants == Wants::Click && m.letters.len() > 1 {
        let channels = probe(&path)?.sounds.first().map_or(2, |s| s.channels);
        let pcm = decode(&path, Heard::plain(), channels, &[])?;
        let at: Vec<f64> = m.letters.iter().map(|k| p.fps.secs(*k)).collect();
        let all = again_and_again(pcm.samples(), &at);
        path = cache_dir().join(format!("letters-{}.wav", std::process::id()));
        write_to(&all, &path).map_err(|e| plain(&e))?;
        let whole = traits(&all).unwrap_or(t);
        // the first one is at the moment, whichever is the loudest
        t = Traits { peak: t.peak, secs: whole.secs, ..whole };
        // stays English, a name is
        name = "Typing".into();
    }
    if let Some(dir) = keep.filter(|_| s.source != Source::Project || path != s.path) {
        let ending = path.extension().unwrap_or_default().to_string_lossy().into_owned();
        let bare = Path::new(&name).file_stem().unwrap_or_default().to_string_lossy().into_owned();
        path =
            put_into(&path, dir, &yours::safe(&bare), &ending).map_err(|e| tf!("Could not write to {}: {}", dir.display(), plain(&e)))?;
    }
    Ok((Media { name, credit: s.credit.clone(), ..probe(&path)? }, t))
}

/// "Add a sound" in the details, for the one clip that is selected.
pub fn button(ed: &mut Editor, ui: &mut Ui, clips: &std::collections::BTreeSet<Id>, what: Happens) {
    let Some(id) = clips.first().filter(|_| clips.len() == 1).copied() else { return };
    if ed.p.moments(id).iter().any(|m| m.what == what)
        && ui.button(t!("Add a sound")).on_hover_text(t!("Sounds that suit it, out of those you have")).clicked()
    {
        ed.fit_sound_to(id, Some(what));
    }
}

pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    if ed.rate == 0.0 && ed.fitting.coming.is_none() {
        ed.fitting.tried = None;
    }
    let Some((clip, nth)) = ed.fitting.open.as_ref().map(|o| (o.clip, o.nth)) else { return };
    let all = ed.p.moments(clip);
    let Some(mut now) = all.get(nth.min(all.len().saturating_sub(1))).cloned() else {
        ed.fitting.open = None; // the clip was deleted
        return;
    };
    if let Some(c) = ed.p.clip(clip).filter(|_| ed.fitting.open.as_ref().is_some_and(|o| o.lets_go)) {
        // the ear knows that moment better than the eye
        now.at = c.start;
    }
    let mut open = true;
    // over the library, so that the player, the details and the timeline are seen
    let at = pos2(8.0, 104.0);
    window(ctx, "Add a sound", "fitting", &mut open, 360.0, Some(at), |ui| list(ed, ui, &all, &now));
    if !open {
        if ed.fitting.tried.is_some() {
            ed.play(0.0);
        }
        ed.fitting.forget();
    }
}

fn list(ed: &mut Editor, ui: &mut Ui, all: &[Suited], now: &Suited) {
    ui.spacing_mut().item_spacing.y = 6.0;
    let Some(o) = ed.fitting.open.as_mut() else { return };
    let name = |m: &Suited| match m.what {
        Happens::Cut => t!("The cut").to_string(),
        _ => t!(m.name).into(),
    };
    if all.len() > 1 {
        let area = row::line(ui, theme::ROW);
        let names: Vec<String> = all.iter().map(name).collect();
        let items: Vec<(&str, &str, bool)> = names.iter().enumerate().map(|(i, n)| (n.as_str(), "", i == o.nth)).collect();
        if let Some(i) = choice(ui, area, &items) {
            (o.nth, o.wants) = (i, None);
        }
    } else {
        ui.weak(tf!("For: {}", name(now)));
    }
    let usual = if o.lets_go && now.wants.contains(&Wants::Hit) { Wants::Hit } else { now.wants[0] };
    let wants = o.wants.unwrap_or(usual);
    let lets_go = o.lets_go;
    let area = row::line(ui, theme::ROW);
    let kinds = [Wants::Whoosh, Wants::Hit, Wants::Riser, Wants::Click];
    if let Some(i) = choice(ui, area, &kinds.map(|k| (k.name(), "", k == wants))) {
        o.wants = Some(kinds[i]);
    }
    if lets_go {
        ui.add(egui::Label::new(t!("The song gets loud here: a riser before it and a hit on it belong together.")).wrap());
    }

    let mut sounds = ed.own_sounds();
    let ours = MADE_SOUNDS.iter().filter(|m| m.kind == wants);
    sounds.extend(ours.map(|m| Sound { source: Source::Made, name: m.name.into(), path: made_path(m), credit: None }));
    let score = |s: &Sound| {
        let t = ed.fitting.known.get(&s.path)?.as_ref()?.0;
        let fits = wants.fits(&s.name, &t);
        match s.source {
            // they come in the order of their list
            Source::Made => Some(0.5),
            _ => (fits >= FITS).then_some(fits + 0.1),
        }
    };
    let mut good: Vec<(f32, Sound)> = sounds.into_iter().filter_map(|s| Some((score(&s)?, s))).collect();
    good.sort_by(|a, b| b.0.total_cmp(&a.0));
    let own = good.iter().filter(|g| g.1.source != Source::Made).count();
    good.truncate(MOST);

    let looking = ed.fitting.looking > 0;
    if own == 0 && !looking {
        ui.weak(t!("None of your own sounds suits it. These are made by rustcut and free to use."));
    }
    let mut run = None;
    for (_, s) in &good {
        if let Some(stay) = line(ed, ui, s) {
            run = Some((s.clone(), stay));
        }
    }
    if looking {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.weak(t!("Listening to your sounds"));
        });
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    }
    ui.add_space(2.0);
    let word = wants.word();
    if ui
        .add(big(&tf!("Search freesound.org for \"{word}\"")))
        .on_hover_text(t!("Opens the search in the library, with this word in it"))
        .clicked()
    {
        ed.fitting.open = None;
        freesound::look_for(ed, word);
    }
    if let Some((s, stay)) = run {
        if !stay && ed.fitting.tried.as_ref().is_some_and(|t| t.0 == s.path) {
            return ed.play(0.0);
        }
        ed.try_sound(s, now.clone(), wants, stay);
    }
}

/// One sound: false to hear it with the picture, true to leave it there.
fn line(ed: &Editor, ui: &mut Ui, s: &Sound) -> Option<bool> {
    let f = &ed.fitting;
    let (t, bars) = f.known.get(&s.path)?.as_ref()?;
    let rect = row::line(ui, 42.0);
    let id = ui.scope_id().with(&s.path);
    let r = ui.interact(rect, id, Sense::click());
    let name = if s.source == Source::Made { t!(&s.name).to_string() } else { s.name.clone() };
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, tf!("Add {name}")));
    let paint = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    crate::ui::widgets::under(&paint, rect, &r, false, theme::RAISED);
    let play = Rect::from_min_size(rect.min + vec2(4.0, 7.0), vec2(28.0, 28.0));
    let on = f.tried.as_ref().is_some_and(|t| t.0 == s.path);
    let hint = if on { t!("Stop") } else { t!("Play it with the picture") };
    let p = icon_at(ui, play, id.with("play"), if on { icons::STOP } else { icons::PLAY }, None, hint);
    let wave = Rect::from_min_size(pos2(play.right() + 6.0, rect.top() + 8.0), vec2(74.0, 26.0));
    freesound::wave(&paint, wave, Some(bars), None);
    let plus = Rect::from_center_size(rect.right_center() - vec2(16.0, 0.0), vec2(22.0, 22.0));
    icons::paint(&paint, plus.center(), icons::PLUS, icons::SIZE, if r.hovered() { theme::TEXT } else { theme::DIM }, false);
    let left = wave.right() + 10.0;
    elide(&paint, pos2(left, rect.top() + 13.0), plus.left() - left - 6.0, &name, theme::BODY, theme::TEXT);
    let from = match s.source {
        Source::Project => t!("In this project"),
        Source::Yours => t!("Yours, in the library"),
        Source::Made => t!("Made by rustcut"),
    };
    let long = elided(&paint, 60.0, &length(t.secs), theme::SMALL, theme::DIM);
    let end = plus.left() - 8.0 - long.size().x;
    paint.galley(pos2(end, rect.top() + 30.0 - long.size().y / 2.0), long, theme::DIM);
    elide(&paint, pos2(left, rect.top() + 30.0), end - left - 6.0, from, theme::SMALL, theme::DIM);
    if f.coming.as_ref() == Some(&s.path) {
        ui.put(play.shrink(6.0), egui::Spinner::new());
    }
    if p.on_hover_text(hint).clicked() {
        return Some(false);
    }
    r.on_hover_text(t!("Puts it on a sound track, so that it is at its loudest when it happens")).clicked().then_some(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::tests::{clear, dir};

    #[test]
    fn a_typed_title_gets_a_click_for_every_letter() {
        let d = dir("fittyping");
        let key = d.join("key.wav");
        let sound = MADE_SOUNDS.iter().find(|m| m.name == "Key").unwrap().samples();
        write_to(&sound, &key).unwrap();
        let (t, bars) = measure(&key).unwrap();
        assert!(t.secs < 0.1 && bars.len() == BARS && bars[0] > 100);
        let s = Sound { source: Source::Made, name: "Key".into(), path: key.clone(), credit: None };
        let m = Suited { what: Happens::Title, name: "Typewriter", at: 40, wants: vec![Wants::Click], letters: vec![0, 6, 15, 30] };
        let p = Project::default();
        let keep = d.join("Sounds");
        let (media, all) = prepare(&s, &m, Wants::Click, t, &p, Some(&keep)).unwrap();
        assert_eq!((media.path.clone(), media.name.as_str()), (keep.join("Typing.wav"), "Typing"));
        assert!((media.dur - 1.0 - t.secs).abs() < 0.01 && all.peak == t.peak, "{} {all:?}", media.dur);
        let pcm = decode(&media.path, Heard::plain(), 2, &[]).unwrap();
        let loud = |secs: f64| {
            let at = (secs * SR as f64) as usize;
            pcm.samples()[at..at + 900].iter().fold(0f32, |a, v| a.max(v[0].abs()))
        };
        assert!([0.0, 0.2, 0.5, 1.0].iter().all(|t| loud(*t) > 0.25) && loud(0.35) < 0.01 && loud(0.8) < 0.01);
        // another kind of sound comes once, whatever is typed
        let (media, _) = prepare(&s, &m, Wants::Hit, t, &p, Some(&keep)).unwrap();
        assert_eq!(media.path, keep.join("Key.wav"));
        clear(&d);
    }
}
