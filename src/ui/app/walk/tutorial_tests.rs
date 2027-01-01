//! A new person goes through the tutorial: reads the bubble, looks for the ring around something and uses that. Whoever moves or
//! renames a button takes the ring along. Without it a step points at nothing, and this fails.
use super::*;
use crate::ui::settings::config_dir;
use crate::ui::tutorial::{At, LESSONS, Step, course, find, place};
use crate::ui::widgets::icons;

const NEW: [egui::Vec2; 4] = [vec2(1600.0, 900.0), vec2(1280.0, 720.0), vec2(880.0, 520.0), vec2(853.0, 480.0)];

fn keys() -> Vec<&'static str> {
    course::steps(LESSONS[0].parts).map(|s| s.2.key).collect()
}

fn begin(size: egui::Vec2, language: &str) -> Walk {
    let mut w = Walk::new(Project::default(), size);
    w.app.ed.settings.language = language.into();
    w.app.ed.speak();
    w.app.ed.tutorial.welcome = true;
    w.look("start");
    w.place = format!("{language}, {size:?}, welcome");
    let at = w.find(t!("Show me")).unwrap();
    w.press(at);
    w.look("start");
    w
}

impl Walk {
    fn step(&self) -> Option<Step> {
        self.app.ed.tutorial.tour.as_ref()?.now_step()
    }
    fn key_now(&self) -> &'static str {
        self.step().and_then(|s| s.told()).map_or("", |t| t.key)
    }
    /// the course as somebody finds it who stopped at this step
    fn start_at(&mut self, key: &str) {
        self.app.ed.settings.reached = key.into();
        self.app.ed.learn(0);
        self.look(key);
        assert_eq!(self.key_now(), key, "{}", self.place);
    }
    fn asks(&self) -> At {
        self.app.ed.tutorial.tour.as_ref().unwrap().say.as_ref().unwrap().at
    }
    fn ring(&self) -> Rect {
        let say = self.app.ed.tutorial.tour.as_ref().unwrap().say.as_ref().unwrap();
        place(&self.app.ed, say).unwrap_or_else(|| panic!("{}: the tutorial points at nothing: {say:?}", self.place))
    }
    fn ring_of(&self, at: At) -> Rect {
        let mut say = self.app.ed.tutorial.tour.as_ref().unwrap().say.clone().unwrap();
        say.at = at;
        place(&self.app.ed, &say).unwrap()
    }
    fn press(&mut self, at: Pos2) {
        println!("click {:.0} {:.0}, {}", at.x, at.y, self.place);
        self.click_at(at, PointerButton::Primary);
    }
    fn pull(&mut self, from: Pos2, to: Pos2) {
        println!("pull {:.0} {:.0} {:.0} {:.0}, {}", from.x, from.y, to.x, to.y, self.place);
        let button = |pos, pressed| vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }];
        self.go(from);
        self.frame(button(from, true));
        (1..=5).for_each(|i| self.go(from.lerp(to, i as f32 / 5.0)));
        self.frame(button(to, false));
    }
    fn wait(&mut self) {
        (0..40).for_each(|_| self.frame(vec![]));
    }
    fn wait_for_news(&mut self) {
        let now = |w: &Walk| (w.step(), w.app.ed.tutorial.tour.as_ref().and_then(|t| t.say.as_ref()).map(|s| s.at));
        let was = now(self);
        for _ in 0..40 {
            self.frame(vec![]);
            if now(self) != was {
                break;
            }
        }
        (0..3).for_each(|_| self.frame(vec![]));
    }
    fn obey(&mut self) {
        let ring = self.ring();
        let first =
            |w: &Walk, names: &mut dyn Iterator<Item = &'static str>| names.filter_map(|n| w.find(t!(n))).find(|at| ring.contains(*at));
        if let Some(told) = self.step().unwrap().told() {
            return self.follow(told.key, ring);
        }
        match self.step().unwrap() {
            Step::Person | Step::Sources if self.find(t!("Keep going")).is_some() => {
                let at = self.find(t!("Keep going")).unwrap();
                return self.press(at);
            }
            Step::Turn if self.asks() == At::Named("Library") => {
                let name = first(self, &mut TransKind::all().map(|k| k.look.name)).expect("a transition");
                return self.press(name - vec2(0.0, 30.0));
            }
            Step::Effect if self.asks() == At::Named("Library") => {
                let name = first(self, &mut EffectKind::all().map(|k| k.name)).expect("an effect");
                return self.press(name - vec2(0.0, 30.0));
            }
            Step::Appear if self.asks() == At::Named("Details") => {
                let at = first(self, &mut MotionKind::IN.iter().skip(1).map(|k| k.info().name)).expect("an animation");
                return self.press(at);
            }
            Step::Rewrite => {
                let at = ring.center();
                (0..2).for_each(|_| self.press(at));
                return self.frame(vec![Event::Text("Hey".into())]);
            }
            Step::Above if matches!(self.asks(), At::File(_)) => {
                let clip = self.app.ed.p.tracks[0].clips[0].id;
                let main = self.ring_of(At::Clip(clip));
                return self.pull(ring.center(), pos2(main.left() + 80.0, main.top() - 20.0));
            }
            Step::Shrink | Step::Corner | Step::KeyMove if self.asks() == At::Named("picture") => {
                return self.pull_part(ring, (self.step() == Some(Step::Shrink)) as usize * 3);
            }
            Step::Faster if self.asks() == At::Named("speeds") => {
                let at = self.find("2x").unwrap();
                return self.press(at);
            }
            Step::Recorder => {
                self.press(ring.center());
                self.look("menu");
                let at = self.find(t!("Record the screen")).unwrap();
                return self.press(at);
            }
            Step::Listen if self.asks() == At::Named("speech") => {
                let window = self.ctx.memory(|m| m.area_rect(egui::Id::unique("speech"))).unwrap();
                let cross = self.now.iter().find(|n| n.0 == icons::X && window.contains(n.1.center())).unwrap().1.center();
                return self.press(cross);
            }
            Step::Restyle if self.asks() == At::Named("styles") => return self.press(ring.left_top() + vec2(30.0, 22.0)),
            _ => {}
        }
        match self.asks() {
            At::Frame(_) => {
                let ruler = ring.center().y;
                let head = self.app.ed.head() as f64;
                let x = ring.center().x;
                let at = |ed: &Editor, f: f64, know: (f32, i64)| know.0 + ((f - know.1 as f64) * ed.scale as f64) as f32;
                let At::Frame(f) = self.asks() else { unreachable!() };
                let from = pos2(at(&self.app.ed, head, (x, f)).min(self.size.x - 12.0), ruler);
                self.pull(from, ring.center());
            }
            At::File(_) => {
                let from = crate::ui::tutorial::find(&self.ctx, "ruler").unwrap().left();
                self.pull(ring.center(), pos2(from + 3.0, self.size.y - 12.0))
            }
            _ => self.press(ring.center()),
        }
    }
    fn head_to(&mut self, ring: Rect) {
        let At::Frame(f) = self.asks() else { unreachable!() };
        let ed = &self.app.ed;
        let x = ring.center().x + ((ed.head() - f) as f64 * ed.scale as f64) as f32;
        let ruler = find(&self.ctx, "ruler").unwrap();
        self.pull(pos2(x.clamp(ruler.left(), ruler.right() - 4.0), ring.center().y), ring.center());
    }
    /// Does what a step of the course says, by what it points at.
    fn follow(&mut self, key: &str, ring: Rect) {
        let say = self.app.ed.tutorial.tour.as_ref().unwrap().say.as_ref().unwrap();
        let to = say.to;
        if say.enough {
            self.look(&self.place.clone());
            let at = self.find(t!("Keep going")).unwrap();
            return self.press(at);
        }
        let to = to.map(|at| (at, self.ring_of(at)));
        let lane = |w: &Walk| find(&w.ctx, ("clip", w.app.ed.p.tracks[0].clips[0].id)).unwrap().center().y;
        match (self.asks(), to) {
            (At::Frame(_), _) => self.head_to(ring),
            (At::File(_), None) => {
                // hidden, it comes in a moment
                let Some(t) = find(&self.ctx, "Timeline") else { return self.wait() };
                self.pull(ring.center(), t.center())
            }
            (At::File(_), Some((_, to))) => {
                let low = find(&self.ctx, "Timeline").unwrap().bottom() - 12.0;
                self.pull(ring.center(), pos2(to.center().x + 3.0, low))
            }
            (At::Clip(_) | At::Left(_) | At::Right(_), Some((_, to))) => {
                let y = ring.center().y + ring.height() * 0.3;
                self.pull(pos2(ring.center().x, y), pos2(to.center().x, y))
            }
            (At::Turn(_), _) => self.pull(ring.center(), ring.center() + vec2(40.0, 0.0)),
            (_, Some((At::Clip(_), to))) => self.pull(ring.center(), to.center()),
            (_, Some((_, to))) => self.pull(ring.center(), pos2(to.center().x, lane(self))),
            (At::Named("strip"), _) => self.pull(ring.center(), ring.center() + vec2(ring.width() * 0.8, 0.0)),
            (At::Named("edge"), _) => self.pull(ring.center(), ring.center() + vec2(60.0, 0.0)),
            (At::Named("styles"), _) => self.press(ring.left_top() + vec2(30.0, 22.0)),
            (At::Named("text_colour"), _) => self.press(ring.left_center() + vec2(95.0, 0.0)),
            (At::Named("text_size"), _) => {
                self.look(&self.place.clone());
                let number = |n: &&(String, Rect, Rect)| ring.contains(n.1.center()) && n.0.contains(|c: char| c.is_ascii_digit());
                let at = self.now.iter().find(number).unwrap().1.center();
                self.pull(at, at - vec2(30.0, 0.0))
            }
            (At::Named("Timeline"), _) => {
                let ctrl = |held| Event::ModifiersChanged(if held { Modifiers::SHIFT } else { Modifiers::NONE });
                let wheel = Event::MouseWheel {
                    source: egui::MouseWheelSource::Wheel,
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, -300.0),
                    phase: egui::TouchPhase::Move,
                    modifiers: Modifiers::SHIFT,
                };
                println!("wheel {:.0} {:.0}, {}", ring.center().x, ring.center().y, self.place);
                self.go(ring.center());
                self.frame(vec![ctrl(true), wheel]);
                self.frame(vec![ctrl(false)]);
            }
            _ if key == "undo_by_key" => {
                println!("type 1 0, {}", self.place);
                self.keys(Key::Z, Modifiers { ctrl: true, command: true, ..Default::default() })
            }
            _ if key == "move" && self.selected() || key == "grow" && self.selected() => {
                let canvas = find(&self.ctx, "picture").unwrap();
                self.pull_part(canvas, (key == "grow") as usize)
            }
            (At::Seen(_), _) if key == "words" => {
                (0..2).for_each(|_| self.press(ring.center()));
                println!("type 0 0, {}", self.place);
                self.frame(vec![Event::Text("Мой фильм".into())]);
            }
            _ => self.press(ring.center()),
        }
    }
    fn selected(&self) -> bool {
        matches!(self.asks(), At::Seen(id) if self.app.ed.sel.len() == 1 && self.app.ed.sel.contains(&id))
    }
    fn keys(&mut self, key: Key, modifiers: Modifiers) {
        let key = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
        self.frame(vec![Event::ModifiersChanged(modifiers), key(true)]);
        self.frame(vec![key(false)]);
        self.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    }
    fn pull_part(&mut self, canvas: Rect, part: usize) {
        {
            let ed = &mut self.app.ed;
            let (p, id) = (ed.p.clone(), *ed.sel.first().unwrap());
            let c = p.clip(id).unwrap();
            let get = |a| c.get(a, 0.0);
            let k = canvas.width() / p.w as f32;
            let size: egui::Vec2 = ed.renderer.natural(&p, c).into();
            let half = size * vec2(get(Param::Width), get(Param::Height)) * get(Param::Scale) * k / 2.0;
            let mid = canvas.min + canvas.size() * vec2(0.5 + get(Param::X), 0.5 + get(Param::Y));
            match part {
                0 => self.pull(mid, mid - vec2(canvas.width() * 0.1, 0.0)),
                1 => self.pull(mid - half, mid - half - vec2(14.0, 14.0)),
                3 => self.pull(mid - half, mid - half * 0.4),
                _ => self.pull(mid - vec2(half.x, 0.0), mid - vec2(half.x * 1.5, 0.0)),
            }
            self.frame(vec![]);
        }
    }
    fn see_bubble(&self) {
        if self.size.y > 800.0 && matches!(self.asks(), At::Frame(_)) {
            let bubble = self.ctx.memory(|m| m.area_rect(egui::Id::unique("tutorial"))).unwrap();
            let film = self.ring_of(At::Clip(self.app.ed.p.tracks[0].clips[0].id));
            assert!(!bubble.intersect(film).is_positive(), "{}: the film can not be seen", self.place);
        }
        let bubble = self.ctx.memory(|m| m.area_rect(egui::Id::unique("tutorial"))).unwrap();
        assert!(Rect::from_min_size(Pos2::ZERO, self.size).contains_rect(bubble), "{}: {bubble:?}", self.place);
        let ring = self.ring();
        assert!(ring.height() >= 12.0, "{}: only a strip of it can be seen, {ring:?}", self.place);
        let to = self.app.ed.tutorial.tour.as_ref().unwrap().say.as_ref().unwrap().to;
        assert!(to.is_none_or(|at| self.ring_of(at).height() >= 12.0), "{}: only a strip of where it goes", self.place);
        let over = bubble.intersect(ring);
        // a whole panel is larger than what is left beside it
        let panel = matches!(self.asks(), At::Named(n) if Panel::ALL.iter().any(|p| p.1 == n) || n == "picture");
        assert!(over.size().min_elem() < 2.0 || panel, "{}: the bubble {bubble:?} lies on {:?}", self.place, self.ring());
    }
    fn hide(&mut self, panels: &[&str]) {
        for p in panels {
            if !egui::Popup::is_any_open(&self.ctx) {
                self.click("View");
                self.look("menu");
            }
            let at = self.now.iter().rfind(|n| n.0 == *p).unwrap_or_else(|| panic!("no {p} in {:?}", self.now)).1.center();
            self.click_at(at, PointerButton::Primary);
        }
        if egui::Popup::is_any_open(&self.ctx) {
            self.key(Key::Escape);
        }
    }
    fn has(&self, picture: i64) -> bool {
        let film = self.app.ed.p.media[0].id;
        !self.app.ed.p.uses_of(film, picture).is_empty()
    }
}

