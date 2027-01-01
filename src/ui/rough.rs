//! "Make a rough cut": footage, a song and a few wishes in, a timeline that can be changed like any other out. How shots are chosen
//! is in model/rough.rs, what is measured in media/footage.rs.
use crate::audio::{Bank, Onsets, find_beats, tune_of};
use crate::media::survey;
use crate::model::*;
use crate::ui::inspector::row;
use crate::ui::library::{folders, media::picture};
use crate::ui::widgets::{big, choice, clock, dropdown, icon_button, icons, main, ring, window};
use crate::ui::{Action, Editor, Msg, music, theme};
use eframe::egui::{self, Align2, DragValue, Rect, RichText, Sense, Ui, pos2, vec2};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant, SystemTime};

const SECS: [f64; 3] = [15.0, 30.0, 60.0];
/// of the small pictures with a tick
const TILE: egui::Vec2 = vec2(96.0, 54.0);

/// What was measured of each file, until rustcut ends: with other wishes nothing is looked at again.
type Known = Arc<crate::lock::Mutex<HashMap<(PathBuf, Option<SystemTime>), Arc<Footage>>>>;

/// Looking goes on until this is dropped.
struct Job {
    stop: Arc<AtomicBool>,
    /// in thousandths
    part: Arc<AtomicU32>,
    since: Instant,
    files: usize,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

#[derive(Clone, PartialEq, Default)]
enum From {
    #[default]
    All,
    Folder(Id),
    /// those that were chosen in the library when it was opened
    Some(BTreeSet<Id>),
}

#[derive(Clone, Copy, PartialEq)]
enum Long {
    Ready(usize),
    Song,
    Own(f64),
}

/// one that was made, with what it was made of
struct Made {
    line: Id,
    told: MadeOf,
    wish: Wish,
}

pub struct State {
    open: bool,
    from: From,
    off: BTreeSet<Id>,
    /// None: the longest there is, as long as nobody chose
    song: Option<Option<Id>>,
    long: Long,
    wish: Wish,
    job: Option<Job>,
    known: Known,
    tunes: HashMap<Id, Arc<Tune>>,
    made: Vec<Made>,
    count: u64,
    /// the wishes are shown and not what was made
    again: bool,
    news: bool,
}
impl Default for State {
    fn default() -> State {
        State {
            open: false,
            from: From::All,
            off: BTreeSet::new(),
            song: None,
            long: Long::Ready(1),
            wish: Wish::default(),
            job: None,
            known: Default::default(),
            tunes: HashMap::new(),
            made: vec![],
            count: 0,
            again: false,
            news: false,
        }
    }
}

impl State {
    /// another project is opened
    pub fn forget(&mut self) {
        let known = std::mem::take(&mut self.known);
        *self = State { known, wish: Wish { allow: BTreeSet::new(), ..self.wish.clone() }, long: self.long, ..Default::default() };
    }
}

fn is_song(m: &Media) -> bool {
    m.audio && !m.is_line() && !m.video && m.dur > 5.0
}

/// How loud a song is where, and its beats when nobody has looked for them yet. Waits until it is decoded.
pub fn listen(bank: &Bank, p: &Project, m: &Media) -> Option<Tune> {
    let sound = bank.sound(p, m, &Clip::new(0, Kind::Media(m.id), 0, 1), true)?;
    let s = sound.samples();
    let found = || find_beats(&Onsets::new(s)).filter(|f| f.1 >= music::SURE).map(|f| f.0);
    let beats = if m.beats.at.is_empty() { found().unwrap_or_default() } else { m.beats.clone() };
    Some(tune_of(s, beats))
}

impl Editor {
    /// Opens the window, for the files chosen in the library or the folder that is open there.
    pub fn rough_cut(&mut self) {
        let footage = |id: &Id| self.p.media(*id).is_some_and(|m| m.is_footage());
        let picked: BTreeSet<Id> = self.multicam.picked.iter().copied().filter(footage).collect();
        let folder = self.open_folder();
        let from = match () {
            _ if picked.len() > 1 => From::Some(picked),
            _ if folder != 0 => From::Folder(folder),
            _ => From::All,
        };
        self.rough_cut_of(from);
    }
    pub fn rough_cut_of_folder(&mut self, folder: Id) {
        self.rough_cut_of(From::Folder(folder));
    }
    fn rough_cut_of(&mut self, from: From) {
        let st = &mut self.rough;
        (st.open, st.again, st.news) = (true, true, false);
        if st.job.is_none() {
            (st.from, st.off) = (from, BTreeSet::new());
        }
    }

