// Tiles of the picture, every second one mirrored so that they have no seams. Each push takes them one further,
// or two with mirrored ones, which would stand on their heads otherwise.
fn along(t: f32) -> f32 {
    if v.hits <= 0.0 {
        return 0.0;
    }
    let s = t * v.hits + 1e-4;
    // it starts at once and comes to rest softly
    return (floor(s) + 1.0 - pow(1.0 - min(fract(s) / 0.8, 1.0), 4.0)) * f32(1u + v.mirrored);
}
fn tiled(uv: vec2f) -> vec4f {
    var way = vec2f(0.0, 1.0);
    switch v.way {
        case 1u: { way = vec2f(0.0, -1.0); }
        case 2u: { way = vec2f(1.0, 0.0); }
        case 3u: { way = vec2f(-1.0, 0.0); }
        default: {}
    }
    let size = e.rect.zw - e.rect.xy;
    let q = ((uv - e.rect.xy) / size - 0.5) / v.size + 0.5;
    let now = along(e.time);
    let gone = (now - along(max(e.time - 0.035 * v.smear, 0.0))) * way;
    // as wide as the pixel is on the small picture
    let pixel = 1.0 / (v.size * size * e.size);
    var sum = vec4f(0.0);
    for (var i = 0; i < 24; i++) {
        let x = (f32(i) + 0.5 + shake(uv) * 0.9) / 24.0;
        var at = q + now * way - gone * x + (flower(i, 24.0) * 0.5) * pixel * f32(v.size < 0.99);
        at = select(fract(at), 1.0 - abs(1.0 - 2.0 * fract(at * 0.5)), v.mirrored == 1u);
        sum += src_at(e.rect.xy + at * size);
    }
    return sum / 24.0;
}
