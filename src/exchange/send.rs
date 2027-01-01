//! From a project to files on the disk: what would be lost is asked first, then clips become files, media is copied and the
//! timeline is written. Nothing that is there is replaced, and after an error or a stop nothing is left.
use super::*;
use crate::audio::Bank;
use crate::collect;
use crate::export::{self, CANCELLED, Format, Settings, captions, estimate, free_beside};
use crate::media::free_space;
use crate::render::Gpu;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

#[derive(Clone, PartialEq, Debug)]
pub struct Wish {
    pub to: Program,
    pub name: String,
    pub folder: PathBuf,
    /// copy the media beside it
    pub collect: bool,
    /// make files of clips that would lose something
    pub bake: bool,
    /// of titles too
    pub titles: bool,
}

/// What a person should know before.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Preview {
    /// what does not go along, with the names of the clips or tracks
    pub lost: Vec<(Lost, Vec<String>)>,
    /// clips that become files, or could, and how large those are about
    pub bakes: usize,
    pub bytes: u64,
    /// titles that could become files
    pub titles: usize,
    pub clips: usize,
}

#[derive(Default)]
pub struct Progress {
    pub copy: collect::Progress,
    pub bake: export::Progress,
    /// how many clips became files already, and of how many
    pub baked: AtomicUsize,
    pub bakes: AtomicUsize,
    /// bytes to copy
    pub bytes: AtomicUsize,
}

impl Progress {
    pub fn stop(&self) {
        self.copy.stop.store(true, Relaxed);
        self.bake.stop.store(true, Relaxed);
    }
    fn stopped(&self) -> bool {
        self.bake.stop.load(Relaxed)
    }
}

/// where the files of clips lie
const CLIPS: &str = "Clips";

/// Looks at every file, so not in the thread of the window.
pub fn preview(p: &Project, order: &Wish, r: &mut Renderer) -> Preview {
    let mut c = Cutting::new(order.to, r);
    (c.bake, c.titles) = (order.bake, order.titles);
    c.read(p, &order.name);
    let rows = |l: &Cut| l.video.iter().chain(&l.audio).map(|r| r.items.len()).sum::<usize>();
    let titles = |l: &Cut| l.video.iter().flat_map(|r| &r.items).filter(|i| matches!(i.what, What::Text(_)) && !i.off).count();
    Preview {
        clips: c.cuts.lines.last().map_or(0, rows),
        titles: c.cuts.lines.iter().map(titles).sum(),
        bakes: c.bakes.iter().map(|b| b.spot).collect::<std::collections::BTreeSet<_>>().len(),
        bytes: c.bakes.iter().map(Bake::bytes).sum(),
        lost: std::mem::take(&mut c.lost).into_iter().collect(),
    }
}

impl Bake {
    fn bytes(&self) -> u64 {
        estimate(&self.settings(PathBuf::new()), self.range.1 - self.range.0)
    }
    fn settings(&self, path: PathBuf) -> Settings {
        let even = |x: u32| x.next_multiple_of(2).max(16);
        let p = &self.p;
        let format = if self.kind == TrackKind::Video { Format::ProRes } else { Format::Wav };
        // the only profile that keeps empty places empty
        Settings { profile: "4444".into(), w: even(p.w), h: even(p.h), range: Some(self.range), ..Settings::new(p, path, format) }
    }
}

/// a name that every system takes
// stays English
fn clean(name: &str) -> String {
    let bad = |c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c);
    let s: String = name.chars().map(|c| if bad(c) { '_' } else { c }).take(80).collect();
    let s = s.trim().trim_end_matches('.').to_string();
    if s.is_empty() { "Clip".into() } else { s }
}

/// A disk that gets full at the end costs all the time before.
fn room(at: &Path, bytes: u64) -> Result<(), String> {
    match free_space(at) {
        Some(free) if free < bytes + (200 << 20) => {
            Err(tf!("There is not enough room in this folder. It takes about {:.1} GB", bytes as f64 / 1e9))
        }
        _ => Ok(()),
    }
}

/// Writes it all and gives the file to open in the other program.
pub fn send(p: &Project, order: &Wish, gpu: Gpu, bank: &Bank, on: &Progress) -> Result<PathBuf, String> {
    let mut made = None;
    let out = work(p, order, gpu, bank, on, &mut made);
    if let (Err(_), Some(dir)) = (&out, made) {
        let _ = std::fs::remove_dir_all(dir);
    }
    if on.stopped() { Err(CANCELLED.into()) } else { out }
}

