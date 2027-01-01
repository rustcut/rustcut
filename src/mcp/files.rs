//! Files an assistant may reach: what it can take into the project, and what it writes.
use super::Call;
use super::report::{changed, frame, name, quote};
use super::tools::{Kit, Now, read};
use crate::export::{self, Format, Progress, Settings};
use crate::media::{MEDIA_ENDINGS, probe};
use crate::model::{Filed, MOST_SECONDS, Media, away};
use serde::Deserialize;
use std::fmt::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

pub const FORMATS: [&str; 7] = ["h264", "hevc", "av1", "gif", "mp3", "wav", "png"];
/// files of a folder that are listed
const MOST: usize = 200;

fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

/// a folder files may come from, and whether also from the folders in it
struct Root(PathBuf, bool);

/// The folders of the project and of its files, and those somebody has allowed. All as they are once links are followed.
fn roots(now: &Now) -> Vec<Root> {
    let home = home().and_then(|h| h.canonicalize().ok());
    let near = |dir: &Path| {
        let dir = dir.canonicalize().ok()?;
        // a project in the home folder does not open everything there is
        let wide = home.as_ref().is_some_and(|h| h.starts_with(&dir)) || dir.parent().is_none();
        Some(Root(dir, !wide))
    };
    let own = now.path.iter().chain(now.p.media.iter().filter(|m| !m.is_line() && away::computer(&m.path).is_none()).map(|m| &m.path));
    let own = own.filter_map(|f| near(f.parent()?));
    own.chain(now.wishes.folders.iter().filter_map(|f| Some(Root(f.canonicalize().ok()?, true)))).collect()
}

/// Where a path really leads, when an assistant may go there. What it may not see is not told from what is not there.
pub(super) fn allowed(now: &Now, said: &str) -> Result<PathBuf, String> {
    let no = || {
        format!(
            "{} is not there, or not in a folder you may use. You may use the folders of the project and of its files. The person can allow another one in rustcut: Settings, Control by an AI, Folders",
            quote(said, 300)
        )
    };
    let path = Path::new(said);
    // Windows would say hello to another computer with the name of the user as soon as somebody looks there
    if said.contains('\0') || away::computer(path).is_some() || away::odd(path) {
        return Err(no());
    }
    let path = match (&now.path, path.is_absolute()) {
        (_, true) => path.to_path_buf(),
        (Some(project), _) => project.parent().unwrap_or(Path::new("")).join(path),
        _ => return Err("Give the full path, the project is not saved yet".into()),
    };
    let real = path.canonicalize().map_err(|_| no())?;
    let hidden = |rest: &Path| rest.components().any(|c| matches!(c, Component::Normal(n) if n.to_string_lossy().starts_with('.')));
    let fits = |r: &Root| real.strip_prefix(&r.0).is_ok_and(|rest| !hidden(rest) && (r.1 || rest.components().count() <= 1));
    if roots(now).iter().any(fits) { Ok(real) } else { Err(no()) }
}

/// as Windows writes it for people, without the sign in front that `canonicalize` puts there
fn plain(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    match s.strip_prefix(r"\\?\").filter(|r| cfg!(windows) && r.get(1..2) == Some(":")) {
        Some(rest) => rest.into(),
        None => path.into(),
    }
}

