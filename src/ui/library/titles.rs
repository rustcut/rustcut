//! Ready texts that move: names, titles, credits. Each is a few ordinary clips in one group, and whoever types writes over them.
use crate::lang::sample;
use crate::model::*;
use crate::render::roll_of;
use crate::ui::widgets::{CARD_NAME, Card, grid};
use crate::ui::{Editor, theme};
use eframe::egui::{self, Color32, ColorImage, Painter, Rect, TextureHandle, Ui, pos2};
use std::collections::HashMap;

pub struct Title {
    pub name: &'static str,
    pub search: &'static str,
    secs: f64,
    /// what the card shows of the video: the middle, from -0.5 to 0.5, and how much larger
    seen: [f32; 3],
    make: fn(&mut Make),
}
const LEFT: [f32; 3] = [-0.27, 0.31, 2.5];
const LOW: [f32; 3] = [0.0, 0.31, 2.5];
const MIDDLE: [f32; 3] = [0.0, 0.0, 1.35];

/// Ready texts by their kinds, in the order they are shown
pub const TITLES: [Title; 14] = [
    Title { name: "Name with a line", search: "lower third who person interview", secs: 5.0, seen: LEFT, make: with_a_line },
    Title { name: "Name on a bar", search: "lower third who person news", secs: 5.0, seen: LOW, make: on_a_bar },
    Title { name: "Typed name", search: "lower third typewriter person", secs: 5.0, seen: LEFT, make: typed },
    Title { name: "Big title", search: "intro opening film", secs: 5.0, seen: MIDDLE, make: big },
    Title { name: "Falling letters", search: "bounce drop fun intro", secs: 4.0, seen: MIDDLE, make: falling },
    Title { name: "Decoded", search: "scramble hacker matrix random tech code", secs: 5.0, seen: MIDDLE, make: decoded },
    Title { name: "Counting up", search: "counter count up statistics subscribers views money", secs: 5.0, seen: MIDDLE, make: number },
    Title { name: "Running clock", search: "timer stopwatch time seconds minutes count up font", secs: 10.0, seen: MIDDLE, make: clock_up },
    Title {
        name: "Time left",
        search: "timer countdown clock seconds minutes count down font",
        secs: 10.0,
        seen: MIDDLE,
        make: clock_down,
    },
    Title { name: "Chapter", search: "section part episode heading", secs: 4.0, seen: [0.0, 0.0, 1.5], make: chapter },
    Title { name: "Word by word", search: "quote saying lines", secs: 5.0, seen: MIDDLE, make: quote },
    Title { name: "Chat", search: "message bubble messenger sms phone talk", secs: 6.0, seen: [0.0, 0.0, 1.5], make: chat },
    Title { name: "Two messages", search: "chat message bubble faq interview", secs: 5.0, seen: MIDDLE, make: answer },
    Title { name: "Credits", search: "credit roll end names cast crew scroll", secs: 0.0, seen: [0.0, 0.0, 1.6], make: credits },
];

const ACCENT: [u8; 4] = [255, 196, 60, 255];
const DARK: [u8; 4] = [18, 19, 20, 255];
const PALE: [u8; 4] = [255, 255, 255, 205];

/// Puts a title together. Places are parts of the canvas from its top left corner, sizes are those of a text on a canvas of 16:9
/// and get smaller on a narrow one.
struct Make {
    p: Project,
    len: i64,
    out: Vec<Clip>,
    /// which of them begin or end at a place across the canvas, whatever their words are
    pinned: Vec<(usize, f32)>,
}