fn work(p: &Project, order: &Wish, gpu: Gpu, bank: &Bank, on: &Progress, made: &mut Option<PathBuf>) -> Result<PathBuf, String> {
    let bad = |e: std::io::Error| tf!("could not write to {}: {}", order.folder.display(), plain(&e));
    let mut r = renderer(gpu.clone(), bank);
    let mut p = p.clone();
    if order.collect {
        let used = collect::only_used(&p);
        let plan = collect::plan(&used);
        on.bytes.store(plan.bytes as usize, Relaxed);
        room(&order.folder, plan.bytes)?;
        let project = collect::collect(&used, &plan, &order.name, &order.folder, &on.copy)?;
        let dir = project.parent().unwrap_or(&order.folder).to_path_buf();
        *made = Some(dir.clone());
        let to: HashMap<&PathBuf, PathBuf> = plan.files.iter().map(|(from, name, _)| (from, dir.join(collect::MEDIA).join(name))).collect();
        p.in_all_lines(|p| {
            p.media.iter_mut().for_each(|m| m.path = to.get(&m.path).cloned().unwrap_or(std::mem::take(&mut m.path)));
        });
    }
    let mut c = Cutting::new(order.to, &mut r);
    (c.bake, c.titles) = (order.bake, order.titles);
    c.read(&p, &order.name);
    let bakes: Vec<Bake> = if order.bake { std::mem::take(&mut c.bakes) } else { vec![] };
    on.bakes.store(bakes.len(), Relaxed);
    let names = p.caption_names();
    let lists = if order.to == Program::Edl { edl::write(&c.cuts).len() } else { 1 };
    if made.is_none() && (bakes.len() + names.len() > 0 || lists > 1) {
        *made = Some(folder(&order.folder, &order.name).map_err(bad)?);
    }
    let dir = made.clone().unwrap_or(order.folder.clone());

    if !bakes.is_empty() {
        room(&dir, bakes.iter().map(Bake::bytes).sum())?;
        let clips = dir.join(CLIPS);
        std::fs::create_dir(&clips).map_err(bad)?;
        let mut baked = HashMap::new();
        for (n, b) in bakes.into_iter().enumerate() {
            on.baked.store(n, Relaxed);
            let end = if b.kind == TrackKind::Video { "mov" } else { "wav" };
            let set = b.settings(clips.join(format!("{} {:03}.{end}", clean(&b.name), n + 1)));
            export::run(&b.p, &set, gpu.clone(), bank, &on.bake);
            let path = on.bake.end.lock().unwrap().take().unwrap_or(Err(CANCELLED.into()))?;
            baked.insert((b.spot, b.kind == TrackKind::Audio), Baked { path, lead: b.lead });
        }
        c = Cutting::new(order.to, &mut r);
        (c.bake, c.titles, c.baked) = (true, order.titles, baked);
        c.read(&p, &order.name);
    }

    let cuts = c.cuts;
    let texts = match order.to {
        Program::Edl => edl::write(&cuts),
        Program::FinalCut => vec![(String::new(), fcpxml::write(&cuts))],
        to => vec![(String::new(), xmeml::write(&cuts, to))],
    };
    let mut first = None;
    for (end, text) in &texts {
        let path = free(&dir.join(format!("{}{end}.{}", order.name, order.to.ext())));
        replace_file(&path, text.as_bytes()).map_err(bad)?;
        first.get_or_insert(path);
    }
    for (name, ..) in &names {
        let text = captions::write(captions::Kind::Srt, &p.captions(name), (&TextStyle::default(), 0.0, 1.0));
        let file = if names.len() == 1 { order.name.clone() } else { format!("{} {}", order.name, clean(name)) };
        replace_file(&free(&dir.join(format!("{file}.srt"))), text.as_bytes()).map_err(bad)?;
    }
    first.ok_or(t!("The timeline is empty, there is nothing to export yet.").into())
}

fn free(path: &Path) -> PathBuf {
    if path.exists() { free_beside(path, false, |_| false).unwrap_or(path.into()) } else { path.into() }
}

/// A new folder, with a number when there is one.
fn folder(into: &Path, name: &str) -> std::io::Result<PathBuf> {
    for n in 1..1000 {
        let dir = into.join(if n == 1 { name.to_string() } else { format!("{name} {n}") });
        match std::fs::create_dir(&dir) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            made => return made.map(|_| dir),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// one that hears what moves with the sound
pub fn renderer(gpu: Gpu, bank: &Bank) -> Renderer {
    let mut r = Renderer::new(gpu);
    r.sound = bank.clone();
    r
}
