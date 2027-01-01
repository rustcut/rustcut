//! What a clip was given, for other clips: copied with the clip itself, pasted as a whole or only what is ticked.
use super::{Sel, picture, sound, speed, text};
use crate::model::*;
use crate::ui::defaults::Defaults;
use crate::ui::widgets::{big, icon_at, icons, main};
use crate::ui::{Action, Editor, theme};
use eframe::egui::{self, Align, Align2, Color32, Key, Layout, Rect, RichText, Ui, pos2, vec2};
use std::sync::Arc;

/// what can be taken from one clip to others
#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Speed,
    Place,
    Crop,
    Mask,
    Look,
    Blur,
    Effects,
    Animation,
    Text,
    Shape,
    Fades,
    Sound,
    SoundEffects,
}

const PLACE: [Param; 11] = [
    Param::X,
    Param::Y,
    Param::Scale,
    Param::Width,
    Param::Height,
    Param::Rotation,
    Param::AnchorX,
    Param::AnchorY,
    Param::Z,
    Param::TurnX,
    Param::TurnY,
];
/// What of a shape is its look. The rest makes an arrow of a line.
const SHAPE_LOOK: [&str; 10] = ["fill", "colour", "second", "angle", "ink", "thick", "dash", "gap", "ends", "tip"];
const CROP: [Param; 4] = [Param::CropL, Param::CropT, Param::CropR, Param::CropB];

