//! Finds the thing somebody clicks on, and again in every picture after it: EdgeTAM by Meta (Apache-2.0, code and weights), a small
//! descendant of SAM 2. Only its sums are here, written after the paper and the code of its authors, with the folds of `people::net`.
//! A picture is seen as 1024 x 1024, whatever its shape is, and a mask has 256 x 256 places.
use crate::media::people::net::{Crew, Fold, Map, Then};
use std::collections::{HashMap, VecDeque};
use std::f32::consts::TAU;

/// what the network looks at, and how large its masks are
pub const SIDE: usize = 1024;
pub const MASK: usize = 256;
/// places of the deepest layer
const DEEP: usize = 64;
/// so many pictures before this one are remembered, and of so many the short version
const NEAR: usize = 6;
const SHORT: usize = 15;

pub struct Net {
    crew: Crew,
    folds: HashMap<String, Fold>,
    /// everything that is only added or multiplied
    plain: HashMap<String, Vec<f32>>,
    /// where the places of the deepest layer are, in the way of clicks and in that of the memory
    clicks: Map,
    waves: Map,
}

/// What was seen in a picture, before anybody clicks.
pub struct Sight {
    fine: Map,
    middle: Map,
    deep: Map,
}

/// A mask as numbers above and below zero, `MASK` x `MASK` of them, and how sure it is that the thing is there at all, over 0 for yes.
pub struct Found {
    pub mask: Vec<f32>,
    pub there: f32,
    short: Vec<f32>,
}

/// the picture of a thing in one frame, 512 tokens of 64 numbers
struct Moment {
    d: Vec<f32>,
}

/// What is remembered of a thing while it is followed. The first picture stays.
pub struct Memory {
    first: (Moment, Vec<f32>),
    near: VecDeque<Moment>,
    short: VecDeque<Vec<f32>>,
}

type Table = (Vec<usize>, Vec<f32>);

/// The tables of a file that PyTorch has written: a zip with a pickle, which is a list of steps for a machine. It is only read as
/// far as names, places and sizes stand in it. The file is known to the byte, `fetch` has looked at its sum.
fn tables(file: &[u8]) -> Option<HashMap<String, Table>> {
    let zip = crate::media::lottie::Zip(file);
    let list = zip.find(|n| n.ends_with("/data.pkl"))?.1;
    let number = |at: usize, n: usize| Some(list.get(at..at + n)?.iter().rev().fold(0usize, |v, b| v << 8 | *b as usize));
    let (mut at, mut out) = (2, HashMap::new());
    // since the last name of a table: where its numbers are, then whole numbers
    let (mut name, mut source, mut numbers) = (String::new(), None, vec![]);
    while at < list.len() {
        let code = list[at];
        at += 1;
        match code {
            // text
            b'X' => {
                let n = number(at, 4)?;
                let word = std::str::from_utf8(list.get(at + 4..at + 4 + n)?).ok()?;
                at += 4 + n;
                if word.bytes().all(|b| b.is_ascii_digit()) {
                    (source, numbers) = (Some(word), vec![]);
                } else if word.contains(['.', '_']) {
                    name = word.into();
                }
            }
            b'K' | b'M' | b'J' => {
                let n = [1, 2, 4][b"KMJ".iter().position(|c| *c == code)?];
                numbers.push(number(at, n)?);
                at += n;
            }
            // the end of a table: how many numbers, where it begins in them, its sides, its steps, and an empty list behind
            b'R' if source.is_some() && numbers.len() >= 2 => {
                let sides = numbers[2..2 + (numbers.len() - 2) / 2].to_vec();
                let end = format!("/data/{}", source.take()?);
                let bytes = zip.find(|n| n.ends_with(&end))?.1;
                let n: usize = sides.iter().product();
                let all = bytes.as_chunks::<4>().0.get(numbers[1]..numbers[1] + n);
                // the few that count something are longer and are not needed
                if let Some(all) = all.filter(|_| !name.ends_with("tracked")) {
                    out.insert(name.clone(), (sides, all.iter().map(|b| f32::from_le_bytes(*b)).collect()));
                }
            }
            b'q' | b'h' => at += 1,
            b'r' | b'j' => at += 4,
            // a kind of thing, two lines
            b'c' => {
                for _ in 0..2 {
                    at += list.get(at..)?.iter().position(|b| *b == b'\n')? + 1;
                }
            }
            _ => {}
        }
    }
    Some(out)
}

