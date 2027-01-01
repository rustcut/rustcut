// A short look through a strong lens: the middle jumps closer, the colours come apart towards the edge.
fn zoomed(uv: vec2f) -> vec4f {
    if v.amount <= 0.0 {
        return src_at(uv);
    }
    let hit = v.amount * pow(1.0 - since_hit(v.hits), 3.5);
    let p = seen_from(uv, v.centre);
    let r = dot(p, p);
    // the edge stays where it is, or nothing would be behind it
    let close = hit * 0.55 * exp(-r * 1.1);
    let apart = v.fringe * (0.012 * v.amount + 0.12 * hit) * min(r, 1.5);
    var sum = vec4f(0.0);
    var all = vec3f(0.0);
    for (var i = 0; i < 24; i++) {
        let x = (f32(i) + 0.5 + shake(uv) * 0.9) / 24.0;
        let c = src_at(from_there(p * (1.0 - close - apart * x - v.smear * hit * 0.16 * r / (0.3 + r) * x), v.centre));
        // red is bent least and blue most
        let k = max(1.0 - abs(x - vec3f(0.14, 0.5, 0.86)) * 2.6, vec3f(0.02));
        sum += vec4f(c.rgb * k, c.a / 24.0);
        all += k;
    }
    return vec4f(min(sum.rgb / all, vec3f(sum.a)), sum.a);
}
