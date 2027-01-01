//! The bar over the timeline. Which buttons it has and in which order is a list in the settings, changed by dragging them right here.
use super::{ZOOM, smallest};
use crate::ui::widgets::{self, elide, icon_button, icons, item, tip};
use crate::ui::{Action, Editor, theme, tutorial};
use eframe::egui::{self, Id, Rect, Sense, Stroke, StrokeKind, Ui, vec2};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tool {
    Do(Action),
    Space,
    /// what comes after it stands at the right end
    Middle,
    Zoom,
}

/// so wide is a button with the space after it
const WIDE: f32 = 33.0;

/// What the bar has as long as nobody changed it, and how early each is left out in a narrow panel.
const USUAL: [(Tool, usize); 23] = {
    use Action::*;
    use Tool::*;
    [
        (Do(Select), 1),
        (Do(Blade), 2),
        (Space, 0),
        (Do(Undo), 3),
        (Do(Redo), 8),
        (Space, 0),
        (Do(Split), 0),
        (Do(TrimStart), 9),
        (Do(TrimEnd), 10),
        (Space, 0),
        (Do(Delete), 4),
        (Do(Freeze), 13),
        (Do(Marker), 12),
        (Middle, 0),
        (Do(ScrubSound), 16),
        (Do(Magnetic), 6),
        (Do(Snap), 7),
        (Do(Link), 11),
        (Space, 0),
        (Do(ZoomOut), 15),
        (Zoom, 0),
        (Do(ZoomIn), 14),
        (Do(ZoomFit), 5),
    ]
};

impl Tool {
    /// how it is saved, and the way back. None for a command this version does not know
    fn word(self) -> String {
        match self {
            Tool::Do(a) => serde_json::to_value(a).ok().and_then(|v| Some(v.as_str()?.to_string())).unwrap_or_default(),
            Tool::Space => "-".into(),
            Tool::Middle => "<>".into(),
            Tool::Zoom => "zoom".into(),
        }
    }
    fn read(word: &str) -> Option<Tool> {
        match word {
            "-" => Some(Tool::Space),
            "<>" => Some(Tool::Middle),
            "zoom" => Some(Tool::Zoom),
            a => serde_json::from_value(a.into()).ok().map(Tool::Do),
        }
    }
    fn name(self) -> &'static str {
        match self {
            Tool::Do(a) => a.name(),
            Tool::Space => t!("A gap"),
            Tool::Middle => t!("Space between left and right"),
            Tool::Zoom => t!("Zoom"),
        }
    }
}

fn tools(ed: &Editor) -> Vec<Tool> {
    let own: Vec<Tool> = ed.settings.toolbar.iter().filter_map(|w| Tool::read(w)).collect();
    if own.is_empty() || ed.settings.lent() { USUAL.map(|t| t.0).into() } else { own }
}

/// An empty list in the settings is the usual bar, so it gets what a new version adds to it.
fn keep(ed: &mut Editor, tools: &[Tool]) {
    let usual = tools.iter().eq(USUAL.iter().map(|t| &t.0));
    ed.settings.toolbar = if usual { vec![] } else { tools.iter().map(|t| t.word()).collect() };
    ed.save_settings();
}

/// how early each is left out: the usual ones as they always were, then what somebody has added, the last first
fn ranks(tools: &[Tool]) -> Vec<usize> {
    let early = |i: usize| USUAL.iter().find(|u| u.0 == tools[i]).map_or(100 + i, |u| u.1);
    let buttons: Vec<usize> = (0..tools.len()).filter(|i| matches!(tools[*i], Tool::Do(_))).collect();
    (0..tools.len()).map(|i| buttons.iter().filter(|b| (early(**b), **b) < (early(i), i)).count()).collect()
}

