use crate::audio::{Bank, Mixer, matched};
use crate::export::*;
use crate::media::{
    Going, Wanted, camera_progress, camera_way, ffmpeg, free_memory, input, no_start, people_finish, people_going, people_open,
    people_ready, thing_going, things_finish, things_open, things_ready,
};
use crate::model::*;
use crate::plugins;
use crate::render::{Gpu, Renderer, footage_in, people_in, things_in};
use std::collections::{BTreeSet, VecDeque};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{TrySendError, sync_channel};
use std::time::Duration;

/// Runs to the end on the calling thread. `gpu` can be shared with the window.
pub fn run(project: &Project, set: &Settings, gpu: Gpu, bank: &Bank, prog: &Progress) {
    let bank = &bank.until(prog.stop.clone());
    let _awake = Awake::new(false);
    let _until = plugins::until(Some(prog.stop.clone()));
    project.wait_for_effects(&prog.stop);
    let _held = hold_effect_files();
    let (strange, lost): (Vec<_>, Vec<_>) = project.missing_effects().into_iter().partition(|m| m.1 == Missing::Asks);
    let [strange, lost] = [strange, lost].map(|l| l.into_iter().map(|m| m.0).collect::<Vec<_>>().join(", "));
    bank.forget_failures(false);
    crate::media::forget_failures();
    // written next to the target and renamed at the end, so a failed export never eats an older file
    let ext = set.path.extension().map_or(set.format.ext().into(), |e| e.to_string_lossy().into_owned());
    let part = match unfinished(&set.path, &ext, set.folder()) {
        Ok(p) => p,
        Err(e) => {
            let folder = set.path.parent().unwrap_or(&set.path).display();
            *prog.end.lock().unwrap() = Some(Err(tf!("could not write to {folder}: {}", plain(&e))));
            return;
        }
    };
    let sound = part.with_extension("sound");
    let job = |set: &Settings| {
        let job = std::panic::AssertUnwindSafe(|| work((project, None), set, gpu.clone(), bank, prog, &part, &sound));
        std::panic::catch_unwind(job).unwrap_or_else(|_| Err(t!("rustcut hit a bug while exporting").into()))
    };
    let copy = std::panic::AssertUnwindSafe(|| copied(project, set, gpu.clone(), bank, prog, &part, &sound));
    let taken = std::panic::catch_unwind(copy).unwrap_or(None).filter(|r| r.is_ok() || !prog.stop.load(Ordering::Relaxed));
    let taken = taken.or(prog.stop.load(Ordering::Relaxed).then(|| Err(CANCELLED.into())));
    let mut r = taken.unwrap_or_else(|| job(set));
    // Graphics cards say yes to a short test and give up on the real thing: too many exports at a time, a size
    // they do not take, a driver that crashes. The processor can always do it.
    let mut used = Settings { copy: Copy::No, ..set.clone() };
    let (enc, said) = (prog.encoder.lock().unwrap().clone(), std::mem::take(&mut *prog.said.lock().unwrap()));
    let slow = set
        .format
        .encoders()
        .last()
        .filter(|_| r.is_err() && !said.is_empty() && !enc.starts_with("lib") && is_encoder(&said))
        .filter(|s| **s != enc);
    if let Some(slow) = slow.filter(|_| !prog.stop.load(Ordering::Relaxed)) {
        let name = t!(encoder_name(&enc));
        // what the first try had to say comes again
        *prog.notes.lock().unwrap() =
            vec![tf!("The {name} encoder gave up, so the processor made this video. That is slower, but looks the same.")];
        prog.done.store(0, Ordering::Relaxed);
        used.encoder = slow.to_string();
        r = job(&used);
    }
    for _ in 0..2 {
        let (is, secs) = (std::fs::metadata(&part).map_or(0, |m| m.len()), set.fps.secs(prog.total.load(Ordering::Relaxed)));
        let Some(most) = set.most.filter(|most| r.is_ok() && is > *most) else { break };
        // it asked for so much and got so much more
        let had = used.bitrate.map_or(is as f64 * 8.0 / 1000.0 / secs.max(0.1) - set.sound_bitrate as f64, |b| b as f64);
        let less = had * most as f64 / is as f64 * 0.94;
        used.bitrate = Some((less as u32).min(rate_for(most, secs, set.sound_bitrate)).max(20));
        *prog.notes.lock().unwrap() = vec![t!("The file came out too large, so it was made once more to fit.").into()];
        prog.done.store(0, Ordering::Relaxed);
        r = job(&used);
    }
    if !strange.is_empty() {
        prog.note(tf!("These effects came with the project and aren't allowed on this computer, so the export is missing them: {strange}"));
    }
    if !lost.is_empty() {
        prog.note(tf!("These effects don't work here, so the export is missing them: {lost}"));
    }
    let _ = std::fs::remove_file(&sound);
    let _ = std::fs::remove_file(sound.with_extension("chapters"));
    let _ = std::fs::remove_file(sound.with_extension("film"));
    (0..set.captions.len()).for_each(|n| _ = std::fs::remove_file(text_file(&sound, n)));
    // whatever went wrong after that is no news
    let r = if prog.stop.load(Ordering::Relaxed) { r.map_err(|_| CANCELLED.into()) } else { r };
    let r = match r {
        Ok(()) => put(&part, &set.path, set.folder(), set.replace),
        Err(e) => {
            let _ = if set.folder() { std::fs::remove_dir_all(&part) } else { std::fs::remove_file(&part) };
            Err(e)
        }
    };
    prog.left.store(part.exists(), Ordering::Relaxed);
    *prog.end.lock().unwrap() = Some(r);
}

