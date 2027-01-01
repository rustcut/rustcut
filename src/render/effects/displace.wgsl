// The picture that bends comes in the place of the mask, as large as the clip, and e.turn.x is 2 then. Without one it is a
// pattern. Grey, and where there is nothing, leaves things where they are.
const MIDDLE = 128.0 / 255.0;

fn given() -> bool {
    return e.turn.x > 1.5;
}
// two numbers for a field of a pattern
fn two(i: vec2i, salt: u32) -> vec2f {
    return vec2f(random(i, salt), random(i, salt + 1u));
}
// The piece of broken glass a place is in: what it is called, and how far its edge is.
fn shard(p: vec2f) -> vec3f {
    let i = vec2i(floor(p));
    var near = vec2f(9.0);
    var mine = vec2i(0);
    for (var n = 0; n < 9; n++) {
        let c = i + vec2i(n % 3 - 1, n / 3 - 1);
        let d = length(vec2f(c) + two(c, 41u) - p);
        if d < near.x {
            near = vec2f(d, near.x);
            mine = c;
        } else if d < near.y {
            near.y = d;
        }
    }
    return vec3f(two(mine, 43u), near.y - near.x);
}
// How high a pattern is at a place, in canvas heights from the middle, as grey or as red and green.
fn pattern(p: vec2f) -> vec3f {
    let t = e.time * v.speed;
    let red = v.by == 1u;
    switch v.pattern {
        case 0u: {
            // it rises and turns over
            let q = p * 2.2 + vec2f(0.0, t * 0.35);
            let turn = vec2f(clouds(q + vec2f(t * 0.1, 3.0), 51u), clouds(q + vec2f(7.0, -t * 0.13), 52u)) - 0.5;
            let r = q + turn * 2.4;
            return vec3f(clouds(r, 53u), clouds(r + 19.0, 54u), 0.0) * 1.3 - 0.15;
        }
        case 1u: {
            let q = vec2f(p.x * 7.0, p.y * 3.0 + t * 1.6);
            let bend = (noise(q * 0.5 + vec2f(0.0, t * 0.7), 55u) - 0.5) * 1.6;
            return vec3f(noise(q + bend, 56u) * 0.65 + noise(q * 2.1 - bend, 57u) * 0.35, noise(q + 31.0 - bend, 58u), 0.0);
        }
        case 2u: {
            // two layers of waves that go through each other, with narrow crests
            let q = p * 3.0;
            let bend = vec2f(noise(q * 0.8 + t * 0.5, 59u), noise(q * 0.8 - t * 0.45 + 9.0, 60u)) * 1.3;
            let a = 1.0 - abs(2.0 * noise(q * 1.3 + bend + vec2f(t * 0.5, t * 0.2), 61u) - 1.0);
            let b = 1.0 - abs(2.0 * noise(q * 1.9 - bend - vec2f(t * 0.3, t * 0.55), 62u) - 1.0);
            return vec3f(a * 0.6 + b * 0.4, select(0.0, b * 0.6 + a * 0.4, red), 0.0);
        }
        case 3u: {
            let d = length(p);
            let wave = 0.5 + 0.5 * sin(d * 42.0 - t * 7.0);
            let out = p / max(d, 1e-4);
            return vec3f(select(vec2f(wave), 0.5 + out * (wave - 0.5), red), 0.0);
        }
        case 4u: {
            let s = shard(p * 4.0 + 20.0);
            let turn = (s.xy - 0.5) * vec2f(cos(t * 0.6 + s.x * 6.0), 1.0);
            return vec3f(0.5 + turn, 0.0);
        }
        case 5u: {
            // folds that hang and swing, and the weave
            let swing = (noise(vec2f(p.y * 1.3, t * 0.5), 63u) - 0.5) * 0.5 + (noise(vec2f(p.x * 2.0, p.y * 0.7 + t * 0.4), 64u) - 0.5) * 0.6;
            let x = p.x * 3.2 + swing * 2.0 + p.y * 0.35;
            let fold = 0.5 + 0.34 * sin(x * 3.1) + 0.16 * sin(x * 5.3 + 1.0 + swing * 4.0);
            return vec3f(fold, 0.5 + 0.5 * sin(x * 2.1 + 2.0), 0.0);
        }
        default: {
            let n = two(vec2i(floor(p * 7.0 + 90.0)) + vec2i(0, i32(floor(t * 2.0)) * 57), 65u);
            return vec3f(n, 0.0);
        }
    }
}
fn taken(uv: vec2f) -> vec4f {
    var p = seen_from(uv, vec2f(0.0)) - towards(v.way) * v.drift * e.time;
    p = p / max(v.size, 0.01);
    if given() {
        let at = from_there(p, vec2f(0.0));
        let c = textureSampleLevel(mask, smp, 1.0 - abs(1.0 - 2.0 * fract(at * 0.5)), 0.0);
        return vec4f(c.rgb + (1.0 - c.a) * MIDDLE, 1.0);
    }
    let h = pattern(p);
    return vec4f(select(h.xxx, h, v.by == 1u), 1.0);
}
fn soft(uv: vec2f, way: vec2f) -> vec4f {
    let r = px(v.soft);
    if r < 0.01 {
        return textureSampleLevel(src, smp, uv, 0.0);
    }
    var sum = vec4f(0.0);
    var all = 0.0;
    for (var i = -8; i <= 8; i++) {
        let x = f32(i) / 8.0;
        let k = bell(x);
        sum += textureSampleLevel(src, smp, uv + to_uv(way * x * r), 0.0) * k;
        all += k;
    }
    return sum / all;
}
fn across_it(uv: vec2f) -> vec4f {
    return soft(uv, vec2f(1.0, 0.0));
}
fn down_it(uv: vec2f) -> vec4f {
    return soft(uv, vec2f(0.0, 1.0));
}