    fn rough_files(&self, from: &From) -> Vec<&Media> {
        let inside = |m: &Media, folder: Id| self.p.way_to(m.filed.folder).contains(&folder);
        let fits = |m: &&Media| match from {
            From::All => true,
            From::Folder(f) => inside(m, *f),
            From::Some(ids) => ids.contains(&m.id),
        };
        self.p.media.iter().filter(|m| m.is_footage()).filter(fits).collect()
    }
    /// the song that is taken when nobody chose one
    fn rough_song(&self) -> Option<Id> {
        let st = &self.rough;
        let longest =
            || self.p.media.iter().filter(|m| is_song(m) && !self.is_gone(m)).max_by(|a, b| a.dur.total_cmp(&b.dur)).map(|m| m.id);
        st.song.unwrap_or_else(longest).filter(|id| self.p.media(*id).is_some())
    }

    /// Look at what nobody has looked at yet, then make one.
    fn make_rough(&mut self, mut wish: Wish) {
        if self.rough.job.is_some() {
            return;
        }
        let from = self.rough.from.clone();
        let files = self.rough_files(&from).into_iter().filter(|m| !self.rough.off.contains(&m.id) && !self.is_gone(m));
        let files: Vec<Media> = files.cloned().collect();
        let song = self.rough_song().and_then(|id| self.p.media(id)).cloned();
        let st = &mut self.rough;
        wish.seed = st.count;
        st.count += 1;
        let tune = song
            .as_ref()
            .and_then(|m| st.tunes.get(&m.id))
            .filter(|t| song.as_ref().is_some_and(|m| m.beats.at.is_empty() || m.beats == t.beats))
            .cloned();
        let job = Job { stop: Default::default(), part: Default::default(), since: Instant::now(), files: files.len() };
        let (stop, part, known) = (job.stop.clone(), job.part.clone(), st.known.clone());
        st.job = Some(job);
        let (bank, p) = (self.bank.clone(), self.p.clone());
        self.spawn_here(move || {
            let key = |m: &Media| (m.path.clone(), std::fs::metadata(&m.path).and_then(|m| m.modified()).ok());
            let new: Vec<Media> = {
                let known = known.lock().unwrap();
                files.iter().filter(|m| !known.contains_key(&key(m))).cloned().collect()
            };
            let (seen, tune) = std::thread::scope(|s| {
                let tune = s.spawn(|| tune.or_else(|| song.as_ref().and_then(|m| listen(&bank, &p, m)).map(Arc::new)));
                let go = |x: f32| {
                    part.store((x * 1000.0) as u32, Relaxed);
                    !stop.load(Relaxed)
                };
                (survey(&new, &go), tune.join().ok().flatten())
            });
            if !stop.load(Relaxed) {
                let all = new.iter().zip(seen).filter_map(|(m, s)| Some((key(m), Arc::new(s?))));
                known.lock().unwrap().extend(all);
            }
            let all: Vec<(Id, Arc<Footage>)> = {
                let known = known.lock().unwrap();
                files.iter().filter_map(|m| Some((m.id, known.get(&key(m))?.clone()))).collect()
            };
            let song = song.map(|m| m.id);
            Msg::Do(Box::new(move |ed| ed.rough_is_here(&stop, all, song, tune, wish)))
        });
    }

