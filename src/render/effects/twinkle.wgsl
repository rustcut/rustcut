// Small stars flash up where the picture is bright. Each field of a grid looks for its brightest place, and only keeps it
// for as long as its star lives.
fn field(i: vec2i, layer: u32) -> vec4f {
    let wide = (0.06 + 0.10 * v.size) * (1.0 + 0.7 * f32(layer));
    let life = e.time * v.speed * (0.55 + 0.5 * random(i, 510u + layer)) + random(i, 512u + layer) * 9.0;
    let born = u32(floor(life));
    let k = fract(life);
    // most wait
    if random(i, 514u + layer + born * 5u) > 0.12 + 0.75 * v.amount {
        return vec4f(0.0);
    }
    var best = vec3f(0.0);
    for (var n = 0; n < 6; n++) {
        let at = (vec2f(i) + vec2f(random(i + vec2i(n, 0), 516u + born), random(i + vec2i(0, n), 517u + born))) * wide;
        let uv = from_there(at, vec2f(0.0));
        let l = luma(max(src_at(uv).rgb, vec3f(0.0))) * f32(in_picture(uv));
        if l > best.z {
            best = vec3f(at, l);
        }
    }
    return vec4f(best, sin(k * 3.14159265) * smoothstep(v.above - 0.12, v.above + 0.15, best.z));
}
fn stars(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    if v.amount <= 0.0 {
        return c;
    }
    let p = seen_from(uv, vec2f(0.0));
    var light = vec3f(0.0);
    for (var layer = 0u; layer < 2u; layer++) {
        let wide = (0.06 + 0.10 * v.size) * (1.0 + 0.7 * f32(layer));
        let mid = vec2i(floor(p / wide));
        for (var n = 0; n < 9; n++) {
            let i = mid + vec2i(n % 3, n / 3) - 1;
            let s = field(i, layer);
            if s.w < 0.01 {
                continue;
            }
            let big = wide * 0.95 * (0.45 + 0.55 * random(i, 518u + layer)) * (0.35 + 0.65 * s.w);
            let d = rotated(p - s.xy, (1.0 - s.w) * 0.35) / big;
            let r = length(d);
            let a = abs(d);
            // four thin arms, a core and a haze around it
            let arms = exp(-a.y * 46.0 / (1.02 - min(a.x, 1.0))) * (1.0 - min(a.x, 1.0)) + exp(-a.x * 46.0 / (1.02 - min(a.y, 1.0))) * (1.0 - min(a.y, 1.0));
            let k = (arms * arms * 1.6 + 2.5 * exp(-r * r * 260.0) + 0.12 * exp(-r * 7.0)) * smoothstep(1.0, 0.75, r);
            light += mix(v.colour.rgb, vec3f(1.0), clamp(arms * 0.8 - 0.1, 0.0, 1.0)) * k * s.w * v.colour.a;
        }
    }
    return lit(c, light);
}
