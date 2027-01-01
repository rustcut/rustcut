use super::{State, begin, size_name};
use crate::ui::Editor;
use crate::ui::widgets::{big, main, modal};
use eframe::egui::{self, RichText};
use std::time::SystemTime;

/// There are files with these names already. Nothing happens to them without a clear yes.
pub fn show(ed: &mut Editor, st: &mut State, ctx: &egui::Context) {
    let Some(all) = &st.ask else { return };
    let name = |p: &std::path::Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let there: Vec<_> = all.iter().filter(|s| s.path.exists()).collect();
    // it went away while the question was there
    let set = there.first().copied().unwrap_or(&all[0]);
    let mut go = None;
    let r = modal(ctx, "replace export", 420.0, |ui| {
        let text = if there.len() > 1 {
            ui.heading(tf!("Replace {} files?", there.len()));
            let names = there.iter().map(|s| name(&s.path)).collect::<Vec<_>>().join(", ");
            tf!("These are already in this folder: {names}. Replacing them can't be undone.")
        } else {
            ui.heading(tf!("Replace {}?", name(&set.path)));
            let old = std::fs::metadata(&set.path).ok();
            let age = old.as_ref().and_then(|m| m.modified().ok()).and_then(|t| SystemTime::now().duration_since(t).ok());
            let size = size_name(old.map_or(0, |m| m.len()));
            let old = age.map_or(size.clone(), |a| tf!("{size}, from {}", ago(a.as_secs())));
            tf!("There is already a file with this name in this folder: {old}. Replacing it can't be undone.")
        };
        ui.label(RichText::new(text).weak());
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let keep = if there.len() > 1 { t!("Keep all") } else { t!("Keep both") };
            if let Some(free) = st.free(set)
                && ui.add(main(keep)).on_hover_text(tf!("Export as {}", name(&free))).clicked()
            {
                go = Some(false);
            }
            if ui.add(big("Replace")).clicked() {
                go = Some(true);
            }
            if ui.add(big("Cancel")).clicked() {
                ui.close();
            }
        });
    });
    if let Some(replace) = go {
        let mut all = st.ask.take().unwrap();
        for s in all.iter_mut().filter(|s| s.path.exists()) {
            s.replace = replace;
            if !replace {
                s.path = st.free(s).unwrap_or(std::mem::take(&mut s.path));
            }
        }
        // from inside of a compound clip it is still the whole video
        let main = st.main.as_ref().filter(|m| !st.inner && std::sync::Arc::ptr_eq(&m.0, &ed.p));
        let p = main.map_or_else(|| ed.p.clone(), |m| m.1.clone());
        begin(ed, st, &p, all);
    } else if r.should_close() {
        st.ask = None;
    }
}

fn ago(secs: u64) -> String {
    match secs {
        0..60 => t!("just now").into(),
        60..120 => t!("1 minute ago").into(),
        120..3600 => tf!("{} minutes ago", secs / 60),
        3600..7200 => t!("1 hour ago").into(),
        7200..86400 => tf!("{} hours ago", secs / 3600),
        86400..172_800 => t!("1 day ago").into(),
        _ => tf!("{} days ago", secs / 86400),
    }
}

#[test]
fn ages_in_words() {
    assert_eq!([5, 60, 7300, 200000].map(ago), ["just now", "1 minute ago", "2 hours ago", "2 days ago"]);
}
