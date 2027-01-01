// Dark becomes one colour and light another, and waves carry a third one through the picture.
fn wave(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let p = pure(c);
    let q = seen_from(uv, vec2f(0.0));
    let t = e.time * v.speed;
    let bend = 0.22 * sin(q.y * 3.1 + t * 0.9) + 0.35 * (noise(q * 1.4 + t * 0.2, 460u) - 0.5);
    let phase = (q.x * 0.9 + q.y * 0.55 + bend) / max(v.size, 0.05) - t * 0.8;
    let k = smoothstep(0.15, 0.85, 0.5 + 0.5 * sin(phase * 3.14159265));
    let l = sqrt(clamp(luma(p * p), 0.0, 1.0));
    let y = clamp((smoothstep(0.02, 0.92, l) - 0.5) * (1.0 + v.contrast) + 0.5, 0.0, 1.0);
    let light = mix(to_lab(vec4f(v.one.rgb, 1.0)), to_lab(vec4f(v.two.rgb, 1.0)), k);
    var mapped = from_lab(mix(to_lab(vec4f(v.dark.rgb, 1.0)), light, smoothstep(0.0, 0.85, y))).rgb;
    // the brightest stays light, or faces lose their shine
    mapped = mix(mapped, vec3f(1.0), 0.55 * smoothstep(0.8, 1.0, y));
    return vec4f((mix(p, mapped, v.amount) + dither(uv)) * c.a, c.a);
}
