use super::bind::{FROM_THE_START, How, Value, all, classify, find, remove, set};
use super::*;
use crate::devices::{Kind, Trouble};
use crate::model::*;
use crate::render::{Gpu, Renderer};
use crate::ui::settings::Settings;
use eframe::egui::{Event, PointerButton, Pos2, RawInput, pos2};

const FPS: i64 = 30;
/// gamepad, MIDI and jog wheel
const PAD: u64 = 1;
const MIDI: u64 = 2;
const WHEEL: u64 = 3;

fn device(id: u64, kind: Kind, name: &str) -> Device {
    Device { id, kind, name: name.into(), trouble: None }
}

struct Window {
    ed: Editor,
    time: f64,
    focused: bool,
    /// a field that is typed into, a question, a window that wants something
    typing: bool,
    modal: bool,
    open: bool,
}

impl Window {
    /// Ten seconds of titles on a video track, and two tracks with sound: 0 dB and -20 dB.
    fn new() -> Window {
        let mut p = Project { fps: Fps { num: FPS as u32, den: 1 }, ..Default::default() };
        for n in 0..5 {
            let id = p.id();
            p.tracks[0].clips.push(Clip::new(
                id,
                crate::model::Kind::Text(TextStyle { text: format!("{n}"), ..Default::default() }),
                n * 2 * FPS,
                2 * FPS,
            ));
        }
        let p = with_sound(p);
        let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
        ed.settings = Settings::default();
        ed.replace_project(p, None);
        let mut w = Window { ed, time: 0.0, focused: true, typing: false, modal: false, open: false };
        for d in [device(PAD, Kind::Pad, "Xbox"), device(MIDI, Kind::Midi, "nanoKONTROL2"), device(WHEEL, Kind::Wheel, "ShuttleXpress")] {
            w.ed.devices.said.push(News::Came(d));
        }
        w.frame(vec![]);
        w
    }
    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.05;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
            time: Some(self.time),
            focused: self.focused,
            events,
            ..Default::default()
        };
        let (ed, typing, modal, mut open) = (&mut self.ed, self.typing, self.modal, self.open);
        let ctx = ed.ctx.clone();
        let mut out = ctx.run_ui(input, |ui| {
            ed.tick();
            tick(ed);
            if typing {
                ui.text_edit_singleline(&mut String::new()).request_focus();
            }
            if modal {
                widgets::modal(ui.ctx(), "asks", 100.0, |_| ());
            }
            widgets::window(ui.ctx(), "Window", "window", &mut open, 100.0, None, |_| ());
            show(ed, ui.ctx());
            ed.settle();
        });
        out.textures_delta.clear();
    }
    fn did(&mut self, id: u64, control: &str, what: Move) {
        self.ed.devices.said.push(News::Did(id, control.into(), what));
        self.frame(vec![]);
    }
    fn press(&mut self, id: u64, control: &str) {
        self.did(id, control, Move::Down);
        self.did(id, control, Move::Up);
    }
    /// a knob of MIDI, 0 to 127
    fn knob(&mut self, n: u8, at: u8) {
        self.did(MIDI, &format!("cc 1 {n}"), Move::At(at as f32 / 127.0));
    }
    fn bind(&mut self, n: u8, v: Value, how: How) {
        let d = device(MIDI, Kind::Midi, "nanoKONTROL2");
        set(&mut self.ed.settings.controls, &d, Bind::new(&d, &format!("cc 1 {n}"), Some(Does::Turn(v)), how));
    }
    /// nothing was turned for a while
    fn pause(&mut self) {
        self.ed.devices.turn.iter_mut().for_each(|t| t.until = Instant::now());
        self.frame(vec![]);
    }
    fn steps(&self) -> usize {
        self.ed.steps().1
    }
    fn clips(&self) -> usize {
        self.ed.p.tracks[0].clips.len()
    }
    fn db(&self, strip: usize) -> f32 {
        to_db(self.ed.p.strip(strip).unwrap().volume)
    }
}

