// Strips of the picture jump aside and its colours come apart, in short fits with calm in between.
fn torn(uv: vec2f) -> vec4f {
    if v.amount <= 0.0 {
        return src_at(uv);
    }
    let tick = u32(floor(e.time * 14.0 + 1e-4));
    let fit = random(vec2i(i32(floor(e.time * 3.5 + 1e-4)), 5), 380u) < v.often;
    let wild = v.amount * select(0.06, 0.45 + 0.55 * random(vec2i(3, 1), 381u + tick * 7u), fit);
    let y = (uv.y - e.all.y) / (e.all.w - e.all.y);
    // a few broad strips, and thin ones inside of some
    var by = 0.0;
    for (var i = 0; i < 2; i++) {
        let rows = (4.0 + 9.0 * f32(i)) * mix(2.6, 0.7, v.size);
        let row = i32(floor(y * rows + random(vec2i(i, 2), 382u + tick * 7u)));
        if random(vec2i(row, i), 383u + tick * 7u) < 0.25 + 0.3 * wild {
            by += (random(vec2i(row, i), 384u + tick * 7u) - 0.5) * 0.42 * wild;
        }
    }
    let split = (v.split * (0.05 * wild + 0.25 * abs(by)) + 0.0015 * v.split) * select(-1.0, 1.0, random(vec2i(7, 7), 385u + tick * 7u) > 0.5);
    let at = uv + to_uv(vec2f(px(by), 0.0));
    let d = to_uv(vec2f(px(split), px(split * 0.15)));
    let r = beyond_at(at + d);
    let g = beyond_at(at);
    let b = beyond_at(at - d);
    var out = vec4f(r.r, g.g, b.b, max(g.a, max(r.a, b.a)));
    // here and there a block loses a colour or gets too much light
    let cell = vec2i(i32(floor((uv.x - e.all.x) / (e.all.z - e.all.x) * 7.0 + by * 9.0)), i32(floor(y * 23.0)));
    if random(cell / vec2i(2, 1), 386u + tick * 7u) < 0.07 * wild {
        let which = random(cell, 387u + tick * 7u);
        let one = select(select(vec3f(1.5, 0.15, 0.9), vec3f(0.1, 1.3, 1.5), which < 0.6), vec3f(1.5), which < 0.25);
        out = vec4f(min(out.rgb * one + 0.06 * one * out.a, vec3f(out.a)), out.a);
    }
    let high = (e.all.w - e.all.y) * e.size.y;
    let line = 0.5 + 0.5 * cos(y * 270.0 * 6.2831853);
    return vec4f(out.rgb * (1.0 - 0.28 * wild * line * smoothstep(1.5, 3.0, high / 270.0)), out.a);
}
