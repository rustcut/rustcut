// Three mirrors in a tube that turns.
fn tube(uv: vec2f) -> vec4f {
    let t = e.time * v.speed;
    var p = rotated(seen_from(uv, v.centre), t * 0.15);
    let far = v.size * 0.28867513;
    var seen = 1.0;
    for (var i = 0; i < 24; i++) {
        var done = true;
        for (var k = 0; k < 3; k++) {
            let n = towards(f32(k) * 120.0 + 90.0);
            let past = dot(p, n) - far;
            if past > 0.0 {
                p -= 2.0 * past * n;
                seen *= 0.985;
                done = false;
            }
        }
        if done {
            break;
        }
    }
    // what lies in front of the mirrors wanders, so the pattern never stays the same
    let look = rotated(p, t * 0.37) * 1.15 + vec2f(sin(t * 0.43 + 0.7), cos(t * 0.31)) * vec2f(0.34, 0.16);
    let c = beyond_at(from_there(look, v.centre));
    let rim = min(min(far - dot(p, towards(90.0)), far - dot(p, towards(210.0))), far - dot(p, towards(330.0)));
    return vec4f(c.rgb * seen * (1.0 - 0.3 * v.edges * exp(-rim / 0.006)), c.a);
}
