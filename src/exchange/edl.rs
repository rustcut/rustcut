//! Cut lists in the form of the CMX 3600, one for each track: reel, kind of cut, and the clock at both ends in source and film.
use super::*;
use std::collections::HashSet;
use std::fmt::Write;

/// Every list with what its name ends with.
pub(super) fn write(cuts: &Cuts) -> Vec<(String, String)> {
    let Some(l) = cuts.lines.last() else { return vec![] };
    let reels = reels(&cuts.files);
    let on = |r: &&Row| !r.off && r.items.iter().any(|c| !c.off);
    let video = l.video.iter().filter(on).enumerate().map(|(n, r)| (format!("V{}", n + 1), r));
    let audio = l.audio.iter().filter(on).enumerate().map(|(n, r)| (format!("A{}", n + 1), r));
    let all = video.chain(audio).enumerate();
    all.map(|(n, (end, r))| (if n == 0 { String::new() } else { format!(" {end}") }, list(cuts, l, r, &reels, n == 0))).collect()
}

/// Eight letters for each file, no two alike.
fn reels(files: &[File]) -> Vec<String> {
    let mut taken = HashSet::new();
    let name = |f: &File| {
        let stem = f.path.file_stem().unwrap_or_default().to_string_lossy().to_uppercase();
        let plain: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).take(8).collect();
        let mut all = (1..).map(|n| {
            let end = if n == 1 { String::new() } else { n.to_string() };
            format!("{}{end}", &plain[..plain.len().min(8 - end.len().min(8))])
        });
        all.find(|r| !r.is_empty() && taken.insert(r.clone())).unwrap_or_default()
    };
    files.iter().map(name).collect()
}

/// one line has one text
fn flat(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

// stays English
fn list(cuts: &Cuts, l: &Cut, r: &Row, reels: &[String], first: bool) -> String {
    let show = |n: i64| clock(n, base(l.fps), l.drops());
    let mut out = format!("TITLE: {}\nFCM: {}DROP FRAME\n", flat(&l.name), if l.drops() { "" } else { "NON-" });
    let mut n = 0;
    let end = |i: usize| r.items[i].end() - before(r, i + 1);
    for (i, c) in r.items.iter().enumerate().filter(|(_, c)| !c.off) {
        let (into, from, to) = (turn(c), c.start - turn(c).0, end(i));
        let kind = match (c.look.is_some(), c.heard.is_some() && !r.quiet) {
            (true, true) => "AA/V",
            (true, false) => "V",
            _ => "AA",
        };
        let reel = |c: &Item| if let What::File(f) = c.what { reels[f].clone() } else { "AX".into() };
        let source = |c: &Item, k: i64| start(cuts, l, c) + (c.source(k, l.fps).max(0.0) * l.fps.f64()).round() as i64;
        let mut line = |reel: &str, how: &str, [a, b, from, to]: [i64; 4]| {
            let _ = writeln!(out, "{:03}  {reel:<8} {kind:<5} {how:<8} {} {} {} {}", n + 1, show(a), show(b), show(from), show(to));
        };
        let a = source(c, from - c.start);
        let b = a + ((c.source(to - c.start, l.fps) - c.source(from - c.start, l.fps)) * l.fps.f64()).round() as i64;
        let (low, high) = if a == b { (a, a + 1) } else { (a.min(b), a.max(b)) };
        if into == (0, 0) {
            line(&reel(c), "C", [low, high, from, to]);
        } else {
            let old = &r.items[i - 1];
            let at = source(old, from - old.start);
            line(&reel(old), "C", [at, at, from, from]);
            line(&reel(c), &format!("D    {:03}", into.0 + into.1), [low, high, from, to]);
        }
        if c.speed != 1.0 || !c.curve.is_empty() {
            let pace = c.speed * base(l.fps) as f64;
            let sign = if pace < 0.0 { "-" } else { "" };
            let _ = writeln!(out, "M2   {:<8}       {sign}{:05.1}                {}", reel(c), pace.abs(), show(a));
        }
        if into == (0, 0) {
            let _ = writeln!(out, "* FROM CLIP NAME: {}", flat(&c.name));
        } else {
            let _ = writeln!(out, "* FROM CLIP NAME: {}\n* TO CLIP NAME: {}", flat(&r.items[i - 1].name), flat(&c.name));
        }
        if let What::File(f) = c.what {
            let _ = writeln!(out, "* SOURCE FILE: {}", flat(&cuts.files[f].path.to_string_lossy()));
        }
        let marks = c.marks.iter().map(|m| (c.start + m.t, m));
        let marks = marks.chain(l.marks.iter().filter(|m| first && (from..to).contains(&m.t)).map(|m| (m.t, m)));
        for (at, m) in marks {
            let _ = writeln!(out, "* LOC: {} {:<7} {}", show(at), colour(m.color), flat(&m.name));
        }
        n += 1;
    }
    out
}

fn turn(c: &Item) -> (i64, i64) {
    if c.look.is_some() { c.turn } else { c.heard.as_ref().map_or((0, 0), |h| h.turn) }
}

/// how many frames before its start the crossfade into item `i` begins
fn before(r: &Row, i: usize) -> i64 {
    r.items.get(i).filter(|n| !n.off && n.start == r.items[i - 1].end()).map_or(0, |n| turn(n).0)
}

/// What the clock of its file says at its first picture, in frames of the list. The numbers stay, whatever its rate is.
fn start(cuts: &Cuts, l: &Cut, c: &Item) -> i64 {
    let What::File(f) = c.what else { return 0 };
    let f = &cuts.files[f];
    let sound = f.rate.num == SR as u32;
    let fps = if sound { l.fps } else { f.rate };
    let begins = if sound { (f.rate.secs(f.begins) * l.fps.f64()).round() as i64 } else { f.begins };
    let text = clock(begins, base(fps), f.drops);
    let n: Vec<i64> = text.split([':', ';']).filter_map(|n| n.parse().ok()).collect();
    let [h, m, s, frame] = n[..] else { return 0 };
    let (own, minutes) = (base(l.fps), h * 60 + m);
    let number = (minutes * 60 + s) * own + frame * own / base(fps);
    number - if l.drops() { own / 15 * (minutes - minutes / 10) } else { 0 }
}

/// the colours these lists know
fn colour([r, g, b]: [u8; 3]) -> &'static str {
    const ALL: [([i32; 3], &str); 8] = [
        ([255, 0, 0], "RED"),
        ([0, 255, 0], "GREEN"),
        ([0, 0, 255], "BLUE"),
        ([0, 255, 255], "CYAN"),
        ([255, 0, 255], "MAGENTA"),
        ([255, 255, 0], "YELLOW"),
        ([0, 0, 0], "BLACK"),
        ([255, 255, 255], "WHITE"),
    ];
    let far = |to: &[i32; 3]| to.iter().zip([r, g, b]).map(|(a, b)| (a - b as i32).pow(2)).sum::<i32>();
    ALL.iter().min_by_key(|c| far(&c.0)).map_or("WHITE", |c| c.1)
}