#[test]
fn a_new_person_goes_through_the_course() {
    let all = NEW.into_iter().flat_map(|s| [(s, "en"), (s, "ru")]);
    std::thread::scope(|s| {
        let all: Vec<_> = all.map(|(size, language)| s.spawn(move || whole_course(size, language))).collect();
        all.into_iter().for_each(|t| t.join().unwrap());
    });
}

fn whole_course(size: egui::Vec2, language: &str) {
    let mut w = begin(size, language);
    w.english.clear();
    assert!(!w.app.ed.tutorial.welcome && w.app.ed.p.duration() == 0);
    let (mut steps, mut did) = (vec![], 0);
    while w.step().is_some() {
        let step = w.key_now();
        w.place = format!("{language}, {size:?}, {}", step);
        if steps.last() != Some(&step) {
            steps.push(step);
        }
        w.wait_for_news();
        if w.key_now() != step {
            continue;
        }
        w.see_bubble();
        w.obey();
        did += 1;
        assert!(did < 120, "{}: it goes nowhere, {:?}", w.place, w.asks());
    }
    assert_eq!(steps, keys(), "{language}, {size:?}");
    let p = w.app.ed.p.clone();
    assert!(w.has(100) && !w.has(360) && w.has(600));
    assert_eq!(p.tracks[0].clips.iter().map(|c| c.len).collect::<Vec<_>>(), [270, 270], "cut exactly where it was shown");
    let clips = || p.tracks.iter().flat_map(|t| &t.clips);
    let tune = clips().find(|c| c.kind == Kind::Media(p.media[1].id)).unwrap();
    assert!(tune.start < 4 && (tune.end() - p.duration()).abs() < 11, "the tune fits: {} and {}", tune.end(), p.duration());
    assert!(p.tracks[p.of_kind(TrackKind::Audio)[0]].clips.iter().any(|c| c.id == tune.id), "no empty track above it");
    assert!((tune.src_in - 2.0).abs() < 0.4, "without the count: {}", tune.src_in);
    let words: Vec<_> = clips().filter_map(|c| c.words()).collect();
    assert!(words.contains(&"Мой фильм"), "{words:?}");
    assert!(p.tracks[0].clips.iter().all(|c| c.effects.len() == 1) && p.tracks[0].clips[1].trans.as_ref().unwrap().len > 20);
    assert!(clips().any(|c| c.anim_in.len() == 1 && c.anim_loop.len() == 1));
    println!("{language}, {size:?}: {did} things to do");
    w.look("the last card");
    if language == "ru" {
        let ours = |t: &String| !t.contains("os error") && !t.contains(".mp4") && !t.contains(".ogg");
        assert!(w.english.keys().all(|t| !ours(t)), "{:?}", w.english);
    }
    let card = w.ctx.memory(|m| m.area_rect(egui::Id::unique("tutorial_done"))).unwrap();
    assert!(Rect::from_min_size(Pos2::ZERO, size).contains_rect(card), "{card:?}");
    w.click(t!("Start my own video"));
    w.look("after it");
    assert!(w.app.ed.tutorial.tour.is_none() && *w.app.ed.p == Project::default() && !w.app.ed.unsaved(), "{:?}", w.now);
    assert_eq!((w.app.ed.settings.reached.as_str(), &w.app.ed.settings.learned[..]), ("", &["first".to_string()][..]));
}