/// A fold and the scaling that was learned with it, as one.
fn scaled(all: &HashMap<String, Table>, name: &str) -> Option<Table> {
    let (sides, w) = all.get(&format!("{name}.c.weight"))?;
    let [by, add, mean, var] = ["weight", "bias", "running_mean", "running_var"].map(|k| all.get(&format!("{name}.bn.{k}")));
    let (by, add, mean, var) = (&by?.1, &add?.1, &mean?.1, &var?.1);
    let k: Vec<f32> = by.iter().zip(var).map(|(b, v)| b / (v + 1e-5).sqrt()).collect();
    let each = w.len() / k.len();
    let mut out: Vec<f32> = w.iter().enumerate().map(|(i, w)| w * k[i / each]).collect();
    out.extend((0..k.len()).map(|i| add[i] - mean[i] * k[i]));
    Some((sides.clone(), out))
}

impl Net {
    pub fn new(file: &[u8], threads: usize) -> Option<Net> {
        let all = tables(file)?;
        let (mut folds, mut plain) = (HashMap::new(), HashMap::new());
        let short =
            |name: &str| name.replace("image_encoder.trunk.body.", "").replace("image_encoder.", "").replace("sam_mask_decoder.", "");
        let mut put = |name: &str, sides: &[usize], w: &[f32], bias: &[f32]| {
            let k = sides.get(2).copied().unwrap_or(1);
            folds.insert(short(name), Fold::new([sides[0], sides[1], k, k], w, bias));
        };
        // 256 channels between these two are only there because they were learned apart
        let two = |a: &str, b: &str| -> Option<Table> {
            let of = |n: &str, k: &str| all.get(&format!("{n}.{k}")).map(|t| &t.1);
            let ((a, p), (b, q)) = ((of(a, "weight")?, of(a, "bias")?), (of(b, "weight")?, of(b, "bias")?));
            let (mid, out) = (p.len(), q.len());
            let from = a.len() / mid;
            let row = |o: usize| &b[o * mid..][..mid];
            let mut w = vec![0.0; out * from];
            for (o, m, i) in (0..out).flat_map(|o| (0..mid).flat_map(move |m| (0..from).map(move |i| (o, m, i)))) {
                w[o * from + i] += row(o)[m] * a[m * from + i];
            }
            w.extend((0..out).map(|o| q[o] + row(o).iter().zip(p).map(|(b, p)| b * p).sum::<f32>()));
            Some((vec![out, from, 1, 1], w))
        };
        for (name, lateral, own) in [("fine", 3, "conv_s0"), ("middle", 2, "conv_s1")] {
            let (sides, w) = two(&format!("image_encoder.neck.convs.{lateral}.conv"), &format!("sam_mask_decoder.{own}"))?;
            let n = sides[0] * sides[1];
            put(name, &sides, &w[..n], &w[n..]);
        }
        for (name, (sides, w)) in &all {
            if let Some(name) = name.strip_suffix(".c.weight") {
                if name.ends_with("token_mixer.conv1") {
                    continue;
                }
                let (sides, mut w) = scaled(&all, name)?;
                let n = sides.iter().product();
                if let Some(mixer) = name.strip_suffix(".conv").filter(|n| n.ends_with("token_mixer")) {
                    // three ways next to each other are one: 3 x 3, the place itself, and as it was
                    let (_, one) = scaled(&all, &format!("{mixer}.conv1"))?;
                    for c in 0..sides[0] {
                        w[c * 9 + 4] += one[c] + 1.0;
                        w[n + c] += one[sides[0] + c];
                    }
                    put(mixer, &sides, &w[..n], &w[n..]);
                } else {
                    put(name, &sides, &w[..n], &w[n..]);
                }
            } else if let Some(base) = name
                .strip_suffix(".weight")
                .filter(|n| sides.len() > 1 && !n.contains("embed") && !n.ends_with("token") && !n.ends_with("tokens"))
            {
                let bias = all.get(&format!("{base}.bias")).map_or(&[][..], |b| &b.1);
                match base.contains("output_upscaling") {
                    // each place becomes four, so that are four times as many channels which are laid out afterwards
                    true => {
                        let (from, out) = (sides[0], sides[1]);
                        let turned: Vec<f32> =
                            (0..4 * out).flat_map(|o| (0..from).map(move |i| w[(i * out + o % out) * 4 + o / out])).collect();
                        put(base, &[4 * out, from, 1, 1], &turned, &bias.repeat(4));
                    }
                    // kernels of 2 x 2 are only for masks that somebody hands in
                    false if sides.get(2) == Some(&2) || sides.get(2) == Some(&4) => {}
                    false => put(base, sides, w, bias),
                }
            } else if !name.contains(".bn.") {
                plain.insert(short(name), w.clone());
            }
        }
        let crew = Crew::new(threads.max(1));
        let spread = plain.get("sam_prompt_encoder.pe_layer.positional_encoding_gaussian_matrix").filter(|s| s.len() == 256)?;
        let mut clicks = Map::new(DEEP, DEEP, 256);
        for (i, p) in clicks.d.chunks_exact_mut(256).enumerate() {
            p.copy_from_slice(&spot(spread, [(i % DEEP) as f32 + 0.5, (i / DEEP) as f32 + 0.5].map(|v| v / DEEP as f32)));
        }
        let net = Net { crew, folds, plain, clicks, waves: waves(DEEP, 256) };
        if cfg!(test) && net.folds.len() != FOLDS {
            println!("{} folds", net.folds.len());
        }
        (net.folds.len() == FOLDS && net.plain.contains_key("spatial_perceiver.latents_2d")).then_some(net)
    }