    fn rough_is_here(
        &mut self,
        stop: &Arc<AtomicBool>,
        all: Vec<(Id, Arc<Footage>)>,
        song: Option<Id>,
        tune: Option<Arc<Tune>>,
        wish: Wish,
    ) {
        let st = &mut self.rough;
        if st.job.take_if(|j| Arc::ptr_eq(&j.stop, stop)).is_none() {
            return;
        }
        if all.is_empty() {
            return self.complain("None of these files can be read");
        }
        if song.is_some() && tune.is_none() {
            self.say("This song can't be read, so the cut goes without it");
        }
        let heard = song.zip(tune);
        self.rough.tunes.extend(heard.clone());
        // what nobody can read any more is no step
        let mut p = (*self.p).clone();
        match p.rough_cut(&all, heard.as_ref().map(|(id, t)| (*id, &**t)), &wish) {
            Err(e) => self.complain(e),
            Ok(told) => {
                *self.edit() = p;
                let line = told.line;
                self.open_line(line);
                let st = &mut self.rough;
                st.news = !st.open;
                st.again = false;
                st.made.push(Made { line, told, wish });
            }
        }
    }
}

/// How far it is, in the bar at the top, while the window is closed.
pub fn progress(ed: &mut Editor, ui: &mut Ui) {
    let st = &mut ed.rough;
    if st.open {
        return;
    }
    if let Some(job) = &st.job {
        let percent = job.part.load(Relaxed) / 10;
        if icon_button(ui, icons::STOP, None, "Stop looking through the footage").clicked() {
            st.job = None;
        }
        st.open |= ui.button(tf!("Rough cut {percent}%")).on_hover_text(t!("Show the window again")).clicked();
        ui.ctx().request_repaint_after(Duration::from_millis(300));
    } else if st.news {
        st.open = ui.button(t!("The rough cut is ready")).clicked();
        st.news = !st.open;
    }
}

pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    // an undo takes them away
    let there = |id: Id| ed.p.media(id).is_some();
    let gone: Vec<Id> = ed.rough.made.iter().map(|m| m.line).filter(|l| !there(*l)).collect();
    ed.rough.made.retain(|m| !gone.contains(&m.line));
    if !ed.rough.open {
        return;
    }
    let mut open = true;
    if ed.rough.job.is_some() {
        window(ctx, "Make a rough cut", "rough-job", &mut open, 440.0, None, |ui| looking(ed, ui));
    } else if ed.rough.again || ed.rough.made.is_empty() {
        window(ctx, "Make a rough cut", "rough", &mut open, 620.0, None, |ui| wishes(ed, ui));
    } else {
        // beside the player, so that one can watch it
        window(ctx, "Rough cut", "rough-made", &mut open, 340.0, Some(pos2(8.0, 104.0)), |ui| result(ed, ui));
    }
    // the button that closes it is pressed in here as well
    ed.rough.open &= open;
}

fn looking(ed: &mut Editor, ui: &mut Ui) {
    let Some(job) = &ed.rough.job else { return };
    let part = job.part.load(Relaxed) as f32 / 1000.0;
    ui.weak(if job.files == 1 { t!("1 file").to_string() } else { tf!("{} files", job.files) });
    ui.label(RichText::new(format!("{:.0}%", (part * 100.0).floor())).font(theme::strong(theme::BIG)));
    ui.add(egui::ProgressBar::new(part).desired_height(8.0).corner_radius(theme::ROUND).fill(theme::TEXT));
    let gone = job.since.elapsed().as_secs_f64();
    let left = (part > 0.02 && gone > 3.0).then(|| gone / part as f64 * (1.0 - part as f64));
    ui.label(left.map_or(t!("Looking through the footage").to_string(), |s| tf!("{} left", clock(s.max(1.0)))));
    ui.weak(t!("You can close this window and keep editing, the bar at the top shows how far it is."));
    ui.ctx().request_repaint_after(Duration::from_millis(250));
    if ui.add(big("Cancel")).clicked() {
        ed.rough.job = None;
    }
}

/// a name on the left, and the place for what can be chosen
fn line(ui: &mut Ui, name: &str) -> Rect {
    let all = row::line(ui, theme::BAR);
    ui.painter().text(all.left_center(), Align2::LEFT_CENTER, t!(name), theme::BODY, theme::DIM);
    all.with_min_x(all.left() + 150.0)
}

