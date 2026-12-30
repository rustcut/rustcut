//! The window with the settings of one effect, whether it is on a track, a group or a clip.
use super::effects::{LOWERED, change, same};
use super::{Open, audible, learning, pictures};
use crate::audio::Whose;
use crate::model::*;
use crate::ui::widgets::{choice, dropdown, fold, icons, math, slider, under, window as window_frame};
use crate::ui::{Editor, defaults, theme};
use eframe::egui::{self, Context, Grid, Rect, RichText, Sense, Slider, SliderClamping, Ui, vec2};

/// Drawn by the program and not by the mixer, a clip has effects while no mixer is open.
pub fn window(ed: &mut Editor, ctx: &Context) {
    learning::follow(ed);
    let p = ed.p.clone();
    let there = |t: usize| p.strip(t).filter(|tr| t >= p.tracks.len() || audible(&p, tr));
    let title = match ed.mixer.open {
        Some(Open::Effect(w, i)) => title(&p, w, i),
        Some(Open::Duck(t)) => there(t).map(|tr| format!("{}: {}", t!(LOWERED), crate::lang::given(&tr.name))),
        None => None,
    };
    let (Some(title), Some(what)) = (title, ed.mixer.open) else {
        ed.mixer.open = None;
        ed.player.meters().watch(None);
        return;
    };
    let watch = if let Open::Effect(w, i) = what { Some((w, i)) } else { None };
    ed.player.meters().watch(watch);
    let dt = ctx.input(|i| i.stable_dt).min(0.1);
    let now = ed.p.fps.sample(ed.head());
    let r = if ed.rate != 0.0 { ed.player.meters().read(0, now - SR / 30, now) } else { Default::default() };
    if ed.mixer.watched.follow(r, 2, dt) {
        ctx.request_repaint();
    }
    let mut open = true;
    // another effect may open somewhere else
    let id = match what {
        Open::Effect(Whose::Clip(_), _) => "effect of a clip",
        _ => "mixer settings",
    };
    let at = Some(ed.mixer.at).filter(|at| *at != egui::Pos2::ZERO); // from the search, before any list was drawn
    window_frame(ctx, &title, id, &mut open, 360.0, at, |ui| match what {
        Open::Effect(w, i) => settings(ed, ui, w, i),
        Open::Duck(t) => duck(ed, ui, t),
    });
    if !open {
        ed.mixer.open = None;
    }
}

pub fn title(p: &Project, whose: Whose, i: usize) -> Option<String> {
    let there = |t: usize| p.strip(t).filter(|tr| t >= p.tracks.len() || audible(p, tr));
    let of: String = match whose {
        Whose::Strip(t) => crate::lang::given(&there(t)?.name).into(),
        Whose::Clip(id) => p.media_of(p.clip(id)?).map_or(t!("clip").into(), |m| m.shown().into()),
    };
    Some(format!("{}: {of}", t!(whose.effects(p)?.get(i)?.fx.name())))
}