    /// as on a processor from before 2013
    #[cfg(test)]
    pub fn slowly(&mut self) {
        self.crew.quick = false;
    }

    fn go(&self, name: &str, x: &Map, then: Then) -> Map {
        self.step(name, x, 1, then)
    }
    fn step(&self, name: &str, x: &Map, step: usize, then: Then) -> Map {
        self.folds[name].run(&self.crew, x, step, 1, then)
    }
    fn add(&self, x: &mut Map, y: &Map) {
        let n = x.w * x.c;
        self.crew.rows(x, |r, row| row.iter_mut().zip(&y.d[r * n..][..n]).for_each(|(x, y)| *x += y));
    }
    /// the same for every place
    fn add_one(&self, x: &mut Map, y: &[f32]) {
        self.crew.rows(x, |_, row| row.chunks_exact_mut(y.len()).for_each(|p| p.iter_mut().zip(y).for_each(|(p, y)| *p += y)));
    }
    fn copy(&self, x: &Map) -> Map {
        let mut to = Map::new(x.w, x.h, x.c);
        to.d.copy_from_slice(&x.d);
        to
    }
    /// Every place gets the same middle and spread, then those that were learned.
    fn even(&self, name: &str, x: &mut Map, least: f32) {
        let [by, add] = ["weight", "bias"].map(|k| &self.plain[&format!("{name}.{k}")]);
        self.crew.rows(x, |_, row| {
            for p in row.chunks_exact_mut(by.len()) {
                let n = p.len() as f32;
                let mean = p.iter().sum::<f32>() / n;
                let spread = 1.0 / (p.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / n + least).sqrt();
                p.iter_mut().zip(by).zip(add).for_each(|((v, b), a)| *v = (*v - mean) * spread * b + a);
            }
        });
    }
    fn evened(&self, name: &str, x: &Map) -> Map {
        let mut x = self.copy(x);
        self.even(name, &mut x, 1e-5);
        x
    }
    /// `then` between the layers, nothing behind the last one
    fn layers(&self, name: &str, x: &Map, many: usize) -> Map {
        let mut x = self.copy(x);
        for i in 0..many {
            x = self.go(&format!("{name}.layers.{i}"), &x, if i + 1 < many { Then::Relu } else { Then::Nothing });
        }
        x
    }

