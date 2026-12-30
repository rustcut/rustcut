// The old picture is a sheet of paper that somebody tears in two.
fn ragged(y: f32) -> f32 {
    return (noise(vec2f(y * 3.0, 0.5), 101u) - 0.5) * 0.16 + (noise(vec2f(y * 17.0, 0.5), 102u) - 0.5) * 0.035
        + (noise(vec2f(y * 80.0, 0.5), 103u) - 0.5) * 0.008;
}
// how much of a half is at a place of the sheet: x the picture, y the paper with its torn edge
fn half_of(q: vec2f, side: f32) -> vec2f {
    let s = (q.x - ragged(q.y)) * side;
    let fibre = v.edge * 0.09 * (0.35 + 0.65 * noise(vec2f(q.y * 23.0, side), 104u)) + 0.006 * noise(q * 160.0, 105u);
    // the white shows on one half more than on the other
    let rim = select(0.25, 1.0, side > 0.0) * fibre;
    return vec2f(clamp((s - rim) * e.size.y + 0.5, 0.0, 1.0), clamp(s * e.size.y + 0.5, 0.0, 1.0));
}
fn tear(uv: vec2f) -> vec4f {
    let x = clamp(now(), 0.0, 1.0);
    let wide = e.size.x / e.size.y;
    let lean = radians(v.angle);
    let p = rotated(square(uv), -lean);
    let far = length(vec2f(wide, 1.0));
    var c = new_at(uv);
    let start = smoothstep(0.0, 0.05, x);
    for (var i = 0; i < 2; i++) {
        let side = f32(i) * 2.0 - 1.0;
        // it opens from above around a point at the lower end, and then both halves are taken away
        let a = side * (0.09 * smoothstep(0.0, 0.45, x) + 0.3 * x * x);
        let foot = vec2f(0.0, 0.62);
        let by = vec2f(side * far * 0.75 * pow(max(x - 0.28, 0.0) / 0.72, 1.8), 0.12 * x * x);
        let q = rotated(p - foot - by, -a) + foot;
        let low = rotated(p - foot - by - vec2f(-side * 0.012, 0.02) , -a) + foot;
        let at = unsquare(rotated(q, lean));
        let lies = unsquare(rotated(low, lean));
        // the shadow of a half, soft because the paper lifts off
        let dark = smoothstep(-0.05, 0.02, (low.x - ragged(low.y)) * side) * inside(lies, 0.05);
        c = vec4f(c.rgb * (1.0 - 0.4 * dark * start * (1.0 - smoothstep(0.85, 1.0, x))), c.a);
        let k = half_of(q, side) * inside(at, 1.0);
        let film = old_at(at);
        let paper = vec4f(vec3f(0.9 + 0.1 * noise(q * 90.0, 106u)), 1.0) * film.a;
        // the seam does not show before it tears
        c = cross(c, cross(film, paper, (1.0 - k.x) * start), k.y);
    }
    return select(c, old_at(uv), x < 0.004);
}
