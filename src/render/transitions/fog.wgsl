// Clouds roll in, and when they thin out it is another place.
fn fog(uv: vec2f) -> vec4f {
    let p = square(uv) / (0.3 + v.size * 1.4);
    let t = clock() * 0.9;
    let bend = vec2f(clouds(p * 1.6 + vec2f(t, 0.0), 61u), clouds(p * 1.6 + vec2f(9.0, -t), 62u)) - 0.5;
    let thick = clouds(p * 1.3 + bend * 0.7 + vec2f(-t * 0.7, t * 0.2), 63u);
    let m = middle();
    let hide = smoothstep(1.05 - 1.35 * m, 1.7 - 1.35 * m, thick + 0.12);
    // light from above, so the clouds have a body
    let above = clouds(p * 1.3 + bend * 0.7 + vec2f(-t * 0.7, t * 0.2 - 0.12), 63u);
    let shade = 0.86 + clamp((thick - above) * 0.9, -0.2, 0.12);
    let c = cross(old_at(uv), new_at(uv), smoothstep(0.3, 0.7, now() + (thick - 0.5) * 0.5));
    return cross(c, vec4f(v.colour.rgb * shade + dither(uv), 1.0) * mix(old_at(uv).a, new_at(uv).a, now()), hide * v.colour.a);
}
