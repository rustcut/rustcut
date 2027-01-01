//! The page "Gamepads and MIDI" in the settings: what is connected, and what each knob and button does.
use super::bind::{self, Bind, Does, How, Learning, SPEEDS, Value};
use super::{does_name, theme};
use crate::devices::{Device, Kind, Move, Trouble};
use crate::lang;
use crate::ui::settings::{GROUPS, Section, go};
use crate::ui::widgets::{elided, fold, icons, seen};
use crate::ui::{Action, Editor, mixer};
use eframe::egui::{self, Align, DragValue, Key, Layout, RichText, Sense, TextEdit, Ui, vec2};
use std::time::Duration;

pub const SWITCH: &str = "Use gamepads, MIDI controllers and jog wheels";

/// so long a control is lit after it was moved
const LIT: Duration = Duration::from_millis(500);

/// Linux lets only the administrator read jog wheels, until this file says something else. The .deb brings it along.
const RULE: &str = include_str!("../../../assets/linux/70-rustcut-wheels.rules");

/// puts it there
// stays English
fn unlock() -> String {
    let rule: Vec<&str> = RULE.lines().filter(|l| !l.starts_with('#')).collect();
    format!(
        "echo '{}' | sudo tee /etc/udev/rules.d/70-rustcut-wheels.rules && sudo udevadm control --reload && sudo udevadm trigger -s input",
        rule.join("\n")
    )
}

#[test]
fn the_rule_for_linux_is_about_jog_wheels_only() {
    let rules: Vec<&str> = RULE.lines().filter(|l| !l.starts_with('#')).collect();
    assert!(rules.iter().all(|r| r.contains("idVendor") && r.contains("idProduct") && r.ends_with(r#"TAG+="uaccess""#)));
    assert!(unlock().matches('\'').count() == 2 && rules.iter().all(|r| unlock().contains(r)));
}

pub fn page(ed: &mut Editor, ui: &mut Ui) {
    let pass = ui.ctx().cumulative_pass_nr();
    if let Some((_, drawn)) = &mut ed.devices.learning {
        *drawn = pass;
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            ed.devices.learning = None;
        }
    }
    heading(ui, t!("Connected"));
    connected(ed, ui);
    let mut shortcuts = false;
    fold(ui, "Stream Deck and other devices", "deck", |ui| {
        ui.add(egui::Label::new(t!(
            "Every device whose program can press keys works too. Give a command a shortcut, and have the device press the same keys. F13 to F24 are on no keyboard, so nothing else uses them."
        )).wrap());
        ui.add_space(4.0);
        if ui.button(t!("Shortcuts")).clicked() {
            shortcuts = true;
        }
    });
    if shortcuts {
        go(ed, Section::Shortcuts, "");
    }
    heading(ui, t!("Knobs, faders and sticks"));
    for v in Value::all() {
        line(ed, ui, Does::Turn(v), &v.name(), v.about());
    }
    heading(ui, t!("Buttons"));
    let id = ui.scope_id().with("which command");
    let mut words: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    ui.horizontal(|ui| {
        ui.add(TextEdit::singleline(&mut words).hint_text(t!("Search a command")).desired_width(200.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(12.0);
            if ui.add_enabled(!ed.settings.controls.is_empty(), egui::Button::new(t!("Reset all"))).clicked() {
                ed.settings.controls.clear();
            }
        });
    });
    ui.data_mut(|d| d.insert_temp(id, words.clone()));
    let words = lang::low(words.trim());
    let fits = |a: &Action| lang::both(a.info().0).contains(&words) || lang::both(a.words()).contains(&words);
    for &a in Action::ALL.iter() {
        if let Some((_, name)) = GROUPS.iter().find(|g| g.0 == a && words.is_empty()) {
            ui.add_space(8.0);
            ui.label(RichText::new(t!(name)).color(theme::DIM));
        }
        if fits(&a) {
            line(ed, ui, Does::Act(a), a.name(), "");
        }
    }
}

fn heading(ui: &mut Ui, name: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(name).font(theme::strong(theme::TITLE)));
    let line = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover()).0;
    ui.painter().hline(line.x_range(), line.center().y, ui.visuals().widgets.noninteractive.bg_stroke);
    ui.add_space(6.0);
}

fn sign(k: Kind) -> &'static str {
    match k {
        Kind::Midi => icons::PIANO_KEYS,
        Kind::Pad => icons::GAME_CONTROLLER,
        Kind::Wheel => icons::VINYL_RECORD,
    }
}

