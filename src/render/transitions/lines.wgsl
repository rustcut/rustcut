// Speed lines as in a comic rush in from the edges until nothing else is seen.
fn lines(uv: vec2f) -> vec4f {
    let p = square(uv) - square(point(v.centre));
    let far = length(vec2f(e.size.x / e.size.y, 1.0)) * 0.5;
    let r = length(p) / far;
    let m = middle();
    let tick = u32(e.frame / 2);
    let a = atan2(p.y, p.x) / 6.2831853 + 0.5;
    let grow = select(1.0 / (1.0 + m * 0.35), 1.0 / (1.0 + (1.0 - m) * 0.0 + m * 0.35), now() > 0.5);
    let at = unsquare(p * grow + square(point(v.centre)));
    let c = cross_at(at, at, step(0.5, now()));
    var k = 0.0;
    for (var i = 0; i < 2; i++) {
        let n = round(v.many) * f32(i + 1);
        let id = i32(floor(a * n));
        let own = random(vec2i(id, i), tick * 5u + 111u);
        // each is a thin wedge that points to the middle
        let across = abs(fract(a * n) - 0.5) * 2.0;
        let tip = 1.15 - m * (0.55 + 0.75 * own);
        let thick = clamp((r - tip) / (0.35 + 0.5 * own), 0.0, 1.0) * (0.25 + 0.75 * m);
        k = max(k, clamp((thick - across) * r * far * e.size.y / n * 3.0 + 0.5, 0.0, 1.0) * step(tip, r));
    }
    // in the very middle all of it is the colour
    k = max(k, smoothstep(0.86, 0.97, m));
    return cross(c, vec4f(v.colour.rgb, 1.0) * c.a, k * v.colour.a);
}
