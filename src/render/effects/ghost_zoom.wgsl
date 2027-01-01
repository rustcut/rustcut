// A pale copy of the picture grows out of it with each hit and is gone before the next one.
fn ghost(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let gone = since_hit(v.hits);
    let much = v.amount * pow(1.0 - gone, 1.6);
    if much < 0.002 {
        return c;
    }
    let p = seen_from(uv, v.centre);
    // quick at first
    let far = v.size * select(1.0 - 0.8 * pow(1.0 - gone, 2.5), 1.0, v.hits <= 0.0);
    var sum = vec4f(0.0);
    for (var i = 0; i < 8; i++) {
        let x = (f32(i) + 0.5 + shake(uv) * 0.9) / 8.0;
        let near = 1.0 + far * (0.82 + 0.18 * x);
        let split = 1.0 + 0.05 * v.fringe * far;
        let mid = src_at(from_there(p / near, v.centre));
        sum += vec4f(src_at(from_there(p / near * split, v.centre)).r, mid.g, src_at(from_there(p / near / split, v.centre)).b, mid.a);
    }
    sum /= 8.0;
    // it shines through instead of making everything grey
    let light = max(mix(c.rgb, sum.rgb, 0.75), sum.rgb);
    return vec4f(mix(c.rgb, min(light, vec3f(1.0)), much * 0.85), mix(c.a, max(c.a, sum.a), much * 0.85));
}
