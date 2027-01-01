// Pixels next to each other that are bright enough change places until they are in order. One can not really sort here: first
// every pixel finds where its run begins and ends, then it takes the colour that belongs to its place among 20 of the run.
fn heading() -> vec2f {
    switch v.way {
        case 1u: { return vec2f(0.0, -1.0); }
        case 2u: { return vec2f(1.0, 0.0); }
        case 3u: { return vec2f(-1.0, 0.0); }
        default: { return vec2f(0.0, 1.0); }
    }
}
// the middle of its thread: they are as wide in every size of the picture
fn thread(uv: vec2f) -> vec2f {
    let wide = max(px(0.0019), 1.0);
    let p = (uv - e.all.xy) * e.size;
    let q = (floor(p / wide) + 0.5) * wide;
    return e.all.xy + select(vec2f(p.x, q.y), vec2f(q.x, p.y), v.way < 2u) / e.size;
}
fn taken(uv: vec2f, level: f32) -> bool {
    let c = orig_at(uv);
    let l = sqrt(luma(max(pure(c), vec3f(0.0))));
    return in_picture(uv) && c.a > 0.5 && select(l > level, l < 1.0 - level, v.kind == 1u);
}
// In steps that are the same for all pixels of a thread, or neighbours would see another end of the same run.
fn walk(uv: vec2f, way: vec2f, level: f32) -> f32 {
    let stride = max(px(v.length) / 40.0, 1.0);
    let place = dot((uv - e.all.xy) * e.size, way);
    let first = (floor(place / stride) + 1.0) * stride - place;
    for (var i = 0; i < 40; i++) {
        let far = first + f32(i) * stride;
        if !taken(uv + to_uv(way * far), level) {
            return far;
        }
    }
    return first + 40.0 * stride;
}
fn ends(uv: vec2f) -> vec4f {
    let at = thread(uv);
    let way = heading();
    let side = dot((at - e.all.xy) * e.size / e.unit, abs(way.yx));
    // other threads at other levels, and the levels move
    let wave = clouds(vec2f(side * 3.0, e.time * v.speed * 0.9), 400u) - 0.5 + 0.18 * (random(vec2i(i32(side * 530.0), 1), 401u) - 0.5);
    let level = mix(1.02, 0.25, v.amount) + wave * 0.7;
    if v.amount <= 0.0 || !taken(at, level) {
        return vec4f(0.0);
    }
    return vec4f(walk(at, -way, level) / e.unit, walk(at, way, level) / e.unit, 1.0, 1.0);
}
fn sorted(uv: vec2f) -> vec4f {
    let run = src_at(uv);
    if run.z < 0.5 || run.x + run.y < 0.004 {
        return orig_at(uv);
    }
    let at = thread(uv);
    let way = heading();
    var all: array<vec4f, 20>;
    for (var i = 0; i < 20; i++) {
        let x = mix(-run.x, run.y, (f32(i) + 0.5) / 20.0);
        let c = orig_at(at + to_uv(way * px(x)));
        all[i] = vec4f(c.rgb, luma(c.rgb));
    }
    let want = run.x / (run.x + run.y) * 19.0;
    var sum = vec3f(0.0);
    for (var i = 0; i < 20; i++) {
        var rank = 0.0;
        for (var k = 0; k < 20; k++) {
            rank += f32(all[k].w > all[i].w || (all[k].w == all[i].w && k < i));
        }
        sum += all[i].rgb * max(1.0 - abs(rank - want), 0.0);
    }
    return vec4f(sum, orig_at(uv).a);
}
