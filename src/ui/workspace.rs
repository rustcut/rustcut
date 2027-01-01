use crate::model::Id;
use crate::presence::Doing;
use crate::render::Gpu;
use crate::ui::preview::{self, Screen};
use crate::ui::settings::config_dir;
use crate::ui::shared::{Lists, Was, merge};
use crate::ui::widgets::{icon_button, icons, tab};
use crate::ui::{
    Action, Editor, captions, history, inspector, keyframes, keys, library, loudness, mixer, prompter, reach, record, scopes, source,
    spectrum, templates, theme, timeline, transcript, transport, tutorial,
};
use eframe::egui::{self, Color32, Frame, Margin, Role, Sense, Stroke, Ui, WidgetInfo, WidgetText, vec2};
use egui_tiles::{
    Behavior, Container, ContainerKind, Linear, LinearDir, SimplificationOptions, TabState, Tabs, Tile, TileId, Tiles, Tree, UiResponse,
};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeSet;

/// Everything that can be shown, hidden and moved around.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Panel {
    Library,
    Source,
    Player,
    Details,
    Timeline,
    Keyframes,
    Mixer,
    Record,
    Loudness,
    Tones,
    History,
    Prompter,
    Captions,
    Scopes,
    Template,
    Transcript,
}

impl Panel {
    pub const ALL: [(Panel, &'static str); 16] = [
        (Panel::Library, "Library"),
        (Panel::Source, "Source"),
        (Panel::Player, "Player"),
        (Panel::Details, "Details"),
        (Panel::Timeline, "Timeline"),
        (Panel::Keyframes, "Keyframes"),
        (Panel::Mixer, "Mixer"),
        (Panel::Record, "Record"),
        (Panel::Loudness, "Loudness"),
        (Panel::Tones, "Tones"),
        (Panel::History, "History"),
        (Panel::Prompter, "Teleprompter"),
        (Panel::Captions, "Captions"),
        (Panel::Transcript, "Transcript"),
        (Panel::Scopes, "Scopes"),
        (Panel::Template, "Template"),
    ];
    pub fn name(self) -> &'static str {
        Panel::ALL.iter().find(|p| p.0 == self).unwrap().1
    }
}

/// Ready-made layouts for one kind of work each. The user can change every one of them.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Page {
    Cut,
    Assemble,
    Animate,
    Sound,
    Colour,
}

impl Page {
    pub const ALL: [(Page, &'static str, &'static str); 5] = [
        (Page::Cut, "Cut", "Library, player, details and timeline"),
        (Page::Assemble, "Assemble", "Transcript and source next to the player, to pick the good parts of long footage"),
        (Page::Animate, "Animate", "Keyframes and curves of the selected clip under the timeline"),
        (Page::Sound, "Sound", "Mixer with faders and meters beside the player"),
        (Page::Colour, "Colour", "Scopes that measure the picture, below the looks and effects"),
    ];

    /// `cut` is how the first page looks now. Pages that only add a panel start from it, so nothing jumps
    /// when one goes to them.
    fn layout(self, cut: Option<&Tree<Panel>>) -> Tree<Panel> {
        let with = |panel, at, share| {
            let mut t = cut.cloned().unwrap_or_else(|| Page::Cut.layout(None));
            add(&mut t, panel, at, share);
            t
        };
        match self {
            Page::Animate => return with(Panel::Keyframes, Panel::Timeline, Some(0.55)),
            Page::Sound => return with(Panel::Mixer, Panel::Details, None),
            Page::Colour => return with(Panel::Scopes, Panel::Library, Some(0.45)),
            Page::Cut | Page::Assemble => {}
        }
        let mut t = Tiles::default();
        let row = |t: &mut Tiles<Panel>, dir: LinearDir, parts: &[(TileId, f32)]| {
            let mut l = Linear::new(dir, parts.iter().map(|p| p.0).collect());
            parts.iter().for_each(|&(id, share)| l.shares.set_share(id, share));
            t.insert_container(Container::Linear(l))
        };
        let [library, player, details, timeline] =
            [Panel::Library, Panel::Player, Panel::Details, Panel::Timeline].map(|p| t.insert_pane(p));
        let (h, v) = (LinearDir::Horizontal, LinearDir::Vertical);
        let root = if self == Page::Assemble {
            // a file that is opened comes before the text
            let (transcript, source) = (t.insert_pane(Panel::Transcript), t.insert_pane(Panel::Source));
            let source = t.insert_tab_tile(vec![transcript, source]);
            let side = t.insert_tab_tile(vec![library, details]);
            let top = row(&mut t, h, &[(source, 0.5), (player, 0.5)]);
            let low = row(&mut t, h, &[(side, 0.25), (timeline, 0.75)]);
            row(&mut t, v, &[(top, 0.52), (low, 0.48)])
        } else {
            let top = row(&mut t, h, &[(library, 0.24), (player, 0.53), (details, 0.23)]);
            row(&mut t, v, &[(top, 0.6), (timeline, 0.4)])
        };
        Tree::new(egui::Id::unique("workspace"), root, t)
    }
}

