// After flow.wgsl, for the morph cut. Its pictures are finished ones of the canvas, so `job.rgba` is 2.

// For each piece of the first picture: how different the second is where it has gone to, how much of it is not the same where it
// lies, and how much of that does not find its way back.
@fragment fn pieces_f(@builtin(position) p: vec4f) -> @location(0) vec4f {
    let tiny = vec2f(textureDimensions(there));
    var sum = vec3f(0.0);
    for (var i = 0; i < 16; i++) {
        let at = (p.xy + (vec2f(f32(i & 3), f32(i >> 2u)) - 1.5) / 4.0) / job.size;
        let v = textureSampleLevel(there, smp, at, 0.0).xy;
        let w = textureSampleLevel(back, smp, at + v, 0.0).xy;
        // what looks the same where it lies can stay there, wherever it seemed to go
        let other = smoothstep(0.01, 0.03, measure(at, vec2f(0.0)));
        sum += vec3f(measure(at, v), other, other * smoothstep(1.0, 3.0, length((v + w) * tiny)));
    }
    return vec4f(sum / 16.0, 1.0);
}
// how different both are around a place after moving by v
fn measure(at: vec2f, v: vec2f) -> f32 {
    var sum = 0.0;
    let one = 1.0 / vec2f(textureDimensions(t0));
    for (var i = 0; i < 9; i++) {
        let o = vec2f(f32(i % 3 - 1), f32(i / 3 - 1)) * one;
        sum += abs(textureSampleLevel(t0, smp, at + o, 0.0).r - textureSampleLevel(t1, smp, at + v + o, 0.0).r);
    }
    return sum / 9.0;
}

// How far the movement can be trusted at a place, out of the pieces of both pictures around it.
@fragment fn trust_f(@builtin(position) p: vec4f) -> @location(0) vec4f {
    var sum = vec3f(0.0);
    var all = 0.0;
    for (var y = -3; y <= 3; y++) {
        for (var x = -3; x <= 3; x++) {
            let o = vec2f(f32(x), f32(y));
            let w = exp(-dot(o, o) / 5.0);
            let at = (p.xy + o) / job.size;
            sum += w * max(textureSampleLevel(t0, smp, at, 0.0).xyz, textureSampleLevel(t1, smp, at, 0.0).xyz);
            all += w;
        }
    }
    sum /= all;
    let good = (1.0 - smoothstep(0.05, 0.1, sum.x)) * (1.0 - smoothstep(0.6, 0.9, sum.z));
    return vec4f(good, sum.yz, 1.0);
}

// How much of what is not the same has its place in both pictures, one pixel for all of them. `job.size` is how many pieces there are.
@fragment fn whole_f(@builtin(position) p: vec4f) -> @location(0) vec4f {
    var sum = vec4f(0.0);
    for (var y = 0.5; y < min(job.size.y, 64.0); y += 1.0) {
        for (var x = 0.5; x < min(job.size.x, 64.0); x += 1.0) {
            sum += textureSampleLevel(t0, smp, vec2f(x, y) / job.size, 0.0);
        }
    }
    sum /= job.size.x * job.size.y;
    // a mouth that opens is little of the picture and may be all that changes
    return vec4f(1.0 - sum.z / (sum.y + 0.15), sum.yz, 1.0);
}

@fragment fn morph_f(@builtin(position) p: vec4f) -> @location(0) vec4f {
    let uv = p.xy / job.size;
    // the middle is `ALIKE` in morph.rs
    let good = textureSampleLevel(t1, smp, uv, 0.0).x * smoothstep(0.5, 0.7, textureSampleLevel(t3, smp, vec2f(0.5), 0.0).x);
    var c = mix(seen(false, uv), seen(true, uv), smoothstep(0.25, 0.75, job.x));
    // the movement is known more roughly than in `mix_f`, and edges would be ragged
    spread = max(2.0 / job.size, 0.7 / vec2f(textureDimensions(there)));
    sure = 35.0;
    if good > 0.0 {
        c = mix(c, between(uv, job.x, 2), good);
    }
    return c;
}
