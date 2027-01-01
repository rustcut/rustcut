// The old side stands still, `src` of the first pass is the new one as it began, and in the place of the new picture lies where every
// cell comes from, see renderer/mosh.rs. A video without its key frame adds to the old picture only what changed in the new one.
// e.turn.w: cells in a height of the canvas, 0 for a photo and on cards, where nothing moves.
// Where a place comes from, and in z whether the new picture is already seen there
const FRESH = -8.0;
fn origin(uv: vec2f) -> vec3f {
    if e.turn.w > 0.0 {
        let most = vec2i(textureDimensions(mask)) - 1;
        let p = uv * vec2f(e.size.x / e.size.y, 1.0);
        let far = textureLoad(mask, clamp(vec2i(floor(p * e.turn.w)), vec2i(0), most), 0).xyz;
        return vec3f(uv + far.xy * vec2f(e.size.y / e.size.x, 1.0), far.z);
    }
    let block = floor(uv * vec2f(e.size.x / e.size.y, 1.0) / v.size);
    let way = vec2f(noise(block * 0.16, 93u), noise(block * 0.16 + 40.0, 94u)) - vec2f(0.15, 0.4);
    return vec3f(uv - way * clock() * 0.5 * v.push, 0.0);
}
fn dragged(uv: vec2f) -> vec4f {
    let o = origin(uv);
    if o.z > 0.5 {
        return vec4f(0.0, 0.0, 0.0, FRESH);
    }
    let p = clamp(o.xy, 0.5 / e.size, 1.0 - 0.5 / e.size);
    return old_at(p) - select(vec4f(0.0), textureSampleLevel(src, smp, p, 0.0) * v.through, e.solid == 1u);
}
// From 0 to 1, in which order blocks heal: whole places one after the other, and not evenly.
fn weak(block: vec2i) -> f32 {
    return 0.02 + 0.96 * mix(smoothstep(0.1, 0.9, noise(vec2f(block) * 0.13, 92u)), random(block, 92u), 0.3);
}
fn healed(uv: vec2f) -> vec4f {
    let now = new_at(uv);
    let block = vec2i(floor(uv * vec2f(e.size.x / e.size.y, 1.0) / v.size));
    let heals = clamp((clock() - 1.0 + v.heal) / max(v.heal, 0.001), 0.0, 1.0);
    let old = textureLoad(src, vec2i(uv * e.size), 0);
    if weak(block) < heals || old.a == FRESH {
        return now;
    }
    let c = old + select(vec4f(0.0), now * v.through, e.solid == 1u);
    let a = clamp(c.a, 0.0, 1.0);
    return vec4f(clamp(c.rgb, vec3f(0.0), vec3f(a)), a);
}