fn wishes(ed: &mut Editor, ui: &mut Ui) {
    ui.spacing_mut().item_spacing.y = 8.0;
    let mut st = std::mem::take(&mut ed.rough);
    let count = ed.p.media.iter().filter(|m| m.is_footage()).count();
    if count == 0 {
        ui.label(t!("Bring in the videos and photos first. Then rustcut picks the good parts and puts them on the beat of a song."));
        if ui.add(main("Import")).on_hover_text(t!("Choose files on this computer")).clicked() {
            ed.act(Action::Import);
        }
        ed.rough = st;
        return;
    }
    let all: Vec<Media> = ed.rough_files(&st.from).into_iter().cloned().collect();
    let area = line(ui, t!("Footage"));
    let name = |ed: &Editor, f: &From| match f {
        From::All => t!("Everything in the library").to_string(),
        From::Folder(id) => folders::path(&ed.p, *id),
        From::Some(ids) => tf!("The chosen files: {}", ids.len()),
    };
    let mut options = vec![From::All];
    options.extend(ed.p.folders.iter().map(|f| From::Folder(f.id)).filter(|f| !ed.rough_files(f).is_empty()));
    options.extend(matches!(st.from, From::Some(_)).then(|| st.from.clone()));
    let mut at = ui.new_child(egui::UiBuilder::new().max_rect(area).id_salt("from"));
    dropdown("footage", area.width(), name(ed, &st.from)).show_ui(&mut at, |ui| {
        for f in options {
            let name = name(ed, &f);
            ui.selectable_value(&mut st.from, f, name);
        }
    });
    tiles(ed, ui, &all, &mut st.off);
    let gone = all.iter().filter(|m| ed.is_gone(m)).count();
    let used: Vec<&Media> = all.iter().filter(|m| !st.off.contains(&m.id) && !ed.is_gone(m)).collect();
    let films: f64 = used.iter().filter(|m| !m.still).map(|m| m.dur).sum();
    let photos = used.iter().filter(|m| m.still).count();
    let mut words = vec![tf!("Videos: {} ({})", used.len() - photos, clock(films))];
    words.extend((photos > 0).then(|| tf!("Photos: {photos}")));
    words.extend((gone > 0).then(|| tf!("Missing, left out: {gone}")));
    ui.weak(words.join("    "));

    let area = line(ui, t!("Song"));
    ed.rough = st;
    let now = ed.rough_song();
    let mut st = std::mem::take(&mut ed.rough);
    let title = |id: Option<Id>| id.and_then(|id| ed.p.media(id)).map_or(t!("No song").to_string(), |m| m.shown().into_owned());
    let mut at = ui.new_child(egui::UiBuilder::new().max_rect(area).id_salt("song"));
    let mut import = false;
    dropdown("rough song", area.width(), title(now)).show_ui(&mut at, |ui| {
        let songs = ed.p.media.iter().filter(|m| is_song(m) && !ed.is_gone(m)).map(|m| Some(m.id));
        for id in songs.chain([None]) {
            if ui.selectable_label(now == id, title(id)).clicked() {
                st.song = Some(id);
            }
        }
        import = ui.button(t!("Import a song")).clicked();
    });
    if import {
        // the longest one again, that is the new one most of the time
        st.song = None;
        ed.act(Action::Import);
    }

    let w = &mut st.wish;
    let area = line(ui, t!("Mood"));
    let moods = [(Mood::Calm, t!("Calm")), (Mood::Lively, t!("Lively")), (Mood::Hard, t!("Hard"))];
    if let Some(i) = choice(ui, area, &moods.map(|m| (m.1, "", w.mood == m.0))) {
        w.mood = moods[i].0;
    }
    about(
        ui,
        match w.mood {
            Mood::Calm => t!("Long shots and soft transitions, for travel, family and nature"),
            Mood::Lively => t!("A cut every second or two and a zoom now and then, for nearly everything"),
            Mood::Hard => t!("Quick cuts, shakes and fast transitions, for games, sports and edits"),
        },
    );

    let area = line(ui, t!("Length"));
    let whole = if now.is_some() { t!("Whole song") } else { t!("All good parts") };
    let names = [tf!("{} s", 15), tf!("{} s", 30), tf!("{} s", 60)];
    let on = |l: Long| st.long == l;
    let own = matches!(st.long, Long::Own(_));
    let room = if own { area.with_max_x(area.right() - 84.0) } else { area };
    let items = [
        (names[0].as_str(), "", on(Long::Ready(0))),
        (&names[1], "", on(Long::Ready(1))),
        (&names[2], "", on(Long::Ready(2))),
        (whole, "", on(Long::Song)),
        (t!("Other"), "", own),
    ];
    match choice(ui, room, &items) {
        Some(i) if i < 3 => st.long = Long::Ready(i),
        Some(3) => st.long = Long::Song,
        Some(_) if !own => st.long = Long::Own(45.0),
        _ => {}
    }
    if let Long::Own(secs) = &mut st.long {
        let field = area.with_min_x(area.right() - 78.0);
        ui.put(field, DragValue::new(secs).range(5.0..=3600.0).speed(0.5).max_decimals(0).suffix(t!(" s")));
    }

    let area = line(ui, t!("Shape"));
    let shapes = [(t!("As it is"), "", !w.tall), (t!("Upright 9:16"), t!("For Shorts, Reels and TikTok"), w.tall)];
    if let Some(i) = ui.push_id("shape", |ui| choice(ui, area, &shapes)).inner {
        w.tall = i == 1;
    }

    let area = line(ui, t!("Sound of the footage"));
    let sounds = [
        (OwnSound::Mute, t!("Off"), ""),
        (OwnSound::Quiet, t!("Quiet"), t!("Just audible under the song")),
        (OwnSound::Keep, t!("As it is"), t!("For footage in which somebody speaks")),
    ];
    if let Some(i) = choice(ui, area, &sounds.map(|s| (s.1, s.2, w.own == s.0))) {
        w.own = sounds[i].0;
    }
    if w.own == OwnSound::Keep {
        let talks = used.iter().any(|m| !m.talks.is_empty());
        about(
            ui,
            if talks {
                t!("Sentences stay whole, and the song gets quieter while somebody speaks")
            } else {
                t!("Recognise the speech of the files first and sentences stay whole")
            },
        );
    }

    ui.separator();
    ui.add(egui::Label::new(RichText::new(t!("It measures movement, sharpness, shaking and how loud the song is. It doesn't understand what a picture shows, so look at the result. It comes on a timeline of its own, nothing else changes."))
        .color(theme::DIM)).wrap());
    let mut go = false;
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            go = ui.add_enabled(!used.is_empty(), main("Make a rough cut")).clicked();
            if !st.made.is_empty() && ui.add(big("Back")).clicked() {
                st.again = false;
            }
        });
    });
    st.wish.secs = match st.long {
        Long::Ready(i) => Some(SECS[i]),
        Long::Song => None,
        Long::Own(s) => Some(s),
    };
    let wish = Wish { allow: BTreeSet::new(), ..st.wish.clone() };
    ed.rough = st;
    if go {
        ed.make_rough(wish);
    }
}

