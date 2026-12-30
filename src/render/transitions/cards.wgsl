// The camera steps back, goes over to the next picture and comes close again.
fn card(p: vec2f, middle_of: vec2f, size: f32, new_side: bool) -> vec4f {
    let half = 0.5 * vec2f(e.size.x / e.size.y, 1.0);
    let q = (p - middle_of) / size;
    let m = smoothstep(0.0, 0.25, middle());
    let r = v.round * 0.3 * m;
    let away = abs(q) - half + r;
    let d = length(max(away, vec2f(0.0))) + min(max(away.x, away.y), 0.0) - r;
    let k = select(1.0, clamp(0.5 - d * size * e.size.y, 0.0, 1.0), m > 0.0);
    let c = select(old_at(unsquare(q)), new_at(unsquare(q)), new_side);
    // its shadow comes first, so it lies below both
    let shadow = exp(-max(d, 0.0) * 16.0) * 0.45 * m * (1.0 - k) * c.a;
    return over(c * k, vec4f(0.0, 0.0, 0.0, shadow));
}
fn cards(uv: vec2f) -> vec4f {
    let x = clamp(now(), 0.0, 1.0);
    let w = way_of(v.way);
    let far = smoothstep(0.0, 0.4, x) * (1.0 - smoothstep(0.6, 1.0, x));
    let size = 1.0 - (0.15 + 0.6 * v.far) * far;
    let step_of = w * vec2f(e.size.x / e.size.y, 1.0) * size * (1.0 + 0.08 * far);
    let go = smoothstep(0.2, 0.8, x);
    let p = square(uv);
    let c = over(card(p, step_of * go, size, false), backdrop(uv, v.back));
    return over(card(p, step_of * (go - 1.0), size, true), c);
}
