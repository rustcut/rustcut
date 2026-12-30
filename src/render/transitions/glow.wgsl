// As two films over each other: light adds up, and what is bright spills over its edges in the middle.
fn both(uv: vec2f) -> vec4f {
    return cross(old_at(uv), new_at(uv), now());
}
fn line(uv: vec2f, way: vec2f) -> vec4f {
    let r = px(v.radius) * middle();
    if r < 0.01 {
        return src_at(uv);
    }
    var sum = vec4f(0.0);
    var all = 0.0;
    for (var i = -16; i <= 16; i++) {
        let x = f32(i) / 16.0;
        let c = src_at(uv + to_uv(way * x * r));
        sum += vec4f(c.rgb * c.rgb, c.a) * bell(x);
        all += bell(x);
    }
    return vec4f(sqrt(sum.rgb / all), sum.a / all);
}
fn across(uv: vec2f) -> vec4f {
    return line(uv, vec2f(1.0, 0.0));
}
fn down(uv: vec2f) -> vec4f {
    return line(uv, vec2f(0.0, 1.0));
}
fn done(uv: vec2f) -> vec4f {
    let x = clamp(now(), 0.0, 1.0);
    let old = old_at(uv);
    let next = new_at(uv);
    let a = mix(old.a, next.a, x);
    // light adds up as squares, so this is brighter in the middle than a dissolve
    let sum = pure(old) * pure(old) * (1.0 - x) + pure(next) * pure(next) * x;
    let glow = pure(src_at(uv));
    let hot = max(glow - 0.25, vec3f(0.0)) * glow * v.amount * 2.6 * pow(middle(), 0.8);
    return vec4f((burnt(sqrt(sum + hot)) + dither(uv) * middle()) * a, a);
}