fn with_sound(mut p: Project) -> Project {
    p.tracks.truncate(1);
    for v in [0.0, -20.0] {
        p.tracks.push(Track { volume: from_db(v), ..Track::new(TrackKind::Audio, "Sound".into()) });
        let at = p.tracks.len() - 1;
        // an empty one would go with the first step
        let id = p.id();
        p.tracks[at].clips.push(Clip::new(id, crate::model::Kind::Adjust, 0, 10 * FPS));
    }
    p
}
/// the strips of the two tracks with sound
fn sounds(w: &Window) -> [usize; 2] {
    let f = crate::ui::mixer::faders(&w.ed.p);
    [f[0], f[1]]
}

fn close(a: f32, b: f32, by: f32) -> bool {
    (a - b).abs() <= by
}

#[test]
fn a_fader_takes_hold_where_the_value_is_and_is_one_step() {
    let mut w = Window::new();
    let [_, quiet] = sounds(&w);
    w.bind(7, Value::Track(2), How::Knob);
    // -20 dB is at 0.44, and the fader far above it
    w.knob(7, 127);
    w.knob(7, 100);
    assert!(close(w.db(quiet), -20.0, 0.01), "it jumped to {}", w.db(quiet));
    assert!(w.ed.devices.turn.as_ref().unwrap().shown.as_ref().unwrap().hand.is_some(), "nobody says why");
    assert_eq!(w.steps(), 0);
    // past it, by more than a step at once
    w.knob(7, 50);
    assert!(close(w.db(quiet), fader_level(50.0 / 127.0), 0.1), "{}", w.db(quiet));
    for at in (51..=103).chain((60..103).rev()).chain(60..=104) {
        w.knob(7, at);
    }
    // no step of 127 is exactly 0 dB, so it holds on there
    assert_eq!(w.db(quiet), 0.0);
    assert_eq!(w.steps(), 0, "it is still being turned");
    w.pause();
    assert_eq!(w.steps(), 1);
    w.ed.act(Action::Undo);
    assert!(close(w.db(quiet), -20.0, 0.01) && w.steps() == 0);
    // the value is elsewhere now, so the fader has to come for it again
    w.knob(7, 90);
    assert!(close(w.db(quiet), -20.0, 0.01));
}

#[test]
fn a_fader_that_was_moved_behind_our_back_does_not_jump() {
    let mut w = Window::new();
    let [loud, _] = sounds(&w);
    w.bind(7, Value::Track(1), How::Knob);
    w.knob(7, 104);
    w.knob(7, 100);
    let was = w.db(loud);
    assert!(was < -0.5);
    w.pause();
    w.focused = false;
    w.frame(vec![]);
    w.knob(7, 20);
    w.focused = true;
    w.frame(vec![]);
    w.knob(7, 21);
    assert_eq!(w.db(loud), was);
}

#[test]
fn a_worn_fader_changes_nothing_by_itself() {
    let mut w = Window::new();
    let [loud, _] = sounds(&w);
    w.bind(7, Value::Track(1), How::Knob);
    w.knob(7, 104);
    w.knob(7, 100);
    w.pause();
    let (was, steps) = (w.db(loud), w.steps());
    for at in [101, 100, 99, 101, 100] {
        w.knob(7, at);
        w.pause();
    }
    assert_eq!((w.db(loud), w.steps()), (was, steps));
    w.knob(7, 98);
    assert!(w.db(loud) < was);
}

#[test]
fn what_is_typed_and_what_is_turned_are_two_steps() {
    let mut w = Window::new();
    w.bind(1, Value::Master, How::Endless);
    w.typing = true;
    (0..3).for_each(|_| w.frame(vec![]));
    w.ed.edit().tracks[0].name = "typed".into();
    w.frame(vec![]);
    assert_eq!(w.steps(), 0);
    w.knob(1, 127);
    w.knob(1, 127);
    assert_eq!(w.steps(), 1);
    w.pause();
    assert_eq!(w.steps(), 2);
}

