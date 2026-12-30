// Twisted around a point until nothing can be made out, and back.
fn twisted(uv: vec2f, x: f32) -> vec4f {
    let c = square(point(v.centre));
    let p = square(uv) - c;
    let far = length(vec2f(e.size.x / e.size.y, 1.0)) * 0.55;
    let r = clamp(1.0 - length(p) / far, 0.0, 1.0);
    let y = clamp(x, 0.0, 1.0);
    let m = select(y * y * 2.0, 2.0 * (1.0 - y) * (1.0 - y), y > 0.5) * 2.0;
    // on in the same direction: the new one comes out of the turn the old one went into
    let a = radians(v.angle) * r * r * m * select(1.0, -1.0, y > 0.5);
    let at = tiled(unsquare(rotated(p, -a) * (1.0 - 0.35 * m * r) + c));
    return cross_at(at, at, smoothstep(0.4, 0.6, now()));
}
fn swirl(uv: vec2f) -> vec4f {
    if middle() < 0.02 {
        return twisted(uv, now());
    }
    var sum = vec4f(0.0);
    for (var i = 0; i < 16; i++) {
        sum += twisted(uv, now() + 0.05 * v.blur * middle() * ((f32(i) + 0.5 + shake(uv)) / 16.0 - 0.5));
    }
    return sum / 16.0;
}
