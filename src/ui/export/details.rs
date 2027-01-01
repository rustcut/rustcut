//! Everything about an export that a goal decides by itself: folded away below the goals, in groups, for those who want to say it.
use super::choice::{BEST, Choice, GOOD, SMALL, Size, exact_fps, quality_words};
use super::goal::Goal;
use super::{State, fps_name, original};
use crate::audio::{By, stems};
use crate::export::{Format, PROFILES, encoder_name};
use crate::model::{Fps, Project};
use crate::ui::widgets::{self, dropdown, slider};
use crate::ui::{Editor, reach, theme};
use eframe::egui::{self, DragValue, Grid, Label, RichText, TextEdit, Ui, vec2};

/// from the names to the edge of the window
const WIDE: f32 = 300.0;

/// A heading and its rows, nothing when there are none.
fn group(ui: &mut Ui, name: &str, rows: impl FnOnce(&mut Ui)) {
    ui.add_space(6.0);
    ui.label(RichText::new(t!(name)).font(theme::strong(theme::BODY.size)));
    Grid::new(name).num_columns(2).spacing(vec2(12.0, 8.0)).show(ui, rows);
}

/// Half a row of choices, like all others in this part.
fn one_of(ui: &mut Ui, all: &[(&str, &str, bool)]) -> Option<usize> {
    let (rect, _) = ui.allocate_exact_size(vec2(WIDE, theme::ROW), egui::Sense::hover());
    widgets::choice(ui, rect, all)
}

/// What stands before a row, as wide in every group.
fn called(ui: &mut Ui, text: &str) -> egui::Response {
    ui.horizontal(|ui| {
        ui.set_min_width(72.0 + 24.0 * crate::lang::now().room);
        ui.weak(text)
    })
    .inner
}

fn note(ui: &mut Ui, text: &str) {
    ui.label("");
    ui.vertical(|ui| {
        ui.set_max_width(WIDE);
        ui.add(Label::new(RichText::new(text).weak()).wrap());
    });
    ui.end_row();
}

/// `p` as it will be exported. `known`: the encoders that work here, None while that is being found out.
pub(super) fn show(ed: &mut Editor, st: &mut State, c: &mut Choice, p: &Project, known: Option<&[&'static str]>, ui: &mut Ui) {
    let picture = !c.format.sound_only();
    group(ui, if picture { t!("Picture") } else { t!("Format") }, |ui| {
        called(ui, t!("Format"));
        let name = Format::ALL.iter().find(|f| f.0 == c.format).unwrap().1;
        dropdown("format", WIDE, t!(name)).show_ui(ui, |ui| {
            for (f, name, _) in Format::ALL {
                ui.selectable_value(&mut c.format, f, t!(name));
            }
        });
        ui.end_row();
        if !picture {
            return;
        }
        size(ed, c, p, ui);
        if c.format == Format::Png {
            return;
        }
        rate(c, p, ui);
        if c.format.video() {
            quality(ed, st, c, p, known, ui);
            captions(st, p, ui);
            if !c.format.editing() {
                called(ui, t!("File"));
                let all = [
                    ("MP4", t!("Plays everywhere"), !c.mkv),
                    ("MKV", t!("For players on a computer. A file that was cut off still plays"), c.mkv),
                ];
                if let Some(i) = one_of(ui, &all) {
                    c.mkv = i == 1;
                }
                ui.end_row();
            }
        }
        let marks = p.marks().iter().filter(|m| !m.2.found).count() + p.marks_inside().len();
        if c.format.video() && marks > 0 {
            called(ui, t!("Chapters"));
            ui.checkbox(&mut c.chapters, tf!("Make chapters of the {marks} markers"))
                .on_hover_text(t!("Players show them as places to jump to"));
            ui.end_row();
        }
        if (c.format.video() || c.format == Format::Gif) && !p.globe {
            called(ui, t!("Watermark"));
            ui.checkbox(&mut ed.settings.mark, t!("Small rustcut logo in the corner"))
                .on_hover_text(t!("Tells others about rustcut. It stays on for all your videos until you switch it off."));
            ui.end_row();
        }
    });
    if c.format.video() || c.format.sound_only() {
        sound(c, p, ui);
    }
    group(ui, "Other files", |ui| {
        called(ui, t!("Also as")).on_hover_text(t!("One press of the button makes all of these files, one after the other"));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for f in c.can_also().collect::<Vec<_>>() {
                let on = c.also.contains(&f);
                let hint = match f {
                    Format::Gif => t!("A small one to send: 480 pixels, 20 pictures a second"),
                    f => t!(Format::ALL.iter().find(|x| x.0 == f).unwrap().1),
                };
                if ui.selectable_label(on, f.ext().to_uppercase()).on_hover_text(hint).clicked() {
                    if on { c.also.retain(|x| *x != f) } else { c.also.push(f) }
                }
            }
        });
        ui.end_row();
        crate::ui::exchange::offer(ed, ui);
    });
    group(ui, "Keep these settings", |ui| {
        called(ui, t!("Name"));
        ui.horizontal(|ui| {
            let word = t!("Save");
            let room = widgets::toggle_room(ui, word, 60.0);
            ui.add(TextEdit::singleline(&mut st.preset).desired_width(WIDE - room - 8.0));
            let name = st.preset.trim().to_string();
            let save = ui.add_enabled(!name.is_empty(), egui::Button::new(word).min_size(vec2(room, theme::ROW)));
            if save.on_hover_text(t!("It gets a line of its own among the goals above")).clicked() {
                ed.settings.export_presets.insert(name.clone(), c.kept());
                (c.goal, c.changed) = (Some(Goal::Mine(name)), false);
                st.preset.clear();
            }
        });
        ui.end_row();
    });
}