/// What somebody has done in the own window of a plugin, as one step back.
pub fn by_window(ed: &mut Editor, (whose, i): (Whose, usize), turned: &[(&'static Value, f32)], state: Option<PluginState>) {
    let head = ed.head();
    for w in same(ed, whose) {
        let t = moment(&ed.p, w, head);
        let Some(e) = w.effects_mut(ed.edit()).and_then(|l| l.get_mut(i)) else { continue };
        turned.iter().for_each(|(of, v)| _ = e.turn(of, *v, t));
        if state.is_some() {
            e.state.clone_from(&state);
        }
    }
}

/// frame of the lines of an effect that is under the playhead
pub fn moment(p: &Project, whose: Whose, head: i64) -> i64 {
    let t = head - origin(p, whose);
    if let Whose::Clip(id) = whose { t.clamp(0, p.clip(id).map_or(1, |c| c.len) - 1) } else { t }
}

/// frame the lines of an effect count from
fn origin(p: &Project, whose: Whose) -> i64 {
    if let Whose::Clip(id) = whose { p.clip(id).map_or(0, |c| c.start) } else { 0 }
}

fn settings(ed: &mut Editor, ui: &mut Ui, whose: Whose, i: usize) {
    let p = ed.p.clone();
    let Some(e) = whose.effects(&p).and_then(|l| l.get(i)) else { return };
    let t = moment(&p, whose, ed.head());
    let mut fx = e.at(t as f64);
    if let Whose::Strip(s) = whose {
        // what is being recorded is not in the project yet
        for (k, knob) in fx.knobs().into_iter().enumerate() {
            *knob.v = ed.strip_value(s, Lane::Fx(i, k as u8));
        }
    }
    let was = fx;
    let mut off = e.off;
    let fresh = if matches!(fx, Fx::Plugin(_)) { fx } else { ed.settings.defaults().sound(fx.name()).unwrap_or(fx) };
    ui.horizontal(|ui| {
        let mut on = !off;
        ui.checkbox(&mut on, t!("On"));
        off = !on;
        let ready = fx.presets();
        if e.plugin().is_none() {
            let name = ready.iter().find(|(_, p)| *p == fx).map_or(t!("Ready-made"), |p| t!(p.0));
            dropdown("presets", 150.0, name).show_ui(ui, |ui| {
                for (name, new) in ready {
                    if ui.selectable_label(new == fx, t!(name)).clicked() {
                        fx = new;
                    }
                }
                ui.separator();
                if defaults::menu(ed, ui, &defaults::key("sound", fx.name())) {
                    ed.keep_default(|d| d.keep_sound(fx));
                }
            });
        }
        let reset = ui.button(t!("Reset")).clicked();
        if reset && e.plugin().is_some() {
            change(ed, whose, |l| (l[i].turned, l[i].lines) = Default::default());
        } else if reset {
            let learned = fx;
            fx = fresh;
            fx.learn_from(&learned);
        }
        if e.plugin().is_some() && ui.button(t!("Open its window")).clicked() {
            crate::ui::plugins::open_window(ed, (whose, i), true);
        }
    });
    ui.weak(t!(fx.hint()));
    crate::ui::plugins::trouble(ed, ui, e);
    if let Some((names, now)) = fx.sorts() {
        let rect = ui.allocate_exact_size(vec2(360.0, theme::ROW), Sense::hover()).0;
        let items: Vec<_> = names.iter().enumerate().map(|(k, n)| (*n, "", k == now)).collect();
        if let Some(k) = choice(ui, rect, &items) {
            fx.set_sort(k);
        }
    }
    if matches!(fx, Fx::Noise(_) | Fx::Isolate(_)) {
        two_ways(ui, &mut fx);
    }
    let (level, cut) = (ed.mixer.watched.level, ed.mixer.watched.cut);
    let keys = Keys { whose, i, t, e: e.clone() };
    match &mut fx {
        Fx::Eq(eq) => {
            pictures::equaliser(ui, eq, &mut ed.mixer.band);
            let b = ed.mixer.band;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for (k, name) in Eq::NAMES.iter().enumerate() {
                    let color = if eq.bands[k].on || k == b { theme::TEXT } else { theme::DIM };
                    if ui.selectable_label(k == b, RichText::new(t!(name)).color(color)).clicked() {
                        ed.mixer.band = k;
                    }
                }
            });
            ui.checkbox(&mut eq.bands[b].on, t!("Use this band"));
            knobs(ed, ui, eq.band_knobs(b), Some(&keys));
        }
        Fx::Enhance(x) => {
            enhance(ed, ui, x, &keys);
            if ui
                .button(t!("Take it apart"))
                .on_hover_text(t!("Replaces it with the effects it is made of, so you can change each of them"))
                .clicked()
            {
                let parts: Vec<Effect> = x.chain().into_iter().map(Effect::new).collect();
                change(ed, whose, |l| drop(l.splice(i..=i, parts.clone())));
                ed.mixer.open = None;
                return;
            }
        }
        Fx::Aged(x) => {
            pictures::tape(ui, x, ed.p.fps.sample(ed.head()));
            let mut all = x.knobs();
            let each = all.split_off(1);
            knobs(ed, ui, all, Some(&keys));
            fold(ui, "More", "tape", |ui| knobs(ed, ui, each, Some(&keys)));
        }
        Fx::Plugin(_) => turned(ed, ui, &keys),
        fx => {
            pictures::show(ed, ui, whose, fx, (level, cut));
            if matches!(fx, Fx::Noise(_) | Fx::Hum(_) | Fx::Declip(_)) {
                listen(ed, ui, fx, &keys);
            }
            let crush = matches!(fx, Fx::Distortion(d) if d.kind == Dirt::Crush);
            let pitch = !matches!(fx, Fx::Voice(v) if v.kind != Speech::Natural);
            let list = fx.knobs().into_iter().filter(|k| crush || !["bits", "rate"].contains(&k.key) || k.unit == " Hz" && k.max < 21.0);
            knobs(ed, ui, list.filter(|k| pitch || k.key != "pitch").collect(), Some(&keys));
        }
    }
    if off != e.off {
        change(ed, whose, |l| l[i].off = off);
    }
    if fx != was {
        apply(ed, whose, i, t, was, fx);
    }
}

