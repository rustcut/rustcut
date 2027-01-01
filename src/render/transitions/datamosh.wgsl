// The old side stands still, `src` of the first pass is the new one as it began, and in the place of the new picture lies where every
// cell comes from, see renderer/mosh.rs. A video without its key frame adds to the old picture only what changed in the new one.
// e.turn.w: cells in a height of the canvas, 0 on cards, where nobody knows the movement.
fn origin(uv: vec2f) -> vec2f {
    if e.turn.w > 0.0 {
        let most = vec2i(textureDimensions(mask)) - 1;
        let p = uv * vec2f(e.size.x / e.size.y, 1.0);
        let far = textureLoad(mask, clamp(vec2i(floor(p * e.turn.w)), vec2i(0), most), 0).xy;
        return uv + far * vec2f(e.size.y / e.size.x, 1.0);
    }
    let block = floor(uv * vec2f(e.size.x / e.size.y, 1.0) / v.size);
    let way = vec2f(noise(block * 0.16, 93u), noise(block * 0.16 + 40.0, 94u)) - vec2f(0.15, 0.4);
    return uv - way * clock() * 0.5 * v.push;
}
fn dragged(uv: vec2f) -> vec4f {
    let p = clamp(origin(uv), 0.5 / e.size, 1.0 - 0.5 / e.size);
    return old_at(p) - select(vec4f(0.0), textureSampleLevel(src, smp, p, 0.0) * v.through, e.solid == 1u);
}
fn healed(uv: vec2f) -> vec4f {
    let now = new_at(uv);
    let block = vec2i(floor(uv * vec2f(e.size.x / e.size.y, 1.0) / v.size));
    let heals = clamp((clock() - 1.0 + v.heal) / max(v.heal, 0.001), 0.0, 1.0);
    if random(block, 92u) < heals {
        return now;
    }
    let c = textureSampleLevel(src, smp, uv, 0.0) + select(vec4f(0.0), now * v.through, e.solid == 1u);
    let a = clamp(c.a, 0.0, 1.0);
    return vec4f(clamp(c.rgb, vec3f(0.0), vec3f(a)), a);
}
