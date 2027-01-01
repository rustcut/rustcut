//! Final Cut Pro 7 XML, which Premiere Pro and DaVinci Resolve read. The elements are in Apple's "Final Cut Pro 7 XML Interchange
//! Format", what Premiere adds to them was read off files it wrote. They do not agree on everything, see `units`.
use super::xml::Xml;
use super::*;

/// ticks of Premiere in a second
const TICKS: f64 = 254_016_000_000.0;
/// the slowest a clip can play in Premiere
pub(super) const SLOWEST: f64 = 0.0001;

pub(super) fn blend(b: Blend) -> Option<&'static str> {
    Some(match b {
        Blend::Normal => "normal",
        Blend::Add => "add",
        Blend::Subtract => "subtract",
        Blend::Difference => "difference",
        Blend::Multiply => "multiply",
        Blend::Screen => "screen",
        Blend::Overlay => "overlay",
        Blend::HardLight => "hardlight",
        Blend::SoftLight => "softlight",
        Blend::Darken => "darken",
        Blend::Lighten => "lighten",
        _ => return None,
    })
}

struct Writer<'a> {
    cuts: &'a Cuts,
    premiere: bool,
    /// files and lines that were written out, later they are only named
    files: std::collections::HashSet<usize>,
    lines: std::collections::HashSet<usize>,
    last: usize,
    /// how long a picture is shown at most, in frames
    stills: Vec<i64>,
}

/// a row of sounds: where it comes from, and the channels it has
struct Strip<'a> {
    row: &'a Row,
    on: bool,
    wide: usize,
    /// how many tracks for sound are above it
    above: usize,
    /// of each clip, one for every track it takes
    ids: Vec<Vec<usize>>,
}

/// Where a clip is in its source, in the frames that `in` and `out` count: those after the change of speed.
struct Time {
    rate: Fps,
    speed: f64,
    from: i64,
    to: i64,
    all: i64,
    /// source seconds at both ends, counted the way it is played
    ends: (f64, f64),
    /// frames before the clip that a crossfade takes
    lead: i64,
    line: Fps,
}

impl Time {
    /// the number of a frame of the clip
    fn when(&self, k: i64) -> i64 {
        self.from + (self.line.secs(k + self.lead) * self.rate.f64()).round() as i64
    }
}

pub(super) fn write(cuts: &Cuts, to: Program) -> String {
    let mut stills = vec![1; cuts.files.len()];
    for r in cuts.lines.iter().flat_map(|l| &l.video) {
        for (i, c) in r.items.iter().enumerate() {
            if let What::File(f) = c.what {
                let (a, b) = r.hands(i, |c| c.turn);
                stills[f] = stills[f].max(a + c.len + b);
            }
        }
    }
    let (files, lines) = Default::default();
    let mut w = Writer { cuts, premiere: to == Program::Premiere, files, lines, last: 0, stills };
    let mut x = Xml::file("xmeml");
    x.node("xmeml", &[("version", "5".into())], |x| w.line(x, cuts.lines.len() - 1));
    x.out
}

fn rate(x: &mut Xml, fps: Fps) {
    x.node("rate", &[], |x| {
        x.leaf("timebase", base(fps));
        x.leaf("ntsc", yes(fps.den == 1001));
    });
}

fn yes(on: bool) -> &'static str {
    if on { "TRUE" } else { "FALSE" }
}