impl Make {
    fn wide(&self) -> f32 {
        self.p.w as f32 / self.p.h as f32
    }
    fn k(&self) -> f32 {
        (self.wide() / (16.0 / 9.0)).min(1.0).sqrt()
    }
    /// how high `size` pixels of a text are, as a part of the canvas
    fn high(&self, size: f32) -> f32 {
        size * self.k() / 1080.0
    }
    fn motion(&self, kind: MotionKind, secs: f64, wait: f64) -> Motion {
        let frames = |s: f64| (s * self.p.fps.f64()).round() as i64;
        Motion { len: frames(secs).max(1), wait: frames(wait), ..Motion::new(kind, self.p.fps) }
    }
    fn put(&mut self, kind: Kind, at: [f32; 2], coming: Motion, going: Motion) -> &mut Clip {
        let mut c = Clip::new(0, kind, 0, self.len);
        (c.anim(Param::X).v, c.anim(Param::Y).v) = (at[0] - 0.5, at[1] - 0.5);
        (c.anim_in, c.anim_out) = (vec![coming], vec![going]);
        self.out.push(c);
        self.out.last_mut().expect("it was just put there")
    }
    /// `at` is its middle. Smaller when a line of it would not fit across the video.
    fn text(&mut self, words: &str, at: [f32; 2], look: TextStyle, coming: Motion) -> &mut Clip {
        let going = self.motion(MotionKind::Fade, 0.4, 0.0);
        let letters = words.lines().map(|l| l.chars().count()).max().unwrap_or(1).max(1) as f32;
        // capitals of a bold font are this wide
        let most = 0.88 * 1080.0 * self.wide() / letters / if look.bold { 0.78 } else { 0.62 };
        let size = (look.size * self.k()).min(if look.wide.is_none() { most } else { f32::MAX });
        let look = TextStyle { text: words.into(), size, ..look };
        self.put(Kind::Text(look), at, coming, going)
    }
    /// a line of words that begins at `at`
    fn line(&mut self, words: &str, at: [f32; 2], look: TextStyle, coming: Motion) -> &mut Clip {
        self.pinned.push((self.out.len(), at[0]));
        self.text(words, at, TextStyle { align: -1, ..look }, coming)
    }
    /// a box without a line around it
    fn bar(&mut self, [l, t, r, b]: [f32; 4], colour: [u8; 4], coming: Motion, going: Motion) {
        let wide = self.wide();
        // stays English
        let shape = ShapePreset::find("Rectangle").expect("it is in the table");
        let mut c = shape.drawn(self.p.fps, [l * wide, t], [r * wide, b], false, wide);
        if let Some(s) = c.shape_mut() {
            s.set("colour", colour.map(|v| v as f32 / 255.0));
        }
        (c.len, c.anim_in, c.anim_out) = (self.len, vec![coming], vec![going]);
        self.out.push(c);
    }
    /// how far down a name stands: over what the apps for short videos write there
    fn low(&self) -> f32 {
        if self.wide() < 0.8 { 0.68 } else { 0.8 }
    }
}

/// A column of messages that pop in one after the other out of the corner where their tail is, every second one from the right.
fn messages(m: &mut Make, words: &[String], size: f32, every: f64) {
    const GREY: [u8; 4] = [233, 233, 238, 255];
    const BLUE: [u8; 4] = [30, 122, 245, 255];
    let half = 0.88f32.min(1.15 / m.wide()) / 2.0;
    let step = m.high(size) * 2.6;
    let first = 0.5 - step * (words.len() - 1) as f32 / 2.0;
    for (i, words) in words.iter().enumerate() {
        let right = i % 2 == 1;
        let way = if right { 1.0 } else { -1.0 };
        let (behind, back, color) = if right { (Behind::BUBBLE_RIGHT, BLUE, [255; 4]) } else { (Behind::BUBBLE, GREY, DARK) };
        let look = TextStyle { behind, back: Some(back), color, align: way as i8, ..look(size, false) };
        let (pop, late) = (m.motion(MotionKind::Pop, 0.4, 0.0), (i as f64 * every * m.p.fps.f64()).round() as i64);
        m.pinned.push((m.out.len(), 0.5 + way * half));
        let c = m.text(words, [0.5, first + step * i as f32], look, Motion { strength: 0.6, ..pop });
        (c.anim(Param::AnchorX).v, c.anim(Param::AnchorY).v) = (way, 1.0);
        (c.start, c.len) = (late, c.len - late);
    }
}

fn chat(m: &mut Make) {
    let words = [sample("Are you there?"), sample("Yes, what's up?"), sample("The video is done"), sample("Let's see it")];
    messages(m, &words, 56.0, 1.0);
}

fn answer(m: &mut Make) {
    messages(m, &[sample("How long did it take?"), sample("Three days and a lot of coffee")], 72.0, 1.4);
}

