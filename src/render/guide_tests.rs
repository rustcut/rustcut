use super::tests::far;
use super::*;
use crate::export::tests::put;
use crate::media::tests::{clear, dir, make};
use crate::model::*;
use std::path::{Path, PathBuf};

const W: usize = 640;
const H: usize = 360;

struct Stage {
    gpu: Gpu,
    r: Renderer,
    p: Project,
    clip: Id,
    by: Id,
}

fn picture(d: &Path, name: &str, source: &str) -> PathBuf {
    let f = d.join(name);
    make(&["-f", "lavfi", "-i", source, "-frames:v", "1", "-pix_fmt", "rgb24"], &f);
    f
}

impl Stage {
    /// a picture with an edge at 200 across and 100 down, and over it what bends it
    fn new(d: &Path, by: &Path) -> Stage {
        let edge = "color=black:s=640x360,format=gbrp,geq=r='255*gte(X,200)':g='255*gte(Y,100)':b=0";
        let edge = picture(d, "edge.png", edge);
        let gpu = Gpu::headless().unwrap();
        let mut p = Project { w: W as u32, h: H as u32, magnetic: false, ..Default::default() };
        p.tracks.clear();
        (0..2).for_each(|_| _ = p.add_track(TrackKind::Video));
        let clip = put(&mut p, 0, &edge, 0, 60, 0);
        let by = put(&mut p, 1, by, 0, 60, 0);
        p.clip_mut(clip).unwrap().add_effect(EffectKind::find(DISPLACE).unwrap());
        let track = p.track_id(1);
        p.clip_mut(clip).unwrap().effects[0].guide = Some(Guide::Track { track, seen: false });
        let mut s = Stage { r: Renderer::new(gpu.clone()), gpu, p, clip, by };
        s.set(&[("by", 1.0), ("across", 36.0 / 360.0), ("down", 18.0 / 360.0), ("soft", 0.0), ("fringe", 0.0), ("light", 0.0)]);
        s
    }
    fn set(&mut self, values: &[(&str, f32)]) {
        let c = self.p.clip_mut(self.clip).unwrap();
        for (key, v) in values {
            let slot = c.effects[0].slot(key, 0).unwrap();
            c.anim_mut(slot).unwrap().v = *v;
        }
    }
    fn of(&mut self, p: &Project, f: i64) -> Vec<u8> {
        assert!(self.r.draw(p, f, (W as u32, H as u32), true));
        self.r.grab(false).read(&self.gpu).unwrap()
    }
    fn shot(&mut self, f: i64) -> Vec<u8> {
        let p = self.p.clone();
        self.of(&p, f)
    }
    /// without the effect and what it goes by
    fn plain(&mut self, f: i64) -> Vec<u8> {
        let mut p = self.p.clone();
        p.clip_mut(self.clip).unwrap().effects.clear();
        p.tracks[1].clips.clear();
        self.of(&p, f)
    }
}

/// where the edges are, across in this line and down in this column, to parts of a pixel
fn edges(s: &[u8], x: usize, y: usize) -> [f32; 2] {
    let dark = |n: usize, at: &dyn Fn(usize) -> usize, c: usize| (0..n).map(|i| 1.0 - s[at(i) * 4 + c] as f32 / 255.0).sum::<f32>();
    [dark(W, &|i| y * W + i, 0), dark(H, &|i| i * W + x, 1)]
}
fn near(a: [f32; 2], b: [f32; 2], off: f32, what: &str) {
    assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() <= off), "{what}: {a:?} and not {b:?}");
}

