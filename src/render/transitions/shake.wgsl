// A hit: the camera shakes harder and harder, cuts, and calms down.
fn jolt(uv: vec2f, x: f32) -> vec4f {
    let m = 1.0 - abs(2.0 * clamp(x, 0.0, 1.0) - 1.0);
    let k = m * m * v.amount;
    let t = x * v.fast;
    let by = (vec2f(noise(vec2f(t, 0.5), 71u), noise(vec2f(t, 9.5), 72u)) - 0.5) * vec2f(0.42, 0.34) * k;
    let a = (noise(vec2f(t, 4.5), 73u) - 0.5) * 0.4 * k;
    let at = tiled(unsquare(rotated(square(uv), a) / (1.0 + 0.5 * k) + by));
    return cross_at(at, at, step(0.5, now()));
}
fn shaken(uv: vec2f) -> vec4f {
    if middle() < 0.02 {
        return jolt(uv, now());
    }
    var sum = vec4f(0.0);
    for (var i = 0; i < 24; i++) {
        sum += jolt(uv, now() + v.blur * 0.05 * ((f32(i) + 0.5 + shake(uv)) / 24.0 - 0.5));
    }
    return sum / 24.0;
}
