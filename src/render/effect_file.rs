//! Shaders of strangers. wgsl can only read the pictures it is given and write its own pixel, and naga refuses what reaches
//! further. What it does not stop is work without an end, which hangs the graphics card and with it all that is drawn. So
//! every loop pays for each round out of a sum that a pixel has, and what is not in a loop is counted beforehand.
use crate::model::*;
use crate::render::chain::{Chain, DEEP, Scene, around};
use crate::render::{Gpu, Grab, canvas};
use eframe::wgpu::{self, naga};
use naga::{AddressSpace, Block, Expression, Function, Handle, Module, Statement};
use std::collections::HashMap;

/// What all passes of an effect may do for one pixel together. A sum counts 1 and a look at a picture `LOOK`, so that is a
/// thousand looks. A slow card draws a picture in 4K within a second with it, systems restart a driver after two.
const WORK: u64 = 32 << 10;
const LOOK: u64 = 32;
/// bytes of a variable, there can be a copy for every pixel
const LARGEST: u32 = 16 << 10;
/// steps of a pass with all functions put in where they are called, as drivers do it: they would build longer ones for minutes
const LONGEST: u64 = 60_000;

/// what a pass of `try_effect` draws where a pixel had to stop
const STOPPED: f32 = -7.0;

pub(super) fn from_file(kind: &EffectKind) -> bool {
    kind.key.trim_start_matches("to_").starts_with(FROM_FILE)
}

fn wrong(says: &str) -> Wrong {
    Wrong { line: None, says: says.into() }
}

/// The whole shader of an effect from a file, with an end for every loop. Err when it can not be let run.
pub(super) fn guarded(kind: &EffectKind) -> Result<String, Wrong> {
    measured(kind).map(|m| m.0)
}

/// the same, with what the heaviest pass costs
fn measured(kind: &EffectKind) -> Result<(String, Cost), Wrong> {
    if kind.shader.contains("rustcut_") {
        return Err(wrong(t!("Words with rustcut_ are taken, choose others")));
    }
    let share = WORK / kind.passes.len() as u64;
    let more = format!(
        "var<private> rustcut_left: u32 = {share}u;\n\
         fn rustcut_spent(n: u32) -> bool {{\n\
             if rustcut_left <= n {{\n rustcut_left = 0u;\n return true;\n }}\n\
             rustcut_left -= n;\n return false;\n}}\n\
         fn rustcut_end(c: vec4f, uv: vec2f) -> vec4f {{\n\
             if rustcut_left > 0u {{\n return finish(c, uv);\n }}\n\
             if e.mix < 0.0 {{\n return vec4f({STOPPED:?});\n }}\n\
             return textureSampleLevel(orig, smp, uv, 0.0);\n}}\n"
    );
    let around = around(kind, &more);
    // first every loop gets its number, then what one of its rounds costs
    let text = around.join(&with_ends(kind.shader, |n| n as u64));
    let user = around[0].len()..text.len() - around[1].len();
    let line = |spans: &[std::ops::Range<usize>]| {
        let at = spans.iter().find(|s| user.contains(&s.start))?.start;
        Some(text[user.start..at].matches('\n').count() + 1)
    };
    let module = naga::front::wgsl::parse_str(&text).map_err(|e| {
        let spans: Vec<_> = e.labels().filter_map(|l| l.0.to_range()).collect();
        let taken = |s: &std::ops::Range<usize>| kind.values.iter().find(|v| text.get(s.clone()) == Some(v.key));
        match (line(&spans), spans.iter().find_map(taken)) {
            (None, Some(v)) => wrong(&tf!("“{}” is taken, choose another word", v.key)),
            (line, _) => Wrong { line, says: e.message().into() },
        }
    })?;
    let limit = |line, says: &str| Wrong { line, says: says.into() };
    for (_, v) in module.global_variables.iter() {
        let ours = ["e", "v", "src", "orig", "smp", "mask"].contains(&v.name.as_deref().unwrap_or(""));
        if !ours && (v.binding.is_some() || v.space != AddressSpace::Private) {
            return Err(limit(None, t!("An effect can only read the pictures it is given, so it can not have a variable of that kind")));
        }
    }
    if module.overrides.iter().next().is_some() {
        return Err(limit(None, t!("Write const instead of override")));
    }
    let bytes = |ty: Handle<naga::Type>| module.types[ty].inner.try_size(module.to_ctx()).unwrap_or(u32::MAX);
    if module.types.iter().any(|(ty, _)| bytes(ty) > LARGEST) {
        return Err(limit(None, t!("A variable is too large, 16 KB are the limit")));
    }
    if module.global_variables.iter().map(|(_, v)| bytes(v.ty) as u64).sum::<u64>() > 2 * LARGEST as u64 {
        return Err(limit(None, t!("Its variables are too large together, 16 KB are the limit")));
    }
    let checks = naga::valid::ValidationFlags::all();
    naga::valid::Validator::new(checks, naga::valid::Capabilities::empty()).validate(&module).map_err(|e| {
        let spans: Vec<_> = e.spans().filter_map(|s| s.0.to_range()).collect();
        // the first ones only say in which function it is
        let mut last: &dyn std::error::Error = e.as_inner();
        while let Some(next) = last.source() {
            last = next;
        }
        Wrong { line: line(&spans), says: last.to_string() }
    })?;

    let mut count = Count { module: &module, done: HashMap::new(), rounds: HashMap::new() };
    // whoever is called stands before the one who calls
    for (h, f) in module.functions.iter() {
        let cost = count.function(f)?;
        count.done.insert(h, cost);
    }
    let mut most = Cost::default();
    for f in &module.entry_points {
        let c = count.function(&f.function)?;
        most = Cost { once: most.once.max(c.once), long: most.long.max(c.long) };
    }
    if most.once > share || most.long > LONGEST {
        return Err(limit(None, t!("This is too much work for one pixel")));
    }
    let rounds = count.rounds;
    Ok((around.join(&with_ends(kind.shader, |n| rounds.get(&(n as u32)).copied().unwrap_or(WORK))), most))
}