#[test]
fn another_picture_bends_by_what_it_shows() {
    let d = dir("guide");
    let flat = |name: &str, rgb: &str| picture(&d, name, &format!("color={rgb}:s=640x360,format=gbrp"));
    let grey = flat("grey.png", "0x808080");
    let mut s = Stage::new(&d, &grey);
    let plain = s.plain(5);
    let rest = edges(&plain, 400, 300);
    near(rest, [200.0, 100.0], 0.6, "as it is");
    // a clip with any effect goes a longer way, and a pixel at the corner comes out a little different
    let off = s.shot(5).iter().zip(&plain).filter(|(a, b)| a.abs_diff(**b) > 1).count();
    assert!(off <= 1, "grey leaves it alone, and not {off} places");

    // red pushes across and green down, as far as it says
    for (rgb, by) in [("0xff8080", [36.0, 0.0]), ("0x80ff80", [0.0, 18.0]), ("0x008080", [-36.3, 0.0]), ("0xc040ff", [18.1, -9.1])] {
        let f = flat(&format!("{rgb}.png"), rgb);
        let m = s.p.clip(s.by).unwrap().media().unwrap();
        s.p.media.iter_mut().filter(|x| x.id == m).for_each(|x| x.path = f.clone());
        near(edges(&s.shot(5), 400, 300), [rest[0] + by[0], rest[1] + by[1]], 0.8, rgb);
    }
    // a ramp does it a little more with every pixel: what is seen at x comes from x - 36 * (x - 320) / 320
    let ramp = picture(&d, "ramp.png", "color=black:s=640x360,format=gbrp,geq=r='X*255/639':g=128:b=128");
    let m = s.p.clip(s.by).unwrap().media().unwrap();
    s.p.media.iter_mut().filter(|x| x.id == m).for_each(|x| x.path = ramp.clone());
    near(edges(&s.shot(5), 400, 300), [(200.0 - 36.0) / (1.0 - 36.0 / 320.0), 100.0], 0.8, "ramp");
    s.set(&[("by", 0.0), ("down", 0.0)]);
    let bright = edges(&s.shot(5), 400, 300)[0];
    let want = 200.0 - 36.0 * 0.2126 * (320.0 - 200.0) / 320.0;
    assert!((bright - want).abs() < 1.0, "only the red part of its brightness: {bright}, not {want}");

    // nothing to do is not a single bit
    s.set(&[("across", 0.0), ("down", 0.0)]);
    assert!(s.shot(5) == plain);
    s.set(&[("across", 0.1)]);
    assert!(s.shot(5) != plain);
    for (what, change) in [
        ("switched off", (|p| p.tracks[1].clips[0].off = true) as fn(&mut Project)),
        ("not there yet", |p| p.tracks[1].clips[0].start = 20),
        ("over already", |p| p.tracks[1].clips[0].len = 3),
        ("gone", |p| p.tracks[1].clips.clear()),
        ("without its track", |p| _ = p.tracks.pop()),
        ("a file that is gone", |p| p.tracks[0].clips[0].effects[0].guide = Some(Guide::File(999))),
    ] {
        let mut p = s.p.clone();
        change(&mut p);
        if what.starts_with("a file") {
            p.tracks[1].clips.clear();
        }
        assert!(s.of(&p, 5) == plain, "{what}");
    }
    let bent = s.shot(5);
    let mut p = s.p.clone();
    p.tracks[1].hide = true;
    assert!(s.of(&p, 5) == bent, "the track is hidden");
    p.tracks[1].hide = false;
    let (id, by) = (s.clip, s.by);
    if let Some(Guide::Track { seen, .. }) = &mut p.clip_mut(id).unwrap().effects[0].guide {
        *seen = true;
    }
    p.clip_mut(by).unwrap().anim(Param::CropB).v = 0.5;
    let shown = s.of(&p, 5);
    assert!(shown[(20 * W + 600) * 4] > 200 && shown[(20 * W + 600) * 4 + 2] > 100, "it lies on top");
    assert!(shown[(300 * W + 600) * 4 + 2] < 5);
    clear(&d);
}

