//! From the JSON of a Lottie to what is drawn, after the specification at lottie.github.io. What we do not know is left out and named.
use super::value::*;
use crate::model::{MOST_PIXELS, from_base64};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::io::Cursor;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};

/// of all its pictures together
const MOST_DOTS: usize = 1 << 25;

// how what can not be drawn is called
const TEXT: &str = "Texts";
const SOUND: &str = "Sound";
const DEEP: &str = "3D";
const EFFECTS: &str = "Effects";
const FORMULAS: &str = "Expressions";
const PICTURES: &str = "Images";
const GROWN: &str = "Grown masks";
const BLENDS: &str = "Some blend modes";
const CUT: &str = "Shapes cut out of each other";
const BENT: &str = "Bent outlines";

pub struct Lottie {
    pub w: f32,
    pub h: f32,
    pub fps: f32,
    /// its first frame, and how many there are
    pub from: f32,
    pub frames: f32,
    pub layers: Vec<Layer>,
    pub assets: Vec<Asset>,
    /// what is in it and is not drawn, in English
    pub lacks: BTreeSet<&'static str>,
}

pub enum Asset {
    Layers(Vec<Layer>),
    Picture(Picture),
    Nothing,
}

/// Each `sizes` is half as large as the one before. Colours are multiplied with their alpha.
pub struct Picture {
    pub size: P,
    pub sizes: Vec<(usize, usize, Vec<u8>)>,
}

pub struct Move {
    pub anchor: Anim,
    pub place: Anim,
    pub scale: Anim,
    pub turn: Anim,
    pub slant: Anim,
    pub slant_way: Anim,
    pub opacity: Anim,
}

pub enum What {
    Nothing,
    Layers { asset: usize, size: P, time: Option<Anim> },
    Solid(P, [f32; 4]),
    Picture(usize),
    Shapes(Vec<Item>),
}

pub struct Layer {
    pub what: What,
    pub parent: Option<usize>,
    pub from: f32,
    pub to: f32,
    pub start: f32,
    pub stretch: f32,
    pub pose: Move,
    /// turns with the way it goes
    pub follows: bool,
    /// the layer that cuts it, and how: 1 its shape, 2 around its shape, 3 its brightness, 4 its darkness
    pub matte: Option<(usize, u8)>,
    pub hidden: bool,
    pub masks: Vec<Mask>,
    pub blend: u8,
}

pub struct Mask {
    pub line: Anim,
    pub opacity: Anim,
    /// a, s, i, l, d or f as in the file
    pub mode: u8,
    pub inverted: bool,
}

pub enum Item {
    Group(Vec<Item>, Move),
    /// the switch says that it goes around the other way
    Path(Anim, bool),
    Rect([Anim; 3], bool),
    Ellipse([Anim; 2], bool),
    Star(Box<Star>, bool),
    Paint(Paint),
    Trim {
        from: Anim,
        to: Anim,
        by: Anim,
        together: bool,
    },
    Round(Anim),
    Repeat {
        copies: Anim,
        begin: Anim,
        above: bool,
        pose: Move,
        opacity: [Anim; 2],
    },
}

pub struct Star {
    pub place: Anim,
    pub points: Anim,
    pub turn: Anim,
    /// far out and near, then how round both are
    pub radius: [Anim; 2],
    pub round: [Anim; 2],
    pub star: bool,
}

pub struct Paint {
    pub colour: Colour,
    pub opacity: Anim,
    pub how: How,
}
pub enum How {
    Fill { even_odd: bool },
    Pen { width: Anim, cap: Cap, corner: Corner, dash: Vec<Anim>, begin: Option<Anim> },
}
pub enum Colour {
    One(Anim),
    Many { stops: Anim, count: usize, from: Anim, to: Anim, focus: Option<[Anim; 2]> },
}

/// numbers beyond that only come from somebody who wants to break something
const MOST: f64 = 1e7;

fn num(v: &Value) -> Option<f32> {
    v.as_f64().or(v.as_bool().map(|b| b as u8 as f64)).map(|v| v.clamp(-MOST, MOST) as f32)
}
fn nums(v: &Value) -> Vec<f32> {
    v.as_array().map_or_else(|| num(v).into_iter().collect(), |a| a.iter().filter_map(num).collect())
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], |a| a)
}
fn yes(v: &Value) -> bool {
    num(v).is_some_and(|v| v != 0.0)
}
fn whole(v: &Value) -> u8 {
    num(v).unwrap_or(0.0) as u8
}