/// Show a panel in the place of the one called `at`, everything else stays where it is. With a share it gets that
/// much of the place, below the other. Without one the two are tabs and the new one is in front.
fn add(tree: &mut Tree<Panel>, panel: Panel, at: Panel, share: Option<f32>) {
    let t = &mut tree.tiles;
    if let Some(id) = t.find_pane(&panel) {
        t.set_visible(id, true);
        return;
    }
    let new = t.insert_pane(panel);
    if let Some(mut place) = t.find_pane(&at) {
        t.set_visible(place, true);
        // with others in front of it or behind it: below all of them, or one more tab
        if let Some(host) = t.parent_of(place)
            && let Some(Tile::Container(Container::Tabs(tabs))) = t.get_mut(host)
        {
            if share.is_none() {
                tabs.add_child(new);
                tabs.set_active(new);
                return;
            }
            tabs.set_active(place);
            place = host;
        }
        // the place keeps its id and with it its size
        let was = t.get(place).unwrap().clone();
        let old = t.insert_new(was);
        let both = match share {
            Some(x) => {
                let mut l = Linear::new(LinearDir::Vertical, vec![old, new]);
                l.shares.set_share(old, 1.0 - x);
                l.shares.set_share(new, x);
                Container::Linear(l)
            }
            None => {
                let mut tabs = Tabs::new(vec![new, old]);
                tabs.set_active(new);
                Container::Tabs(tabs)
            }
        };
        *t.get_mut(place).unwrap() = Tile::Container(both);
    } else {
        tree.root = Some(tree.root.map_or(new, |all| t.insert_horizontal_tile(vec![all, new])));
    }
}

fn title(tiles: &Tiles<Panel>, id: TileId) -> String {
    match tiles.get(id) {
        Some(Tile::Pane(p)) => t!(p.name()).into(),
        Some(Tile::Container(c)) => c.children().map(|c| title(tiles, *c)).collect::<Vec<_>>().join(", "),
        None => String::new(),
    }
}

/// a page of the top bar
#[derive(Clone, Serialize, Deserialize)]
struct Tab {
    name: String,
    /// what it goes back to, None for a page of the user
    base: Option<Page>,
    /// None until it is opened for the first time
    tree: Option<Tree<Panel>>,
    /// panels that are hidden here only because they are in a window of their own
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    gone: Vec<Panel>,
}

/// A panel in a window of its own, on every page. In points, `at` is None until the system has put it somewhere.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
struct Out {
    panel: Panel,
    size: [f32; 2],
    at: Option<[f32; 2]>,
}

impl Tab {
    /// its name in the language of the window, as long as nobody gave it another one
    fn shown(&self) -> Cow<'_, str> {
        match Page::ALL.iter().find(|p| Some(p.0) == self.base) {
            Some(p) if p.1 == self.name => crate::lang::text_in("page", &self.name).into(),
            _ if self.name.trim().is_empty() => t!("Page").into(),
            _ => crate::lang::given(&self.name),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Workspace {
    tabs: Vec<Tab>,
    /// how many pages rustcut came with when this was saved, a new one is shown once
    known: usize,
    at: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    out: Vec<Out>,
    /// headers on every panel, to drag them around
    #[serde(skip)]
    pub arranging: bool,
    /// the window of this panel shall come to the front
    #[serde(skip)]
    front: Option<Panel>,
    #[serde(skip)]
    was: Was,
    #[serde(skip)]
    trouble: Option<String>,
    #[serde(skip)]
    selected: BTreeSet<Id>,
    /// The pages of this person while the tutorial shows those that rustcut comes with. Until they are back nothing is saved.
    #[serde(skip)]
    own: Option<Box<Workspace>>,
    /// two panels side by side and their shares, before the tutorial has pulled at the edge between them
    #[serde(skip)]
    pulled: Option<[(TileId, f32); 2]>,
}

impl Default for Workspace {
    fn default() -> Self {
        Workspace {
            tabs: Page::ALL.map(|p| p.0.tab()).into(),
            known: Page::ALL.len(),
            at: 0,
            out: vec![],
            arranging: false,
            front: None,
            was: Default::default(),
            trouble: None,
            selected: BTreeSet::new(),
            own: None,
            pulled: None,
        }
    }
}

impl Page {
    fn tab(self) -> Tab {
        let name = Page::ALL.iter().find(|p| p.0 == self).unwrap().1;
        Tab { name: name.into(), base: Some(self), tree: None, gone: vec![] }
    }
}

struct Panes<'a> {
    ed: &'a mut Editor,
    screen: &'a mut Screen,
    arranging: bool,
    /// one that shall get a window of its own
    take_out: Option<Panel>,
}

/// Is there still a screen at this place? The second one can have been unplugged, and nobody finds a window there.
fn on_a_screen([_x, _y]: [f32; 2], _zoom: f32) -> bool {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct Point(i32, i32);
        #[link(name = "user32")]
        unsafe extern "system" {
            fn MonitorFromPoint(at: Point, flags: u32) -> *mut std::ffi::c_void;
        }
        let at = Point(((_x + 40.0) * _zoom) as i32, ((_y + 10.0) * _zoom) as i32);
        // SAFETY: only numbers go in, 0 asks for null when there is no screen
        return !unsafe { MonitorFromPoint(at, 0) }.is_null();
    }
    // elsewhere the system moves such a window to where one sees it
    #[cfg(not(windows))]
    true
}

enum Change {
    Copy,
    Move(usize),
    Reset,
    Remove,
}

/// where the mixer leaves the wish to be moved
pub fn move_mixer() -> egui::Id {
    egui::Id::unique("move mixer")
}

