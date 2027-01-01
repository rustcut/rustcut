//! What the effects for edits promise: nothing at no strength, no gaps at the edges, hits in time, and no flashing that is
//! dangerous to some people unless somebody asks for it.
use super::tests::*;
use super::*;
use crate::export::tests::put;
use crate::media::tests::{clear, dir, make};
use crate::model::*;

const W: u32 = 160;
const H: u32 = 90;

struct Stage {
    gpu: Gpu,
    r: Renderer,
    p: Project,
    id: Id,
}

impl Stage {
    fn new(d: &std::path::Path, picture: &str) -> Stage {
        let f = d.join("still.png");
        make(&["-f", "lavfi", "-i", picture, "-frames:v", "1", "-pix_fmt", "rgb24"], &f);
        let gpu = Gpu::headless().unwrap();
        let mut p = Project { w: W, h: H, ..Default::default() };
        let id = put(&mut p, 0, &f, 0, 90, 0);
        Stage { r: Renderer::new(gpu.clone()), gpu, p, id }
    }
    fn with(&mut self, key: &str, values: &[(&str, f32)]) {
        let c = self.p.clip_mut(self.id).unwrap();
        c.effects.clear();
        let id = c.add_effect(EffectKind::find(key).unwrap());
        for (k, v) in values {
            let slot = c.effect(id).unwrap().slot(k, 0).unwrap_or_else(|| panic!("{key} has no {k}"));
            c.anim_mut(slot).unwrap().v = *v;
        }
    }
    fn shot(&mut self, frame: i64) -> Vec<u8> {
        assert!(self.r.draw(&self.p, frame, (W, H), true));
        self.r.grab(false).read(&self.gpu).unwrap()
    }
}

#[test]
fn without_strength_the_picture_is_what_it_was() {
    let d = dir("nostrength");
    let mut s = Stage::new(&d, "testsrc2=s=160x90");
    let plain = s.shot(0);
    for key in ["shake", "lens_zoom", "ghost_zoom", "flash", "impact", "speed_lines", "glitch", "neon", "streaks", "twinkle", "film_burn"]
        .into_iter()
        .chain(["pixel_sort", "colour_wave"])
    {
        for frame in [0, 7] {
            s.with(key, &[("amount", 0.0)]);
            assert!(s.shot(frame) == plain, "{key} at frame {frame}");
        }
        s.with(key, &[]);
        assert!(far(&s.shot(0), &plain, W as usize, 1) > 0.05, "{key} can not be seen in its first picture");
    }
    clear(&d);
}

#[test]
fn a_shaken_picture_has_no_black_edges() {
    let d = dir("noblack");
    let mut s = Stage::new(&d, "color=0xC0C0C0:s=160x90,format=rgb24");
    for (key, values) in
        [("shake", vec![("amount", 0.3), ("turn", 1.0), ("zoom", 1.0)]), ("tiles", vec![]), ("slices", vec![("shadow", 0.0)])]
    {
        s.with(key, &values);
        for frame in [0, 3, 11, 20] {
            let least = s.shot(frame).chunks(4).map(|p| p[0].min(p[3])).min().unwrap();
            assert!(least >= 0xBE, "{key} at {frame}: {least}");
        }
    }
    // around something transparent there is nothing that could be mirrored
    let text = TextStyle { text: "Hi".into(), size: 60.0, ..Default::default() };
    s.p.clip_mut(s.id).unwrap().kind = Kind::Text(text);
    s.with("shake", &[("amount", 0.05)]);
    let corner = s.shot(3);
    assert_eq!(&corner[..3], &[0; 3]);
    // other systems write with thinner letters, and the shake blurs them
    assert!(corner.chunks(4).any(|p| p[0] > 60), "the text is gone");
    clear(&d);
}

#[test]
fn hits_come_back_in_time() {
    let d = dir("hits");
    let mut s = Stage::new(&d, "testsrc2=s=160x90");
    let plain = s.shot(0);
    for key in ["flash", "lens_zoom", "ghost_zoom", "impact"] {
        // twice a second at 30 pictures a second
        s.with(key, &[("hits", 2.0)]);
        let (first, later, again) = (s.shot(1), s.shot(13), s.shot(16));
        let off = |v: &[u8]| far(v, &plain, W as usize, 1);
        assert!(off(&first) > 3.0 * off(&later), "{key}: {} and {}", off(&first), off(&later));
        assert!(far(&first, &again, W as usize, 1) < 0.5, "{key} is not the same with the next hit");
        // without hits it stays as it begins, for keys
        s.with(key, &[("hits", 0.0)]);
        assert!(s.shot(0) == s.shot(40) && off(&s.shot(40)) > 1.0, "{key} without hits");
    }
    clear(&d);
}

/// What the rules for television and the web call a flash: the brightness goes up and down again by a tenth of what there is,
/// with the darker side below 0.8. More than three in a second can cause a seizure.
#[test]
fn nothing_flashes_too_often_by_itself() {
    let d = dir("flashes");
    let mut s = Stage::new(&d, "testsrc2=s=160x90");
    let light = |v: &[u8]| {
        let one = |c: u8| (c as f32 / 255.0).powf(2.2);
        v.chunks(4).map(|p| 0.2126 * one(p[0]) + 0.7152 * one(p[1]) + 0.0722 * one(p[2])).sum::<f32>() / (W * H) as f32
    };
    for kind in EffectKind::all().filter(|k| k.group != COLOUR && !k.looks_back()) {
        s.with(kind.key, &[]);
        let all: Vec<f32> = (0..38).map(|f| light(&s.shot(f))).collect();
        // turns from up to down and back that are large enough, and when
        let (mut turns, mut last, mut way) = (vec![], all[0], 0.0);
        for (f, now) in all.iter().enumerate() {
            let step = now - last;
            if step.abs() > 0.1 && now.min(last) < 0.8 && step * way <= 0.0 {
                turns.push(f);
                (last, way) = (*now, step);
            } else if step * way > 0.0 {
                last = *now;
            }
        }
        let most = (0..38).map(|from| turns.iter().filter(|f| (from..from + 30).contains(*f)).count()).max().unwrap();
        println!("{}: {most} changes in a second", kind.key);
        assert!(most <= 6, "{} changes {most} times in a second: {all:?}", kind.key);
    }
    clear(&d);
}
