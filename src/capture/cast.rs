//! A screen or a window whose pictures the system hands to us and not to ffmpeg. On Linux with Wayland and on the Mac there is no other
//! way. The last picture is kept here and goes on to the ffmpeg that writes the file, as soon as it arrives.
use crate::capture::{SMALL, Screen};
use crate::lock::{Condvar, Mutex};
use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
pub(super) mod bus;
#[cfg(target_os = "macos")]
pub(super) mod mac;
#[cfg(target_os = "linux")]
pub(super) mod pipewire;
#[cfg(target_os = "linux")]
pub(super) mod portal;
#[cfg(test)]
mod tests;

/// Does the system ask in a window of its own what may be recorded? Then there is no list to choose from, and nothing may be opened
/// before the user wants it.
pub fn asks() -> bool {
    #[cfg(target_os = "linux")]
    return portal::wayland();
    #[cfg(not(target_os = "linux"))]
    false
}

/// Get at the pictures of a screen or window, `watch` when somebody wants to know where the mouse is. Where ffmpeg takes them itself it
/// stays as it is. Where the system asks it waits for the user, and only `name` counts: what the system gave the last time.
#[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
pub(super) fn open(s: Screen, fps: u32, cursor: bool, watch: bool, go: &dyn Fn() -> bool) -> Result<Screen, String> {
    #[cfg(target_os = "linux")]
    if asks() {
        return portal::open(&s.name, fps, cursor, watch, go);
    }
    #[cfg(target_os = "macos")]
    return mac::open(s, fps, cursor, go);
    #[cfg(not(target_os = "macos"))]
    Ok(s)
}

/// Does the system forbid to record the screen until the user allows it in its settings?
pub fn refused() -> bool {
    #[cfg(target_os = "macos")]
    return !mac::allowed();
    #[cfg(not(target_os = "macos"))]
    false
}

/// Ask for that, and show where it is done.
pub fn permit() {
    #[cfg(target_os = "macos")]
    mac::permit();
}

/// Let the user choose in the window of the system. What he took, which opens again by its name, and a small picture of it.
/// It can wait for ever, `stop` ends it.
pub fn choose(cursor: bool, stop: &AtomicBool) -> Result<(Screen, Vec<u8>), String> {
    let s = open(Screen::default(), 30, cursor, false, &|| !stop.load(Relaxed))?;
    let small = s.cast.as_ref().map(|c| c.small(cursor)).unwrap_or_default();
    Ok((Screen { cast: None, ..s }, small))
}

/// Ends when nobody holds it any more.
#[derive(Default)]
pub struct Cast {
    inbox: Mutex<Inbox>,
    news: Condvar,
}

#[derive(Default)]
struct Inbox {
    /// blue, green, red and a byte that means nothing. Empty once `feed` has taken it
    picture: Vec<u8>,
    size: [usize; 2],
    fresh: bool,
    /// where the mouse is in the picture, when the system says it
    mouse: Option<[i32; 2]>,
    arrow: Arc<Arrow>,
    moved: bool,
    /// why no more will come
    over: Option<String>,
    ending: bool,
}

/// What the mouse looks like: blue, green, red and how much of it covers the picture, which is in the colours already.
#[derive(Default, Clone, PartialEq, Debug)]
pub struct Arrow {
    pub size: [usize; 2],
    /// the point that points, from its upper left corner
    pub hot: [i32; 2],
    pub pixels: Vec<u8>,
}

impl PartialEq for Cast {
    fn eq(&self, other: &Cast) -> bool {
        std::ptr::eq(self, other)
    }
}

impl std::fmt::Debug for Cast {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        // stays English
        f.write_str("Cast")
    }
}

/// a screen that stands still is shown again this often, or the file would end with the last movement
const AGAIN: Duration = Duration::from_millis(200);

impl Cast {
    /// A new picture. `fill` gets room for all of its pixels and has to write every one.
    pub(super) fn picture(&self, size: [usize; 2], fill: impl FnOnce(&mut [u8])) {
        let mut i = self.inbox.lock().unwrap();
        i.picture.resize(size[0] * size[1] * 4, 0);
        fill(&mut i.picture);
        (i.size, i.fresh) = (size, true);
        self.news.notify_all();
    }