#[test]
fn undo_in_the_middle_of_a_turn_takes_all_of_it_back() {
    let mut w = Window::new();
    let [loud, _] = sounds(&w);
    w.bind(1, Value::Track(1), How::Endless);
    // 1 to the right, 127 to the left
    (0..10).for_each(|_| w.knob(1, 127));
    assert!(close(w.db(loud), fader_level(fader_place(0.0) - 0.1), 0.1), "{}", w.db(loud));
    w.press(PAD, "pad east");
    assert_eq!((w.db(loud), w.steps()), (0.0, 0));
    w.press(PAD, "pad select");
    assert!(w.db(loud) < -4.0 && w.steps() == 1);
    // another knob is another step
    w.bind(2, Value::Master, How::Endless);
    w.knob(1, 127);
    w.knob(2, 127);
    w.knob(2, 127);
    assert_eq!(w.steps(), 2);
    // and so is what the mouse does next
    let at = pos2(10.0, 500.0);
    w.frame(vec![
        Event::PointerMoved(at),
        Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Default::default() },
    ]);
    assert!(w.steps() == 3 && !w.ed.devices.turning());
    w.knob(2, 127);
    let master = w.ed.p.master.volume;
    assert_eq!(w.ed.p.master.volume, master);
}

#[test]
fn midi_devices_are_left_to_others_until_somebody_wants_them() {
    let mut w = Window::new();
    assert!(!wants_midi(&w.ed), "nobody has set anything");
    crate::ui::settings::go(&mut w.ed, Section::Devices, "");
    assert!(wants_midi(&w.ed));
    w.ed.show_settings = false;
    assert!(!wants_midi(&w.ed));
    let pad = device(PAD, Kind::Pad, "Xbox");
    set(&mut w.ed.settings.controls, &pad, Bind::new(&pad, "pad south", None, How::Button));
    assert!(!wants_midi(&w.ed));
    w.bind(7, Value::Master, How::Knob);
    assert!(wants_midi(&w.ed));
    w.ed.settings.devices = false;
    assert!(!wants_midi(&w.ed));
}

#[test]
fn a_gamepad_works_without_any_settings() {
    let mut w = Window::new();
    (0..3).for_each(|_| w.press(PAD, "pad right"));
    assert_eq!(w.ed.head(), 3);
    w.press(PAD, "pad left");
    assert_eq!(w.ed.head(), 2);
    w.press(PAD, "pad west");
    assert_eq!((w.clips(), w.steps()), (6, 1));
    w.press(PAD, "pad east");
    assert_eq!((w.clips(), w.steps()), (5, 0));
    w.press(PAD, "pad south");
    assert_eq!(w.ed.rate, 1.0);
    w.press(PAD, "pad south");
    assert_eq!(w.ed.rate, 0.0);
    w.ed.seek(FPS);
    w.press(PAD, "pad r2");
    assert_eq!(w.ed.head(), 2 * FPS);
}

#[test]
fn a_button_that_is_held_goes_on_and_some_do_not() {
    let mut w = Window::new();
    w.did(PAD, "pad right", Move::Down);
    w.frame(vec![]);
    assert_eq!(w.ed.head(), 1);
    std::thread::sleep(FIRST);
    w.frame(vec![]);
    std::thread::sleep(AGAIN);
    w.frame(vec![]);
    assert_eq!(w.ed.head(), 3);
    w.did(PAD, "pad right", Move::Up);
    std::thread::sleep(FIRST);
    w.frame(vec![]);
    assert_eq!(w.ed.head(), 3);
    w.did(PAD, "pad west", Move::Down);
    std::thread::sleep(FIRST);
    w.frame(vec![]);
    assert_eq!(w.clips(), 6);
    // pulled out while it is held
    w.did(PAD, "pad right", Move::Down);
    w.ed.devices.said.push(News::Gone(PAD));
    w.frame(vec![]);
    std::thread::sleep(FIRST);
    w.frame(vec![]);
    assert_eq!(w.ed.head(), 4);
}