/// The export with the pictures of the files as they are. None when that does not work, the notes say why then.
fn copied(
    project: &Project,
    set: &Settings,
    gpu: Gpu,
    bank: &Bank,
    prog: &Progress,
    part: &Path,
    sound: &Path,
) -> Option<Result<(), String>> {
    if set.copy == Copy::No || !set.format.video() {
        return None;
    }
    *prog.stage.lock().unwrap() = "Looking at the files";
    let moved = (set.copy == Copy::Keys).then(|| copy::on_keys(project, set, &prog.stop)).flatten();
    let (p, range) = moved.as_ref().map_or((project, set.range), |m| (&m.0, m.0.range));
    let set = Settings { range, ..set.clone() };
    let why = match copy::plan(p, &set, &prog.stop) {
        Ok(plan) => match work((p, Some(&plan)), &set, gpu, bank, prog, part, sound) {
            Err(e) if is_disk(&e) => return Some(Err(explain(&e))),
            Err(e) if is_disk(&prog.said.lock().unwrap()) => return Some(Err(e)),
            // for a bug report, it says nothing to others
            Err(e) => {
                eprintln!("not copied: {e}");
                t!("The copy of the pictures was not exact.").to_string()
            }
            Ok(()) => {
                if let Some(off) = moved.as_ref().map(|m| m.1).filter(|off| *off > 0.0) {
                    prog.note(tf!("Clips begin or end up to {off:.1} s away from where they were cut, so that they could be copied."));
                }
                return Some(Ok(()));
            }
        },
        Err(why) => why.text,
    };
    *prog.notes.lock().unwrap() = vec![tf!("The pictures were encoded and not copied. {why}")];
    prog.done.store(0, Ordering::Relaxed);
    *prog.stage.lock().unwrap() = "";
    None
}

/// What has to be looked for in the footage.
enum Hunt<'a> {
    People(&'a Media, (f64, f64)),
    Thing(&'a Wanted<'a>),
}

impl Hunt<'_> {
    fn going(&self) -> Going {
        match self {
            Hunt::People(m, part) => people_going(m, *part),
            Hunt::Thing(w) => thing_going(w),
        }
    }
    fn left(&self) -> usize {
        let g = self.going();
        g.all - g.done
    }
}

