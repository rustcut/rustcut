use crate::audio::{Bank, By};
use crate::checkup;
use crate::export::{self, Format, Progress, Settings};
use crate::media::HWACCEL;
use crate::model::{Fps, Project};
use crate::render::{Gpu, read_carefully, try_effect};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

const HELP: &str = "rustcut                            open the editor
rustcut project.rustcut            open a project
rustcut render project.rustcut out.mp4 [options]
rustcut encoders                   list the encoders that work on this computer
rustcut check                      try all decoders and encoders, playback and export, takes a minute
rustcut effect FILE.wgsl           does this effect or transition of your own work, and what is wrong with it
rustcut mcp                        for an AI like Claude: lets it edit what is open in the window, when the settings allow it
rustcut mcp project.rustcut        the same on a project file, without a window

render options:
  --codec h264|hevc|av1            default h264
  --codec prores|dnxhr             for further editing, the output ends with .mov
  --profile NAME                   proxy, lt, 422, hq or 4444 (transparent) for prores, lb, sq, hq or hqx for dnxhr
  --encoder NAME                   default: the first one that works
  --size 1920x1080   --fps 60      default: as in the project
  --quality 0-100                  default 70
  --bitrate KBIT                   instead of --quality
  --end picture|sound              music longer than the video: end with the last picture, or go on in black until it is over,
                                   default: as in the project
  --copy exact|keys                take over the pictures of clips that were only cut, without loss and much faster. Few around the
                                   cuts are encoded anew, with keys none are and clips may begin a little earlier.
                                   The codec stays that of the files, and what can not be copied is encoded as usual
  --captions NAME                  these captions can be switched on and off, and are not in the picture
  --software-decode                do not decode on the graphics card
gif, mp3, wav, flac and png are picked by the file name

these write a new folder, the output has no ending:
rustcut render project.rustcut FOLDER --codec png                                 a picture for every frame
rustcut render project.rustcut FOLDER --stems tracks|groups [--codec wav|flac]    sound in several files, together the mix";

pub fn wants(args: &[String]) -> bool {
    matches!(args.first().map(|s| s.as_str()), Some("render" | "encoders" | "check" | "effect" | "mcp" | "help" | "--help" | "-h"))
}

/// returns the exit code
pub fn run(args: &[String]) -> i32 {
    let words: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    // before there is a console: everything it says goes to the program that started it
    if words[0] == "mcp" {
        return mcp(&words[1..]).map_or_else(|e| (eprintln!("error: {e}"), 1).1, |_| 0);
    }
    #[cfg(windows)]
    // SAFETY: it takes a number and only says no when there is no console
    unsafe {
        unsafe extern "system" {
            fn AttachConsole(process: u32) -> i32;
        }
        AttachConsole(u32::MAX); // a windowed exe has no console of its own
    }
    let r = match words[0] {
        "render" => render(&words[1..]),
        "encoders" => {
            for (f, name, _) in Format::ALL.iter().filter(|f| f.0.video()) {
                println!("{name}: {}", export::working(*f).join(", "));
            }
            Ok(())
        }
        "check" => Gpu::headless().map(|gpu| {
            let shared = checkup::Shared::default();
            checkup::run(&gpu, &crate::ui::config_dir(), &shared, &Default::default(), &|| ());
            let r = shared.lock().unwrap();
            println!("{}\n{}", r.text(), r.summary().unwrap_or_default());
        }),
        "effect" => effect(&words[1..]),
        _ => {
            println!("{HELP}");
            Ok(())
        }
    };
    if let Err(e) = r {
        eprintln!("error: {e}");
        return 1;
    }
    0
}

