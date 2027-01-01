// The picture in letters. The darker a place, the less ink its letter has.
// 5 x 7 dots of each, from little ink to much
fn letter(i: u32) -> vec2u {
    switch i {
        case 0u: { return vec2u(0u, 6336u); } // .
        case 1u: { return vec2u(1015808u, 0u); } // -
        case 2u: { return vec2u(6336u, 198u); } // :
        case 3u: { return vec2u(1020032u, 132u); } // +
        case 4u: { return vec2u(345088u, 17732u); } // x
        case 5u: { return vec2u(31744u, 31u); } // =
        case 6u: { return vec2u(139875u, 25378u); } // %
        case 7u: { return vec2u(1030816u, 686u); } // *
        case 8u: { return vec2u(476718u, 14897u); } // 8
        case 9u: { return vec2u(710513u, 17969u); } // M
        case 10u: { return vec2u(359754u, 10591u); } // #
        case 11u: { return vec2u(718382u, 30781u); } // @
        default: { return vec2u(0u); }
    }
}
fn figure(i: u32) -> vec2u {
    if i == 0u {
        return vec2u(714286u, 14899u);
    }
    return vec2u(135364u, 14468u);
}
fn cells(uv: vec2f) -> vec4f {
    let s = px(v.size) * vec2f(0.64, 1.0);
    if s.y < 2.0 {
        return orig_at(uv);
    }
    let g = (uv - point(vec2f(0.0))) * e.size / s;
    let n = vec2i(floor(g));
    var c = vec4f(0.0);
    for (var i = 0; i < 36; i++) {
        c += src_at(point(vec2f(0.0)) + (floor(g) + (vec2f(f32(i % 6), f32(i / 6)) + 0.5) / 6.0) * s / e.size);
    }
    c /= 36.0;
    let p = clamp(pure(c), vec3f(0.0), vec3f(1.0));
    let y = smoothstep(0.02, 1.0, pow(luma(p), 0.75));
    // now and then a letter becomes another one, and light runs down the columns
    let tick = u32(floor(e.time * 8.0 + 1e-4) + floor(random(n, 560u) * 8.0));
    let flip = (random(n, 561u + tick / 8u) - 0.5) * 0.22 * v.life;
    let fall = fract(random(vec2i(n.x, 0), 562u) + f32(n.y) * 0.021 * (0.6 + 0.8 * random(vec2i(n.x, 1), 563u)) - e.time * (0.25 + 0.3 * random(vec2i(n.x, 2), 564u)));
    let shine = 1.0 + v.life * (1.6 * pow(1.0 - fall, 9.0) - 0.12);
    let i = clamp(y * 1.05 + flip, 0.0, 0.999);
    var d = letter(u32(i * 12.0));
    if v.kind == 1u {
        d = figure(u32(random(n, 565u + tick / 4u) > 0.5));
    }
    var ink = 0.0;
    for (var k = 0; k < 16; k++) {
        let at = (fract(g) * s + (vec2f(f32(k & 3), f32(k >> 2u)) - 1.5) * 0.25) / s;
        let q = vec2i(floor((at - vec2f(0.1, 0.1)) / vec2f(0.8, 0.8) * vec2f(5.0, 7.0)));
        if all(q >= vec2i(0)) && q.x < 5 && q.y < 7 {
            ink += f32(select(d.x >> u32(q.y * 5 + q.x), d.y >> u32(max(q.y - 4, 0) * 5 + q.x), q.y > 3) & 1u) * 0.0625;
        }
    }
    // letters too small to be read are only as light as they would be
    ink = mix(0.3 * y, ink, smoothstep(3.0, 5.0, s.y));
    var rgb = v.colour.rgb * (0.25 + 1.15 * y);
    if v.own == 0u {
        let top = max(p.r, max(p.g, p.b));
        rgb = (luma(p) + (p - luma(p)) * 1.35) / max(top, 0.05) * (0.15 + 0.95 * pow(top, 0.7));
    }
    let back = pure(orig_at(uv)) * v.back;
    return vec4f(clamp(back + burnt(max(rgb, vec3f(0.0)) * shine) * ink, vec3f(0.0), vec3f(1.0)) * c.a, c.a);
}