#[test]
fn nothing_is_cut_behind_a_question_or_while_somebody_writes() {
    let mut w = Window::new();
    w.ed.seek(10);
    let clips = |w: &mut Window| {
        w.frame(vec![]);
        w.frame(vec![]);
        w.press(PAD, "pad west");
        let n = w.clips();
        w.press(PAD, "pad right");
        let head = w.ed.head();
        w.ed.seek(10);
        (n, head)
    };
    // a pedal may play while somebody writes, but not behind a question
    w.typing = true;
    assert_eq!(clips(&mut w), (5, 11));
    (w.typing, w.open) = (false, true);
    w.ed.ctx.memory_mut(|m| m.stop_text_input());
    assert_eq!(clips(&mut w), (5, 11));
    (w.open, w.modal) = (false, true);
    assert_eq!(clips(&mut w), (5, 10));
    w.modal = false;
    w.ed.show_settings = true;
    assert_eq!(clips(&mut w), (5, 10));
    w.ed.show_settings = false;
    w.focused = false;
    assert_eq!(clips(&mut w), (5, 10));
    w.focused = true;
    assert_eq!(clips(&mut w), (6, 11));
}

#[test]
fn a_stick_runs_and_a_worn_one_does_not_creep() {
    let mut w = Window::new();
    w.ed.scale = 4.0;
    // pushed to its end since it came: nobody knows whether anybody does that
    w.did(PAD, "pad lx", Move::Push(0.9));
    (0..5).for_each(|_| w.frame(vec![]));
    assert_eq!(w.ed.head(), 0);
    w.did(PAD, "pad lx", Move::Push(0.1));
    (0..5).for_each(|_| w.frame(vec![]));
    assert_eq!(w.ed.head(), 0);
    w.did(PAD, "pad lx", Move::Push(0.3));
    (0..19).for_each(|_| w.frame(vec![]));
    let slow = w.ed.head();
    assert!((3..8).contains(&slow), "a second hardly pushed is {slow} frames");
    w.did(PAD, "pad lx", Move::Push(1.0));
    (0..10).for_each(|_| w.frame(vec![]));
    let quick = w.ed.head() - slow;
    assert!((90..200).contains(&quick), "half a second pushed to its end is {quick} frames");
    w.did(PAD, "pad lx", Move::Push(0.0));
    let rests = w.ed.head();
    (0..5).for_each(|_| w.frame(vec![]));
    assert_eq!(w.ed.head(), rests);
    // not further than the video
    w.did(PAD, "pad lx", Move::Push(1.0));
    (0..60).for_each(|_| w.frame(vec![]));
    assert_eq!(w.ed.head(), w.ed.p.length());
    w.ed.devices.said.push(News::Gone(PAD));
    w.frame(vec![]);
    assert!(w.ed.devices.sticks.is_empty());
}

#[test]
fn the_wheel_steps_and_its_ring_plays() {
    let mut w = Window::new();
    w.did(WHEEL, "wheel jog", Move::Turn(5.0));
    w.did(WHEEL, "wheel jog", Move::Turn(-2.0));
    assert_eq!(w.ed.head(), 3);
    for (at, rate) in [(4, 1.0), (5, 2.0), (7, 8.0), (-4, -1.0), (0, 0.0)] {
        w.ed.seek(5 * FPS);
        w.did(WHEEL, "wheel ring", Move::Push(at as f32 / 7.0));
        assert_eq!(w.ed.rate, rate, "{at}");
    }
    // the first places are slower than playing: a quarter for a second
    w.ed.seek(FPS);
    w.did(WHEEL, "wheel ring", Move::Push(2.0 / 7.0));
    (0..19).for_each(|_| w.frame(vec![]));
    let went = w.ed.head() - FPS;
    assert!((6..=8).contains(&went) && w.ed.rate == 0.0, "{went}");
    // pulled out while it plays
    w.did(WHEEL, "wheel ring", Move::Push(4.0 / 7.0));
    assert_eq!(w.ed.rate, 1.0);
    w.ed.devices.said.push(News::Gone(WHEEL));
    w.frame(vec![]);
    assert_eq!(w.ed.rate, 0.0);
}