fn look(size: f32, bold: bool) -> TextStyle {
    TextStyle { size, bold, ..Default::default() }
}
fn soft(size: f32, bold: bool) -> TextStyle {
    TextStyle { shadow: 8.0, ..look(size, bold) }
}
fn from(side: Side, m: Motion) -> Motion {
    Motion { side, ..m }
}
fn each(each: Each, m: Motion) -> Motion {
    Motion { each, ..m }
}

fn with_a_line(m: &mut Make) {
    let (y, k) = (m.low(), m.high(1.0));
    let (coming, going) = (m.motion(MotionKind::Wipe, 0.5, 0.0), m.motion(MotionKind::Wipe, 0.4, 0.0));
    let wide = 8.0 * k / m.wide();
    m.bar([0.07, y - 50.0 * k, 0.07 + wide, y + 66.0 * k], ACCENT, from(Side::Down, coming), from(Side::Down, going));
    let x = 0.07 + 4.0 * wide;
    let name = m.motion(MotionKind::LettersRise, 0.9, 0.2);
    m.line(&sample("Your name"), [x, y - 16.0 * k], soft(72.0, true), each(Each::Word, name));
    let what = m.motion(MotionKind::Rise, 0.6, 0.45);
    m.line(&sample("What they do"), [x, y + 46.0 * k], TextStyle { color: PALE, ..soft(40.0, false) }, what);
}

/// two boxes in the middle, so they stay under their words however long these get
fn on_a_bar(m: &mut Make) {
    let (y, k) = (m.low(), m.high(1.0));
    let mut tag = |words: &str, y: f32, size: f32, colour: [u8; 4], wait: f64| {
        let (coming, going) = (m.motion(MotionKind::Wipe, 0.5, wait), m.motion(MotionKind::Wipe, 0.4, 0.2 - wait));
        let look = TextStyle { color: DARK, back: Some(colour), ..look(size, true) };
        m.text(words, [0.5, y], look, coming).anim_out = vec![from(Side::Right, going)];
    };
    tag(&sample("Your name"), y - 32.0 * k, 72.0, [255; 4], 0.0);
    tag(&sample("What they do"), y + 64.0 * k, 36.0, ACCENT, 0.2);
}

fn typed(m: &mut Make) {
    let (y, k) = (m.low(), m.high(1.0));
    let name = m.motion(MotionKind::Typewriter, 1.0, 0.0);
    m.line(&sample("Your name"), [0.07, y - 16.0 * k], soft(72.0, true), name);
    let what = m.motion(MotionKind::Typewriter, 1.0, 0.8);
    m.line(&sample("What they do"), [0.07, y + 46.0 * k], TextStyle { color: ACCENT, ..soft(40.0, false) }, what);
}

fn big(m: &mut Make) {
    let k = m.high(1.0);
    let small = m.motion(MotionKind::Rise, 0.7, 0.0);
    m.text(&sample("A film by you"), [0.5, 0.5 - 140.0 * k], TextStyle { color: ACCENT, ..soft(48.0, false) }, small);
    let title = m.motion(MotionKind::LettersRise, 1.3, 0.2);
    let c = m.text(&sample("BIG TITLE"), [0.5, 0.5], soft(200.0, true), title);
    let len = c.len;
    c.anim_loop.push(Motion { len, strength: 0.25, ..Motion::new(MotionKind::SlowIn, Fps { num: 30, den: 1 }) });
}

fn falling(m: &mut Make) {
    let title = m.motion(MotionKind::LettersBounce, 1.8, 0.0);
    m.text(&sample("Here we go"), [0.5, 0.5], soft(180.0, true), title);
}

fn decoded(m: &mut Make) {
    let k = m.high(1.0);
    let title = m.motion(MotionKind::Scramble, 1.8, 0.0);
    let c = m.text(&sample("TOP SECRET"), [0.5, 0.5 - 20.0 * k], soft(160.0, true), title);
    c.anim_out = c.anim_in.clone();
    let line = m.motion(MotionKind::Scramble, 1.5, 0.6);
    let c = m.text(&sample("Nobody should read this"), [0.5, 0.5 + 108.0 * k], TextStyle { color: ACCENT, ..soft(52.0, false) }, line);
    c.anim_out = vec![Motion { wait: 0, ..c.anim_in[0].clone() }];
}

