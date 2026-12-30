// The tape loses its track: the picture rolls through, torn and with colours that run.
fn vhs(uv: vec2f) -> vec4f {
    let m = pow(middle(), 0.6) * v.amount;
    let tick = u32(e.frame);
    let lines = 270.0;
    let row = floor(uv.y * lines);
    let x = clamp(now(), 0.0, 1.0);
    let roll = x * x * (3.0 - 2.0 * x);
    // two bars of noise climb over the picture
    let bar = exp(-pow((fract(uv.y + clock() * 2.3) - 0.5) * 9.0, 2.0)) + 0.6 * exp(-pow((fract(uv.y - clock() * 1.1 + 0.3) - 0.5) * 16.0, 2.0));
    let tear = (noise(vec2f(row * 0.09, f32(tick) * 0.7), 161u) - 0.5) * 0.05 * m
        + (random(vec2i(i32(row), 3), tick) - 0.5) * (0.012 + 0.16 * bar) * m;
    let y = uv.y - roll;
    let gone = vec2f(uv.x + tear, y);
    let into = vec2f(uv.x + tear, y + 1.0);
    let k = clamp(-y * e.size.y + 0.5, 0.0, 1.0);
    let black = smoothstep(0.045, 0.03, abs(y)) * smoothstep(0.0, 0.1, m);
    // the colour lies beside the light and is much softer
    let light = cross(old_at(tiled(gone)), new_at(tiled(into)), k);
    var soft = vec3f(0.0);
    for (var i = 0; i < 9; i++) {
        let by = vec2f((f32(i) - 2.0) * 0.004 * m, 0.0);
        soft += cross(old_at(tiled(gone + by)), new_at(tiled(into + by)), k).rgb / 9.0;
    }
    let grey = luma(light.rgb);
    var rgb = mix(light.rgb, vec3f(grey) + (soft - luma(soft)) * 1.15, clamp(m * 1.5, 0.0, 1.0));
    let snow = random(vec2i(i32(uv.x * 480.0), i32(row)), tick * 3u + 1u);
    rgb = mix(rgb, vec3f(snow) * light.a, clamp(m * (0.07 + 0.7 * bar * step(0.35, snow)), 0.0, 1.0));
    rgb *= (1.0 - 0.18 * m * (0.5 + 0.5 * cos(uv.y * lines * 6.2831853))) * (1.0 - black);
    return vec4f(clamp(rgb, vec3f(0.0), vec3f(light.a)), light.a);
}
