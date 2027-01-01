//! FCPXML for Final Cut Pro. Version 1.10 is the newest whose DTD Apple publishes, and every Final Cut Pro since 10.6 opens it. All
//! times are fractions of seconds: what is no whole number of frames of the timeline would be moved.
use super::xml::Xml;
use super::*;

/// a fraction of a second
#[derive(Clone, Copy, PartialEq, Debug)]
struct T(i128, i128);

impl T {
    fn frames(n: i64, fps: Fps) -> T {
        T(n as i128 * fps.den as i128, fps.num as i128)
    }
    /// The closest one that both rates can say, and a hundredth of it. The format allows 32 bits below the line.
    fn near(secs: f64, a: Fps, b: Fps) -> T {
        let (a, b) = (a.num as i128, b.num as i128);
        let both = a / gcd(a, b) * b;
        let part = [both * 100, both, 1_000_000].into_iter().find(|p| *p <= i32::MAX as i128).unwrap_or(1000);
        T((secs * part as f64).round() as i128, part)
    }
    fn add(self, o: T) -> T {
        T(self.0 * o.1 + o.0 * self.1, self.1 * o.1).small()
    }
    fn less(self, o: T) -> T {
        self.add(T(-o.0, o.1))
    }
    fn small(self) -> T {
        let by = gcd(self.0, self.1).max(1);
        T(self.0 / by, self.1 / by)
    }
    fn secs(self) -> f64 {
        self.0 as f64 / self.1 as f64
    }
    fn text(self) -> String {
        match self.small() {
            T(n, 1) => format!("{n}s"),
            T(n, d) => format!("{n}/{d}s"),
        }
    }
}

fn gcd(a: i128, b: i128) -> i128 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// Pictures without a clock begin after an hour there.
const HOUR: T = T(3600, 1);

pub(super) fn blend(b: Blend) -> Option<u32> {
    Some(match b {
        Blend::Normal => 0,
        Blend::Subtract => 2,
        Blend::Darken => 3,
        Blend::Multiply => 4,
        Blend::ColourBurn => 5,
        Blend::LinearBurn => 6,
        Blend::Lighten => 9,
        Blend::Screen => 10,
        Blend::ColourDodge => 11,
        Blend::Add => 12,
        Blend::Overlay => 14,
        Blend::SoftLight => 15,
        Blend::HardLight => 16,
        Blend::VividLight => 17,
        Blend::LinearLight => 18,
        Blend::PinLight => 19,
        Blend::HardMix => 20,
        Blend::Difference => 22,
        Blend::Exclusion => 23,
        _ => return None,
    })
}

/// A clip on its way out. A crossfade there always lies in the middle of its cut, so the cut moves there: every picture stays the same.
#[derive(Clone, Copy)]
struct Piece<'a> {
    c: &'a Item,
    row: &'a Row,
    from: i64,
    to: i64,
    /// where the crossfade into it begins, and how long it is
    turn: Option<(i64, i64)>,
}

struct Writer<'a> {
    cuts: &'a Cuts,
    formats: Vec<(Fps, (u32, u32))>,
    styles: usize,
}

// stays English
pub(super) fn write(cuts: &Cuts) -> String {
    let mut w = Writer { cuts, formats: vec![], styles: 0 };
    let mut lines = vec![];
    for (n, l) in cuts.lines.iter().enumerate() {
        let mut x = Xml::part(if n + 1 < cuts.lines.len() { 3 } else { 4 });
        w.line(&mut x, l);
        lines.push(x.out);
    }
    let last = lines.pop().unwrap_or_default();
    for f in cuts.files.iter().filter(|f| f.video) {
        w.format(f.rate, f.size);
    }
    let name = cuts.lines.last().map_or("", |l| &l.name);
    let mut x = Xml::file("fcpxml");
    x.node("fcpxml", &[("version", "1.10".into())], |x| {
        x.node("resources", &[], |x| {
            for (n, (fps, (wide, high))) in w.formats.iter().enumerate() {
                let time = T::frames(1, *fps).text();
                let size = [("width", wide.to_string()), ("height", high.to_string()), ("colorSpace", "1-1-1 (Rec. 709)".into())];
                x.empty("format", &[&[("id", format!("f{}", n + 1)), ("frameDuration", time)][..], &size].concat());
            }
            for (n, f) in cuts.files.iter().enumerate() {
                w.asset(x, n, f);
            }
            x.empty("effect", &named("dissolve", "Cross Dissolve", "FxPlug:4731E73A-8DAC-4113-9A30-AE85B1761265"));
            x.empty("effect", &named("fade", "Audio Crossfade", "FFAudioTransition"));
            let title = ".../Titles.localized/Bumper:Opener.localized/Basic Title.localized/Basic Title.moti";
            x.empty("effect", &named("title", "Basic Title", title));
            for (n, (l, text)) in cuts.lines.iter().zip(&lines).enumerate() {
                x.node("media", &[("id", format!("m{}", n + 1)), ("name", l.name.clone())], |x| x.out += text);
            }
        });
        x.node("event", &[("name", name.into())], |x| x.node("project", &[("name", name.into())], |x| x.out += &last));
    });
    x.out
}