    /// Red, green and blue of a picture that was made `SIDE` x `SIDE`.
    pub fn see(&self, rgb: &[u8]) -> Sight {
        assert!(rgb.len() == SIDE * SIDE * 3);
        let mut x = Map::new(SIDE, SIDE, 3);
        self.crew.rows(&mut x, |y, row| {
            let from = rgb[y * SIDE * 3..][..SIDE * 3].as_chunks::<3>().0;
            for (p, s) in row.as_chunks_mut::<3>().0.iter_mut().zip(from) {
                *p = std::array::from_fn(|i| (s[i] as f32 / 255.0 - [0.485, 0.456, 0.406][i]) / [0.229, 0.224, 0.225][i]);
            }
        });
        x = self.step("stem.conv1", &x, 2, Then::Gelu);
        x = self.step("stem.conv2", &x, 2, Then::Nothing);
        let mut kept = vec![];
        for (stage, blocks) in [2, 2, 14, 2].into_iter().enumerate() {
            if stage > 0 {
                let down = format!("stages_{stage}.downsample");
                x = self.block(&format!("{down}.pre_block"), &x, false);
                x = self.step(&format!("{down}.spatial_downsample"), &x, 2, Then::Nothing);
                x = self.go(&format!("{down}.channel_downsample"), &x, Then::Nothing);
                self.mix(&format!("{down}.ffn"), &mut x);
            }
            for b in 0..blocks {
                x = self.block(&format!("stages_{stage}.blocks.{b}"), &x, b % 2 == 0);
            }
            kept.push(self.copy(&x));
        }
        let low = self.go("neck.convs.0.conv", &kept[3], Then::Nothing);
        let mut deep = self.go("neck.convs.1.conv", &kept[2], Then::Nothing);
        let wide = low.w * low.c;
        self.crew.rows(&mut deep, |y, row| {
            let from = &low.d[y / 2 * wide..][..wide];
            for (i, p) in row.chunks_exact_mut(low.c).enumerate() {
                p.iter_mut().zip(&from[i / 2 * low.c..]).for_each(|(p, v)| *p += v);
            }
        });
        Sight { fine: self.go("fine", &kept[0], Then::Nothing), middle: self.go("middle", &kept[1], Then::Nothing), deep }
    }

    fn block(&self, name: &str, x: &Map, whole: bool) -> Map {
        let mut x = self.go(&format!("{name}.token_mixer"), x, Then::Nothing);
        if whole {
            let mut mean = Map::new(1, 1, x.c);
            mean.d.fill(0.0);
            x.d.chunks_exact(x.c).for_each(|p| mean.d.iter_mut().zip(p).for_each(|(m, p)| *m += p));
            mean.d.iter_mut().for_each(|v| *v /= (x.w * x.h) as f32);
            let few = self.go(&format!("{name}.se.fc1"), &mean, Then::Relu);
            let by = self.go(&format!("{name}.se.fc2"), &few, Then::Sigmoid);
            self.crew.rows(&mut x, |_, row| row.chunks_exact_mut(by.c).for_each(|p| p.iter_mut().zip(&by.d).for_each(|(p, b)| *p *= b)));
        }
        self.mix(&format!("{name}.channel_mixer"), &mut x);
        x
    }
    fn mix(&self, name: &str, x: &mut Map) {
        let more = self.go(&format!("{name}.conv1"), x, Then::Gelu);
        let less = self.go(&format!("{name}.conv2"), &more, Then::Nothing);
        self.add(x, &less);
    }

    /// Who looks at whom: for each place of `q` the mean of `v`, by how well `k` fits to it.
    fn attend(&self, q: &Map, k: &Map, v: &Map, heads: usize) -> Map {
        let c = q.c / heads;
        let mut to = Map::new(q.w, q.h, v.c);
        let wide = v.c / heads;
        let tokens = k.w * k.h;
        for head in 0..heads {
            let part = |m: &Map, c: usize| {
                let mut to = Map::new(m.w, m.h, c);
                to.d.chunks_exact_mut(c).zip(m.d.chunks_exact(m.c)).for_each(|(t, s)| t.copy_from_slice(&s[head * c..][..c]));
                to
            };
            let (keys, values) = (part(k, c), part(v, wide));
            let mut turned = vec![0.0; tokens * wide];
            for (t, p) in values.d.chunks_exact(wide).enumerate() {
                p.iter().enumerate().for_each(|(o, v)| turned[o * tokens + t] = *v);
            }
            let (q, keys, values) = (part(q, c), Fold::new([tokens, c, 1, 1], &keys.d, &[]), Fold::new([wide, tokens, 1, 1], &turned, &[]));
            let by = 1.0 / (c as f32).sqrt();
            let mut out = Map::new(q.w, q.h, wide);
            // row by row, or what fits together would be gone from the cache when it is needed
            self.crew.rows(&mut out, |y, row| {
                let mut fit = Map::new(q.w, 1, tokens);
                keys.one(&self.crew, &q, y, (1, 1), Then::Nothing, &mut fit.d);
                for p in fit.d.chunks_exact_mut(tokens) {
                    let most = p.iter().copied().fold(f32::MIN, f32::max);
                    p.iter_mut().for_each(|v| *v = (*v - most) * by);
                    Then::Exp.of(p);
                    let all = 1.0 / p.iter().sum::<f32>();
                    p.iter_mut().for_each(|v| *v *= all);
                }
                values.one(&self.crew, &fit, 0, (1, 1), Then::Nothing, row);
            });
            to.d.chunks_exact_mut(v.c).zip(out.d.chunks_exact(wide)).for_each(|(t, s)| t[head * wide..][..wide].copy_from_slice(s));
        }
        to
    }
    /// The same with what was learned before and behind it.
    fn look(&self, name: &str, q: &Map, k: &Map, v: &Map) -> Map {
        let [q, k, v] = [("q", q), ("k", k), ("v", v)].map(|(n, m)| self.go(&format!("{name}.{n}_proj"), m, Then::Nothing));
        self.go(&format!("{name}.out_proj"), &self.attend(&q, &k, &v, 8), Then::Nothing)
    }