impl Workspace {
    pub fn load() -> Workspace {
        let s = std::fs::read(config_dir().join("workspace.json")).ok();
        let mut w = s.map_or_else(Workspace::default, |s| Workspace::read(&s));
        w.tidy();
        w.was = Was::now(&w);
        w
    }
    /// A page with something on it that this version does not know begins anew, the others stay as they are.
    fn read(text: &[u8]) -> Workspace {
        // the first versions had four pages and did not say so
        let Ok(mut v) = serde_json::from_slice::<serde_json::Value>(text) else { return Workspace::default() };
        if v.get("known").is_none() {
            v["known"] = 4.into();
        }
        for t in v["tabs"].as_array_mut().into_iter().flatten() {
            for part in ["tree", "base"] {
                if Tab::deserialize(&*t).is_err() {
                    t[part] = serde_json::Value::Null;
                }
            }
        }
        let mut w: Workspace = serde_json::from_value(v).unwrap_or_default();
        for (page, ..) in Page::ALL.into_iter().skip(w.known) {
            // where it stands when nobody moved anything
            let at = w.tabs.iter().rposition(|t| t.base.is_some()).map_or(0, |i| i + 1);
            w.at += (w.at >= at && !w.tabs.is_empty()) as usize;
            w.tabs.insert(at, page.tab());
        }
        w.known = Page::ALL.len();
        w
    }
    pub fn save(&mut self) {
        if self.own.is_some() {
            return;
        }
        // pages that both windows still have are looked at one by one
        let pages: Lists = |_, w, t, m| {
            let same = w.len() == t.len() && w.len() == m.len();
            same.then(|| w.iter().zip(t).zip(m).map(|((w, t), m)| merge(w, t, m, 1, |_, _, _, _| None)).collect())
        };
        let mut was = std::mem::take(&mut self.was);
        if let Err(e) = was.save(&config_dir().join("workspace.json"), self, pages) {
            self.trouble = Some(tf!("could not save the settings: {e}"));
        }
        self.was = was;
    }

    /// there is always a page to show
    fn tidy(&mut self) {
        if self.tabs.is_empty() {
            self.tabs.push(Page::Cut.tab());
        }
        self.at = self.at.min(self.tabs.len() - 1);
    }

    fn tree(&mut self) -> &mut Tree<Panel> {
        if self.tabs[self.at].tree.is_none() {
            let cut = self.tabs.iter().find(|t| t.base == Some(Page::Cut));
            let mut new = self.tabs[self.at].base.unwrap_or(Page::Cut).layout(cut.and_then(|t| t.tree.as_ref()));
            for p in cut.into_iter().flat_map(|t| &t.gone) {
                new.tiles.find_pane(p).into_iter().for_each(|id| new.tiles.set_visible(id, true));
            }
            self.tabs[self.at].tree = Some(new);
        }
        self.tabs[self.at].tree.as_mut().unwrap()
    }

    /// the keyframes panel, on this page or on the one that has it
    fn show_keys(&mut self) {
        let keys = |t: &Tile<Panel>| matches!(t, Tile::Pane(Panel::Keyframes));
        if self.tree().tiles.find_pane(&Panel::Keyframes).is_none()
            && let Some(i) = self.tabs.iter().position(|t| t.base == Some(Page::Animate))
        {
            self.at = i;
        }
        self.tree().make_active(|_, t| keys(t));
        self.save();
    }

    pub fn show(&mut self, ed: &mut Editor, screen: &mut Screen, ui: &mut Ui) {
        self.trouble.take().into_iter().for_each(|e| ed.complain(e));
        self.lend(ed.tutorial.tour.is_some());
        if std::mem::take(&mut ed.show_keys) {
            self.show_keys();
        }
        self.follow_selection(ed);
        self.pull(ed.tutorial.pull);
        let edge = self.edge().filter(|_| ed.tutorial.tour.is_some());
        if let Some(p) = ed.float_panel.take() {
            self.float(p, !self.is_out(p), ui.ctx());
        }
        self.hide_what_is_out();
        let mut panes = Panes { ed, screen, arranging: self.arranging, take_out: None };
        self.tree().ui(&mut panes, ui);
        let out = panes.take_out;
        self.windows(ed, screen, ui.ctx());
        out.into_iter().for_each(|p| self.float(p, true, ui.ctx()));
        if let Some((_, ids)) = edge {
            let [a, b] = ids.map(|id| self.tree().tiles.rect(id));
            let between = a.zip(b).map(|(a, b)| egui::Rect::from_x_y_ranges(a.right() - 4.0..=b.left() + 4.0, a.y_range()));
            between.into_iter().for_each(|r| tutorial::spot(ui, "edge", r));
        }
        if ui.data_mut(|d| d.remove_temp::<bool>(move_mixer())).is_some() {
            self.move_mixer();
            self.save();
        }
    }

    pub fn is_out(&self, panel: Panel) -> bool {
        self.out.iter().any(|o| o.panel == panel)
    }

    /// Into a window of its own, or back to where it was on every page.
    fn float(&mut self, panel: Panel, out: bool, ctx: &egui::Context) {
        if out && !self.is_out(panel) {
            let size =
                self.tree().tiles.find_pane(&panel).and_then(|id| self.tree().tiles.rect(id)).map_or(vec2(480.0, 360.0), |r| r.size());
            self.out.push(Out { panel, size: size.max(vec2(320.0, 240.0)).into(), at: None });
        } else if !out {
            self.out.retain(|o| o.panel != panel);
            for t in self.tabs.iter_mut().filter(|t| t.gone.contains(&panel)) {
                t.gone.retain(|p| *p != panel);
                if let Some(tree) = &mut t.tree
                    && let Some(id) = tree.tiles.find_pane(&panel)
                {
                    tree.tiles.set_visible(id, true);
                }
            }
        }
        self.save();
        ctx.request_repaint();
    }

    /// The place of a panel that is in its own window is closed on the open page, as if somebody had hidden it.
    fn hide_what_is_out(&mut self) {
        for panel in self.out.iter().map(|o| o.panel).collect::<Vec<_>>() {
            let tiles = &mut self.tree().tiles;
            if let Some(id) = tiles.find_pane(&panel).filter(|id| tiles.is_visible(*id)) {
                tiles.set_visible(id, false);
                self.tabs[self.at].gone.push(panel);
            }
        }
    }