/// The two ways to take out noise side by side: when to take which, what stays and what goes.
fn two_ways(ui: &mut Ui, fx: &mut Fx) {
    let isolates = matches!(fx, Fx::Isolate(_));
    let area = ui.allocate_exact_size(vec2(360.0, 56.0), Sense::hover()).0;
    let wide = (area.width() - 4.0) / 2.0;
    for (k, name) in [t!("A steady noise"), t!("A voice with clatter around it")].into_iter().enumerate() {
        let rect = Rect::from_min_size(area.min + vec2((wide + 4.0) * k as f32, 0.0), vec2(wide, area.height()));
        let (voice, on) = (k == 1, isolates == (k == 1));
        let r = ui.interact(rect, ui.scope_id().with(("way", k)), Sense::click());
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
        let color = under(ui.painter(), rect, &r, on, theme::RAISED);
        let signs =
            [(icons::USER_SOUND, true), (icons::MUSIC_NOTES, !voice), (icons::KEYBOARD, !voice), (icons::CAR, !voice), (icons::FAN, false)];
        for (i, (sign, stays)) in signs.into_iter().enumerate() {
            let at = rect.center_top() + vec2((i as f32 - 2.0) * 30.0, 19.0);
            icons::paint(ui.painter(), at, sign, 20.0, if stays { color } else { theme::DIM }, false);
            if !stays {
                ui.painter().line_segment([at + vec2(-10.0, 9.0), at + vec2(10.0, -9.0)], egui::Stroke::new(1.5, theme::BAD));
            }
        }
        ui.painter().text(rect.center_bottom() - vec2(0.0, 5.0), egui::Align2::CENTER_BOTTOM, name, theme::SMALL, color);
        if r.clicked() && !on {
            *fx = if voice { Fx::Isolate(Isolate::default()) } else { Fx::Noise(Noise::default()) };
        }
    }
}

/// what was changed goes into the project, into a line, or is recorded
fn apply(ed: &mut Editor, whose: Whose, i: usize, t: i64, mut was: Fx, mut new: Fx) {
    if let Whose::Strip(s) = whose
        && ed.rate > 0.0
        && ed.record_mode(s) != Record::Off
        && new.name() == was.name()
    {
        let old: Vec<f32> = was.knobs().iter().map(|k| *k.v).collect();
        for (k, (knob, old)) in new.knobs().into_iter().zip(old).enumerate() {
            if *knob.v != old {
                ed.set_strip(s, Lane::Fx(i, k as u8), *knob.v);
            }
        }
        return;
    }
    let base = origin(&ed.p, whose);
    for w in same(ed, whose) {
        let t = t + base - origin(&ed.p, w);
        if let Some(e) = w.effects_mut(ed.edit()).and_then(|l| l.get_mut(i)) {
            e.take(new, t);
        }
    }
}

/// whose lines the buttons next to the numbers change
struct Keys {
    whose: Whose,
    i: usize,
    t: i64,
    e: Effect,
}

/// A slider with a number for each and the button for keys. A double click on the name takes it back.
fn knobs(ed: &mut Editor, ui: &mut Ui, list: Vec<Knob>, keys: Option<&Keys>) {
    Grid::new("knobs").num_columns(3).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
        ui.spacing_mut().slider_width = 160.0;
        for k in list {
            let of = k.of;
            let name = ui
                .add(egui::Label::new(RichText::new(t!(of.name)).weak()).sense(Sense::click()))
                .on_hover_text(t!("Double click: back to the start value"));
            if name.double_clicked() {
                *k.v = of.default[0];
            }
            let s = Slider::new(k.v, of.min..=of.max)
                .logarithmic(of.scale == Scale::Log)
                .clamping(SliderClamping::Always)
                .update_while_editing(false);
            let s = if of.unit == "%" {
                s.custom_formatter(|v, _| format!("{:.0} %", v * 100.0)).custom_parser(|s| math(s).map(|v| v / 100.0))
            } else {
                s.suffix(t!(of.unit)).custom_parser(math).max_decimals(if of.max > 1000.0 { 0 } else { 1 + (of.max <= 10.0) as usize })
            };
            let r = slider(ui, s);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, t!(of.name)));
            if let Some(keys) = keys {
                key(ed, ui, keys, of);
            }
            ui.end_row();
        }
    });
}

