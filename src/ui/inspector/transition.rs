use super::row::{self, Num, Row, group};
use super::{Sel, picture};
use crate::model::*;
use crate::ui::widgets::{choice, dropdown, icons};
use crate::ui::{Editor, defaults, effect_files, fitting, inspector_animation, theme};
use eframe::egui::{self, Ui, UiBuilder};

/// How the clip takes over from the one before it. Shown once it has a transition, they are added on the left.
pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let p = &sel.p;
    let place = |c: &Clip| p.find(c.id).map(|(t, i)| (&p.tracks[t], i));
    let touches = |c: &Clip| place(c).is_some_and(|(t, i)| t.before(i).is_some());
    let Some(sel) = sel.only(|_, c, _| c.trans.is_some()) else { return };
    let sound = sel.only(|t, _, _| t.kind == TrackKind::Video).is_none();
    let fps = p.fps;
    let Some(first) = sel.clips().next().and_then(|c| c.trans.clone()) else { return };
    let kind = first.kind();
    let mixed = sel.clips().any(|c| c.trans.as_ref().is_some_and(|t| t.look.kind != first.look.kind));
    let slots: Vec<Slot> = kind.look.values.iter().flat_map(|v| first.look.slot(v.key, 0)).collect();
    let set = sel.clips().any(|c| c.trans.as_ref().is_some_and(|t| t.ease.is_some() || !t.look.values.is_empty()));
    if group(ui, "Transition", set) {
        let new = ed.new_turn(&first.look.kind);
        change(ed, &sel, |t| (t.ease, t.look.values) = (new.ease, new.look.values.clone()));
    }

    let mut row = Row::new(ui, "Type");
    let name = |k: &'static TransKind| if sound { t!("Crossfade") } else { t!(k.look.name) };
    let unknown = TransKind::find(&first.look.kind).is_none();
    let file = effect_file(&first.look.kind);
    let area = row.wide();
    let mut pick = None;
    row.ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        let shown = if mixed { t!("mixed") } else { name(kind) };
        dropdown("kind", area.width(), if unknown { file.as_ref().map_or(first.look.kind.as_str(), |f| &f.name) } else { shown }).show_ui(
            ui,
            |ui| {
                let mut group = "";
                for k in TransKind::every().take(if sound { 1 } else { usize::MAX }) {
                    if std::mem::replace(&mut group, k.look.group) != k.look.group && !sound {
                        ui.weak(t!(group));
                    }
                    if ui.selectable_label(k.look.key == first.look.kind && !mixed, name(k)).clicked() {
                        pick = Some(k.look.key);
                    }
                }
            },
        )
    });
    if row.icon(remove_area(&row), t!("Remove the transition"), row::sign(icons::X)).clicked() {
        sel.change(ed, |c| c.trans = None);
        return;
    }
    if !sound && !unknown {
        let menu = |ui: &mut Ui, ed: &mut Editor| {
            if defaults::menu(ed, ui, &defaults::key("turn", &first.look.kind)) {
                ed.keep_default(|d| d.keep_turn(&first));
            }
        };
        // a narrow panel has no room for it, the name has the same menu
        let dots = remove_area(&row).translate(egui::vec2(20.0, 0.0));
        if row.keys.contains_rect(dots) {
            let r = row.icon(dots, t!("Default for new ones"), row::sign(icons::DOTS_THREE_VERTICAL));
            egui::Popup::menu(&r).show(|ui| menu(ui, ed));
        }
        row.name.context_menu(|ui| menu(ui, ed));
    }
    if let Some(key) = pick.filter(|k| *k != first.look.kind || mixed) {
        let new = ed.new_turn(key);
        sel.change(ed, |c| c.turn_into(&new));
        if let ([id], false) = (&sel.ids.iter().copied().collect::<Vec<_>>()[..], sound) {
            ed.show_turn(*id);
        }
    }

    let longest = fps.secs(sel.clips().map(|c| c.len).max().unwrap_or(1));
    let shortest = fps.secs(1);
    let n = Num { min: shortest, max: 60.0, slide: (shortest, longest.min(3.0)), log: false, step: 0.02, decimals: 2, unit: " s" };
    let len = row::seconds(sel.same(|c| c.trans.as_ref().map_or(0, |t| t.len)), fps);
    if let Some(s) = row::plain(ui, "Length", len, &n, ed.usual_turn(&first.look.kind)) {
        change(ed, &sel, |t| t.len = ((s * fps.f64()).round() as i64).max(1));
    }
    if sel.clips().any(touches) {
        let (now, mixed) = sel.same(|c| c.trans.as_ref().map(|t| t.sits));
        let row = Row::new(ui, "Place");
        let all = Sits::ALL.map(|(s, name)| (crate::lang::text_in("place", name), t!(name), now == Some(s) && !mixed));
        if let Some(i) = choice(&row.ui, row.wide(), &all) {
            change(ed, &sel, |t| t.sits = Sits::ALL[i].0);
        }
    }

    if !sound {
        if !mixed {
            let idle = |s: &Slot| {
                first.picture.is_some() && kind.picture && matches!(s, Slot::Effect(_, v, _) if ["kind", "size"].contains(&v.key))
            };
            for s in slots.into_iter().filter(|s| !idle(s)) {
                match s {
                    Slot::Effect(id, v, 0) if v.kind == ValueKind::Point => {
                        let both = [0, 1].map(|i| ([t!("X "), t!("Y ")][i as usize], Slot::Effect(id, v, i)));
                        picture::pair(ed, ui, &sel, v.name, both, false);
                    }
                    _ => row::show(ed, ui, &sel, &s.name(), s),
                }
            }
            if kind.picture {
                guide(ed, ui, &sel, first.picture);
            }
        }
        let mut row = Row::new(ui, "Easing");
        let mut ease = first.ease.unwrap_or(kind.ease);
        let mut area = row.ui.new_child(UiBuilder::new().max_rect(row.wide().with_max_y(row.wide().top() + theme::BAR)).id_salt("ease"));
        inspector_animation::ease_button(&mut area, &mut ease);
        ui.expand_to_include_y(area.min_rect().bottom());
        if ease != first.ease.unwrap_or(kind.ease) {
            change(ed, &sel, |t| t.ease = Some(ease));
        }
        ui.add_space(6.0);
    }

    if !sound {
        fitting::button(ed, ui, &sel.ids, Happens::Turn);
    }
    let around = |c: &Clip| place(c).map_or((0, 0), |(t, i)| t.around(i));
    let missing = |c: &Clip| place(c).map_or((0, 0), |(t, i)| p.missing(t, i));
    effect_files::trouble(ed, ui, &first.look.kind, (sel.clips().next().map_or(0, |c| c.id), TRANS));
    if let Some(c) = sel.clips().find(|c| c.trans.as_ref().is_some_and(|t| t.morphs())).filter(|c| !sound && touches(c))
        && ed.pictures_fit(c.id) == Some(false)
    {
        let text = t!("These two pictures differ too much to flow into each other, so this is a short dissolve.");
        ui.label(egui::RichText::new(text).color(theme::KEY));
    }
    if first.moshes() && !sound {
        super::guide::films(ui, sel.clips().any(|c| ed.p.media_of(c).is_some_and(|m| m.video && !m.still && !c.freeze)));
    }
    if unknown && file.is_none() {
        ui.weak(t!("This version does not know this transition and shows a dissolve. It stays in the project."));
    }
    if !sound && !sel.clips().any(touches) {
        ui.weak(t!("No clip ends where this one starts, so it comes in over the tracks below."));
    }
    if let Some(c) = sel.clips().find(|c| around(c).0 + around(c).1 < c.trans.as_ref().map_or(0, |t| t.len)) {
        let (a, b) = around(c);
        ui.weak(tf!("The clips are too short for that, so it lasts {:.2} s.", fps.secs(a + b)));
    }
    if let Some((comes, goes)) = sel.clips().map(missing).find(|m| m.0 + m.1 > 0).filter(|_| !sound) {
        let secs = fps.secs(goes.max(comes));
        ui.weak(if goes >= comes {
            tf!("The file of the clip before ends here, so its last frame is held for {secs:.2} s. Trim the clip, or choose another place.")
        } else {
            tf!("The file of this clip starts here, so its first frame is held for {secs:.2} s. Trim the clip, or choose another place.")
        });
    }
}