#[test]
fn two_gamepads_of_steam_are_one() {
    let mut w = Window::new();
    w.ed.devices.said.extend([
        News::Came(device(9, Kind::Pad, "Microsoft X-Box 360 pad")),
        News::Did(PAD, "pad south".into(), Move::Down),
        News::Did(9, "pad south".into(), Move::Down),
    ]);
    w.frame(vec![]);
    assert_eq!(w.ed.rate, 1.0);
}

#[test]
fn a_knob_turns_the_value_that_was_chosen() {
    let mut w = Window::new();
    w.bind(1, Value::Chosen, How::Endless);
    w.bind(2, Value::Chosen, How::Knob);
    w.knob(1, 1);
    let why = w.ed.devices.turn.as_ref().unwrap().shown.as_ref().unwrap();
    assert!(why.at.is_none() && !why.text.is_empty(), "it does nothing and does not say why");
    let ids: Vec<Id> = w.ed.p.tracks[0].clips.iter().map(|c| c.id).collect();
    w.ed.sel = [ids[0]].into();
    let sel = crate::ui::inspector::chosen(&w.ed);
    w.ed.devices.choose(&sel, Param::Opacity.into());
    let opacity = |w: &Window, i: usize| w.ed.p.clip(ids[i]).unwrap().get(Param::Opacity, 0.0);
    (0..20).for_each(|_| w.knob(1, 127));
    assert!(close(opacity(&w, 0), 0.8, 0.001), "{}", opacity(&w, 0));
    // the same value of another clip
    w.ed.sel = [ids[1]].into();
    (0..10).for_each(|_| w.knob(1, 127));
    assert!(close(opacity(&w, 1), 0.9, 0.001) && close(opacity(&w, 0), 0.8, 0.001));
    w.pause();
    assert_eq!(w.steps(), 2);
    // with the other knob, from below
    w.knob(2, 0);
    w.knob(2, 64);
    assert!(close(opacity(&w, 1), 0.9, 0.001));
    w.knob(2, 127);
    w.knob(2, 64);
    assert!(close(opacity(&w, 1), 64.0 / 127.0, 0.001), "{}", opacity(&w, 1));
    // another project has other clips
    w.ed.replace_project(Project::default(), None);
    w.knob(1, 1);
    assert!(w.ed.devices.chosen.is_none() && w.steps() == 0);
}

#[test]
fn what_was_moved_is_told_from_its_numbers() {
    let of = |n: &[u8]| classify("cc 1 1", &n.iter().map(|n| *n as f32 / 127.0).collect::<Vec<_>>());
    for (n, how) in [
        (&[127][..], Some(How::Button)),
        (&[127, 0], Some(How::Button)),
        (&[127, 0, 127, 0], Some(How::Button)),
        (&[1, 1, 1], Some(How::Endless)),
        (&[1, 1, 127, 1], Some(How::Endless)),
        (&[1, 3, 5, 3, 3, 1], Some(How::Endless)),
        (&[65, 65, 65], Some(How::Endless64)),
        (&[65, 66, 66, 63], Some(How::Endless64)),
        (&[1, 2, 3, 4, 5], Some(How::Knob)),
        (&[60, 61, 62, 63, 64, 65], Some(How::Knob)),
        (&[120, 121, 122, 127], Some(How::Knob)),
        (&[10, 40, 90], Some(How::Knob)),
        (&[64], None),
        (&[1, 1], None),
        (&[0], None),
    ] {
        assert_eq!(of(n), how, "{n:?}");
    }
    assert_eq!(classify("bend 1", &[0.6, 0.9, 0.7, 0.50003]), Some(How::Stick));
    assert_eq!(classify("bend 1", &[0.6, 0.9]), Some(How::Knob));
    let steps = |how: How, n: u8| how.steps(n as f32 / 127.0);
    assert_eq!([1, 3, 127, 125, 65, 67, 0, 64].map(|n| steps(How::Endless, n)), [1.0, 3.0, -1.0, -3.0, -1.0, -3.0, 0.0, 0.0]);
    assert_eq!([65, 63, 64].map(|n| steps(How::Endless64, n)), [1.0, -1.0, 0.0]);
}