fn about(ui: &mut Ui, text: &str) {
    let all = row::line(ui, 14.0);
    crate::ui::widgets::elide(
        ui.painter(),
        pos2(all.left() + 150.0, all.center().y - 4.0),
        all.width() - 150.0,
        text,
        theme::SMALL,
        theme::DIM,
    );
}

/// The files with a tick each. A click takes one out or back in.
fn tiles(ed: &Editor, ui: &mut Ui, all: &[Media], off: &mut BTreeSet<Id>) {
    let wide = ui.available_width() - 12.0;
    let many = ((wide + 4.0) / (TILE.x + 4.0)).floor().max(1.0);
    let size = TILE * ((wide + 4.0) / many - 4.0) / TILE.x;
    let rows = all.len().div_ceil(many as usize);
    let high = (size.y + 4.0) * (rows.min(2) as f32 + if rows > 2 { 0.5 } else { 0.0 });
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        egui::ScrollArea::vertical().max_height(high).auto_shrink([false, true]).show_rows(ui, size.y, rows, |ui, seen| {
            for r in seen {
                ui.horizontal(|ui| {
                    for m in all.iter().skip(r * many as usize).take(many as usize) {
                        let (rect, r) = ui.allocate_exact_size(size, Sense::click());
                        let (on, gone) = (!off.contains(&m.id), ed.is_gone(m));
                        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, !gone, on, m.shown()));
                        let paint = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
                        picture(ed, &paint, rect, m, None);
                        if !on || gone {
                            paint.rect_filled(rect, theme::ROUND, theme::BACK.gamma_multiply(0.75));
                        }
                        theme::dark(rect);
                        let spot = Rect::from_min_size(rect.min + vec2(3.0, 3.0), vec2(16.0, 16.0));
                        paint.rect_filled(spot, theme::ROUND, theme::SHADE);
                        if gone {
                            paint.text(rect.center(), Align2::CENTER_CENTER, t!("Missing"), theme::SMALL, theme::BAD);
                        } else if on {
                            icons::paint(&paint, spot.center(), icons::CHECK, 12.0, theme::TEXT, false);
                        }
                        if r.hovered() || r.has_focus() {
                            ring(&paint, rect, false);
                        }
                        if r.on_hover_text(m.shown()).clicked() && !off.remove(&m.id) {
                            off.insert(m.id);
                        }
                    }
                });
            }
        });
    });
}

fn called(u: Unfit) -> &'static str {
    match u {
        Unfit::Dark => "Too dark",
        Unfit::Blurred => "Blurred",
        Unfit::Shaky => "Shaking",
        Unfit::Still => "Nothing moves",
        Unfit::Twice => "Twice the same",
        Unfit::Short => "Too short",
    }
}

