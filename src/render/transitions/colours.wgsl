// Red, green and blue go their way one after the other.
fn one(uv: vec2f, late: f32) -> vec4f {
    let far = v.apart * 0.45;
    let x = clamp((now() - late * far) / (1.0 - 2.0 * far), 0.0, 1.0);
    let at = way_of(v.way) * x * x * (3.0 - 2.0 * x);
    let gone = uv - at;
    let into = gone + way_of(v.way);
    return over(new_at(into) * inside(into, 1.0), old_at(gone) * inside(gone, 1.0));
}
fn colours(uv: vec2f) -> vec4f {
    let r = one(uv, 0.0);
    let g = one(uv, 1.0);
    let b = one(uv, 2.0);
    return vec4f(r.r, g.g, b.b, max(r.a, max(g.a, b.a)));
}