fn high(uv: vec2f) -> f32 {
    return luma(textureSampleLevel(src, smp, uv, 0.0).rgb);
}
// how steep it is there, 1 is what a soft edge or the side of a wave has
fn slope(uv: vec2f) -> vec2f {
    let wide = select(0.1 * v.size, max(v.soft, 0.01), given());
    // the picture is smaller here, closer together there is nothing between two of its pixels
    let d = to_uv(vec2f(max(px(wide) * 0.15, e.size.y / f32(textureDimensions(src).y))));
    let far = 2.0 * d.y * e.size.y / e.unit;
    let s = vec2f(high(uv + vec2f(d.x, 0.0)) - high(uv - vec2f(d.x, 0.0)), high(uv + vec2f(0.0, d.y)) - high(uv - vec2f(0.0, d.y)));
    let steep = s / far * wide;
    return steep / max(length(steep), 1.0);
}
fn moved(uv: vec2f) -> vec4f {
    if e.solid == 0u {
        return beyond_at_orig(uv);
    }
    let size = e.rect.zw - e.rect.xy;
    switch v.edges {
        case 0u: {
            return orig_at(fold(uv));
        }
        case 1u: {
            return orig_at(e.rect.xy + fract((uv - e.rect.xy) / size) * size);
        }
        default: {
            // half a pixel inside and half outside, so it ends softly
            let d = min(uv - e.rect.xy, e.rect.zw - uv) * e.size;
            return orig_at(uv) * clamp(min(d.x, d.y) + 0.5, 0.0, 1.0);
        }
    }
}
fn beyond_at_orig(uv: vec2f) -> vec4f {
    return orig_at(uv) * f32(all(abs(uv - 0.5) < vec2f(0.5)));
}
fn bent(uv: vec2f) -> vec4f {
    let c = textureSampleLevel(src, smp, uv, 0.0).rgb;
    var way = vec2f(0.0);
    var steep = vec2f(0.0);
    if v.by == 2u || v.light > 0.0 {
        steep = slope(uv);
    }
    switch v.by {
        case 0u: {
            way = vec2f(luma(c)) - MIDDLE;
        }
        case 1u: {
            way = c.rg - MIDDLE;
        }
        default: {
            way = steep * (1.0 - MIDDLE);
        }
    }
    way = way / (1.0 - MIDDLE);
    // a grey of a video is half a step beside ours
    way = select(way, vec2f(0.0), abs(way) < vec2f(0.0045));
    let by = to_uv(way * vec2f(px(v.across), px(v.down)));
    // what stays is not even a rounding off
    let rests = all(way == vec2f(0.0));
    let mid = select(moved(uv - by), textureLoad(orig, vec2i(uv * e.size), 0), rests);
    var out = mid;
    if v.fringe > 0.0 && !rests {
        // from red to blue in so many steps that no single copy shows
        var all = vec3f(0.0);
        out = vec4f(0.0);
        for (var i = 0; i < 7; i++) {
            let x = f32(i) / 3.0 - 1.0;
            let w = max(1.0 - abs(vec3f(x + 0.7, x, x - 0.7)) * 1.5, vec3f(0.0));
            let c = moved(uv - by * (1.0 - 0.4 * v.fringe * x));
            out += vec4f(c.rgb * w, c.a * w.g);
            all += w;
        }
        out = vec4f(out.rgb / all, out.a / all.g);
        out.a = max(out.a, max(out.r, max(out.g, out.b)));
    }
    if v.light > 0.0 {
        let s = dot(steep, vec2f(-0.6, -0.8)) * v.light;
        out = vec4f(min(out.rgb * (1.0 + 0.6 * s) + max(s - 0.25, 0.0) * 0.5 * out.a, vec3f(out.a)), out.a);
    }
    return out;
}