fn sign(a: Action) -> Option<&'static str> {
    use Action::*;
    Some(match a {
        Select => icons::CURSOR,
        Blade => icons::KNIFE,
        Undo => icons::ARROW_U_UP_LEFT,
        Redo => icons::ARROW_U_UP_RIGHT,
        Split => icons::SCISSORS,
        TrimStart => icons::ALIGN_LEFT_SIMPLE,
        TrimEnd => icons::ALIGN_RIGHT_SIMPLE,
        Delete => icons::TRASH,
        Freeze => icons::SNOWFLAKE,
        Marker => icons::FLAG_PENNANT,
        ZoomFit => icons::ARROWS_HORIZONTAL,
        ZoomIn => icons::MAGNIFYING_GLASS_PLUS,
        ZoomOut => icons::MAGNIFYING_GLASS_MINUS,
        Link => icons::LINK_SIMPLE_HORIZONTAL,
        Snap => icons::ARROW_LINE_RIGHT,
        Magnetic => icons::MAGNET_STRAIGHT,
        ScrubSound => icons::EAR,
        ShowTwice => icons::FILM_STRIP,
        Copy => icons::COPY,
        Paste => icons::CLIPBOARD,
        AddText => icons::TEXT_T,
        Search => icons::MAGNIFYING_GLASS,
        OnOff => icons::EYE,
        Crop => icons::CROP,
        Record => icons::MICROPHONE,
        RecordScreen => icons::MONITOR,
        Play => icons::PLAY,
        Fullscreen => icons::CORNERS_OUT,
        Loop => icons::ARROW_CLOCKWISE,
        MakeCompound => icons::STACK,
        AddAdjustment => icons::CIRCLE_HALF,
        Stand3D => icons::CUBE,
        Listen => icons::SUBTITLES,
        SpeedCurve => icons::TIMER,
        FindBeats => icons::MUSIC_NOTES,
        CutOut => icons::USER_SOUND,
        DetachAudio => icons::WAVEFORM,
        _ => return None,
    })
}

/// can it be pressed, and is it lit. None for what is not a switch
fn state(ed: &Editor, a: Action) -> (bool, Option<bool>) {
    let some = ed.p.end() > 0;
    match a {
        Action::Select => (true, Some(!ed.blade)),
        Action::Blade => (true, Some(ed.blade)),
        Action::Undo => (ed.can_undo(), None),
        Action::Redo => (ed.can_redo(), None),
        Action::TrimStart | Action::TrimEnd | Action::ZoomFit | Action::Split | Action::Freeze => (some, None),
        Action::Link => (true, Some(ed.p.linked)),
        Action::Snap => (true, Some(ed.snap)),
        Action::Magnetic => (true, Some(ed.p.magnetic)),
        Action::ShowTwice => (true, Some(ed.settings.show_twice)),
        Action::ScrubSound => (true, Some(ed.settings.scrub_sound)),
        Action::Loop => (true, Some(ed.looping)),
        Action::ShowLost => (true, Some(ed.overlay.lost)),
        Action::BeforeAfter => (true, Some(ed.overlay.split)),
        Action::Ripple => (true, Some(ed.ripple)),
        a => (ed.can(a), None),
    }
}

fn changing() -> Id {
    Id::unique("the toolbar is being changed")
}
/// Buttons can be dragged from now on, until "Done".
pub fn change(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(changing(), true));
}

