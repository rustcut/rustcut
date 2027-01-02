use crate::media::*;
use crate::model::*;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Everything that decides what a decoder puts out. Frame `k` is the source at `src_in + k * step`.
#[derive(Clone, PartialEq, Debug)]
pub struct Spec {
    pub path: PathBuf,
    pub src_in: f64,
    pub speed: f64,
    pub fps: Fps,
    /// clip length, only set when playing backwards
    pub reverse: Option<i64>,
    /// one frame is enough: images and freeze frames
    pub hold: bool,
    pub still: bool,
    pub w: u32,
    pub h: u32,
    pub alpha: bool,
    pub hdr: bool,
    pub matrix: String,
    pub vcodec: String,
    pub treat: Treat,
    pub dur: f64,
}

impl Spec {
    /// All of a file from its beginning, at its own rate and in this size.
    pub(super) fn of(m: &Media, w: u32, h: u32) -> Spec {
        Spec {
            path: m.path.clone(),
            src_in: 0.0,
            speed: 1.0,
            fps: Fps::nearest(m.fps),
            reverse: None,
            hold: false,
            still: false,
            w,
            h,
            alpha: false,
            hdr: m.hdr,
            matrix: m.matrix.clone(),
            vcodec: m.vcodec.clone(),
            treat: m.treat,
            dur: m.dur,
        }
    }
    /// The same to look at each picture, a photo has one.
    pub(super) fn one_by_one(m: &Media, w: u32, h: u32) -> Spec {
        let all = Spec::of(m, w, h);
        if m.still { Spec { fps: Fps { num: 1, den: 1 }, hold: true, still: true, ..all } } else { all }
    }

    pub fn frame_bytes(&self) -> usize {
        let n = self.w as usize * self.h as usize;
        if self.alpha { n * 4 } else { n * 3 / 2 }
    }

    /// the first frame number that is still inside the source, below zero when the clip starts later in it
    pub(super) fn floor(&self) -> i64 {
        -(self.src_in * self.fps.f64() / self.speed + 0.01).floor() as i64
    }

    /// ffmpeg that writes frames `first..` of the clip, always going forward in the source. `lean` takes less memory.
    pub(super) fn command(&self, first: i64, count: Option<usize>, hwaccel: bool, lean: bool) -> Command {
        let (to, out) = if self.alpha { (None, ",format=rgba") } else { (Some("bt709"), ":out_range=tv,format=nv12") };
        let mut c = ffmpeg();
        if lean {
            c.args(["-threads", "2"]);
        }
        let mut c = self.filtered(c, first, hwaccel, to, out);
        if let Some(n) = count {
            c.args(["-frames:v", &n.to_string()]);
        }
        c.args(["-f", "rawvideo", "pipe:1"]).stdout(Stdio::piped());
        c
    }

    /// Adds to `c` how to read the source, which of its frames are shown when, their size and colours.
    /// `to` and `out` are those of `scaled`.
    pub(super) fn filtered(&self, c: Command, first: i64, hwaccel: bool, to: Option<&str>, out: &str) -> Command {
        let Fps { num, den } = self.fps;
        self.paced(c, first, hwaccel, &format!("fps={num}/{den}:start_time=0:round=up,"), to, out)
    }

    /// The same with another filter that says which frames come out. Without one it is each as it is in the file, `T` in the
    /// filters of `out` is then a millisecond less than the seconds since frame `first`.
    pub(super) fn paced(&self, mut c: Command, first: i64, hwaccel: bool, pace: &str, to: Option<&str>, out: &str) -> Command {
        // where each picture counts it has to stay one
        let right = treated(self.treat, !pace.is_empty());
        let mut vf = if self.still { right.clone() } else { String::new() };
        if !self.still {
            // -noaccurate_seek starts at the key frame before `at`, fps holds the last frame shown at or before each time.
            // Times stay as they are in the file, `zero` is the one that belongs to `at`.
            let at = (self.src_in + self.fps.secs(first) * self.speed).max(0.0);
            let clock = inside(&self.path);
            let zero = clock.video + at;
            let seek = zero - clock.start - clock.early;
            if hwaccel && !self.alpha {
                let (kind, filters) = hardware::card(&self.path);
                c.args(["-hwaccel", kind]);
                vf += filters;
                // a busy Apple chip loses pictures, -xerror makes ffmpeg stop instead of showing the one before
                if cfg!(target_os = "macos") {
                    c.arg("-xerror");
                }
            }
            if self.alpha && (self.vcodec == "vp8" || self.vcodec == "vp9") {
                c.args(["-c:v", if self.vcodec == "vp8" { "libvpx" } else { "libvpx-vp9" }]); // the native decoders drop alpha
            }
            c.arg("-copyts");
            if seek > 0.1 {
                c.args(["-noaccurate_seek", "-ss", &format!("{seek:.6}")]);
            }
            vf += &format!("{right}settb=AVTB,setpts=(PTS-{:.0})/{},{pace}", zero * 1e6 + 1000.0, self.speed);
        }
        open(&mut c, &self.path);
        vf += &scaled(&self.path, (!self.hdr).then_some(self.matrix.as_str()), self.alpha, (self.w, self.h), "bicubic", to, out);
        filter(&mut c, &self.path, &vf);
        c
    }
}

/// Filters that put right what the file says wrongly. They come before those that choose pictures by their time.
/// `smooth` makes a picture of each half.
pub(super) fn treated(t: Treat, smooth: bool) -> String {
    let combed = match (t.combed, smooth) {
        (false, _) => "",
        (true, true) => "bwdif=mode=send_field:deint=all,",
        (true, false) => "bwdif=mode=send_frame:deint=all,",
    };
    let turn = ["", "transpose=clock,", "hflip,vflip,", "transpose=cclock,"][t.turn as usize % 4];
    format!("{combed}{turn}")
}

/// Filters for the size and Rec.709 colours. HDR has no `matrix` here, it is always BT.2020. `to` is the matrix of
/// the pictures that come out, None for RGB. `out` ends the last filter and says what else they are.
pub(super) fn scaled(
    path: &Path,
    matrix: Option<&str>,
    alpha: bool,
    (w, h): (u32, u32),
    flags: &str,
    to: Option<&str>,
    out: &str,
) -> String {
    let end = to.map(|m| format!(":out_color_matrix={m}")).unwrap_or_default();
    let size = format!("scale={w}:{h}:flags={flags}");
    let Some(matrix) = matrix else {
        let deep = if alpha { "gbrap10le" } else { "gbrp10le" };
        let table = hdr::table(inside(path).hlg);
        return format!("{size}:in_color_matrix=bt2020,format={deep},lut3d={table}:interp=tetrahedral,scale=flags={flags}{end}{out}");
    };
    let matrix = crate::model::matrix(matrix);
    match to {
        // `scale` makes greys up to two steps darker between matrices, and is slower
        Some(to) if to != matrix => format!(
            "{size}:in_color_matrix={matrix}:out_color_matrix={matrix}:out_range=tv,format=yuv420p,\
             colormatrix={matrix}:{to},scale=in_color_matrix={to}{end}{out}"
        ),
        _ => format!("{size}:in_color_matrix={matrix}{end}{out}"),
    }
}