    /// Draws the panels that have a window of their own. They are part of this picture, so they show the same moment as the rest.
    pub fn windows(&mut self, ed: &mut Editor, screen: &mut Screen, ctx: &egui::Context) {
        if let Some(p) = self.front.take() {
            ctx.send_viewport_cmd_to(window_of(p), egui::ViewportCommand::Focus);
        }
        let mut back = None;
        for o in &mut self.out {
            let panel = o.panel;
            let mut look = egui::ViewportBuilder::default()
                .with_title(tf!("{} - rustcut", t!(panel.name())))
                .with_inner_size(o.size)
                .with_min_inner_size([240.0, 160.0]);
            if let Some(at) = o.at.filter(|at| on_a_screen(*at, ctx.pixels_per_point())) {
                look = look.with_position(at);
            }
            ready_for(ctx, window_of(panel));
            ctx.show_viewport_immediate(window_of(panel), look, |ui, _| {
                let own = ui.ctx().clone();
                for a in keys::pressed(ed, &own) {
                    ed.act(a);
                }
                let files: Vec<_> = own.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
                if !files.is_empty() {
                    ed.import(files, None);
                }
                if panel == Panel::Player && ed.fullscreen {
                    preview::show(ed, screen, ui);
                } else {
                    let mut panes = Panes { ed, screen, arranging: false, take_out: None };
                    _ = panes.pane_ui(ui, TileId::from_u64(0), &mut o.panel);
                    let seen = own.input(|i| (i.viewport().inner_rect.map(|r| r.size()), i.viewport().outer_rect.map(|r| r.min)));
                    if let (Some(size), at) = seen {
                        (o.size, o.at) = (size.into(), at.map(|p| p.into()));
                    }
                }
                if own.input(|i| i.viewport().close_requested()) {
                    back = Some(panel);
                }
            });
        }
        if let Some(panel) = back {
            if panel == Panel::Player && ed.fullscreen {
                ed.act(Action::Fullscreen);
            }
            self.float(panel, false, ctx);
        }
    }

    fn lend(&mut self, on: bool) {
        match self.own.take() {
            None if on => {
                self.save();
                let own = std::mem::take(self);
                self.own = Some(Box::new(own));
            }
            Some(own) if !on => *self = *own,
            own => self.own = own,
        }
    }

    /// The player and the panel beside it, and what both are in.
    fn edge(&mut self) -> Option<(TileId, [TileId; 2])> {
        let t = &self.tree().tiles;
        let mut at = t.find_pane(&Panel::Player)?;
        loop {
            let up = t.parent_of(at)?;
            if let Some(Container::Linear(l)) = t.get_container(up)
                && l.dir == LinearDir::Horizontal
            {
                let seen: Vec<TileId> = l.children.iter().copied().filter(|c| t.is_visible(*c)).collect();
                let i = seen.iter().position(|c| *c == at)?.max(1);
                return Some((up, [seen[i - 1], *seen.get(i)?]));
            }
            at = up;
        }
    }

    /// Moves the edge beside the player by so many points, 0 puts it back.
    fn pull(&mut self, by: f32) {
        if by == 0.0 && self.pulled.is_none() {
            return;
        }
        let Some((up, ids)) = self.edge() else { return };
        let pulled = self.pulled;
        let tiles = &mut self.tree().tiles;
        let wide = tiles.rect(up).map_or(0.0, |r| r.width());
        let Some(Tile::Container(Container::Linear(l))) = tiles.get_mut(up) else { return };
        let was = pulled.unwrap_or_else(|| ids.map(|id| (id, l.shares[id])));
        let all: f32 = l.children.iter().map(|c| l.shares[*c]).sum();
        let by = by / wide.max(1.0) * all;
        l.shares.set_share(was[0].0, was[0].1 + by);
        l.shares.set_share(was[1].0, was[1].1 - by);
        self.pulled = (by != 0.0).then_some(was);
    }

    #[cfg(test)]
    pub fn is_in_front(&self, panel: Panel) -> bool {
        self.tabs[self.at].tree.as_ref().is_some_and(|t| t.tiles.find_pane(&panel).is_some_and(|id| t.active_tiles().contains(&id)))
    }
    #[cfg(test)]
    pub fn close(&mut self, panel: Panel) {
        let tree = self.tree();
        let id = tree.tiles.find_pane(&panel).unwrap();
        tree.tiles.set_visible(id, false);
    }
    /// Pages like those of somebody who has made rustcut their own.
    #[cfg(test)]
    pub fn mess_up(&mut self) {
        self.tabs.remove(3);
        self.tabs[0].name = "Mine".into();
        self.at = 1;
        let tree = self.tree();
        let id = |t: &Tree<Panel>, p| t.tiles.find_pane(&p).unwrap();
        let (library, timeline) = (id(tree, Panel::Library), id(tree, Panel::Timeline));
        tree.tiles.set_visible(library, false);
        tree.remove_recursively(timeline);
        add(tree, Panel::Timeline, Panel::Player, None);
        add(tree, Panel::History, Panel::Player, Some(0.3));
    }
    /// `below` in one place with `front`, which is seen.
    #[cfg(test)]
    pub fn stacked(below: Panel, front: Panel) -> Workspace {
        let mut w = Workspace::default();
        let tree = w.tree();
        let id = tree.tiles.find_pane(&below).unwrap();
        tree.remove_recursively(id);
        add(tree, below, front, None);
        let id = tree.tiles.find_pane(&front).unwrap();
        tree.make_active(|t, _| t == id);
        w
    }

