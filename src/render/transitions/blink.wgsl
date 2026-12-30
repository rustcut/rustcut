// Through the eyes of somebody who blinks, the last time they open on something else.
fn open(x: f32) -> f32 {
    let n = round(v.many);
    // it closes at the end of each of the n parts of the first half, a little further every time
    let x2 = clamp(x, 0.0, 1.0);
    if x2 > 0.5 {
        let y = (x2 - 0.5) * 2.0;
        return y * y * (3.0 - 2.0 * y);
    }
    let t = x2 * 2.0 * n;
    let i = min(floor(t), n - 1.0);
    let shut = sin(3.14159265 * 0.5 * clamp((t - i) * select(2.0, 1.0, i == n - 1.0), 0.0, 2.0));
    return 1.0 - shut * mix(0.6, 1.0, (i + 1.0) / n);
}
fn blink(uv: vec2f) -> vec4f {
    let p = square(uv);
    let wide = 0.5 * e.size.x / e.size.y;
    let k = clamp(open(now()), 0.0, 1.0);
    // two lids that meet a little below the middle
    let bow = 1.0 - pow(abs(p.x) / (wide * 1.35), 2.0);
    let lid = 1.25 * k * bow;
    let y = p.y - 0.06 * (1.0 - k);
    let soft = 0.012 + v.soft * 0.3 * (1.0 - k);
    let see = smoothstep(-soft, soft, lid - abs(y)) * smoothstep(0.0, 0.04, k);
    let all = smoothstep(0.9, 1.0, k);
    let c = select(new_at(uv), old_at(uv), now() < 0.5);
    return vec4f(c.rgb * mix(see, 1.0, all) * mix(0.55 + 0.45 * k, 1.0, all), c.a);
}
