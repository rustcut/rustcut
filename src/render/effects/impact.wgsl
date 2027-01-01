// The drawn frames between two blows in an anime: first the negative, then ink on paper, then it goes on.

// how bright it is, and how bright around it, so a dark scene gives a picture as well
fn shade(uv: vec2f) -> f32 {
    return sqrt(luma(max(src_at(uv).rgb, vec3f(0.0))));
}
fn around(uv: vec2f) -> vec4f {
    var mean = vec2f(0.0);
    for (var i = 0; i < 32; i++) {
        let at = flower(i, 32.0);
        mean += vec2f(shade(uv + to_uv(at * px(0.045))), shade(uv + to_uv(at * px(0.3)))) / 32.0;
    }
    var own = 0.0;
    for (var i = 0; i < 9; i++) {
        own += shade(uv + to_uv(flower(i, 9.0) * px(0.0025))) / 9.0;
    }
    return vec4f(own, mean, 1.0);
}
// wedges that point at the middle, other ones in each of the frames
fn wedges(p: vec2f, salt: u32) -> f32 {
    let r = length(p);
    var k = 0.0;
    for (var i = 0u; i < 2u; i++) {
        let many = 46.0 + 50.0 * f32(i);
        let a = (atan2(p.y, p.x) / 6.2831853 + 0.5) * many;
        let n = vec2i(i32(floor(a)), i32(i));
        let begin = mix(1.05, 0.3, v.lines) * (0.7 + 0.7 * random(n, salt));
        let wide = 0.42 * random(n, salt + 1u) * smoothstep(begin, begin + 0.7, r);
        let off = (abs(fract(a) - 0.5) - wide) / many * 6.2831853 * r;
        k = max(k, clamp(0.5 - px(off), 0.0, 1.0) * step(begin, r) * step(random(n, salt + 2u), 0.35 + 0.5 * v.lines));
    }
    return k * step(0.001, v.lines);
}
fn blow(uv: vec2f) -> vec4f {
    let c = orig_at(uv);
    let gone = since_hit(v.hits) / max(v.hits, 0.001) / v.length;
    if gone >= 1.0 || v.amount <= 0.0 {
        return c;
    }
    let second = gone >= 0.5;
    let p = seen_from(uv, v.centre);
    // it jumps a little closer with each frame
    let at = from_there(p * select(0.94, 0.86, second), v.centre);
    let l = src_at(at).xyz;
    // half of it is light and shadow, half the drawing of faces and folds
    // a little difference is no drawing, or leaves and walls turn into camouflage
    let own = l.x - l.y;
    let y = (l.x - mix(l.z, 0.5, 0.3)) * 0.6 + sign(own) * max(abs(own) - 0.03, 0.0) * 1.9;
    var k = smoothstep(-0.02, 0.02, y + 0.012);
    k = max(k, wedges(p / vec2f(1.15, 0.8), 320u + u32(second)) * f32(!second));
    k *= 1.0 - wedges(p / vec2f(1.15, 0.8), 322u) * f32(second);
    if !second {
        k = 1.0 - k;
    }
    let paper = select(vec3f(0.96), v.colour.rgb, v.kind == 1u);
    let ink = vec3f(0.02);
    return vec4f(mix(pure(c), mix(ink, paper, k), v.amount) * c.a, c.a);
}