impl Part {
    // speed first, it moves the keyframes that are there
    const ALL: [(Part, &'static str); 13] = [
        (Part::Speed, "Speed, changes the length"),
        (Part::Place, "Position, size and rotation"),
        (Part::Crop, "Crop"),
        (Part::Mask, "Masks"),
        (Part::Look, "Opacity and blending"),
        (Part::Blur, "Motion blur"),
        (Part::Effects, "Effects"),
        (Part::Animation, "Animation"),
        (Part::Text, "Text style"),
        (Part::Shape, "Colours and lines"),
        (Part::Fades, "Fades"),
        (Part::Sound, "Volume and pan"),
        (Part::SoundEffects, "Sound effects"),
    ];

    fn of(self, sel: &Sel) -> Option<Sel> {
        match self {
            Part::Speed => sel.only(|t, c, m| speed::fits(t, c, m) && !c.freeze),
            Part::Place | Part::Crop | Part::Mask | Part::Look | Part::Blur | Part::Animation | Part::Effects => sel.only(picture::fits),
            Part::Fades => sel.only(|t, c, m| picture::fits(t, c, m) || sound::fits(t, c, m)),
            Part::Sound | Part::SoundEffects => sel.only(sound::fits),
            Part::Text => sel.only(text::fits),
            Part::Shape => sel.only(|_, c, _| c.shape().is_some_and(|s| !s.is_drawing())),
        }
    }

    /// is this value a part of it, for what else moves it
    fn has(self, a: &Address) -> bool {
        match (self, a) {
            (Part::Place, Address::Clip(p)) => PLACE.contains(p),
            (Part::Place, Address::Effect(of, ..)) => [BODY, GLOBE].contains(of),
            (Part::Crop, Address::Clip(p)) => CROP.contains(p),
            (Part::Look, Address::Clip(p)) => *p == Param::Opacity,
            (Part::Text, Address::Clip(p)) => Param::TEXT.contains(p),
            (Part::Sound, Address::Clip(p)) => Param::SOUND.contains(p),
            (Part::Mask, Address::Mask((of, _), ..)) => *of == 0,
            (Part::Effects, Address::Mask((of, _), ..)) => ![0, SHAPE].contains(of),
            (Part::Effects, Address::Effect(of, ..)) => ![MATERIAL, STAGE, BODY, GLOBE, SHAPE].contains(of),
            (Part::Shape, Address::Effect(of, key, _)) => *of == SHAPE && SHAPE_LOOK.contains(&key.as_str()),
            _ => false,
        }
    }

    fn put(self, p: &mut Project, from: &Clip, to: &Sel) {
        let Some(to) = self.of(to) else { return };
        for id in &to.ids {
            if self == Part::Speed {
                // the shape of a curve fits any clip, keyframes of the time only their own
                match &from.ramp {
                    Some(r) => {
                        let mut bend = r.shape(from.part(p.fps));
                        bend.iter_mut().for_each(|b| b.1 *= from.speed);
                        if let Some(part) = p.clip(*id).map(|c| c.part(p.fps)) {
                            p.set_ramp(*id, Some(Ramp::new(&bend, part, r.keep)));
                        }
                    }
                    None => {
                        if p.clip(*id).is_some_and(|c| c.bent()) {
                            p.set_ramp(*id, None);
                        }
                        p.set_speed(*id, from.speed);
                    }
                }
            }
            if let Some(c) = p.clip_mut(*id) {
                self.onto(c, from);
            }
        }
    }

    /// Everything of it but the speed, which needs the file.
    fn onto(self, c: &mut Clip, from: &Clip) {
        let params = |c: &mut Clip, all: &[Param]| {
            c.params.retain(|p, _| !all.contains(p));
            c.params.extend(from.params.iter().filter(|(p, _)| all.contains(p)).map(|(p, a)| (*p, a.clone())));
        };
        match self {
            Part::Speed => (c.reverse, c.tape, c.between) = (from.reverse, from.tape, from.between),
            Part::Place => {
                params(c, &PLACE);
                c.orient = from.orient;
                (c.space, c.body) = (from.space, from.body.clone());
                if c.is_globe() && from.is_globe() {
                    c.globe = from.globe.clone();
                }
                c.stand(from.space.is_some());
                (c.flip_h, c.flip_v) = (from.flip_h, from.flip_v);
            }
            Part::Crop => params(c, &CROP),
            Part::Mask => (c.masks, c.matte) = (from.masks.clone(), from.matte),
            Part::Look => {
                params(c, &[Param::Opacity]);
                c.blend = from.blend;
            }
            Part::Blur => c.shutter = from.shutter,
            Part::Fades => (c.fade_in, c.fade_out) = (from.fade_in.min(c.len), from.fade_out.min(c.len)),
            Part::Sound => {
                params(c, &Param::SOUND);
                c.muted = from.muted;
            }
            Part::SoundEffects => c.sound_effects = from.sound_effects.clone(),
            Part::Animation => {
                let text = matches!(c.kind, Kind::Text(_));
                for w in When::ALL {
                    *c.moves_mut(w) = from.moves(w).iter().filter(|m| text || !m.kind.info().letters).cloned().collect();
                }
                c.timing = from.timing.fit(c.len);
            }
            Part::Effects => {
                c.effects = from.effects.clone();
                c.wear_like(from);
            }
            Part::Text => {
                if let (Kind::Text(new), Kind::Text(old)) = (&from.kind, &mut c.kind) {
                    old.look_like(new);
                    params(c, &Param::TEXT);
                }
            }
            Part::Shape => {
                if let (Some(new), Some(old)) = (from.shape(), c.shape_mut()) {
                    old.look.values.retain(|k, _| !SHAPE_LOOK.contains(&k.as_str()));
                    old.look.values.extend(shape_look(new));
                }
            }
        }
        c.drives.retain(|d| !self.has(&d.what));
        for mut d in from.drives.iter().filter(|d| self.has(&d.what)).cloned() {
            if let Source::Value(of, _) = &mut d.by
                && *of == from.family()
            {
                *of = c.family();
            }
            c.drives.push(d);
        }
    }

    /// is this not as on a clip that nobody touched
    fn differs(self, c: &Clip) -> bool {
        let mut other = c.clone();
        self.onto(&mut other, &plain(c));
        other != *c
    }

    /// the first copied clip that has this, a picture and its separated sound each give theirs
    fn source(self, copied: &Sel) -> Option<Clip> {
        self.of(copied)?.clips().next().cloned()
    }

    /// whether somebody changed it on the copied clip
    fn changed(self, copied: &Sel) -> bool {
        let Some(c) = self.source(copied) else { return false };
        let one = Sel { p: copied.p.clone(), ids: [c.id].into() };
        let mut p = (*copied.p).clone();
        self.put(&mut p, &plain(&c), &one);
        p.clip(c.id) != Some(&c)
    }
}

/// a clip of this kind that nobody touched
fn plain(like: &Clip) -> Clip {
    let mut c = Clip::new(0, like.kind.clone(), 0, 1);
    match &mut c.kind {
        Kind::Text(s) => *s = TextStyle::default(),
        Kind::Shape(s) => {
            let card = SHAPE_PRESETS.iter().find(|x| x.name == s.name()).map(|x| x.clip(Fps { num: 30, den: 1 }));
            s.look.values = card.and_then(|c| Some(c.shape()?.look.values.clone())).unwrap_or_default();
        }
        _ => {}
    }
    c
}

fn shape_look(s: &Figure) -> impl Iterator<Item = (String, Vec<Anim>)> {
    s.look.values.iter().filter(|v| SHAPE_LOOK.contains(&v.0.as_str())).map(|(k, v)| (k.clone(), v.clone()))
}

fn paste(p: &mut Project, parts: &[Part], copied: &Sel, to: &Sel) {
    for (part, _) in Part::ALL.iter().filter(|x| parts.contains(&x.0)) {
        if let Some(from) = part.source(copied) {
            part.put(p, &from, to);
        }
    }
}

/// The kinds of new clips that can have a default of their own: the key it is kept under, its name in a list, and what the window says.
pub const NEW: [(&str, &str, &str); 9] = [
    ("video", "New videos", "Every video you add will begin with what is ticked"),
    ("picture", "New pictures", "Every picture you add will begin with what is ticked"),
    ("sound", "New sounds", "Every sound you add will begin with what is ticked"),
    ("text", "New texts", "Every text you add will begin with what is ticked. A ready style keeps its own look"),
    ("emoji", "New emoji", "Every emoji you add will begin with what is ticked"),
    ("shape", "New shapes", "Every shape you add will begin with what is ticked"),
    ("material", "New materials", "Every background and material you add will begin with what is ticked"),
    ("visual", "New visualisers", "Every visualiser you add will begin with what is ticked"),
    ("layer", "New adjustment layers", "Every adjustment layer you add will begin with what is ticked"),
];

/// Not the speed, it changes how long a clip is, and not its masks, they fit one picture.
const KEPT: [Part; 11] = [
    Part::Place,
    Part::Crop,
    Part::Look,
    Part::Blur,
    Part::Effects,
    Part::Animation,
    Part::Text,
    Part::Shape,
    Part::Fades,
    Part::Sound,
    Part::SoundEffects,
];

/// its key in `NEW`, None for what nobody adds from the library as it is
fn new_kind(p: &Project, c: &Clip) -> Option<&'static str> {
    Some(match &c.kind {
        Kind::Media(id) => match p.media(*id)? {
            m if m.is_line() => return None,
            m if !m.video => "sound",
            m if m.still => "picture",
            _ => "video",
        },
        Kind::Text(_) if text::is_emoji(c) => "emoji",
        Kind::Text(_) => "text",
        Kind::Shape(s) if !s.is_drawing() => "shape",
        Kind::Material(_) => "material",
        Kind::Visual(_) => "visual",
        Kind::Adjust => "layer",
        _ => return None,
    })
}