fn named(id: &str, name: &str, uid: &str) -> [(&'static str, String); 3] {
    [("id", id.into()), ("name", name.into()), ("uid", uid.into())]
}

/// the value of a straight line between keys
fn at<const N: usize>(all: &Keys<N>, k: i64) -> [f32; N] {
    let i = all.partition_point(|a| a.0 <= k);
    let (a, Some(b)) = (all[i.saturating_sub(1)], all.get(i).filter(|_| i > 0)) else { return all[i.saturating_sub(1)].1 };
    std::array::from_fn(|n| a.1[n] + (b.1[n] - a.1[n]) * (k - a.0) as f32 / (b.0 - a.0) as f32)
}

fn pieces(r: &Row) -> Vec<Piece<'_>> {
    let turn = |c: &Item| if c.look.is_some() { c.turn } else { c.heard.as_ref().map_or((0, 0), |h| h.turn) };
    let cut = |c: &Item| c.start - turn(c).0 + (turn(c).0 + turn(c).1) / 2;
    let all = r.items.iter().enumerate().map(|(i, c)| {
        let next = r.items.get(i + 1).filter(|n| n.start == c.end());
        let (a, b) = turn(c);
        Piece { c, row: r, from: cut(c), to: next.map_or(c.end(), cut), turn: (a + b > 0).then_some((c.start - a, a + b)) }
    });
    // two long crossfades can leave nothing between them
    all.filter(|p| p.to > p.from).collect()
}

/// what hangs on a clip of the main track, or on a gap in it
#[derive(Default)]
struct Hung<'a> {
    groups: Vec<(i64, Vec<Piece<'a>>)>,
    marks: Vec<&'a Marker>,
}

// stays English
impl<'a> Writer<'a> {
    fn format(&mut self, fps: Fps, size: (u32, u32)) -> String {
        let n = self.formats.iter().position(|f| *f == (fps, size)).unwrap_or_else(|| {
            self.formats.push((fps, size));
            self.formats.len() - 1
        });
        format!("f{}", n + 1)
    }

    fn asset(&mut self, x: &mut Xml, n: usize, f: &File) {
        let long = if f.still { "0s".into() } else { T::frames(f.len, f.rate).text() };
        let begins = if f.still { "0s".into() } else { T::frames(f.begins, f.rate).text() };
        let mut with = vec![("id", format!("a{}", n + 1)), ("name", f.name.clone()), ("start", begins), ("duration", long)];
        if f.video {
            with.extend([("hasVideo", "1".into()), ("format", self.format(f.rate, f.size)), ("videoSources", "1".into())]);
        }
        if let Some(most) = f.channels.iter().max() {
            let sources = f.channels.len().to_string();
            with.extend([
                ("hasAudio", "1".into()),
                ("audioSources", sources),
                ("audioChannels", most.to_string()),
                ("audioRate", SR.to_string()),
            ]);
        }
        x.node("asset", &with, |x| x.empty("media-rep", &[("kind", "original-media".into()), ("src", address(&f.path, ""))]));
    }