    /// `at` is None when it is elsewhere, `arrow` when it looks as before.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(super) fn mouse(&self, at: Option<[i32; 2]>, arrow: Option<Arrow>) {
        let mut i = self.inbox.lock().unwrap();
        i.moved |= i.mouse != at || arrow.is_some();
        i.mouse = at;
        if let Some(a) = arrow {
            i.arrow = Arc::new(a);
        }
        self.news.notify_all();
    }

    /// The system sends no more. The first reason counts.
    pub(super) fn close(&self, why: String) {
        self.inbox.lock().unwrap().over.get_or_insert(why);
        self.news.notify_all();
    }

    pub(super) fn over(&self) -> Option<String> {
        self.inbox.lock().unwrap().over.clone()
    }

    /// `feed` passes the last picture on and comes back.
    pub(super) fn end(&self) {
        self.inbox.lock().unwrap().ending = true;
        self.news.notify_all();
    }

    /// Wait for the first picture and say how large it is. `go` says false when nobody wants it any more.
    pub(super) fn first(&self, most: Duration, go: &dyn Fn() -> bool) -> Result<[u32; 2], String> {
        let begin = Instant::now();
        let mut i = self.inbox.lock().unwrap();
        while i.size == [0; 2] && i.over.is_none() && begin.elapsed() < most && go() {
            i = self.news.wait_timeout(i, Duration::from_millis(50)).unwrap().0;
        }
        match &i.over {
            _ if i.size != [0; 2] => Ok(i.size.map(|v| v as u32)),
            Some(said) => Err(tf!("The screen could not be recorded: {said}")),
            None => Err(t!("The screen could not be recorded: no picture arrived").into()),
        }
    }

    /// The first picture as a small one for the window, before anybody records it.
    pub(super) fn small(&self, cursor: bool) -> Vec<u8> {
        let i = self.inbox.lock().unwrap();
        let mut whole = i.picture.clone();
        if let Some(at) = i.mouse.filter(|_| cursor) {
            paint(&i.arrow, at, 1.0, &mut whole, i.size);
        }
        fit(&whole, i.size, SMALL).chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect()
    }

    /// Where the mouse is in what is recorded of `s`, from 0 to 1.
    pub(super) fn spot(&self, s: &Screen) -> Option<[f32; 2]> {
        let i = self.inbox.lock().unwrap();
        let (k, off) = place(i.size, s.size.map(|v| v as usize));
        let at = i.mouse?;
        Some([0, 1].map(|n| (at[n] as f32 * k + off[n] as f32 - s.crop[n] as f32) / s.seen()[n].max(1) as f32))
    }

    /// Pass on every picture as it comes, always as large as `s` was at the beginning, until somebody ends it or there are no more.
    pub(super) fn feed(&self, to: &mut dyn Write, s: &Screen, cursor: bool, fps: u32) {
        let (mut mine, mut from, mut out) = (vec![], [0; 2], vec![]);
        loop {
            let begin = Instant::now();
            let idle = |i: &mut Inbox| !(i.fresh || i.moved && cursor || i.ending || i.over.is_some());
            let mut i = self.news.wait_timeout_while(self.inbox.lock().unwrap(), AGAIN, idle).unwrap().0;
            if std::mem::take(&mut i.fresh) {
                std::mem::swap(&mut mine, &mut i.picture);
                from = i.size;
            }
            i.moved = false;
            let (last, mouse, arrow) = (i.ending || i.over.is_some(), i.mouse.filter(|_| cursor), i.arrow.clone());
            drop(i);
            cut(&mine, from, s, &mut out);
            if let Some(at) = mouse {
                let (k, off) = place(from, s.size.map(|v| v as usize));
                let at = [0, 1].map(|n| (at[n] as f32 * k) as i32 + off[n] as i32 - s.crop[n] as i32);
                paint(&arrow, at, k, &mut out, s.seen().map(|v| v as usize));
            }
            if to.write_all(&out).is_err() || last {
                return;
            }
            // more than twice as many as the file gets are only work
            std::thread::sleep(Duration::from_secs_f64(0.5 / fps as f64).saturating_sub(begin.elapsed()));
        }
    }
}