fn number(m: &mut Make) {
    let k = m.high(1.0);
    let count = m.motion(MotionKind::Counter, 2.5, 0.0);
    let pop = m.motion(MotionKind::ZoomIn, 0.5, 0.0);
    let words = if crate::lang::now().point == "," { "1\u{a0}250\u{a0}000" } else { "1,250,000" };
    m.text(words, [0.5, 0.5 - 30.0 * k], soft(210.0, true), count).anim_in.push(pop);
    let what = m.motion(MotionKind::Rise, 0.7, 0.4);
    m.text(&sample("views in a week"), [0.5, 0.5 + 115.0 * k], TextStyle { color: ACCENT, ..soft(60.0, false) }, what);
}

/// a text that counts as long as it is there
fn clock(m: &mut Make, words: &str, from: f64) {
    let count = Motion { len: m.len, ease: Ease::Linear, from, ..m.motion(MotionKind::Counter, 1.0, 0.0) };
    m.text(words, [0.5; 2], soft(210.0, true), count).anim_out.clear();
}
fn clock_up(m: &mut Make) {
    clock(m, "0:10", 0.0);
}
fn clock_down(m: &mut Make) {
    clock(m, "0:00", 10.0);
}

fn chapter(m: &mut Make) {
    let (k, wide) = (m.high(1.0), 180.0 * m.high(1.0) / m.wide());
    let part = m.motion(MotionKind::Rise, 0.6, 0.0);
    m.text(&sample("Chapter 1"), [0.5, 0.5 - 90.0 * k], TextStyle { color: ACCENT, ..soft(52.0, false) }, part);
    let (coming, going) = (m.motion(MotionKind::Curtain, 0.7, 0.15), m.motion(MotionKind::Curtain, 0.4, 0.0));
    m.bar([0.5 - wide, 0.5 - 45.0 * k, 0.5 + wide, 0.5 - 41.0 * k], [255; 4], coming, going);
    let name = m.motion(MotionKind::LettersRise, 1.0, 0.3);
    m.text(&sample("How it began"), [0.5, 0.5 + 25.0 * k], soft(110.0, true), each(Each::Word, name));
}

fn quote(m: &mut Make) {
    let words = m.motion(MotionKind::LettersRise, 2.5, 0.0);
    let look = TextStyle { wide: Some(0.8), ..soft(110.0, true) };
    m.text(&sample("Say something here\nthat people will remember"), [0.5, 0.5], look, each(Each::Word, words));
}

/// they last as long as they take, see `clips`
fn credits(m: &mut Make) {
    let words = sample("Director\nAnn Lee\n\nCamera\nBen Ford\n\nMusic\nCleo Park\n\nThank you for watching");
    let still = m.motion(MotionKind::Fade, 0.1, 0.0);
    let roll = m.motion(MotionKind::Credits, 1.0, 0.0);
    let c = m.text(&words, [0.5; 2], look(60.0, true), still);
    if let Kind::Text(s) = &mut c.kind {
        s.set_as_credits();
    }
    (c.anim_in, c.anim_out, c.anim_loop) = (vec![], vec![], vec![roll]);
}

/// Clips that belong together, dragged from the library or added with a click. The lowest one comes first, and the others start as
/// much later as theirs say.
pub struct Together(pub Vec<Clip>);

impl Together {
    /// Put the others over the first one, which lies on the timeline already. Returns the one to type into.
    pub fn join(&self, p: &mut Project, first: Id) -> Id {
        let Some(start) = p.clip(first).map(|c| c.start) else { return first };
        let mut ids = vec![first];
        for c in &self.0[1..] {
            let id = p.id();
            p.place_on_top(Clip { id, start: start + c.start, ..c.clone() });
            ids.push(id);
        }
        if ids.len() > 1 {
            let group = Some(p.id());
            ids.iter().for_each(|id| p.clip_mut(*id).into_iter().for_each(|c| c.group = group));
        }
        let size = |c: &Clip| if let Kind::Text(s) = &c.kind { s.size } else { 0.0 };
        let largest = (0..ids.len()).rev().max_by(|a, b| size(&self.0[*a]).total_cmp(&size(&self.0[*b])));
        largest.map_or(first, |i| ids[i])
    }
}

/// how fast credits go when nobody has said it, in pixels of the project per frame: eight seconds from one edge to the other
pub fn calm(p: &Project) -> f32 {
    (p.h as f64 / 8.0 / p.fps.f64()).round().max(1.0) as f32
}

