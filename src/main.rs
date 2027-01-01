#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// first, the others use its macros
#[macro_use]
mod lang;

mod audio;
mod capture;
mod checkup;
mod cli;
mod collect;
mod crash;
mod exchange;
mod export;
mod fetch;
mod freesound;
mod light;
mod lock;
mod media;
mod memory;
mod model;
mod opens;
mod packs;
mod plugins;
mod presence;
mod render;
mod speech;
mod spell;
mod template;
mod ui;
mod update;
mod voices;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // it is there to die instead of rustcut, whoever has started it says so
    match &args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["plugin", "look", file] => std::process::exit(plugins::look(file.as_ref()).is_err() as i32),
        ["plugin", file] => std::process::exit(plugins::run(file.as_ref()).is_err() as i32),
        _ => {}
    }
    // it is there to die instead of the others, nobody has to hear of that
    let tries = args.first().is_some_and(|a| a == "effect");
    crash::watch(Some(&ui::config_dir()).filter(|_| !tries).map(|d| d.as_path()));
    if cli::wants(&args) {
        std::process::exit(cli::run(&args));
    }
    let end = std::panic::catch_unwind(|| ui::start(args.first().map(Into::into))).unwrap_or_else(|e| {
        crash::ended();
        std::panic::resume_unwind(e)
    });
    if let Err(e) = end {
        // without a console this is the only way to tell anyone
        rfd::MessageDialog::new().set_title("rustcut").set_level(rfd::MessageLevel::Error).set_description(&e).show();
        std::process::exit(1);
    }
}