/// so many values of a plugin are shown at once, the others are found by their names
const AT_ONCE: usize = 24;

/// The values of a plugin: all when there are few, otherwise those that were turned, and what somebody looks for.
fn turned(ed: &mut Editor, ui: &mut Ui, keys: &Keys) {
    let list = crate::ui::plugins::list(ed, &keys.e);
    let id = ui.scope_id().with("find a value");
    let mut find: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    // Those that were turned come first, but not before the mouse is up: the one under it must not jump away.
    let top = id.with((keys.whose, keys.i));
    let mut turned: Vec<&'static str> = keys.e.turned.iter().map(|t| t.of.key).collect();
    if ui.input(|i| i.pointer.any_down()) {
        turned = ui.data(|d| d.get_temp(top)).unwrap_or(turned);
    }
    ui.data_mut(|d| d.insert_temp(top, turned.clone()));
    let is_turned = |of: &Value| turned.contains(&of.key);
    let mut rows: Vec<(&'static Value, f32, String)> = match &list {
        Some(l) if l.len() <= AT_ONCE => l.iter().map(|p| (p.of, p.now, p.part.clone())).collect(),
        _ => vec![],
    };
    if rows.is_empty() {
        rows.extend(keys.e.turned.iter().filter(|t| is_turned(t.of)).map(|t| (t.of, t.v, String::new())));
        if let Some(l) = &list {
            ui.add_sized([360.0, theme::ROW], egui::TextEdit::singleline(&mut find).hint_text(tf!("Search {} values", l.len())));
            ui.data_mut(|d| d.insert_temp(id, find.clone()));
            let words = crate::lang::low(&find);
            let fits = |p: &&crate::plugins::Param| {
                let name = crate::lang::low(&format!("{} {}", p.part, p.of.name));
                words.split_whitespace().all(|w| name.contains(w)) && !is_turned(p.of)
            };
            rows.extend(l.iter().filter(fits).take(AT_ONCE.saturating_sub(rows.len()).max(4)).map(|p| (p.of, p.now, p.part.clone())));
        }
    }
    let now = keys.e.turned_at(keys.t as f64);
    let mut set = None;
    let draw = |ui: &mut Ui| {
        ui.spacing_mut().slider_width = 130.0;
        for (of, start, part) in rows {
            let place = keys.e.turned.iter().position(|t| t.of.key == of.key);
            let mut v = match (keys.whose, place) {
                (Whose::Strip(s), Some(k)) => ed.strip_value(s, Lane::Fx(keys.i, k as u8)),
                (_, Some(k)) => now[k].1,
                _ => start,
            };
            let was = v;
            // the names are those of the plugin, in its own language
            let name = egui::Label::new(RichText::new(of.name).weak()).sense(Sense::click()).truncate();
            let hint = if part.is_empty() { of.name.to_string() } else { format!("{part}/{}", of.name) };
            let left = egui::Layout::left_to_right(egui::Align::Center);
            let name = ui.allocate_ui_with_layout(vec2(110.0, 18.0), left, |ui| {
                ui.set_width(110.0);
                ui.add(name)
            });
            let name = name.inner.on_hover_text(hint).on_hover_text(t!("Double click: back to the start value"));
            let words = crate::ui::plugins::words(ed, of, v);
            let s = Slider::new(&mut v, of.min..=of.max).clamping(SliderClamping::Always).update_while_editing(false).custom_parser(math);
            let s = if of.step > 0.0 { s.step_by(of.step as f64) } else { s };
            // while somebody drags it the text for this value is still on its way
            let s = s.custom_formatter(move |n, _| words.clone().unwrap_or_else(|| format!("{n:.2}")));
            // one of its own, or a line that appears above makes another slider of it while somebody drags
            let own = egui::UiBuilder::new().scope_id(top.with(of.key));
            let r = ui.scope_builder(own, |ui| slider(ui, s)).inner;
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, of.name));
            if name.double_clicked() {
                v = of.default[0];
            }
            if place.is_some() {
                key(ed, ui, keys, of);
            } else {
                ui.allocate_space(vec2(18.0, 18.0));
            }
            if v != was {
                set = Some((of, place, v));
            }
            ui.end_row();
        }
    };
    egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| Grid::new("values").num_columns(3).spacing(vec2(8.0, 6.0)).show(ui, draw));
    let Some((of, place, v)) = set else { return };
    if let (Whose::Strip(s), Some(k)) = (keys.whose, place) {
        return ed.set_strip(s, Lane::Fx(keys.i, k as u8), v);
    }
    let base = origin(&ed.p, keys.whose);
    let mut room = true;
    for w in same(ed, keys.whose) {
        let t = keys.t + base - origin(&ed.p, w);
        if let Some(e) = w.effects_mut(ed.edit()).and_then(|l| l.get_mut(keys.i)) {
            room &= e.turn(of, v, t);
        }
    }
    if !room {
        ed.say("You can change up to 255 values of a plugin here");
    }
}