/// What does not fit into a narrow panel goes into the menu at the end, the least used first.
pub(super) fn show(ed: &mut Editor, ui: &mut Ui) {
    let tools = tools(ed);
    if ui.data(|d| d.get_temp(changing()).unwrap_or(false)) {
        return arrange(ed, ui, tools);
    }
    let ranks = ranks(&tools);
    let count = tools.iter().filter(|t| matches!(t, Tool::Do(_))).count();
    let all = ui.available_width();
    // one place is for the menu, or for the space between the groups when everything fits
    let named = |t: &&Tool| matches!(t, Tool::Do(a) if sign(*a).is_none());
    let names: f32 = tools.iter().filter(named).map(|t| name_room(ui, *t) - WIDE).sum();
    let room = (((all - names) / WIDE).max(1.0) as usize - 1).min(count);
    let words = all > (count + 4) as f32 * WIDE + names;
    let zoom = room == count && tools.contains(&Tool::Zoom);
    let one = |ed: &mut Editor, ui: &mut Ui, i: usize| match tools[i] {
        Tool::Do(a) if ranks[i] < room => button(ed, ui, a, words),
        Tool::Space if room == count => ui.add_space(14.0),
        Tool::Zoom if zoom && ui.available_width() > 5.0 * WIDE + 130.0 => slider(ed, ui),
        _ => {}
    };
    let middle = tools.iter().position(|t| *t == Tool::Middle).unwrap_or(tools.len());
    ui.add_space(3.0);
    let r = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = WIDE - 30.0;
        (0..middle).for_each(|i| one(ed, ui, i));
        if room < count {
            let more = icon_button(ui, icons::DOTS_THREE, None, "More").on_hover_text(t!("More"));
            egui::Popup::menu(&more).show(|ui| {
                ui.set_min_width(230.0);
                for (t, _) in tools.iter().zip(&ranks).filter(|t| *t.1 >= room) {
                    let Tool::Do(a) = *t else { continue };
                    let (on, lit) = state(ed, a);
                    ui.scope(|ui| {
                        if lit == Some(true) {
                            ui.visuals_mut().widgets.inactive.weak_bg_fill = theme::ON;
                        }
                        item(ed, ui, a, on);
                    });
                }
            });
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            (middle..tools.len()).rev().for_each(|i| one(ed, ui, i));
            // the free place between both ends has the menu too
            let (rect, _) = ui.allocate_exact_size(ui.available_size().max(vec2(0.0, 0.0)), Sense::hover());
            let free = ui.interact(rect, changing().with("free"), Sense::CLICK);
            free.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Pane, true, t!("Toolbar")));
            free
        })
        .inner
    });
    r.inner.context_menu(|ui| menu(ui));
    ui.add_space(1.0);
}

fn menu(ui: &mut Ui) {
    if ui.button(t!("Change the toolbar")).on_hover_text(t!("Choose its buttons and drag them where you want them")).clicked() {
        change(ui.ctx());
        ui.close();
    }
}

/// room for a command that has no sign, only its name
fn name_room(ui: &Ui, t: Tool) -> f32 {
    ui.painter().layout_no_wrap(t.name().into(), theme::BODY, theme::TEXT).size().x + 19.0
}

fn button(ed: &mut Editor, ui: &mut Ui, a: Action, words: bool) {
    let (on, lit) = state(ed, a);
    let draw = |ui: &mut Ui| match sign(a) {
        Some(icon) if a == Action::Split && words => {
            let word = crate::lang::text_in("timeline", "Split");
            let rect = ui.allocate_space(vec2(widgets::toggle_room(ui, word, 66.0), theme::BAR)).1;
            widgets::toggle(ui, rect, icon, word, false)
        }
        Some(icon) => icon_button(ui, icon, lit, a.name()),
        None => {
            let (id, rect) = ui.allocate_space(vec2(name_room(ui, Tool::Do(a)) - 3.0, theme::BAR));
            let r = ui.interact(rect, id, Sense::click());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, a.name()));
            let color = widgets::under(ui.painter(), rect, &r, lit == Some(true), theme::RAISED);
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, a.name(), theme::BODY, color);
            r
        }
    };
    let r = ui.add_enabled_ui(on, draw).inner;
    tutorial::spot(ui, a.info().0, r.rect);
    let tip = tip(ed, a);
    let r = r.on_hover_text(&tip).on_disabled_hover_text(&tip);
    if r.clicked() {
        ed.act(a);
    }
    r.context_menu(|ui| menu(ui));
}

fn slider(ed: &mut Editor, ui: &mut Ui) {
    let mut scale = ed.scale;
    ui.spacing_mut().slider_width = 120.0;
    let least = smallest(&ed.p, ui.ctx().content_rect().width()).min(scale);
    let zoom = egui::Slider::new(&mut scale, least..=*ZOOM.end()).logarithmic(true).show_value(false).trailing_fill(false);
    if widgets::slider(ui, zoom).on_hover_text(t!("Zoom")).changed() {
        ed.zoom(scale / ed.scale);
    }
}