    /// What somebody clicked on. Places are parts of the picture, with false for "not this". Without any, what the memory is about.
    fn decide(&self, s: &Sight, deep: &Map, clicks: &[([f32; 2], bool)]) -> Found {
        let one = |n: &str| &self.plain[n];
        let spread = one("sam_prompt_encoder.pe_layer.positional_encoding_gaussian_matrix");
        let mut words =
            [one("obj_score_token.weight").clone(), one("iou_token.weight").clone(), one("mask_tokens.weight").clone()].concat();
        for (at, yes) in clicks {
            let kind = one(&format!("sam_prompt_encoder.point_embeddings.{}.weight", *yes as u8));
            words.extend(spot(spread, at.map(|v| v + 0.5 / SIDE as f32)).iter().zip(kind).map(|(a, b)| a + b));
        }
        let nothing = one("sam_prompt_encoder.not_a_point_embed.weight");
        // with no click there is an empty one, and another that fills up
        (0..1 + clicks.is_empty() as usize).for_each(|_| words.extend(nothing));
        let mut asked = Map::new(words.len() / 256, 1, 256);
        asked.d.copy_from_slice(&words);

        let mut place = self.copy(deep);
        self.add_one(&mut place, one("sam_prompt_encoder.no_mask_embed.weight"));
        let mut token = self.copy(&asked);
        for l in 0..2 {
            let at = |n: &str| format!("transformer.layers.{l}.{n}");
            let mut own = self.copy(&token);
            if l > 0 {
                self.add(&mut own, &asked);
            }
            let more = self.look(&at("self_attn"), &own, &own, &token);
            // the first layer keeps nothing of what was there
            token = if l == 0 { more } else { self.plus(token, &more) };
            self.even(&at("norm1"), &mut token, 1e-5);
            let (q, k) = (self.plus(self.copy(&token), &asked), self.plus(self.copy(&place), &self.clicks));
            token = self.plus(token, &self.look(&at("cross_attn_token_to_image"), &q, &k, &place));
            self.even(&at("norm2"), &mut token, 1e-5);
            let more = self.layers(&at("mlp"), &token, 2);
            token = self.plus(token, &more);
            self.even(&at("norm3"), &mut token, 1e-5);
            let q = self.plus(self.copy(&token), &asked);
            place = self.plus(place, &self.look(&at("cross_attn_image_to_token"), &k, &q, &token));
            self.even(&at("norm4"), &mut place, 1e-5);
        }
        let (q, k) = (self.plus(self.copy(&token), &asked), self.plus(self.copy(&place), &self.clicks));
        token = self.plus(token, &self.look("transformer.final_attn_token_to_image", &q, &k, &place));
        self.even("transformer.norm_final_attn", &mut token, 1e-5);

        let mut up = self.larger("output_upscaling.0", &place);
        self.add(&mut up, &s.middle);
        self.even("output_upscaling.1", &mut up, 1e-6);
        self.crew.rows(&mut up, |_, row| Then::Gelu.of(row));
        let mut up = self.larger("output_upscaling.3", &up);
        self.add(&mut up, &s.fine);
        self.crew.rows(&mut up, |_, row| Then::Gelu.of(row));

        let word = |i: usize| {
            let mut m = Map::new(1, 1, 256);
            m.d.copy_from_slice(&token.d[i * 256..][..256]);
            m
        };
        let ways: Vec<f32> =
            (0..4).flat_map(|i| self.layers(&format!("output_hypernetworks_mlps.{i}"), &word(2 + i), 3).d.clone()).collect();
        let masks = Fold::new([4, 32, 1, 1], &ways, &[]).run(&self.crew, &up, 1, 1, Then::Nothing);
        let sure = self.layers("iou_prediction_head", &word(1), 3).d.clone();
        let there = self.layers("pred_obj_score_head", &word(0), 3).d[0];
        let best = (1..4).max_by(|a, b| sure[*a].total_cmp(&sure[*b])).unwrap_or(1);
        // Several clicks say what is meant, so the one answer counts instead of the best of three, unless it is a shaky one.
        let shaky = || {
            let more = |than: f32| masks.d.chunks_exact(4).filter(|p| p[0] > than).count() as f32;
            more(0.05) < 0.98 * more(-0.05)
        };
        let which = if clicks.len() > 1 && !shaky() { 0 } else { best };
        let mask = masks.d.chunks_exact(4).map(|p| if there > 0.0 { p[which] } else { -1024.0 }).collect();
        let short = if there > 0.0 { self.layers("obj_ptr_proj", &word(2 + which), 3).d.clone() } else { one("no_obj_ptr").clone() };
        Found { mask, there, short }
    }
    fn plus(&self, mut x: Map, y: &Map) -> Map {
        self.add(&mut x, y);
        x
    }
    /// twice as large
    fn larger(&self, name: &str, x: &Map) -> Map {
        let four = self.go(name, x, Then::Nothing);
        let c = four.c / 4;
        let mut to = Map::new(x.w * 2, x.h * 2, c);
        self.crew.rows(&mut to, |y, row| {
            let from = &four.d[y / 2 * four.w * four.c..][..four.w * four.c];
            for (x, p) in row.chunks_exact_mut(c).enumerate() {
                p.copy_from_slice(&from[x / 2 * four.c + (y % 2 * 2 + x % 2) * c..][..c]);
            }
        });
        to
    }

