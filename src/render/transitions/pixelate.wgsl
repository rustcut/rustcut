// Squares that get larger in steps and smaller again, the pictures change while nothing can be made out.
fn squares(uv: vec2f) -> vec4f {
    let k = smoothstep(0.35, 0.65, now());
    let cell = v.size * 0.4 * pow(round(middle() * 8.0) / 8.0, 1.6);
    if cell * e.size.y < 1.5 {
        return cross_at(uv, uv, k);
    }
    let corner = floor(square(uv) / cell + 0.5) - 0.5;
    var sum = vec4f(0.0);
    for (var i = 0; i < 25; i++) {
        let at = unsquare((corner + (vec2f(f32(i % 5), f32(i / 5)) + 0.5) / 5.0) * cell);
        sum += cross_at(at, at, k);
    }
    return sum / 25.0;
}