/// The bar while it is changed: everything on it can be dragged, away from it to be rid of it.
fn arrange(ed: &mut Editor, ui: &mut Ui, mut tools: Vec<Tool>) {
    let id = changing();
    let (mut done, mut usual, mut change) = (false, false, false);
    let mut held = None;
    let mut rects = vec![];
    ui.add_space(3.0);
    let bar = ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
        for (i, t) in tools.iter().enumerate() {
            let icon = if let Tool::Do(a) = t { sign(*a) } else { None };
            let wide = match t {
                Tool::Space => 18.0,
                Tool::Middle => 60.0,
                _ if icon.is_some() => 30.0,
                _ => name_room(ui, *t),
            };
            let (rect, r) = ui.allocate_exact_size(vec2(wide, theme::BAR), Sense::click_and_drag());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t.name()));
            rects.push(rect);
            let color = widgets::under(ui.painter(), rect, &r, false, theme::RAISED);
            match (icon, t) {
                (Some(icon), _) => icons::paint(ui.painter(), rect.center(), icon, icons::SIZE, color, false),
                (_, Tool::Space | Tool::Middle) => {
                    ui.painter().rect_stroke(rect.shrink2(vec2(2.0, 8.0)), 0.0, Stroke::new(1.0, theme::DIM), StrokeKind::Inside);
                }
                _ => _ = elide(ui.painter(), rect.left_center() + vec2(8.0, 0.0), wide, t.name(), theme::BODY, color),
            }
            if r.dragged() || r.drag_stopped() {
                held = Some((i, r.drag_stopped()));
            }
            r.on_hover_text(tf!("{name}\nDrag it to another place, or away from the bar to remove it", name = t.name()))
                .on_hover_cursor(egui::CursorIcon::Grab);
        }
        let add = icon_button(ui, icons::PLUS, None, "Add a button").on_hover_text(t!("Add a button"));
        let stay = egui::PopupCloseBehavior::CloseOnClickOutside;
        egui::Popup::menu(&add).close_behavior(stay).show(|ui| {
            if let Some(new) = choose(ui, &tools) {
                let at = tools.iter().position(|t| *t == Tool::Middle).unwrap_or(tools.len());
                tools.insert(at, new);
                change = true;
            }
        });
        ui.add_space(8.0);
        usual = !ed.settings.toolbar.is_empty() && ui.button(t!("Back to the usual")).clicked();
        done = ui.add(widgets::main("Done")).clicked();
    });
    ui.add_space(1.0);
    if let (Some((from, dropped)), Some(at)) = (held, ui.input(|i| i.pointer.latest_pos())) {
        let away = !bar.response.rect.expand(24.0).contains(at);
        ui.ctx().set_cursor_icon(if away { egui::CursorIcon::NoDrop } else { egui::CursorIcon::Grabbing });
        let to = place(&rects, at);
        if !away {
            let last = rects[rects.len() - 1];
            let (x, row) = rects.get(to).map_or((last.right() + 1.5, last), |r| (r.left() - 1.5, *r));
            ui.painter().vline(x, row.y_range(), Stroke::new(2.0, theme::TEXT));
        }
        if dropped {
            moved(&mut tools, from, (!away).then_some(to));
            change = true;
        }
    }
    if usual {
        tools = USUAL.map(|t| t.0).into();
    }
    if usual || change {
        keep(ed, &tools);
    }
    if done || widgets::escape(ui.ctx()) {
        ui.data_mut(|d| d.remove_temp::<bool>(id));
    }
}

/// before which of these the mouse is, they can stand in several rows
fn place(rects: &[Rect], at: egui::Pos2) -> usize {
    let after = |r: &Rect| r.bottom() + 1.5 < at.y || at.y >= r.top() - 1.5 && r.center().x < at.x;
    rects.iter().rposition(after).map_or(0, |i| i + 1)
}

/// `to` counts before the thing is taken out, None throws it away. The last button can not go, an empty bar would be the usual one.
fn moved(tools: &mut Vec<Tool>, from: usize, to: Option<usize>) {
    if to.is_none() && tools.len() == 1 {
        return;
    }
    let t = tools.remove(from);
    if let Some(to) = to {
        tools.insert(if to > from { to - 1 } else { to }, t);
    }
}

