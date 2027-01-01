//! Leaves out what is painted and then covered: the ground of the window under that of a panel, and that under the player. A processor
//! that has to do without a graphics card needs as long for a covered pixel as for one that is seen, and there were three on each other.
use crate::lock::Mutex;
use eframe::egui::emath::TSTransform;
use eframe::egui::epaint::ClippedShape;
use eframe::egui::{Color32, Context, FullOutput, Painter, Plugin, Rect, Shape, TextureId, pos2};

/// what is smaller is not worth a cut, in pixels
const LARGE: f32 = 20_000.0;
/// a ground in more pieces than that is painted whole
const PIECES: usize = 32;

/// pictures nothing shines through, until the window is drawn
static FILMS: Mutex<Vec<TextureId>> = Mutex::new(vec![]);

/// A picture without anything transparent, as large as `at`.
pub fn film(painter: &Painter, picture: TextureId, at: Rect) {
    FILMS.lock().unwrap().push(picture);
    painter.image(picture, at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

pub struct Hidden;

impl Plugin for Hidden {
    fn debug_name(&self) -> &'static str {
        "hidden"
    }
    fn output_hook(&mut self, _: &Context, out: &mut FullOutput) {
        let films = std::mem::take(&mut *FILMS.lock().unwrap());
        out.shapes = seen(std::mem::take(&mut out.shapes), &films, out.pixels_per_point);
    }
}

/// What is left of `of` around `hole`.
fn around(of: Rect, hole: Rect) -> impl Iterator<Item = Rect> {
    let h = of.intersect(hole);
    let all = if h.is_positive() {
        [
            of.with_max_y(h.min.y),
            of.with_min_y(h.max.y),
            Rect::from_min_max(pos2(of.min.x, h.min.y), pos2(h.min.x, h.max.y)),
            Rect::from_min_max(pos2(h.max.x, h.min.y), pos2(of.max.x, h.max.y)),
        ]
    } else {
        [of, Rect::NOTHING, Rect::NOTHING, Rect::NOTHING]
    };
    all.into_iter().filter(|r| r.is_positive())
}

/// Nothing shines through here, in whole pixels. The outermost one stays out of it, its edge may be soft.
fn covers(s: &ClippedShape, films: &[TextureId], scale: f32) -> Option<Rect> {
    let (rect, corner) = match &s.shape {
        Shape::Mesh(m) if films.contains(&m.texture_id) => (m.calc_bounds(), 0),
        Shape::Rect(r) if r.fill.a() == 255 && r.blur_width == 0.0 && r.angle == 0.0 && r.brush.is_none() => {
            let c = r.corner_radius;
            (r.rect, c.nw.max(c.ne).max(c.sw).max(c.se))
        }
        _ => return None,
    };
    let inside = rect.shrink(corner as f32 + 1.0 / scale).intersect(s.clip_rect);
    let whole = Rect::from_min_max((inside.min * scale).ceil(), (inside.max * scale).floor()) / scale;
    (large(whole, scale) && s.transform_after_tessellation == TSTransform::IDENTITY).then_some(whole)
}

fn large(r: Rect, scale: f32) -> bool {
    r.is_positive() && r.area() * scale * scale >= LARGE
}

fn seen(all: Vec<ClippedShape>, films: &[TextureId], scale: f32) -> Vec<ClippedShape> {
    let mut over: Vec<Rect> = vec![];
    let mut out = Vec::with_capacity(all.len() + PIECES);
    for s in all.into_iter().rev() {
        let cover = covers(&s, films, scale);
        let place = match &s.shape {
            Shape::Rect(r) if s.transform_after_tessellation == TSTransform::IDENTITY => r.visual_bounding_rect(),
            _ => Rect::NOTHING,
        };
        let mut pieces = vec![s.clip_rect];
        if large(place.intersect(s.clip_rect), scale) {
            for hole in &over {
                let cut = |p: Rect| around(p, if large(p.intersect(*hole), scale) { *hole } else { Rect::NOTHING });
                pieces = pieces.into_iter().flat_map(cut).filter(|p| p.intersects(place)).collect();
            }
        }
        over.extend(cover);
        if pieces.len() > PIECES {
            pieces = vec![s.clip_rect];
        }
        out.extend(pieces.into_iter().map(|clip_rect| ClippedShape { clip_rect, ..s.clone() }));
    }
    out.reverse();
    out
}

#[test]
fn what_is_covered_is_not_painted_and_nothing_else_changes() {
    use super::{BACK, LINE, PANEL};
    use eframe::egui::epaint::RectShape;
    use eframe::egui::{CornerRadius, vec2};
    const SIDE: usize = 1000;
    let at = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(pos2(x, y), vec2(w, h));
    let whole = at(0.0, 0.0, 1000.0, 1000.0);
    let shape = |r: Rect, round: u8, c: Color32, clip: Rect| ClippedShape {
        clip_rect: clip,
        shape: RectShape::filled(r, CornerRadius::same(round), c).into(),
        transform_after_tessellation: TSTransform::IDENTITY,
    };
    // pixel by pixel, where the middle of one decides
    let paint = |all: &[ClippedShape], scale: f32| {
        let (mut px, mut work) = (vec![Color32::BLACK; SIDE * SIDE], 0);
        for s in all {
            let Shape::Rect(r) = &s.shape else { continue };
            let clip = Rect::from_min_max((s.clip_rect.min * scale).round(), (s.clip_rect.max * scale).round());
            let on = (r.rect * scale).intersect(clip).intersect(whole);
            for y in on.min.y.ceil().max(0.0) as usize..on.max.y.ceil().max(0.0) as usize {
                for x in on.min.x.ceil().max(0.0) as usize..on.max.x.ceil().max(0.0) as usize {
                    let was = &mut px[y * SIDE + x];
                    (*was, work) = (was.blend(r.fill), work + 1);
                }
            }
        }
        (px, work as f32 / (SIDE * SIDE) as f32)
    };
    let all = [
        shape(at(0.0, 0.0, 1000.0, 1000.0), 0, BACK, whole),
        shape(at(0.0, 0.0, 400.3, 600.0), 0, PANEL, whole),
        shape(at(403.0, 0.0, 597.0, 600.0), 0, PANEL, whole),
        shape(at(450.0, 50.0, 500.0, 400.0), 8, LINE, at(440.0, 0.0, 300.0, 700.0)),
        shape(at(500.0, 100.0, 90.0, 90.0), 0, PANEL, whole),
        shape(at(0.0, 300.0, 1000.0, 300.0), 0, LINE.gamma_multiply(0.5), whole),
        shape(at(0.0, 610.0, 1000.0, 390.0), 0, PANEL, whole),
    ];
    for scale in [1.0, 0.8, 1.25, 1.1] {
        let less = seen(all.to_vec(), &[], scale);
        let ((a, before), (b, after)) = (paint(&all, scale), paint(&less, scale));
        assert!(a == b, "another picture at {scale}");
        assert!(after < before * 0.65, "{after} of {before} at {scale}");
    }
    let video = TextureId::User(1);
    let mut mesh = eframe::egui::Mesh::with_texture(video);
    mesh.add_rect_with_uv(at(100.0, 100.0, 300.0, 300.0), Rect::NOTHING, Color32::WHITE);
    let under = [all[0].clone(), ClippedShape { shape: mesh.into(), ..all[0].clone() }];
    assert_eq!(seen(under.to_vec(), &[video], 1.0).len(), 5, "its ground is only around it");
    assert_eq!(seen(under.to_vec(), &[], 1.0).len(), 2, "one that may be transparent hides nothing");
    assert_eq!(seen(all[3..5].to_vec(), &[], 1.0).len(), 2, "small ones stay as they are");
}