fn mcp(args: &[&str]) -> Result<(), String> {
    use crate::mcp::{alone::Alone, door, serve, tools};
    use crate::ui::{backup, claim, config_dir};
    let (input, output, tools) = (std::io::stdin().lock(), std::io::stdout(), tools::list());
    let file = match args {
        [] => return door::relay(&config_dir(), input, output, &tools).map_err(|e| e.to_string()),
        [file] if file.ends_with(".rustcut") => std::path::absolute(file).map_err(|e| e.to_string())?,
        _ => return Err(format!("mcp takes nothing or one project file\n\n{HELP}")),
    };
    let s = crate::ui::Settings::load();
    crate::ui::load_plugins();
    crate::ui::load_fonts();
    let _mine = claim(&config_dir().join("autosave"), &file).ok_or("this project is open in a window of rustcut")?;
    let gpu = Gpu::headless()?;
    let old = file.clone();
    let desk = Arc::new(Alone::new(file, gpu.clone(), crate::ui::wishes(&s), move || backup(&config_dir().join("backups"), &old))?);
    crate::ui::effect_files_now(&tools::Desk::now(&*desk)?.p, &gpu);
    let kit = tools::Kit::new(desk, gpu, Bank::default());
    serve(input, output, &tools, |c| kit.call(c));
    // nothing half written stays behind
    kit.jobs.end();
    Ok(())
}

/// The window asks this too, before it lets a file in, see ui/effect_files.rs.
fn effect(args: &[&str]) -> Result<(), String> {
    let [file] = args else { return Err(format!("effect needs a file\n\n{HELP}")) };
    std::env::var("RUSTCUT_SPEAK").into_iter().for_each(|l| crate::lang::speak(&l));
    let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    read_carefully(&text).map_err(|e| e.to_string())?;
    try_effect(&Gpu::headless()?, &text).map_err(|e| e.to_string())?;
    println!("it works");
    Ok(())
}