#[test]
fn learning_ends_with_the_right_thing() {
    let begin = Instant::now();
    let later = begin + Duration::from_secs(1);
    let mut l = Learning::new(Does::Act(Action::Split));
    assert_eq!(l.hear(1, "pad lx", Move::Push(0.9), begin), None);
    assert!(l.hint.is_some());
    assert_eq!(l.hear(1, "pad west", Move::Down, begin), Some((1, "pad west".into(), How::Button)));
    // a knob for a command, then a button that sends the same kind of message
    let mut l = Learning::new(Does::Act(Action::Split));
    for n in [10, 40, 90] {
        assert_eq!(l.hear(2, "cc 1 5", Move::At(n as f32 / 127.0), begin), None);
    }
    assert_eq!(l.rest(begin), None, "it may still be moving");
    assert_eq!((l.rest(later), l.hint.is_some()), (None, true));
    l.hear(2, "cc 1 41", Move::At(1.0), begin);
    assert_eq!(l.rest(later), Some((2, "cc 1 41".into(), How::Button)));
    // the one that moved most
    let mut l = Learning::new(Does::Turn(Value::Master));
    assert_eq!(l.hear(2, "note 1 104", Move::Down, begin), None);
    l.hear(2, "cc 1 9", Move::At(0.3), begin);
    (20..60).for_each(|n| _ = l.hear(2, "cc 1 8", Move::At(n as f32 / 127.0), begin));
    assert_eq!(l.rest(later), Some((2, "cc 1 8".into(), How::Knob)));
}

#[test]
fn learning_in_the_window_sets_it_and_says_what_it_was() {
    let mut w = Window::new();
    let pass = w.ed.ctx.cumulative_pass_nr();
    w.ed.devices.learning = Some((Learning::new(Does::Act(Action::Split)), pass));
    w.did(PAD, "pad south", Move::Down);
    assert!(!w.ed.devices.learns() && w.ed.rate == 0.0 && w.clips() == 5, "it did something while it was learnt");
    assert!(w.ed.toasts.last().unwrap().0.contains(Action::Play.name()), "{:?}", w.ed.toasts);
    w.did(PAD, "pad south", Move::Up);
    w.ed.seek(10);
    w.press(PAD, "pad south");
    assert_eq!((w.clips(), w.ed.rate), (6, 0.0));
    // the page was left
    w.ed.devices.learning = Some((Learning::new(Does::Act(Action::Play)), 0));
    (0..6).for_each(|_| w.frame(vec![]));
    assert!(!w.ed.devices.learns());
}

