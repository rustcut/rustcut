// Where the camera looks at a moment: aside in x and y, its turn in z and how much closer it is in w.
fn camera(t: f32) -> vec4f {
    let s = t * v.speed;
    let wide = vec4f(noise(vec2f(s, 0.5), 301u), noise(vec2f(s, 9.5), 302u), noise(vec2f(s * 0.8, 20.5), 303u), noise(vec2f(s * 0.7, 31.5), 304u));
    let fine = vec4f(noise(vec2f(s * 2.3, 0.5), 305u), noise(vec2f(s * 2.3, 9.5), 306u), noise(vec2f(s * 2.1, 20.5), 307u), 0.5);
    return (wide - 0.5) * 2.0 + (fine - 0.5) * 0.7;
}
fn shaken(uv: vec2f) -> vec4f {
    // without hits it swells and calms down a little by itself
    let calm = select(0.7 + 0.6 * noise(vec2f(e.time * 1.3, 2.5), 308u), exp(-4.5 * since_hit(v.hits)), v.hits > 0.0);
    let much = v.amount * calm;
    if much < 1e-5 {
        return src_at(uv);
    }
    // as long as the shutter of a film camera is open, and longer when somebody wants it
    let open = v.smear * 0.035;
    let a = camera(e.time - open * 0.5);
    let b = camera(e.time + open * 0.5);
    let p = seen_from(uv, vec2f(0.0));
    var sum = vec4f(0.0);
    for (var i = 0; i < 16; i++) {
        let c = mix(a, b, (f32(i) + 0.5 + shake(uv) * 0.9) / 16.0) * much;
        sum += beyond_at(from_there(rotated(p, c.z * v.turn * 2.4) / (1.0 + c.w * v.zoom * 4.0) + c.xy, vec2f(0.0)));
    }
    return sum / 16.0;
}