/// add or remove a key at the playhead
fn key(ed: &mut Editor, ui: &mut Ui, k: &Keys, of: &'static Value) {
    let line = k.e.lines.get(of.key).filter(|a| !a.keys.is_empty());
    let on = line.is_some_and(|a| a.keys.iter().any(|x| x.t == k.t));
    let (id, rect) = ui.allocate_space(vec2(18.0, 18.0));
    let r = ui.interact(rect, id, Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, tf!("Key for {}", t!(of.name))));
    let color = if line.is_some() {
        theme::KEY
    } else if r.hovered() {
        theme::TEXT
    } else {
        theme::ON
    };
    icons::paint(ui.painter(), rect.center(), icons::DIAMOND, 14.0, color, on);
    let set = |e: &mut Effect, f: &dyn Fn(&mut Anim)| {
        if let Some(a) = e.line(of.key) {
            f(a);
            let (none, v) = (a.keys.is_empty(), a.v);
            // without keys it is a plain number again
            if none {
                e.set_plain(of.key, v);
            }
        }
    };
    let toggle = |a: &mut Anim| {
        let v = a.at(k.t as f64);
        if on {
            a.keys.retain(|x| x.t != k.t)
        } else {
            a.key(k.t, v)
        }
        a.v = v;
    };
    let clear = |a: &mut Anim| (a.v, a.keys) = (a.at(k.t as f64), vec![]);
    let mut do_it = |f: &dyn Fn(&mut Anim)| match k.whose {
        Whose::Clip(id) => {
            let p = ed.edit();
            let Some(c) = p.clip_mut(id) else { return };
            if let Some(a) = c.anim_mut(Slot::Sound(k.e.id, of)) {
                f(a);
            }
            if let Some(e) = c.sound_effects.get_mut(k.i) {
                set(e, &|_| {});
            }
        }
        Whose::Strip(_) => {
            if let Some(e) = k.whose.effects_mut(ed.edit()).and_then(|l| l.get_mut(k.i)) {
                set(e, f);
            }
        }
    };
    let (mut none, mut show) = (false, false);
    r.context_menu(|ui| {
        none = ui.add_enabled(line.is_some(), egui::Button::new(t!("Remove all keys"))).clicked();
        if matches!(k.whose, Whose::Strip(_)) && ui.button(t!("Show the line under the track")).clicked() {
            show = true;
        }
    });
    if r.clicked() {
        do_it(&toggle);
    } else if none {
        do_it(&clear);
    }
    if let (true, Whose::Strip(s)) = (show, k.whose) {
        let n = k.e.clone().knobs().iter().position(|x| x.key == of.key).unwrap_or(0);
        ed.edit().strip_mut(s).unwrap().shown = Some(Lane::Fx(k.i, n as u8));
    }
    r.on_hover_text(if on { t!("Remove the key at the playhead") } else { t!("Add a key at the playhead: the value changes over time") });
}

