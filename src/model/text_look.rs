//! The look of a text by itself, to use it on others: a small project with a single clip, like an animation in moves.rs.
use crate::model::*;
use std::collections::BTreeSet;

/// what belongs to how a text looks, besides its letters
const LOOK: [Param; 7] = [Param::Scale, Param::Width, Param::Height, Param::Rotation, Param::Opacity, Param::AnchorX, Param::AnchorY];
/// Sizes go with the height of the canvas, and that of a phone is nearly twice its width.
pub const TALL: f32 = 0.7;
/// The lower quarter of a phone is full of buttons.
pub const TALL_Y: f32 = 0.24;
/// how much higher the next caption at the same time stands, in canvas heights
const HIGHER: f32 = 0.14;

/// where a caption stands with so many others at the same time below it, or above it in the upper half
pub(super) fn higher(y: f32, rows: f32) -> f32 {
    if rows == 0.0 { y } else { (y - rows * HIGHER * if y < 0.0 { -1.0 } else { 1.0 }).clamp(-0.44, 0.44) }
}

impl Clip {
    /// a text that is no emoji
    pub fn is_written(&self) -> bool {
        matches!(&self.kind, Kind::Text(s) if s.font != EMOJI)
    }

    fn put_look(&mut self, from: &Clip) {
        let (Kind::Text(mine), Kind::Text(new)) = (&mut self.kind, &from.kind) else { return };
        *mine = TextStyle { text: std::mem::take(&mut mine.text), ..new.clone() };
        self.params.retain(|p, _| !Param::TEXT.contains(p));
        (self.space, self.body) = (from.space, from.body.clone());
        let space = Param::SPACE.iter().filter(|_| from.space.is_some());
        LOOK.iter().chain(space).for_each(|p| self.rest_at(*p, from.get(*p, 0.0)));
        (self.anim_in, self.anim_out, self.anim_loop) = (from.anim_in.clone(), from.anim_out.clone(), from.anim_loop.clone());
    }

    /// Keyframes somebody made stay as they are.
    fn rest_at(&mut self, p: Param, v: f32) {
        if self.get(p, 0.0) != v && self.params.get(&p).is_none_or(|a| a.keys.is_empty()) {
            self.anim(p).v = v;
        }
    }
}

impl Project {
    /// How the text of this clip looks, without its words. None for other clips.
    pub fn look_of(&self, id: Id) -> Option<Project> {
        let c = self.clip(id).filter(|c| c.is_written())?;
        let Kind::Text(s) = &c.kind else { return None };
        let calm = c.calm();
        let mut s = TextStyle { text: TextStyle::default().text, ..s.clone() };
        c.params.keys().filter(|p| Param::TEXT.contains(p)).for_each(|p| s.set(*p, c.get(*p, calm)));
        let mut new = Clip { space: c.space, body: c.body.clone(), ..Clip::new(1, Kind::Text(s), 0, c.len) };
        for a in new.body.iter_mut().flat_map(|b| b.values.values_mut()).flatten() {
            (a.v, a.keys) = (a.at(calm), Default::default());
        }
        (new.anim_in, new.anim_out, new.anim_loop) = (c.anim_in.clone(), c.anim_out.clone(), c.anim_loop.clone());
        new.hears_mut().for_each(|h| *h = Hear::Mix);
        LOOK.iter().chain(&Param::SPACE).chain(&[Param::X]).for_each(|p| new.rest_at(*p, c.get(*p, calm)));
        new.rest_at(Param::Y, higher(c.get(Param::Y, calm), -(self.caption_row(id) as f32)));
        let mut p = Project { w: self.w, h: self.h, fps: self.fps, next_id: 2, ..Default::default() };
        p.add_track(TrackKind::Video);
        p.tracks[2].captions = self.tracks.iter().any(|t| t.captions && t.clips.iter().any(|c| c.id == id));
        p.tracks[2].clips.push(new);
        Some(p)
    }

    /// Was this look one of captions? Where they are is a part of how they look, titles are somewhere else each time.
    pub fn look_is_of_captions(&self) -> bool {
        self.tracks.iter().any(|t| t.captions)
    }

    /// the text that `look_of` has put into this project
    pub fn look(&self) -> Option<&Clip> {
        self.tracks.iter().flat_map(|t| &t.clips).find(|c| c.is_written())
    }

    /// Give these texts the look of `from`. `place`: they go where it was too, captions at the same time still above each other.
    pub fn put_look(&mut self, ids: &BTreeSet<Id>, from: &Project, place: bool) {
        let Some(look) = self.look_from(from) else { return };
        for id in ids {
            let row = self.caption_row(*id);
            let Some(c) = self.clip_mut(*id).filter(|c| c.is_written()) else { continue };
            c.put_look(&look);
            if place {
                c.rest_at(Param::X, look.get(Param::X, 0.0));
                c.rest_at(Param::Y, higher(look.get(Param::Y, 0.0), row as f32));
            }
        }
    }

