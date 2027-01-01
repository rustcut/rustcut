//! A wide video for a phone: the same timeline on a canvas that stands upright.
use crate::model::*;

impl Project {
    /// Turns the canvas to `size`. The videos of the main track are as high as before, and what reaches past the sides is cut off.
    /// With `whole` all of them stays to be seen, on a blurred copy of itself. Titles and small pictures keep their place.
    pub fn stand_up(&mut self, size: (u32, u32), whole: bool) {
        let Some(main) = self.of_kind(TrackKind::Video).first().copied() else { return self.set_canvas(size) };
        let film = |p: &Project, c: &Clip| !c.is_globe() && p.media_of(c).is_some_and(|m| m.w > 0 && m.h > 0);
        let high = |p: &Project, i: usize| Some(&p.tracks[main].clips[i]).filter(|c| film(p, c)).map(|c| p.picture_size(c)[1]);
        let was: Vec<Option<f32>> = (0..self.tracks[main].clips.len()).map(|i| high(self, i)).collect();
        let narrower = self.w as f32 / self.h as f32 / (size.0 as f32 / size.1 as f32);
        self.set_canvas(size);
        for (i, was) in was.into_iter().enumerate() {
            let (Some(was), Some(now)) = (was, high(self, i)) else { continue };
            let c = &mut self.tracks[main].clips[i];
            if whole {
                if now < 0.99 && !c.effects.iter().any(|e| e.kind == BACKDROP) {
                    EffectKind::find(BACKDROP).into_iter().for_each(|kind| _ = c.add_effect(kind));
                }
                continue;
            }
            for (what, k) in [(Param::Scale, was / now), (Param::X, narrower)] {
                let most = what.info().max;
                let a = c.anim(what);
                let to = |v: &mut f32| *v = (*v * k).clamp(-most, most);
                to(&mut a.v);
                a.keys.iter_mut().for_each(|key| to(&mut key.v));
            }
        }
    }

    /// A copy of a timeline, 0 for the open one, that stands upright.
    pub fn upright_copy(&mut self, id: Id, size: (u32, u32), whole: bool) -> Option<Id> {
        self.name_the_open_one();
        let new = self.copy_line(if id == 0 { self.open } else { id })?;
        let name = self.free_name("Upright", 1);
        self.media.iter_mut().filter(|m| m.id == new).for_each(|m| m.name = name.clone());
        self.change_line(new, |p| p.stand_up(size, whole));
        Some(new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide() -> Project {
        let mut p = Project { w: 1920, h: 1080, next_id: 10, ..Default::default() };
        p.media.push(Media { id: 1, w: 1920, h: 1080, video: true, dur: 9.0, ..Default::default() });
        p.media.push(Media { id: 2, w: 1080, h: 1920, video: true, dur: 9.0, ..Default::default() });
        let mut a = Clip::new(3, Kind::Media(1), 0, 30);
        a.anim(Param::X).v = 0.1;
        a.anim(Param::Scale).keys = [(0, 1.0), (20, 1.5)].map(|(t, v)| Key { t, v, ease: Ease::Linear }).into();
        p.tracks[0].clips = vec![a, Clip::new(4, Kind::Media(2), 30, 30), Clip::new(5, Kind::Text(TextStyle::default()), 60, 30)];
        p
    }

    #[test]
    fn a_wide_video_fills_a_phone_or_stays_whole() {
        let mut p = wide();
        let places = |p: &Project| {
            [3, 4].map(|id| {
                let c = p.clip(id).unwrap();
                // how high it is and how far from the middle, both in heights of the canvas
                [0.0, 20.0].map(|t| [p.picture_size(c)[1] * c.get(Param::Scale, t), c.get(Param::X, t) * p.w as f32 / p.h as f32])
            })
        };
        let was = places(&p);
        p.stand_up((1080, 1920), false);
        assert_eq!((p.w, p.h), (1080, 1920));
        for (a, b) in was.as_flattened().as_flattened().iter().zip(places(&p).as_flattened().as_flattened()) {
            assert!((a - b).abs() < 1e-4, "{was:?} {:?}", places(&p));
        }
        let mut p = wide();
        p.stand_up((1080, 1920), true);
        let behind = [3, 4, 5].map(|id| p.clip(id).unwrap().effects.len());
        assert_eq!((behind, p.clip(3).unwrap().get(Param::Scale, 0.0)), ([1, 0, 0], 1.0), "only what leaves room has something behind it");
    }

    #[test]
    fn an_upright_copy_leaves_the_video_alone() {
        let mut p = wide();
        let tracks = p.tracks.clone();
        let id = p.upright_copy(0, (1080, 1920), false).unwrap();
        assert_eq!((p.w, p.h, &p.tracks), (1920, 1080, &tracks));
        let m = p.media(id).unwrap();
        assert_eq!((m.w, m.h, m.name.as_str()), (1080, 1920, "Upright 1"));
        assert_eq!(p.main_line(), p.open);
        p.check().unwrap();
        assert!(p.open_line(id) && (p.w, p.h) == (1080, 1920) && p.tracks[0].clips.len() == 3);
    }
}