    /// Brings Details to the front when a clip was clicked or added. Not while something is recorded, and not over the player or
    /// the timeline when that is where the mouse is. Details that somebody has closed stay closed, but for typing a text.
    fn follow_selection(&mut self, ed: &mut Editor) {
        let new = ed.sel.iter().any(|id| !self.selected.contains(id));
        self.selected = ed.sel.clone();
        let clicked = std::mem::take(&mut ed.clicked) || new && ed.ctx.input(|i| i.pointer.any_pressed() || i.pointer.any_released());
        if ed.recording() || ed.filming() {
            ed.focus_text &= self.tree().tiles.find_pane(&Panel::Details).is_some_and(|id| self.tree().active_tiles().contains(&id));
            return;
        }
        if !(clicked || ed.focus_text) || ed.sel.is_empty() {
            return;
        }
        let mouse = ed.ctx.input(|i| i.pointer.latest_pos());
        let tree = self.tree();
        let details = tree.tiles.find_pane(&Panel::Details);
        let Some(id) = details.filter(|id| tree.tiles.is_visible(*id)) else {
            if ed.focus_text {
                self.open(Panel::Details);
            }
            return;
        };
        let active = tree.active_tiles();
        if active.contains(&id) {
            return;
        }
        let works = |t: &TileId| matches!(tree.tiles.get_pane(t), Some(Panel::Player | Panel::Timeline));
        let here = |t: &TileId| mouse.is_some_and(|m| tree.tiles.rect(*t).is_some_and(|r| r.contains(m)));
        let under = active.iter().copied().find(|t| works(t) && here(t));
        let mut after = tree.clone();
        after.make_active(|t, _| t == id);
        if ed.focus_text || under.is_none_or(|u| after.active_tiles().contains(&u)) {
            *tree = after;
            self.save();
        }
    }

    /// for the profile in Discord. A page of one's own has a name that is nobody's business
    pub fn doing(&self) -> Doing {
        match self.tabs.get(self.at).and_then(|t| t.base) {
            Some(Page::Animate) => Doing::Animating,
            Some(Page::Sound) => Doing::Sound,
            Some(Page::Colour) => Doing::Colour,
            _ => Doing::Cutting,
        }
    }

    /// Shows a panel, placed beside the details, the library or the timeline, whichever it goes with.
    pub fn open(&mut self, panel: Panel) {
        if self.is_out(panel) {
            self.front = Some(panel);
            return;
        }
        let tree = self.tree();
        if tree.tiles.find_pane(&panel).is_none() {
            let at = match panel {
                Panel::Record | Panel::History | Panel::Scopes => Panel::Details,
                // next to the player, so both pictures can be compared
                Panel::Source | Panel::Prompter | Panel::Captions | Panel::Transcript | Panel::Template => Panel::Library,
                _ => Panel::Timeline,
            };
            add(tree, panel, at, None);
        }
        if let Some(id) = tree.tiles.find_pane(&panel) {
            tree.tiles.set_visible(id, true);
            tree.make_active(|t, _| t == id);
        }
        self.save();
    }

    /// between a place beside the player, where faders are long, and one under the timeline with room for many tracks
    fn move_mixer(&mut self) {
        let tree = self.tree();
        let Some(id) = tree.tiles.find_pane(&Panel::Mixer) else { return };
        let below = tree.tiles.parent_of(id).is_some_and(|p| {
            let around = tree.tiles.get_container(p);
            around.is_some_and(|c| {
                c.kind() == ContainerKind::Vertical && c.children().any(|c| tree.tiles.get_pane(c) == Some(&Panel::Timeline))
            })
        });
        tree.remove_recursively(id);
        tree.simplify(&SimplificationOptions::default());
        if below { add(tree, Panel::Mixer, Panel::Details, None) } else { add(tree, Panel::Mixer, Panel::Timeline, Some(0.6)) }
    }

