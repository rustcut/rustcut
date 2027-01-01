// A camera that sees heat is not sharp, and skin and lamps are what is hot.
fn soft(uv: vec2f) -> vec4f {
    var sum = 0.0;
    var all = 0.0;
    for (var i = 0; i < 24; i++) {
        let at = flower(i, 24.0);
        let k = bell(length(at));
        let c = clamp(pure(src_at(uv + to_uv(at * px(v.soft)))), vec3f(0.0), vec3f(1.0));
        let warm = clamp((c.r - c.b) * 1.3 + (c.r - c.g) * 0.9, 0.0, 1.0);
        sum += k * (sqrt(luma(c * c)) * 0.72 + warm * 0.42);
        all += k;
    }
    return vec4f(sum / all, 0.0, 0.0, 1.0);
}
fn ramp(x: f32) -> vec3f {
    switch v.kind {
        case 1u: {
            return clamp(vec3f(x * 3.2 - 1.55, 1.75 - abs(x - 0.52) * 4.2, 1.6 - abs(x - 0.2) * 5.0), vec3f(0.0), vec3f(1.0)) + vec3f(0.0, 0.75, 0.75) * smoothstep(0.85, 1.0, x);
        }
        case 2u: {
            return vec3f(0.04 + 0.96 * x);
        }
        default: {
            let a = mix(vec3f(0.01, 0.0, 0.08), vec3f(0.36, 0.0, 0.56), smoothstep(0.0, 0.28, x));
            let b = mix(a, vec3f(0.93, 0.2, 0.25), smoothstep(0.24, 0.52, x));
            let c = mix(b, vec3f(1.0, 0.66, 0.05), smoothstep(0.5, 0.78, x));
            return mix(c, vec3f(1.0, 1.0, 0.85), smoothstep(0.76, 1.0, x));
        }
    }
}
fn heat(uv: vec2f) -> vec4f {
    let a = orig_at(uv).a;
    // a few sharp edges from the picture itself, as such cameras draw them in
    let own = sqrt(luma(max(pure(orig_at(uv)), vec3f(0.0))));
    let near = sqrt(luma(max(pure(orig_at(uv + to_uv(vec2f(px(0.003))))), vec3f(0.0))));
    let q = (uv - e.all.xy) * e.size / max(px(0.0045), 1.0);
    let snow = (noise(q, 470u + 3u * u32(e.frame / 2)) - 0.5) * 0.14 * v.noise;
    let bands = (random(vec2i(0, i32(floor(q.y * 0.5))), 471u) - 0.5) * 0.035 * v.noise;
    let x = clamp((src_at(uv).r - 0.14) * 1.22 + (own - near) * 0.5 * v.edges + snow + bands, 0.0, 1.0);
    return vec4f(clamp(ramp(x), vec3f(0.0), vec3f(1.0)) * a, a);
}
