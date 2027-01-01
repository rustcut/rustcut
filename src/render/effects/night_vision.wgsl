// A tube that makes little light much: it glows around lamps, it is never quiet, and one looks into a round glass.
fn lamps(uv: vec2f) -> vec4f {
    var sum = 0.0;
    var all = 0.0;
    for (var i = 0; i < 40; i++) {
        let at = flower(i, 40.0);
        let k = bell(length(at)) + 0.15;
        let c = max(pure(src_at(uv + to_uv(at * px(0.06)))), vec3f(0.0));
        sum += k * smoothstep(0.35, 1.0, luma(c));
        all += k;
    }
    return vec4f(sum / all, 0.0, 0.0, 1.0);
}
fn tube(uv: vec2f) -> vec4f {
    let half = (e.all.zw - e.all.xy) * e.size / e.unit * 0.5;
    let q = seen_from(uv, vec2f(0.0));
    let size = min(half.x, half.y);
    var far = 0.0;
    switch v.view {
        case 1u: { far = length(q) / size; }
        case 2u: { far = length(vec2f(abs(q.x) - min(size * 0.62, half.x * 0.42), q.y)) / size * 1.06; }
        default: { far = length(q / half) * 0.72; }
    }
    // the glass bends the picture a little
    let at = from_there(q * (1.0 - 0.06 * (1.0 - min(far * far, 1.0))), vec2f(0.0));
    let c = orig_at(at);
    let l = pow(clamp(luma(max(pure(c), vec3f(0.0))), 0.0, 1.0), 0.62) * (0.55 + 1.3 * v.light);
    let p = (uv - e.all.xy) * e.size / max(px(0.0022), 1.0);
    let salt = 480u + 5u * bitcast<u32>(e.frame);
    let snow = (noise(p, salt) + noise(p * 0.37, salt + 1u) - 1.0) * 0.36 * v.noise * (1.0 - 0.5 * l);
    // single bright specks, as they shoot through a real one
    let spark = step(1.0 - 0.0012 * v.noise, random(vec2i(floor(p * 0.6)), salt + 2u)) * 0.5;
    var y = l + src_at(at).r * 0.55 + snow + spark;
    y *= 0.97 + 0.06 * noise(vec2f(e.time * 9.0, 0.5), 481u);
    let line = 0.5 + 0.5 * cos((uv.y - e.all.y) / (e.all.w - e.all.y) * 300.0 * 6.2831853);
    y *= 1.0 - 0.12 * line * smoothstep(1.5, 3.0, 2.0 * px(half.y) / 300.0);
    y *= 1.0 - 0.45 * smoothstep(0.35, 1.0, far);
    let rgb = v.colour.rgb * y + vec3f(0.85) * smoothstep(0.8, 1.5, y) * 0.8;
    let rim = select(smoothstep(1.0, 0.955, far), 1.0, v.view == 0u);
    return vec4f(clamp(rgb, vec3f(0.0), vec3f(1.0)) * rim, 1.0) * c.a;
}