/// First whether it is closed, then six numbers for each point: its place and its two handles as places.
fn outline(v: &Value) -> Vec<f32> {
    let v = if v.is_array() { &v[0] } else { v };
    let two = |v: &Value| [num(&v[0]).unwrap_or(0.0), num(&v[1]).unwrap_or(0.0)];
    let points = list(&v["v"]).iter().enumerate().flat_map(|(i, p)| {
        let ([x, y], [a, b], [c, d]) = (two(p), two(&v["i"][i]), two(&v["o"][i]));
        [x, y, x + a, y + b, x + c, y + d]
    });
    std::iter::once(yes(&v["c"]) as u8 as f32).chain(points).collect()
}

impl Line {
    pub(super) fn of(v: &[f32], backwards: bool) -> Line {
        let points = v.get(1..).unwrap_or(&[]).chunks_exact(6).map(|p| [[p[0], p[1]], [p[2], p[3]], [p[4], p[5]]]).collect();
        let mut line = Line { points, closed: v.first().is_some_and(|c| *c > 0.5) };
        if backwards {
            line.turn_around();
        }
        line
    }
}

struct Reader<'a> {
    ids: HashMap<&'a str, usize>,
    slots: &'a Value,
    lacks: BTreeSet<&'static str>,
}

/// `file` gives a picture that lies beside it, by its name.
pub fn read(j: &Value, file: &dyn Fn(&str) -> Option<Vec<u8>>) -> Option<Lottie> {
    let side = |k: &str| num(&j[k]).filter(|v| (1.0..=MOST_PIXELS as f32).contains(v));
    let (w, h, fps) = (side("w")?, side("h")?, num(&j["fr"]).filter(|v| (0.01..=1000.0).contains(v))?);
    let (from, to) = (num(&j["ip"]).unwrap_or(0.0), num(&j["op"])?);
    if !j["layers"].is_array() || to <= from {
        return None;
    }
    let all = list(&j["assets"]);
    let ids = all.iter().enumerate().filter_map(|(i, a)| Some((a["id"].as_str()?, i))).collect();
    let mut r = Reader { ids, slots: &j["slots"], lacks: BTreeSet::new() };
    let mut room = MOST_DOTS;
    let mut assets = vec![];
    for a in all {
        assets.push(if a["layers"].is_array() {
            Asset::Layers(r.layers(&a["layers"]))
        } else if let Some(p) = a["p"].as_str().filter(|_| a["w"].is_number()) {
            let picture = bytes_of(p, a["u"].as_str().unwrap_or(""), file).and_then(|b| picture(&b, &mut room));
            match picture {
                Some(sizes) => {
                    let (w, h) = (sizes[0].0 as f32, sizes[0].1 as f32);
                    let size = [num(&a["w"]).filter(|v| *v > 0.0).unwrap_or(w), num(&a["h"]).filter(|v| *v > 0.0).unwrap_or(h)];
                    Asset::Picture(Picture { size, sizes })
                }
                None => {
                    r.lacks.insert(PICTURES);
                    Asset::Nothing
                }
            }
        } else {
            Asset::Nothing
        });
    }
    let layers = r.layers(&j["layers"]);
    Some(Lottie { w, h, fps, from, frames: to - from, layers, assets, lacks: r.lacks })
}

fn bytes_of(p: &str, folder: &str, file: &dyn Fn(&str) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
    if !p.starts_with("data:") {
        return file(&format!("{folder}{p}"));
    }
    let text = p.split_once("base64,")?.1.trim_end_matches('=');
    let filled = format!("{text}{}", &"AAA"[..(4 - text.len() % 4) % 4]);
    let mut bytes = from_base64(&filled)?;
    bytes.truncate(text.len() * 3 / 4);
    Some(bytes)
}

