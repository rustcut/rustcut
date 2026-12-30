// Hard cuts there and back, each with a flash, faster than one can count.
fn strobe(uv: vec2f) -> vec4f {
    let n = round(v.many) * 2.0 + 1.0;
    let x = clamp(now(), 0.0, 1.0) * (n + 1.0);
    let i = floor(x);
    let c = select(old_at(uv), new_at(uv), i32(i) % 2 == 1 || i >= n + 1.0);
    let flash = select(0.0, exp(-fract(x) * 2.0), i > 0.5 && i <= n) * v.amount;
    let p = pure(c);
    return vec4f(mix(p * (1.0 + 1.5 * flash), v.colour.rgb, flash * v.colour.a * 0.85) * c.a, c.a);
}