fn size(ed: &Editor, c: &mut Choice, p: &Project, ui: &mut Ui) {
    let most = ed.renderer.gpu.device.limits().max_texture_dimension_2d;
    called(ui, t!("Resolution"));
    ui.horizontal(|ui| {
        let name = |s: Size| {
            let (w, h) = Choice { size: s, ..Default::default() }.size_of((p.w, p.h));
            match s {
                Size::Project => tf!("Same as project, {w} x {h}"),
                Size::Short(2160) => tf!("4K, {w} x {h}"),
                Size::Short(s) => tf!("{s}p, {w} x {h}"),
                Size::Exact(..) => tf!("Own size, {w} x {h}"),
            }
        };
        ui.spacing_mut().item_spacing.x = 4.0;
        // the numbers stand beside it
        let short = match c.size {
            Size::Project => t!("Same as project").to_string(),
            Size::Short(2160) => "4K".into(),
            Size::Short(s) => tf!("{s}p"),
            Size::Exact(..) => t!("Own size").into(),
        };
        dropdown("size", WIDE - 140.0, short).show_ui(ui, |ui| {
            for s in [Size::Project, Size::Short(480), Size::Short(720), Size::Short(1080), Size::Short(1440), Size::Short(2160)] {
                ui.selectable_value(&mut c.size, s, name(s));
            }
        });
        let (mut w, mut h) = c.size_of((p.w, p.h));
        let field = |ui: &mut Ui, v: &mut u32, letter: &str, hint: &str| {
            let d = DragValue::new(v).range(16..=most).speed(2).prefix(letter);
            ui.add_sized(vec2(64.0, theme::ROW), d).on_hover_text(hint).changed()
        };
        if field(ui, &mut w, t!("W "), t!("Exact width")) | field(ui, &mut h, t!("H "), t!("Exact height")) {
            c.size = Size::Exact(w, h);
        }
    });
    ui.end_row();
    let (w, h) = c.size_of((p.w, p.h));
    if matches!(c.size, Size::Exact(..)) && (w as f32 * p.h as f32 / (h as f32 * p.w as f32) - 1.0).abs() > 0.01 {
        note(ui, t!("Another shape than the project, so there are bars beside the video. The picture shows them."));
    }
}

fn rate(c: &mut Choice, p: &Project, ui: &mut Ui) {
    called(ui, t!("Frame rate"));
    let name = |f: Option<Fps>| match f {
        None => tf!("Same as project, {}", fps_name(p.fps)),
        Some(f) => tf!("{} frames per second", fps_name(f)),
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        dropdown("fps", WIDE - 68.0, name(c.fps)).show_ui(ui, |ui| {
            ui.selectable_value(&mut c.fps, None, name(None));
            for f in [24.0, 25.0, 30.0, 50.0, 60.0].map(exact_fps) {
                ui.selectable_value(&mut c.fps, Some(f), name(Some(f)));
            }
        });
        let mut x = c.fps.unwrap_or(p.fps).f64();
        let d = DragValue::new(&mut x).range(1.0..=480.0).speed(0.1).max_decimals(3);
        if ui.add_sized(vec2(64.0, theme::ROW), d).on_hover_text(t!("Exact frame rate")).changed() {
            c.fps = Some(exact_fps(x));
        }
    });
    ui.end_row();
}

