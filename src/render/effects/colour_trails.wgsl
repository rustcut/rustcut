// What moved leaves its earlier places behind in colour. `older` runs for every earlier picture, see echo.wgsl: the sum so far
// is `src`, the picture from then comes in the place of the mask.
fn hue(age: f32) -> vec3f {
    switch v.kind {
        case 1u: {
            return mix(v.colour.rgb, v.second.rgb, age);
        }
        case 2u: {
            return vec3f(1.0);
        }
        default: {
            let x = age * 4.4 + e.time * 1.6;
            return clamp(0.55 + 0.6 * cos(x + vec3f(0.0, 2.1, 4.2)), vec3f(0.0), vec3f(1.0));
        }
    }
}
fn older(uv: vec2f) -> vec4f {
    let first = e.turn.x >= e.turn.y;
    let sum = select(textureSampleLevel(src, smp, uv, 0.0), vec4f(0.0), first);
    let then = textureSampleLevel(mask, smp, uv, 0.0);
    let now = textureSampleLevel(orig, smp, uv, 0.0);
    let d = abs(sqrt(max(then, vec4f(0.0))) - sqrt(max(now, vec4f(0.0))));
    let moved = smoothstep(0.07, 0.3, max(max(d.r, d.g), max(d.b, d.a)));
    let age = (e.turn.x - 1.0) / max(e.turn.y, 1.0);
    let own = luma(pure(then));
    let colour = select(hue(age) * (0.25 + 1.1 * own), pure(then), v.kind == 2u);
    let a = moved * pow(v.stay, e.turn.x);
    return sum * (1.0 - a) + vec4f(colour, 1.0) * a;
}
fn done(uv: vec2f) -> vec4f {
    let c = orig_at(uv);
    let s = src_at(uv) * v.amount;
    let a = max(c.a, s.a);
    // light over what is dark, and hardly anything over what is bright
    let rgb = c.rgb * (1.0 - s.a * 0.35) + s.rgb * (1.0 - 0.6 * c.rgb);
    return vec4f(min(rgb, vec3f(a)), a);
}