#[test]
fn it_bends_where_it_lies() {
    let d = dir("guideplace");
    // only the left half pushes
    let half = picture(&d, "half.png", "color=black:s=640x360,format=gbrp,geq=r='if(lt(X,320),255,128)':g=128:b=128");
    let mut s = Stage::new(&d, &half);
    s.set(&[("down", 0.0)]);
    let (clip, by) = (s.clip, s.by);
    near(edges(&s.shot(5), 400, 300), [236.0, 100.0], 0.5, "over all of it");
    // the clip half as large and turned over: what lies over its place on the canvas counts
    s.p.clip_mut(clip).unwrap().anim(Param::Scale).v = 0.5;
    let small = s.shot(5);
    // its picture goes from 160 to 480, its edge was at 260
    let edge = (160..480).position(|x| small[(200 * W + x) * 4] > 127).unwrap() + 160;
    assert!((277..=279).contains(&edge), "{edge}");
    s.p.clip_mut(clip).unwrap().anim(Param::Rotation).v = 180.0;
    let over = s.shot(5);
    // the edge is now at 380, in the half that does not push
    let edge = (160..480).position(|x| over[(150 * W + x) * 4] < 127).unwrap() + 160;
    assert!((379..=381).contains(&edge), "{edge}");
    s.p.clip_mut(by).unwrap().flip_h = true;
    let over = s.shot(5);
    let edge = (160..480).position(|x| over[(150 * W + x) * 4] < 127).unwrap() + 160;
    assert!((361..=363).contains(&edge), "pushed the way the clip lies: {edge}");

    // the same in a compound clip, and out of an adjustment layer
    for id in [clip, by] {
        let c = s.p.clip_mut(id).unwrap();
        (c.params, c.flip_h) = (Default::default(), false);
    }
    let bent = s.shot(5);
    let mut p = s.p.clone();
    p.make_compound(&[clip].into()).unwrap();
    assert!(far(&s.of(&p, 5), &bent, W, 1) < 0.5, "in a compound clip");
    let mut p = s.p.clone();
    let effects = std::mem::take(&mut p.clip_mut(clip).unwrap().effects);
    let layer = Clip { id: p.id(), len: 60, ..Clip::layer(p.fps, &effects) };
    let mut t = Track::new(TrackKind::Video, String::new());
    t.clips.push(layer);
    p.tracks.insert(1, t);
    assert!(far(&s.of(&p, 5), &bent, W, 1) < 0.5, "on a layer");

    // two that bend each other end
    let mut p = s.p.clone();
    let track = p.track_id(0);
    let mut e = p.clip(clip).unwrap().effects[0].clone();
    e.guide = Some(Guide::Track { track, seen: false });
    p.clip_mut(by).unwrap().effects.push(e);
    s.of(&p, 5);
    clear(&d);
}

#[test]
fn a_file_goes_along_and_round() {
    let d = dir("guidefile");
    let grey = picture(&d, "grey.png", "color=0x808080:s=640x360,format=gbrp");
    // four brighter with every frame, one second long
    let film = d.join("film.mp4");
    let pictures = "color=black:s=320x180:r=30:d=1,format=gray,geq=lum='128+N*4',format=yuv420p";
    make(&["-f", "lavfi", "-i", pictures, "-c:v", "libx264", "-qp", "4"], &film);
    let mut s = Stage::new(&d, &grey);
    let m = crate::media::probe(&film).unwrap();
    let m = Media { id: s.p.id(), ..m };
    let guide = Guide::File(m.id);
    s.p.media.push(m);
    s.p.tracks[1].clips.clear();
    s.p.clip_mut(s.clip).unwrap().effects[0].guide = Some(guide);
    s.set(&[("by", 0.0), ("down", 0.0)]);
    let at = |s: &mut Stage, f: i64| edges(&s.shot(f), 400, 300)[0];
    let all: Vec<f32> = [3, 20, 33, 50].map(|f| at(&mut s, f)).into();
    let step = (all[1] - all[0]) / 17.0;
    assert!((step - 4.0 / 127.0 * 36.0).abs() < 0.1, "{step} pixels more with every frame: {all:?}");
    assert!((all[0] - all[2]).abs() < 0.3 && (all[1] - all[3]).abs() < 0.3, "it goes round: {all:?}");
    // the second half of a clip that was cut goes on
    let whole = s.shot(40);
    let (clip, mut p) = (s.clip, s.p.clone());
    p.split(clip, 25).unwrap();
    assert!(s.of(&p, 40) == whole);
    clear(&d);
}
