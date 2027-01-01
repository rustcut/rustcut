// Cut out with scissors and glued on: a white rim that is not quite even, a shadow, and it is moved a little for each
// photo of a stop motion film. A full picture becomes a smaller print, the rim has to have room.
const FAR = 4000.0;

fn across(uv: vec2f) -> vec4f {
    var best = FAR;
    for (var i = -17; i <= 17; i++) {
        let a = src_at(uv + to_uv(vec2f(f32(i), 0.0))).a;
        if a > 0.3 {
            best = min(best, f32(i * i) + (1.0 - a) * (1.0 - a));
        }
    }
    return vec4f(best, 0.0, 0.0, 1.0);
}
fn down(uv: vec2f) -> vec4f {
    var best = FAR;
    for (var i = -17; i <= 17; i++) {
        best = min(best, src_at(uv + to_uv(vec2f(0.0, f32(i)))).r + f32(i * i));
    }
    return vec4f(sqrt(best), 0.0, 0.0, 1.0);
}
// how far outside of the paper it is, in canvas heights. Inside it is less than 0
fn outside(uv: vec2f, tick: u32) -> f32 {
    let p = seen_from(uv, vec2f(0.0));
    let cut = (noise(p * 17.0, 420u + tick) + 0.5 * noise(p * 41.0, 430u + tick) - 0.75) * v.rough * 0.9 + 0.35 * v.rough * (noise(p * 6.0, 440u) - 0.5);
    let wide = v.width * (1.0 + cut);
    if e.solid == 1u {
        let half = (e.rect.zw - e.rect.xy) * e.size / e.unit * 0.5;
        let q = abs((uv - (e.rect.xy + e.rect.zw) * 0.5) * e.size / e.unit) - half;
        return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - wide;
    }
    return src_at(uv).r * e.size.y / f32(textureDimensions(src).y) / e.unit - wide;
}
fn glued(uv: vec2f) -> vec4f {
    let tick = u32(floor(e.time * v.hits + 1e-4));
    let go = vec3f(random(vec2i(1, 0), 410u + tick * 3u), random(vec2i(2, 0), 410u + tick * 3u), random(vec2i(3, 0), 410u + tick * 3u)) - 0.5;
    let size = select(1.0, 0.84, e.solid == 1u);
    let q = rotated(seen_from(uv, vec2f(0.0)) / size - go.xy * 0.02 * v.wobble, go.z * 0.05 * v.wobble);
    let at = from_there(q, vec2f(0.0));
    let there = outside(at, tick % 3u);
    let paper = clamp(0.5 - px(there), 0.0, 1.0);
    var c = orig_at(at);
    if e.solid == 1u {
        let inner = min(at - e.rect.xy, e.rect.zw - at) * e.size;
        c *= clamp(min(inner.x, inner.y) + 0.5, 0.0, 1.0);
    }
    let fibre = 0.93 + 0.07 * noise(q * 190.0, 450u) - 0.05 * smoothstep(-0.006, 0.0, there);
    let fall = from_there(q - rotated(vec2f(0.008, 0.012), go.z * 0.05 * v.wobble), vec2f(0.0));
    let dark = 0.55 * v.shadow * smoothstep(0.02, -0.008, outside(fall, tick % 3u));
    return over(c, over(vec4f(v.colour.rgb * fibre, 1.0) * paper * v.colour.a, vec4f(0.0, 0.0, 0.0, dark)));
}
