//! rustcut transition 1
//! id: rustcut-melt
//! name: Melt
//! words: drip doom columns fall retro game
//! by: rustcut
//! licence: CC0-1.0
//! value: strips  number   min 10  max 200  step 1  default 80  name "Strips"
//! value: ragged  percent  default 45  name "Uneven"

fn draw(uv: vec2f) -> vec4f {
    let strip = floor(uv.x * v.strips);
    let near = noise(vec2f(strip * 0.13, 0.5), 5u) * 0.7 + random(vec2i(i32(strip), 0), 9u) * 0.3;
    let wait = near * v.ragged * 0.7;
    let t = clamp((now() - wait) / (1.0 - wait), 0.0, 1.0);
    // it hangs for a moment and then falls
    let down = t * t * (1.0 + 0.15 * sin(t * 3.1415927));
    let old = old_at(uv - vec2f(0.0, down));
    let gone = step(uv.y, down) * step(0.0001, now());
    return cross(old, new_at(uv), max(gone, step(1.0, t)));
}