#[test]
fn a_person_goes_through_the_lessons() {
    let languages = ["en", "ru"];
    std::thread::scope(|s| {
        let all: Vec<_> = languages.iter().flat_map(|l| [NEW[1], NEW[3]].map(|size| s.spawn(move || lessons(l, size)))).collect();
        all.into_iter().for_each(|t| t.join().unwrap());
    });
}

fn lessons(language: &str, size: egui::Vec2) {
    let mut w = Walk::new(Project::default(), size);
    w.app.ed.settings.language = language.into();
    w.app.ed.speak();
    w.english.clear();
    for (n, lesson) in LESSONS.iter().enumerate().skip(1) {
        w.app.space = Workspace::default();
        w.app.ed.act(Action::Tutorial);
        w.look("the list");
        let at = w.find(t!(lesson.name)).unwrap_or_else(|| panic!("no {} in {:?}", lesson.name, w.now));
        w.click_at(at, PointerButton::Primary);
        w.look("begun");
        assert_eq!(w.step(), Some(lesson.steps[0]), "{}", lesson.name);
        let mut did = 0;
        while let Some(step) = w.step() {
            w.place = format!("{language}, {size:?}, {step:?}");
            w.wait_for_news();
            if w.step() != Some(step) {
                continue;
            }
            w.see_bubble();
            w.obey();
            did += 1;
            // music is listened to in the background
            if step == Step::FindBeat {
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            assert!(did < 40, "{}: it goes nowhere, {:?}", w.place, w.asks());
        }
        println!("{language}, {size:?}, {}: {did} things to do", lesson.key);
        w.look("done");
        assert!(w.find(t!("Start my own video")).is_some() && !w.app.ed.unsaved());
        let learned = &w.app.ed.settings.learned;
        assert_eq!((learned.len(), learned.last().map(|l| &l[..])), (n, Some(lesson.key)));
    }
    let ours = |t: &String| !t.contains("os error") && !t.contains("Hey") && !t.contains(".mp4") && !t.contains(".ogg");
    assert!(language != "ru" || w.english.keys().all(|t| !ours(t)), "{:?}", w.english);
}

#[test]
fn the_line_beside_the_right_one() {
    let mut w = begin(NEW[0], "en");
    let beat = LESSONS.iter().position(|l| l.key == "beat").unwrap();
    w.app.ed.learn(beat);
    w.look("begun");
    w.app.ed.act(Action::FitMusic);
    w.look("the wrong line");
    assert!(w.find("Fit the music").is_some());
    for _ in 0..600 {
        if w.step() == Some(Step::CutBeat) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        w.frame(vec![]);
    }
    w.look("the next step");
    assert!(w.step() == Some(Step::CutBeat) && w.find("Fit the music").is_none(), "{:?}", w.now);
}

#[test]
fn what_people_do_instead() {
    let mut w = begin(NEW[0], "en");
    w.start_at("play");
    w.hide(&["Player"]);
    (0..80).for_each(|_| w.frame(vec![]));
    w.see_bubble();
    // undone once too often
    w.start_at("again");
    w.wait();
    w.app.ed.seek(450);
    w.look("there");
    w.app.ed.act(Action::Split);
    w.wait();
    w.wait();
    assert_eq!(w.key_now(), "snail_last");
    w.app.ed.act(Action::Undo);
    w.wait();
    assert_eq!(w.asks(), At::Named("Redo"));
    w.obey();
    w.wait();
    assert!(matches!(w.asks(), At::Clip(_)), "{:?}", w.asks());
    // the wrong piece
    w.start_at("remove");
    let first = w.app.ed.p.tracks[0].clips[0].id;
    w.app.ed.sel = [first].into();
    w.app.ed.act(Action::Delete);
    w.wait();
    assert_eq!((w.key_now(), w.asks()), ("remove", At::Named("Undo")));
    w.obey();
    w.wait();
    assert!(matches!(w.asks(), At::Clip(_)) && w.has(60));
    // back, and that can be undone
    w.click("Skip this step");
    w.look("skipped");
    assert_eq!((w.key_now(), w.app.ed.p.tracks[0].clips.len()), ("tracks", 2));
    w.click("Back");
    w.look("back");
    assert_eq!((w.key_now(), w.app.ed.p.tracks[0].clips.len()), ("remove", 3));
    // whoever comes back can undo what they are asked to
    w.start_at("undo");
    w.obey();
    w.wait();
    assert_eq!(w.key_now(), "undo_by_key");
    // no step is over at once when somebody goes back to it
    for steps in keys().windows(2) {
        w.start_at(steps[1]);
        w.click("Back");
        w.wait();
        assert_eq!(w.key_now(), steps[0]);
    }
    // to the end without doing anything
    w.start_at("film");
    let mut seen = vec!["film"];
    while w.step().is_some() {
        // nobody is quicker than the panels
        (0..5).for_each(|_| w.frame(vec![]));
        w.look("the bubble has its place");
        w.click(if w.find("Keep going").is_some() { "Keep going" } else { "Skip this step" });
        w.look("skipped");
        assert!(seen.len() < 50, "it goes nowhere: {seen:?}");
        seen.extend(Some(w.key_now()).filter(|k| !k.is_empty()));
    }
    assert_eq!(seen, keys()[8..]);
    assert!(w.app.ed.p.tracks[0].clips.len() == 2 && w.app.ed.p.duration() == 540);
    assert!(w.app.ed.settings.learned.is_empty(), "nothing was learned");

    let mut w = begin(NEW[0], "en");
    w.key(Key::Escape);
    w.look("asked");
    w.click("Keep going");
    w.look("goes on");
    assert_eq!(w.key_now(), "library");
    w.app.ed.settings.reached = "remove".into();
    w.app.ed.learn(0);
    w.look("further on");
    w.app.ed.edit().tracks[0].clips[0].len = 200;
    assert!(!w.app.ed.unsaved());
    w.app.ed.edit().media.push(Media { id: 99, path: "own.mp4".into(), ..Default::default() });
    assert!(w.app.ed.unsaved());
    w.app.ed.undo();
    w.app.ed.edit().media.retain(|m| m.id != 99);
    (0..2).for_each(|_| w.key(Key::Escape));
    w.look("left");
    assert!(w.app.ed.tutorial.tour.is_none() && *w.app.ed.p == Project::default());

    let d = dir("tutorial");
    let mine = d.join("mine.rustcut");
    Project { w: 640, h: 360, ..Default::default() }.save(&mine).unwrap();
    w.app.ed.open(&mine);
    (0..2).for_each(|_| w.app.ed.learn(0));
    w.look("from a project");
    assert!(w.app.ed.path.is_none() && w.app.ed.p.w == 1280);
    (0..2).for_each(|_| w.key(Key::Escape));
    w.look("back in it");
    assert_eq!((w.app.ed.path.as_ref(), w.app.ed.p.w), (Some(&mine), 640));
    w.app.ed.learn(0);
    w.app.ed.open(&mine);
    w.look("opened");
    assert!(w.app.ed.tutorial.tour.is_none() && w.app.ed.p.w == 640, "{:?}", w.app.ed.toasts);
    w.app.ed.learn(0);
    w.look("again");
    w.key(Key::Escape);
    w.look("asked");
    w.click("Keep the example");
    w.look("kept");
    assert!(w.app.ed.tutorial.tour.is_none() && w.app.ed.unsaved() && w.find("Save project").is_some());
    drop(w);
    clear(&d);
}

#[test]
fn there_is_more_than_one_way() {
    let mut w = begin(NEW[0], "en");
    let ways: [&dyn Fn(&mut Walk); 3] = [
        &|w| {
            w.keys(Key::B, Modifiers { ctrl: true, command: true, ..Default::default() });
        },
        &|w| {
            w.click("Edit");
            w.click("Split at playhead");
        },
        &|w| {
            let at = w.app.ed.head();
            let x = w.ring_of(At::Frame(at)).center().x;
            w.app.ed.seek(30);
            w.app.ed.blade = true;
            let clip = w.app.ed.p.tracks[0].clips.last().unwrap().id;
            let y = w.ring_of(At::Clip(clip)).center().y;
            w.click_at(pos2(x, y), PointerButton::Primary);
        },
    ];
    for (n, way) in ways.into_iter().enumerate() {
        for (key, at) in [("split", 268), ("again", 453)] {
            w.start_at(key);
            w.app.ed.seek(at);
            w.look("there");
            way(&mut w);
            w.look("cut");
            w.wait();
            assert_ne!(w.key_now(), key, "way {n}");
        }
        assert_eq!(w.app.ed.p.tracks[0].clips.len(), 3, "way {n}");
        assert!(!w.app.ed.blade);
    }
}

#[test]
fn each_scene_has_its_own_pictures() {
    let mut w = begin(NEW[0], "en");
    w.start_at("play");
    let film = w.app.ed.p.media[0].id;
    let scenes = |src_in: f64, len, media| {
        let c = Clip { src_in, ..Clip::new(9, Kind::Media(media), 0, len) };
        w.app.ed.tutorial.scenes(&c, w.app.ed.p.fps)
    };
    assert_eq!(scenes(0.0, 720, film), [(0, 270), (270, 180), (450, 270)]);
    assert_eq!(scenes(9.0, 180, film), [(0, 180)]);
    assert_eq!(scenes(5.0, 300, film), [(0, 120), (120, 180)]);
    assert_eq!(scenes(0.0, 720, film + 9), [(0, 720)]);
}

#[test]
fn everything_is_given_back() {
    let mut w = Walk::new(Project::default(), NEW[0]);
    w.app.ed.settings.language = "en".into();
    w.app.ed.speak();
    let save = |w: &Walk| serde_json::to_string(&w.app.space).unwrap();
    // others write their pages there too
    let file = |w: &mut Walk| {
        let _ = std::fs::remove_file(config_dir().join("workspace.json"));
        w.app.space.save();
        config_dir().join("workspace.json").exists()
    };
    w.app.space.mess_up();
    w.app.space.save();
    let ed = &mut w.app.ed;
    (ed.snap, ed.ripple, ed.settings.one_click, ed.settings.transition) = (false, true, false, 2.0);
    ed.settings.save().unwrap();
    w.look("the pages of somebody");
    let mine = save(&w);
    assert!(file(&mut w));
    for end in ["leave", "keep", "other", "crash"] {
        w.app.ed.learn(0);
        (0..3).for_each(|_| w.look("begun"));
        assert_ne!(save(&w), mine);
        let ed = &w.app.ed;
        assert_eq!((ed.snap, ed.ripple, ed.settings.one_click, ed.settings.transition), (true, false, true, 0.5));
        for name in ["Library", "Player", "Details", "Timeline"] {
            assert!(find(&w.ctx, name).is_some(), "{name}");
        }
        w.click("Sound");
        assert!(!file(&mut w), "somebody whose computer goes off now has lost nothing");
        let on_disk = (0..100).any(|_| {
            let _ = std::fs::remove_file(config_dir().join("settings.json"));
            w.app.ed.settings.save().unwrap();
            let s = crate::ui::settings::Settings::load();
            (s.one_click, s.transition) == (false, 2.0)
        });
        assert!(on_disk);
        match end {
            "leave" => (0..2).for_each(|_| w.key(Key::Escape)),
            "keep" => w.app.ed.tutorial.tour = None,
            "other" => w.app.ed.replace_project(Project::default(), None),
            _ => continue,
        }
        (0..3).for_each(|_| w.look("after it"));
        assert_eq!(save(&w), mine, "{end}");
        let ed = &w.app.ed;
        assert_eq!((ed.snap, ed.ripple, ed.settings.one_click, ed.settings.transition), (false, true, false, 2.0), "{end}");
    }
}

/// Somebody may have chosen another colour, moved the panels, or bound other keys.
#[test]
fn no_text_names_what_people_can_change() {
    let mut w = begin(NEW[0], "en");
    let mut all: Vec<&str> =
        course::steps(LESSONS[0].parts).flat_map(|s| s.2.lines).flat_map(|l| [l.text, l.or.map_or("", |o| o.1)]).collect();
    let source = include_str!("../../tutorial/lessons.rs");
    all.extend(source.split('"').skip(1).step_by(2).filter(|t| t.contains(' ')));
    for lang in ["en", "ru"] {
        crate::lang::speak(lang);
        for text in &all {
            let text = t!(text).to_lowercase();
            for word in ["orange", "pink", "accent", "оранж", "розов", "акцент", "ctrl", "cmd", "пробел"] {
                assert!(!text.replace("[ctrl]", "").contains(word), "{word} in {text}");
            }
        }
    }
    crate::lang::speak("en");
    w.app.ed.settings.keys.insert(Action::Undo, "Alt+U".into());
    w.start_at("undo_by_key");
    assert!(w.now.iter().any(|n| n.0.contains(&format!("with the keys: {}", crate::ui::keys::pretty("Alt+U")))), "{:?}", w.now);
    w.app.ed.settings.keys.insert(Action::Undo, String::new());
    w.look("without a key");
    assert!(w.now.iter().any(|n| n.0 == "And once more."), "{:?}", w.now);
}

#[test]
fn no_step_can_be_spoiled() {
    type Mess<'a> = (&'a str, &'a (dyn Fn(&mut Walk) + Sync));
    let messes: [Mess; 14] = [
        ("panels are hidden", &|w| w.hide(&["Player", "Timeline", "Library", "Details"])),
        ("another page", &|w| w.click("Assemble")),
        ("a page with the mixer", &|w| w.click_at(pos2(495.0, 21.0), PointerButton::Primary)),
        ("zoomed in at the end", &|w| (w.app.ed.scale, w.app.ed.scroll) = (40.0, 1e6)),
        ("another tab", &|w| w.click("Effects")),
        ("the search for sounds", &|w| {
            crate::ui::library::open_first(&w.ctx, "Sound");
            w.look("sound");
            w.click("Freesound");
        }),
        ("everything is deleted", &|w| {
            w.app.ed.act(Action::SelectAll);
            w.app.ed.act(Action::Delete);
        }),
        ("the blade, and the playhead far away", &|w| {
            w.app.ed.act(Action::SelectAll);
            w.app.ed.act(Action::Blade);
            w.app.ed.seek(5);
        }),
        ("another timeline", &|w| w.app.ed.act(Action::NewTimeline)),
        ("it plays", &|w| w.app.ed.play(1.0)),
        ("a smaller window", &|w| w.size = NEW[3]),
        ("the magnets are off", &|w| {
            (w.app.ed.snap, w.app.ed.ripple) = (false, true);
            let p = w.app.ed.edit();
            (p.magnetic, p.linked) = (false, false);
        }),
        ("a larger interface", &|w| w.size = NEW[1] / 1.5),
        ("panels in other places", &|w| w.app.space.mess_up()),
    ];
    let wrong: Vec<String> = std::thread::scope(|s| {
        let all: Vec<_> = messes
            .chunks(2)
            .enumerate()
            .map(|(n, two)| s.spawn(move || two.iter().zip(n..).flat_map(|(m, n)| spoil(m.0, m.1, n)).collect::<Vec<_>>()))
            .collect();
        all.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Says which steps could not be done any more after this.
/// All of them take minutes: each mess gets every third step, and each step several messes. RUSTCUT_ALL=1 is for whoever writes a course.
fn spoil(name: &str, mess: &dyn Fn(&mut Walk), from: usize) -> Vec<String> {
    let mut wrong = vec![];
    let mut w = begin(NEW[0], "en");
    let (from, by) = if std::env::var_os("RUSTCUT_ALL").is_some() { (0, 1) } else { (from % 3, 3) };
    for step in keys().into_iter().skip(from).step_by(by) {
        w.app.space = Workspace::default();
        w.size = NEW[0];
        w.app.ed.show_export = false;
        w.place = format!("{step}, {name}");
        w.frame(vec![]);
        w.start_at(step);
        mess(&mut w);
        w.wait();
        let mut did = 0;
        // while it plays the view goes back to the playhead, on a slow machine before it was looked at
        while w.key_now() == step && did < 40 {
            let say = w.app.ed.tutorial.tour.as_ref().unwrap().say.as_ref().unwrap();
            if place(&w.app.ed, say).is_some() && say.aims_at(&w.app.ed) != Some(None) {
                w.obey();
            }
            w.wait_for_news();
            did += 1;
        }
        if w.key_now() == step {
            wrong.push(format!(
                "{step}, {name}: {:?}, {:?}",
                w.asks(),
                w.app.ed.p.tracks[0].clips.iter().map(|c| c.src_in).collect::<Vec<_>>()
            ));
        }
    }
    wrong
}

#[test]
fn the_welcome_waits() {
    let mut w = Walk::new(Project::default(), NEW[0]);
    w.app.ed.tutorial.welcome = true;
    w.app.ed.edit().w = 640;
    w.look("a project");
    assert!(w.find("Показать").is_none());
    w.app.ed.undo();
    w.look("nothing");
    assert!(w.find("Показать").is_some());
    let recent = w.app.ed.settings.recent.clone();
    w.click("Я уже умею");
    w.look("gone");
    assert!(!w.app.ed.tutorial.welcome && w.app.ed.tutorial.tour.is_none() && *w.app.ed.p == Project::default());
    assert_eq!(w.app.ed.settings.recent, recent);
}

#[test]
fn the_search_finds_it() {
    let mut w = Walk::new(Project::default(), NEW[0]);
    for (language, words) in [("en", ["tutorial", "help", "learn"]), ("ru", ["обучение", "помощь", "туториал"])] {
        w.app.ed.settings.language = language.into();
        w.app.ed.speak();
        for word in words {
            w.app.ed.act(Action::Search);
            w.look("search");
            w.frame(vec![Event::Text(word.into())]);
            w.look("typed");
            w.key(Key::Enter);
            w.look("chosen");
            assert!(w.app.ed.tutorial.list, "{word}");
            (0..2).for_each(|_| w.key(Key::Escape));
        }
    }
}