fn connected(ed: &mut Editor, ui: &mut Ui) {
    if ed.devices.there.is_empty() {
        let text = if ed.settings.devices {
            t!("Nothing yet. Plug in a gamepad, a MIDI controller or a jog wheel, and it stands here with its name")
        } else {
            t!("Switched off, so rustcut does not look for any")
        };
        ui.add(egui::Label::new(RichText::new(text).color(theme::DIM)).wrap());
        return;
    }
    let own = ed.settings.controls.clone();
    for s in &ed.devices.there {
        let d = &s.device;
        let row = ui.allocate_exact_size(vec2(ui.available_width() - 12.0, theme::BAR), Sense::hover()).0;
        icons::paint(ui.painter(), row.left_center() + vec2(9.0, 0.0), sign(d.kind), 18.0, theme::TEXT, false);
        // what was touched last, so one sees that it arrives
        let last = s.last.as_ref().map(|(control, what, at)| {
            let how =
                bind::find(&own, d, control).map(|b| b.how).unwrap_or(if matches!(what, Move::At(_)) { How::Knob } else { How::Button });
            let value = match what {
                Move::At(x) if matches!(how, How::Endless | How::Endless64) => format!("{:+}", how.steps(*x)),
                Move::At(x) | Move::Push(x) => format!("{:.0}%", x * 100.0),
                Move::Turn(n) => format!("{n:+}"),
                Move::Down | Move::Up => String::new(),
            };
            (format!("{}  {value}", bind::control_name(control, how, &d.name)), at.elapsed() < LIT)
        });
        let mut room = row.width() - 30.0;
        if let Some((text, lit)) = last {
            let color = if lit { theme::TEXT } else { theme::DIM };
            let g = elided(ui.painter(), row.width() * 0.5, text.trim(), theme::BODY, color);
            room -= g.size().x + 12.0;
            ui.painter().galley(row.right_center() - vec2(g.size().x, g.size().y / 2.0), g, color);
            if lit {
                ui.ctx().request_repaint_after(LIT);
            }
        }
        let name = elided(ui.painter(), room, &d.name, theme::BODY, theme::TEXT);
        ui.painter().galley(row.left_center() + vec2(26.0, -name.size().y / 2.0), name, theme::TEXT);
        match d.trouble {
            Some(Trouble::Taken) => {
                _ = ui.label(
                    RichText::new(t!("Another program is using it. Close that one, then come back to this window")).color(theme::KEY),
                )
            }
            Some(Trouble::Locked) => {
                ui.add(
                    egui::Label::new(
                        RichText::new(t!(
                            "Linux does not let programs read it. Run this command once in a terminal, then unplug it and plug it in again"
                        ))
                        .color(theme::KEY),
                    )
                    .wrap(),
                );
                if ui.button(t!("Copy the command")).on_hover_text(unlock()).clicked() {
                    ui.ctx().copy_text(unlock());
                }
            }
            None => set_on(ui, d, &own),
        }
    }
}

/// Everything that is set on this device, folded.
fn set_on(ui: &mut Ui, d: &Device, own: &[Bind]) {
    let all: Vec<Bind> = bind::all(own, &[d]).into_iter().filter(|b| b.on(d)).collect();
    if all.is_empty() {
        ui.weak(t!("Nothing is set on it yet. Click Learn beside what it should do, then move a knob or press a button"));
        return;
    }
    fold(ui, "What it does", &["device", &d.id.to_string()].concat(), |ui| {
        egui::Grid::new(("device", d.id)).spacing(vec2(20.0, 3.0)).show(ui, |ui| {
            for b in &all {
                ui.label(RichText::new(bind::control_name(&b.control, b.how, &d.name)).color(theme::DIM));
                ui.label(b.does.map_or(String::new(), does_name));
                ui.end_row();
            }
        });
    });
}