/// "No background" and masks around things have to know all of it before the first picture is drawn. Done here, so one sees how far
/// that is and can stop it.
fn find_all(p: &Project, range: (i64, i64), prog: &Progress) -> Result<(), String> {
    let (people, things) = (people_in(p, -1, range), things_in(p, -1, range));
    people.iter().for_each(|a| people_open(a.0));
    things.iter().for_each(things_open);
    let all: Vec<Hunt> = people.iter().map(|a| Hunt::People(a.0, a.1)).chain(things.iter().map(Hunt::Thing)).collect();
    let mut before = 0;
    for hunt in &all {
        if hunt.left() == 0 {
            continue;
        }
        match hunt {
            Hunt::People(..) if !people_ready() => {
                return Err(t!(
                    "\"No background\" needs a download before it can find people. Its button is in the details of the clip, under Effects"
                )
                .into());
            }
            Hunt::Thing(_) if !things_ready() => {
                return Err(
                    t!("A mask around an object needs a download first. Its button is in the details of the clip, under Mask").into()
                );
            }
            _ => {}
        }
        let (Hunt::People(m, _) | Hunt::Thing(Wanted { media: m, .. })) = hunt;
        *prog.stage.lock().unwrap() = if matches!(hunt, Hunt::People(..)) { "Looking for people" } else { "Following objects" };
        let had = hunt.going().done;
        prog.total.store((before + all.iter().map(Hunt::left).sum::<usize>()) as i64, Ordering::Relaxed);
        let on = |done: usize| {
            prog.done.store((before + done.saturating_sub(had)) as i64, Ordering::Relaxed);
            !prog.stop.load(Ordering::Relaxed)
        };
        match hunt {
            Hunt::People(m, part) => people_finish(m, *part, on),
            Hunt::Thing(w) => things_finish(w, on),
        }
        if prog.stop.load(Ordering::Relaxed) {
            return Err(CANCELLED.into());
        }
        let g = hunt.going();
        if let Some(e) = g.failed.or((g.done < g.all).then(|| t!("it could not be read to the end").into())) {
            return Err(match hunt {
                Hunt::People(..) => tf!("{}: looking for people failed: {e}", m.name),
                Hunt::Thing(_) => tf!("{}: following an object failed: {e}", m.name),
            });
        }
        before += g.done - had;
    }
    prog.done.store(0, Ordering::Relaxed);
    *prog.stage.lock().unwrap() = "";
    Ok(())
}

/// The same for effects that have to know how the camera moves or how the light flickers.
fn find_ways(p: &Project, range: (i64, i64), prog: &Progress) -> Result<(), String> {
    let all = footage_in(p, range);
    let long = |m: &Media| (m.dur * m.fps).ceil() as i64;
    prog.total.store(all.iter().map(|m| long(m)).sum(), Ordering::Relaxed);
    let mut before = 0;
    for m in &all {
        while camera_way(m, false).is_none() {
            let Ok(x) = camera_progress(&m.path).unwrap_or(Ok(0.0)) else {
                return Err(tf!(
                    "{}: it could not be read to the end. Remove \"Shake reduction\" and \"Flicker removal\" from its clips to export without them",
                    m.name
                ));
            };
            if prog.stop.load(Ordering::Relaxed) {
                return Err(CANCELLED.into());
            }
            *prog.stage.lock().unwrap() = "Analysing the camera movement";
            prog.done.store(before + (x as f64 * long(m) as f64) as i64, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(20));
        }
        before += long(m);
    }
    prog.done.store(0, Ordering::Relaxed);
    *prog.stage.lock().unwrap() = "";
    Ok(())
}

/// A new file or folder next to the target. Another rustcut may be writing the same video, so what is there is not touched.
fn unfinished(path: &Path, ext: &str, folder: bool) -> std::io::Result<PathBuf> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let named =
        |part: String| if folder { path.with_file_name(format!("{name}.{part}")) } else { path.with_extension(format!("{part}.{ext}")) };
    let mut names = (1..).map(|n| named(if n == 1 { "part".into() } else { format!("part{n}") }));
    loop {
        let p = names.next().unwrap();
        match if folder { std::fs::create_dir(&p) } else { std::fs::File::create_new(&p).map(|_| ()) } {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            r => return r.map(|_| p),
        }
    }
}

/// the first name with a number that nobody has
pub fn free_name(path: &Path) -> Option<PathBuf> {
    free_beside(path, false, |_| false)
}

