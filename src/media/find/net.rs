//! Puts pictures and sentences into one space, where a picture lies close to the words for what is in it: SigLIP 2 B/32 by Google
//! (Apache-2.0, code and weights), which knows more than a hundred languages. Only its sums are here. tools/find.py makes the file:
//! safetensors, each matrix with 8 bit and a factor for every row.
use crate::media::people::net::{Crew, LANE, Map, Then, mix};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::OnceLock;

/// so many numbers say what is in a picture or a sentence
pub const DEEP: usize = 768;
/// pictures are looked at as `SIDE` x `SIDE`, whatever their shape is
pub const SIDE: usize = 256;

pub struct Net {
    file: Box<dyn AsRef<[u8]> + Send + Sync>,
    /// matrices, by where they are in the file
    large: HashMap<String, Range<usize>>,
    small: HashMap<String, Vec<f32>>,
    heads: usize,
    words: OnceLock<HashMap<Vec<u8>, u32>>,
}

/// length one, so that the product of two says how alike they are
pub fn even(mut v: Vec<f32>) -> Vec<f32> {
    let by = 1.0 / dot(&v, &v).sqrt().max(1e-9);
    v.iter_mut().for_each(|v| *v *= by);
    v
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut sums = [0f32; 8];
    for (a, b) in a.as_chunks::<8>().0.iter().zip(b.as_chunks::<8>().0) {
        (0..8).for_each(|i| sums[i] += a[i] * b[i]);
    }
    sums.iter().sum()
}

impl Net {
    /// None when the file is not one of these.
    pub fn new(file: impl AsRef<[u8]> + Send + Sync + 'static) -> Option<Net> {
        let all = file.as_ref();
        let (long, rest) = all.split_first_chunk::<8>()?;
        let long = u64::from_le_bytes(*long) as usize;
        let head: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(rest.get(..long)?).ok()?;
        let heads = head.get("__metadata__")?.get("heads")?.as_str()?.parse().ok()?;
        let (mut large, mut small) = (HashMap::new(), HashMap::new());
        for (name, t) in head.iter().filter(|t| t.0 != "__metadata__") {
            let at = |i: usize| Some(t.get("data_offsets")?.get(i)?.as_u64()? as usize + 8 + long);
            let bytes = all.get(at(0)?..at(1)?)?;
            if t.get("dtype")? == "F32" {
                small.insert(name.clone(), bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect());
            } else {
                large.insert(name.clone(), at(0)?..at(1)?);
            }
        }
        large.contains_key("words").then(|| Net { file: Box::new(file), large, small, heads, words: OnceLock::new() })
    }

    fn bytes(&self, name: &str) -> &[u8] {
        &(*self.file).as_ref()[self.large[name].clone()]
    }

    /// A matrix times every place of `x`.
    fn go(&self, crew: &Crew, name: &str, x: &Map, then: Then) -> Map {
        let [scale, bias] = ["scale", "bias"].map(|k| &self.small[&format!("{name}.{k}")][..]);
        let w: &[i8] = bytemuck::cast_slice(self.bytes(&format!("{name}.weight")));
        let n = x.w * x.h;
        assert!(w.len() == scale.len() * x.c && scale.len().is_multiple_of(LANE));
        // sixteen channels of the result at a time, for all places, as their part of the matrix fits into the cache
        let mut lanes = Map::new(n, scale.len() / LANE, LANE);
        crew.rows(&mut lanes, |i, row| {
            let (w, by, add) = (&w[i * LANE * x.c..][..LANE * x.c], &scale[i * LANE..][..LANE], &bias[i * LANE..][..LANE]);
            #[cfg(target_arch = "x86_64")]
            if crew.quick {
                // SAFETY: the crew has asked for both
                return unsafe { lane_avx2(w, by, add, x, then, row) };
            }
            #[cfg(target_arch = "aarch64")]
            if crew.quick {
                return lane::<true>(w, by, add, x, then, row);
            }
            lane::<false>(w, by, add, x, then, row)
        });
        let mut to = Map::new(x.w, x.h, scale.len());
        let wide = x.w;
        crew.rows(&mut to, |y, row| {
            for (px, p) in row.chunks_exact_mut(scale.len()).enumerate() {
                for (i, p) in p.as_chunks_mut::<LANE>().0.iter_mut().enumerate() {
                    *p = *lanes.d[(i * n + y * wide + px) * LANE..].first_chunk().unwrap();
                }
            }
        });
        to
    }

