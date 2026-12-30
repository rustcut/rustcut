// A drop falls into the picture, and the ring it makes brings the new one.
fn ripple(uv: vec2f) -> vec4f {
    let c = square(point(v.centre));
    let p = square(uv) - c;
    let r = length(p);
    let far = length(vec2f(e.size.x / e.size.y, 1.0)) * 0.5 * (1.0 + 2.0 * length(c)) + 0.35;
    // d: how far the front has gone past this place
    let d = clamp(now(), 0.0, 1.0) * far - r;
    let calm = 1.0 - smoothstep(0.8, 1.0, now());
    let wave = sin(d * 38.0) * exp(-abs(d - 0.06) * 6.0) * smoothstep(0.0, 0.06, now()) * calm;
    let by = p / max(r, 1e-4) * wave * v.amount * 0.09;
    let at = tiled(unsquare(square(uv) + by));
    let k = smoothstep(0.0, 0.16, d);
    let film = cross_at(at, at, k);
    // the slope of the water catches the light
    let slope = cos(d * 38.0) * exp(-abs(d - 0.06) * 6.0) * calm * smoothstep(0.0, 0.06, now());
    let light = pow(max(slope * dot(p / max(r, 1e-4), vec2f(-0.6, -0.8)), 0.0), 2.0) * v.amount * 0.55;
    return lit(film, vec3f(light));
}
