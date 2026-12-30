// Tiles turn over in a wave, the new picture is on their back.
fn tiles(uv: vec2f) -> vec4f {
    let wide = e.size.x / e.size.y;
    let n = max(round(vec2f(v.many * wide, v.many)), vec2f(1.0));
    let id = clamp(floor(uv * n), vec2f(0.0), n - 1.0);
    let at = (id + 0.5) / n;
    let w = way_of(v.way);
    let late = clamp(dot(at - 0.5, w) / (abs(w.x) + abs(w.y)) + 0.5, 0.0, 1.0);
    let x = clamp((clamp(now(), 0.0, 1.0) * 1.8 - late) / 0.8, 0.0, 1.0);
    let a = 3.14159265 * x * x * (3.0 - 2.0 * x);
    let new_side = a > 1.57079633;
    let b = select(a, a - 3.14159265, new_side);
    // each tile is a small sheet with a camera of its own
    let size = 1.0 / n.y;
    let p = square(uv) - square(at);
    let up = abs(w.y) > abs(w.x);
    var right = vec3f(1.0, 0.0, 0.0);
    var low = vec3f(0.0, 1.0, 0.0);
    if up { low = vec3f(0.0, cos(b), sin(b)); } else { right = vec3f(cos(b), 0.0, sin(b)); }
    let h = hit(p / size, vec3f(0.0, 0.0, 0.5 * abs(sin(b))), right, low);
    let half = 0.5 * vec2f(e.size.x / n.x, e.size.y / n.y) / (size * e.size.y);
    let d = max(abs(h.x) - half.x, abs(h.y) - half.y);
    let k = select(clamp(0.5 - d * size * e.size.y / max(h.z, 0.05), 0.0, 1.0), 1.0, abs(b) < 1e-3) * step(0.02, h.z);
    let start = unsquare(square(at) + h.xy * size);
    let c = select(old_at(start), new_at(start), new_side);
    let light = 1.0 - 0.6 * abs(sin(b)) + 0.35 * exp(-pow((b + 0.5) * 4.0, 2.0)) * step(0.001, abs(b));
    return over(vec4f(min(c.rgb * light, vec3f(c.a)), c.a) * k, backdrop(uv, v.back));
}