    /// The thing at these places of a picture, that are parts of its width and height, and not the one where it says false.
    pub fn click(&self, s: &Sight, clicks: &[([f32; 2], bool)]) -> Found {
        let mut deep = self.copy(&s.deep);
        self.add_one(&mut deep, &self.plain["no_mem_embed"]);
        self.decide(s, &deep, clicks)
    }

    /// Begin to follow what was clicked on in this picture.
    pub fn remember(&self, s: &Sight, f: &Found) -> Memory {
        Memory { first: (self.moment(s, f, true), f.short.clone()), near: VecDeque::new(), short: VecDeque::new() }
    }

    /// Where it is in the picture that comes next.
    pub fn follow(&self, s: &Sight, m: &mut Memory) -> Found {
        let found = self.decide(s, &self.reminded(&s.deep, m), &[]);
        m.near.push_front(self.moment(s, &found, false));
        m.near.truncate(NEAR);
        m.short.push_front(found.short.clone());
        m.short.truncate(SHORT);
        found
    }

    /// the picture with what is known from those before
    fn reminded(&self, deep: &Map, m: &Memory) -> Map {
        let when = &self.plain["maskmem_tpos_enc"];
        // the newest one is `near[0]`, the first of all has the last place of the table
        let all: Vec<(&Moment, usize)> = std::iter::once((&m.first.0, NEAR)).chain(m.near.iter().zip(0..)).collect();
        let short: Vec<&Vec<f32>> = std::iter::once(&m.first.1).chain(&m.short).collect();
        let mut v = Map::new(all.len() * 512 + short.len() * 4, 1, 64);
        let mut k = Map::new(v.w, 1, 64);
        let around = waves(16, 64);
        for (i, (moment, at)) in all.iter().enumerate() {
            v.d[i * 512 * 64..][..512 * 64].copy_from_slice(&moment.d);
            for (t, p) in k.d[i * 512 * 64..][..512 * 64].chunks_exact_mut(64).enumerate() {
                for (c, p) in p.iter_mut().enumerate() {
                    let place = if t < 256 { 0.0 } else { around.d[(t - 256) * 64 + c] };
                    *p = moment.d[t * 64 + c] + when[at * 64 + c] + place;
                }
            }
        }
        for (i, s) in short.iter().enumerate() {
            let at = all.len() * 512 * 64 + i * 256;
            v.d[at..at + 256].copy_from_slice(s);
            k.d[at..at + 256].copy_from_slice(s);
        }
        let mut x = self.copy(deep);
        let n = x.w * x.c;
        self.crew.rows(&mut x, |y, row| row.iter_mut().zip(&self.waves.d[y * n..]).for_each(|(x, w)| *x += 0.1 * w));
        for l in 0..2 {
            let at = |n: &str| format!("memory_attention.layers.{l}.{n}");
            let three = |part: &str, q: &Map, k: &Map, v: &Map| {
                let [mut q, mut k, v] =
                    [("q", q), ("k", k), ("v", v)].map(|(n, m)| self.go(&at(&format!("{part}.{n}_proj")), m, Then::Nothing));
                turn(&mut q.d, DEEP);
                if part == "self_attn" {
                    turn(&mut k.d, DEEP);
                } else {
                    // only those that have a place in the picture
                    k.d[..all.len() * 512 * 256].chunks_exact_mut(512 * 256).for_each(|k| turn(&mut k[256 * 256..], 16));
                }
                self.go(&at(&format!("{part}.out_proj")), &self.attend(&q, &k, &v, 1), Then::Nothing)
            };
            let y = self.evened(&at("norm1"), &x);
            x = self.plus(x, &three("self_attn", &y, &y, &y));
            let y = self.evened(&at("norm2"), &x);
            x = self.plus(x, &three("cross_attn_image", &y, &k, &v));
            let y = self.go(&at("linear1"), &self.evened(&at("norm3"), &x), Then::Relu);
            x = self.plus(x, &self.go(&at("linear2"), &y, Then::Nothing));
        }
        self.even("memory_attention.norm", &mut x, 1e-5);
        x
    }