#[test]
fn ones_own_go_before_those_from_the_start() {
    let (pad, midi) = (device(1, Kind::Pad, "x"), device(2, Kind::Midi, "nanoKONTROL2 SLIDER/KNOB"));
    let does = |own: &[Bind], d: &Device, c: &str| find(own, d, c).and_then(|b| b.does);
    let split = Some(Does::Act(Action::Split));
    let mut own = vec![];
    assert_eq!(does(&own, &pad, "pad south"), Some(Does::Act(Action::Play)));
    assert_eq!(does(&own, &midi, "pad south"), None);
    assert_eq!(set(&mut own, &pad, Bind::new(&pad, "pad south", split, How::Button)), Some(Does::Act(Action::Play)));
    assert_eq!(does(&own, &pad, "pad south"), split);
    let b = own[0].clone();
    remove(&mut own, &b);
    assert_eq!(does(&own, &pad, "pad south"), None, "what it did from the start came back");
    assert!(!all(&own, &[&pad]).iter().any(|b| b.control == "pad south") && all(&own, &[]).is_empty());
    // the same device is called something longer on another system, and another device something else
    own = vec![Bind { device: "nanoKONTROL2".into(), ..Bind::new(&midi, "cc 1 7", split, How::Button) }];
    assert_eq!(does(&own, &midi, "cc 1 7"), split);
    assert_eq!(does(&own, &device(3, Kind::Midi, "X-Touch"), "cc 1 7"), None);
    let mut seen = std::collections::BTreeSet::new();
    assert!(FROM_THE_START.iter().all(|d| seen.insert(d.0)));
}

#[test]
fn assignments_are_read_one_by_one() {
    let file = r#"{"devices": false, "controls": [
        {"device": "K", "control": "cc 1 7", "does": {"Turn": {"Track": 3}}, "how": "Knob", "speed": 1e9},
        {"control": "pad south", "does": {"Act": "Fly"}},
        {"control": "pad south", "does": null}, {"control": ""}, 5, {"control": "a\nb", "does": null}]}"#;
    let s: Settings = serde_json::from_str(file).unwrap();
    assert!(!s.devices);
    let one = Bind {
        device: "K".into(),
        control: "cc 1 7".into(),
        does: Some(Does::Turn(Value::Track(3))),
        how: How::Knob,
        back: false,
        speed: 10.0,
    };
    let off = Bind { device: String::new(), control: "pad south".into(), does: None, how: How::Button, back: false, speed: 1.0 };
    assert_eq!(s.controls, [one, off]);
    let again: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(again.controls, s.controls);
}

/// Whatever comes, in any order: no panic, and a project that can be saved.
#[test]
fn any_news_is_survived() {
    let mut w = Window::new();
    let mut seed = 11u64;
    let mut dice = |n: u64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) % n
    };
    let values: Vec<Value> = Value::all().chain([Value::Track(0), Value::Track(255)]).collect();
    let hows = [How::Button, How::Knob, How::Endless, How::Endless64, How::Stick];
    for n in 0..30 {
        let v = values[dice(values.len() as u64) as usize];
        w.bind(n, v, hows[dice(5) as usize]);
        w.ed.settings.controls.last_mut().unwrap().speed = [0.1, 1.0, 10.0][dice(3) as usize];
    }
    for _ in 0..600 {
        let id = dice(5);
        let control = match dice(3) {
            0 => FROM_THE_START[dice(FROM_THE_START.len() as u64) as usize].0.to_string(),
            _ => format!("cc 1 {}", dice(32)),
        };
        let x = [0.0, 1.0, -1.0, 0.5, 1e30, f32::MIN][dice(6) as usize];
        let what =
            [Move::Down, Move::Up, Move::At(dice(128) as f32 / 127.0), Move::Push(x.clamp(-1.0, 1.0)), Move::Turn(x.clamp(-128.0, 128.0))];
        let news = match dice(40) {
            0 => News::Gone(id),
            1 => News::Came(Device { trouble: Some(Trouble::Taken), ..device(id, Kind::Midi, "nanoKONTROL2") }),
            2 => News::Came(device(id, Kind::Pad, "")),
            3 => News::Lost,
            _ => News::Did(id, control, what[dice(5) as usize]),
        };
        w.ed.devices.said.push(news);
        if dice(3) == 0 {
            w.ed.sel = w.ed.p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).filter(|id| id % 2 == 0).collect();
            w.frame(vec![]);
        }
    }
    w.pause();
    (*w.ed.p).clone().as_saved().unwrap();
}
