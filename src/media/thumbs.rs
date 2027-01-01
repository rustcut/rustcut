use crate::media::*;
use crate::model::*;
use std::process::Stdio;
use std::time::Duration;

/// small pictures spread evenly over a file, for the timeline and the media bin
pub struct Thumbs {
    pub every: f64,
    pub w: u32,
    pub h: u32,
    pub frames: Vec<Vec<u8>>,
}

pub fn thumbs(m: &Media) -> Option<Thumbs> {
    film(m, (m.dur / 150.0).max(1.0))
}

/// The same with a picture every so many seconds. Below one second they are exact, and that is slow with a long file.
pub fn film(m: &Media, every: f64) -> Option<Thumbs> {
    let h = 54;
    let w = ((m.w as f64 / m.h as f64 * h as f64) as u32).clamp(8, 400);
    if m.is_lottie() {
        let frames = lottie_pictures(m, (w, h), (0..).map(|i| i as f64 * every).take_while(|t| *t < m.dur.max(0.001)));
        return (!frames.is_empty()).then_some(Thumbs { every, w, h, frames });
    }
    let mut c = ffmpeg();
    if !m.still && every >= 1.0 {
        c.args(["-skip_frame", "nokey"]);
    }
    open(&mut c, &m.path);
    let rate = if m.still { String::new() } else { format!("fps=1/{every}:start_time=0:round=up,") };
    let colours = scaled(&m.path, (!m.hdr).then_some(&m.matrix), m.alpha, (w, h), "area", None, ",format=rgba");
    filter(&mut c, &m.path, &(treated(m.treat, false) + &rate + &colours));
    c.args(["-f", "rawvideo", "pipe:1"]);
    // ffmpeg hangs here now and then, the timeout grows with the length of the file
    let out = within(c, Duration::from_secs_f64(60.0 + m.dur / 8.0)).ok()?;
    let frames: Vec<_> = out.stdout.chunks_exact((w * h * 4) as usize).map(|f| f.to_vec()).collect();
    (!frames.is_empty()).then_some(Thumbs { every, w, h, frames })
}

/// The small picture at exactly `at` seconds, slower than one of `thumbs`.
pub fn thumb(m: &Media, at: f64, (w, h): (u32, u32)) -> Option<Frame> {
    if m.is_lottie() {
        return lottie_pictures(m, (w, h), [at]).pop().map(|data| Frame { w, h, rgba: true, data });
    }
    let s = Spec { src_in: at, w, h, alpha: m.alpha, ..Proxy::new(m).spec };
    let mut c = ffmpeg();
    c.args(["-threads", "2"]);
    let mut c = s.filtered(c, 0, false, None, ":flags=area,format=rgba");
    c.args(["-frames:v", "1", "-f", "rawvideo", "pipe:1"]);
    let data = within(gentle(c), Duration::from_secs(30)).ok()?.stdout;
    (data.len() == (w * h * 4) as usize).then_some(Frame { w, h, rgba: true, data })
}

impl Frame {
    /// smaller, each pixel is the average of those it stands for
    pub(super) fn shrunk(&self, w: u32, h: u32) -> Frame {
        let part = |i: u32, of: u32, all: u32| {
            let from = i as usize * all as usize / of as usize;
            from..((i as usize + 1) * all as usize / of as usize).max(from + 1)
        };
        let mut data = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let (mut sum, mut n) = ([0u32; 4], 0);
                for (y, x) in part(y, h, self.h).flat_map(|y| part(x, w, self.w).map(move |x| (y, x))) {
                    let p = &self.data[(y * self.w as usize + x) * 4..][..4];
                    (0..4).for_each(|i| sum[i] += p[i] as u32);
                    n += 1;
                }
                data.extend(sum.map(|s| ((s + n / 2) / n) as u8));
            }
        }
        Frame { w, h, rgba: true, data }
    }
}

/// A few seconds of a video from `at`, small and 16:9. One picture of a still.
pub fn reel(m: &Media, at: f64, rate: f64) -> Vec<Frame> {
    let (w, h) = (320, 180);
    let k = (w as f64 / m.w.max(1) as f64).max(h as f64 / m.h.max(1) as f64);
    let cover = [(m.w, w), (m.h, h)].map(|(side, least)| ((side as f64 * k).round() as u32).max(least));
    if m.is_lottie() {
        let times = (0..if m.still { 1 } else { (rate * 2.0) as usize }).map(|i| at + i as f64 / rate);
        let [left, top] = [(cover[0] - w) / 2, (cover[1] - h) / 2].map(|v| v as usize);
        let row = |f: &[u8], y: usize| f[((y + top) * cover[0] as usize + left) * 4..][..w as usize * 4].to_vec();
        let cut = |f: Vec<u8>| Frame { w, h, rgba: true, data: (0..h as usize).flat_map(|y| row(&f, y)).collect() };
        return lottie_pictures(m, cover.into(), times).into_iter().map(cut).collect();
    }
    let mut c = ffmpeg();
    if !m.still {
        c.args(["-ss", &at.to_string(), "-t", "2"]);
    }
    open(&mut c, &m.path);
    let rate = if m.still { String::new() } else { format!("fps={rate},") };
    let cut = format!(",crop={w}:{h},format=rgba");
    let colours = scaled(&m.path, (!m.hdr).then_some(&m.matrix), m.alpha, cover.into(), "area", None, &cut);
    filter(&mut c, &m.path, &(treated(m.treat, false) + &rate + &colours));
    c.args(["-frames:v", if m.still { "1" } else { "48" }]);
    let Ok(out) = c.args(["-f", "rawvideo", "pipe:1"]).stdout(Stdio::piped()).output() else { return vec![] };
    out.stdout.chunks_exact((w * h * 4) as usize).map(|f| Frame { w, h, rgba: true, data: f.to_vec() }).collect()
}

/// The picture in a file, or the first one of a video, for the letters of a text. Takes a moment.
pub fn fill_picture(path: &std::path::Path) -> Result<Picture, String> {
    let mut c = ffmpeg();
    open(&mut c, path);
    let size = format!("scale='min({FILL_SIDE},iw)':'min({FILL_SIDE},ih)':force_original_aspect_ratio=decrease");
    c.args(["-frames:v", "1", "-vf", &size, "-pix_fmt", "yuvj444p", "-q:v", "3", "-f", "mjpeg", "pipe:1"]);
    let made = within(c, std::time::Duration::from_secs(20)).ok().and_then(|out| Picture::from_jpeg(out.stdout));
    made.ok_or_else(|| tf!("There is no picture in {}", path.file_name().unwrap_or_default().to_string_lossy()))
}
