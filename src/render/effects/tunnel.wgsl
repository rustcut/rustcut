// The picture in the picture in the picture, and the camera flies into it without end.
fn small(uv: vec2f) -> vec4f {
    return src_at(uv);
}
fn tunnel(uv: vec2f) -> vec4f {
    let mid = (e.rect.xy + e.rect.zw) * 0.5;
    let half = (e.rect.zw - e.rect.xy) * e.size / e.unit * 0.5;
    let p = (uv - mid) * e.size / e.unit;
    let gone = fract(e.time * v.speed);
    var out = vec4f(0.0);
    // the smallest first, it lies on top
    for (var i = 9; i >= 0; i--) {
        let n = f32(i) - gone;
        let s = pow(v.size, n);
        let q = rotated(p, radians(-v.turn) * n) / s;
        var at = mid + q * e.unit / e.size;
        let inside = (half - abs(q)) * s;
        let edge = min(inside.x, inside.y);
        let k = select(clamp(px(edge) + 0.5, 0.0, 1.0), 1.0, i == 0);
        if k > 0.0 {
            if e.solid == 1u {
                at = fold(at);
            }
            let c = select(src_at(at), orig_at(at), s > 0.55);
            // deep ones are further from the light
            out += c * k * (1.0 - out.a) * (1.0 - v.shade * 0.5 * smoothstep(0.5, 6.0, n));
            if out.a > 0.995 {
                break;
            }
        } else {
            // around letters there is no sheet that could throw one
            let dark = f32(e.solid) * v.shade * 0.7 * exp(-length(max(-inside, vec2f(0.0))) / (0.05 * s));
            out.a += dark * (1.0 - out.a);
        }
    }
    return out;
}
