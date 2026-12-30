// The old picture runs down in columns, some earlier than others, as in a famous game of 1993.
fn melt(uv: vec2f) -> vec4f {
    let wide = e.size.x / e.size.y;
    let n = max(round(v.many * wide), 1.0);
    let i = floor(uv.x * n);
    // neighbours start nearly together
    let late = clamp(noise(vec2f(i * 0.45, 0.5), 151u) * 0.75 + random(vec2i(i32(i), 7), 152u) * 0.25, 0.0, 1.0) * v.late * 0.6;
    let x = max(clamp(now(), 0.0, 1.0) - late, 0.0) / (1.0 - 0.6 * v.late);
    let by = x * x * 0.7 + x * 0.35;
    let at = vec2f(uv.x, uv.y - by * step(1e-5, x));
    let k = clamp(at.y * e.size.y + 0.5, 0.0, 1.0);
    let film = old_at(at);
    let above = max(-at.y, 0.0);
    let next = new_at(uv);
    let under = vec4f(next.rgb * (1.0 - 0.4 * exp(-above * 14.0) * step(1e-5, x) * (1.0 - x)), next.a);
    return cross(under, film, select(k, 1.0, x <= 0.0) * step(by, 1.02));
}
