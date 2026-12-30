// Both sides turn into one colour, which stays for a while.
fn dip(uv: vec2f) -> vec4f {
    let x = clamp(now(), 0.0, 1.0);
    let k = clamp((1.0 - abs(2.0 * x - 1.0)) / (1.0 - 0.8 * v.hold), 0.0, 1.0) * v.colour.a;
    let old = old_at(uv);
    let next = new_at(uv);
    let a = mix(old.a, next.a, smoothstep(0.4, 0.6, x));
    return vec4f(mix(pure(select(next, old, x < 0.5)), v.colour.rgb, k) * a, a);
}