    fn line(&mut self, x: &mut Xml, l: &'a Cut) {
        let format = self.format(l.fps, l.size);
        let main = l.video.iter().position(|r| !r.under);
        let spine: Vec<Piece> = main.map(|m| pieces(&l.video[m])).unwrap_or_default();
        // where each part of the main track begins, with the gaps between
        let (mut parts, mut end): (Vec<(i64, i64, Option<Piece>)>, i64) = (vec![], 0);
        for p in spine {
            if p.from > end {
                parts.push((end, p.from, None));
            }
            (parts, end) = ([parts, vec![(p.from, p.to, Some(p))]].concat(), p.to);
        }
        if l.len > end || parts.is_empty() {
            parts.push((end, l.len.max(end + 1), None));
        }
        let mut hung: Vec<Hung> = parts.iter().map(|_| Hung::default()).collect();
        let at = |k: i64| parts.partition_point(|p| p.0 <= k).clamp(1, parts.len()) - 1;
        let under = l.video.iter().filter(|r| r.under).count() as i64;
        let others = l.video.iter().enumerate().filter(|(i, _)| Some(*i) != main);
        let lanes = others.map(|(i, r)| (if r.under { i as i64 - under } else { (i - main.unwrap_or(0)) as i64 }, r));
        let sounds = l.audio.iter().enumerate().map(|(i, r)| (-under - 1 - i as i64, r));
        for (lane, r) in lanes.chain(sounds) {
            let mut all: Vec<Vec<Piece>> = vec![];
            for p in pieces(r) {
                match all.last_mut().filter(|_| p.turn.is_some()) {
                    Some(group) => group.push(p),
                    None => all.push(vec![p]),
                }
            }
            all.into_iter().for_each(|group| hung[at(group[0].from)].groups.push((lane, group)));
        }
        l.marks.iter().for_each(|m| hung[at(m.t)].marks.push(m));
        let end = parts.last().map_or(0, |p| p.1);
        let clock = ("tcFormat", if l.drops() { "DF" } else { "NDF" }.to_string());
        let sound = [("audioLayout", "stereo".to_string()), ("audioRate", "48k".into())];
        let with =
            [&[("format", format), ("duration", T::frames(end, l.fps).text()), ("tcStart", "0s".into()), clock][..], &sound].concat();
        x.node("sequence", &with, |x| {
            x.node("spine", &[], |x| {
                for ((from, to, piece), hung) in parts.iter().zip(&hung) {
                    let offset = T::frames(*from, l.fps);
                    match piece {
                        Some(p) => self.clip(x, l, p, None, offset, Some(hung)),
                        None => {
                            let long = T::frames(to - from, l.fps).text();
                            let with = [("name", "Gap".into()), ("offset", offset.text()), ("start", HOUR.text()), ("duration", long)];
                            x.node("gap", &with, |x| self.hang(x, l, hung, *from, HOUR));
                        }
                    }
                }
            });
        });
    }

    /// What is above or below this part, and the markers over it. `zero` is its own time at frame `from`.
    fn hang(&mut self, x: &mut Xml, l: &'a Cut, hung: &Hung<'a>, from: i64, zero: T) {
        let local = |k: i64| zero.add(T::frames(k - from, l.fps));
        for (lane, group) in &hung.groups {
            let first = local(group[0].from);
            if let [one] = &group[..] {
                self.clip(x, l, one, Some(*lane), first, None);
                continue;
            }
            x.node("spine", &[("lane", lane.to_string()), ("offset", first.text())], |x| {
                for p in group {
                    self.clip(x, l, p, None, T::frames(p.from - group[0].from, l.fps), None);
                }
            });
        }
        hung.marks.iter().for_each(|m| mark(x, m, local(m.t), l.fps));
    }

