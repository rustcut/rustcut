// Broad stripes of colour shoot across, and leave the new picture behind.
fn stripes(uv: vec2f) -> vec4f {
    let x = clamp(now(), 0.0, 1.0);
    let w = towards(v.angle);
    let wide = e.size.x / e.size.y;
    let p = square(uv);
    let far = 0.5 * (abs(w.x) * wide + abs(w.y));
    let side = dot(p, vec2f(-w.y, w.x));
    let n = round(v.many);
    let high = abs(w.y) * wide + abs(w.x);
    let row = floor((side / high + 0.5) * n);
    // each row has a pace of its own
    let own = fract(row * 0.618034) * 0.32;
    let at = dot(p, w) + far;
    var c = old_at(uv);
    let alpha = mix(c.a, new_at(uv).a, x);
    var all = array<vec3f, 3>(v.first.rgb, v.second.rgb, v.third.rgb);
    for (var i = 0; i < 4; i++) {
        let t = clamp((x - own - f32(i) * 0.09) / (1.0 - 0.32 - 0.27), 0.0, 1.0);
        let go = t * t * (3.0 - 2.0 * t);
        let edge = go * (2.0 * far + 0.02) - 0.01;
        let k = clamp((edge - at) * e.size.y + 0.5, 0.0, 1.0);
        if i == 3 {
            c = cross(c, new_at(uv), k);
        } else {
            c = cross(c, vec4f(all[i], 1.0) * alpha, k);
        }
    }
    return c;
}
