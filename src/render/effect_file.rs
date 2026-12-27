//! Shaders of strangers. wgsl can only read the pictures it is given and write its own pixel, and naga refuses what reaches
//! further. What it does not stop is work without an end, which hangs the graphics card and with it all that is drawn. So
//! every loop pays for each round out of a sum that a pixel has, and what is not in a loop is counted beforehand. Both is done
//! in what naga has read and wgpu gets, never in the text: a second reader of it sees other loops than the first sooner or later.
use crate::model::*;
use crate::render::chain::{Chain, DEEP, Scene, around};
use crate::render::{Gpu, Grab, canvas};
use eframe::wgpu::{self, naga};
use naga::valid::FunctionInfo;
use naga::{AddressSpace, Arena, Block, Expression, Function, Handle, Literal, Module, Span, Statement};
use std::collections::HashMap;

/// What all passes of an effect may do for one pixel together. A sum counts 1 and a look at a picture `LOOK`, so that is a
/// thousand looks. A slow card draws a picture in 4K within a second with it, systems restart a driver after two.
pub(super) const WORK: u64 = 32 << 10;
const LOOK: u64 = 32;
/// what asking `rustcut_spent` costs in each round of a loop
const ASKING: u64 = 8;
/// a function that cards work out in many steps
const HARD: u64 = 8;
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

/// What the loops of a pass may cost for one pixel, when the whole effect may cost `work`. None: there is not even enough for
/// what it does without them.
pub(super) fn for_loops(work: u64, kind: &EffectKind, cost: Cost) -> Option<u32> {
    let left = (work / kind.passes.len() as u64).checked_sub(cost.once)?;
    (left > 0).then_some(left as u32)
}

/// The whole shader of an effect from a file, with an end for every loop, and what its heaviest pass costs without them.
/// Err when it can not be let run.
pub(super) fn guarded(kind: &EffectKind) -> Result<(Module, Cost), Wrong> {
    if kind.shader.contains("rustcut_") {
        return Err(wrong(t!("Words with rustcut_ are taken, choose others")));
    }
    let more = format!(
        "var<private> rustcut_left: u32;\n\
         fn rustcut_spent(n: u32) -> bool {{\n\
             if rustcut_left <= n {{\n rustcut_left = 0u;\n return true;\n }}\n\
             rustcut_left -= n;\n return false;\n}}\n\
         fn rustcut_end(c: vec4f, uv: vec2f) -> vec4f {{\n\
             if rustcut_left > 0u {{\n return finish(c, uv);\n }}\n\
             if e.mix < 0.0 {{\n return vec4f({STOPPED:?});\n }}\n\
             return textureSampleLevel(orig, smp, uv, 0.0);\n}}\n"
    );
    let around = around(kind, &more);
    let text = around.join(kind.shader);
    let user = around[0].len()..text.len() - around[1].len();
    let line = |spans: &[std::ops::Range<usize>]| {
        let at = spans.iter().find(|s| user.contains(&s.start))?.start;
        Some(text[user.start..at].matches('\n').count() + 1)
    };
    let mut module = naga::front::wgsl::parse_str(&text).map_err(|e| {
        let spans: Vec<_> = e.labels().filter_map(|l| l.0.to_range()).collect();
        let taken = |s: &std::ops::Range<usize>| kind.values.iter().find(|v| text.get(s.clone()) == Some(v.key));
        match (line(&spans), spans.iter().find_map(taken)) {
            (None, Some(v)) => wrong(&tf!("“{}” is taken, choose another word", v.key)),
            (line, _) => Wrong { line, says: e.message().into() },
        }
    })?;
    for (_, v) in module.global_variables.iter() {
        let ours = ["e", "v", "src", "orig", "smp", "mask"].contains(&v.name.as_deref().unwrap_or(""));
        if !ours && (v.binding.is_some() || v.space != AddressSpace::Private) {
            return Err(wrong(t!("An effect can only read the pictures it's given, so it can't have a variable of that kind")));
        }
    }
    if module.overrides.iter().next().is_some() {
        return Err(wrong(t!("Write const instead of override")));
    }
    let bytes = |ty: Handle<naga::Type>| module.types[ty].inner.try_size(module.to_ctx()).unwrap_or(u32::MAX);
    if module.types.iter().any(|(ty, _)| bytes(ty) > LARGEST) {
        return Err(wrong(t!("A variable is too large, the limit is 16 KB")));
    }
    // no function can call itself, so this is the most that is there at a time
    let locals = module.functions.iter().flat_map(|(_, f)| f.local_variables.iter()).map(|(_, v)| v.ty);
    let all = module.global_variables.iter().map(|(_, v)| v.ty).chain(locals);
    if all.map(|ty| bytes(ty) as u64).sum::<u64>() > 2 * LARGEST as u64 {
        return Err(wrong(t!("Its variables are too large together, the limit is 16 KB")));
    }
    let checks = naga::valid::ValidationFlags::all();
    let info = naga::valid::Validator::new(checks, naga::valid::Capabilities::empty()).validate(&module).map_err(|e| {
        let spans: Vec<_> = e.spans().filter_map(|s| s.0.to_range()).collect();
        // the first ones only say in which function it is
        let mut last: &dyn std::error::Error = e.as_inner();
        while let Some(next) = last.source() {
            last = next;
        }
        Wrong { line: line(&spans), says: last.to_string() }
    })?;

    let (mut functions, mut passes) = (module.functions.take(), std::mem::take(&mut module.entry_points));
    let spent = functions.iter().find(|f| f.1.name.as_deref() == Some("rustcut_spent")).unwrap().0;
    let mut guard = Guard { module: &module, share: WORK / kind.passes.len() as u64, spent, done: HashMap::new() };
    // whoever is called stands before the one who calls
    for (h, f) in functions.iter_mut() {
        let cost = guard.function(&info[h], f)?;
        guard.done.insert(h, cost);
    }
    // each pixel begins with fresh ones
    let private = module.global_variables.iter().filter(|(_, v)| v.space == AddressSpace::Private);
    let fresh = private.map(|(_, v)| guard.steps(&module.types[v.ty].inner)).sum();
    let mut most = Cost::default();
    for (i, f) in passes.iter_mut().enumerate() {
        let c = guard.function(info.get_entry_point(i), &mut f.function)?.and(Cost::both(fresh));
        most = Cost { once: most.once.max(c.once), long: most.long.max(c.long), loops: most.loops | c.loops };
    }
    (module.functions, module.entry_points) = (functions, passes);
    Ok((module, most))
}