    fn clip(&mut self, x: &mut Xml, l: &'a Cut, p: &Piece<'a>, lane: Option<i64>, offset: T, hung: Option<&Hung<'a>>) {
        let c = p.c;
        if let Some((from, long)) = p.turn {
            let ahead = T::frames(p.from - from, l.fps);
            let with =
                [("name", "Cross Dissolve".into()), ("offset", offset.less(ahead).text()), ("duration", T::frames(long, l.fps).text())];
            x.node("transition", &with, |x| {
                if c.look.is_some() {
                    x.empty("filter-video", &[("ref", "dissolve".into()), ("name", "Cross Dissolve".into())]);
                }
                if c.heard.as_ref().is_some_and(|h| h.turn != (0, 0)) {
                    x.empty("filter-audio", &[("ref", "fade".into()), ("name", "Audio Crossfade".into())]);
                }
            });
        }
        let (start, map) = self.time(l, c, p.from - c.start, p.to - c.start);
        let file = if let What::File(f) = c.what { Some(&self.cuts.files[f]) } else { None };
        let (seen, heard) = (c.look.is_some() && !p.row.off, c.heard.is_some() && !if c.look.is_some() { p.row.quiet } else { p.row.off });
        let (tag, source) = match &c.what {
            What::File(f) if self.cuts.files[*f].still => ("video", format!("a{}", f + 1)),
            What::File(f) => ("asset-clip", format!("a{}", f + 1)),
            What::Line(n) => ("ref-clip", format!("m{}", n + 1)),
            What::Text(_) | What::Nothing => ("title", "title".into()),
        };
        let mut with = vec![("ref", source)];
        with.extend(lane.map(|l| ("lane", l.to_string())));
        with.extend([("offset", offset.text()), ("name", c.name.clone()), ("start", start.text())]);
        with.push(("duration", T::frames(p.to - p.from, l.fps).text()));
        if c.off || c.what == What::Nothing || !seen && !heard {
            with.push(("enabled", "0".into()));
        }
        let (has_sound, has_picture) = match &c.what {
            What::File(_) => file.map_or((false, false), |f| (!f.channels.is_empty(), f.video)),
            _ => (true, true),
        };
        if matches!(tag, "asset-clip" | "ref-clip") {
            let only = if seen && !heard && has_sound {
                Some("video")
            } else if heard && !seen && has_picture {
                Some("audio")
            } else {
                None
            };
            with.extend(only.map(|o| ("srcEnable", o.to_string())));
        }
        if let Some(f) = file.filter(|f| f.video && !f.still) {
            with.extend([("format", self.format(f.rate, f.size)), ("tcFormat", if f.drops { "DF" } else { "NDF" }.into())]);
        }
        let when = |k: i64| start.add(T::frames(k - (p.from - c.start), l.fps));
        x.node(tag, &with, |x| {
            match &c.what {
                What::Text(s) => self.letters(x, l, s, c.look.as_ref().map_or(1.0, |l| l.size[0].1[1].abs())),
                What::Nothing => self.letters(x, l, &TextStyle { text: c.name.clone(), ..Default::default() }, 1.0),
                _ => {}
            }
            let own = match &c.what {
                What::Line(n) => Some(self.cuts.lines[*n].fps),
                _ => file.filter(|f| f.video && !f.still).map(|f| f.rate),
            };
            if let Some(own) = own.filter(|o| (o.f64() / l.fps.f64() - 1.0).abs() > 1e-5) {
                conform(x, own);
            }
            if !map.is_empty() {
                x.node("timeMap", &[], |x| {
                    for (time, v) in &map {
                        x.empty("timept", &[("time", time.text()), ("value", v.text()), ("interp", "linear".into())]);
                    }
                });
            }
            if let Some(look) = c.look.as_ref().filter(|_| c.what != What::Nothing) {
                let own = match &c.what {
                    What::File(f) => self.cuts.files[*f].size,
                    What::Line(n) => self.cuts.lines[*n].size,
                    _ => l.size,
                };
                moves(x, l, look, own, matches!(c.what, What::Text(_)), &when);
            }
            if let Some(h) = c.heard.as_ref().filter(|_| heard) {
                loudness(x, c, h, &when);
            }
            if let Some(h) = hung {
                self.hang(x, l, h, p.from, start);
            }
            let inside = |m: &&Marker| (p.from..p.to).contains(&(c.start + m.t));
            c.marks.iter().filter(inside).for_each(|m| mark(x, m, when(m.t), l.fps));
            if let (Some(h), Some(f)) = (c.heard.as_ref().filter(|_| heard), file) {
                sources(x, h, f);
            }
        });
    }

