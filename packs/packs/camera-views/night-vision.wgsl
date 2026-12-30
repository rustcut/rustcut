//! rustcut effect 1
//! id: rustcut-night-vision
//! name: Night vision
//! words: green dark army goggles noise
//! by: rustcut
//! licence: CC0-1.0
//! value: gain    number   min 0.5  max 5  default 1  name "Brightness"
//! value: grain   percent  default 22  name "Grain"
//! value: tube    percent  default 80  name "Dark edges"
//! value: colour  colour   default #5cff6a  name "Colour"

fn draw(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let cell = vec2i(uv * vec2f(900.0, 506.0));
    let speck = (random(cell, u32(e.frame)) - 0.5) * v.grain;
    let far = length(seen_from(uv, vec2f(0.0)));
    let edge = 1.0 - smoothstep(0.42, 1.0, far) * v.tube;
    let lines = 0.94 + 0.06 * cos(uv.y * 1100.0);
    let light = 1.0 - exp(-luma(pure(c)) * v.gain * 1.6);
    let seen = max(light + speck * (0.35 + light), 0.0) * edge * lines;
    let rgb = mix(v.colour.rgb * seen, vec3f(1.0), smoothstep(0.75, 1.3, seen) * 0.6);
    return vec4f(rgb * c.a, c.a);
}