#[derive(Clone, Copy, Default)]
pub(super) struct Cost {
    /// for one pixel, without what loops pay by themselves
    pub once: u64,
    /// everything that is written there, each loop once
    long: u64,
    /// there are some, so it can cost all that it may
    pub loops: bool,
}

impl Cost {
    fn both(n: u64) -> Cost {
        Cost { once: n, long: n, loops: false }
    }
    fn and(self, o: Cost) -> Cost {
        Cost { once: self.once.saturating_add(o.once), long: self.long.saturating_add(o.long), loops: self.loops | o.loops }
    }
    /// only one of the two is done
    fn or(self, o: Cost) -> Cost {
        Cost { once: self.once.max(o.once), long: self.long.saturating_add(o.long), loops: self.loops | o.loops }
    }
}

/// Counts what everything costs, and has every loop pay for a round before it begins with it.
struct Guard<'a> {
    module: &'a Module,
    share: u64,
    /// `rustcut_spent`
    spent: Handle<Function>,
    done: HashMap<Handle<Function>, Cost>,
}

impl Guard<'_> {
    fn function(&self, info: &FunctionInfo, f: &mut Function) -> Result<Cost, Wrong> {
        let own = f.local_variables.iter().map(|(_, v)| self.steps(&self.module.types[v.ty].inner)).sum();
        // tables of numbers are in none of the statements
        let numbers = f.expressions.iter().filter(|(_, e)| matches!(e, Expression::Literal(_) | Expression::ZeroValue(_))).count();
        let own = Cost { once: own, long: own + numbers as u64, loops: false };
        let all = self.block(info, &mut f.expressions, &mut f.body)?.and(own);
        if all.once >= self.share || all.long > LONGEST { Err(too_much()) } else { Ok(all) }
    }

    /// what it costs to copy one of these, nothing for a single number
    fn steps(&self, ty: &naga::TypeInner) -> u64 {
        ty.try_size(self.module.to_ctx()).unwrap_or(u32::MAX) as u64 / 16
    }

    fn block(&self, info: &FunctionInfo, all: &mut Arena<Expression>, block: &mut Block) -> Result<Cost, Wrong> {
        let copy = |h: Handle<Expression>| self.steps(info[h].ty.inner_with(&self.module.types));
        let mut sum = Cost::default();
        for s in block.iter_mut() {
            sum = sum.and(match s {
                Statement::Emit(range) => Cost::both(
                    range
                        .clone()
                        .map(|h| match all[h] {
                            Expression::ImageSample { .. } | Expression::ImageLoad { .. } => LOOK,
                            // for a place in an array that is no variable drivers get a copy of all of it
                            Expression::Access { base, .. } => copy(h).max(1) + copy(base),
                            Expression::Math { fun, .. } if hard(fun) => HARD,
                            _ => copy(h).max(1),
                        })
                        .sum(),
                ),
                Statement::Block(b) => self.block(info, all, b)?,
                Statement::If { accept, reject, .. } => {
                    self.block(info, all, accept)?.or(self.block(info, all, reject)?).and(Cost::both(1))
                }
                Statement::Switch { cases, .. } => {
                    let mut most = Cost::both(1);
                    for c in cases {
                        most = most.or(self.block(info, all, &mut c.body)?);
                    }
                    most
                }
                Statement::Loop { body, continuing, .. } => {
                    let round = self.block(info, all, body)?.and(self.block(info, all, continuing)?).and(Cost::both(ASKING));
                    // it could never go around once
                    if round.once >= self.share {
                        return Err(too_much());
                    }
                    body.splice(0..0, self.way_out(all, round.once as u32));
                    Cost { once: 1, long: round.long, loops: true }
                }
                Statement::Call { function, arguments, result } => {
                    let given = arguments.iter().chain(result.iter()).map(|h| copy(*h)).sum::<u64>();
                    self.done.get(function).ok_or_else(too_much)?.and(Cost::both(given + 1))
                }
                Statement::Store { value, .. } | Statement::Return { value: Some(value) } => Cost::both(copy(*value).max(1)),
                _ => Cost::both(1),
            });
        }
        Ok(sum)
    }

    /// `if rustcut_spent(cost) { break; }`
    fn way_out(&self, all: &mut Arena<Expression>, cost: u32) -> Block {
        let cost = all.append(Expression::Literal(Literal::U32(cost)), Span::default());
        let over = all.append(Expression::CallResult(self.spent), Span::default());
        let accept = Block::from_vec(vec![Statement::Break]);
        Block::from_vec(vec![
            Statement::Call { function: self.spent, arguments: vec![cost], result: Some(over) },
            Statement::If { condition: over, accept, reject: Block::new() },
        ])
    }
}