fn quality(ed: &mut Editor, st: &State, c: &mut Choice, p: &Project, known: Option<&[&'static str]>, ui: &mut Ui) {
    called(ui, t!("Quality"));
    if let Some(now) = c.format.profile(&c.profile) {
        let all: Vec<_> = PROFILES.iter().filter(|q| q.format == c.format).collect();
        if let Some(i) = one_of(ui, &all.iter().map(|q| (q.name, q.hint, q.key == now.key)).collect::<Vec<_>>()) {
            c.profile = all[i].key.into();
        }
        ui.end_row();
        return note(ui, &format!("{}.", t!(now.hint)));
    }
    let all = [
        (Some(SMALL), t!("Smaller file"), t!("For sending in a chat")),
        (Some(GOOD), t!("Recommended"), t!("Looks very good everywhere")),
        (Some(BEST), t!("Best"), t!("Hard to tell from the original, large file")),
        (None, t!("Original"), t!("Copies the pictures of clips that were only cut, without loss and much faster")),
    ];
    let free = !c.by_rate && !c.by_size;
    let now = if c.original { None } else { Some(c.quality) };
    if let Some(i) = one_of(ui, &all.map(|(q, name, hint)| (name, hint, (c.original || free) && now == q))) {
        (c.quality, c.original) = (all[i].0.unwrap_or(c.quality), all[i].0.is_none());
        (c.by_rate, c.by_size) = (false, false);
    }
    ui.end_row();
    // with this goal it stands above
    let told = if c.original { c.goal != Some(Goal::Best) } else { st.could_copy() };
    if told {
        ui.label("");
        ui.vertical(|ui| {
            ui.set_max_width(WIDE);
            original::row(ed, st, c, p, ui);
        });
        ui.end_row();
    }
    if c.original {
        return;
    }
    called(ui, t!("Set size by"));
    let all = [
        (t!("Quality"), t!("The file gets as large as it takes"), free),
        (t!("Bitrate"), t!("A fixed amount of data per second, when a site asks for it"), c.by_rate && !c.by_size),
        (t!("File size"), t!("Never larger than this, for chats and mail"), c.by_size),
    ];
    if let Some(i) = one_of(ui, &all) {
        (c.by_rate, c.by_size) = (i == 1, i == 2);
    }
    ui.end_row();
    ui.label("");
    let name = all[all.iter().position(|a| a.2).unwrap_or(0)].0;
    let r = ui.horizontal(|ui| {
        if c.by_size {
            ui.add(DragValue::new(&mut c.mb).range(1..=100_000).speed(0.5).suffix(t!(" MB")));
        } else if c.by_rate {
            let mut m = c.kbit as f64 / 1000.0;
            if ui.add(DragValue::new(&mut m).range(0.1..=800.0).speed(0.1).suffix(t!(" Mbit/s"))).changed() {
                c.kbit = (m * 1000.0).round() as u32;
            }
            ui.weak(t!("YouTube suggests 8 for 1080p and 45 for 4K"));
        } else {
            slider(ui, egui::Slider::new(&mut c.quality, 0..=100));
            ui.weak(t!(quality_words(c.quality)));
        }
    });
    reach::called(ui, r.response.rect, name);
    ui.end_row();

    called(ui, t!("Encoder"));
    // one from another format or another PC does not count
    if known.is_some_and(|k| !k.contains(&c.encoder.as_str())) {
        c.encoder.clear();
    }
    let full = |e: &str| format!("{} ({e})", t!(encoder_name(e)));
    let best = known.and_then(|k| k.first());
    let auto = best.map_or(t!("Automatic").into(), |e| tf!("Automatic: {}", full(e)));
    // closed it has no room for the technical name
    let text = match best {
        _ if !c.encoder.is_empty() => t!(encoder_name(&c.encoder)).into(),
        Some(e) => tf!("Automatic: {}", t!(encoder_name(e))),
        None => auto.clone(),
    };
    dropdown("encoder", WIDE, text).show_ui(ui, |ui| {
        ui.selectable_value(&mut c.encoder, String::new(), auto);
        for e in known.unwrap_or_default() {
            ui.selectable_value(&mut c.encoder, e.to_string(), full(e));
        }
    });
    ui.end_row();
    if known.is_none() {
        ui.label("");
        ui.horizontal(|ui| {
            ui.spinner();
            ui.weak(t!("Finding out what this computer can do"));
        });
        ui.end_row();
    }
}

fn sound(c: &mut Choice, p: &Project, ui: &mut Ui) {
    let wide = p.speakers.wide() && c.format != Format::Mp3;
    let packed = c.format.video() && !c.format.editing() || c.format == Format::Mp3;
    let split = matches!(c.format, Format::Wav | Format::Flac);
    if !wide && !packed && !split {
        return;
    }
    group(ui, "Sound", |ui| {
        if packed {
            called(ui, t!("Sound quality"));
            dropdown("sound", 140.0, tf!("{} kbit/s", c.sound_kbit)).show_ui(ui, |ui| {
                for k in [96, 128, 192, 256, 320] {
                    ui.selectable_value(&mut c.sound_kbit, k, tf!("{k} kbit/s"));
                }
            });
            ui.end_row();
        }
        if wide {
            called(ui, t!("Speakers"));
            let wide = tf!("All {wide} of the project", wide = p.speakers.names().len());
            let all = [(&*wide, "", !c.stereo), (t!("Two"), t!("Everything mixed down to left and right, plays everywhere"), c.stereo)];
            if let Some(i) = one_of(ui, &all) {
                c.stereo = i == 1;
            }
            ui.end_row();
        }
        if split {
            parts(c, p, ui);
        }
    });
}

fn parts(c: &mut Choice, p: &Project, ui: &mut Ui) {
    let some = |by| stems(p, by).len() > 1;
    let (tracks, groups) = (some(By::Track), some(By::Group) && !p.buses.is_empty());
    if !tracks && !groups {
        return;
    }
    let all = [
        (None, true, t!("One mix"), t!("The sound as you hear it")),
        (Some(By::Track), tracks, t!("Each track"), t!("A file for every track that can be heard, also through its group")),
        (Some(By::Group), groups, t!("Each group"), t!("A file for every group and shared effect, and for tracks that are in no group")),
    ];
    let all: Vec<_> = all.into_iter().filter(|a| a.1).collect();
    called(ui, t!("Files"));
    let now = c.stems.filter(|by| if *by == By::Track { tracks } else { groups });
    if let Some(i) = one_of(ui, &all.iter().map(|a| (a.2, a.3, now == a.0)).collect::<Vec<_>>()) {
        c.stems = all[i].0;
    }
    ui.end_row();
    if now.is_some() {
        note(ui, t!("All start together. They include effects, faders, ducking and the volume of the master, but not its limiter."));
    }
}

/// A row for every list of captions, most videos have one or none.
fn captions(st: &mut State, p: &Project, ui: &mut Ui) {
    for (n, (name, _, hidden)) in p.caption_names().into_iter().enumerate() {
        called(ui, if n == 0 { t!("Captions") } else { "" });
        let on = st.apart.contains(&name);
        let burnt = if hidden {
            (t!("Not included"), t!("Their track is hidden"))
        } else {
            (t!("In the picture"), t!("Always visible, on every phone and site"))
        };
        let track =
            (t!("Can be turned off"), t!("As a track of its own in the file. Players like VLC show it, many sites and phones do not"));
        let now = if on { track.0 } else { burnt.0 }.to_lowercase();
        let text = format!("{}: {now}", widgets::seen(&crate::lang::given(&name)));
        dropdown(("captions", n), WIDE, text).show_ui(ui, |ui| {
            for (is, (word, hint)) in [(false, burnt), (true, track)] {
                if ui.selectable_label(on == is, word).on_hover_text(hint).clicked() {
                    if is {
                        st.apart.insert(name.clone())
                    } else {
                        st.apart.remove(&name)
                    };
                }
            }
        });
        ui.end_row();
    }
}
