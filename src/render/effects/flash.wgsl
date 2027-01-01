fn flash(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let gone = since_hit(v.hits) / max(v.hits, 0.001) / v.length;
    let k = v.amount * pow(max(1.0 - gone, 0.0), 2.0);
    if k < 0.002 {
        return c;
    }
    let p = pure(c);
    var rgb = mix(p, v.colour.rgb, k * v.colour.a);
    if v.kind == 0u {
        // as when the lens opens too far: what is bright goes first
        let open = p * p * (1.0 + 11.0 * k) * mix(vec3f(1.0), v.colour.rgb, 0.5) + v.colour.rgb * (0.75 * k * k);
        rgb = mix(p, sqrt(1.0 - exp(-1.6 * open)), min(k * 6.0, 1.0));
    }
    if v.kind == 2u {
        rgb = mix(p, 1.0 - p, k);
    }
    return vec4f(clamp(rgb, vec3f(0.0), vec3f(1.0)) * c.a, c.a);
}
