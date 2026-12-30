// The old picture is pulled out from one of its edges like rubber, and the new one snaps back out of the same streaks.
fn pulled(uv: vec2f, x: f32) -> vec4f {
    let w = way_of(v.way);
    // 0 at the edge it hangs on, 1 where it is pulled to
    let s = dot(uv - 0.5, w) + 0.5;
    let k = 1.0 + v.far * 14.0 * pow(1.0 - abs(2.0 * x - 1.0), 1.7);
    let gone = pow(clamp(s, 0.0, 1.0), k);
    let into = 1.0 - pow(clamp(1.0 - s, 0.0, 1.0), k);
    return cross_at(uv + w * (gone - s), uv + w * (into - s), smoothstep(0.42, 0.58, x));
}
fn stretch(uv: vec2f) -> vec4f {
    let far = 0.06 * middle();
    if far < 0.0005 {
        return pulled(uv, now());
    }
    var sum = vec4f(0.0);
    for (var i = 0; i < 16; i++) {
        sum += pulled(uv, now() + far * ((f32(i) + 0.5 + shake(uv)) / 16.0 - 0.5));
    }
    return sum / 16.0;
}