/// what there is to set, what it is set to, and Learn
fn line(ed: &mut Editor, ui: &mut Ui, does: Does, name: &str, about: &str) {
    const LEARN: f32 = 110.0;
    let there: Vec<&Device> = ed.devices.there.iter().map(|t| &t.device).collect();
    let mine: Vec<Bind> = bind::all(&ed.settings.controls, &there).into_iter().filter(|b| b.does == Some(does)).collect();
    // what it stands on, and is it being touched right now
    let shown: Vec<(Bind, String, bool)> = mine
        .into_iter()
        .map(|b| {
            let on = ed.devices.there.iter().find(|t| b.on(&t.device));
            let lit = on.is_some_and(|t| t.last.as_ref().is_some_and(|l| l.0 == b.control && l.2.elapsed() < LIT));
            let name = bind::control_name(&b.control, b.how, on.map_or(&b.device, |t| &t.device.name));
            (b, name, lit)
        })
        .collect();
    // which one that is now
    let track = match does {
        Does::Turn(Value::Track(n)) => mixer::faders(&ed.p).get(n as usize - 1).and_then(|i| ed.p.strip(*i)).map(|t| t.name.clone()),
        _ => None,
    };
    let any = ed.devices.there.iter().any(|t| t.device.trouble.is_none());
    let learning = ed.devices.learning.as_ref().filter(|l| l.0.does == does).map(|l| l.0.hint);
    let (mut change, mut pressed) = (None, false);
    egui::Sides::new().height(theme::BAR).spacing(12.0).shrink_left().show(
        ui,
        |ui| {
            let r = ui.add(egui::Label::new(name).truncate());
            if !about.is_empty() {
                r.on_hover_text(about);
            }
            if let Some(track) = &track {
                ui.add(egui::Label::new(RichText::new(seen(&lang::given(track))).color(theme::DIM)).truncate());
            }
        },
        |ui| {
            ui.add_space(12.0);
            let text = match learning {
                Some(_) => RichText::new(t!("Cancel")),
                None => RichText::new(t!("Learn")),
            };
            let b = ui.add_enabled(any || learning.is_some(), egui::Button::new(text).min_size(vec2(LEARN, theme::ROW)));
            pressed = b.on_disabled_hover_text(t!("Plug a device in first")).clicked();
            for (b, name, lit) in shown.iter().rev() {
                change = change.take().or(chip(ui, b, name, *lit).map(|new| (b.clone(), new)));
            }
        },
    );
    if let Some(hint) = learning {
        let what = match does {
            Does::Act(_) => t!("Press a button, a key or a pedal"),
            Does::Turn(_) => t!("Turn a knob a little to the right, move a fader or push a stick"),
        };
        ui.label(RichText::new(hint.map_or(what, |h| t!(h))).color(theme::KEY));
    }
    if pressed {
        let new = learning.is_none().then(|| (Learning::new(does), ui.ctx().cumulative_pass_nr()));
        ed.devices.learning = new;
    }
    match change {
        Some((old, None)) => bind::remove(&mut ed.settings.controls, &old),
        Some((old, Some(new))) => {
            let own = &mut ed.settings.controls;
            own.retain(|o| (&o.control, &o.device) != (&old.control, &old.device));
            own.push(new);
        }
        None => {}
    }
}

/// One control, with a menu of what can be said about it. Some(None): it shall do nothing.
fn chip(ui: &mut Ui, b: &Bind, name: &str, lit: bool) -> Option<Option<Bind>> {
    let fill = if lit { theme::ON } else { theme::RAISED };
    let text = RichText::new(format!("{}  {}", seen(name), icons::CARET_DOWN)).color(theme::TEXT);
    let button = egui::Button::new(text).fill(fill).min_size(vec2(0.0, theme::ROW));
    let stay = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    let menu = egui::containers::menu::MenuButton::from_button(button).config(stay);
    let (mut new, mut gone) = (b.clone(), false);
    let (r, _) = menu.ui(ui, |ui| {
        ui.set_min_width(190.0);
        if !b.device.is_empty() {
            ui.weak(seen(&b.device).as_ref());
        }
        if matches!(b.does, Some(Does::Turn(_))) {
            // only MIDI leaves it open what it is
            if b.control.starts_with("cc") || b.control.starts_with("bend") {
                let all = [
                    (How::Knob, t!("Knob with ends, or a fader")),
                    (How::Endless, t!("Endless knob")),
                    (How::Endless64, t!("Endless knob that counts from 64")),
                    (How::Stick, t!("Springs back")),
                ];
                for (how, name) in all.into_iter().filter(|a| b.control.starts_with("cc") || matches!(a.0, How::Knob | How::Stick)) {
                    ui.radio_value(&mut new.how, how, name);
                }
                ui.separator();
            }
            ui.checkbox(&mut new.back, t!("The other way round"));
            if new.how != How::Knob {
                ui.horizontal(|ui| {
                    ui.label(t!("Speed"));
                    ui.add(DragValue::new(&mut new.speed).range(SPEEDS).speed(0.02).max_decimals(1).suffix(t!("x")));
                });
            }
            ui.separator();
        }
        if ui.button(t!("Remove")).clicked() {
            gone = true;
            ui.close();
        }
    });
    drop(r);
    match () {
        _ if gone => Some(None),
        _ if new != *b => Some(Some(new)),
        _ => None,
    }
}