/// The picture or video whose brightness a luma wipe goes by, out of the files of the project.
fn guide(ed: &mut Editor, ui: &mut Ui, sel: &Sel, now: Option<Id>) {
    const NONE: &str = "The pattern";
    let mut row = Row::new(ui, "Goes by");
    let area = row.wide();
    let name = now.and_then(|id| sel.p.media(id)).map_or(t!(NONE), |m| m.name.as_str());
    let mut pick = None;
    row.ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        let r = dropdown("guide", area.width(), name).show_ui(ui, |ui| {
            if ui.selectable_label(now.is_none(), t!(NONE)).clicked() {
                pick = Some(None);
            }
            for m in sel.p.media.iter().filter(|m| m.video && !m.is_line()) {
                if ui.selectable_label(now == Some(m.id), &m.name).clicked() {
                    pick = Some(Some(m.id));
                }
            }
        });
        r.response.on_hover_text(t!("A picture or video from the project: the new clip shows first where it is dark. A video plays once"));
    });
    if let Some(id) = pick {
        change(ed, sel, |t| t.picture = id);
    }
}

fn change(ed: &mut Editor, sel: &Sel, f: impl Fn(&mut Trans)) {
    sel.change(ed, |c| c.trans.iter_mut().for_each(&f));
}

fn remove_area(row: &Row) -> egui::Rect {
    egui::Rect::from_min_size(row.keys.min, egui::vec2(16.0, row.keys.height()))
}
