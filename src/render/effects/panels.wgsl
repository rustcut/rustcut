// Panels next to each other, each with its own close look at the same picture.
fn panels(uv: vec2f) -> vec4f {
    let half = (e.rect.zw - e.rect.xy) * e.size / e.unit * 0.5;
    let p = (uv - (e.rect.xy + e.rect.zw) * 0.5) * e.size / e.unit;
    let many = round(v.count);
    let slope = tan(radians(clamp(v.slant, -60.0, 60.0)));
    let wide = 2.0 * half.x / many;
    let x = (p.x + p.y * slope + half.x) / wide;
    let n = clamp(floor(x), 0.0, many - 1.0);
    let odd = i32(n) % 2 == 1;
    // every second one is closer, and they wander against each other
    let near = 1.0 + v.zoom * select(0.25, 1.0, odd);
    let turn = select(-1.0, 1.0, odd);
    let t = e.time * v.speed;
    let mid = vec2f((n + 0.5) * wide - half.x, 0.0);
    let drift = vec2f(sin(t * 0.9 + n * 1.7) * 0.02, turn * sin(t * 1.3 + 0.9) * 0.09) * min(v.speed * 4.0, 1.0);
    let room = half * (1.0 - 1.0 / near);
    // from the part of the picture where the panel is, drawn together towards the middle
    let at = p / near + clamp(mid * 0.55 * (1.0 - 1.0 / near) + drift, -room, room);
    let c = beyond_at((e.rect.xy + e.rect.zw) * 0.5 + at * e.unit / e.size);
    let slim = cos(atan(slope)) * wide;
    let edge = select(abs(x - round(x)), 9.0, round(x) < 0.5 || round(x) > many - 0.5) * slim;
    let line = clamp(0.5 + px(v.gap * 0.5 - edge), 0.0, 1.0) * step(1e-5, v.gap);
    return mix(c, vec4f(v.colour.rgb * v.colour.a, v.colour.a) * max(c.a, f32(e.solid)), line);
}
