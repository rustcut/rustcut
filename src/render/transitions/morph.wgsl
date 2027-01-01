// What is left when the pictures have too little in common, or while the real thing is not ready: a quick dissolve.
fn apart(uv: vec2f) -> vec4f {
    return cross(old_at(uv), new_at(uv), smoothstep(0.25, 0.75, now()));
}
