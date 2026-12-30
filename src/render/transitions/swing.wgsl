// The old picture comes off one of its hooks, hangs there swinging, and falls.
fn swing(uv: vec2f) -> vec4f {
    let x = clamp(now(), 0.0, 1.0);
    let wide = e.size.x / e.size.y;
    let side = select(1.0, -1.0, v.way == 0u);
    let hook = vec2f(side * wide * 0.47, -0.45);
    let a = -side * (0.1 + v.far * 0.6) * (1.0 - exp(-x * 5.0) * cos(x * 17.0)) * smoothstep(0.0, 0.04, x);
    let drop = pow(max(x - 0.55, 0.0) / 0.45, 2.0) * (1.9 + wide * 0.6);
    let p = square(uv) - hook - vec2f(0.0, drop);
    let at = unsquare(rotated(p, -a) + hook);
    let below = unsquare(rotated(p - vec2f(0.015, 0.03), -a) + hook);
    // its shadow is soft as it hangs before the wall
    let out = length(max(max(-below, below - 1.0), vec2f(0.0)) * e.size / e.size.y);
    let next = new_at(uv);
    let c = vec4f(next.rgb * (1.0 - v.shade * 0.8 * exp(-out * 22.0) * smoothstep(0.0, 0.1, x)), next.a);
    return cross(c, old_at(at), inside(at, 1.0));
}
