//! The windows of the tutorial: welcome, the list of lessons, leaving, and what comes after the last step.
use super::*;
use crate::ui::mark;
use crate::ui::widgets::{big, modal};
/// the crab beside the words of a window
fn card(ctx: &Context, id: &str, title: &str, words: impl FnOnce(&mut Ui), buttons: impl FnOnce(&mut Ui)) -> egui::ModalResponse<()> {
    modal(ctx, id, 440.0, |ui| {
        ui.horizontal(|ui| {
            mark::large(ui, 96.0);
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.heading(t!(title));
                ui.add_space(4.0);
                words(ui);
            });
        });
        ui.add_space(12.0);
        ui.with_layout(Layout::right_to_left(Align::Center), buttons);
    })
}

/// Whoever opened a project or a file by double click gets that, and a question about work that was lost comes first.
pub(super) fn welcome(ed: &mut Editor, ctx: &Context) {
    if ed.path.is_some() || ed.importing > 0 || *ed.p != Project::default() || ed.files.asks() || ed.lacks.is_some() {
        return;
    }
    let text = t!("Let's cut a short film together. It takes about ten minutes. You can stop anytime and pick up where you left off.");
    let (mut yes, mut no) = (false, false);
    card(
        ctx,
        "welcome",
        t!("Welcome to rustcut"),
        |ui| _ = ui.label(text),
        |ui| {
            yes = ui.add(main("Show me")).clicked();
            no = ui.add(big("I know my way")).clicked();
        },
    );
    no |= ctx.input(|i| i.key_pressed(Key::Escape));
    if yes {
        ed.learn(0);
    }
    if yes || no {
        ed.tutorial.welcome = false;
    }
}

/// Escape is pressed for many things, so this asks. The second one leaves.
pub(super) fn leave(ed: &mut Editor, ctx: &Context) {
    let course = ed.tutorial.tour.as_ref().is_some_and(|t| !LESSONS[t.lesson].parts.is_empty());
    let text = if course {
        t!("The example goes away unless you keep it. You'll find the tutorial in the Help menu, and it picks up where you left off.")
    } else {
        t!("The example goes away unless you keep it. You'll find the tutorial in the Help menu whenever you want it.")
    };
    let (mut on, mut end, mut keep) = (false, false, false);
    let r = card(
        ctx,
        "leave_tutorial",
        t!("Leave the tutorial?"),
        |ui| _ = ui.label(text),
        |ui| {
            end = ui.add(main("Leave")).clicked();
            keep = ui.add(big("Keep the example")).clicked();
            on = ui.add(big("Keep going")).clicked();
        },
    );
    if on || r.backdrop_response.clicked() {
        ed.tutorial.tour.iter_mut().for_each(|t| t.leaving = false);
    } else if keep {
        ed.keep_example();
    } else if end || r.should_close() {
        ed.end_tutorial();
    }
}

/// All lessons with a tick at those that were done.
pub(super) fn list(ed: &mut Editor, ctx: &Context) {
    let done = ed.tutorial.tour.as_ref().is_some_and(|t| t.now_step().is_none());
    let title = if ed.settings.learned.is_empty() { t!("What do you want to learn?") } else { t!("What do you want to learn next?") };
    let (mut chosen, mut end, mut keep) = (None, false, false);
    let back = ed.tutorial.tour.as_ref().is_some_and(|t| t.back.is_some());
    let r = modal(ctx, "lessons", 440.0, |ui| {
        ui.heading(t!(title));
        ui.add_space(6.0);
        widgets::scrolls(ui, "lessons", widgets::room(ctx) - 40.0, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (i, l) in LESSONS.iter().enumerate() {
                let known = ed.settings.learned.iter().any(|k| k == l.key);
                let part = course::steps(l.parts).find(|s| s.2.key == ed.settings.reached).map(|s| t!(s.0.name));
                let goes_on = part.map(|part| tf!("{}, pick up at: {}", t!(l.name), part));
                if widgets::ticked(ui, known, goes_on.as_deref().unwrap_or(l.name)).clicked() {
                    chosen = Some(i);
                }
            }
        });
        ui.add_space(10.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if done {
                end = ui.add(main(if back { t!("Back to my project") } else { t!("Start my own video") })).clicked();
                keep = ui.add(big("Keep the example")).clicked();
            } else {
                end = ui.add(big("Close")).clicked();
            }
        });
    });
    if let Some(i) = chosen {
        ed.tutorial.list = false;
        ed.learn(i);
    } else if keep {
        ed.tutorial.list = false;
        ed.keep_example();
    } else if end || r.should_close() {
        ed.tutorial.list = false;
        if done {
            ed.end_tutorial();
        }
    }
}

pub(super) fn the_end(ed: &mut Editor, ctx: &Context) {
    if ed.tutorial.tour.as_ref().is_some_and(|t| t.lesson > 0) {
        ed.tutorial.list = true;
        return;
    }
    if ed.search.is_some() || ctx.memory(|m| m.top_modal_layer()).is_some_and(|l| l.id != Name::unique("tutorial_done")) {
        return;
    }
    let (mut end, mut talk) = (false, false);
    let back = ed.tutorial.tour.as_ref().is_some_and(|t| t.back.is_some());
    card(
        ctx,
        "tutorial_done",
        t!("Congratulations! You know the basics of editing in rustcut."),
        |ui| _ = ui.label(t!("Was everything clear? If something wasn't, or you have an idea, tell us, we read everything.")),
        |ui| {
            end = ui.add(main(if back { t!("Back to my project") } else { t!("Start my own video") })).clicked();
            talk = ui.add(big("Tell us on Discord")).clicked();
        },
    );
    if talk {
        ctx.open_url(egui::OpenUrl::new_tab(ABOUT_COURSES));
    } else if end || ctx.input(|i| i.key_pressed(Key::Escape)) {
        ed.end_tutorial();
    }
}
