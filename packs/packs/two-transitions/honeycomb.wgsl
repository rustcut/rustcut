//! rustcut transition 1
//! id: rustcut-honeycomb
//! name: Honeycomb
//! words: hexagon cells bees tiles
//! by: rustcut
//! licence: CC0-1.0
//! value: cells  number   min 3  max 30  default 9  name "Cells"
//! value: way    angle    default 25  name "Angle"
//! value: edge   colour   default #ffb21a  name "Edge"
//! value: glow   percent  default 70  name "Edge strength"

// how far a place is from the edge of its cell, and the middle of that cell
fn cell(p: vec2f) -> vec3f {
    let s = vec2f(1.0, 1.7320508);
    let a = p - s * floor(p / s + 0.5);
    let q = p - s * 0.5;
    let b = q - s * floor(q / s + 0.5);
    let d = select(b, a, dot(a, a) < dot(b, b));
    let far = max(abs(d.x), dot(abs(d), vec2f(0.5, 0.8660254)));
    return vec3f(0.5 - far, p - d);
}

fn draw(uv: vec2f) -> vec4f {
    let c = cell(square(uv) * v.cells);
    let far = 0.5 - c.x;
    let along = clamp(dot(c.yz / v.cells, towards(v.way)) / 2.1 + 0.5, 0.0, 1.0);
    let late = along * 0.6 + random(vec2i(round(c.yz * 4.0)), 3u) * 0.12;
    let grown = clamp((now() - late) / 0.28, 0.0, 1.0);
    // the new picture grows from the middle of each cell, a little too small at first and too large in the end
    let reach = grown * 0.6 - 0.03;
    let mixed = cross(old_at(uv), new_at(uv), 1.0 - smoothstep(-0.02, 0.02, far - reach));
    let ring = smoothstep(0.07, 0.0, abs(far - reach)) * sin(grown * 3.1415927) * v.glow;
    return vec4f(mix(mixed.rgb, v.edge.rgb * mixed.a, ring), mixed.a);
}