    /// Where the clip begins in its own time, and how that runs through the file when it is not simply the same.
    fn time(&self, l: &Cut, c: &Item, from: i64, to: i64) -> (T, Vec<(T, T)>) {
        let (rate, begins, len) = match &c.what {
            What::File(f) => match &self.cuts.files[*f] {
                f if f.still => return (HOUR, vec![]),
                f => (f.rate, T::frames(f.begins, f.rate), T::frames(f.len, f.rate)),
            },
            What::Line(n) => (self.cuts.lines[*n].fps, T(0, 1), T::frames(self.cuts.lines[*n].len, self.cuts.lines[*n].fps)),
            _ => return (HOUR, vec![]),
        };
        let near = |secs: f64| T::near(secs, rate, l.fps);
        let frames = |k: i64| T::frames(k, l.fps);
        if !c.curve.is_empty() {
            let first = c.curve[0].0.min(from);
            let map = c.curve.iter().map(|(k, s)| (begins.add(frames(k - first)), begins.add(near(*s)))).collect();
            return (begins.add(frames(from - first)), map);
        }
        if c.speed == 0.0 {
            let held = begins.add(near(c.at));
            return (begins, vec![(begins, held), (begins.add(frames(to - from)), held)]);
        }
        let source = c.source(from, l.fps);
        if c.speed == 1.0 {
            return (begins.add(near(source)), vec![]);
        }
        let end = begins.add(len);
        let (gone, [a, b]) = if c.speed > 0.0 { (source, [begins, end]) } else { (len.secs() - source, [end, begins]) };
        // it begins at a frame, and the line through the file is moved so that it is at the right place there
        let fine = |secs: f64| T::near(secs, Fps { num: 1_000_000, den: 1 }, Fps { num: 1, den: 1 });
        let start = begins.add(frames((gone / c.speed.abs() * l.fps.f64()).round() as i64));
        let zero = start.less(fine(gone / c.speed.abs()));
        (start, vec![(zero, a), (zero.add(fine(len.secs() / c.speed.abs())), b)])
    }

    fn letters(&mut self, x: &mut Xml, l: &Cut, s: &TextStyle, by: f32) {
        self.styles += 1;
        let id = format!("ts{}", self.styles);
        x.node("text", &[], |x| x.text("text-style", &[("ref", id.clone())], &s.text));
        let part = |v: u8| format!("{:.4}", v as f32 / 255.0);
        let size = (s.size * l.size.1 as f32 / 1080.0 * by).round().max(1.0);
        let mut with = vec![
            ("font", if s.font.is_empty() { "Helvetica".into() } else { s.font.clone() }),
            ("fontSize", size.to_string()),
            ("fontColor", s.color.map(part).join(" ")),
            ("alignment", ["left", "center", "right"][(s.align.clamp(-1, 1) + 1) as usize].into()),
        ];
        with.extend(s.bold.then(|| ("bold", "1".into())));
        with.extend(s.italic.then(|| ("italic", "1".into())));
        x.node("text-style-def", &[("id", id)], |x| x.empty("text-style", &with));
    }
}

/// Its pictures come when they come. Without this Final Cut plays 24 in 25 a little faster.
fn conform(x: &mut Xml, own: Fps) {
    const NAMES: [(f64, &str); 10] = [
        (23.976, "23.98"),
        (24.0, "24"),
        (25.0, "25"),
        (29.97, "29.97"),
        (30.0, "30"),
        (47.952, "47.95"),
        (48.0, "48"),
        (50.0, "50"),
        (59.94, "59.94"),
        (60.0, "60"),
    ];
    let mut with = vec![("scaleEnabled", "0".to_string())];
    with.extend(NAMES.iter().find(|n| (n.0 - own.f64()).abs() < 0.01).map(|n| ("srcFrameRate", n.1.into())));
    x.empty("conform-rate", &with);
}

// stays English
fn mark(x: &mut Xml, m: &Marker, at: T, fps: Fps) {
    let name = if m.name.is_empty() { "Marker".into() } else { m.name.clone() };
    let mut with = vec![("start", at.text()), ("duration", T::frames(m.len.max(1), fps).text()), ("value", name)];
    with.extend((!m.note.is_empty()).then(|| ("note", m.note.clone())));
    x.empty("marker", &with);
}