/// every command that is not on the bar yet, and a space
fn choose(ui: &mut Ui, there: &[Tool]) -> Option<Tool> {
    ui.set_width(270.0);
    let id = changing().with("search");
    let mut word: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let field = egui::TextEdit::singleline(&mut word).hint_text(t!("Search commands")).desired_width(f32::INFINITY);
    let r = ui.add(field);
    // ready to type, or the letters would be shortcuts
    if ui.memory(|m| m.focused().is_none()) && !r.lost_focus() {
        r.request_focus();
    }
    let mut out = None;
    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
        // those that look best on a bar come first
        let (signs, words): (Vec<_>, Vec<_>) = Action::ALL.iter().partition(|a| sign(**a).is_some());
        let more = [Tool::Middle, Tool::Zoom].into_iter().chain(signs.into_iter().chain(words).map(Tool::Do));
        for t in [Tool::Space].into_iter().chain(more.filter(|t| !there.contains(t))) {
            let words = if let Tool::Do(a) = t { [a.info().0, a.words()] } else { [t.name(), ""] };
            if !crate::lang::fits(&word, &words) {
                continue;
            }
            ui.horizontal(|ui| {
                let icon = if let Tool::Do(a) = t { sign(a) } else { None };
                let at = ui.allocate_exact_size(vec2(18.0, theme::ROW), Sense::hover()).0;
                icon.into_iter().for_each(|i| icons::paint(ui.painter(), at.center(), i, 14.0, theme::DIM, false));
                if ui.button(t.name()).clicked() {
                    out = Some(t);
                }
            });
        }
    });
    ui.data_mut(|d| d.insert_temp(id, word));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    #[test]
    fn a_bar_is_saved_and_read_and_the_usual_one_is_nothing() {
        let all: Vec<Tool> = USUAL.map(|t| t.0).into();
        let words: Vec<String> = all.iter().map(|t| t.word()).collect();
        assert_eq!(words.iter().filter_map(|w| Tool::read(w)).collect::<Vec<_>>(), all);
        assert_eq!((Tool::read("Teleport"), &*words[0]), (None, "Select"));
    }

    #[test]
    fn every_button_has_its_turn_to_be_left_out() {
        let usual: Vec<Tool> = USUAL.map(|t| t.0).into();
        let mut all = ranks(&usual);
        assert_eq!((all[6], all[14]), (0, 16), "splitting is there to the end");
        all = usual.iter().zip(all).filter(|t| matches!(t.0, Tool::Do(_))).map(|t| t.1).collect();
        all.sort();
        assert_eq!(all, (0..17).collect::<Vec<_>>());
        let own = [Tool::Do(Action::Copy), Tool::Do(Action::Select), Tool::Space, Tool::Do(Action::Paste)];
        assert_eq!([0, 1, 3].map(|i| ranks(&own)[i]), [1, 0, 2]);
    }

    #[test]
    fn dragging_moves_one_or_throws_it_away() {
        let [a, b, c] = [Action::Copy, Action::Cut, Action::Paste].map(Tool::Do);
        let mut all = vec![a, b, c];
        moved(&mut all, 0, Some(2));
        assert_eq!(all, [b, a, c]);
        moved(&mut all, 2, Some(0));
        assert_eq!(all, [c, b, a]);
        moved(&mut all, 1, None);
        moved(&mut all, 0, None);
        moved(&mut all, 0, None);
        assert_eq!(all, [a]);
        let rects = [(0.0, 0.0), (30.0, 0.0), (0.0, 30.0)].map(|p| Rect::from_min_size(p.into(), vec2(28.0, 28.0)));
        let at = |x, y| place(&rects, pos2(x, y));
        assert_eq!([at(3.0, 10.0), at(20.0, 10.0), at(99.0, 10.0), at(3.0, 40.0), at(99.0, 40.0)], [0, 1, 2, 2, 3]);
    }
}
