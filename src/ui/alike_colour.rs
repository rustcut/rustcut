//! Gives clips the colours of another one, as curves that can be changed afterwards.
use crate::audio::Bank;
use crate::model::*;
use crate::render::{Gpu, Renderer};
use crate::ui::{Editor, Msg};

/// What a clip looks like at three moments, without the others and without coming and going. Empty when it can not be drawn.
fn shown(p: &Project, id: Id, r: &mut Renderer) -> Vec<u8> {
    let Some(mut c) = p.clip(id).cloned() else { return vec![] };
    (c.trans, c.matte, c.follow, c.blend) = (None, None, None, Blend::Normal);
    (c.anim_in, c.anim_out, c.fade_in, c.fade_out) = (vec![], vec![], 0, 0);
    c.params.remove(&Param::Opacity);
    let (start, len) = (c.start, c.len);
    let mut q = Project { range: None, ..p.clone() };
    q.tracks = vec![Track { clips: vec![c], ..Track::new(TrackKind::Video, String::new()) }];
    let size = (320, (320 * p.h / p.w.max(1)).clamp(32, 640) / 2 * 2);
    let mut out = vec![];
    for part in 1..4 {
        if r.draw(&q, start + len * part / 4, size, true) {
            let gpu = r.gpu.clone();
            out.extend(r.grab(false).read(&gpu).unwrap_or_default());
        }
    }
    out
}

/// for each of `ids` the curves that give it the colours of `like`, as far as there is enough to see
fn matched(p: &Project, like: Id, ids: &[Id], gpu: Gpu, bank: Bank) -> Vec<(Id, VisualEffect)> {
    let mut r = Renderer::new(gpu);
    (r.sound, r.clear) = (bank, true);
    let to = shown(p, like, &mut r);
    ids.iter().filter_map(|id| Some((*id, like_that(&shown(p, *id, &mut r), &to)?))).collect()
}

/// Which one is the example, and which are to become like it: the first of several, or the neighbour of a single one.
fn pair(p: &Project, sel: &[Id]) -> Option<(Id, Vec<Id>)> {
    let seen = |c: &Clip| matches!(c.kind, Kind::Media(_));
    let tracks = || p.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.lock);
    let mut all: Vec<&Clip> = tracks().flat_map(|t| &t.clips).filter(|c| sel.contains(&c.id) && seen(c)).collect();
    all.sort_by_key(|c| c.start);
    match all[..] {
        [] => None,
        [one] => {
            let t = tracks().find(|t| t.clips.iter().any(|c| c.id == one.id))?;
            let near = |c: &&&Clip| (c.start > one.start, (c.start - one.start).abs());
            let others: Vec<&Clip> = t.clips.iter().filter(|c| c.id != one.id && seen(c)).collect();
            Some((others.iter().min_by_key(near)?.id, vec![one.id]))
        }
        [like, ref rest @ ..] => Some((like.id, rest.iter().map(|c| c.id).collect())),
    }
}

impl Editor {
    pub fn match_colour(&mut self) {
        let sel: Vec<Id> =
            if self.sel.is_empty() { self.under_head(self.head()).into_iter().collect() } else { self.selected().into_iter().collect() };
        let Some((like, ids)) = pair(&self.p, &sel) else {
            return self.say("Select a video with another one beside it, or several: the first one is the example");
        };
        let (p, gpu, bank) = (self.p.clone(), self.renderer.gpu.clone(), self.bank.clone());
        self.spawn_here(move || {
            let made = matched(&p, like, &ids, gpu, bank);
            Msg::Do(Box::new(move |ed| ed.put_colours(&p, like, made)))
        });
    }

    fn put_colours(&mut self, was: &Project, like: Id, made: Vec<(Id, VisualEffect)>) {
        // what was changed in the meantime looks different now
        let made: Vec<_> = made.into_iter().filter(|m| self.p.clip(m.0) == was.clip(m.0)).collect();
        if made.is_empty() {
            return self.say("There is too little to see in these clips to compare their colours");
        }
        let name = was.clip(like).and_then(|c| was.media_of(c)).map_or(String::new(), |m| m.shown().to_string());
        let p = self.edit();
        for (id, e) in made {
            if let Some(c) = p.clip_mut(id) {
                let id = c.effects.iter().map(|e| e.id).max().unwrap_or(0) + 1;
                c.effects.push(VisualEffect { id, ..e });
            }
        }
        self.say(tf!("The colours are like those of {name} now. Change them under Effects, Curves"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_gets_the_colours_of_its_neighbour() {
        let gpu = Gpu::headless().unwrap();
        let mut p = Project { w: 320, h: 180, magnetic: false, next_id: 9, ..Default::default() };
        let cloud = |id, start| Clip { id, start, ..MATERIAL_PRESETS.iter().find(|m| m.kind == "mat_clouds").unwrap().clip(p.fps, 0) };
        let (a, mut b) = (cloud(1, 0), cloud(2, 200));
        let e = b.add_effect(EffectKind::find("colour").unwrap());
        for (key, v) in [("temperature", 0.5), ("exposure", -0.7)] {
            let s = b.effect(e).unwrap().slot(key, 0).unwrap();
            b.anim_mut(s).unwrap().v = v;
        }
        p.tracks[0].clips = vec![a, b];
        let mut r = Renderer::new(gpu.clone());
        r.clear = true;
        let mut mean = |p: &Project, id: Id| {
            let all = shown(p, id, &mut r);
            [0, 1, 2].map(|i| all.chunks(4).map(|p| p[i] as f32).sum::<f32>() / (all.len() / 4) as f32)
        };
        let (want, before) = (mean(&p, 1), mean(&p, 2));
        let made = matched(&p, 1, &[2], gpu, Bank::default());
        p.clip_mut(2).unwrap().effects.push(VisualEffect { id: 9, ..made[0].1.clone() });
        let after = mean(&p, 2);
        let far = |a: [f32; 3]| a.iter().zip(want).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(far(before) > 20.0 && far(after) < 5.0, "{want:?}, before {before:?}, after {after:?}");
    }
}
