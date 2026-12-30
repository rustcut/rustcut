// Discs of light out of the pictures themselves, as from lamps far out of focus.
fn bokeh(uv: vec2f) -> vec4f {
    let x = smoothstep(0.25, 0.75, now());
    let base = cross(old_at(uv), new_at(uv), x);
    let m = middle();
    let k = pow(m, 0.8) * v.amount;
    var light = vec3f(0.0);
    for (var n = 0; n < 3; n++) {
        let cell = (0.34 - f32(n) * 0.08) * (0.35 + v.size * 1.6);
        let salt = 50u + u32(n) * 10u;
        let p = square(uv) / cell + vec2f(clock() * (0.5 - f32(n) * 0.45), -clock() * (0.35 + 0.2 * f32(n))) + 0.37 * f32(n);
        for (var i = 0; i < 9; i++) {
            let id = floor(p) + vec2f(f32(i % 3), f32(i / 3)) - 1.0;
            let it = vec2i(id);
            let middle_of = id + 0.25 + 0.5 * vec2f(random(it, salt), random(it, salt + 1u));
            let r = (0.24 + 0.42 * random(it, salt + 2u)) * (0.55 + 0.45 * m);
            let d = length(p - middle_of);
            if d > r || random(it, salt + 3u) > 0.5 {
                continue;
            }
            let edge = smoothstep(0.0, 0.1, r - d);
            // brighter at its rim, and lit by what lies below its middle
            let disc = edge * (0.75 + 0.25 * smoothstep(0.5, 1.0, d / r));
            let start = tiled(unsquare((middle_of - 0.37 * f32(n)) * cell));
            let c = pure(cross_at(start, start, x));
            let on = smoothstep(random(it, salt + 4u) * 0.6, 1.0, m * 1.3);
            light += mix(c * c * 1.6 + 0.08, v.colour.rgb, v.colour.a) * disc * on * 0.4;
        }
    }
    let dim = pure(base) * (1.0 - 0.35 * k);
    return lit(vec4f(dim * base.a, base.a), light * k);
}
