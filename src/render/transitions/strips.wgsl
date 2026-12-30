// Strips that slide against each other, one after the other. Each one pushes its piece of the old picture out.
fn strips(uv: vec2f) -> vec4f {
    let up = v.way == 0u;
    let s = select(uv.y, uv.x, up);
    let n = round(v.many);
    let i = clamp(floor(s * n), 0.0, n - 1.0);
    let late = v.late * 0.7;
    let own = clamp((now() - late * i / max(n - 1.0, 1.0)) / (1.0 - late), 0.0, 1.0);
    let x = own * own * (3.0 - 2.0 * own);
    let side = select(-1.0, 1.0, i32(i) % 2 == 0);
    let w = select(vec2f(1.0, 0.0), vec2f(0.0, 1.0), up) * side;
    let gone = uv - w * x;
    let into = gone + w;
    var c = over(new_at(into) * inside(into, 1.0), old_at(gone) * inside(gone, 1.0));
    // the strips throw a little shadow on each other while they move
    let near = min(fract(s * n), 1.0 - fract(s * n)) / n * select(1.0, e.size.x / e.size.y, up);
    c = vec4f(c.rgb * (1.0 - 0.45 * exp(-near * 60.0) * 4.0 * x * (1.0 - x)), c.a);
    return c;
}