    /// The text in `from` for this project: at its frame rate, and in a size that fits its canvas.
    pub fn look_from(&self, from: &Project) -> Option<Clip> {
        let mut from = from.clone();
        if from.fps != self.fps {
            from.set_fps(self.fps);
        }
        let mut c = from.look()?.clone();
        let (was, now) = (from.h > from.w, self.h > self.w);
        if let Kind::Text(s) = &mut c.kind
            && was != now
        {
            s.grow(if now { TALL } else { 1.0 / TALL });
        }
        if now && !was {
            let y = c.get(Param::Y, 0.0);
            c.rest_at(Param::Y, y.clamp(-TALL_Y, TALL_Y));
        }
        Some(c)
    }

    /// how many tracks of captions are seen before the one this clip is on, 0 for other clips
    fn caption_row(&self, id: Id) -> usize {
        let of = self.tracks.iter().position(|t| t.captions && t.clips.iter().any(|c| c.id == id));
        of.map_or(0, |of| self.tracks[..of].iter().filter(|t| t.captions && !t.hide).count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(p: &mut Project, text: &str, start: i64, captions: bool) -> Id {
        let id = p.id();
        let t = p.add_track(TrackKind::Video);
        p.tracks[t].captions = captions;
        p.tracks[t].clips.push(Clip::new(id, Kind::Text(TextStyle { text: text.into(), ..Default::default() }), start, 60));
        id
    }
    fn letters(c: &Clip) -> &TextStyle {
        if let Kind::Text(s) = &c.kind { s } else { panic!("no text") }
    }

    #[test]
    fn a_look_goes_from_one_text_to_others() {
        let mut p = Project::default();
        let (from, a, b) = (text(&mut p, "secret", 0, true), text(&mut p, "one", 0, true), text(&mut p, "two", 90, false));
        let fps = p.fps;
        let c = p.clip_mut(from).unwrap();
        if let Kind::Text(s) = &mut c.kind {
            (s.size, s.outline, s.say) = (50.0, 6.0, Some(Say { how: How::Pop, color: [9, 8, 7, 255] }));
        }
        c.anim(Param::Y).v = 0.3;
        c.anim(Param::Scale).v = 1.5;
        c.anim(Param::TextR).v = 0.0;
        c.add_motion(When::In, Motion::new(MotionKind::Pop, fps));
        p.clip_mut(b).unwrap().anim(Param::X).v = 0.2;
        p.clip_mut(b).unwrap().anim(Param::Scale).keys = [0, 9].map(|t| Key { t, v: 1.0, ease: Ease::Linear }).into();

        let look = p.look_of(from).unwrap();
        assert!(!look.text().unwrap().contains("secret"));
        assert!(look.look_is_of_captions() && !p.look_of(b).unwrap().look_is_of_captions());
        assert_eq!(letters(look.look().unwrap()).color, [0, 255, 255, 255]);
        p.put_look(&[a, b].into(), &look, true);
        let (one, two) = (p.clip(a).unwrap(), p.clip(b).unwrap());
        assert_eq!((letters(one).text.as_str(), letters(one).size, letters(one).say.is_some()), ("one", 50.0, true));
        assert_eq!((letters(two).text.as_str(), letters(two).outline, two.anim_in.len()), ("two", 6.0, 1));
        assert!((one.get(Param::Y, 0.0) - 0.16).abs() < 1e-5, "it stands above the other one");
        assert_eq!((two.get(Param::Y, 0.0), two.get(Param::X, 0.0)), (0.3, 0.0));
        assert_eq!((one.get(Param::Scale, 0.0), two.get(Param::Scale, 0.0)), (1.5, 1.0), "keys stay");
        // from the second row it is the same look
        assert!((p.look_of(a).unwrap().look().unwrap().get(Param::Y, 0.0) - 0.3).abs() < 1e-5);
        // a title stays where it is
        p.clip_mut(b).unwrap().anim(Param::X).v = 0.2;
        p.put_look(&[b].into(), &look, false);
        assert_eq!(p.clip(b).unwrap().get(Param::X, 0.0), 0.2);

        let mut phone = Project { w: 1080, h: 1920, fps: Fps { num: 60, den: 1 }, ..Default::default() };
        let id = text(&mut phone, "phone", 0, false);
        phone.put_look(&[id].into(), &look, true);
        let c = phone.clip(id).unwrap();
        assert_eq!((letters(c).size, c.get(Param::Y, 0.0)), (35.0, TALL_Y));
        assert_eq!(c.anim_in[0].len, 2 * look.look().unwrap().anim_in[0].len, "as long in seconds");
        assert!(phone.check().is_ok());
    }

    #[test]
    fn an_emoji_has_no_look() {
        let mut p = Project::default();
        let (from, sign) = (text(&mut p, "a", 0, false), text(&mut p, "b", 0, false));
        p.clip_mut(sign).unwrap().kind = Kind::Text(Emoji::style("\u{1f525}"));
        assert!(p.look_of(sign).is_none());
        let (look, was) = (p.look_of(from).unwrap(), p.clip(sign).unwrap().clone());
        p.put_look(&[sign].into(), &look, true);
        assert_eq!(*p.clip(sign).unwrap(), was);
    }
}