    pub fn pages(&mut self, ui: &mut Ui) {
        let mut change = None;
        let mut all = egui::Rect::NOTHING;
        for i in 0..self.tabs.len() {
            let t = &self.tabs[i];
            let (name, on) = (t.shown(), self.at == i);
            let wide = ui.painter().layout_no_wrap(name.to_string(), theme::BODY, theme::TEXT).size().x + 24.0;
            let (rect, r) = ui.allocate_exact_size(vec2(wide, ui.max_rect().height()), Sense::click());
            r.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, &*name));
            tab(ui.painter(), rect, &r, &name, None, on);
            all = all.union(rect);
            let hint = Page::ALL.iter().find(|p| Some(p.0) == t.base).map_or(t!("Your own page"), |p| t!(p.2));
            let r = r.on_hover_text(tf!("{hint}\nRight click to change this page"));
            if r.clicked() {
                if t.base == Some(Page::Colour) && !on {
                    library::for_colour(ui);
                }
                self.at = i;
                self.save();
            }
            // typing a name must not close it
            let stay = egui::PopupCloseBehavior::CloseOnClickOutside;
            egui::Popup::context_menu(&r).close_behavior(stay).show(|ui| {
                if let Some(c) = self.page_menu(ui, i) {
                    change = Some((i, c));
                    ui.close();
                }
            });
        }
        tutorial::spot(ui, "pages", all);
        let plus = icon_button(ui, icons::PLUS, None, "Add a page");
        egui::Popup::menu(&plus).show(|ui| {
            if ui.button(t!("New page like this one")).clicked() {
                change = Some((self.at, Change::Copy));
            }
            for (page, name, hint) in Page::ALL {
                if !self.tabs.iter().any(|t| t.base == Some(page))
                    && ui.button(crate::lang::text_in("page", name)).on_hover_text(t!(hint)).clicked()
                {
                    self.tabs.push(page.tab());
                    self.at = self.tabs.len() - 1;
                    self.save();
                }
            }
        });
        if let Some((i, c)) = change {
            self.change(i, c);
            self.save();
        }
    }

    fn page_menu(&mut self, ui: &mut Ui, i: usize) -> Option<Change> {
        ui.set_min_width(180.0);
        let mut typed = self.tabs[i].shown().to_string();
        let name = egui::TextEdit::singleline(&mut typed).char_limit(24).desired_width(130.0);
        let name = ui.horizontal(|ui| [ui.weak(t!("Name")), ui.add(name)]).inner[1].clone();
        // ready to type, or the letters would be shortcuts
        if ui.memory(|m| m.focused().is_none()) && !name.lost_focus() {
            name.request_focus();
        }
        if name.changed() {
            self.tabs[i].name = typed;
            self.save();
        }
        if name.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            ui.close();
        }
        let count = self.tabs.len();
        let mut out = None;
        for (text, can, what) in [
            (t!("Move left"), i > 0, Change::Move(i.saturating_sub(1))),
            (t!("Move right"), i + 1 < count, Change::Move(i + 1)),
            (t!("New page like this one"), true, Change::Copy),
            (t!("Reset the layout"), self.tabs[i].base.is_some(), Change::Reset),
            (t!("Remove"), count > 1, Change::Remove),
        ] {
            if ui.add_enabled(can, egui::Button::new(text)).clicked() {
                out = Some(what);
            }
        }
        out
    }

    fn change(&mut self, i: usize, c: Change) {
        match c {
            Change::Copy => {
                self.at = i;
                let old = self.tree();
                // panels remember things by the id of their tree
                let id = egui::Id::unique(("workspace", std::time::SystemTime::now()));
                let tree = old.root.map_or_else(|| Tree::empty(id), |root| Tree::new(id, root, old.tiles.clone()));
                let taken = |n: &String| self.tabs.iter().any(|t| t.name == *n);
                let name = (1..).map(|n| format!("My page {n}")).find(|n| !taken(n)).unwrap();
                self.tabs.insert(i + 1, Tab { name, base: None, tree: Some(tree), gone: self.tabs[i].gone.clone() });
                self.at = i + 1;
            }
            Change::Move(to) => {
                self.tabs.swap(i, to);
                if self.at == i {
                    self.at = to;
                } else if self.at == to {
                    self.at = i;
                }
            }
            Change::Reset => (self.tabs[i].tree, self.tabs[i].gone) = (None, vec![]),
            Change::Remove => {
                self.tabs.remove(i);
                self.at -= (self.at > i) as usize;
            }
        }
        self.tidy();
    }

    /// the View menu: panels on and off, moving them, back to the original layout
    pub fn menu(&mut self, ui: &mut Ui) {
        for (panel, name) in Panel::ALL {
            let name = t!(name);
            let tree = self.tree();
            let id = tree.tiles.find_pane(&panel);
            let mut on = id.is_some_and(|id| tree.tiles.is_visible(id)) || self.is_out(panel);
            if ui.checkbox(&mut on, name).changed() {
                if self.is_out(panel) {
                    self.float(panel, false, ui.ctx());
                }
                let tree = self.tree();
                match id {
                    Some(id) => tree.tiles.set_visible(id, on),
                    None => match panel {
                        Panel::Captions | Panel::Transcript | Panel::Template => add(tree, panel, Panel::Library, None),
                        Panel::Scopes => add(tree, panel, Panel::Library, Some(0.45)),
                        Panel::Keyframes => add(tree, panel, Panel::Timeline, Some(0.55)),
                        _ => add(tree, panel, Panel::Details, None),
                    },
                }
                self.save();
            }
        }
        ui.separator();
        ui.menu_button(t!("In a window of its own"), |ui| {
            // the teleprompter has a button of its own for that
            for (panel, name) in Panel::ALL.into_iter().filter(|p| p.0 != Panel::Prompter) {
                let mut out = self.is_out(panel);
                if ui.checkbox(&mut out, t!(name)).on_hover_text(t!(OWN)).changed() {
                    self.float(panel, out, ui.ctx());
                    ui.close();
                }
            }
        });
        if ui.checkbox(&mut self.arranging, t!("Arrange panels")).on_hover_text(t!("Shows a header on every panel to drag it by")).changed()
        {
            self.save();
            ui.close();
        }
        if ui.add_enabled(self.tabs[self.at].base.is_some(), egui::Button::new(t!("Reset this page"))).clicked() {
            self.change(self.at, Change::Reset);
            self.save();
            ui.close();
        }
        if ui.button(t!("Reset all pages")).on_hover_text(t!("Brings back the pages rustcut comes with and removes your own")).clicked() {
            *self = Workspace { was: std::mem::take(&mut self.was), own: self.own.take(), ..Default::default() };
            self.save();
            ui.close();
        }
    }
}

const OWN: &str = "It can stand on another screen and is there on every page. Close the window to put it back";

/// Has to be called before the window `id` is shown, see `Gpu::new_window`.
pub fn ready_for(ctx: &egui::Context, id: egui::ViewportId) {
    if !ctx.input(|i| i.raw.viewports.contains_key(&id)) {
        Gpu::new_window();
    }
}

fn window_of(panel: Panel) -> egui::ViewportId {
    egui::ViewportId::from_hash_of(("panel", panel.name()))
}

/// A panel too narrow for its rows can be moved sideways, nothing is cut off for good.
fn at_least(ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)) {
    let least = inspector::NARROW + inspector::BAR;
    if ui.available_width() >= least {
        return add(ui);
    }
    egui::ScrollArea::horizontal().auto_shrink(false).show(ui, |ui| {
        ui.set_width(least);
        add(ui)
    });
}