fn picture(bytes: &[u8], room: &mut usize) -> Option<Vec<(usize, usize, Vec<u8>)>> {
    let (w, h, mut data) = if bytes.starts_with(&[0xff, 0xd8]) {
        let o = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
        let mut d = JpegDecoder::new_with_options(ZCursor::new(bytes), o);
        d.decode_headers().ok()?;
        let (w, h) = d.dimensions()?;
        (w * h <= *room).then_some(())?;
        (w, h, d.decode().ok()?)
    } else {
        let mut r = image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
        let mut limits = image::Limits::default();
        // up to 16 bits for each of four colours
        limits.max_alloc = Some(*room as u64 * 8);
        r.limits(limits);
        let p = r.decode().ok()?.into_rgba8();
        (p.width() as usize, p.height() as usize, p.into_raw())
    };
    if w * h == 0 || data.len() != w * h * 4 {
        return None;
    }
    *room = room.checked_sub(w * h)?;
    for p in data.chunks_exact_mut(4) {
        let a = p[3] as u32;
        p[..3].iter_mut().for_each(|v| *v = ((*v as u32 * a + 127) / 255) as u8);
    }
    let mut sizes = vec![(w, h, data)];
    while let Some((w, h, data)) = sizes.last().filter(|s| s.0 > 1 && s.1 > 1) {
        let (half, low) = (w / 2, h / 2);
        let mut out = Vec::with_capacity(half * low * 4);
        for at in (0..low).flat_map(|y| (0..half).map(move |x| (2 * y * w + 2 * x) * 4)) {
            out.extend(
                (at..at + 4)
                    .map(|i| ((data[i] as u32 + data[i + 4] as u32 + data[i + w * 4] as u32 + data[i + w * 4 + 4] as u32 + 2) / 4) as u8),
            );
        }
        sizes.push((half, low, out));
    }
    Some(sizes)
}