/// The same, when some names are taken by files that are not there yet.
pub fn free_beside(path: &Path, folder: bool, taken: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let (stem, ext) = match path.extension().filter(|_| !folder) {
        Some(e) => (path.file_stem()?, format!(".{}", e.to_string_lossy())),
        None => (path.file_name()?, String::new()),
    };
    let stem = stem.to_string_lossy();
    (2..1000).map(|n| path.with_file_name(format!("{stem} {n}{ext}"))).find(|p| !p.exists() && !taken(p))
}

/// Give the finished file or folder its name, and say which one it got: one with a number when the name is taken and it may not
/// `replace` that. Windows does not let go of files that a player has open, nor of new ones while a virus scanner looks at them.
fn put(part: &Path, path: &Path, folder: bool, replace: bool) -> Result<PathBuf, String> {
    let mut why = t!("there are too many files with this name").to_string();
    // after a power cut the old file would be gone and the new one empty
    if !folder {
        File::options()
            .append(true)
            .open(part)
            .and_then(|f| f.sync_all())
            .map_err(|e| tf!("could not write to {}: {}", part.display(), plain(&e)))?;
    }
    for _ in 0..50 {
        let free = (replace && !folder || !path.exists()).then(|| path.to_path_buf());
        for to in free.into_iter().chain(free_beside(path, folder, |_| false)) {
            match std::fs::rename(part, &to) {
                Ok(()) => return Ok(to),
                Err(e) => why = plain(&e),
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(tf!("the video is written, but the file could not be given its name: {why}. It is {}", part.display()))
}

/// chapters the way ffmpeg reads them
fn chapter_file(all: &[(i64, String)], len: i64, fps: Fps) -> String {
    let ms = |t: i64| (fps.secs(t) * 1000.0).round();
    let ends = all.iter().skip(1).map(|c| c.0).chain([len]);
    let one = |((t, name), end): (&(i64, String), i64)| {
        let name: String = name.chars().flat_map(|c| "=;#\\\n".contains(c).then_some('\\').into_iter().chain([c])).collect();
        format!("[CHAPTER]\nTIMEBASE=1/1000\nSTART={}\nEND={}\ntitle={name}\n", ms(*t), ms(end))
    };
    format!(";FFMETADATA1\n{}", all.iter().zip(ends).map(one).collect::<String>())
}

/// the captions of the `n`th track while the video is written
fn text_file(sound: &Path, n: usize) -> PathBuf {
    sound.with_extension(format!("{n}.srt"))
}

/// With a plan the pictures are taken from the files and not drawn.
fn work(
    (project, plan): (&Project, Option<&copy::Plan>),
    set: &Settings,
    gpu: Gpu,
    bank: &Bank,
    prog: &Progress,
    part: &Path,
    sound: &Path,
) -> Result<(), String> {
    prog.finds.lock().unwrap().clear();
    let mut p = project.clone();
    // what is marked but not exported says nothing about the end
    p.range = set.range;
    if set.mark {
        mark::put(&mut p).map_err(|e| tf!("could not write to {folder}: {}", plain(&e), folder = crate::media::cache_dir().display()))?;
    }
    if set.fps != p.fps && set.format != Format::Png {
        p.set_fps(set.fps);
    }
    let (from, mut to) = p.part(p.range);
    if set.format == Format::Png {
        to = from + 1;
    }
    if to <= from {
        return Err(t!("there is nothing to export").into());
    }
    let ms = |f| (p.fps.secs(f) * 1000.0).round() as i64;
    let texts = |name: &String| (name.clone(), captions::part(p.captions(name), ms(from), ms(to)));
    let wanted: &[String] = if set.format.video() { &set.captions } else { &[] };
    let texts: Vec<_> = wanted.iter().map(texts).filter(|t| !t.1.is_empty()).collect();
    if texts.len() < wanted.len() {
        prog.note(t!("This part of the video has no captions, or not in every language."));
    }
    p.hide_captions(wanted);
    _ = plugins::failed();
    if !matches!(set.format, Format::Gif | Format::Png | Format::Frames)
        && let Some((of, _, no)) = plugins::settle(&mut p, (from, to), false).into_iter().next()
    {
        return Err(plugins::without(&no.says(of.of.name)));
    }
    let p = p;
    if let Some((m, computer)) = p.needs().into_iter().filter(|m| away::held(&m.path)).find_map(|m| Some((m, away::computer(&m.path)?))) {
        return Err(tf!("{} is on the computer {computer}. Open the project in rustcut and allow it to connect there", m.name));
    }
    if let Some(m) = p.needs().into_iter().find(|m| !m.path.exists()) {
        return Err(tf!("{} is missing. File > Find missing files helps you find it again", m.name));
    }
    if let Ok(target) = set.path.canonicalize()
        && let Some(m) = p.media.iter().filter(|m| !m.is_line()).find(|m| m.path.canonicalize().is_ok_and(|p| p == target))
    {
        return Err(tf!("this would overwrite {}, a file the project uses. Choose another name", m.name));
    }
    let most = gpu.device.limits().max_texture_dimension_2d;
    if set.w.max(set.h) > most || set.w.min(set.h) < 16 {
        return Err(tf!("{} x {} is not possible, each side has to be between 16 and {most}", set.w, set.h));
    }
    let profile = set.format.profile(&set.profile);
    if set.format == Format::Dnxhr && (set.w < 256 || set.h < 120) {
        return Err(t!("DNxHR has to be at least 256 x 120. ProRes can be smaller").into());
    }
    if set.format.editing() && !set.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mov")) {
        return Err(t!("ProRes and DNxHR need a file name that ends in .mov").into());
    }
    if !set.format.sound_only() {
        find_all(&p, (from, to), prog)?;
        find_ways(&p, (from, to), prog)?;
    }
    prog.total.store(to - from, Ordering::Relaxed);
    let stopped = || prog.stop.load(Ordering::Relaxed);
    let file_error = |e: std::io::Error| tf!("could not write to {}: {}", part.parent().unwrap_or(part).display(), plain(&e));

    // Music that is longer than the video fades out. Pictures that move with it do not know, as in the player.
    let ended = p.ended();
    let heard = ended.as_ref().unwrap_or(&p);
    let has_sound = heard.tracks.iter().filter(|t| heard.hears(t)).flat_map(|t| &t.clips).any(|c| heard.sounds(c));
    let picture = !set.format.sound_only();
    let wants_sound = !matches!(set.format, Format::Gif | Format::Png | Format::Frames);
    // mp3 knows no more than two
    let speakers = if p.speakers.wide() && (set.stereo || set.format == Format::Mp3) { Speakers::Stereo } else { p.speakers };
    let channels = speakers.channels();
    if let Some(by) = set.stems.filter(|_| set.folder()) {
        return stems::write(heard, (by, set.format), (from, to), speakers, bank, prog, part);
    }
    if wants_sound && has_sound {
        *prog.stage.lock().unwrap() = "Preparing the sound";
        let _all = bank.wait_whole(heard, &prog.stop)?;
        let mut f = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(sound).map_err(file_error)?);
        let (mut at, end) = (p.fps.sample(from), p.fps.sample(to));
        let mut block = vec![0f32; 48000 * channels];
        let mut mixer = Mixer::new(None);
        let mut heard_all = review::Sounds::default();
        mixer.boost = matched(heard, bank, (at, end), &prog.stop);
        while at < end && !stopped() {
            let n = (end - at).min(48000) as usize;
            mixer.mix_to(heard, bank, at, 1, &mut block[..n * channels], channels);
            plugins::all_worked()?;
            heard_all.next(Some(&block[..n * channels]), channels, SR);
            f.write_all(bytemuck::cast_slice(&block[..n * channels])).map_err(file_error)?;
            at += n as i64;
            if !picture {
                prog.done.store(p.fps.frame_of_sample(at) - from, Ordering::Relaxed);
            }
        }
        f.flush().map_err(file_error)?;
        heard_all.next(None, channels, SR);
        prog.finds.lock().unwrap().extend(heard_all.finds(p.fps.sample(from), SR));
        // it asks its plugins once more
        drop(mixer);
        plugins::all_worked()?;
    }
    if stopped() {
        return Err(CANCELLED.into());
    }
    *prog.stage.lock().unwrap() = "";

    let film = sound.with_extension("film");
    if let Some(plan) = plan {
        prog.total.store(copy::make::WHOLE as i64, Ordering::Relaxed);
        plan.write(&film, prog)?;
    }
    let rate = SR.to_string();
    let mut c = ffmpeg();
    let (w, h) = (set.w / 2 * 2, set.h / 2 * 2);
    let nv12 = set.format.video() && !set.format.editing();
    // the only ones that can be seen through
    let clear = set.format == Format::Frames || profile.is_some_and(|p| p.clear());
    if plan.is_some() {
        c.arg("-i").arg(input(&film));
    } else if picture {
        let fmt = if nv12 { "nv12" } else { "rgba" };
        c.args(["-f", "rawvideo", "-pix_fmt", fmt, "-s", &format!("{w}x{h}"), "-framerate", &format!("{}/{}", set.fps.num, set.fps.den)]);
        if nv12 {
            c.args(["-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]);
        }
        c.args(["-i", "pipe:0"]).stdin(Stdio::piped());
    }
    if wants_sound && has_sound {
        c.args(["-f", "f32le", "-ar", &rate, "-ch_layout", speakers.code(), "-i"]).arg(input(sound));
    } else if !picture {
        return Err(t!("there is no sound to export").into());
    }
    let chapters = if set.chapters && set.format.video() { p.chapters(from, to) } else { vec![] };
    if !chapters.is_empty() {
        let file = sound.with_extension("chapters");
        std::fs::write(&file, chapter_file(&chapters, to - from, p.fps)).map_err(file_error)?;
        c.args(["-f", "ffmetadata", "-i"]).arg(input(&file));
    }
    let mkv = part.extension().is_some_and(|e| e.eq_ignore_ascii_case("mkv"));
    if !texts.is_empty() {
        let before = 1 + has_sound as usize + !chapters.is_empty() as usize;
        for (n, (_, cues)) in texts.iter().enumerate() {
            let file = text_file(sound, n);
            let text = captions::write(captions::Kind::Srt, cues, (&TextStyle::default(), 0.0, 1.0));
            std::fs::write(&file, text).map_err(file_error)?;
            c.args(["-f", "srt", "-i"]).arg(input(&file));
        }
        // with one of these ffmpeg takes nothing by itself any more
        c.args(["-map", "0:v"]);
        if has_sound {
            c.args(["-map", "1:a"]);
        }
        c.args(["-c:s", if mkv { "srt" } else { "mov_text" }]);
        for (n, (name, _)) in texts.iter().enumerate() {
            c.arg("-map").arg(format!("{}:s", before + n));
            // some players show the one name, some the other
            for key in ["title", "handler_name"] {
                c.arg(format!("-metadata:s:s:{n}")).arg(format!("{key}={name}"));
            }
        }
    }
    if !chapters.is_empty() {
        c.args(["-map_chapters", if has_sound { "2" } else { "1" }]); // after the last input
    }
    let mut lean = false;
    match set.format {
        _ if let Some(plan) = plan => {
            c.args(["-c:v", "copy"]);
            if plan.codec == "hevc" && !mkv {
                c.args(["-tag:v", "hvc1"]);
            }
            c.args(["-c:a", "aac", "-b:a", &format!("{}k", set.sound_bitrate as usize * channels.max(2) / 2), "-movflags", "+faststart"]);
        }
        Format::H264 | Format::Hevc | Format::Av1 => {
            let enc = if set.encoder.is_empty() {
                let good = working(set.format);
                let first = good.first().ok_or(t!("no encoder for this format works on this computer, choose another format"))?;
                if let Some(bad) = first.starts_with("lib").then(|| wrong(set.format)).flatten() {
                    let name = t!(encoder_name(bad));
                    prog.note(tf!(
                        "The {name} encoder gets the colours or the picture wrong, so the processor made this video. That is slower."
                    ));
                }
                first.to_string()
            } else {
                set.encoder.clone()
            };
            *prog.encoder.lock().unwrap() = enc.clone();
            c.args(["-c:v", &enc]).args(rate_args(&enc, set.quality, set.bitrate));
            lean = short_of_memory(&enc, (w, h), free_memory());
            if lean {
                c.args(lean_args(&enc));
            }
            c.args(feed(&enc));
            c.args(["-g", &((set.fps.f64() * 2.0).round() as u32).to_string()]);
            c.args(["-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]);
            if set.format == Format::Hevc && !mkv {
                c.args(["-tag:v", "hvc1"]); // apple players want this
            }
            c.args(["-c:a", "aac", "-b:a", &format!("{}k", set.sound_bitrate as usize * channels.max(2) / 2)]);
            if !p.globe {
                // what a 360° video says about itself is added to its end
                c.args(["-movflags", "+faststart"]);
            }
        }
        Format::ProRes | Format::Dnxhr => {
            *prog.encoder.lock().unwrap() = set.format.encoders()[0].into();
            c.args(profile.map(|p| p.args()).unwrap_or_default());
            c.args(["-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]);
            c.args(["-c:a", "pcm_s24le"]);
        }
        Format::Frames => {
            c.args(["-fps_mode", "passthrough", "-pix_fmt", "rgba", "-f", "image2", "-start_number", "1"]);
        }
        Format::Gif => {
            // The colours of whole pictures count, not only of what moves in them: something bright that stands still came out
            // in the colours of the rest. The files get smaller too.
            c.args(["-vf", "split[a][b];[a]palettegen=stats_mode=full[p];[b][p]paletteuse=dither=bayer:bayer_scale=4"]);
        }
        Format::Png => {
            c.args(["-frames:v", "1", "-update", "1", "-pix_fmt", "rgb24"]);
        }
        Format::Mp3 => {
            c.args(["-b:a", &format!("{}k", set.sound_bitrate.min(320))]);
        }
        Format::Wav => {
            // more than 4 GB are too much for the usual header
            c.args(["-c:a", "pcm_s24le", "-rf64", "auto"]);
        }
        Format::Flac => {
            c.args(["-c:a", "flac", "-sample_fmt", "s32", "-bits_per_raw_sample", "24"]);
        }
    }
    let out = if set.format == Format::Frames { frames::pattern(part, &set.path) } else { part.into() };
    let mut child = c.arg(input(&out)).stderr(Stdio::piped()).spawn().map_err(|e| no_start("ffmpeg", e))?;
    let mut err = child.stderr.take().unwrap();
    let errors = std::thread::spawn(move || {
        let mut s = vec![];
        let _ = std::io::Read::read_to_end(&mut err, &mut s);
        String::from_utf8_lossy(&s).trim().to_string()
    });

    let mut failed = None;
    if picture && plan.is_none() {
        let mut pipe = child.stdin.take().unwrap();
        let mut r = Renderer::new(gpu.clone());
        r.sound = bank.clone();
        r.clear = clear;
        r.pool.lean = lean;
        let mut crowded = BTreeSet::new();
        std::thread::scope(|s| {
            // draw, read back and write overlap: three frames are on the way at any time
            let (tx, rx) = sync_channel::<Vec<u8>>(if lean { 1 } else { 4 });
            let (fps, looks) = (p.fps, set.format.video() && !clear);
            let writer = s.spawn(move || {
                let mut seen = review::Pictures::default();
                for mut f in rx {
                    if looks {
                        seen.next(Some(&f), nv12, fps);
                    }
                    prog.show(&f, (w as usize, h as usize), nv12);
                    if clear {
                        frames::straight(&mut f);
                    }
                    if pipe.write_all(&f).is_err() {
                        return; // ffmpeg quit, its own message says why
                    }
                    prog.done.fetch_add(1, Ordering::Relaxed);
                }
                seen.next(None, nv12, fps);
                prog.finds.lock().unwrap().extend(seen.finds(from, fps));
            });
            // An encoder can freeze, a driver of a graphics card for example. Waiting for it must not stop `stopped`.
            let give = |mut d: Vec<u8>| loop {
                match tx.try_send(d) {
                    Ok(()) => return true,
                    Err(TrySendError::Full(back)) if !stopped() => d = back,
                    Err(_) => return false,
                }
                std::thread::sleep(Duration::from_millis(1));
            };
            let mut grabs = VecDeque::new();
            for f in from..to {
                if stopped() {
                    break;
                }
                if !r.draw(&p, f, (w, h), true) {
                    failed = Some(tf!("frame {f} could not be decoded in time"));
                    break;
                }
                crowded.extend(r.crowded().iter().map(|c| (c.out, c.name)));
                if f % 60 == 0 {
                    r.close_far(&p, f, 10.0);
                }
                grabs.push_back(r.grab(nv12));
                if grabs.len() >= 3 {
                    match grabs.pop_front().unwrap().read_until(&gpu, stopped) {
                        Ok(d) => {
                            if !give(d) {
                                break;
                            }
                        }
                        Err(e) => {
                            failed = Some(e).filter(|_| !stopped());
                            break;
                        }
                    }
                }
            }
            if !stopped() && failed.is_none() {
                for g in grabs {
                    match g.read_until(&gpu, stopped) {
                        Ok(d) => {
                            give(d);
                        }
                        Err(e) => {
                            failed = Some(e).filter(|_| !stopped());
                            break;
                        }
                    }
                }
            }
            drop(tx);
            while !writer.is_finished() {
                if stopped() || failed.is_some() {
                    let _ = child.kill(); // or the writer would wait for a slow encoder to take what is left
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        let [short, out] = [false, true].map(|out| {
            let names = crowded.iter().filter(|c| c.0 == out).map(|c| c.1);
            names.collect::<Vec<_>>().join(", ")
        });
        if !out.is_empty() {
            prog.note(tf!("Some frames have too many heavy effects from files, so these are left out there: {out}"));
        }
        if !short.is_empty() {
            prog.note(tf!("Some frames have many heavy effects from files, so these may stop early there: {short}"));
        }
    }
    // encoders hold back many frames, so writing the end takes a while too
    *prog.stage.lock().unwrap() = "Finishing the file";
    let status = loop {
        if stopped() || failed.is_some() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(failed.unwrap_or(CANCELLED.into()));
        }
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(s) => break s,
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    let errors = errors.join().unwrap_or_default();
    if !status.success() {
        *prog.said.lock().unwrap() = if errors.is_empty() { t!("no message").into() } else { errors.clone() };
        return Err(explain(&errors));
    }
    if let Some(plan) = plan {
        *prog.stage.lock().unwrap() = "Checking the file";
        prog.done.store(copy::make::MUXED as i64, Ordering::Relaxed);
        plan.check(part, prog)?;
        // what it did is counted in pictures again
        [&prog.done, &prog.total].iter().for_each(|n| n.store(plan.pictures as i64, Ordering::Relaxed));
    }
    if set.format == Format::Frames {
        frames::check(part, to - from)?;
        let fps = crate::lang::point((set.fps.f64() * 1000.0).round() / 1000.0);
        prog.note(tf!("Pictures don't store a speed: open them at {fps} frames per second. They have no sound."));
    }
    if p.globe && set.format.video() && globe::mark(part).is_err() {
        prog.note(t!("The video is finished, but players won't recognise it as a 360° video. Export it as mp4 for that"));
    }
    Ok(())
}

#[test]
fn a_finished_video_waits_until_it_can_get_its_name() {
    let d = crate::media::tests::dir("name");
    let (part, to) = (d.join("a.part.mp4"), d.join("later/a.mp4"));
    std::fs::write(&part, "film").unwrap();
    let e = put(&part, &to, false, true).unwrap_err();
    assert!(e.contains("the video is written") && e.contains(&part.display().to_string()) && part.exists(), "{e}");
    std::thread::scope(|s| {
        s.spawn(|| {
            std::thread::sleep(Duration::from_millis(700));
            std::fs::create_dir(d.join("later")).unwrap();
        });
        assert_eq!(put(&part, &to, false, true), Ok(to.clone()));
    });
    crate::media::tests::clear(&d);
}
