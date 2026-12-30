// Folded into a star of mirrors that turns.
fn kaleidoscope(uv: vec2f) -> vec4f {
    let c = square(point(v.centre));
    let p = square(uv) - c;
    let m = smoothstep(0.0, 1.0, middle());
    let part = 6.2831853 / round(v.many);
    let turn = clock() * radians(v.angle);
    let r = length(p);
    let a = atan2(p.y, p.x) + turn;
    let folded = abs(a - part * round(a / part)) - turn * 0.5;
    let star = vec2f(cos(folded), sin(folded)) * r * (1.0 - 0.3 * m);
    let k = smoothstep(0.4, 0.6, now());
    let flat_at = tiled(unsquare(p / (1.0 + 0.6 * m) + c));
    let at = tiled(unsquare(star + c));
    // from the middle outwards the mirrors close
    let far = length(vec2f(e.size.x / e.size.y, 1.0)) * 0.5;
    let on = smoothstep(0.0, 0.12, m * (1.25 + 2.0 * length(c)) - r / far);
    return cross(cross_at(flat_at, flat_at, k), cross_at(at, at, k), on);
}
