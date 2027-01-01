// Ink, screen tone and paper. What is dark next to its surroundings is ink, so faces and folds are drawn in any light.
fn shade(uv: vec2f) -> f32 {
    return sqrt(luma(max(pure(src_at(uv)), vec3f(0.0))));
}
// how bright it is here, close by and further around
fn around(uv: vec2f) -> vec4f {
    var mean = vec2f(0.0);
    for (var i = 0; i < 32; i++) {
        let at = flower(i, 32.0);
        mean += vec2f(shade(uv + to_uv(at * px(0.03))), shade(uv + to_uv(at * px(0.3)))) / 32.0;
    }
    var own = 0.0;
    for (var i = 0; i < 9; i++) {
        own += shade(uv + to_uv(flower(i, 9.0) * px(0.0025))) / 9.0;
    }
    return vec4f(own, mean, 1.0);
}
fn drawn(uv: vec2f) -> vec4f {
    let c = orig_at(uv);
    let l = src_at(uv).xyz;
    let light = l.x - mix(l.z, 0.5, 0.25);
    let pen = (l.x - l.y) * 3.0 * v.lines;
    let black = 1.0 - smoothstep(-0.018, 0.018, light * 0.75 + pen + 0.2 - 0.26 * v.dark);
    // two tones, as sheets that are glued on
    let y = light + pen * 0.35;
    let s = px(v.size);
    let q = rotated((uv - point(vec2f(0.0))) * e.size / s, 0.78539816);
    let d = length(fract(q) - 0.5);
    let tone = select(select(0.0, 0.2, y < 0.015), 0.36, y < -0.11);
    let dot = clamp((tone - d) * s + 0.5, 0.0, 1.0) * step(0.01, tone);
    // dots too small to be seen are grey
    let grey = mix(tone * tone * 3.14, dot, smoothstep(2.0, 4.0, s));
    return vec4f(mix(v.paper.rgb, vec3f(0.05, 0.045, 0.06), max(black, grey)) * c.a, c.a);
}
