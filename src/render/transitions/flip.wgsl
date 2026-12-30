// A card that is turned over, the new picture is on its back.
fn flip(uv: vec2f) -> vec4f {
    let x = clamp(now(), 0.0, 1.0);
    let sideways = v.way < 2u;
    let sign_of = select(1.0, -1.0, (v.way & 1u) == 0u);
    let a = 3.14159265 * x * sign_of;
    let new_side = x >= 0.5;
    let b = select(a, a - 3.14159265 * sign_of, new_side);
    let o = vec3f(0.0, 0.0, sin(3.14159265 * x) * (0.25 + v.far * 1.6));
    var right = vec3f(1.0, 0.0, 0.0);
    var low = vec3f(0.0, 1.0, 0.0);
    if sideways { right = vec3f(cos(b), 0.0, sin(b)); } else { low = vec3f(0.0, cos(b), sin(b)); }
    let h = hit(square(uv), o, right, low);
    let s = sheet(new_side, h);
    // light runs over it as it turns
    let light = 1.0 - v.shade * 0.7 * abs(sin(b)) + v.shade * 0.5 * exp(-pow((b * sign_of + 0.6) * 5.0, 2.0)) * sin(3.14159265 * x);
    return over(vec4f(min(s.rgb * light, vec3f(s.a)), s.a), backdrop(uv, v.back));
}