/// Gives a clip that was just added what somebody has made the default. What its card or its place gave it already stays.
pub fn dress(own: &Defaults, p: &mut Project, id: Id) {
    let Some(from) = p.clip(id).and_then(|c| new_kind(p, c)).and_then(|new| own.clip(new)) else { return };
    let Some(c) = p.clip_mut(id) else { return };
    let was = c.clone();
    let ready = matches!(&c.kind, Kind::Text(s) if !crate::ui::library::text::is_plain(s) && !text::is_emoji(c));
    for part in KEPT.into_iter().filter(|x| x.differs(from)) {
        match part {
            // only what was changed is in there, on every shape
            Part::Shape => _ = c.shape_mut().zip(from.shape()).map(|(s, own)| s.look.values.extend(shape_look(own))),
            Part::Text if ready => {}
            Part::Text => part.onto(c, from),
            _ if part.differs(&was) => {}
            _ => part.onto(c, from),
        }
    }
    c.number_sound_effects();
}

/// A clip with these parts of `c` and nothing else.
fn only(c: &Clip, parts: &[Part]) -> Clip {
    let mut new = plain(c);
    if matches!(c.kind, Kind::Media(_)) {
        new.kind = Kind::Adjust; // the file is not in the settings
    }
    new.len = c.len;
    parts.iter().for_each(|x| x.onto(&mut new, c));
    if let (Some(s), Some(card)) = (new.shape_mut(), plain(c).shape()) {
        s.look.values.retain(|k, v| card.look.values.get(k) != Some(v));
    }
    new
}

