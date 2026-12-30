// The new picture drops in and comes to rest, each time it bounces less.
fn fallen(x: f32) -> f32 {
    let lands = 0.42;
    if x < lands {
        return x * x / (lands * lands);
    }
    var start = lands;
    var long = 0.29;
    var high = v.bounce * 0.42;
    for (var i = 0; i < 3; i++) {
        if x < start + long {
            let y = (x - start) / long * 2.0 - 1.0;
            return 1.0 - high * (1.0 - y * y);
        }
        start += long;
        long *= 0.58;
        high *= 0.32;
    }
    return 1.0;
}
fn bounce(uv: vec2f) -> vec4f {
    let w = way_of(v.way);
    let x = clamp(now(), 0.0, 1.0);
    let into = uv - w * (fallen(x) - 1.0);
    var old = old_at(uv);
    let out = max(max(-into, into - 1.0), vec2f(0.0)) * e.size / e.size.y;
    let shadow = exp(-9.0 * length(out)) * 0.6 * smoothstep(0.0, 0.08, x);
    old = vec4f(old.rgb * (1.0 - max(shadow, 0.35 * x)), old.a);
    return cross(old, new_at(into), inside(into, 1.0));
}
