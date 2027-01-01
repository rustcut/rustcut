// Strips of the picture that glide past each other, with the picture mirrored where it would end.
fn slices(uv: vec2f) -> vec4f {
    let along = towards(v.angle);
    let up = vec2f(-along.y, along.x);
    let p = seen_from(uv, vec2f(0.0));
    let wide = 1.0 / round(v.count);
    let y = dot(p, up) / wide + 0.5;
    let n = i32(floor(y));
    let t = e.time * v.speed;
    let turn = f32(n & 1) * 2.0 - 1.0;
    let by = v.far * turn * (0.45 + 0.55 * sin(t * 1.5 + 0.6)) * (0.6 + 0.8 * random(vec2i(n, 0), 360u));
    var q = p + along * by;
    if v.mirrored == 1u && (n & 1) == 1 {
        q -= 2.0 * dot(q, along) * along;
    }
    let c = beyond_at(from_there(q, vec2f(0.0)));
    // every second strip lies on top and throws a shadow on the others
    let edge = min(fract(y), 1.0 - fract(y)) * wide;
    let lower = (n & 1) == 0;
    let dark = v.shadow * select(0.0, 0.75 * exp(-edge / 0.014), lower);
    let shine = v.shadow * select(0.35 * clamp(1.0 - px(abs(edge - 0.0012)) / max(px(0.0012), 1.0), 0.0, 1.0), 0.0, lower);
    return vec4f(mix(c.rgb * (1.0 - dark), vec3f(c.a), shine), c.a);
}