    /// Every place gets the same middle and spread, then those that were learned.
    fn norm(&self, crew: &Crew, name: &str, x: &Map) -> Map {
        let [by, add] = ["weight", "bias"].map(|k| &self.small[&format!("{name}.{k}")]);
        let mut to = Map::new(x.w, x.h, x.c);
        crew.rows(&mut to, |y, row| {
            row.copy_from_slice(&x.d[y * row.len()..][..row.len()]);
            for p in row.chunks_exact_mut(by.len()) {
                let n = p.len() as f32;
                let mean = p.iter().sum::<f32>() / n;
                p.iter_mut().for_each(|v| *v -= mean);
                let spread = 1.0 / (dot(p, p) / n + 1e-6).sqrt();
                p.iter_mut().zip(by).zip(add).for_each(|((v, b), a)| *v = *v * spread * b + a);
            }
        });
        to
    }

    /// Each place of `q` takes from those of `x` what fits to it.
    fn attend(&self, crew: &Crew, name: &str, q: &Map, x: &Map) -> Map {
        let [q, k, v] = [("q", q), ("k", x), ("v", x)].map(|(n, m)| self.go(crew, &format!("{name}.{n}_proj"), m, Then::Nothing));
        let (c, n) = (q.c / self.heads, k.w * k.h);
        let by = 1.0 / (c as f32).sqrt();
        let mut to = Map::new(q.w, q.h, q.c);
        crew.rows(&mut to, |y, row| {
            row.fill(0.0);
            let mut fit = vec![0f32; n];
            for (i, p) in row.chunks_exact_mut(c).enumerate() {
                let (at, head) = (y * q.w * q.c + i * c, i % self.heads);
                let part = |m: &Map, t: usize| t * m.c + head * c..(t * m.c + head * c + c);
                fit.iter_mut().enumerate().for_each(|(t, f)| *f = dot(&q.d[at..at + c], &k.d[part(&k, t)]) * by);
                let most = fit.iter().copied().fold(f32::MIN, f32::max);
                fit.iter_mut().for_each(|f| *f -= most);
                Then::Exp.of(&mut fit);
                let all = 1.0 / fit.iter().sum::<f32>();
                for (t, f) in fit.iter().enumerate() {
                    p.iter_mut().zip(&v.d[part(&v, t)]).for_each(|(p, v)| *p += f * all * v);
                }
            }
        });
        self.go(crew, &format!("{name}.out_proj"), &to, Then::Nothing)
    }

    /// Two matrices behind a norm, added to what was there.
    fn think(&self, crew: &Crew, norm: &str, name: &str, x: &mut Map) {
        let more = self.go(crew, &format!("{name}.fc1"), &self.norm(crew, norm, x), Then::SoftGelu);
        add(x, &self.go(crew, &format!("{name}.fc2"), &more, Then::Nothing));
    }

    fn layers(&self, crew: &Crew, side: &str, mut x: Map) -> Map {
        for i in 0.. {
            let at = |n: &str| format!("{side}.encoder.layers.{i}.{n}");
            if !self.small.contains_key(&at("layer_norm1.weight")) {
                break;
            }
            let y = self.norm(crew, &at("layer_norm1"), &x);
            add(&mut x, &self.attend(crew, &at("self_attn"), &y, &y));
            self.think(crew, &at("layer_norm2"), &at("mlp"), &mut x);
        }
        x
    }

    // stays English
    /// What is in a picture: red, green and blue, as wide as high.
    pub(super) fn see(&self, crew: &Crew, rgb: &[u8]) -> Vec<f32> {
        let places = &self.small["vision_model.embeddings.position_embedding.weight"];
        let deep = self.small["vision_model.post_layernorm.bias"].len();
        let many = (places.len() / deep).isqrt();
        let side = (rgb.len() / 3).isqrt();
        let piece = side / many;
        assert!(rgb.len() == side * side * 3 && piece * many == side);
        let mut x = Map::new(many, many, piece * piece * 3);
        for (i, p) in x.d.chunks_exact_mut(piece * piece * 3).enumerate() {
            for (r, p) in p.chunks_exact_mut(piece * 3).enumerate() {
                let from = &rgb[((i / many * piece + r) * side + i % many * piece) * 3..];
                p.iter_mut().zip(from).for_each(|(p, v)| *p = *v as f32 / 127.5 - 1.0);
            }
        }
        x = self.go(crew, "vision_model.embeddings.patch_embedding", &x, Then::Nothing);
        x.d.iter_mut().zip(places).for_each(|(x, p)| *x += p);
        x = self.norm(crew, "vision_model.post_layernorm", &self.layers(crew, "vision_model", x));
        // one that has learned what to ask sums all of it up
        let mut ask = Map::new(1, 1, deep);
        ask.d.copy_from_slice(&self.small["vision_model.head.probe"]);
        let mut all = self.attend(crew, "vision_model.head.attention", &ask, &x);
        self.think(crew, "vision_model.head.layernorm", "vision_model.head.mlp", &mut all);
        all.d.clone()
    }

