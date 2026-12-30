// Both pictures flow like paint that is stirred, and mix along the currents.
fn liquid(uv: vec2f) -> vec4f {
    let p = square(uv) / (0.25 + v.size * 1.2);
    let t = clock() * 0.8;
    let a = vec2f(clouds(p + vec2f(t, 3.0), 141u), clouds(p + vec2f(7.0, -t), 142u)) - 0.5;
    let b = vec2f(clouds(p * 1.4 + a * 2.2 + t, 143u), clouds(p * 1.4 + a * 2.2 + 11.0, 144u)) - 0.5;
    let x = clamp(now(), 0.0, 1.0);
    let far = (0.1 + v.amount) * 1.1;
    let gone = tiled(unsquare(square(uv) + b * far * x * x * (3.0 - 2.0 * x)));
    let y = 1.0 - x;
    let into = tiled(unsquare(square(uv) - b * far * y * y * (3.0 - 2.0 * y)));
    let at = clamp(0.5 + (a.x + b.y) * 1.3, 0.0, 1.0);
    let k = smoothstep(at * 0.88, at * 0.88 + 0.12, x);
    let c = cross(old_at(gone), new_at(into), k);
    // where they meet the surface bends and shines
    let edge = k * (1.0 - k) * 4.0;
    return lit(c, vec3f(0.1) * edge * middle());
}
