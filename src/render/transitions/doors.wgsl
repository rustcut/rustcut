// The old picture opens like a door with two wings, and one walks through.
fn doors(uv: vec2f) -> vec4f {
    let x = clamp(now(), 0.0, 1.0);
    let wide = e.size.x / e.size.y;
    let p = square(uv);
    let a = 1.75 * smoothstep(0.0, 0.85, x);
    let walk = v.far * 1.1 * x * x;
    // the room behind it, dark at first
    let grow = 1.0 / (1.0 + (1.0 - x) * (0.35 + v.far * 0.6));
    let at = unsquare(p / grow);
    let far_room = new_at(at) * inside(at, 1.0);
    var c = over(vec4f(far_room.rgb * mix(1.0 - v.shade, 1.0, smoothstep(0.1, 0.9, x)), far_room.a), backdrop(uv, v.back));
    for (var i = 0; i < 2; i++) {
        let side = f32(i) * 2.0 - 1.0;
        let hinge = vec3f(side * wide * 0.5, 0.0, -walk);
        // away from the viewer, like the doors of a hall
        let right = vec3f(cos(a), 0.0, -side * sin(a));
        let o = hinge - side * right * wide * 0.25;
        var h = hit(p, o, right, vec3f(0.0, 1.0, 0.0));
        if h.z < 0.03 || abs(h.x) > wide * 0.25 + 1.0 / e.size.y {
            continue;
        }
        h.x += side * wide * 0.25;
        let s = sheet(false, h);
        let edge = clamp((wide * 0.25 - abs(h.x - side * wide * 0.25)) * e.size.y / h.z + 1.0, 0.0, 1.0);
        c = over(vec4f(s.rgb * (1.0 - v.shade * 0.7 * sin(min(a, 1.57))), s.a) * edge, c);
    }
    return c;
}