    /// What is meant by a sentence, in any language.
    pub(super) fn say(&self, crew: &Crew, text: &str) -> Vec<f32> {
        self.say_tokens(crew, &self.tokens(text))
    }
    // stays English
    fn say_tokens(&self, crew: &Crew, tokens: &[u32]) -> Vec<f32> {
        let places = &self.small["text_model.embeddings.position_embedding.weight"];
        let table: &[i8] = bytemuck::cast_slice(self.bytes("text_model.embeddings.token_embedding.weight"));
        let scale = &self.small["text_model.embeddings.token_embedding.scale"];
        let deep = table.len() / scale.len();
        let long = places.len() / deep;
        // It was taught with zeros behind the text that count like words, without them the answer is another one.
        let mut x = Map::new(1, long, deep);
        for (i, p) in x.d.chunks_exact_mut(deep).enumerate() {
            let t = tokens.get(i).map_or(0, |t| *t as usize);
            let word = table[t * deep..].iter().map(|v| *v as f32 * scale[t]);
            p.iter_mut().zip(word).zip(&places[i * deep..]).for_each(|((p, w), at)| *p = w + at);
        }
        x = self.norm(crew, "text_model.final_layer_norm", &self.layers(crew, "text_model", x));
        let mut last = Map::new(1, 1, deep);
        last.d.copy_from_slice(&x.d[(long - 1) * deep..]);
        self.go(crew, "text_model.head", &last, Then::Nothing).d.clone()
    }

    /// Words in pieces that it knows: two that stand side by side become one as long as there is such a piece, the most usual first.
    fn tokens(&self, text: &str) -> Vec<u32> {
        const LONG: usize = 64;
        /// the end of a text, and the piece for the byte 0
        const END: u32 = 1;
        const BYTE: u32 = 217;
        let known = self.words.get_or_init(|| {
            let (mut rest, mut all) = (self.bytes("words"), HashMap::new());
            for i in 0.. {
                let Some((n, more)) = rest.split_first_chunk::<2>() else { break };
                let Some((word, more)) = more.split_at_checked(u16::from_le_bytes(*n) as usize) else { break };
                if !word.is_empty() {
                    all.insert(word.to_vec(), i);
                }
                rest = more;
            }
            all
        });
        // it has only seen small letters
        let text = text.to_lowercase().split_whitespace().collect::<Vec<_>>().join("▁");
        let mut parts: Vec<&[u8]> = vec![];
        let mut at = 0;
        for c in text.chars().take(LONG * 8) {
            parts.push(&text.as_bytes()[at..at + c.len_utf8()]);
            at += c.len_utf8();
        }
        loop {
            let pair = |i: usize| {
                let from = parts[i].as_ptr() as usize - text.as_ptr() as usize;
                &text.as_bytes()[from..from + parts[i].len() + parts[i + 1].len()]
            };
            let all = (0..parts.len().saturating_sub(1)).filter_map(|i| Some((known.get(pair(i))?, i)));
            let Some((_, i)) = all.min() else { break };
            parts[i] = pair(i);
            parts.remove(i + 1);
        }
        let of = |p: &[u8]| known.get(p).map_or_else(|| p.iter().map(|b| BYTE + *b as u32).collect(), |t| vec![*t]);
        let mut out: Vec<u32> = parts.into_iter().flat_map(of).take(LONG - 1).collect();
        out.push(END);
        out
    }
}

