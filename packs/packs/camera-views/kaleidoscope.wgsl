//! rustcut effect 1
//! id: rustcut-kaleidoscope
//! name: Kaleidoscope
//! words: mirror star pattern music trippy
//! by: rustcut
//! licence: CC0-1.0
//! value: sides   number   min 2  max 16  step 1  default 6  name "Sides"
//! value: turn    angle    default 0  name "Angle"
//! value: speed   number   min -90  max 90  default 12  name "Turns by itself"
//! value: zoom    number   min 0.3  max 3  default 1  name "Zoom"
//! value: centre  point    name "Centre"

fn draw(uv: vec2f) -> vec4f {
    let p = seen_from(uv, v.centre);
    let part = 6.2831853 / max(round(v.sides), 2.0);
    let whole = atan2(p.y, p.x) + radians(v.turn + v.speed * e.time);
    let a = abs(fract(whole / part) - 0.5) * part;
    let q = vec2f(cos(a), sin(a)) * length(p) / v.zoom;
    return src_at(fold(from_there(q, v.centre)));
}
