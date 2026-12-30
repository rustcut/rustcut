// The old picture is glass that breaks: the pieces fly towards the viewer and fall.
fn seed(id: vec2f) -> vec2f {
    let i = vec2i(id);
    return id + 0.12 + 0.76 * vec2f(random(i, 131u), random(i, 132u));
}
fn nearest(p: vec2f) -> vec3f {
    var best = vec3f(0.0, 0.0, 1e5);
    var second = 1e5;
    for (var i = 0; i < 9; i++) {
        let id = floor(p) + vec2f(f32(i % 3), f32(i / 3)) - 1.0;
        let d = distance(p, seed(id));
        if d < best.z {
            second = best.z;
            best = vec3f(id, d);
        } else {
            second = min(second, d);
        }
    }
    return vec3f(best.xy, second - best.z);
}
fn shatter(uv: vec2f) -> vec4f {
    let x = clamp(now(), 0.0, 1.0);
    let hit_at = square(point(v.centre));
    let size = 0.05 + v.size * 0.4;
    // at first only cracks run from where it was hit
    let crack = smoothstep(0.0, 0.16, x);
    let t = max(x - 0.14, 0.0) / 0.86;
    let next = new_at(uv);
    var c = vec4f(next.rgb * (0.55 + 0.45 * smoothstep(0.1, 0.8, x)), next.a);
    // all of it comes closer and falls, the pieces turn and drift apart within that
    let p = (square(uv) - hit_at - vec2f(0.0, 1.5 * t * t)) / (1.0 + 1.9 * t * t + 0.4 * t) / size;
    var top = -1.0;
    for (var i = 0; i < 9; i++) {
        let id = floor(p) + vec2f(f32(i % 3), f32(i / 3)) - 1.0;
        let cell = vec2i(id);
        let own = random(cell, 133u);
        if own < top {
            continue;
        }
        let start = seed(id);
        let turn = (random(cell, 134u) - 0.5) * 5.0 * t;
        let small = 1.0 - 0.72 * smoothstep(0.0, 1.0, t) * (0.6 + 0.4 * own);
        let drift = (vec2f(random(cell, 135u), random(cell, 136u)) - 0.5) * 0.5 * t;
        // as if it tumbled: it gets narrow across an axis of its own
        let axis = towards(own * 360.0);
        let r = p - start - drift;
        let thin = max(abs(cos(turn * 1.7)), 0.12);
        let flat_r = r + axis * dot(r, axis) * (1.0 / thin - 1.0);
        let q = start + rotated(flat_r, -turn) / small;
        let near = nearest(q);
        if near.x != id.x || near.y != id.y {
            continue;
        }
        let at = unsquare(q * size + hit_at);
        let edge = near.z * size * small * e.size.y;
        let k = select(clamp(edge * thin, 0.0, 1.0), 1.0, t <= 0.0) * inside(at, small);
        if k <= 0.0 {
            continue;
        }
        let glass = old_at(at);
        // a bright edge where it broke, and light that runs over a piece as it turns
        let reached = smoothstep(crack * 1.3, crack * 1.3 - 0.25, length(q * size) );
        let rim = exp(-edge * 1080.0 / e.size.y * 0.35) * reached * crack * 0.55;
        let shine = 0.35 * sin(turn * 3.0 + own * 6.0) * smoothstep(0.0, 0.2, t);
        let film = vec4f(burnt(pure(glass) * (1.0 + shine) + rim) * glass.a, glass.a);
        c = cross(c, film, k * (1.0 - smoothstep(0.82, 1.0, x)));
        top = own;
    }
    return c;
}