    /// What is kept of a picture and the thing in it.
    fn moment(&self, s: &Sight, f: &Found, sure: bool) -> Moment {
        // four times the same, as this fold looks at each channel alone
        let mut x = Map::new(SIDE, SIDE, 4);
        self.crew.rows(&mut x, |y, row| {
            let near = |i: usize| {
                let at = ((i as f32 + 0.5) / 4.0 - 0.5).clamp(0.0, MASK as f32 - 1.0);
                (at as usize, (at as usize + 1).min(MASK - 1), at.fract())
            };
            let (a, b, down) = near(y);
            for (x, p) in row.chunks_exact_mut(4).enumerate() {
                let (l, r, side) = near(x);
                let of = |y: usize| f.mask[y * MASK + l] * (1.0 - side) + f.mask[y * MASK + r] * side;
                let v = of(a) * (1.0 - down) + of(b) * down;
                p.fill(if sure { (v > 0.0) as u8 as f32 } else { 1.0 / (1.0 + (-v).exp()) } * 20.0 - 10.0);
            }
        });
        for i in 0..4 {
            x = self.step(&format!("memory_encoder.mask_downsampler.encoder.{}", i * 3), &x, 2, Then::Nothing);
            self.even(&format!("memory_encoder.mask_downsampler.encoder.{}", i * 3 + 1), &mut x, 1e-6);
            self.crew.rows(&mut x, |_, row| Then::Gelu.of(row));
        }
        x = self.go("memory_encoder.mask_downsampler.encoder.12", &x, Then::Nothing);
        self.add(&mut x, &self.go("memory_encoder.pix_feat_proj", &s.deep, Then::Nothing));
        for i in 0..2 {
            let at = |n: &str| format!("memory_encoder.fuser.layers.{i}.{n}");
            let mut y = self.go(&at("dwconv"), &x, Then::Nothing);
            self.even(&at("norm"), &mut y, 1e-6);
            y = self.go(&at("pwconv2"), &self.go(&at("pwconv1"), &y, Then::Gelu), Then::Nothing);
            let by = &self.plain[&at("gamma")];
            self.crew.rows(&mut y, |_, row| row.chunks_exact_mut(256).for_each(|p| p.iter_mut().zip(by).for_each(|(p, b)| *p *= b)));
            self.add(&mut x, &y);
        }
        let x = self.go("memory_encoder.out_proj", &x, Then::Nothing);
        // 256 tokens look at all of it, and 256 more at sixteen places each
        let all = self.squeezed("spatial_perceiver.latents", 1, &x);
        let each = self.squeezed("spatial_perceiver.latents_2d", 4, &x);
        Moment { d: [&all.d[..], &each.d[..]].concat() }
    }