/// How a picture lies in one of another size: how large, and how far from the left and from above. Never larger than it is, a window
/// that was made smaller keeps its sharp letters.
pub(super) fn place(from: [usize; 2], to: [usize; 2]) -> (f32, [usize; 2]) {
    let k = (0..2).map(|i| to[i] as f32 / from[i].max(1) as f32).fold(1.0, f32::min);
    (k, [0, 1].map(|i| to[i].saturating_sub((from[i] as f32 * k).round() as usize) / 2))
}

/// The picture in one of another size, with black around it.
pub(super) fn fit(picture: &[u8], from: [usize; 2], to: [usize; 2]) -> Vec<u8> {
    let (k, off) = place(from, to);
    let mut out = vec![0; to[0] * to[1] * 4];
    let size = [0, 1].map(|i| ((from[i] as f32 * k).round() as usize).min(to[i]));
    // which pixels of the large one become this one
    let span = |n: usize, i: usize| {
        let a = (n * from[i] / size[i]).min(from[i] - 1);
        a..((n + 1) * from[i] / size[i]).clamp(a + 1, from[i])
    };
    for y in 0..size[1] {
        let row = &mut out[((y + off[1]) * to[0] + off[0]) * 4..][..size[0] * 4];
        if k == 1.0 {
            row.copy_from_slice(&picture[y * from[0] * 4..][..from[0] * 4]);
            continue;
        }
        let rows = span(y, 1);
        for (x, p) in row.chunks_exact_mut(4).enumerate() {
            let (mut sum, across) = ([0u32; 3], span(x, 0));
            for line in rows.clone() {
                for c in picture[(line * from[0] + across.start) * 4..(line * from[0] + across.end) * 4].chunks_exact(4) {
                    (0..3).for_each(|i| sum[i] += c[i] as u32);
                }
            }
            let n = (rows.len() * across.len()) as u32;
            (0..3).for_each(|i| p[i] = (sum[i] / n) as u8);
        }
    }
    out
}

/// What is recorded of a picture: the chosen part, of the size it had at the beginning.
fn cut(picture: &[u8], from: [usize; 2], s: &Screen, out: &mut Vec<u8>) {
    let whole = s.size.map(|v| v as usize);
    let fitted;
    let picture = if from == whole {
        picture
    } else {
        fitted = fit(picture, from, whole);
        &fitted
    };
    let ([w, h], [left, top, ..]) = (s.seen().map(|v| v as usize), s.crop.map(|v| v as usize));
    out.resize(w * h * 4, 0);
    for (y, row) in out.chunks_exact_mut(w * 4).enumerate() {
        row.copy_from_slice(&picture[((y + top) * whole[0] + left) * 4..][..w * 4]);
    }
}

/// The mouse over a picture, `k` times as large.
fn paint(a: &Arrow, at: [i32; 2], k: f32, out: &mut [u8], size: [usize; 2]) {
    let corner = [0, 1].map(|i| at[i] - (a.hot[i] as f32 * k) as i32);
    let wide = a.size.map(|v| (v as f32 * k) as i32);
    for y in 0..wide[1] {
        for x in 0..wide[0] {
            let to = [corner[0] + x, corner[1] + y];
            if (0..2).any(|i| to[i] < 0 || to[i] >= size[i] as i32) {
                continue;
            }
            let from = [x, y].map(|v| (v as f32 / k) as usize);
            let Some(c) = a.pixels.get((from[1] * a.size[0] + from[0]) * 4..).and_then(|c| c.get(..4)) else { continue };
            let p = &mut out[(to[1] as usize * size[0] + to[0] as usize) * 4..][..3];
            (0..3).for_each(|i| p[i] = (c[i] as u32 + p[i] as u32 * (255 - c[3] as u32) / 255).min(255) as u8);
        }
    }
}
