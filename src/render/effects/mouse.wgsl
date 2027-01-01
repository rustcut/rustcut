fn around(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let d = length(seen_from(uv, v.centre));
    let pixel = 1.0 / e.unit;
    let edge = max(v.soft * v.size, pixel);
    let spot = smoothstep(v.size + 0.5 * pixel, v.size - edge, d) * v.colour.a;
    // it grows quickly at first and gets thinner
    let way = 1.0 - (1.0 - v.click) * (1.0 - v.click);
    let wide = max(v.size * 0.13 * (1.0 - v.click), pixel);
    let off = abs(d - v.size * (0.5 + 1.3 * way));
    let ring = smoothstep(0.5 * wide + pixel, 0.5 * wide, off) * (1.0 - v.click) * v.ring.a;
    let lit = mix(c.rgb, v.colour.rgb * c.a, spot);
    return vec4f(mix(lit, v.ring.rgb * c.a, ring), c.a);
}