impl Editor {
    /// for what was just added and is selected
    pub fn dress_new(&mut self) {
        let own = self.settings.defaults().clone();
        for id in self.sel.clone() {
            dress(&own, self.edit(), id);
        }
    }
}

/// Copy, paste and reset at the right end of `rect`, which gets shorter by that.
pub fn menu(ed: &mut Editor, ui: &mut Ui, rect: &mut Rect, sel: &Sel) {
    let mut button = |sign: &str, name: &str| {
        let area = Rect::from_center_size(pos2(rect.right() - 13.0, rect.center().y), vec2(26.0, theme::ROW));
        rect.max.x = area.left();
        icon_at(ui, area, ui.scope_id().with(name), sign, None, name).on_hover_text(name)
    };
    if button(icons::ERASER, t!("Reset everything, except words, cuts and transitions")).clicked() {
        reset(ed.edit(), sel);
    }
    if button(icons::CLIPBOARD, t!("Paste settings of the copied clip, all or some")).clicked() {
        ed.act(Action::PasteSettings);
    }
    if button(icons::COPY, t!("Copy the clip with all its settings")).clicked() {
        ed.copy();
        ed.say("Copied. Select other clips and paste the settings");
    }
}

fn reset(p: &mut Project, sel: &Sel) {
    let new = Clip::new(0, Kind::Text(TextStyle::default()), 0, 1);
    Part::ALL.iter().for_each(|part| part.0.put(p, &new, sel));
    for c in p.tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| sel.ids.contains(&c.id)) {
        if let Kind::Text(s) = &mut c.kind {
            s.parts.clear();
        }
    }
}

/// The open window: what was copied, the clips that get it, and what is ticked.
pub struct Paste {
    copied: Sel,
    to: Sel,
    parts: Vec<(Part, &'static str, bool)>,
    on: Vec<Part>,
    /// it is not for other clips but for all new ones, a place in `NEW`
    own: Option<usize>,
}

impl Paste {
    fn new(p: &Arc<Project>, copied: Sel, to: Sel) -> Paste {
        let fits = Part::ALL.iter().filter(|x| x.0.of(&copied).is_some() && x.0.of(&to).is_some());
        let parts: Vec<_> = fits.map(|x| (x.0, x.1, x.0.changed(&copied))).collect();
        let on = parts.iter().filter(|x| x.2 && x.0 != Part::Speed).map(|x| x.0).collect();
        Paste { copied, to: Sel { p: p.clone(), ids: to.ids }, parts, on, own: None }
    }
    fn for_new(p: &Arc<Project>, id: Id, own: usize) -> Paste {
        let one = || Sel { p: p.clone(), ids: [id].into() };
        let all = Paste::new(p, one(), one());
        let parts: Vec<_> = all.parts.iter().filter(|x| KEPT.contains(&x.0)).copied().collect();
        Paste { on: parts.iter().filter(|x| x.2).map(|x| x.0).collect(), parts, own: Some(own), ..all }
    }
}

/// Open the window for what was copied last, on the selected clips.
pub fn ask(ed: &mut Editor) {
    let Some((from, ids)) = ed.clipboard.clone() else { return ed.say("Copy a clip first, then select those that should be like it") };
    let to = Sel::new(&ed.p, &ed.selected(), |_, _, _| true);
    if to.ids.is_empty() {
        return ed.say("Select the clips that should get these settings");
    }
    let mut from = from;
    if from.fps != ed.p.fps {
        Arc::make_mut(&mut from).set_fps(ed.p.fps);
    }
    from = Arc::new(Project { tracks: from.tracks.iter().map(|t| Track { lock: false, ..t.clone() }).collect(), ..(*from).clone() });
    let new = Paste::new(&ed.p, Sel::new(&from, &ids, |_, _, _| true), to);
    if new.parts.is_empty() {
        return ed.say("These clips have no settings in common");
    }
    ed.pasting = Some(new);
}

/// What was pressed: the main button, "Cancel", "Back to the usual default".
type Pressed<'a> = (&'a mut bool, &'a mut bool, &'a mut bool);

