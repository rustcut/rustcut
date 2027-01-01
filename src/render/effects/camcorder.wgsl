// What a camera shows its owner while it records. The letters are 5 x 7 dots, as such cameras draw them.
fn dots(id: u32) -> vec2u {
    switch id {
        case 0u: { return vec2u(714286u, 14899u); } // 0
        case 1u: { return vec2u(135364u, 14468u); } // 1
        case 2u: { return vec2u(279086u, 31812u); } // 2
        case 3u: { return vec2u(266527u, 14896u); } // 3
        case 4u: { return vec2u(305544u, 8479u); } // 4
        case 5u: { return vec2u(539711u, 14896u); } // 5
        case 6u: { return vec2u(492620u, 14897u); } // 6
        case 7u: { return vec2u(139807u, 2114u); } // 7
        case 8u: { return vec2u(476718u, 14897u); } // 8
        case 9u: { return vec2u(1001006u, 6416u); } // 9
        case 10u: { return vec2u(4224u, 132u); } // :
        case 11u: { return vec2u(139792u, 1058u); } // /
        case 12u: { return vec2u(0u, 6336u); } // .
        case 13u: { return vec2u(509487u, 17701u); } // R
        case 14u: { return vec2u(492607u, 31777u); } // E
        case 15u: { return vec2u(34350u, 14881u); } // C
        case 16u: { return vec2u(1033774u, 17969u); } // A
        case 17u: { return vec2u(710513u, 17969u); } // M
        case 18u: { return vec2u(135310u, 14468u); } // I
        case 19u: { return vec2u(459838u, 15888u); } // S
        case 20u: { return vec2u(575022u, 14897u); } // O
        case 21u: { return vec2u(509487u, 1057u); } // P
        case 22u: { return vec2u(492607u, 1057u); } // F
        case 23u: { return vec2u(33825u, 31777u); } // L
        case 24u: { return vec2u(575025u, 4433u); } // V
        case 25u: { return vec2u(103729u, 17701u); } // K
        default: { return vec2u(0u); }
    }
}
fn dot_at(q: vec2f, codes: array<u32, 12>, many: i32) -> f32 {
    let i = i32(floor(q.x / 6.0));
    let d = vec2i(i32(floor(q.x)) - i * 6, i32(floor(q.y)));
    if i < 0 || i >= many || d.x > 4 || d.y < 0 || d.y > 6 {
        return 0.0;
    }
    var all = codes;
    let g = dots(all[i]);
    return f32((select(g.x >> u32(d.y * 5 + d.x), g.y >> u32(max(d.y - 4, 0) * 5 + d.x), d.y > 3)) & 1u);
}
// How much a word covers, and the dark rim under it. `q` is the place from its upper left corner in dots, `one` a pixel in dots.
fn word(q: vec2f, one: f32, codes: array<u32, 12>, many: i32) -> vec2f {
    if q.y < -2.0 || q.y > 9.0 || q.x < -2.0 || q.x > f32(many) * 6.0 + 2.0 {
        return vec2f(0.0);
    }
    var k = vec2f(0.0);
    for (var i = 0; i < 4; i++) {
        let at = q + (vec2f(f32(i & 1), f32(i >> 1u)) - 0.5) * 0.5 * one;
        k += vec2f(dot_at(at, codes, many), dot_at(at - 0.8, codes, many)) * 0.25;
    }
    return k;
}
fn box(p: vec2f, half: vec2f) -> f32 {
    let q = abs(p) - half;
    return max(q.x, q.y);
}
const NO = 99u;
fn clock(s: f32) -> array<u32, 12> {
    let t = u32(max(s, 0.0) + 1e-3);
    return array<u32, 12>((t / 36000u) % 10u, (t / 3600u) % 10u, 10u, (t / 600u) % 6u, (t / 60u) % 10u, 10u, (t / 10u) % 6u, t % 10u, NO, NO, NO, NO);
}
fn shown(uv: vec2f) -> vec4f {
    let mid = (e.rect.xy + e.rect.zw) * 0.5;
    let half = (e.rect.zw - e.rect.xy) * e.size / e.unit * 0.5;
    let p = (uv - mid) * e.size / e.unit;
    // the picture itself
    let old = v.old;
    let safe = v.kind == 1u;
    var at = uv;
    if safe {
        let q = p / half;
        at = mid + (q * (0.93 + 0.07 * old * dot(q, q) + 0.07 * (1.0 - old))) * half * e.unit / e.size;
    }
    let d = to_uv(vec2f(px(0.0016 * old), 0.0));
    let c = src_at(at);
    var rgb = pure(c);
    if old > 0.0 {
        let near = (pure(src_at(at - d * 2.0)) + pure(src_at(at - d)) + pure(src_at(at + d)) + pure(src_at(at + d * 2.0))) * 0.25;
        let l = mix(luma(rgb), luma(near), 0.5) + (luma(rgb) - luma(near)) * 0.5 * old;
        // colour is softer than light and comes a little late
        let tint = pure(src_at(at - d * 4.0)) * 0.5 + near * 0.5;
        var tape = l + (tint - luma(tint)) * 1.12;
        if safe {
            tape = pow(max(l, 0.0), 0.85) * vec3f(0.86, 1.0, 0.9);
        }
        rgb = mix(rgb, tape * 0.9 + vec3f(0.03, 0.03, 0.045), min(old * select(1.0, 1.35, safe), 1.0));
        let high = 2.0 * half.y;
        let y = (p.y + half.y) / high;
        let n = vec2f((p.x + half.x) / 0.0035, y * 260.0);
        rgb += (noise(n, 550u + 3u * bitcast<u32>(e.frame)) - 0.5) * 0.11 * old * (1.3 - l);
        let roll = fract(y - e.time * 0.16);
        rgb *= 1.0 - 0.1 * old * (0.5 + 0.5 * cos(y * 260.0 * 6.2831853)) * smoothstep(1.5, 3.0, px(high) / 260.0) + 0.05 * old * smoothstep(0.1, 0.0, abs(roll - 0.5));
        rgb *= 1.0 - 0.28 * old * smoothstep(0.55, 1.5, dot(p / half, p / half));
    }

    // and what is written over it
    let one = v.size * 0.0062;
    let inset = min(half.x, half.y) * select(0.11, 0.17, v.kind == 2u);
    let lt = (p + half - inset) / one;
    let rt = (p - vec2f(half.x - inset, -half.y + inset)) / one;
    let lb = (p - vec2f(-half.x + inset, half.y - inset)) / one;
    let rb = (p - half + inset) / one;
    let pixel = 1.0 / max(px(one), 1e-3);
    let on = step(fract(e.time + 1e-4), 0.6);
    var ink = vec2f(0.0);
    var red = clamp((3.3 - length(lt - vec2f(3.0, 3.5))) / pixel + 0.5, 0.0, 1.0) * on;
    let rec = array<u32, 12>(13u, 14u, 15u, NO, NO, NO, NO, NO, NO, NO, NO, NO);
    if v.kind == 0u {
        ink = max(ink, word(lt - vec2f(10.0, 0.0), pixel, rec, 3));
        ink = max(ink, word(lb + vec2f(0.0, 7.0), pixel, clock(e.time), 8));
        ink = max(ink, word(rb + vec2f(11.0, 7.0), pixel, array<u32, 12>(19u, 21u, NO, NO, NO, NO, NO, NO, NO, NO, NO, NO), 2));
        // a battery with two of three bars
        let b = rt - vec2f(-11.0, 3.5);
        let bars = box(b + vec2f(4.9, 0.0), vec2f(1.6, 2.1));
        let shell = max(box(b, vec2f(8.0, 3.9)), -box(b, vec2f(7.0, 2.9)));
        let battery = min(min(shell, box(b - vec2f(9.0, 0.0), vec2f(1.0, 1.6))), min(bars, box(b + vec2f(0.5, 0.0), vec2f(1.6, 2.1))));
        ink = max(ink, clamp(vec2f(0.5 - battery / pixel, 0.5 - (battery - 0.6) / pixel), vec2f(0.0), vec2f(1.0)));
    } else if safe {
        red = clamp((3.3 - length(rt - vec2f(-21.0, 3.5))) / pixel + 0.5, 0.0, 1.0) * on;
        ink = max(ink, word(rt + vec2f(16.0, 0.0), pixel, rec, 3));
        ink = max(ink, word(lt, pixel, array<u32, 12>(15u, 16u, 17u, NO, 0u, 4u, NO, NO, NO, NO, NO, NO), 6));
        ink = max(ink, word(lb + vec2f(0.0, 7.0), pixel, clock(e.time + 7631.0), 8));
    } else {
        ink = max(ink, word(lt - vec2f(10.0, 0.0), pixel, clock(e.time), 8));
        ink = max(ink, word(lb + vec2f(0.0, 7.0), pixel, array<u32, 12>(22u, 2u, 12u, 8u, NO, NO, 1u, 11u, 5u, 0u, NO, NO), 10));
        ink = max(ink, word(rb + vec2f(35.0, 7.0), pixel, array<u32, 12>(18u, 19u, 20u, 8u, 0u, 0u, NO, NO, NO, NO, NO, NO), 6));
        // the corners of a frame, and a cross in the middle
        let q = abs(p) / one;
        let r = (half - inset * 0.4) / one;
        let corner = max(abs(max(q.x - r.x, q.y - r.y)) - 0.5, max(r.x - q.x, r.y - q.y) - 12.0);
        let cross = max(min(q.x, q.y) - 0.45, max(q.x, q.y) - 6.0);
        let f = min(corner, cross);
        ink = max(ink, clamp(vec2f(0.5 - f / pixel, 0.5 - (f - 0.6) / pixel), vec2f(0.0), vec2f(1.0)) * 0.9);
    }
    let k = v.writing;
    rgb = mix(rgb, vec3f(0.0), max(ink.y * 0.55, 0.0) * k);
    rgb = mix(rgb, vec3f(0.95, 0.97, 0.94), ink.x * k);
    rgb = mix(rgb, vec3f(0.95, 0.07, 0.06), red * k);
    return vec4f(clamp(rgb, vec3f(0.0), vec3f(1.0)) * c.a, c.a);
}
