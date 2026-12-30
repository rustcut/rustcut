// An old television is switched off and on again: a line, a dot, and back.
fn tv(uv: vec2f) -> vec4f {
    let x = clamp(now(), 0.0, 1.0);
    let old_side = x < 0.5;
    // 0 the whole picture, 1 a dot
    let t = select((1.0 - x) * 2.0, x * 2.0, old_side);
    let p = square(uv);
    let wide = e.size.x / e.size.y;
    let high = mix(1.0, 0.004, smoothstep(0.0, 0.55, t));
    let long = mix(1.0, 0.0, smoothstep(0.55, 0.92, t));
    let q = p / vec2f(max(long, 1e-3), high);
    let at = unsquare(q);
    let c = select(new_at(at), old_at(at), old_side);
    let k = select(inside(at, high), 1.0, t <= 0.0);
    let hot = smoothstep(0.1, 0.6, t);
    let film = vec4f(burnt(pure(c) * (1.0 + 0.8 * hot) + vec3f(0.75, 0.85, 1.0) * pow(hot, 4.0)), 1.0) * c.a;
    // what glows around the line
    let away = length(vec2f(max(abs(p.x) - 0.5 * wide * long, 0.0), max(abs(p.y) - 0.5 * high, 0.0) * 1.6));
    let after = 1.0 - smoothstep(0.9, 1.0, t);
    let glow = (exp(-away * 38.0) + 0.25 * exp(-away * 9.0)) * hot * after * v.glow * 2.0;
    let dark = vec4f(0.0, 0.0, 0.0, 1.0) * mix(old_at(uv).a, new_at(uv).a, x);
    return lit(over(film * k * after, dark), vec3f(0.55, 0.75, 1.0) * glow * dark.a);
}
