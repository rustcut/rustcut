//! The picture in the export window: any frame as the file will have it, and the line one moves through the video with.
use super::choice::Choice;
use crate::export::{Settings, mark};
use crate::model::Project;
use crate::render::Renderer;
use crate::ui::widgets::clock;
use crate::ui::{Editor, reach, theme};
use eframe::egui::{self, Align2, Color32, ColorImage, CursorIcon, Rect, Sense, TextureHandle, Ui, pos2, vec2};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

type Drawn = (Renderer, [Option<ColorImage>; 2]);

/// drawn apart from the picture of the player
#[derive(Default)]
pub(super) struct Shot {
    of: Option<(Arc<Project>, i64, (u32, u32))>,
    /// the picture, and the wide one around it when its sides are cut off
    tex: [Option<TextureHandle>; 2],
    size: (u32, u32),
    renderer: Option<Renderer>,
    job: Option<Receiver<Drawn>>,
    /// the frame somebody has gone to with the line below it, None for the playhead
    pub at: Option<i64>,
    /// the project as it is seen in the file, and what it was made of
    bare: Option<(Arc<Project>, BTreeSet<String>, bool, Arc<Project>)>,
}

/// the same, as large as it can be there
pub(super) fn into(size: (u32, u32), rect: Rect) -> Rect {
    let size = vec2(size.0.max(1) as f32, size.1.max(1) as f32);
    Rect::from_center_size(rect.center(), size * (rect.width() / size.x).min(rect.height() / size.y))
}

pub(super) fn whole() -> Rect {
    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))
}

impl Shot {
    /// Without the captions that get a track of their own, and with the mark of rustcut.
    fn bare(&mut self, p: &Arc<Project>, set: &Settings) -> Arc<Project> {
        let apart: BTreeSet<String> = set.captions.iter().cloned().collect();
        if apart.is_empty() && !set.mark {
            return p.clone();
        }
        let same = |b: &&(Arc<Project>, BTreeSet<String>, bool, Arc<Project>)| Arc::ptr_eq(&b.0, p) && b.1 == apart && b.2 == set.mark;
        if let Some(b) = self.bare.as_ref().filter(same) {
            return b.3.clone();
        }
        let mut q = (**p).clone();
        q.hide_captions(&set.captions);
        if set.mark {
            let _ = mark::put(&mut q);
        }
        let q = Arc::new(q);
        self.bare = Some((p.clone(), apart, set.mark, q.clone()));
        q
    }

    /// Which frame is seen. Many videos start black, so nobody gets to see the first one without asking for it.
    pub(super) fn frame(&self, p: &Project, head: i64, exact: bool) -> i64 {
        let head = self.at.unwrap_or(if head == 0 && !exact { (p.fps.f64() as i64).min(p.duration() / 3) } else { head });
        head.min(p.length() - 1).max(0)
    }

