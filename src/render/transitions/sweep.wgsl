// A beam of light wipes the new picture in.
fn sweep(uv: vec2f) -> vec4f {
    let wide = e.size.x / e.size.y;
    let w = towards(v.angle);
    let far = 0.5 * (abs(w.x) * wide + abs(w.y));
    let room = 0.12 + v.size * 0.5;
    // where the beam stands, it begins and ends outside with all of its light
    let at = mix(-far - room, far + room, clamp(now(), 0.0, 1.0));
    let d = dot(square(uv), w) - at;
    let c = cross(old_at(uv), new_at(uv), clamp(0.5 - d * e.size.y, 0.0, 1.0));
    let size = 0.01 + v.size * 0.16;
    let thin = exp(-abs(d) / size * 3.5);
    let soft = exp(-pow(d / size * 0.55, 2.0)) * 0.5;
    // rays that hang behind the beam
    let side = dot(square(uv), vec2f(-w.y, w.x));
    let rays = pow(noise(vec2f(side * 14.0, 3.0), 41u), 2.0) * exp(min(d, 0.0) / size * 0.45) * step(d, 0.0) * 0.45;
    let light = (v.colour.rgb * (soft + rays) + mix(v.colour.rgb, vec3f(1.0), 0.75) * thin * 1.6) * v.amount * v.colour.a;
    return lit(c, light * (1.0 - smoothstep(room * 0.6, room, abs(d))));
}
