// The picture begins to swim as it does before a memory in old films.
fn waves(uv: vec2f) -> vec4f {
    let m = middle() * middle() * (3.0 - 2.0 * middle());
    let p = square(uv);
    let k = v.many * 6.2831853;
    let t = clock() * 9.0;
    var sum = vec4f(0.0);
    for (var i = 0; i < 8; i++) {
        let more = m * v.amount * (0.75 + 0.5 * (f32(i) + 0.5 + shake(uv)) / 8.0);
        let by = vec2f(sin(p.y * k + t) + 0.4 * sin(p.y * k * 2.3 - t * 1.4), 0.5 * sin(p.x * k * 0.7 + t * 0.8)) * 0.075 * more;
        let at = tiled(unsquare(p + by));
        sum += cross_at(at, at, smoothstep(0.25, 0.75, now()));
    }
    let c = sum / 8.0;
    // a little too much light, as if one looked into the sun
    return lit(c, vec3f(0.16) * m * v.haze * 1.6 * (0.4 + pure(c)));
}