/// one line for each part, and the buttons
fn ticks(ui: &mut Ui, w: &mut Paste, (go, close, usual): &mut Pressed, kept: bool) {
    for (part, name, changed) in w.parts.clone() {
        let mut on = w.on.contains(&part);
        ui.horizontal(|ui| {
            if ui.checkbox(&mut on, t!(name)).changed() {
                if on { w.on.push(part) } else { w.on.retain(|x| *x != part) }
            }
            if !changed {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.weak(t!("not changed"))).response.on_hover_text(
                    if w.own.is_some() {
                        t!("New ones begin with the usual here")
                    } else {
                        t!("The copied clip has nothing special here. Tick these to reset them too")
                    },
                );
            }
        });
    }
    if kept {
        ui.add_space(4.0);
        **usual = ui.button(t!("Back to the usual default")).clicked();
    }
    ui.add_space(8.0);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        **go = ui.add_enabled(!w.on.is_empty(), main(if w.own.is_some() { t!("Make default") } else { t!("Paste") })).clicked();
        **close = ui.add(big("Cancel")).clicked();
        let all = w.on.len() == w.parts.len();
        if ui.button(if all { t!("None") } else { t!("All") }).clicked() {
            w.on = if all { vec![] } else { w.parts.iter().map(|x| x.0).collect() };
        }
    });
}

/// Open the window that makes the selected clip the default.
pub fn ask_default(ed: &mut Editor) {
    let sel = Sel::new(&ed.p, &ed.selected(), |_, _, _| true);
    let mut kinds = sel.clips().filter_map(|c| Some((c.id, new_kind(&ed.p, c)?)));
    let Some((id, new)) = kinds.next() else { return ed.say("Select a video, sound, text or another clip that new ones should be like") };
    ed.pasting = NEW.iter().position(|n| n.0 == new).map(|own| Paste::for_new(&ed.p, id, own));
}

