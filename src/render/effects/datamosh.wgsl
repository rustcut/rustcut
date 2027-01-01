// `src` of the first pass is the old picture, and in the place of the mask lies where every cell of the picture comes from in it,
// see renderer/mosh.rs. e.turn: cells in a height of the picture, how far it has healed, how large a block is there.
fn high() -> f32 {
    return (e.all.w - e.all.y) * e.size.y;
}
fn dragged(uv: vec2f) -> vec4f {
    let p = (uv - e.all.xy) * e.size / high();
    let most = vec2i(textureDimensions(mask)) - 1;
    let far = textureLoad(mask, clamp(vec2i(floor(p * e.turn.x)), vec2i(0), most), 0).xy;
    return src_at(uv + to_uv(far * high()));
}
fn healed(uv: vec2f) -> vec4f {
    let now = textureLoad(orig, vec2i(uv * e.size), 0);
    let block = vec2i(floor((uv - e.all.xy) * e.size / high() / e.turn.z));
    // a block that has healed stays so, and the weakest go first
    let dice = random(block, 91u);
    if dice >= v.amount || random(block, 92u) < e.turn.y {
        return now;
    }
    let old = textureLoad(src, vec2i(uv * e.size), 0);
    let c = mix(old, now, v.through);
    // what moved out of a thing with a shape of its own ends at it
    return select(c * clamp(now.a / max(c.a, 1e-4), 0.0, 1.0), c, e.solid == 1u);
}