/// The same shader with a way out at the begin of the body of every loop. `cost` gets the number of the loop.
// stays English
fn with_ends(text: &str, cost: impl Fn(usize) -> u64) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    let (mut rest, mut loops) = (text, 0);
    // a loop has begun and its body has not, and how many round brackets are open since
    let mut head: Option<i32> = None;
    while let Some(c) = rest.chars().next() {
        let word = rest.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(rest.len());
        let n = if rest.starts_with("//") {
            rest.find('\n').unwrap_or(rest.len())
        } else if rest.starts_with("/*") {
            block_comment(rest)
        } else {
            word.max(c.len_utf8())
        };
        let (now, after) = rest.split_at(n);
        rest = after;
        out += now;
        match (now, &mut head) {
            ("for" | "while" | "loop", _) => head = Some(0),
            ("(", Some(open)) => *open += 1,
            (")", Some(open)) => *open -= 1,
            ("{", Some(0)) => {
                out += &format!(" if rustcut_spent({}u) {{ break; }} ", cost(loops));
                (head, loops) = (None, loops + 1);
            }
            _ => {}
        }
    }
    out
}

/// how long the comment is that `text` begins with, they can stand in each other
fn block_comment(text: &str) -> usize {
    let (mut at, mut deep) = (0, 0);
    while let Some(next) = text[at..].find(['/', '*']).map(|i| at + i) {
        at = next + 2;
        match text.get(next..at) {
            Some("/*") => deep += 1,
            Some("*/") => deep -= 1,
            _ => at = next + 1,
        }
        if deep == 0 {
            return at;
        }
    }
    text.len()
}

#[derive(Clone, Copy, Default)]
struct Cost {
    /// for one pixel, without what loops pay by themselves
    once: u64,
    /// everything that is written there, each loop once
    long: u64,
}

impl Cost {
    fn and(self, o: Cost) -> Cost {
        Cost { once: self.once.saturating_add(o.once), long: self.long.saturating_add(o.long) }
    }
    /// only one of the two is done
    fn or(self, o: Cost) -> Cost {
        Cost { once: self.once.max(o.once), long: self.long.saturating_add(o.long) }
    }
}

struct Count<'a> {
    module: &'a Module,
    done: HashMap<Handle<Function>, Cost>,
    /// by the number of a loop, what one round costs
    rounds: HashMap<u32, u64>,
}

impl Count<'_> {
    fn function(&mut self, f: &Function) -> Result<Cost, Wrong> {
        let bytes = |ty| self.module.types[ty].inner.try_size(self.module.to_ctx()).unwrap_or(u32::MAX) as u64;
        let own = f.local_variables.iter().map(|(_, v)| bytes(v.ty) / 16).sum();
        Ok(self.block(f, &f.body)?.and(Cost { once: own, long: own }))
    }

    fn block(&mut self, f: &Function, block: &Block) -> Result<Cost, Wrong> {
        let one = |n: u64| Cost { once: n, long: n };
        let mut all = Cost::default();
        for s in block.iter() {
            all = all.and(match s {
                Statement::Emit(range) => {
                    let looks = |e: &Expression| matches!(e, Expression::ImageSample { .. } | Expression::ImageLoad { .. });
                    one(range.clone().map(|h| if looks(&f.expressions[h]) { LOOK } else { 1 }).sum())
                }
                Statement::Block(b) => self.block(f, b)?,
                Statement::If { accept, reject, .. } => self.block(f, accept)?.or(self.block(f, reject)?).and(one(1)),
                Statement::Switch { cases, .. } => {
                    let mut most = one(1);
                    for c in cases {
                        most = most.or(self.block(f, &c.body)?);
                    }
                    most
                }
                Statement::Loop { body, continuing, .. } => {
                    let round = self.block(f, body)?.and(self.block(f, continuing)?);
                    // one that `with_ends` did not see would have no end
                    let Some(n) = self.number(f, body) else {
                        return Err(wrong(t!("This loop is written in a way that rustcut does not understand")));
                    };
                    self.rounds.insert(n, round.once.max(1));
                    Cost { once: 1, long: round.long }
                }
                Statement::Call { function, .. } => self.done.get(function).copied().unwrap_or(one(u64::MAX)).and(one(1)),
                _ => one(1),
            });
        }
        Ok(all)
    }

    /// the number `with_ends` gave to the loop with this body
    fn number(&self, f: &Function, body: &Block) -> Option<u32> {
        body.iter().find_map(|s| match s {
            Statement::Block(b) => self.number(f, b),
            Statement::Call { function, arguments, .. } if self.module.functions[*function].name.as_deref() == Some("rustcut_spent") => {
                match f.expressions[*arguments.first()?] {
                    Expression::Literal(naga::Literal::U32(n)) => Some(n),
                    _ => None,
                }
            }
            _ => None,
        })
    }
}