impl Behavior<Panel> for Panes<'_> {
    fn pane_ui(&mut self, ui: &mut Ui, _: TileId, panel: &mut Panel) -> UiResponse {
        let ed = &mut *self.ed;
        ui.painter().rect_filled(ui.max_rect(), 0.0, theme::PANEL);
        tutorial::spot(ui, panel.name(), ui.max_rect());
        let (from, before) = (reach::from(ui), ed.reached);
        // keys act on the source or on the timeline, whichever was clicked last, or got the keyboard
        let clicked = ui.input(|i| i.pointer.any_pressed()) && ui.rect_contains_pointer(ui.max_rect()) || before == Some(*panel);
        ed.use_panel(ui.ctx(), *panel, clicked);
        if before == Some(*panel) {
            ed.keys.reached(*panel == Panel::Keyframes);
        }
        if clicked {
            match panel {
                Panel::Source => ed.source_focus = true,
                Panel::Timeline | Panel::Player => ed.source_focus = false,
                _ => {}
            }
        }
        let inside = |ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)| {
            Frame::new().inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| add(ui));
        };
        match panel {
            Panel::Library => inside(ui, &mut |ui| library::show(ed, ui)),
            Panel::Details => inside(ui, &mut |ui| at_least(ui, &mut |ui| inspector::show(ed, ui))),
            Panel::Mixer => inside(ui, &mut |ui| mixer::show(ed, ui)),
            Panel::Record => inside(ui, &mut |ui| at_least(ui, &mut |ui| record::show(ed, ui))),
            Panel::Loudness => inside(ui, &mut |ui| loudness::show(ed, ui)),
            Panel::Tones => inside(ui, &mut |ui| spectrum::show(ed, ui)),
            Panel::History => inside(ui, &mut |ui| history::show(ed, ui)),
            Panel::Prompter => inside(ui, &mut |ui| prompter::show(ed, ui)),
            Panel::Captions => inside(ui, &mut |ui| captions::show(ed, ui)),
            Panel::Transcript => inside(ui, &mut |ui| transcript::show(ed, ui)),
            Panel::Template => inside(ui, &mut |ui| templates::panel(ed, ui)),
            Panel::Scopes => {
                let screen = &*self.screen;
                inside(ui, &mut |ui| scopes::show(ed, screen, ui))
            }
            Panel::Source => source::show(ed, &self.screen.state, ui),
            Panel::Keyframes => keyframes::show(ed, ui),
            Panel::Timeline => timeline::show(ed, ui),
            Panel::Player => {
                egui::Panel::bottom("transport").show_separator_line(false).show(ui, |ui| transport::show(ed, ui));
                preview::show(ed, self.screen, ui);
            }
        }
        if reach::part(ui, from) {
            ed.reached = Some(*panel);
        } else if before == Some(*panel) {
            ed.reached = None;
        }
        UiResponse::None
    }
    fn tab_title_for_pane(&mut self, panel: &Panel) -> WidgetText {
        t!(panel.name()).into()
    }
    /// Several in one place are called what they are, and not "Vertical".
    fn tab_title_for_tile(&mut self, tiles: &Tiles<Panel>, id: TileId) -> WidgetText {
        title(tiles, id).into()
    }
    fn top_bar_right_ui(&mut self, tiles: &Tiles<Panel>, ui: &mut Ui, _: TileId, tabs: &Tabs, _: &mut f32) {
        let panel = tabs.active.and_then(|id| tiles.get_pane(&id)).filter(|_| self.arranging);
        if let Some(panel) = panel
            && icon_button(ui, icons::MONITOR, None, "In a window of its own").on_hover_text(t!(OWN)).clicked()
        {
            self.take_out = Some(*panel);
        }
    }
    fn is_tab_closable(&self, _: &Tiles<Panel>, _: TileId) -> bool {
        self.arranging
    }
    fn simplification_options(&self) -> SimplificationOptions {
        SimplificationOptions { all_panes_must_have_tabs: self.arranging, ..Default::default() }
    }
    fn gap_width(&self, _: &egui::Style) -> f32 {
        3.0
    }
    fn tab_bar_height(&self, _: &egui::Style) -> f32 {
        theme::BAR
    }
    fn min_size(&self) -> f32 {
        120.0
    }
    fn tab_bar_color(&self, _: &egui::Visuals) -> Color32 {
        theme::BACK
    }
    fn tab_bg_color(&self, _: &egui::Visuals, _: &Tiles<Panel>, _: TileId, s: &TabState) -> Color32 {
        if s.active { theme::PANEL } else { theme::BACK }
    }
    fn tab_text_color(&self, _: &egui::Visuals, _: &Tiles<Panel>, _: TileId, s: &TabState) -> Color32 {
        if s.active { theme::TEXT } else { theme::DIM }
    }
    fn tab_outline_stroke(&self, _: &egui::Visuals, _: &Tiles<Panel>, _: TileId, _: &TabState) -> Stroke {
        Stroke::NONE
    }
}

