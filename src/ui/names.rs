//! Writes what can be read or pressed in the window and where into the file RUSTCUT_NAMES, so that tools/shot.sh finds
//! buttons by their names. Only in debug builds.
use eframe::egui::{self, Context, FullOutput, RawInput, Rect, Shape};
use std::{collections::HashMap, path::PathBuf};

/// the file, and which windows are being drawn: one can be inside of another
pub struct Names(PathBuf, Vec<egui::ViewportId>);

impl Names {
    pub fn wanted() -> Option<Names> {
        Some(Names(std::env::var_os("RUSTCUT_NAMES")?.into(), vec![]))
    }
}

/// Takes the texts out of what is painted, from the back to the front. The first `named` in `out` are widgets.
fn painted(s: &Shape, clip: Rect, named: usize, out: &mut Vec<(Rect, String)>) {
    match s {
        Shape::Vec(all) => all.iter().for_each(|s| painted(s, clip, named, out)),
        // a menu or a dialog covers the texts under it
        Shape::Rect(r) if r.fill.a() == 255 => {
            let over = r.rect.intersect(clip);
            let mut i = 0;
            out.retain(|(at, _)| (i < named || !over.contains(at.center()), i += 1).0);
        }
        Shape::Text(t) => {
            let at = t.visual_bounding_rect().intersect(clip);
            let text = t.galley.text();
            // signs are letters of a font of their own, and a button has painted its name itself
            let own = |(r, name): &(Rect, String)| name == text && r.contains(at.center());
            if at.is_positive() && text.contains(|c: char| c.is_ascii_graphic() || c.is_alphabetic()) && !out.iter().any(own) {
                out.push((at, text.into()));
            }
        }
        _ => {}
    }
}

impl egui::Plugin for Names {
    fn debug_name(&self) -> &'static str {
        "names"
    }
    fn input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        self.1.push(input.viewport_id);
        ctx.enable_accesskit(); // it has the names of buttons that only show a sign
    }
    fn output_hook(&mut self, ctx: &Context, out: &mut FullOutput) {
        if self.1.pop() != Some(egui::ViewportId::ROOT) {
            return;
        }
        let windows = |n: &egui::accesskit::Node| matches!(n.role(), egui::Role::Window | egui::Role::Dialog);
        let nodes = out.platform_output.accesskit_update.iter().flat_map(|u| &u.nodes).filter(|(_, n)| !windows(n));
        let names: HashMap<_, _> = nodes.filter_map(|(id, n)| Some((*id, n.label().or(n.value())?.to_string()))).collect();
        let widgets: Vec<_> = ctx.viewport(|v| {
            let all = &v.prev_pass.widgets;
            all.layers().flat_map(|(_, w)| w).filter(|w| w.interact_rect.is_positive()).cloned().collect()
        });
        let on_top = |w: &egui::WidgetRect| ctx.layer_id_at(w.interact_rect.center()).is_none_or(|l| l == w.layer_id);
        let named = |w: &egui::WidgetRect| {
            let name = names.get(&w.id.accesskit_id()).filter(|n| !n.trim().is_empty())?;
            Some((on_top(w), (w.interact_rect, name.clone())))
        };
        let (front, mut all): (Vec<bool>, Vec<_>) = widgets.iter().filter_map(named).unzip();
        let count = all.len();
        out.shapes.iter().for_each(|s| painted(&s.shape, s.clip_rect, count, &mut all));
        // what lies under a menu or a dialog goes only now, or its painted name would count as a text of its own
        let mut front = front.into_iter();
        all.retain(|_| front.next().unwrap_or(true));
        all.sort_by(|(a, _), (b, _)| a.min.y.total_cmp(&b.min.y).then(a.min.x.total_cmp(&b.min.x)));
        let scale = ctx.pixels_per_point();
        let line = |(r, name): &(Rect, String)| {
            let at = r.center() * scale;
            format!("{:.0} {:.0}\t{}\n", at.x, at.y, name.replace(['\n', '\t'], " "))
        };
        let half = self.0.with_extension("half");
        // the script may read at any time, so it only ever sees whole files
        let _ = std::fs::write(&half, all.iter().map(line).collect::<String>()).and_then(|_| std::fs::rename(&half, &self.0));
    }
}
