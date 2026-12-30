// The old picture parts in the middle, and the new one comes closer behind it.
fn split(uv: vec2f) -> vec4f {
    let wide = e.size.x / e.size.y;
    let w = towards(v.angle);
    let p = square(uv);
    let x = max(now(), 0.0);
    // so far that both halves are outside, whichever way they go
    let by = x * (0.5 * (abs(w.x) * wide + abs(w.y)) + 0.02);
    let s = dot(p, w);
    let side = select(-1.0, 1.0, s > 0.0);
    let d = abs(s) - by;
    let gone = unsquare(p - w * side * by);
    let grow = 1.0 + v.zoom * 0.5 * (1.0 - clamp(now(), 0.0, 1.0));
    var c = new_at(unsquare(p / grow));
    let dark = exp(-max(-d, 0.0) * 14.0) * 0.55 * smoothstep(0.0, 0.05, x);
    c = vec4f(c.rgb * (1.0 - max(dark, 0.4 * v.zoom * (1.0 - x))), c.a);
    let line = v.line * smoothstep(0.0, 0.1, x);
    c = over(vec4f(v.colour.rgb, 1.0) * v.colour.a * clamp((d + line) * e.size.y + 0.5, 0.0, 1.0) * step(1e-5, line), c);
    let k = clamp(d * e.size.y + 0.5, 0.0, 1.0) * inside(gone, 1.0);
    return cross(c, old_at(gone), select(k, 1.0, x <= 0.0));
}
