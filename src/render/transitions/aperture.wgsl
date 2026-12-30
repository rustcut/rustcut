// The blades of a lens close and open again.
fn aperture(uv: vec2f) -> vec4f {
    let x = clamp(now(), 0.0, 1.0);
    let wide = e.size.x / e.size.y;
    let p = square(uv);
    let n = round(v.blades);
    let part = 6.2831853 / n;
    let shut = 1.0 - abs(2.0 * x - 1.0);
    let far = length(vec2f(wide, 1.0)) * 0.5 / cos(part * 0.5) * 1.12;
    // the hole turns while it closes
    let r = far * (1.0 - smoothstep(0.0, 0.92, shut));
    let q = rotated(p, -shut * 1.1 - 0.3);
    // every blade is a half plane, the hole is what none of them covers
    var d = 1e5;
    var which = 0.0;
    let a = atan2(q.y, q.x) / part;
    let near = floor(a);
    for (var i = 0; i < 4; i++) {
        let id = near + f32(i) - 1.0;
        let t = towards(degrees((id + 0.5) * part));
        // one edge of a blade lies on the next one
        let along = dot(q, vec2f(-t.y, t.x));
        let gap = r - dot(q, t);
        if gap < d && (along > -r * tan(part * 0.5) - 1e-4 || i > 0) {
            d = gap;
            which = id;
        }
    }
    let c = select(new_at(uv), old_at(uv), x < 0.5);
    let see = clamp(d * e.size.y + 0.5, 0.0, 1.0);
    let t = towards(degrees((which + 0.5) * part));
    let along = dot(q, vec2f(-t.y, t.x));
    // brushed metal: a light edge at the hole, darker to the outside
    let id = which - n * floor(which / n);
    let metal = 0.8 + 0.25 * sin(id * 2.4 + 0.7) + 0.35 * exp(d * 26.0) - 0.25 * clamp(-d, 0.0, 1.0) + 0.12 * clamp(along, -1.0, 1.0);
    let blade = vec4f(v.colour.rgb * clamp(metal, 0.0, 1.6), 1.0) * mix(old_at(uv).a, new_at(uv).a, step(0.5, x));
    let on = smoothstep(0.0, 0.03, shut);
    return cross(blade, c, select(see, 1.0, on <= 0.0));
}
