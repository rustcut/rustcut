//! rustcut transition 1
//! id: ID
//! name: NAME
//! words: stripes blinds wipe
//! value: stripes  number   min 1  max 40  step 1  default 9  name "Stripes"
//! value: turn     angle    default 20  name "Angle"
//! value: soft     percent  default 20  name "Softness"

// Save this file and rustcut shows what you changed at once. What there is besides is in docs/EFFECTS.md
fn draw(uv: vec2f) -> vec4f {
    // it begins as the old picture and ends as the new one, now() goes from 0 to 1
    let across = dot(square(uv), towards(v.turn));
    let place = fract(across * v.stripes);
    let edge = now() * (1.0 + v.soft);
    let left = smoothstep(edge - v.soft - 0.001, edge, place);
    return cross(old_at(uv), new_at(uv), 1.0 - left);
}
