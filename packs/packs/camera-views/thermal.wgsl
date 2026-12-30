//! rustcut effect 1
//! id: rustcut-thermal
//! name: Thermal camera
//! words: heat infrared predator warm cold
//! by: rustcut
//! licence: CC0-1.0
//! value: reach  number   min 0.3  max 3  default 1.2  name "Sensitivity"
//! value: shift  number   min -0.5  max 0.5  default 0  name "Temperature"
//! value: soft   length   max 3  default 0.6  name "Blur"

// cold is blue and black, warm is yellow and white
fn heat(t: f32) -> vec3f {
    let a = mix(vec3f(0.02, 0.0, 0.12), vec3f(0.35, 0.0, 0.55), smoothstep(0.0, 0.3, t));
    let b = mix(a, vec3f(0.9, 0.18, 0.25), smoothstep(0.25, 0.55, t));
    let c = mix(b, vec3f(1.0, 0.68, 0.05), smoothstep(0.5, 0.8, t));
    return mix(c, vec3f(1.0, 0.98, 0.82), smoothstep(0.8, 1.0, t));
}

fn draw(uv: vec2f) -> vec4f {
    let far = to_uv(vec2f(px(v.soft)));
    var sum = src_at(uv) * 2.0;
    for (var i = 0; i < 8; i++) {
        let a = f32(i) * 0.7853982;
        sum += src_at(uv + vec2f(cos(a), sin(a)) * far);
    }
    let c = sum / 10.0;
    let warm = (luma(pure(c)) - 0.45) * v.reach + 0.5 + v.shift;
    return vec4f(heat(clamp(warm, 0.0, 1.0)) * c.a, c.a);
}