#[test]
fn pages() {
    let has = |w: &mut Workspace, p: Panel| w.tree().tiles.find_pane(&p).is_some();
    let mut w = Workspace::default();
    let cut = [Panel::Library, Panel::Player, Panel::Details, Panel::Timeline];
    assert!(cut.iter().all(|p| has(&mut w, *p)));
    let library = w.tree().tiles.find_pane(&Panel::Library).unwrap();
    w.tree().tiles.set_visible(library, false);
    for (i, new) in [(4, Panel::Scopes), (2, Panel::Keyframes), (3, Panel::Mixer)] {
        w.at = i;
        assert!(has(&mut w, new) && cut.iter().all(|p| has(&mut w, *p)), "{new:?}");
        if i == 4 {
            continue;
        }
        assert!(!w.tree().is_visible(library));
        let mixer = w.tree().tiles.find_pane(&new).unwrap();
        assert!(w.tree().active_tiles().contains(&mixer) || i == 2);
    }
    let place = |w: &mut Workspace| {
        let t = &w.tree().tiles;
        let around = t.parent_of(t.find_pane(&Panel::Mixer).unwrap()).unwrap();
        t.get_container(around).unwrap().kind()
    };
    for kind in [ContainerKind::Tabs, ContainerKind::Vertical, ContainerKind::Tabs, ContainerKind::Vertical] {
        assert_eq!(place(&mut w), kind);
        w.move_mixer();
        assert!(cut.iter().all(|p| has(&mut w, *p)));
    }
    w.change(3, Change::Copy);
    assert_eq!((w.at, w.tabs.len()), (4, 6));
    assert!(w.tabs[3].tree.as_ref().unwrap().id() != w.tabs[4].tree.as_ref().unwrap().id());
    w.change(4, Change::Move(3));
    assert_eq!((w.at, w.tabs[3].base), (3, None));
    let mut w: Workspace = serde_json::from_slice(&serde_json::to_vec(&w).unwrap()).unwrap();
    assert!((w.at, w.tabs.len()) == (3, 6) && has(&mut w, Panel::Mixer));
    let mut old = serde_json::to_value(&w).unwrap();
    old.as_object_mut().unwrap().remove("known");
    old["tabs"].as_array_mut().unwrap().retain(|t| t["base"] != "Colour");
    let mut new = Workspace::read(old.to_string().as_bytes());
    assert_eq!((new.at, new.tabs.len(), new.tabs[5].base), (3, 6, Some(Page::Colour)));
    new.change(5, Change::Remove);
    let again = Workspace::read(&serde_json::to_vec(&new).unwrap());
    assert_eq!((again.at, again.tabs.len()), (3, 5));
    let mut odd = serde_json::to_value(&w).unwrap();
    let mine = odd["tabs"].as_array().unwrap().iter().position(|t| t["base"] == "Sound").unwrap();
    odd["tabs"][0]["tree"] = serde_json::from_str(&odd["tabs"][0]["tree"].to_string().replace("\"Timeline\"", "\"Hologram\"")).unwrap();
    odd["tabs"][0]["name"] = "Mine".into();
    odd["tabs"][mine]["base"] = "Dreams".into();
    let read = Workspace::read(odd.to_string().as_bytes());
    assert_eq!((read.tabs.len(), &read.tabs[0].name[..], read.tabs[0].tree.is_none(), read.tabs[mine].base), (6, "Mine", true, None));
    assert!(read.tabs[3].tree.as_ref() == w.tabs[3].tree.as_ref() && read.tabs[3].tree.is_some());
    (0..9).for_each(|_| w.change(0, Change::Remove));
    assert!(w.tabs.len() == 1 && !w.tree().is_empty());
}

#[test]
fn a_page_with_one_more_panel_shows_it_also_behind_captions() {
    let mut w = Workspace::default();
    w.open(Panel::Captions);
    let seen = |w: &mut Workspace| {
        let t = w.tree();
        let all = t.active_tiles();
        [Panel::Library, Panel::Captions, Panel::Scopes].map(|p| t.tiles.find_pane(&p).is_some_and(|id| all.contains(&id)))
    };
    assert_eq!(seen(&mut w), [false, true, false]);
    w.at = 4;
    assert_eq!(seen(&mut w), [true, false, true], "the scopes are below, with the looks and effects in front");
    let t = &w.tree().tiles;
    let host = t.parent_of(t.find_pane(&Panel::Library).unwrap()).unwrap();
    let names: Vec<String> = t.get_container(host).unwrap().children().map(|c| title(t, *c)).collect();
    assert_eq!(names.iter().map(|n| &n[..]).collect::<BTreeSet<_>>(), ["Captions", "Library"].into());
    w.open(Panel::Source);
    let t = &w.tree().tiles;
    assert_eq!(t.parent_of(t.find_pane(&Panel::Source).unwrap()), Some(host));
}

#[test]
fn a_panel_in_its_own_window_comes_back_to_its_place_on_every_page() {
    let ctx = egui::Context::default();
    let mut w = Workspace::default();
    let seen = |w: &mut Workspace, p| {
        let t = w.tree();
        t.tiles.find_pane(&p).is_some_and(|id| t.tiles.is_visible(id))
    };
    // on this page somebody does not want to see it anyway
    w.at = 1;
    let id = w.tree().tiles.find_pane(&Panel::Player).unwrap();
    w.tree().tiles.set_visible(id, false);
    w.at = 0;
    let before = w.tree().tiles.clone();
    w.float(Panel::Player, true, &ctx);
    for at in [0, 1, 4] {
        w.at = at;
        w.hide_what_is_out();
        assert!(!seen(&mut w, Panel::Player) && seen(&mut w, Panel::Timeline), "page {at}");
    }
    let mut w = Workspace::read(&serde_json::to_vec(&w).unwrap());
    assert!(w.is_out(Panel::Player));
    // it is there already, nothing is added to the page
    w.open(Panel::Player);
    assert!(!seen(&mut w, Panel::Player));
    w.float(Panel::Player, false, &ctx);
    assert_eq!([0, 1, 4].map(|at| (w.at = at, seen(&mut w, Panel::Player)).1), [true, false, true]);
    w.at = 0;
    assert!(w.tree().tiles == before && w.tabs.iter().all(|t| t.gone.is_empty()));
}