/// The window with the ticks. It stands at the side, the player already shows what will come out.
pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    let Some(mut w) = ed.pasting.take() else { return };
    let (mut go, mut close) = (false, false);
    let mut usual = false;
    let kept = w.own.map(|i| crate::ui::defaults::key("clip", NEW[i].0)).filter(|k| ed.settings.own_defaults.has(k));
    let was = w.on.clone();
    let id = egui::Id::unique("paste settings");
    let area = egui::Modal::default_area(id).anchor(Align2::RIGHT_TOP, vec2(-8.0, 88.0));
    let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(16.0);
    let r = egui::Modal::new(id).area(area).frame(frame).backdrop_color(Color32::TRANSPARENT).show(ctx, |ui| {
        ui.set_width(300.0);
        if let Some(own) = w.own {
            ui.heading(t!("Default for new clips"));
            ui.add(egui::Label::new(RichText::new(t!(NEW[own].2)).weak()).wrap());
            ui.add_space(8.0);
            return ticks(ui, &mut w, &mut (&mut go, &mut close, &mut usual), kept.is_some());
        }
        ui.heading(t!("Paste settings"));
        let name = w.copied.clips().next().map_or("".into(), |c| w.copied.p.shown(c));
        let to = if w.to.ids.len() == 1 { t!("1 clip").into() } else { tf!("{} clips", w.to.ids.len()) };
        ui.add(egui::Label::new(RichText::new(tf!("From {name} to {to}")).weak()).truncate());
        ui.add_space(8.0);
        ticks(ui, &mut w, &mut (&mut go, &mut close, &mut usual), kept.is_some());
    });
    go |= !w.on.is_empty() && ctx.input(|i| i.key_pressed(Key::Enter));
    if let Some(key) = kept.filter(|_| usual) {
        return ed.forget_default(&key);
    }
    if let (true, Some(own), Some(c)) = (go, w.own, w.copied.clips().next()) {
        let t = super::row::inside(c, ed.head()) as f64;
        return ed.keep_default(|d| d.keep_clip(NEW[own].0, only(c, &w.on), t));
    }
    if go {
        paste(ed.edit(), &w.on, &w.copied, &w.to);
        return;
    }
    if close || r.should_close() {
        return;
    }
    if w.own.is_some() {
        ed.pasting = Some(w);
        return;
    }
    let mut p = (*w.to.p).clone();
    paste(&mut p, &w.on, &w.copied, &w.to);
    p.pack_main();
    ed.trial = Some(Arc::new(p));
    if !ed.tried || was != w.on {
        ctx.request_repaint();
    }
    ed.pasting = Some(w);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(p: &Project, ids: &[Id]) -> Sel {
        Sel::new(&Arc::new(p.clone()), &ids.iter().copied().collect(), |_, _, _| true)
    }

    #[test]
    fn paste_and_reset_leave_words_and_place_alone() {
        let text = |s: &str, size| Kind::Text(TextStyle { text: s.into(), size, ..Default::default() });
        let mut p = Project::default();
        let mut a = Clip::new(1, text("a", 50.0), 0, 100);
        a.anim(Param::Scale).key(5, 2.0);
        a.anim(Param::Width).v = 1.5;
        (a.fade_out, a.flip_h, a.blend) = (80, true, Blend::Screen);
        a.anim(Param::TextR).key(5, 0.5);
        a.add_effect(EffectKind::find("blur").unwrap());
        p.tracks[0].clips = vec![a.clone(), Clip::new(2, text("b", 90.0), 100, 60)];
        let sel = all(&p, &[2]);
        let every = Part::ALL.map(|x| x.0);
        let copied = all(&p, &[1]);
        paste(&mut p, &every, &copied, &sel);
        let b = p.clip(2).unwrap();
        assert_eq!((&b.kind, b.start, b.len, b.fade_out, b.flip_h), (&text("b", 50.0), 100, 60, 60, true));
        assert_eq!((&b.params, &b.effects, b.blend), (&a.params, &a.effects, a.blend));
        reset(&mut p, &sel);
        assert_eq!(p.clip(2).unwrap(), &Clip::new(2, text("b", 96.0), 100, 60));
        assert_eq!(p.clip(1).unwrap(), &a);
    }

    #[test]
    fn a_new_clip_gets_the_default_but_keeps_what_its_card_gave_it() {
        let mut p = Project::default();
        let film = Media { id: 100, dur: 60.0, video: true, audio: true, w: 64, h: 36, fps: 30.0, ..Default::default() };
        p.media = vec![film.clone(), Media { id: 101, video: false, ..film.clone() }, Media { id: 102, still: true, ..film }];
        let mut a = Clip::new(1, Kind::Media(100), 0, 100);
        a.anim(Param::Volume).v = 0.3;
        a.anim(Param::Scale).key(0, 1.0);
        a.anim(Param::Scale).key(50, 2.0);
        a.fade_in = 20;
        a.add_effect(EffectKind::find("glow").unwrap());
        a.follow = None;
        let mut own = Defaults::default();
        own.keep_clip("video", only(&a, &[Part::Place, Part::Sound, Part::Fades]), 50.0);
        let mut own: Defaults = serde_json::from_str(&serde_json::to_string(&own).unwrap()).unwrap();
        own.tidy();
        let start = |i: i64| i * 1000;
        for (i, m) in [100, 101, 102].into_iter().enumerate() {
            p.tracks[0].clips.push(Clip::new(m, Kind::Media(m), start(i as i64), if m == 100 { 12 } else { 60 }));
        }
        let mut quiet = Clip::new(7, Kind::Media(100), 5000, 60);
        quiet.muted = true;
        p.tracks[0].clips.push(quiet);
        for id in [100, 101, 102, 7] {
            dress(&own, &mut p, id);
        }
        let c = p.clip(100).unwrap();
        assert_eq!((c.get(Param::Volume, 0.0), c.get(Param::Scale, 0.0), c.fade_in, c.effects.len()), (0.3, 2.0, 12, 0));
        for id in [101, 102] {
            let c = p.clip(id).unwrap();
            assert_eq!(*c, Clip::new(id, Kind::Media(id), c.start, 60), "only videos");
        }
        let c = p.clip(7).unwrap();
        assert!(c.muted && c.get(Param::Volume, 0.0) == 1.0 && c.fade_in == 20, "put in without its sound, that stays");
    }

    #[test]
    fn a_default_for_texts_and_shapes_leaves_ready_ones_as_they_are() {
        let red = [200, 0, 0, 255];
        let mut p = Project::default();
        let mut own = Defaults::default();
        let text = |s: &TextStyle| Kind::Text(TextStyle { text: "x".into(), ..s.clone() });
        let mine = TextStyle { color: red, size: 40.0, ..Default::default() };
        own.keep_clip("text", only(&Clip::new(1, text(&mine), 0, 9), &[Part::Text]), 0.0);
        let mut arrow = SHAPE_PRESETS[0].clip(p.fps);
        let ink = arrow.shape().unwrap().look.slot("ink", 1).unwrap();
        arrow.anim_mut(ink).unwrap().v = 0.77;
        own.keep_clip("shape", only(&arrow, &[Part::Shape]), 0.0);
        let styles = crate::ui::library::text::styles();
        for (i, kind) in [text(&TextStyle::default()), text(&styles[0].1), text(&styles[1].1)].into_iter().enumerate() {
            p.tracks[0].clips.push(Clip::new(10 + i as Id, kind, i as i64 * 10, 9));
        }
        for (i, s) in SHAPE_PRESETS.iter().take(4).enumerate() {
            p.tracks[0].clips.push(Clip { id: 20 + i as Id, start: 100 + i as i64 * 1000, ..s.clip(p.fps) });
        }
        let before = p.clone();
        for id in [10, 11, 12, 20, 21, 22, 23] {
            dress(&own, &mut p, id);
        }
        assert_eq!([10, 11].map(|id| p.clip(id).unwrap().kind.clone()), [text(&mine), text(&mine)]);
        assert_eq!(p.clip(12), before.clip(12), "a title is chosen for its look");
        for id in 20..24 {
            let (c, was) = (p.clip(id).unwrap(), before.clip(id).unwrap());
            assert_eq!(c.get(ink, 0.0), 0.77);
            let thick = c.shape().unwrap().look.slot("thick", 0).unwrap();
            assert_eq!(c.get(thick, 0.0), was.get(thick, 0.0), "only what was changed");
        }
    }

    #[test]
    fn what_moves_a_value_goes_along_with_it() {
        let by = Source::Value(1, Address::Clip(Param::Y));
        let d = Drive { what: Address::Clip(Param::X), by, factor: 1.0, offset: 0.0, replace: false };
        let mut p = Project::default();
        let mut a = Clip::new(1, Kind::Text(TextStyle::default()), 0, 100);
        let e = a.add_effect(EffectKind::find("glow").unwrap());
        let glow = a.effect(e).unwrap().slots()[0];
        a.set_drive(Param::X.into(), Some(d.clone()));
        a.set_drive(glow, Some(Drive { by: Source::Beat { hear: Hear::Mix, every: 1, fall: 0.4 }, ..d }));
        p.tracks[0].clips = vec![a, Clip::new(2, Kind::Text(TextStyle::default()), 100, 60)];
        let (copied, sel) = (all(&p, &[1]), all(&p, &[2]));
        assert!(Part::Place.changed(&copied), "a value that only something else moves is a change too");
        paste(&mut p, &[Part::Effects], &copied, &sel);
        assert!(p.clip(2).unwrap().drive(glow).is_some() && p.clip(2).unwrap().drives.len() == 1);
        paste(&mut p, &[Part::Place], &copied, &sel);
        assert_eq!(p.clip(2).unwrap().drive(Param::X.into()).unwrap().by, Source::Value(2, Address::Clip(Param::Y)));
        if let Kind::Text(s) = &mut p.clip_mut(2).unwrap().kind {
            s.change_part(&(0..2), |o| o.size = Some(2.0));
        }
        reset(&mut p, &sel);
        assert_eq!(p.clip(2).unwrap().drives, []);
        assert_eq!(p.clip(2).unwrap().kind, Kind::Text(TextStyle::default()));
    }

    #[test]
    fn only_what_is_ticked_is_pasted() {
        let mut p = Project::default();
        let media = |id, video| Media { id, dur: 60.0, video, audio: true, w: 64, h: 36, fps: 30.0, ..Default::default() };
        p.media = vec![media(100, true), media(101, false)];
        let mut a = Clip::new(1, Kind::Media(100), 0, 100);
        a.anim(Param::Scale).v = 2.0;
        a.anim(Param::CropL).v = 0.2;
        a.anim(Param::Opacity).key(5, 0.5);
        a.anim(Param::Volume).v = 0.3;
        (a.speed, a.fade_in) = (2.0, 10);
        a.add_effect(EffectKind::find("blur").unwrap());
        p.tracks[0].clips = vec![a.clone(), Clip::new(2, Kind::Media(100), 100, 60), Clip::new(3, Kind::Media(100), 160, 60)];
        p.tracks[1].clips = vec![Clip::new(4, Kind::Media(101), 0, 60)];
        let w = Paste::new(&Arc::new(p.clone()), all(&p, &[1]), all(&p, &[2, 3, 4]));
        use Part::*;
        assert_eq!(w.on, [Place, Crop, Look, Effects, Fades, Sound]);
        assert_eq!(w.parts.iter().filter(|x| !x.2).map(|x| x.0).collect::<Vec<_>>(), [Mask, Blur, Animation, SoundEffects]);
        let mut q = p.clone();
        paste(&mut q, &[Crop, Look, Sound], &w.copied, &w.to);
        for id in [2, 3] {
            let mut want = p.clip(id).unwrap().clone();
            want.params = a.params.clone();
            want.params.remove(&Param::Scale);
            assert_eq!(q.clip(id).unwrap(), &want);
        }
        assert_eq!(q.clip(4).unwrap().params.keys().collect::<Vec<_>>(), [&Param::Volume]);
        paste(&mut q, &[Speed], &w.copied, &w.to);
        assert_eq!([2, 3, 4].map(|id| (q.clip(id).unwrap().speed, q.clip(id).unwrap().len)), [(2.0, 30); 3]);
        let mut b = a.clone();
        (b.timing, b.anim_in) = (Timing::Ends { intro: 50, outro: 40 }, vec![Motion::new(MotionKind::IN[0], p.fps)]);
        p.tracks[0].clips[0] = b.clone();
        let mut q = p.clone();
        paste(&mut q, &[Animation], &all(&p, &[1]), &all(&p, &[2]));
        let c = q.clip(2).unwrap();
        assert!(c.anim_in == b.anim_in && c.timing == b.timing.fit(60) && c.params.is_empty(), "{:?}", c.timing);
        p.clip_mut(4).unwrap().anim(Param::Volume).v = 0.7;
        p.clip_mut(4).unwrap().start = 0;
        p.clip_mut(1).unwrap().params.clear();
        p.tracks[0].clips[0].kind = Kind::Text(TextStyle::default());
        let mut q = p.clone();
        paste(&mut q, &[Sound, Look], &all(&p, &[1, 4]), &all(&p, &[2]));
        assert_eq!(q.clip(2).unwrap().get(Param::Volume, 0.0), 0.7);
    }
}