fn short(v: f32) -> String {
    let s = format!("{v:.5}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// An element with its values, and keys for those that move.
fn adjust(x: &mut Xml, tag: &str, with: &[(&'static str, String)], all: &[(&'static str, Vec<(T, String)>)]) {
    let first = all.iter().map(|(name, keys)| (*name, keys[0].1.clone()));
    let with: Vec<_> = with.iter().cloned().chain(first).collect();
    x.node(tag, &with, |x| {
        for (name, keys) in all.iter().filter(|a| a.1.len() > 1) {
            x.node("param", &[("name", name.to_string())], |x| {
                x.node("keyframeAnimation", &[], |x| {
                    for (at, v) in keys {
                        x.empty("keyframe", &[("time", at.text()), ("value", v.clone()), ("curve", "linear".into())]);
                    }
                });
            });
        }
    });
}

fn moves(x: &mut Xml, l: &Cut, look: &Look, own: (u32, u32), text: bool, when: &impl Fn(i64) -> T) {
    fn all<const N: usize>(keys: &Keys<N>, when: &impl Fn(i64) -> T, show: impl Fn([f32; N]) -> String) -> Vec<(T, String)> {
        keys.iter().map(|(k, v)| (when(*k), show(*v))).collect()
    }
    let (w, h) = (own.0 as f32, own.1 as f32);
    if look.crop.len() > 1 || look.crop[0].1 != [0.0; 4] {
        // parts of the height, also for the sides
        let side = |n: usize| all(&look.crop, when, |v| short(v[n] * 100.0 * if n % 2 == 0 { w / h } else { 1.0 }));
        let sides = [("left", side(0)), ("top", side(1)), ("right", side(2)), ("bottom", side(3))];
        x.node("adjust-crop", &[("mode", "trim".into())], |x| adjust(x, "trim-rect", &[], &sides));
    }
    // 1 is as large as it fits into the picture, and the size of letters is in the text
    let fit = if text {
        look.size[0].1.map(|v| v.abs().max(1e-6))
    } else {
        [crate::render::fit(w, h, (l.size.0 as f32, l.size.1 as f32)).0 / w; 2]
    };
    let high = l.size.1 as f32;
    let place = all(&look.place, when, |[a, b]| format!("{} {}", short(a / high * 100.0), short(-b / high * 100.0)));
    let size = all(&look.size, when, |[a, b]| format!("{} {}", short(a / fit[0]), short(b / fit[1])));
    let turn = all(&look.turn, when, |[a]| short(-a));
    if [&place, &size, &turn].iter().any(|k| k.len() > 1) || (&*place[0].1, &*size[0].1, &*turn[0].1) != ("0 0", "1 1", "0") {
        adjust(x, "adjust-transform", &[], &[("position", place), ("scale", size), ("rotation", turn)]);
    }
    let mode = blend(look.blend).unwrap_or(0);
    if mode != 0 || look.alpha.len() > 1 || look.alpha[0].1 != [1.0] {
        let mode = if mode == 0 { vec![] } else { vec![("mode", mode.to_string())] };
        adjust(x, "adjust-blend", &mode, &[("amount", all(&look.alpha, when, |[a]| short(a)))]);
    }
}

/// Volume is in dB there, with straight lines between them.
fn loudness(x: &mut Xml, c: &Item, h: &Heard, when: &impl Fn(i64) -> T) {
    if h.level.len() == 1 && h.level[0].1 == [1.0] {
        return;
    }
    let (first, last) = (h.level[0].0, h.level[h.level.len() - 1].0.max(c.len));
    let db = |k: i64| (k, [to_db(at(&h.level, k)[0].max(1e-4)).clamp(-60.0, 12.0) as f64]);
    let all: Vec<_> = if h.level.len() == 1 { vec![db(first)] } else { (first..=last).map(db).collect() };
    let keys = thin(&all, [0.25]);
    let show = |v: f64| if v <= -60.0 { "-96dB".into() } else { format!("{}dB", short(v as f32)) };
    adjust(x, "adjust-volume", &[], &[("amount", keys.into_iter().map(|(k, [v])| (when(k), show(v))).collect())]);
}

/// Which channels are heard, when it is not simply all of them.
fn sources(x: &mut Xml, h: &Heard, f: &File) {
    let total: usize = f.channels.iter().map(|n| *n as usize).sum();
    if h.channels.len() == total {
        return;
    }
    let numbers = |all: &[usize]| all.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(", ");
    x.empty("audio-channel-source", &[("srcCh", numbers(&h.channels))]);
    let mut next = 1;
    for n in &f.channels {
        let rest: Vec<usize> = (next..next + *n as usize).filter(|c| !h.channels.contains(c)).collect();
        next += *n as usize;
        if !rest.is_empty() {
            x.empty("audio-channel-source", &[("srcCh", numbers(&rest)), ("active", "0".into())]);
        }
    }
}