impl Reader<'_> {
    fn anim(&mut self, v: &Value) -> Anim {
        self.keys(v, nums)
    }

    fn keys(&mut self, v: &Value, value: fn(&Value) -> Vec<f32>) -> Anim {
        if v["x"].is_string() {
            self.lacks.insert(FORMULAS);
        }
        if v["s"] == true && v["x"].is_object() {
            return Anim::Apart(Box::new([self.anim(&v["x"]), self.anim(&v["y"])]));
        }
        let slots = self.slots;
        let slot = v["sid"].as_str().map(|s| &slots[s]["p"]).filter(|s| s["k"] != Value::Null);
        let k = match slot.unwrap_or(v) {
            v if v.is_object() && v.get("k").is_some() => &v["k"],
            v => v,
        };
        let mut all: Vec<&Value> = list(k).iter().filter(|k| k["t"].is_number()).collect();
        if all.is_empty() {
            return Anim::Still(value(k));
        }
        let time = |k: &Value| num(&k["t"]).unwrap_or(0.0);
        all.sort_by(|a, b| time(a).total_cmp(&time(b)));
        let mut keys: Vec<Key> = vec![];
        for (i, &k) in all.iter().enumerate() {
            let own = |k: &Value, name: &str| k.get(name).map(value).filter(|v| !v.is_empty());
            // the files of older versions say where each way ends, and the last key only when that is
            let from = own(k, "s").or_else(|| Some(keys.last()?.to.clone())).unwrap_or_default();
            let to = all.get(i + 1).and_then(|n| own(n, "s")).or_else(|| own(k, "e")).unwrap_or_else(|| from.clone());
            let ease = (!yes(&k["h"])).then(|| {
                let [a, b, c, d] = [&k["o"]["x"], &k["o"]["y"], &k["i"]["x"], &k["i"]["y"]].map(nums);
                let get = |v: &[f32], i: usize, or: f32| v.get(i).or(v.last()).copied().unwrap_or(or);
                let n = a.len().max(b.len()).max(c.len()).max(d.len()).max(1);
                (0..n).map(|i| [get(&a, i, 0.0), get(&b, i, 0.0), get(&c, i, 1.0), get(&d, i, 1.0)]).collect()
            });
            let handles = [nums(&k["to"]), nums(&k["ti"])];
            let bent = handles.iter().all(|h| h.len() > 1) && handles.iter().flatten().any(|v| *v != 0.0);
            keys.push(Key { t: time(k), from, to, ease, way: bent.then(|| handles.map(|h| [h[0], h[1]])) });
        }
        Anim::Keys(keys)
    }

    fn pose(&mut self, v: &Value) -> Move {
        let turn = if v["r"].is_null() { &v["rz"] } else { &v["r"] };
        let deep = |v: &Value| !v.is_null() && v["k"] != 0;
        if deep(&v["rx"]) || deep(&v["ry"]) {
            self.lacks.insert(DEEP);
        }
        Move {
            anchor: self.anim(&v["a"]),
            place: self.anim(&v["p"]),
            scale: self.anim(&v["s"]),
            turn: self.anim(turn),
            slant: self.anim(&v["sk"]),
            slant_way: self.anim(&v["sa"]),
            opacity: self.anim(&v["o"]),
        }
    }

    fn layers(&mut self, v: &Value) -> Vec<Layer> {
        let all = list(v);
        let numbers: HashMap<u32, usize> = all.iter().enumerate().filter_map(|(i, l)| Some((num(&l["ind"])?.to_bits(), i))).collect();
        let find = |v: &Value| num(v).and_then(|n| numbers.get(&n.to_bits()).copied());
        let mut out = vec![];
        for (i, l) in all.iter().enumerate() {
            let hidden = yes(&l["hd"]);
            let asset = l["refId"].as_str().and_then(|id| self.ids.get(id).copied());
            let size = |a: &str, b: &str| [num(&l[a]).unwrap_or(0.0), num(&l[b]).unwrap_or(0.0)];
            let mut lacks = |what| {
                if !hidden {
                    self.lacks.insert(what);
                }
                What::Nothing
            };
            let what = match (l["ty"].as_u64(), asset) {
                (Some(0), Some(asset)) => {
                    let time = l.get("tm").map(|v| self.anim(v));
                    What::Layers { asset, size: size("w", "h"), time }
                }
                (Some(1), _) => What::Solid(size("sw", "sh"), hex(l["sc"].as_str().unwrap_or(""))),
                (Some(2), Some(asset)) => What::Picture(asset),
                (Some(4), _) => What::Shapes(self.items(&l["shapes"])),
                (Some(5), _) => lacks(TEXT),
                (Some(6), _) => lacks(SOUND),
                (Some(13), _) => lacks(DEEP),
                _ => What::Nothing,
            };
            if !hidden && matches!(whole(&l["bm"]), 12..=15 | 17..) {
                self.lacks.insert(BLENDS);
            }
            // the others are only sliders for expressions
            let effect = |e: &Value| (20..40).contains(&whole(&e["ty"])) && e["en"] != 0;
            if !hidden && (list(&l["ef"]).iter().any(effect) || !list(&l["sy"]).is_empty()) {
                self.lacks.insert(EFFECTS);
            }
            let matte = Some(whole(&l["tt"])).filter(|m| (1..=4).contains(m));
            let masks = list(&l["masksProperties"]).iter().filter_map(|m| {
                let mode = m["mode"].as_str()?.bytes().next().filter(|m| *m != b'n')?;
                let grown = &m["x"]["k"];
                if !grown.is_null() && *grown != 0 {
                    self.lacks.insert(GROWN);
                }
                Some(Mask { line: self.keys(&m["pt"], outline), opacity: self.anim(&m["o"]), mode, inverted: yes(&m["inv"]) })
            });
            out.push(Layer {
                what,
                parent: find(&l["parent"]).filter(|p| *p != i),
                from: num(&l["ip"]).unwrap_or(f32::MIN),
                to: num(&l["op"]).unwrap_or(f32::MAX),
                start: num(&l["st"]).unwrap_or(0.0),
                stretch: num(&l["sr"]).filter(|s| *s != 0.0).unwrap_or(1.0),
                masks: masks.collect(),
                pose: self.pose(&l["ks"]),
                follows: yes(&l["ao"]),
                matte: matte.and_then(|m| Some((find(&l["tp"]).or(i.checked_sub(1))?, m))),
                hidden: hidden || yes(&l["td"]),
                blend: whole(&l["bm"]),
            });
        }
        out
    }

    fn items(&mut self, v: &Value) -> Vec<Item> {
        list(v).iter().filter(|i| !yes(&i["hd"])).filter_map(|i| self.item(i)).collect()
    }

    fn item(&mut self, v: &Value) -> Option<Item> {
        let back = v["d"] == 3;
        Some(match v["ty"].as_str()? {
            "gr" => {
                let pose = list(&v["it"]).iter().find(|i| i["ty"] == "tr");
                Item::Group(self.items(&v["it"]), self.pose(pose.unwrap_or(&Value::Null)))
            }
            "sh" => Item::Path(self.keys(&v["ks"], outline), back),
            "rc" => Item::Rect([&v["p"], &v["s"], &v["r"]].map(|v| self.anim(v)), back),
            "el" => Item::Ellipse([&v["p"], &v["s"]].map(|v| self.anim(v)), back),
            "sr" => {
                let star = Star {
                    place: self.anim(&v["p"]),
                    points: self.anim(&v["pt"]),
                    turn: self.anim(&v["r"]),
                    radius: [&v["or"], &v["ir"]].map(|v| self.anim(v)),
                    round: [&v["os"], &v["is"]].map(|v| self.anim(v)),
                    star: v["sy"] != 2,
                };
                Item::Star(Box::new(star), back)
            }
            "fl" | "gf" => {
                let how = How::Fill { even_odd: v["r"] == 2 };
                Item::Paint(Paint { colour: self.colour(v), opacity: self.anim(&v["o"]), how })
            }
            "st" | "gs" => {
                let cap = [Cap::Flat, Cap::Round, Cap::Square][(whole(&v["lc"]).clamp(1, 3) - 1) as usize];
                let corner = match whole(&v["lj"]) {
                    2 => Corner::Round,
                    3 => Corner::Cut,
                    _ => Corner::Sharp(num(&v["ml"]).unwrap_or(4.0)),
                };
                let (begin, dash): (Vec<_>, Vec<_>) = list(&v["d"]).iter().take(64).partition(|d| d["n"] == "o");
                let how = How::Pen {
                    width: self.anim(&v["w"]),
                    cap,
                    corner,
                    dash: dash.into_iter().map(|d| self.anim(&d["v"])).collect(),
                    begin: begin.first().map(|d| self.anim(&d["v"])),
                };
                Item::Paint(Paint { colour: self.colour(v), opacity: self.anim(&v["o"]), how })
            }
            "tm" => {
                let [from, to, by] = [&v["s"], &v["e"], &v["o"]].map(|v| self.anim(v));
                Item::Trim { from, to, by, together: v["m"] == 2 }
            }
            "rd" => Item::Round(self.anim(&v["r"])),
            "rp" => Item::Repeat {
                copies: self.anim(&v["c"]),
                begin: self.anim(&v["o"]),
                above: v["m"] != 2,
                pose: self.pose(&v["tr"]),
                opacity: [&v["tr"]["so"], &v["tr"]["eo"]].map(|v| self.anim(v)),
            },
            // putting shapes together is what drawing them at once does
            "mm" if whole(&v["mm"]) > 2 => return self.lack(CUT),
            "pb" | "zz" | "tw" | "op" => return self.lack(BENT),
            _ => return None,
        })
    }

    fn colour(&mut self, v: &Value) -> Colour {
        let g = &v["g"];
        if g.is_null() {
            return Colour::One(self.anim(&v["c"]));
        }
        Colour::Many {
            stops: self.anim(&g["k"]),
            count: num(&g["p"]).unwrap_or(0.0).clamp(0.0, 1000.0) as usize,
            from: self.anim(&v["s"]),
            to: self.anim(&v["e"]),
            focus: (v["t"] == 2).then(|| [&v["h"], &v["a"]].map(|v| self.anim(v))),
        }
    }

    fn lack(&mut self, what: &'static str) -> Option<Item> {
        self.lacks.insert(what);
        None
    }
}

fn hex(text: &str) -> [f32; 4] {
    let v = u32::from_str_radix(text.trim_start_matches('#'), 16).unwrap_or(0);
    [(v >> 16 & 255) as f32 / 255.0, (v >> 8 & 255) as f32 / 255.0, (v & 255) as f32 / 255.0, 1.0]
}
