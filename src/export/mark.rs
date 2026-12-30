//! The small mark of rustcut in a corner of the video, for those who switch it on.
use crate::model::*;

const PNG: &[u8] = include_bytes!("../../assets/icon/mark.png");
const SIZE: (u32, u32) = (496, 160);

/// Over everything, from the first picture to the last. A 360° video has no corners, so it stays without.
pub fn put(p: &mut Project) -> std::io::Result<()> {
    if p.globe || p.duration() == 0 {
        return Ok(());
    }
    let path = crate::media::cache_dir().join("mark.png");
    if std::fs::read(&path).ok().as_deref() != Some(PNG) {
        std::fs::write(&path, PNG)?;
    }
    let (id, len) = (p.id(), p.duration());
    let (w, h) = SIZE;
    p.media.push(Media {
        id,
        path,
        name: "rustcut".into(),
        dur: 5.0,
        w,
        h,
        fps: 25.0,
        video: true,
        still: true,
        alpha: true,
        vcodec: "png".into(),
        ..Default::default()
    });
    let (cw, ch) = (p.w as f32, p.h as f32);
    let short = cw.min(ch);
    let high = short * 0.06;
    let wide = high * w as f32 / h as f32;
    let gap = short * 0.03;
    // the apps for upright videos lay their buttons and texts over the lower part and the very top
    let y = if ch > cw { ch * 0.12 } else { ch - gap - high };
    let mut c = Clip::new(p.id(), Kind::Media(id), 0, len);
    let whole = (cw / w as f32).min(ch / h as f32) * h as f32;
    for (what, v) in [
        (Param::Scale, high / whole),
        (Param::X, (cw - gap - wide / 2.0) / cw - 0.5),
        (Param::Y, (y + high / 2.0) / ch - 0.5),
        (Param::Opacity, 0.9),
    ] {
        c.anim(what).v = v;
    }
    let track = p.add_track(TrackKind::Video);
    p.tracks[track].clips.push(c);
    Ok(())
}