/// Reads an effect from a file, has the driver build it, and draws some of it as large as 4K, with its values as they are at the
/// begin and at both ends. This can hang or kill the program when the driver is bad, so it runs in one of its own.
pub fn try_effect(gpu: &Gpu, text: &str) -> Result<(), Wrong> {
    let kind = read_effect(text)?.look();
    guarded(kind)?;
    let mut chain = Chain::new(gpu, gpu.device.create_sampler(&Default::default()));
    let pipes = chain.load(gpu, kind).map_err(|e| Wrong { line: None, says: short(&e) })?;
    let most = gpu.device.limits().max_texture_dimension_2d;
    let size = (3840.min(most), 2160.min(most));
    let [input, out] = [(); 2].map(|()| canvas(&gpu.device, size.0, size.1, DEEP));
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    super::begin(&mut enc, &input.create_view(&Default::default()), wgpu::LoadOp::Clear(wgpu::Color { r: 0.5, g: 0.3, b: 0.1, a: 1.0 }));
    gpu.queue.submit([enc.finish()]);
    let all = [0.0, 0.0, 1.0, 1.0];
    let scene =
        Scene { rect: all, all, unit: size.1 as f32, solid: true, time: 1.0, frame: 30, seed: 1, clip: 0, turn: [0.5, 0.5, 1.0, 0.0] };
    const PART: u32 = 32;
    let parts = [[0, 0], [size.0 / 2, size.1 / 2], [size.0 - PART, size.1 - PART]].map(|[x, y]| [x, y, PART, PART]);
    let end = |f: fn(&Value) -> f32| kind.values.iter().map(|v| if v.kind == ValueKind::Colour { v.default } else { [f(v); 4] }).collect();
    let sets: [Vec<[f32; 4]>; 3] = [EffectNow::plain(kind).values, end(|v| v.min), end(|v| v.max)];
    for values in sets {
        let e = EffectNow { mix: -1.0, values, ..EffectNow::plain(kind) };
        for (pipe, part) in pipes.iter().flat_map(|p| parts.map(|part| (p, part))) {
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            let white = chain.white.clone();
            chain.pass_on(gpu, &mut enc, pipe, [&input, &input], &white, (&e, scene, false), &out, Some(part));
            let bytes = read(gpu, enc, &out, part).map_err(|e| wrong(&e))?;
            let stopped = bytes.chunks_exact(8).any(|p| p.chunks_exact(2).all(|c| unhalf(u16::from_le_bytes([c[0], c[1]])) == STOPPED));
            if stopped {
                return Err(wrong(t!("It has loops that are too long for one pixel, so parts of the picture would stay as they are")));
            }
        }
    }
    Ok(())
}

/// the pixels of one part
fn read(gpu: &Gpu, mut enc: wgpu::CommandEncoder, from: &wgpu::Texture, [x, y, w, h]: [u32; 4]) -> Result<Vec<u8>, String> {
    let row = (w * 8).next_multiple_of(256);
    let usage = wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ;
    let buffer =
        gpu.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (row * h) as u64, usage, mapped_at_creation: false });
    let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None };
    let from = wgpu::TexelCopyTextureInfo { origin: wgpu::Origin3d { x, y, z: 0 }, ..from.as_image_copy() };
    let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
    enc.copy_texture_to_buffer(from, wgpu::TexelCopyBufferInfo { buffer: &buffer, layout }, size);
    let at = gpu.queue.submit([enc.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    buffer.map_async(wgpu::MapMode::Read, .., move |r| _ = tx.send(r.is_ok()));
    Grab { buffer, parts: vec![(0, w as usize * 8, row as usize, h as usize)], at, rx }.read(gpu)
}

/// the last line of what a driver or wgpu says
fn short(text: &str) -> String {
    let line = text.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("");
    line.chars().take(200).collect()
}

#[cfg(test)]
#[path = "effect_file_tests.rs"]
mod tests;