/// what an effect learned, and how to let it listen again
fn listen(ed: &mut Editor, ui: &mut Ui, fx: &Fx, k: &Keys) {
    let busy = ed.mixer.learning.as_ref().is_some_and(|l| l.whose == k.whose && l.fx == k.i);
    let text = match fx {
        _ if busy => t!("Listening to the sound").into(),
        _ if fx.unlearned() => t!("There was nothing to listen to yet").into(),
        Fx::Hum(h) if h.found && h.amount == 0.0 => t!("No hum was found").into(),
        Fx::Hum(h) => tf!("Hums at {:.2} Hz", h.freq),
        Fx::Declip(d) if !d.cut.known() => t!("Nothing was cut off in this recording").into(),
        Fx::Declip(d) => tf!("The tops were cut off at {:.1} dB", to_db(d.cut.up.max(d.cut.down))),
        Fx::Enhance(e) if e.gain != 0.0 => tf!("The voice is at {:.1} LUFS", e.voice),
        _ => t!("Noise learned").to_string(),
    };
    ui.horizontal(|ui| {
        if busy {
            ui.spinner();
        }
        ui.label(text);
    });
    ui.horizontal(|ui| {
        let hint = if matches!(fx, Fx::Declip(_)) {
            t!("Checks the loudest parts of the sound")
        } else {
            t!("Finds the quietest moments of the whole sound")
        };
        if ui.add_enabled(!busy, egui::Button::new(t!("Listen again"))).on_hover_text(hint).clicked() {
            learning::start(ed, k.whose, k.i, None, true);
        }
        if matches!(fx, Fx::Hum(_) | Fx::Declip(_)) {
            return;
        }
        let range = ed.p.range;
        let b = ui.add_enabled(!busy && range.is_some(), egui::Button::new(t!("Learn from the marked part")));
        let b = b.on_hover_text(t!("Learns the noise from the part between the marks, where nobody speaks"));
        if b.on_disabled_hover_text(t!("First mark a part where only the noise can be heard, with I and O")).clicked() {
            learning::start(ed, k.whose, k.i, range, true);
        }
    });
}

fn enhance(ed: &mut Editor, ui: &mut Ui, x: &mut Enhance, k: &Keys) {
    ui.add_space(4.0);
    listen(ed, ui, &Fx::Enhance(*x), k);
    let target = x.target;
    knobs(ed, ui, x.knobs().into_iter().filter(|k| k.key != "gain").collect(), Some(k));
    // measured for the old target
    x.gain = (x.gain + x.target - target).clamp(-30.0, 40.0);
    let what = [t!("Too loud"), t!("Hum"), t!("Noise"), t!("Muddy lows, clarity"), t!("Sharp s"), t!("Loudness")];
    let a = x.amount;
    if !x.profile.known() {
        return;
    }
    let now = [
        if x.cut.known() {
            tf!("tops cut at {:.1} dB are repaired", to_db(x.cut.up.max(x.cut.down)))
        } else {
            t!("no, nothing was cut off").into()
        },
        if x.hum > 0.0 { tf!("-{:.0} dB at {:.0} Hz", 40.0 * a, x.hum) } else { t!("none found").into() },
        tf!("-{:.0} dB", 18.0 * a),
        tf!("-{:.1} and +{:.1} dB", 3.0 * a, 2.5 * a),
        tf!("up to -{:.0} dB", 6.0 * a),
        tf!("{:+.1} dB", x.gain * a),
    ];
    Grid::new("parts").num_columns(2).spacing(vec2(16.0, 2.0)).show(ui, |ui| {
        for (what, now) in what.into_iter().zip(now) {
            ui.weak(what);
            ui.weak(now);
            ui.end_row();
        }
    });
}

fn duck(ed: &mut Editor, ui: &mut Ui, t: usize) {
    let p = ed.p.clone();
    let Some(tr) = p.strip(t) else { return };
    let mut d = tr.duck.clone();
    ui.label(t!("Lower this track while these sound:"));
    for (o, other) in p.strips().enumerate() {
        // the clips of a voice can be in a compound clip, its track stays
        if o == t || (o < p.tracks.len() && !audible(&p, other) && !d.by.contains(&other.id)) {
            continue;
        }
        let mut on = other.id != 0 && d.by.contains(&other.id);
        if ui.checkbox(&mut on, crate::lang::given(&other.name)).changed() {
            let id = ed.edit().track_id(o);
            d.by.retain(|k| *k != id);
            if on {
                d.by.push(id);
            }
        }
    }
    knobs(ed, ui, d.how.knobs(), None);
    if d != tr.duck {
        ed.edit().strip_mut(t).unwrap().duck = d;
    }
}

/// used by the pictures
pub(super) fn field(ui: &mut Ui, high: f32) -> (Rect, egui::Painter) {
    let rect = ui.allocate_exact_size(vec2(360.0, high), Sense::hover()).0;
    let paint = ui.painter_at(rect);
    paint.rect_filled(rect, theme::ROUND, theme::BACK);
    (rect, paint)
}
