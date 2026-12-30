// Cells of a honeycomb open one after the other, with a glowing rim.
fn honeycomb(uv: vec2f) -> vec4f {
    let size = 0.03 + v.size * 0.3;
    let p = square(uv) / size;
    let s = vec2f(1.0, 1.7320508);
    // the closer one of two grids of rectangles
    let one = floor(p / s) + 0.5;
    let two = floor((p - 0.5 * s) / s) + 1.0;
    let a = p - one * s;
    let b = p - two * s;
    let near = dot(a, a) < dot(b, b);
    let q = abs(select(b, a, near));
    let id = select(two, one, near) * s;
    let d = max(dot(q, s * 0.5), q.x);
    let cell = vec2i(round(id * vec2f(2.0, 2.0)));
    let far = length(vec2f(e.size.x / e.size.y, 1.0)) * 0.5;
    let way = select(length(id * size) / far, 1.0 - length(id * size) / far, v.way == 1u);
    let late = clamp(way * 0.8 + random(cell, 81u) * 0.2, 0.0, 1.0);
    let x = clamp((clamp(now(), 0.0, 1.0) * 1.35 - late) / 0.35, 0.0, 1.0);
    let grow = x * 0.5;
    let k = select(clamp((grow - d) * size * e.size.y + 0.5, 0.0, 1.0), 1.0, x >= 1.0) * step(1e-4, x);
    let c = cross(old_at(uv), new_at(uv), k);
    let rim = exp(-abs(d - grow) * 16.0) * sin(3.14159265 * x);
    return lit(c, v.colour.rgb * v.colour.a * rim * 1.3);
}