/// The clips of a title for the open timeline, without ids.
pub fn clips(ed: &mut Editor, title: &Title) -> Together {
    let p = Project { w: ed.p.w, h: ed.p.h, fps: ed.p.fps, ..Default::default() };
    let len = (title.secs * p.fps.f64()).round().max(1.0) as i64;
    let mut m = Make { p, len, out: vec![], pinned: vec![] };
    (title.make)(&mut m);
    for (i, x) in &m.pinned {
        let half = ed.renderer.natural(&m.p, &m.out[*i]).0 / m.p.w as f32 / 2.0;
        let side = if let Kind::Text(s) = &m.out[*i].kind { s.align as f32 } else { 0.0 };
        m.out[*i].anim(Param::X).v = x - 0.5 - side * half;
    }
    for c in m.out.iter_mut().filter(|c| c.rolls()) {
        let (far, _) = roll_of(&m.p, c, &c.anim_loop[0], 0.0, ed.renderer.natural(&m.p, c));
        c.len = (far / calm(&m.p)).ceil() as i64;
        c.anim_loop[0].len = c.len;
    }
    Together(m.out)
}

/// at the playhead, ready to type
pub fn put(ed: &mut Editor, title: &Title) {
    let (new, start) = (clips(ed, title), ed.head());
    let p = ed.edit();
    let id = p.id();
    p.place_on_top(Clip { id, start, ..new.0[0].clone() });
    let id = new.join(p, id);
    (ed.sel, ed.focus_text) = ([id].into(), true);
}

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let mut add = None;
    let mut left = 1;
    grid(ui, TITLES.len(), 104.0, |w| (w * 9.0 / 16.0).round() + CARD_NAME, &mut |ui, i, rect| {
        let title = &TITLES[i];
        let card = Card::new(ui, rect, t!(title.name));
        let tex = picture(ed, ui, title, card.over, &mut left);
        let draw = |paint: &Painter, r: Rect| {
            let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            tex.iter().for_each(|t| _ = paint.image(t.id(), r, all, Color32::WHITE));
        };
        ui.painter().rect_filled(card.pic, theme::ROUND, theme::STAGE);
        if card.over {
            super::text::behind(ed, ui.painter(), card.pic);
        }
        draw(ui.painter(), card.pic);
        if card.plus(ui, ed.settings.one_click, "Add at the playhead") {
            add = Some(title);
        }
        card.drag(ui, clips(ed, title), t!(title.name), |paint, r| {
            paint.rect_filled(r, theme::ROUND, theme::STAGE);
            draw(paint, r)
        });
    });
    if let Some(title) = add {
        put(ed, title);
    }
}

const CARD: (u32, u32) = (320, 180);

/// a timeline with only this in it, and how long that is
fn film(ed: &mut Editor, title: &Title) -> (Project, i64) {
    let own = std::mem::replace(&mut ed.p, Project { magnetic: false, ..Default::default() }.into());
    let mut new = clips(ed, title);
    let [x, y, k] = title.seen;
    for c in &mut new.0 {
        (c.anim(Param::X).v, c.anim(Param::Y).v) = ((c.get(Param::X, 0.0) - x) * k, (c.get(Param::Y, 0.0) - y) * k);
        c.anim(Param::Scale).v *= k;
    }
    let mut p = (*std::mem::replace(&mut ed.p, own)).clone();
    let id = p.id();
    let len = new.0[0].len;
    p.place_on_top(Clip { id, ..new.0[0].clone() });
    new.join(&mut p, id);
    (p, len)
}

