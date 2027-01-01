fn speed_lines(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    if v.amount <= 0.0 {
        return c;
    }
    // drawn anew so many times a second
    let salt = 340u + 8u * u32(floor(e.time * v.hits + 1e-4));
    let half = (e.all.zw - e.all.xy) * e.size / e.unit * 0.5;
    let p = seen_from(uv, v.centre);
    var k = 0.0;
    for (var i = 0u; i < 3u; i++) {
        var place = 0.0;
        var deep = 0.0;
        var scale = 0.0;
        let many = 60.0 + 47.0 * f32(i);
        if v.kind == 0u {
            // the free middle has the shape of the picture
            let q = p / half;
            deep = length(q) / 1.41421356;
            place = (atan2(p.y, p.x) / 6.2831853 + 0.5) * many;
            scale = length(p) * 6.2831853 / many;
        } else {
            // for somebody who runs: from both sides
            deep = abs(p.x) / half.x;
            place = (p.y / half.y * 0.5 + 0.5) * many + 400.0;
            scale = 2.0 * half.y / many;
        }
        let n = vec2i(i32(floor(place)), i32(i) * 2 + i32(p.x > 0.0) * i32(v.kind));
        if random(n, salt) > v.amount {
            continue;
        }
        let begin = v.clear + (1.0 - v.clear) * 0.75 * pow(random(n, salt + 1u), 1.5);
        let wide = v.thick * (0.15 + 0.75 * random(n, salt + 2u)) * 0.5 * smoothstep(begin, begin + 0.55, deep);
        k = max(k, clamp(0.5 + px((wide - abs(fract(place) - 0.5)) * scale), 0.0, 1.0) * smoothstep(begin, begin + 0.06, deep));
    }
    return vec4f(mix(c.rgb, v.colour.rgb * c.a, k * v.colour.a), c.a);
}
