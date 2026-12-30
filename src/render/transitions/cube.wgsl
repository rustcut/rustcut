// Both pictures are sides of a box that turns.
fn cube(uv: vec2f) -> vec4f {
    let wide = e.size.x / e.size.y;
    let w = way_of(v.way);
    let flat_turn = v.way < 2u;
    let half = 0.5 * select(1.0, wide, flat_turn);
    let x = clamp(now(), 0.0, 1.0);
    let a = 1.57079633 * x;
    let back = v.far * 1.6 * sin(3.14159265 * x);
    let middle_of = vec3f(0.0, 0.0, half + back);
    let p = square(uv);
    var c = backdrop(uv, v.back);
    // the old side turns away along w, the new one comes from behind
    for (var i = 0; i < 2; i++) {
        let b = a - 1.57079633 * f32(i);
        let out = vec3f(w * sin(b), -cos(b));
        let along = vec3f(w * cos(b), sin(b));
        let o = middle_of + out * half;
        if dot(o + vec3f(0.0, 0.0, EYE), out) >= 0.0 {
            continue;
        }
        let sign_of = w.x + w.y;
        var right = vec3f(1.0, 0.0, 0.0);
        var low = vec3f(0.0, 1.0, 0.0);
        if flat_turn { right = along * sign_of; } else { low = along * sign_of; }
        let h = hit(p, o, right, low);
        let light = 1.0 - v.shade * 0.75 * (1.0 - cos(b));
        let s = sheet(i == 1, h);
        c = over(vec4f(s.rgb * light, s.a), c);
    }
    return c;
}