fn result(ed: &mut Editor, ui: &mut Ui) {
    ui.spacing_mut().item_spacing.y = 6.0;
    let st = &mut ed.rough;
    let open = ed.p.open;
    let now = st.made.iter().position(|m| m.line == open).unwrap_or(st.made.len() - 1);
    let (told, wish) = (st.made[now].told.clone(), st.made[now].wish.clone());
    let mut go = None;
    if st.made.len() > 1 || st.made[now].line != open {
        let area = row::line(ui, theme::ROW);
        let names: Vec<String> = (1..=st.made.len()).map(|n| n.to_string()).collect();
        let many = names.len().min(10);
        let skip = (now + 1).saturating_sub(many);
        let items: Vec<(&str, &str, bool)> =
            names.iter().enumerate().skip(skip).take(many).map(|(i, n)| (n.as_str(), "", st.made[i].line == open)).collect();
        go = choice(ui, area, &items).map(|i| st.made[i + skip].line);
    }
    let secs = clock(told.secs.round());
    let shots = if told.shots == 1 { tf!("1 shot, {secs}") } else { tf!("{n} shots, {secs}", n = told.shots) };
    ui.label(RichText::new(shots).font(theme::strong(theme::TITLE)));
    let text = |ui: &mut Ui, t: String| _ = ui.add(egui::Label::new(t).wrap());
    let has_song = ed.p.tracks.iter().any(|t| t.kind == TrackKind::Audio && !t.clips.is_empty()) || st.made[now].line != open;
    text(
        ui,
        match told.drop {
            _ if !has_song => t!("Without a song, so the cuts go by time.").into(),
            Some(d) => tf!("Every cut is on a beat. The liveliest shot is at {}, where the song gets loud.", clock(d)),
            None if told.beat => t!("Every cut is on a beat.").into(),
            None => t!("This song has no steady beat, so the cuts go by time.").into(),
        },
    );
    if told.short {
        text(ui, tf!("The good parts only last for {}. More footage makes it longer.", clock(told.secs.round())));
    }
    let mut more = None;
    if !told.left.is_empty() || !wish.allow.is_empty() {
        ui.add_space(4.0);
        ui.weak(t!("Left out"));
        let mut all: BTreeSet<Unfit> = told.left.keys().copied().collect();
        all.extend(&wish.allow);
        for u in all {
            let line = row::line(ui, 20.0);
            let (name, n) = (t!(called(u)), told.left.get(&u).copied().unwrap_or(0));
            let mut on = wish.allow.contains(&u);
            let shown = if on { name.to_string() } else { format!("{name}: {n}") };
            ui.painter().text(line.left_center(), Align2::LEFT_CENTER, shown, theme::BODY, theme::TEXT);
            if matches!(u, Unfit::Blurred | Unfit::Shaky | Unfit::Still) {
                let place = line.with_min_x(line.left() + 150.0);
                let mut at = ui.new_child(egui::UiBuilder::new().max_rect(place).id_salt(("allow", u as u8)));
                if at.checkbox(&mut on, t!("Use it all the same")).changed() {
                    let mut w = wish.clone();
                    if on {
                        w.allow.insert(u)
                    } else {
                        w.allow.remove(&u)
                    };
                    more = Some(w);
                }
            }
        }
    }
    ui.add_space(4.0);
    ui.weak(t!("Everything on the timeline can be changed as usual."));
    let (mut change, mut keep) = (false, false);
    ui.horizontal(|ui| {
        if ui.add(main("Another one")).on_hover_text(t!("The same wishes, other shots. This one stays")).clicked() {
            more = Some(wish.clone());
        }
        change = ui.add(big("Other wishes")).clicked();
    });
    if st.made.len() > 1 {
        keep = ui.add(big("Keep only this one")).on_hover_text(t!("Removes the other rough cuts of this list")).clicked();
    }
    st.again |= change;
    if let Some(line) = go {
        ed.open_line(line);
    }
    if keep {
        let line = ed.rough.made[now].line;
        ed.open_line(line);
        let others: Vec<Id> = ed.rough.made.iter().map(|m| m.line).filter(|l| *l != line).collect();
        let p = ed.edit();
        others.into_iter().for_each(|l| p.remove_media(l));
    }
    if let Some(w) = more {
        ed.make_rough(w);
    }
}
