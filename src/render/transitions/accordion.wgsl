// The old picture is folded up like paper, the new one unfolds beside it.
fn pleated(s: f32, across: f32, wide: f32, new_side: bool) -> vec4f {
    // s: 0 to 1 over the part of the canvas it has left, `wide` of all
    let n = round(v.many);
    let fold = 1.0 - wide * wide;
    let t = s * n;
    let slope = abs(fract(t * 0.5) * 2.0 - 1.0);
    // the folds stand towards the viewer, what is closer is larger
    let y = (across - 0.5) / (1.0 + fold * 0.55 * slope / n * 2.0) + 0.5;
    let uv = select(vec2f(y, s), vec2f(s, y), v.way < 2u);
    let c = select(old_at(uv), new_at(uv), new_side) * inside(uv, 1.0);
    let light = 1.0 - fold * v.shade * select(0.1, 0.75, i32(floor(t)) % 2 == 0);
    return vec4f(c.rgb * light, c.a);
}
fn accordion(uv: vec2f) -> vec4f {
    let x = clamp(now(), 0.0, 1.0);
    let w = way_of(v.way);
    let sideways = v.way < 2u;
    var s = select(uv.y, uv.x, sideways);
    let across = select(uv.x, uv.y, sideways);
    let forward = w.x + w.y > 0.0;
    // the edge between them, the new one comes in along the way
    let edge = select(1.0 - x, x, forward);
    let long = select(e.size.y, e.size.x, sideways);
    let low_new = forward;
    let k = clamp((edge - s) * long + 0.5, 0.0, 1.0);
    let low = pleated(clamp(s / max(edge, 1e-4), 0.0, 1.0), across, edge, low_new);
    let high = pleated(clamp((s - edge) / max(1.0 - edge, 1e-4), 0.0, 1.0), across, 1.0 - edge, !low_new);
    return over(select(high, low, k > 0.5), backdrop(uv, v.back));
}