    /// Frame `frame` of `p` in `rect`. `wide` is the project before it was turned upright: what is lost of it stays to be seen, dark.
    pub(super) fn show(
        &mut self,
        ed: &Editor,
        (p, set): (&Arc<Project>, &Settings),
        wide: Option<&Arc<Project>>,
        frame: i64,
        ui: &Ui,
        rect: Rect,
    ) {
        let ctx = ui.ctx();
        if let Some((r, images)) = self.job.as_ref().and_then(|j| j.try_recv().ok()) {
            (self.renderer, self.job) = (Some(r), None);
            self.tex = images.map(|i| i.map(|i| ctx.load_texture("export picture", i, Default::default())));
            self.size = self.of.as_ref().map_or((16, 9), |o| o.2);
        }
        ui.painter().rect_filled(rect, theme::ROUND, theme::BACK);
        let size = (set.w, set.h);
        let p = self.bare(p, set);
        let new = self.of.as_ref().is_none_or(|o| !Arc::ptr_eq(&o.0, &p) || o.1 != frame || o.2 != size);
        if new && self.job.is_none() && ed.rate == 0.0 && p.duration() > 0 {
            let dots = ctx.pixels_per_point();
            let px = |size: (u32, u32), room: Rect| {
                let r = into(size, room).size() * dots;
                ((r.x as u32).max(2), (r.y as u32).max(2))
            };
            let own = px(size, rect);
            let around = wide.map(|w| (w.clone(), ((own.1 as f32 * w.w as f32 / w.h as f32) as u32, own.1)));
            let (tx, rx) = channel();
            let (old, gpu, ctx, bank) = (self.renderer.take(), ed.renderer.gpu.clone(), ctx.clone(), ed.bank.clone());
            let moving = ui.input(|i| i.pointer.primary_down());
            self.of = Some((p.clone(), frame, size));
            std::thread::spawn(move || {
                let mut r = old.unwrap_or_else(|| Renderer::new(gpu.clone()));
                r.sound = bank;
                let images = [around, Some((p, own))].map(|one| {
                    let (p, px) = one?;
                    r.draw(&p, frame, px, true);
                    let data = r.grab(false).read(&gpu).ok()?;
                    Some(ColorImage::from_rgba_unmultiplied([px.0 as usize, px.1 as usize], &data))
                });
                // the files stay open as long as the line is being dragged
                r.pool.close_unused(if moving { Duration::from_secs(5) } else { Duration::ZERO });
                let [around, own] = images;
                let _ = tx.send((r, [own, around]));
                ctx.request_repaint();
            });
            self.job = Some(rx);
        }
        let paint = ui.painter().with_clip_rect(rect);
        let at = into(self.size, rect);
        if let Some(t) = &self.tex[1] {
            let [w, h] = t.resolution();
            let around = Rect::from_center_size(at.center(), vec2(at.height() * w as f32 / h as f32, at.height()));
            paint.image(t.id(), around, whole(), theme::BEHIND);
        }
        if let Some(t) = &self.tex[0] {
            paint.image(t.id(), at, whole(), Color32::WHITE);
        }
    }

    /// The line below the picture: where it is, and which part is exported.
    pub(super) fn line(&mut self, p: &Project, c: &Choice, frame: i64, ui: &mut Ui) {
        let all = p.duration().max(p.range.map_or(0, |r| r.1.min(p.length()))).max(1);
        ui.horizontal(|ui| {
            let time = format!("{} / {}", clock(p.fps.secs(frame)), clock(p.fps.secs(all)));
            let wide = ui.painter().layout_no_wrap(time.clone(), theme::BODY, theme::TEXT).size().x + 10.0;
            let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width() - wide, theme::ROW), Sense::click_and_drag());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, t!("Look through the video")));
            let bar = rect.shrink2(vec2(5.0, 0.0));
            let x = |f: i64| bar.left() + bar.width() * f as f32 / all as f32;
            let strip = |a: f32, b: f32| Rect::from_x_y_ranges(a..=b, rect.center().y - 2.0..=rect.center().y + 2.0);
            ui.painter().rect_filled(strip(bar.left(), bar.right()), theme::ROUND, theme::RAISED);
            let (from, to) = p.range.filter(|_| c.marked).unwrap_or((0, p.duration()));
            ui.painter().rect_filled(strip(x(from), x(to.min(all))), theme::ROUND, theme::DIM);
            let hand = Rect::from_center_size(pos2(x(frame), rect.center().y), vec2(6.0, 16.0));
            ui.painter().rect_filled(hand, theme::ROUND, theme::TEXT);
            let r = r.on_hover_cursor(CursorIcon::ResizeHorizontal);
            if let Some(at) = r.interact_pointer_pos().filter(|_| r.is_pointer_button_down_on()) {
                let k = ((at.x - bar.left()) / bar.width()).clamp(0.0, 1.0);
                self.at = Some(((k * all as f32) as i64).min(all - 1));
            }
            let by = reach::arrows(ui, &r, true, false).x as i64;
            if by != 0 {
                self.at = Some((frame + by).clamp(0, all - 1));
            }
            let at = pos2(rect.right() + wide, rect.center().y);
            ui.painter().text(at, Align2::RIGHT_CENTER, time, theme::BODY, theme::DIM);
        });
    }
}