fn hard(fun: naga::MathFunction) -> bool {
    use naga::MathFunction::*;
    matches!(fun, Acos | Asin | Atan | Atan2 | Acosh | Asinh | Atanh | Sinh | Cosh | Tanh | Tan | Pow)
}

fn too_much() -> Wrong {
    wrong(t!("This is too much work for one pixel"))
}

/// Can this text be read at all? Constants made of constants can fill any memory while naga works them out, so this ends the
/// program when it needs too much. For one that was started only to try an effect.
pub fn read_carefully(text: &str) -> Result<(), Wrong> {
    const ENOUGH: usize = 256 << 20;
    let kind = read_effect(text)?.look();
    crate::memory::limited(ENOUGH, t!("It needs too much memory"), || guarded(kind).map(|_| ()))
}

/// Reads an effect from a file, has the driver build it, and draws some of it as large as 4K, with its values as they are at the
/// begin and at both ends. This can hang or kill the program when the driver is bad, so it runs in one of its own.
pub fn try_effect(gpu: &Gpu, text: &str) -> Result<(), Wrong> {
    let kind = read_effect(text)?.look();
    let (_, cost) = guarded(kind)?;
    let mut chain = Chain::new(gpu, gpu.device.create_sampler(&Default::default()));
    chain.left = for_loops(WORK, kind, cost).ok_or_else(too_much)?;
    let pipes = chain.load(gpu, kind).map_err(|e| Wrong { line: None, says: short(&e) })?.passes;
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
