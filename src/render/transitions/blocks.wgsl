// Squares of the new picture pop up one after the other.
fn blocks(uv: vec2f) -> vec4f {
    let wide = e.size.x / e.size.y;
    let n = max(round(vec2f(v.many * wide, v.many)), vec2f(1.0));
    let id = clamp(floor(uv * n), vec2f(0.0), n - 1.0);
    let q = uv * n - id - 0.5;
    let at = (id + 0.5) / n;
    var late = 0.0;
    switch v.order {
        case 1u: { late = f32((i32(id.x) + i32(id.y)) & 1) * 0.75 + 0.25 * at.x; }
        case 2u: { late = (at.x + at.y) * 0.5; }
        case 3u: { late = length((at - 0.5) * 2.0) * 0.70710678; }
        default: { late = random(vec2i(id), 121u); }
    }
    let x = clamp((clamp(now(), 0.0, 1.0) * 1.35 - late) / 0.35, 0.0, 1.0);
    // a little too large before it rests
    let grow = 1.0 - pow(1.0 - x, 3.0) + 0.35 * sin(3.14159265 * x) * x * (1.0 - x) * 2.0;
    let d = max(abs(q.x), abs(q.y)) - 0.5 * grow;
    let k = select(clamp(0.5 - d * e.size.y / n.y, 0.0, 1.0), 1.0, x >= 1.0) * step(1e-4, x);
    let into = (id + 0.5 + q / max(mix(grow, 1.0, 0.5), 0.05)) / n;
    let next = new_at(into);
    return cross(old_at(uv), vec4f(burnt(pure(next) * (1.0 + 0.25 * (1.0 - x))) * next.a, next.a), k);
}
