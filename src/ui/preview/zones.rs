//! Where apps for short videos put their buttons and texts over the picture. The numbers are those the apps give to people who make
//! ads, which have the most lying over them, so what fits here is seen in every video.
use crate::ui::theme;
use eframe::egui::{Align2, Painter, Rect, Shape, Stroke, pos2, vec2};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum App {
    TikTok,
    Reels,
    Shorts,
}

impl App {
    pub const ALL: [App; 3] = [App::TikTok, App::Reels, App::Shorts];

    pub fn name(self) -> &'static str {
        match self {
            App::TikTok => "TikTok",
            App::Reels => "Instagram Reels",
            App::Shorts => "YouTube Shorts",
        }
    }

    /// What stays free, in parts of the picture: left, top, right, bottom, and from where on down the right side has buttons, with
    /// where the free part ends beside them.
    fn free(self) -> ([f32; 4], Option<[f32; 2]>) {
        match self {
            // ads.tiktok.com/help/article/tiktok-auction-in-feed-ads, "In-Feed Standard", on 720 x 1280
            App::TikTok => ([80.0 / 720.0, 160.0 / 1280.0, 640.0 / 720.0, 840.0 / 1280.0], Some([560.0 / 1280.0, 520.0 / 720.0])),
            // 14 % above, 35 % below and 6 % at the sides, as Meta says for ads in Reels
            App::Reels => ([0.06, 0.14, 0.94, 0.65], None),
            // support.google.com/google-ads/answer/13547298, "Universal safe zones", on 1080 x 1920
            App::Shorts => ([48.0 / 1080.0, 288.0 / 1920.0, 888.0 / 1080.0, 1248.0 / 1920.0], None),
        }
    }
}

/// The upright picture a phone shows of this canvas.
pub fn phone(canvas: Rect) -> Rect {
    let (w, h) = (canvas.width(), canvas.height());
    Rect::from_center_size(canvas.center(), vec2(w.min(h * 9.0 / 16.0), h.min(w * 16.0 / 9.0)))
}

/// what lies under something of the app, side by side and never one over the other
fn covered(app: App, r: Rect) -> Vec<Rect> {
    let ([left, top, right, bottom], buttons) = app.free();
    let part = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(r.min + r.size() * vec2(x0, y0), r.min + r.size() * vec2(x1, y1));
    let mut out = vec![part(0.0, 0.0, 1.0, top), part(0.0, bottom, 1.0, 1.0), part(0.0, top, left, bottom), part(right, top, 1.0, bottom)];
    out.extend(buttons.map(|[from, x]| part(x, from, right, bottom)));
    out
}

pub fn draw(app: App, canvas: Rect, painter: &Painter) {
    let r = phone(canvas);
    for c in covered(app, r) {
        painter.rect_filled(c, 0.0, theme::BAD.gamma_multiply(0.28));
    }
    let ([left, top, right, bottom], buttons) = app.free();
    let [from, x] = buttons.unwrap_or([bottom, right]);
    let line = [[left, top], [right, top], [right, from], [x, from], [x, bottom], [left, bottom]];
    let line = line.map(|[x, y]| r.min + r.size() * vec2(x, y)).to_vec();
    painter.add(Shape::closed_line(line, Stroke::new(1.0, theme::TEXT.gamma_multiply(0.7))));
    let at = pos2(r.center().x, r.min.y + r.height() * top / 2.0);
    painter.text(at, Align2::CENTER_CENTER, app.name(), theme::strong(12.0), theme::TEXT.gamma_multiply(0.8));
}

#[test]
fn the_free_part_and_the_covered_ones_are_the_whole_phone() {
    for canvas in [vec2(1080.0, 1920.0), vec2(1920.0, 1080.0), vec2(500.0, 500.0)] {
        let r = phone(Rect::from_min_size(pos2(7.0, 9.0), canvas));
        assert!((r.width() / r.height() - 9.0 / 16.0).abs() < 1e-4 && canvas.x >= r.width() - 0.01 && canvas.y >= r.height() - 0.01);
        for app in App::ALL {
            let all = covered(app, r);
            for (i, a) in all.iter().enumerate() {
                assert!(r.expand(0.1).contains_rect(*a) && a.is_positive(), "{app:?} {a}");
                assert!(all[i + 1..].iter().all(|b| !a.shrink(0.1).intersects(b.shrink(0.1))), "{app:?}");
            }
            let free = 1.0 - all.iter().map(|a| a.area()).sum::<f32>() / r.area();
            assert!((0.3..0.6).contains(&free), "{app:?}: {free}");
        }
    }
}
