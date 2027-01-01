// What an anamorphic lens of a film camera makes of lamps: long thin lines of light to both sides.
fn light(uv: vec2f) -> vec3f {
    let c = src_at(uv);
    let p = pure(c);
    return p * p * smoothstep(v.above - 0.08, v.above + 0.12, max(p.r, max(p.g, p.b))) * c.a;
}
fn bright(uv: vec2f) -> vec4f {
    var near = vec3f(0.0);
    for (var i = 0; i < 4; i++) {
        near += light(uv + to_uv(vec2f(f32(i & 1), f32(i >> 1u)) - 0.5)) * 0.25;
    }
    // a sky is bright as well and is no lamp: only what is brighter than what lies around it
    var wide = vec3f(0.0);
    for (var i = 0; i < 10; i++) {
        wide += light(uv + to_uv(towards(f32(i) * 36.0) * px(0.02 + 0.015 * f32(i & 1)))) * 0.1;
    }
    return vec4f(max(near - wide * 1.25, vec3f(0.0)), 1.0);
}
// light that came from aside, in steps of growing length
fn aside(uv: vec2f, long: f32) -> vec4f {
    let way = towards(v.angle) * long / 16.0;
    var sum = vec3f(0.0);
    var all = 0.0;
    for (var i = -16; i <= 16; i++) {
        let k = exp(-abs(f32(i)) * 0.17);
        sum += src_at(uv + to_uv(way * f32(i))).rgb * k;
        all += k;
    }
    return vec4f(sum / all, 1.0);
}
fn first(uv: vec2f) -> vec4f {
    return aside(uv, px(v.length) / 14.0);
}
fn second(uv: vec2f) -> vec4f {
    return aside(uv, px(v.length));
}
fn add(uv: vec2f) -> vec4f {
    let c = orig_at(uv);
    if v.amount <= 0.0 {
        return c;
    }
    let p = seen_from(uv, vec2f(0.0));
    let up = dot(p, towards(v.angle + 90.0));
    // it is never quite still, as the lamp moves against the lens
    let live = 0.8 + 0.4 * noise(vec2f(up * 9.0, e.time * 2.2), 500u);
    let l = src_at(uv).rgb;
    let glare = (luma(l) * 0.85 + l * 0.15) * v.tint.rgb * v.tint.a * live * v.amount * 48.0;
    return lit(c, glare + pow(glare.b, 2.0) * 0.12);
}