fn add(x: &mut Map, y: &Map) {
    x.d.iter_mut().zip(&y.d).for_each(|(x, y)| *x += y);
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
fn lane_avx2(w: &[i8], by: &[f32], add: &[f32], x: &Map, then: Then, row: &mut [f32]) {
    lane::<true>(w, by, add, x, then, row)
}
/// Sixteen channels of the result for every place. `FMA` for processors that multiply and add in one go.
#[inline(always)]
fn lane<const FMA: bool>(w: &[i8], by: &[f32], add: &[f32], x: &Map, then: Then, row: &mut [f32]) {
    let mut k = Map::new(x.c, 1, LANE);
    k.d.iter_mut().zip(w).for_each(|(k, w)| *k = *w as f32);
    let done = |s: &mut [f32; LANE]| {
        (0..LANE).for_each(|i| s[i] = s[i] * by[i] + add[i]);
        then.of(s);
    };
    let (four, rest) = row.as_chunks_mut::<LANE>().0.as_chunks_mut::<4>();
    let calm = four.len() * 4 * x.c;
    for (i, sums) in four.iter_mut().enumerate() {
        *sums = [[0.0; LANE]; 4];
        mix::<FMA, 4>(std::array::from_fn(|p| &x.d[(i * 4 + p) * x.c..][..x.c]), &k.d, sums);
        sums.iter_mut().for_each(done);
    }
    for (i, sum) in rest.iter_mut().enumerate() {
        *sum = [0.0; LANE];
        mix::<FMA, 1>([&x.d[calm + i * x.c..][..x.c]], &k.d, std::array::from_mut(sum));
        done(sum);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn off(a: &[f32], b: &[f32]) -> f32 {
        assert_eq!(a.len(), b.len());
        a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
    }

    /// A small network with random numbers, and what torch makes of it. tools/find.py has written both.
    #[test]
    fn the_sums_are_those_of_torch() {
        let net = Net::new(&include_bytes!("tiny.safetensors")[..]).unwrap();
        let rgb: Vec<u8> = (0..32 * 32).flat_map(|i| [i % 32 * 7 + i / 32, i / 32 * 7, i % 32 * (i / 32) % 256].map(|v| v as u8)).collect();
        for (threads, quick) in [(1, true), (3, true), (2, false)] {
            let mut crew = Crew::new(threads);
            crew.quick &= quick;
            let (see, say) = (net.see(&crew, &rgb), net.say_tokens(&crew, &[5, 17, 39, 1]));
            let apart = [off(&see, &net.small["want.see"]), off(&say, &net.small["want.say"])];
            println!("{threads} threads, quick {quick}: {apart:?}");
            assert!(apart.iter().all(|a| *a < 2e-4), "{apart:?}");
        }
    }

    /// FIND=folder with what `tools/find.py make` and `compare` have written, in a release build
    #[test]
    #[ignore]
    fn same_as_its_authors() {
        let d = std::path::PathBuf::from(std::env::var_os("FIND").unwrap());
        let net = Net::new(std::fs::read(d.join(crate::fetch::FOOTAGE.file)).unwrap()).unwrap();
        let want = Net::new(std::fs::read(d.join("compare.safetensors")).unwrap());
        let want = want.unwrap();
        let lines = |n: &str| String::from_utf8(want.bytes(n).to_vec()).unwrap().split('\n').map(String::from).collect::<Vec<_>>();
        let crew = Crew::new(std::env::var("THREADS").map_or(4, |t| t.parse().unwrap()));
        let angle = |a: &[f32], b: &[f32]| dot(&even(a.to_vec()), &even(b.to_vec()));
        let (mut sees, mut says) = (vec![], vec![]);
        let begin = std::time::Instant::now();
        for (i, rgb) in want.bytes("rgb").chunks_exact(SIDE * SIDE * 3).enumerate() {
            let see = net.see(&crew, rgb);
            let of = |n: &str| angle(&see, &want.small[n][i * DEEP..][..DEEP]);
            assert!(of("see8") > 0.9999 && of("see") > 0.99, "{i}: {} {}", of("see8"), of("see"));
            sees.push(even(see));
        }
        println!("{:.1} ms a picture", begin.elapsed().as_secs_f64() * 1000.0 / sees.len() as f64);
        for (i, text) in lines("texts").into_iter().enumerate() {
            let mut tokens: Vec<f32> = net.tokens(&text).iter().map(|t| *t as f32).collect();
            tokens.resize(64, 0.0);
            assert_eq!(tokens, want.small["tokens"][i * 64..][..64], "{text}");
            let begin = std::time::Instant::now();
            let say = net.say(&crew, &text);
            let took = begin.elapsed().as_secs_f64() * 1000.0;
            let of = |n: &str| angle(&say, &want.small[n][i * DEEP..][..DEEP]);
            assert!(of("say8") > 0.9999 && of("say") > 0.98, "{text}: {} {}", of("say8"), of("say"));
            says.push((text, even(say), took));
        }
        let names = lines("names");
        for (text, say, took) in says {
            let mut all: Vec<(f32, &String)> = sees.iter().map(|s| dot(s, &say)).zip(&names).collect();
            all.sort_by(|a, b| b.0.total_cmp(&a.0));
            println!("{text}: {:?}, {took:.0} ms", &all[..3]);
        }
    }
}
