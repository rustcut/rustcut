// Few colours and large pixels. A pattern of dots makes the tones that are missing, as it was done then.
fn small(uv: vec2f) -> vec4f {
    return src_at(uv);
}
// 0 to 1, the order in which the pixels of 4 x 4 switch over
fn order(p: vec2i) -> f32 {
    let x = vec2u(p & vec2i(3));
    let a = ((x.x ^ x.y) & 1u) * 2u + (x.y & 1u);
    let b = (((x.x ^ x.y) >> 1u) & 1u) * 2u + ((x.y >> 1u) & 1u);
    return (f32(a * 4u + b) + 0.5) / 16.0;
}
fn colour_of(i: i32) -> vec3f {
    switch i {
        case 0: { return vec3f(0.051, 0.051, 0.102); }
        case 1: { return vec3f(0.129, 0.180, 0.361); }
        case 2: { return vec3f(0.408, 0.165, 0.361); }
        case 3: { return vec3f(0.071, 0.408, 0.314); }
        case 4: { return vec3f(0.588, 0.298, 0.188); }
        case 5: { return vec3f(0.345, 0.329, 0.361); }
        case 6: { return vec3f(0.698, 0.698, 0.737); }
        case 7: { return vec3f(0.980, 0.957, 0.910); }
        case 8: { return vec3f(0.886, 0.157, 0.275); }
        case 9: { return vec3f(0.965, 0.580, 0.157); }
        case 10: { return vec3f(0.980, 0.878, 0.275); }
        case 11: { return vec3f(0.275, 0.729, 0.314); }
        case 12: { return vec3f(0.220, 0.627, 0.910); }
        case 13: { return vec3f(0.502, 0.431, 0.667); }
        case 14: { return vec3f(0.933, 0.463, 0.627); }
        default: { return vec3f(0.957, 0.769, 0.620); }
    }
}
fn near_16(c: vec3f) -> vec3f {
    var best = vec3f(0.0);
    var least = 9.0;
    for (var i = 0; i < 16; i++) {
        let d = (colour_of(i) - c) * vec3f(0.75, 1.0, 0.6);
        let far = dot(d, d);
        if far < least {
            least = far;
            best = colour_of(i);
        }
    }
    return best;
}
fn four(n: i32) -> vec3f {
    switch v.kind * 4u + u32(n) {
        case 0u: { return vec3f(0.06, 0.16, 0.1); }
        case 1u: { return vec3f(0.19, 0.38, 0.19); }
        case 2u: { return vec3f(0.54, 0.67, 0.12); }
        case 3u: { return vec3f(0.78, 0.86, 0.35); }
        case 8u: { return vec3f(0.0); }
        case 9u: { return vec3f(1.0, 0.33, 1.0); }
        case 10u: { return vec3f(0.33, 1.0, 1.0); }
        case 11u: { return vec3f(1.0); }
        case 12u: { return vec3f(0.1, 0.09, 0.1); }
        case 16u: { return vec3f(0.07, 0.03, 0.0); }
        case 17u: { return vec3f(0.42, 0.2, 0.0); }
        case 18u: { return vec3f(0.85, 0.46, 0.02); }
        case 19u: { return vec3f(1.0, 0.75, 0.25); }
        default: { return vec3f(0.95, 0.94, 0.9); }
    }
}
fn screen(uv: vec2f) -> vec4f {
    let s = max(px(v.size), 1.0);
    let cell = floor((uv - point(vec2f(0.0))) * e.size / s);
    var c = vec4f(0.0);
    for (var i = 0; i < 16; i++) {
        c += src_at(point(vec2f(0.0)) + (cell + (vec2f(f32(i & 3), f32(i >> 2u)) + 0.5) / 4.0) * s / e.size);
    }
    c /= 16.0;
    let p = clamp(pure(c), vec3f(0.0), vec3f(1.0));
    let by = (order(vec2i(cell)) - 0.5) * v.dots;
    var rgb: vec3f;
    if v.kind == 1u {
        let l = luma(p);
        rgb = near_16(clamp(pow(l + (p - l) * 1.35, vec3f(0.85)), vec3f(0.0), vec3f(1.0)) + by * 0.3);
    } else {
        let y = smoothstep(0.02, 0.9, pow(luma(p), 0.8));
        let steps = select(3.0, 1.0, v.kind == 3u);
        rgb = four(i32(clamp(floor(y * steps + 0.5 + by), 0.0, steps)));
    }
    let a = step(0.5, c.a);
    return vec4f(rgb * a, a);
}
