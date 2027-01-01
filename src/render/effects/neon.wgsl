// The outlines of everything become tubes of light, the picture itself goes dark behind them.
fn tone(uv: vec2f) -> vec3f {
    return sqrt(max(orig_at(uv).rgb, vec3f(0.0)));
}
// how much of an outline is here
fn outline(uv: vec2f, wide: f32) -> f32 {
    let d = max(px(wide), 0.75);
    let a = tone(uv + to_uv(vec2f(-d, -d)));
    let b = tone(uv + to_uv(vec2f(0.0, -d)));
    let c = tone(uv + to_uv(vec2f(d, -d)));
    let l = tone(uv + to_uv(vec2f(-d, 0.0)));
    let r = tone(uv + to_uv(vec2f(d, 0.0)));
    let f = tone(uv + to_uv(vec2f(-d, d)));
    let g = tone(uv + to_uv(vec2f(0.0, d)));
    let h = tone(uv + to_uv(vec2f(d, d)));
    let x = (c + 2.0 * r + h - a - 2.0 * l - f) * 0.25;
    let y = (f + 2.0 * g + h - a - 2.0 * b - c) * 0.25;
    let k = sqrt(x * x + y * y);
    // a line can not be thinner than a pixel, then it is paler
    return smoothstep(0.07, 0.3, max(k.r, max(k.g, k.b))) * px(wide) / d;
}
fn hue(uv: vec2f) -> vec3f {
    let p = seen_from(uv, vec2f(0.0));
    let t = e.time * v.speed;
    switch v.kind {
        case 1u: {
            let c = pure(orig_at(uv));
            let strong = max(luma(c) + (c - luma(c)) * 2.6, vec3f(0.0));
            return strong / max(max(strong.r, max(strong.g, strong.b)), 0.12);
        }
        case 2u: {
            return v.colour.rgb;
        }
        default: {
            // pink, violet and blue run through the tubes, all colours of the rainbow would look like a toy
            let w = 0.5 + 0.5 * sin(vec3f(0.0, 2.2, 4.1) + p.x * 2.2 - p.y * 1.7 + t * 2.0);
            return vec3f(0.25 + 0.75 * w.x, 0.12 + 0.78 * w.y * w.y, 1.0 - 0.45 * w.x * w.z);
        }
    }
}
fn tubes(uv: vec2f) -> vec4f {
    return vec4f(hue(uv) * outline(uv, v.width * 1.3), 1.0);
}
fn soft(uv: vec2f, way: vec2f) -> vec4f {
    var sum = vec4f(0.0);
    var all = 0.0;
    for (var i = -16; i <= 16; i++) {
        let x = f32(i) / 16.0;
        // a bright core and a long tail
        let k = bell(x) * 0.35 + bell(x * 3.5);
        sum += src_at(uv + to_uv(way * x * px(v.glow))) * k;
        all += k;
    }
    return sum / all;
}
fn across(uv: vec2f) -> vec4f {
    return soft(uv, vec2f(1.0, 0.0));
}
fn down(uv: vec2f) -> vec4f {
    return soft(uv, vec2f(0.0, 1.0));
}
fn shine(uv: vec2f) -> vec4f {
    let c = orig_at(uv);
    let p = pure(c);
    let core = outline(uv, v.width);
    let colour = hue(uv);
    let at = seen_from(uv, vec2f(0.0));
    let flow = 0.85 + 0.15 * sin(e.time * v.speed * 5.0 + at.x * 5.0 + at.y * 4.0);
    let light = (mix(colour, vec3f(1.0), 0.45) * core + src_at(uv).rgb * 2.4) * flow;
    let back = p * v.back * mix(0.35, 1.0, luma(p));
    let rgb = mix(c.rgb, burnt(back * c.a + light * (1.0 - 0.4 * back)), v.amount);
    // around letters the light itself is what one sees
    let a = clamp(max(c.a, max(rgb.r, max(rgb.g, rgb.b))), 0.0, 1.0);
    return vec4f(min(rgb, vec3f(a)) + dither(uv) * a, a);
}