pub(super) fn is_media(path: &Path) -> bool {
    // tables of colours are in that list too
    path.extension().is_some_and(|e| e != "cube" && MEDIA_ENDINGS.contains(&format!(" {} ", e.to_string_lossy().to_lowercase())))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Paths {
    paths: Vec<String>,
}

pub fn add(kit: &Kit, c: &Call) -> Result<String, String> {
    let (a, now): (Paths, _) = (read(&c.args)?, kit.desk.now()?);
    if a.paths.is_empty() || a.paths.len() > 50 {
        return Err("paths has 1 to 50 of them".into());
    }
    let (mut said, mut files) = (String::new(), vec![]);
    for path in &a.paths {
        let real = allowed(&now, path)?;
        if real.is_dir() {
            list(&now, &real, &mut said);
        } else if is_media(&real) && real.is_file() {
            files.push(plain(&real));
        } else {
            return Err(format!("{} is no video, picture or sound", quote(path, 300)));
        }
    }
    if files.is_empty() {
        return Ok(said);
    }
    kit.desk.allow(c)?;
    let mut found: Vec<Media> = vec![];
    for f in files {
        match now.p.media.iter().find(|m| m.path == f) {
            Some(m) => _ = writeln!(said, "{} is there already, file {}", name(&m.name), m.id),
            None => found.push(probe(&f).map_err(|e| format!("Nothing was added. {}: {e}", quote(&f.to_string_lossy(), 300)))?),
        }
    }
    let change = move |p: &mut crate::model::Project| {
        let mut new = vec![];
        for mut m in found {
            // the first video says how large the picture is and how many there are in a second
            p.take_after(&m);
            (m.id, m.filed) = (p.id(), Filed::default());
            let size = if m.video { format!(" {}x{}", m.w, m.h) } else { String::new() };
            new.push(format!("file {} {}{size} {} s", m.id, name(&m.name), super::report::short(m.dur)));
            p.media.push(m);
        }
        Ok(new.join("\n"))
    };
    let (new, after) = kit.desk.change(c, None, Box::new(change))?;
    Ok(format!("{said}{new}\nThey are in the library, `edit` with add puts them on the timeline.\n{}", changed(&now.p, &after)))
}

fn list(now: &Now, dir: &Path, out: &mut String) {
    let mut all: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    all.sort();
    // links in it may lead out of it
    all.retain(|f| (f.is_dir() || is_media(f)) && allowed(now, &f.to_string_lossy()).is_ok());
    _ = writeln!(out, "in {}:", quote(&plain(dir).to_string_lossy(), 300));
    for f in all.iter().take(MOST) {
        _ = writeln!(
            out,
            "  {}{}",
            quote(&f.file_name().unwrap_or_default().to_string_lossy(), 200),
            if f.is_dir() { " (folder)" } else { "" }
        );
    }
    if all.len() > MOST {
        _ = writeln!(out, "  and {} more", all.len() - MOST);
    } else if all.is_empty() {
        out.push_str("  no videos, pictures or sounds\n");
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Out {
    name: Option<String>,
    format: Option<String>,
    height: Option<u32>,
    quality: Option<u32>,
    from: Option<f64>,
    to: Option<f64>,
}

/// a name that is only a name, on every system
fn file_name(said: &str) -> Result<String, String> {
    let s: String = said.trim().trim_end_matches('.').into();
    let bad = s.is_empty() || s.len() > 150 || s.starts_with('.') || s.contains(|c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c));
    let first = s.split('.').next().unwrap_or("").trim().to_uppercase();
    // names of devices on Windows
    let device =
        ["CON", "PRN", "AUX", "NUL"].contains(&&*first) || first.len() == 4 && (first.starts_with("COM") || first.starts_with("LPT"));
    if bad || device { Err(format!("{} can not be the name of a file, give one without a folder", quote(said, 200))) } else { Ok(s) }
}

pub fn export(kit: &Kit, c: &Call) -> Result<String, String> {
    let (a, now): (Out, _) = (read(&c.args)?, kit.desk.now()?);
    let p = now.p.clone();
    if p.duration() == 0 {
        return Err("The timeline is empty".into());
    }
    let format = match a.format.as_deref().unwrap_or("h264") {
        "h264" => Format::H264,
        "hevc" => Format::Hevc,
        "av1" => Format::Av1,
        "gif" => Format::Gif,
        "mp3" => Format::Mp3,
        "wav" => Format::Wav,
        "png" => Format::Png,
        other => return Err(format!("There is no format {other:?}, but {}", FORMATS.join(", "))),
    };
    let ending = Format::ALL.iter().find(|f| f.0 == format).map_or("mp4", |f| f.2);
    let own = now.path.as_ref().and_then(|p| p.file_stem()).map_or("rustcut".into(), |s| s.to_string_lossy().into_owned());
    let name = file_name(a.name.as_deref().unwrap_or(&own))?;
    let name = name.strip_suffix(&format!(".{ending}")).unwrap_or(&name);
    let dir = now.path.as_ref().and_then(|p| p.parent()).filter(|d| d.is_dir()).unwrap_or(&now.wishes.exports);
    kit.desk.allow(c)?;
    // `replace` stays off, so a name that is taken gets a number
    let mut set = Settings::new(&p, dir.join(format!("{name}.{ending}")), format);
    if let Some(h) = a.height {
        let (short, h) = (set.w.min(set.h), h.clamp(16, 8192));
        let even = |x: u32| ((x as u64 * h as u64 / short as u64) as u32 / 2 * 2).clamp(16, 16384);
        (set.w, set.h) = (even(set.w), even(set.h));
    }
    set.quality = a.quality.unwrap_or(set.quality).min(100);
    if a.from.is_some() || a.to.is_some() {
        let (from, to) = (frame(&p, a.from.unwrap_or(0.0)), frame(&p, a.to.unwrap_or(MOST_SECONDS)).min(p.duration()));
        if from >= to {
            return Err("from has to be before to, and before the end".into());
        }
        set.range = Some((from, to));
    }
    if format == Format::Png {
        let at = set.range.map_or(0, |r| r.0);
        set.range = Some((at, at + 1));
    }
    let prog = Arc::new(Progress::default());
    let (p1, p2, gpu, bank) = (prog.clone(), prog.clone(), kit.gpu.clone(), kit.bank.fork());
    let part = move || p1.done.load(Relaxed) as f32 / p1.total.load(Relaxed).max(1) as f32;
    let job = kit.jobs.start(
        "export",
        part,
        move || p2.stop.store(true, Relaxed),
        move || {
            export::run(&p, &set, gpu, &bank, &prog);
            let end = prog.end.lock().unwrap().take().unwrap_or(Err("it did not end".into()));
            let file = end?;
            let mut out = format!(
                "Written: {}, {:.1} MB, {}x{}",
                quote(&file.to_string_lossy(), 500),
                file.metadata().map_or(0, |m| m.len()) as f64 / 1e6,
                set.w,
                set.h
            );
            prog.notes.lock().unwrap().iter().for_each(|n| _ = write!(out, "\n{n}"));
            prog.finds
                .lock()
                .unwrap()
                .iter()
                .take(10)
                .for_each(|f| _ = write!(out, "\nworth a look: {:?} at {:.2} s for {:.2} s", f.what, f.at, f.len));
            Ok(out)
        },
    )?;
    job.wait(&c.stop)
}