fn render(args: &[&str]) -> Result<(), String> {
    let [project, out, rest @ ..] = args else { return Err(format!("render needs a project and an output file\n\n{HELP}")) };
    crate::ui::Settings::load(); // it knows which computers may be asked for files
    crate::ui::load_plugins();
    crate::ui::load_fonts();
    let mut p = Project::load(Path::new(project))?;
    // it may have been saved with another timeline open
    p.open_line(p.main_line());
    let set = settings(&p, out, rest)?;
    if let Some(w) = rest.windows(2).rfind(|w| w[0] == "--end") {
        p.sound_end = w[1] == "sound";
    }
    let gpu = Gpu::headless()?;
    println!("graphics: {}", gpu.name);
    crate::ui::effect_files_now(&p, &gpu);
    if !p.strange_effects().is_empty() {
        println!("It brings effects of its own that nobody has allowed on this computer. Open it in the window of rustcut to do that");
    }
    let prog = Progress::default();
    let start = std::time::Instant::now();
    std::thread::scope(|s| {
        s.spawn(|| export::run(&p, &set, gpu, &Bank::default(), &prog));
        while prog.end.lock().unwrap().is_none() {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    });
    let (n, t) = (prog.done.load(Ordering::Relaxed), start.elapsed().as_secs_f64());
    let file = prog.end.lock().unwrap().take().unwrap()?;
    prog.notes.lock().unwrap().iter().for_each(|n| println!("{n}"));
    prog.finds.lock().unwrap().iter().for_each(|f| println!("{:?} at {:.2} s for {:.2} s", f.what, f.at, f.len));
    println!("{} written: {n} frames in {t:.1} s, {:.0} fps, {}", file.display(), n as f64 / t, prog.encoder.lock().unwrap());
    Ok(())
}

fn settings(p: &Project, out: &str, rest: &[&str]) -> Result<Settings, String> {
    let path = PathBuf::from(out);
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let format = match ext.as_str() {
        "mp4" | "mov" | "mkv" => Format::H264,
        "" if rest.contains(&"--stems") => Format::Wav,
        "" if rest.windows(2).any(|w| w == ["--codec", "png"]) => Format::Frames,
        "" => return Err(format!("{out} has no ending. Folders are for --codec png and --stems")),
        _ => Format::ALL.iter().find(|f| f.2 == ext).ok_or(format!("can not write .{ext} files"))?.0,
    };
    let mut set = Settings { replace: true, range: p.range, ..Settings::new(p, path, format) };
    let mut it = rest.iter();
    while let Some(&k) = it.next() {
        if k == "--software-decode" {
            HWACCEL.store(false, Ordering::Relaxed);
            continue;
        }
        let v = *it.next().ok_or(format!("{k} needs a value"))?;
        let bad = || format!("{k} does not take {v}");
        match k {
            "--stems" if ext.is_empty() => {
                set.stems = match v {
                    "tracks" => Some(By::Track),
                    "groups" => Some(By::Group),
                    _ => return Err(bad()),
                }
            }
            "--stems" => return Err(format!("--stems makes a folder of files, so {out} can not have an ending")),
            "--codec" if ext.is_empty() => {
                set.format = match v {
                    "png" if !rest.contains(&"--stems") => Format::Frames,
                    "wav" => Format::Wav,
                    "flac" => Format::Flac,
                    _ => return Err(bad()),
                }
            }
            "--codec" if set.format.video() => {
                set.format = match v {
                    "h264" => Format::H264,
                    "hevc" => Format::Hevc,
                    "av1" => Format::Av1,
                    "prores" => Format::ProRes,
                    "dnxhr" => Format::Dnxhr,
                    _ => return Err(bad()),
                }
            }
            "--profile" => set.profile = v.into(),
            "--encoder" => set.encoder = v.into(),
            "--size" => {
                let (w, h) = v.split_once('x').ok_or_else(bad)?;
                (set.w, set.h) = (w.parse().map_err(|_| bad())?, h.parse().map_err(|_| bad())?);
                if !(16..=16384).contains(&set.w) || !(16..=16384).contains(&set.h) {
                    return Err(bad());
                }
            }
            "--fps" => {
                let (n, d) = v.split_once('/').unwrap_or((v, "1"));
                set.fps = Fps { num: n.parse().map_err(|_| bad())?, den: d.parse().map_err(|_| bad())? };
                if set.fps.den == 0 || !(1.0..=480.0).contains(&set.fps.f64()) {
                    return Err(bad());
                }
            }
            "--captions" => {
                let names: Vec<String> = p.caption_names().into_iter().map(|n| n.0).collect();
                if !names.iter().any(|n| n == v) {
                    return Err(format!("there are no captions called {v}, but these: {}", names.join(", ")));
                }
                set.captions.push(v.into());
            }
            "--copy" if !set.format.video() => return Err(format!("only videos can be copied, not .{ext}")),
            "--copy" => {
                set.copy = match v {
                    "exact" => export::Copy::Exact,
                    "keys" => export::Copy::Keys,
                    _ => return Err(bad()),
                }
            }
            "--end" if !["picture", "sound"].contains(&v) => return Err(bad()),
            "--end" => {} // `render` tells the project
            "--quality" => set.quality = v.parse().map_err(|_| bad())?,
            "--bitrate" => set.bitrate = Some(v.parse().map_err(|_| bad())?),
            _ => return Err(format!("unknown option {k}\n\n{HELP}")),
        }
    }
    if !set.profile.is_empty() && set.format.profile(&set.profile).is_none_or(|p| p.key != set.profile) {
        return Err(format!("this codec has no profile {}", set.profile));
    }
    Ok(set)
}

#[test]
fn options_of_the_command_line() {
    let p = Project { range: Some((3, 9)), ..Default::default() };
    let of = |line: &str| {
        let words: Vec<&str> = line.split(' ').collect();
        settings(&p, words[0], &words[1..])
    };
    let s = of("a.mov --codec prores --profile 4444 --size 640x360").unwrap();
    assert_eq!((s.format, s.profile.as_str(), s.w, s.h, s.range), (Format::ProRes, "4444", 640, 360, Some((3, 9))));
    assert_eq!(of("a.mov --codec dnxhr").unwrap().format, Format::Dnxhr);
    let s = of("shots --codec png").unwrap();
    assert!(s.format == Format::Frames && s.folder());
    let s = of("parts --stems groups --codec flac").unwrap();
    assert_eq!((s.format, s.stems, s.folder()), (Format::Flac, Some(By::Group), true));
    assert_eq!(of("parts --codec wav --stems tracks").unwrap().format, Format::Wav);
    assert_eq!(of("one.png").unwrap().format, Format::Png);
    assert_eq!(of("a.mkv --copy exact").unwrap().copy, export::Copy::Exact);
    assert_eq!(of("a.mp4 --copy keys").unwrap().copy, export::Copy::Keys);
    for bad in [
        "a.mov --codec prores --profile sq",
        "a.mp4 --profile hq",
        "a.wav --stems tracks",
        "a.mp4 --copy all",
        "a.gif --copy exact",
        "a.wav --codec flac",
        "folder",
        "x --stems all",
        "x --stems tracks --codec png",
    ] {
        assert!(of(bad).is_err(), "{bad}");
    }
}