/// The picture of a card. Under the mouse it plays, None while others are drawn.
pub fn picture(ed: &mut Editor, ui: &Ui, title: &'static Title, over: bool, left: &mut u32) -> Option<TextureHandle> {
    let id = egui::Id::unique(("titles", crate::lang::now().code));
    let mut all: HashMap<&'static str, TextureHandle> = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let since = id.with(title.name);
    let start = if over {
        let now = ui.input(|i| i.time);
        Some(ui.data_mut(|d| *d.get_temp_mut_or(since, now)))
    } else {
        ui.data_mut(|d| d.remove_temp::<f64>(since));
        None
    };
    let done = all.get(title.name).cloned();
    if done.is_some() && !over {
        return done;
    }
    if done.is_none() {
        if *left == 0 {
            ui.ctx().request_repaint();
            return None;
        }
        *left -= 1;
    }
    let (p, len) = film(ed, title);
    let frame = match start.filter(|_| done.is_some()) {
        Some(from) => ((ui.input(|i| i.time) - from) * p.fps.f64()) as i64 % (len + 10),
        None => len / 2,
    };
    let f = ed.renderer.project_picture(&p, frame, CARD);
    let image = ColorImage::from_rgba_premultiplied([f.w as usize, f.h as usize], &f.data);
    // one more that all cards under the mouse share
    let name = if done.is_some() { "" } else { title.name };
    let tex = match all.get(name).cloned() {
        Some(mut t) => {
            t.set(image, Default::default());
            t
        }
        None => ui.ctx().load_texture("title", image, Default::default()),
    };
    all.insert(name, tex.clone());
    ui.data_mut(|d| d.insert_temp(id, all));
    if done.is_some() {
        ui.ctx().request_repaint();
    }
    Some(tex)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Gpu, Renderer, place};

    fn editor(size: (u32, u32), fps: u32) -> Editor {
        let r = Renderer::new(Gpu::headless().unwrap());
        let mut ed = Editor::new(egui::Context::default(), r);
        ed.p = Project { w: size.0, h: size.1, fps: Fps { num: fps, den: 1 }, magnetic: false, ..Default::default() }.into();
        ed.base = ed.p.clone();
        ed
    }

    #[test]
    fn titles_fit_every_shape_of_a_video() {
        // all of them at once, for whoever translates
        let mut broken = vec![];
        for lang in &crate::lang::ALL {
            crate::lang::speak(lang.code);
            for size in [(1920, 1080), (1080, 1920), (1080, 1080), (2560, 1080)] {
                let mut ed = editor(size, 60);
                for title in &TITLES {
                    let what = format!("{} at {size:?} in {}", title.name, lang.code);
                    let before = ed.p.tracks.iter().flat_map(|t| &t.clips).count();
                    put(&mut ed, title);
                    let mut p = (*ed.p).clone();
                    let new: Vec<Clip> = p.tracks.iter().flat_map(|t| &t.clips).cloned().collect();
                    let main = p.clip(*ed.sel.first().unwrap()).unwrap().clone();
                    let mine: Vec<&Clip> =
                        new.iter().filter(|c| c.id == main.id || main.group.is_some() && c.group == main.group).collect();
                    assert_eq!(new.len(), before + mine.len(), "{what}: all of it is one group");
                    assert!(main.words().is_some() && ed.focus_text, "{what}: one types over it");
                    for c in mine.iter().filter(|c| !c.rolls()) {
                        let canvas = (size.0 as f32, size.1 as f32);
                        let u = place(c, 90.0, &[], ed.renderer.natural(&p, c), canvas);
                        let (a, b) = (u.at(0.0, 0.0), u.at(1.0, 1.0));
                        if let Kind::Text(s) = &c.kind
                            && s.wide.is_none()
                        {
                            let last = ed.renderer.places(&p, c).last().map_or(0, |l| l.line);
                            if last + 1 != s.text.lines().count() {
                                broken.push(format!("{what}: {}", s.text));
                            }
                        }
                        assert!(a[0] > 0.0 && a[1] > 0.0 && b[1] < canvas.1 && b[0] < canvas.0, "{what}: {a:?} {b:?}");
                    }
                    let was = p.clone();
                    p.check().unwrap();
                    assert!(p.tracks == was.tracks, "{what} keeps to the limits");
                }
            }
        }
        crate::lang::speak("en");
        assert!(broken.is_empty(), "these do not fit into their lines: {broken:#?}");
    }

    #[test]
    fn credits_are_gone_with_the_last_frame() {
        let mut ed = editor((1920, 1080), 30);
        put(&mut ed, TITLES.last().unwrap());
        let p = ed.p.clone();
        let c = p.clip(*ed.sel.first().unwrap()).unwrap();
        let (far, step) = roll_of(&p, c, &c.anim_loop[0], 0.0, ed.renderer.natural(&p, c));
        assert_eq!(step, calm(&p));
        assert!((0.0..step).contains(&(step * c.len as f32 - far)), "{far} in {} frames", c.len);
        // while somebody writes on them they stand still in the middle
        ed.focus_text = false;
        ed.typing = None;
        let field = egui::Id::unique("field");
        ed.writing = Some((field, ed.sel.clone()));
        let rolls = |p: &Project| p.clip(c.id).unwrap().rolls();
        assert!(rolls(&crate::ui::preview::typing::written(&mut ed)), "nobody is writing");
        ed.ctx.memory_mut(|m| m.request_focus(field));
        assert!(!rolls(&crate::ui::preview::typing::written(&mut ed)) && rolls(&ed.p));
    }

    #[test]
    fn what_is_typed_makes_room() {
        let mut ed = editor((1920, 1080), 30);
        let area = |ed: &mut Editor, id: Id| {
            let p = ed.p.clone();
            let c = p.clip(id).unwrap();
            crate::ui::inspector::place::bounds(c, 0.0, ed.renderer.natural(&p, c).into(), egui::vec2(1920.0, 1080.0))
        };
        let write = |ed: &mut Editor, id: Id, text: &str| {
            let was = ed.p.clone();
            ed.edit().clip_mut(id).unwrap().write(text.into());
            super::super::space::keep_edges(ed, &was, &[id].into());
        };
        // the first of four messages gets a second line
        put(&mut ed, TITLES.iter().find(|t| t.name == "Chat").unwrap());
        let first = *ed.sel.first().unwrap();
        let ids: Vec<Id> = ed.selected().into_iter().collect();
        assert_eq!((ids.len(), ids[0]), (4, first));
        let before: Vec<Rect> = ids.iter().map(|id| area(&mut ed, *id)).collect();
        write(&mut ed, first, "Are you there?\nSomething happened today");
        let after: Vec<Rect> = ids.iter().map(|id| area(&mut ed, *id)).collect();
        assert!((after[0].left() - before[0].left()).abs() < 1.0 && after[0].right() > before[0].right() + 20.0);
        let gaps = |all: &[Rect]| all.windows(2).map(|w| w[1].top() - w[0].bottom()).collect::<Vec<_>>();
        assert!(gaps(&before).iter().zip(gaps(&after)).all(|(a, b)| (a - b).abs() < 1.5), "{:?} {:?}", gaps(&before), gaps(&after));
        // and gives it back
        write(&mut ed, first, &sample("Are you there?"));
        let again: Vec<Rect> = ids.iter().map(|id| area(&mut ed, *id)).collect();
        assert!(again.iter().zip(&before).all(|(a, b)| (a.min - b.min).length() < 1.5), "{again:?} {before:?}");
    }

    /// Not a test: every title large, at four moments. `cargo test title_sheet -- --ignored`, `ONLY=credits` for some, `SIZE=1080x1920`
    #[test]
    #[ignore]
    fn title_sheet() {
        let only = std::env::var("ONLY").unwrap_or_default().to_lowercase();
        let size = std::env::var("SIZE").ok().and_then(|s| s.split_once('x').map(|(w, h)| (w.parse().unwrap(), h.parse().unwrap())));
        let (w, h) = size.unwrap_or((1920, 1080));
        crate::lang::speak(if std::env::var("SPEAK").as_deref() == Ok("ru") { "ru" } else { "en" });
        let d = crate::media::tests::dir("title_sheet");
        for title in TITLES.iter().filter(|t| t.name.to_lowercase().contains(&only)) {
            let mut ed = editor((w, h), 30);
            put(&mut ed, title);
            let p = ed.p.clone();
            let len = p.end();
            let small = (w / 3, h / 3);
            let mut all = vec![];
            for f in [len / 20, len / 9, len / 4, len / 2, len - 5] {
                all.extend(ed.renderer.project_picture(&p, f, small).data);
            }
            all.chunks_exact_mut(4).for_each(|p| p[3] = 255);
            let raw = d.join("raw");
            std::fs::write(&raw, all).unwrap();
            let out = format!("shots/title-{}.png", title.name.to_lowercase().replace(' ', "-"));
            let args = ["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{}x{}", small.0, small.1 * 5), "-i", raw.to_str().unwrap()];
            crate::media::tests::make(&args, std::path::Path::new(&out));
        }
        crate::media::tests::clear(&d);
        crate::lang::speak("en");
    }
}
