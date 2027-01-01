// A camera that is knocked about. Where the picture ends it goes on mirrored, so there is never a black edge.
fn knock(t: f32, salt: u32) -> f32 {
    let p = t * v.speed;
    return (noise(vec2f(p, 3.7), salt) * 0.7 + noise(vec2f(p * 2.1, 9.2), salt + 1u) * 0.3) * 2.6 - 1.3;
}
fn from_where(uv: vec2f, t: f32, rush: f32) -> vec2f {
    var q = seen_from(uv, v.place);
    q += vec2f(knock(t, 11u), knock(t, 23u)) * v.shake;
    q = rotated(q, -radians(v.turn) - knock(t, 37u) * v.shake * 0.9);
    q /= max((1.0 + v.zoom) * (1.0 + rush), 0.05);
    let at = from_there(q, vec2f(0.0));
    if e.solid == 1u {
        // the outermost pixels are half transparent, doubled they would be a dark line
        let edge = 1.5 / vec2f(textureDimensions(src));
        return clamp(fold(at), e.rect.xy + edge, e.rect.zw - edge);
    }
    return at;
}
fn moved(uv: vec2f) -> vec4f {
    let shaken = v.blur * v.shake > 0.0;
    if !shaken && v.rush == 0.0 {
        return src_at(from_where(uv, e.time, 0.0));
    }
    let n = 20;
    let j = shake(uv);
    var sum = vec4f(0.0);
    for (var i = 0; i < n; i++) {
        let x = (f32(i) + 0.5 + j) / f32(n) - 0.5;
        sum += src_at(from_where(uv, e.time + x * v.blur * 0.05, (x + 0.5) * v.rush * 0.5));
    }
    return sum / f32(n);
}