    /// The tokens called `name` learn what is in `x`, all of it for `window` 1, or each only from its own square.
    fn squeezed(&self, name: &str, window: usize, x: &Map) -> Map {
        let mut t = Map::new(16, 16, 64);
        t.d.copy_from_slice(&self.plain[name]);
        let places = waves(DEEP, 64);
        for l in 0..2 {
            let at = |n: &str| format!("spatial_perceiver.layers.{l}.{n}");
            let q = self.go(&at("attn.to_q"), &self.evened(&at("attn.norm_latents"), &t), Then::Nothing);
            let kv = self.go(&at("attn.to_kv"), &self.evened(&at("attn.norm_x"), x), Then::Nothing);
            let half = |m: &Map, from: usize| {
                let mut to = Map::new(m.w, m.h, 64);
                to.d.chunks_exact_mut(64).zip(m.d.chunks_exact(128)).for_each(|(t, s)| t.copy_from_slice(&s[from..][..64]));
                to
            };
            let (mut k, mut v) = (half(&kv, 0), half(&kv, 64));
            let seen = if window == 1 {
                self.add(&mut k, &places);
                self.add(&mut v, &places);
                self.attend(&q, &k, &v, 1)
            } else {
                let mut out = Map::new(16, 16, 64);
                for (i, (to, q)) in out.d.chunks_exact_mut(64).zip(q.d.chunks_exact(64)).enumerate() {
                    let near = (0..16).map(|n| ((i / 16 * window + n / window) * DEEP + i % 16 * window + n % window) * 64);
                    let fit: Vec<f32> = near.clone().map(|a| q.iter().zip(&k.d[a..]).map(|(q, k)| q * k).sum::<f32>() / 8.0).collect();
                    let most = fit.iter().copied().fold(f32::MIN, f32::max);
                    let all: f32 = fit.iter().map(|f| (f - most).exp()).sum();
                    to.fill(0.0);
                    near.zip(&fit).for_each(|(a, f)| to.iter_mut().zip(&v.d[a..]).for_each(|(t, v)| *t += v * (f - most).exp() / all));
                }
                out
            };
            t = self.plus(t, &self.go(&at("attn.to_out"), &seen, Then::Nothing));
            t = self.fed(&at("ff"), t);
            let own = self.evened(&at("self_attn.norm"), &t);
            let kv = self.go(&at("self_attn.to_kv"), &own, Then::Nothing);
            let (k, v) = (half(&kv, 0), half(&kv, 64));
            // one that is alone in its window sees itself
            let seen = if window == 1 { self.attend(&self.go(&at("self_attn.to_q"), &own, Then::Nothing), &k, &v, 1) } else { v };
            t = self.plus(t, &self.go(&at("self_attn.to_out"), &seen, Then::Nothing));
            t = self.fed(&at("self_ff"), t);
        }
        self.even("spatial_perceiver.norm", &mut t, 1e-5);
        t
    }
    fn fed(&self, name: &str, t: Map) -> Map {
        let y = self.go(&format!("{name}.1"), &self.evened(&format!("{name}.0"), &t), Then::Gelu);
        self.plus(t, &self.go(&format!("{name}.3"), &y, Then::Nothing))
    }
}
const FOLDS: usize = 220;

/// A place from 0 to 1 as 256 numbers, with the random waves the network was given.
fn spot(spread: &[f32], [x, y]: [f32; 2]) -> Vec<f32> {
    let at = |i: usize| TAU * ((2.0 * x - 1.0) * spread[i] + (2.0 * y - 1.0) * spread[128 + i]);
    (0..256).map(|i| if i < 128 { at(i).sin() } else { at(i - 128).cos() }).collect()
}

/// The places of a square as `c` numbers each, waves of growing length down and then across.
fn waves(side: usize, c: usize) -> Map {
    let mut to = Map::new(side, side, c);
    let half = c / 2;
    for (i, p) in to.d.chunks_exact_mut(c).enumerate() {
        for (n, p) in p.iter_mut().enumerate() {
            let at = if n < half { i / side } else { i % side };
            let v = (at + 1) as f32 / (side as f32 + 1e-6) * TAU / 10000f32.powf((2 * (n % half / 2)) as f32 / half as f32);
            *p = if n % 2 == 0 { v.sin() } else { v.cos() };
        }
    }
    to
}

/// Turns the 256 numbers of each place by where it is in a square, so that the network feels how far two of them are apart.
fn turn(all: &mut [f32], side: usize) {
    let by: Vec<f32> = (0..64).map(|i| 10000f32.powf(-((i * 4) as f32) / 256.0)).collect();
    for (i, p) in all.chunks_exact_mut(256).enumerate() {
        for (n, v) in p.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let at = if n < 64 { i % side } else { i / side } as f32;
            let (sin, cos) = (at * by[n % 64]).sin_cos();
            *v = [v[0] * cos - v[1] * sin, v[0] * sin + v[1] * cos];
        }
    }
}
