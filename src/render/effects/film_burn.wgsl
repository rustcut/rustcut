// Light eats into the film: it swells from the edges, white inside and deep red where it ends, and goes back again.
fn burn(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    if v.amount <= 0.0 {
        return c;
    }
    let half = (e.all.zw - e.all.xy) * e.size / e.unit * 0.5;
    let p = seen_from(uv, vec2f(0.0));
    let t = e.time * v.speed;
    // one after the other, each from another side
    var heat = 0.0;
    for (var i = 0u; i < 2u; i++) {
        let s = t * 0.5 + 0.28 + 0.5 * f32(i);
        let n = i32(floor(s));
        let swell = pow(sin(fract(s) * 3.14159265), 1.5);
        let side = towards(360.0 * random(vec2i(n, i32(i)), 530u));
        let edge = dot(p, side) / dot(half, abs(side));
        let wild = clouds(p * 1.5 + side * s * 1.1 + f32(n) * 5.0, 531u + i) + 0.3 * clouds(p * 4.5 - side * t * 0.5, 533u);
        heat = max(heat, swell * (0.55 + 0.62 * edge + (wild - 0.62) * 1.5) + (swell - 1.0) * 0.5);
    }
    heat = max(heat, 0.0) * (0.5 + 1.1 * v.amount);
    let tint = mix(vec3f(1.0), v.colour.rgb * 1.3, 0.8);
    let light = (vec3f(1.9, 0.34, 0.05) * pow(heat, 1.5) + vec3f(1.2, 1.1, 0.35) * pow(heat, 3.5) + vec3f(1.0) * pow(heat, 7.0)) * 1.5;
    let q = pure(c);
    let out = 1.0 - (1.0 - q) * exp(-light * tint * v.colour.a);
    return vec4f((out + dither(uv)) * c.a, c.a);
}
