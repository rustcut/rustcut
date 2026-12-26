//! rustcut effect 1
//! id: ID
//! name: NAME
//! words: vignette edges frame
//! value: amount  percent  default 70  name "Strength"
//! value: size    percent  max 150  default 80  name "Size"
//! value: tone    colour   default #ff7a1a  name "Colour"
//! value: centre  point    name "Centre"

// Save this file and rustcut shows what you changed at once. What there is besides src_at is in docs/EFFECTS.md
fn draw(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    // how far this pixel is from the centre, 0.5 is the upper and the lower edge
    let far = length(seen_from(uv, v.centre));
    let edge = smoothstep(v.size * 0.5, v.size * 0.5 + 0.6, far) * v.amount;
    // colours are multiplied with their alpha, pure() takes that away again
    let warm = pure(c) * mix(vec3f(1.0), v.tone.rgb, edge) * (1.0 - 0.6 * edge);
    return vec4f(warm * c.a, c.a);
}