fn short(v: f64) -> String {
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

fn code(x: &mut Xml, fps: Fps, frame: i64, drops: bool, premiere: bool) {
    let text = clock(frame, base(fps), drops);
    x.node("timecode", &[], |x| {
        rate(x, fps);
        x.leaf("string", if premiere && drops { text.replace(':', ";") } else { text });
        x.leaf("frame", frame);
        x.leaf("displayformat", if drops { "DF" } else { "NDF" });
    });
}

// stays English
impl<'a> Writer<'a> {
    fn id(&mut self) -> usize {
        self.last += 1;
        self.last
    }

    fn line(&mut self, x: &mut Xml, n: usize) {
        let id = [("id", format!("sequence-{}", n + 1))];
        if !self.lines.insert(n) {
            return x.empty("sequence", &id);
        }
        let cuts = self.cuts;
        let l = &cuts.lines[n];
        let seen: Vec<Vec<usize>> = l.video.iter().map(|r| r.items.iter().map(|_| self.id()).collect()).collect();
        let (mut strips, mut above) = (vec![], 0);
        // the sounds of videos first, so each is below its picture
        let wide = |r: &Row| r.items.iter().filter_map(|c| c.heard.as_ref()).map(|h| h.channels.len()).max();
        let below = l.video.iter().filter(|r| wide(r).is_some()).map(|r| (r, !r.quiet));
        for (row, on) in below.chain(l.audio.iter().map(|r| (r, !r.off))) {
            let wide = wide(row);
            let wide = if self.premiere { wide.unwrap_or(2) } else { 1 };
            let ids = row.items.iter().map(|c| c.heard.iter().flat_map(|_| 0..wide).map(|_| self.id()).collect()).collect();
            strips.push(Strip { row, on, wide, above, ids });
            above += wide;
        }
        x.node("sequence", &id, |x| {
            x.leaf("name", &l.name);
            x.leaf("duration", l.len);
            rate(x, l.fps);
            code(x, l.fps, 0, l.drops(), self.premiere);
            x.node("media", &[], |x| {
                x.node("video", &[], |x| {
                    x.node("format", &[], |x| picture(x, l.fps, l.size));
                    for (t, r) in l.video.iter().enumerate() {
                        self.pictures(x, l, r, t, &seen, &strips);
                    }
                });
                x.node("audio", &[], |x| {
                    if self.premiere {
                        x.leaf("numOutputChannels", 2);
                    }
                    x.node("format", &[], samples);
                    for s in &strips {
                        self.sounds(x, l, s, &seen);
                    }
                });
            });
            l.marks.iter().for_each(|m| self.mark(x, m, m.t, m.len));
        });
    }

    fn track(&self, name: &str, more: &[(&'static str, String)]) -> Vec<(&'static str, String)> {
        let mut out = vec![("MZ.TrackName", name.to_string())];
        out.extend(more.iter().cloned());
        if self.premiere { out } else { vec![] }
    }

    fn pictures(&mut self, x: &mut Xml, l: &Cut, r: &Row, t: usize, seen: &[Vec<usize>], strips: &[Strip]) {
        x.node("track", &self.track(&r.name, &[]), |x| {
            for (i, c) in r.items.iter().enumerate() {
                let Some(look) = &c.look else { continue };
                if c.turn != (0, 0) {
                    self.fade(x, l, c, c.turn, false);
                }
                let hands = r.hands(i, |c| c.turn);
                let after = r.items.get(i + 1).filter(|n| n.start == c.end()).map_or((0, 0), |n| n.turn);
                let time = self.time(l, c, hands);
                let drawn = matches!(c.what, What::Text(_) | What::Nothing);
                let id = |n: usize| [("id", format!("clipitem-{n}"))];
                x.node(if drawn { "generatoritem" } else { "clipitem" }, &id(seen[t][i]), |x| {
                    self.head(x, c, &time, (c.turn, after));
                    match &c.what {
                        What::File(f) => self.file(x, *f, l.fps),
                        What::Line(n) => self.line(x, *n),
                        What::Text(s) => letters(x, l, s, look),
                        What::Nothing => letters(x, l, &TextStyle { text: c.name.clone(), ..Default::default() }, look),
                    }
                    x.leaf("compositemode", blend(look.blend).unwrap_or("normal"));
                    self.speed(x, c, &time, false);
                    if c.what != What::Nothing {
                        self.moves(x, l, c, look, &time);
                    }
                    if !drawn {
                        let own = strips.iter().find(|s| std::ptr::eq(s.row, r)).map(|s| (s, i));
                        self.links(x, (t, i, seen[t][i]), own);
                    }
                    self.marks(x, l, c, &time);
                });
            }
            x.leaf("enabled", yes(!r.off));
            x.leaf("locked", yes(r.lock));
        });
    }

    /// Premiere has a track for each channel, Resolve one for all of them.
    fn sounds(&mut self, x: &mut Xml, l: &Cut, s: &Strip, seen: &[Vec<usize>]) {
        let kind = match s.wide {
            2 => "Stereo",
            6 => "5.1",
            _ => "Mono",
        };
        let with = |n: usize| {
            let (now, all) = if kind == "Mono" { (0, 1) } else { (n, s.wide) };
            let more = [("currentExplodedTrackIndex", now.to_string()), ("totalExplodedTrackCount", all.to_string())];
            [&more[..], &[("premiereTrackType", kind.into())]].concat()
        };
        for n in 0..s.wide {
            x.node("track", &self.track(&s.row.name, &with(n)), |x| {
                for (i, c) in s.row.items.iter().enumerate() {
                    let Some(h) = &c.heard else { continue };
                    // one channel comes out of both speakers, of three and more each has its own
                    let Some(channel) = h.channels.get(n).or(h.channels.first().filter(|_| h.channels.len() == 1 && n < 2)) else {
                        continue;
                    };
                    if h.turn != (0, 0) {
                        self.fade(x, l, c, h.turn, true);
                    }
                    let hands = s.row.hands(i, |c| c.heard.as_ref().map_or((0, 0), |h| h.turn));
                    let next = s.row.items.get(i + 1).filter(|n| n.start == c.end());
                    let after = next.and_then(|n| n.heard.as_ref()).map_or((0, 0), |h| h.turn);
                    let time = self.time(l, c, hands);
                    let mut with = vec![("id", format!("clipitem-{}", s.ids[i][n]))];
                    if self.premiere {
                        with.push(("premiereChannelType", if h.channels.len() > 1 { "stereo" } else { "mono" }.into()));
                    }
                    x.node("clipitem", &with, |x| {
                        self.head(x, c, &time, (h.turn, after));
                        match &c.what {
                            What::File(f) => self.file(x, *f, l.fps),
                            What::Line(n) => self.line(x, *n),
                            _ => {}
                        }
                        x.node("sourcetrack", &[], |x| {
                            x.leaf("mediatype", "audio");
                            x.leaf("trackindex", channel);
                        });
                        self.speed(x, c, &time, true);
                        if h.level.len() > 1 || h.level[0].1 != [1.0] {
                            effect(x, ("Audio Levels", "audiolevels", "audiolevels"), true, |x| {
                                let gain = h.level.iter().map(|(k, [v])| (*k, v.min(3.98109)));
                                self.value(x, ("level", "Level", 0.0, 3.98109), gain, &time);
                            });
                        }
                        let own = seen.iter().enumerate().find(|(t, _)| l.video.get(*t).is_some_and(|r| std::ptr::eq(r, s.row)));
                        if let Some((t, ids)) = own.filter(|_| c.look.is_some()) {
                            self.links(x, (t, i, ids[i]), Some((s, i)));
                        }
                    });
                }
                x.leaf("enabled", yes(s.on));
                x.leaf("locked", yes(s.row.lock));
                if s.wide > 1 {
                    x.leaf("outputchannelindex", n % 2 + 1);
                }
            });
        }
    }

    /// How a clip counts. Premiere counts in frames of the timeline and has the exact place in ticks. Resolve goes by the rate of
    /// the file, whatever stands there.
    fn time(&self, l: &Cut, c: &Item, hands: (i64, i64)) -> Time {
        let (file, secs) = match &c.what {
            What::File(f) => (Some(&self.cuts.files[*f]), self.cuts.files[*f].secs()),
            What::Line(n) => (None, self.cuts.lines[*n].fps.secs(self.cuts.lines[*n].len)),
            _ => (None, 0.0),
        };
        let rate = file.filter(|f| !self.premiere && f.video && !f.still).map_or(l.fps, |f| f.rate);
        let all = hands.0 + c.len + hands.1;
        let long = l.fps.secs(all);
        let count = |secs: f64| (secs * rate.f64()).round() as i64;
        let new = |speed: f64, ends: (f64, f64), all: i64| {
            let from = count(ends.0 / speed).max(0);
            Time { rate, speed, from, to: from + count(long), all: all.max(from + count(long)), ends, lead: hands.0, line: l.fps }
        };
        if file.is_none_or(|f| f.still) && !matches!(c.what, What::Line(_)) {
            return new(1.0, (0.0, long), 0);
        }
        if c.speed == 0.0 {
            // neither has a way to say that a picture stands still, so it is so slow that the next one never comes
            let of = match &c.what {
                What::Line(n) => self.cuts.lines[*n].fps,
                _ => file.map_or(l.fps, |f| f.rate),
            };
            let speed = (0.5 * of.secs(1) / long).max(SLOWEST);
            let from = (c.at - speed * long / 2.0).max(0.0);
            return new(speed, (from, from + speed * long), count(secs / speed));
        }
        let speed = c.speed.abs();
        let ends = [-hands.0, c.len + hands.1].map(|k| c.source(k, l.fps));
        // backwards the file is counted from its end
        let ends = if c.speed < 0.0 { ends.map(|s| secs - s) } else { ends };
        new(speed, (ends[0], ends[1]), count(secs / speed))
    }

    fn head(&self, x: &mut Xml, c: &Item, t: &Time, (into, out): ((i64, i64), (i64, i64))) {
        x.leaf("name", &c.name);
        x.leaf("enabled", yes(!c.off && c.what != What::Nothing));
        x.leaf("duration", t.all);
        rate(x, t.rate);
        // -1: where the crossfade beside it begins or ends
        x.leaf("start", if into == (0, 0) { c.start } else { -1 });
        x.leaf("end", if out == (0, 0) { c.end() } else { -1 });
        x.leaf("in", t.from);
        x.leaf("out", t.to);
        if self.premiere && !matches!(c.what, What::Text(_) | What::Nothing) {
            x.leaf("pproTicksIn", (t.ends.0 * TICKS).round() as i64);
            x.leaf("pproTicksOut", (t.ends.1 * TICKS).round() as i64);
        }
    }

    fn file(&mut self, x: &mut Xml, n: usize, line: Fps) {
        let id = [("id", format!("file-{}", n + 1))];
        if !self.files.insert(n) {
            return x.empty("file", &id);
        }
        let f = &self.cuts.files[n];
        // a sound has no pictures to count
        let fps = if f.video && !f.still { f.rate } else { line };
        let count = |n: i64| (f.rate.secs(n) * fps.f64()).round() as i64;
        x.node("file", &id, |x| {
            x.leaf("name", &f.name);
            x.leaf("pathurl", address(&f.path, "localhost"));
            rate(x, fps);
            x.leaf("duration", if f.still { self.stills[n] } else { count(f.len) });
            code(x, fps, count(f.begins), f.drops, self.premiere);
            x.node("media", &[], |x| {
                if f.video {
                    x.node("video", &[], |x| picture(x, fps, f.size));
                }
                for n in &f.channels {
                    x.node("audio", &[], |x| {
                        samples(x);
                        x.leaf("channelcount", n);
                    });
                }
            });
        });
    }

    fn speed(&self, x: &mut Xml, c: &Item, t: &Time, sound: bool) {
        let steady = c.curve.is_empty();
        if t.speed == 1.0 && c.speed >= 0.0 && steady {
            return;
        }
        let bent = !steady && goes_on(&c.curve);
        let frames = |secs: f64| secs * t.rate.f64();
        let back = c.speed < 0.0;
        effect(x, ("Time Remap", "timeremap", "motion"), sound, |x| {
            let plain = |x: &mut Xml, id: &str, v: &str| {
                self.parameter(x, |x| {
                    x.leaf("parameterid", id);
                    x.leaf("name", id);
                    x.leaf("value", v);
                });
            };
            plain(x, "variablespeed", if bent { "1" } else { "0" });
            plain(x, "speed", &short(t.speed * 100.0));
            plain(x, "reverse", yes(back));
            plain(x, "frameblending", "FALSE");
            // which frame of the file is seen when
            let end = frames(t.all as f64 / t.rate.f64() * t.speed);
            let way = |s: f64| if back { end - frames(s) } else { frames(s) };
            let mut keys = vec![(0, way(0.0)), (t.from, way(t.ends.0))];
            if bent {
                keys.extend(c.curve.iter().map(|(k, s)| (t.when(*k), frames(*s))));
            }
            keys.extend([(t.to, way(t.ends.1)), (t.all, way(t.all as f64 / t.rate.f64() * t.speed))]);
            keys.dedup_by_key(|k| k.0);
            self.parameter(x, |x| {
                x.leaf("parameterid", "graphdict");
                x.leaf("name", "graphdict");
                x.leaf("valuemin", 0);
                x.leaf("valuemax", short(end));
                x.leaf("value", 0);
                for (when, v) in keys {
                    x.node("keyframe", &[], |x| {
                        x.leaf("when", when);
                        x.leaf("value", short(v));
                    });
                }
            });
        });
    }

    fn parameter(&self, x: &mut Xml, inside: impl FnOnce(&mut Xml)) {
        let by = [("authoringApp", "PremierePro".to_string())];
        x.node("parameter", if self.premiere { &by } else { &[] }, inside);
    }

    /// one number, with keys when it moves
    fn value(&self, x: &mut Xml, (id, name, min, max): (&str, &str, f64, f64), all: impl Iterator<Item = (i64, f32)> + Clone, t: &Time) {
        self.parameter(x, |x| {
            x.leaf("parameterid", id);
            x.leaf("name", name);
            x.leaf("valuemin", short(min));
            x.leaf("valuemax", short(max));
            let show = |v: f32| short(v as f64);
            all.clone().take(1).for_each(|v| x.leaf("value", show(v.1)));
            for (k, v) in all.clone().filter(|_| all.clone().nth(1).is_some()) {
                x.node("keyframe", &[], |x| {
                    x.leaf("when", t.when(k));
                    x.leaf("value", show(v));
                });
            }
        });
    }

    fn moves(&self, x: &mut Xml, l: &Cut, c: &Item, look: &Look, t: &Time) {
        // places are parts of the size that the clip itself has
        let own = match &c.what {
            What::File(f) => self.cuts.files[*f].size,
            What::Line(n) => self.cuts.lines[*n].size,
            _ => l.size,
        };
        let text = matches!(c.what, What::Text(_));
        // the size and place of letters are in the text, unless they move
        let by = if text { look.size[0].1[1].abs().max(1e-6) } else { 1.0 };
        let place = if text && look.place.len() == 1 { vec![(0, [0.0; 2])] } else { look.place.clone() };
        let size: Vec<(i64, f32)> = look.size.iter().map(|(k, [_, y])| (*k, y.abs() / by * 100.0)).collect();
        let plain = place.len() + size.len() + look.turn.len() == 3 && place[0].1 == [0.0; 2] && look.turn[0].1 == [0.0];
        if !plain || (size[0].1 - 100.0).abs() > 0.01 {
            effect(x, ("Basic Motion", "basic", "motion"), false, |x| {
                self.value(x, ("scale", "Scale", 0.0, 1000.0), size.iter().copied(), t);
                self.value(x, ("rotation", "Rotation", -8640.0, 8640.0), look.turn.iter().map(|(k, [v])| (*k, *v)), t);
                self.parameter(x, |x| {
                    let at = |x: &mut Xml, v: [f32; 2]| {
                        x.node("value", &[], |x| {
                            x.leaf("horiz", short((v[0] / own.0 as f32) as f64));
                            x.leaf("vert", short((v[1] / own.1 as f32) as f64));
                        });
                    };
                    x.leaf("parameterid", "center");
                    x.leaf("name", "Center");
                    at(x, place[0].1);
                    for (k, v) in place.iter().filter(|_| place.len() > 1) {
                        x.node("keyframe", &[], |x| {
                            x.leaf("when", t.when(*k));
                            at(x, *v);
                        });
                    }
                });
            });
        }
        if look.crop.len() > 1 || look.crop[0].1 != [0.0; 4] {
            effect(x, ("Crop", "crop", "motion"), false, |x| {
                for (n, side) in ["left", "top", "right", "bottom"].into_iter().enumerate() {
                    self.value(x, (side, side, 0.0, 100.0), look.crop.iter().map(|(k, v)| (*k, v[n] * 100.0)), t);
                }
            });
        }
        if look.alpha.len() > 1 || look.alpha[0].1 != [1.0] {
            effect(x, ("Opacity", "opacity", "motion"), false, |x| {
                self.value(x, ("opacity", "opacity", 0.0, 100.0), look.alpha.iter().map(|(k, [v])| (*k, v * 100.0)), t);
            });
        }
    }

    fn fade(&self, x: &mut Xml, l: &Cut, c: &Item, (before, after): (i64, i64), sound: bool) {
        x.node("transitionitem", &[], |x| {
            x.leaf("start", c.start - before);
            x.leaf("end", c.start + after);
            x.leaf(
                "alignment",
                if before == 0 {
                    "start"
                } else if after == 0 {
                    "end"
                } else {
                    "center"
                },
            );
            if self.premiere {
                x.leaf("cutPointTicks", (l.fps.secs(c.start) * TICKS).round() as i64);
            }
            rate(x, l.fps);
            let (name, id) = if sound { ("Cross Fade (+3dB)", "KGAudioTransCrossFade3dB") } else { ("Cross Dissolve", "Cross Dissolve") };
            x.node("effect", &[], |x| {
                x.leaf("name", name);
                x.leaf("effectid", id);
                if !sound {
                    x.leaf("effectcategory", "Dissolve");
                }
                x.leaf("effecttype", "transition");
                x.leaf("mediatype", if sound { "audio" } else { "video" });
                x.leaf("wipecode", 0);
                x.leaf("wipeaccuracy", 100);
                x.leaf("startratio", 0);
                x.leaf("endratio", 1);
                x.leaf("reverse", "FALSE");
            });
        });
    }

    /// The picture and the sounds of one clip stay together.
    fn links(&self, x: &mut Xml, (track, i, id): (usize, usize, usize), own: Option<(&Strip, usize)>) {
        let Some((s, at)) = own.filter(|(s, i)| !s.ids[*i].is_empty()) else { return };
        let link = |x: &mut Xml, id: usize, kind: &str, track: usize, pair: bool| {
            x.node("link", &[], |x| {
                x.leaf("linkclipref", format!("clipitem-{id}"));
                x.leaf("mediatype", kind);
                x.leaf("trackindex", track + 1);
                x.leaf("clipindex", i + 1);
                if pair {
                    x.leaf("groupindex", 1);
                }
            });
        };
        link(x, id, "video", track, false);
        for (n, id) in s.ids[at].iter().enumerate() {
            link(x, *id, "audio", s.above + n, s.ids[at].len() > 1);
        }
    }

    fn marks(&self, x: &mut Xml, l: &Cut, c: &Item, t: &Time) {
        for m in &c.marks {
            // they count the pictures of the file, not those of the clip
            let drawn = matches!(c.what, What::Text(_) | What::Nothing);
            let at = if drawn { t.when(m.t) } else { (c.source(m.t, l.fps) * t.rate.f64()).round() as i64 };
            self.mark(x, m, at, (l.fps.secs(m.len) * t.speed * t.rate.f64()).round() as i64);
        }
    }

    fn mark(&self, x: &mut Xml, m: &Marker, at: i64, len: i64) {
        x.node("marker", &[], |x| {
            x.leaf("comment", &m.note);
            x.leaf("name", &m.name);
            x.leaf("in", at);
            x.leaf("out", if len > 0 { at + len } else { -1 });
            if self.premiere {
                let [r, g, b] = m.color.map(u32::from);
                x.leaf("pproColor", 0xff00_0000 | b << 16 | g << 8 | r);
            }
        });
    }
}

/// never back and never standing, the only curves these programs take
pub(super) fn goes_on(curve: &[(i64, f64)]) -> bool {
    curve.windows(2).all(|w| w[1].1 > w[0].1)
}

fn picture(x: &mut Xml, fps: Fps, (w, h): (u32, u32)) {
    x.node("samplecharacteristics", &[], |x| {
        rate(x, fps);
        x.leaf("width", w);
        x.leaf("height", h);
        x.leaf("anamorphic", "FALSE");
        x.leaf("pixelaspectratio", "square");
        x.leaf("fielddominance", "none");
    });
}

fn samples(x: &mut Xml) {
    x.node("samplecharacteristics", &[], |x| {
        x.leaf("depth", 16);
        x.leaf("samplerate", SR);
    });
}

fn effect(x: &mut Xml, (name, id, kind): (&str, &str, &str), sound: bool, inside: impl FnOnce(&mut Xml)) {
    x.node("filter", &[], |x| {
        x.node("effect", &[], |x| {
            x.leaf("name", name);
            x.leaf("effectid", id);
            x.leaf("effectcategory", kind);
            x.leaf("effecttype", kind);
            x.leaf("mediatype", if sound { "audio" } else { "video" });
            inside(x);
        });
    });
}

/// the text generator of Final Cut Pro 7
// stays English
fn letters(x: &mut Xml, l: &Cut, s: &TextStyle, look: &Look) {
    let parameter = |x: &mut Xml, id: &str, name: &str, v: &str| {
        x.node("parameter", &[], |x| {
            x.leaf("parameterid", id);
            x.leaf("name", name);
            x.leaf("value", v);
        });
    };
    x.node("effect", &[], |x| {
        x.leaf("name", "Text");
        x.leaf("effectid", "Text");
        x.leaf("effectcategory", "Text");
        x.leaf("effecttype", "generator");
        x.leaf("mediatype", "video");
        parameter(x, "str", "Text", &s.text);
        parameter(x, "fontname", "Font", if s.font.is_empty() { "Arial" } else { &s.font });
        let size = s.size as f64 * l.size.1 as f64 / 1080.0 * look.size[0].1[1].abs() as f64;
        parameter(x, "fontsize", "Size", &short(size.clamp(1.0, 1000.0).round()));
        parameter(x, "fontstyle", "Style", ["1", "2", "3", "4"][s.bold as usize + 2 * s.italic as usize]);
        parameter(x, "fontalign", "Alignment", ["1", "2", "3"][(s.align.clamp(-1, 1) + 1) as usize]);
        x.node("parameter", &[], |x| {
            x.leaf("parameterid", "fontcolor");
            x.leaf("name", "Font Color");
            x.node("value", &[], |x| {
                for (name, v) in ["red", "green", "blue", "alpha"].into_iter().zip(s.color) {
                    x.leaf(name, v);
                }
            });
        });
        x.node("parameter", &[], |x| {
            x.leaf("parameterid", "origin");
            x.leaf("name", "Origin");
            let at = if look.place.len() == 1 { look.place[0].1 } else { [0.0; 2] };
            x.node("value", &[], |x| {
                x.leaf("horiz", short((at[0] / l.size.0 as f32) as f64));
                x.leaf("vert", short((at[1] / l.size.1 as f32) as f64));
            });
        });
    });
}
