//! What somebody would want to know before a video goes out: black pictures between others, silence and sound that is too loud. It is
//! looked at while the video is written, so it costs no second run.
use crate::model::Fps;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What {
    Black,
    Silence,
    Loud,
}

/// `at` and `len` are seconds, `at` from the beginning of the timeline
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Flaw {
    pub what: What,
    pub at: f64,
    pub len: f64,
}

/// a picture this bright beside black ones is a cut and not a fade, from 0 to 1
const BRIGHT: f32 = 0.12;
/// a fade may stay black this long, in seconds
const REST: f64 = 2.0;
const SILENT: f32 = 0.001;
/// pauses are shorter
const PAUSE: f64 = 3.0;

#[derive(Default)]
pub struct Pictures {
    n: i64,
    /// how bright the one before was
    last: f32,
    /// where black began, and after a bright picture or not
    black: Option<(i64, bool)>,
    out: Vec<(i64, i64)>,
}

impl Pictures {
    /// The next one: `nv12` as encoders want it, with brightness from 16 to 235, otherwise RGBA. None for the end.
    pub fn next(&mut self, f: Option<&[u8]>, nv12: bool, fps: Fps) {
        // an odd step, or it would look at the same columns in every row
        let (mut sum, mut lit, mut all) = (0.0, 0usize, 0usize);
        let mut look = |v: f32| (sum, lit, all) = (sum + v, lit + (v > 0.035) as usize, all + 1);
        match f {
            Some(f) if nv12 => f[..f.len() / 3 * 2].iter().step_by(61).for_each(|y| look((*y as f32 - 16.0).max(0.0) / 219.0)),
            Some(f) => f.chunks_exact(4).step_by(61).for_each(|p| look(p[0].max(p[1]).max(p[2]) as f32 / 255.0)),
            None => {}
        }
        let mean = sum / all.max(1) as f32;
        // a small title on black is a picture
        if f.is_some() && lit <= all / 2000 {
            self.black.get_or_insert((self.n, self.last > BRIGHT));
        } else if let Some((from, hard)) = self.black.take()
            && (hard || mean > BRIGHT || fps.secs(self.n - from) >= REST)
        {
            self.out.push((from, self.n));
        }
        (self.n, self.last) = (self.n + 1, mean);
    }
    /// `from`: the first frame on the timeline
    pub fn finds(self, from: i64, fps: Fps) -> impl Iterator<Item = Flaw> {
        // all of it is black: that is meant
        let n = self.n - 1;
        self.out.into_iter().filter(move |r| *r != (0, n)).map(move |(a, b)| Flaw {
            what: What::Black,
            at: fps.secs(from + a),
            len: fps.secs(b - a),
        })
    }
}

#[derive(Default)]
pub struct Sounds {
    n: i64,
    quiet: Option<i64>,
    /// the first and the last sample of a place that is too loud
    loud: Option<(i64, i64)>,
    out: Vec<(What, i64, i64)>,
}

impl Sounds {
    /// the next samples, None for the end
    pub fn next(&mut self, block: Option<&[f32]>, channels: usize, rate: i64) {
        for s in block.unwrap_or(&[]).chunks_exact(channels) {
            let top = s.iter().fold(0f32, |a, v| a.max(v.abs()));
            if top < SILENT {
                self.quiet.get_or_insert(self.n);
            } else {
                self.silence(rate);
            }
            if top > 1.001 {
                // one place for the eye, not one for each wave
                if self.loud.is_some_and(|l| self.n - l.1 > rate) {
                    self.out.extend(self.loud.take().map(|(a, b)| (What::Loud, a, b)));
                }
                self.loud = Some((self.loud.map_or(self.n, |l| l.0), self.n));
            }
            self.n += 1;
        }
        if block.is_none() {
            self.silence(rate);
            self.out.extend(self.loud.take().map(|(a, b)| (What::Loud, a, b)));
        }
    }
    fn silence(&mut self, rate: i64) {
        let from = self.quiet.take().filter(|a| (self.n - a) as f64 >= PAUSE * rate as f64);
        self.out.extend(from.map(|a| (What::Silence, a, self.n)));
    }
    /// `from`: the first sample on the timeline
    pub fn finds(self, from: i64, rate: i64) -> impl Iterator<Item = Flaw> {
        let secs = move |n: i64| n as f64 / rate as f64;
        let n = self.n;
        let some = self.out.into_iter().filter(move |o| (o.1, o.2) != (0, n));
        some.map(move |(what, a, b)| Flaw { what, at: secs(from + a), len: secs(b - a) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const FPS: Fps = Fps { num: 25, den: 1 };

    fn black(bright: impl Fn(i64) -> f32, n: i64) -> Vec<(i64, i64)> {
        let mut p = [Pictures::default(), Pictures::default()];
        for i in 0..n {
            let v = bright(i);
            let mut nv12 = vec![(16.0 + v * 219.0) as u8; 160 * 90];
            nv12.extend([128; 160 * 45]);
            p[0].next(Some(&nv12), true, FPS);
            p[1].next(Some(&[(v * 255.0) as u8; 160 * 90 * 4]), false, FPS);
        }
        let [a, b] = p.map(|mut p| {
            p.next(None, true, FPS);
            p.finds(10, FPS).map(|f| ((f.at * 25.0).round() as i64, (f.len * 25.0).round() as i64)).collect::<Vec<_>>()
        });
        assert_eq!(a, b, "both kinds of pictures");
        a
    }

    #[test]
    fn a_hole_is_found_and_a_fade_is_not() {
        assert_eq!(black(|i| if i == 50 { 0.0 } else { 0.5 }, 100), [(60, 1)]);
        let fade = |i: i64| ((i - 50).abs() as f32 - 3.0).max(0.0) / 50.0;
        assert_eq!(black(fade, 100), []);
        assert_eq!(black(|i| ((i - 90).abs() as f32 - 30.0).max(0.0) / 60.0, 180), [(68, 65)], "a fade that stays black");
        assert_eq!(black(|i| if i < 90 { 0.5 } else { 0.0 }, 100), [(100, 10)], "the end");
        assert_eq!(black(|_| 0.0, 100), [], "all of it is black, that is meant");
    }

    #[test]
    fn silence_and_what_is_too_loud() {
        let hear = |f: &dyn Fn(i64) -> f32| {
            let all: Vec<f32> = (0..10_000).flat_map(|i| [f(i), 0.0]).collect();
            let mut s = Sounds::default();
            all.chunks(1400).for_each(|b| s.next(Some(b), 2, 1000));
            s.next(None, 2, 1000);
            s.finds(2000, 1000).map(|f| (f.what, f.at, f.len)).collect::<Vec<_>>()
        };
        assert_eq!(hear(&|i| if (1000..5000).contains(&i) { 0.0 } else { 0.3 }), [(What::Silence, 3.0, 4.0)]);
        assert_eq!(hear(&|i| if (1000..3000).contains(&i) { 0.0 } else { 0.3 }), []);
        assert_eq!(hear(&|i| if i < 6000 { 0.3 } else { 0.0 }), [(What::Silence, 8.0, 4.0)]);
        assert_eq!(hear(&|i| [0.3, -1.4][(i == 700 || i == 900 || i == 4000) as usize]), [(What::Loud, 2.7, 0.2), (What::Loud, 6.0, 0.0)]);
        assert_eq!(hear(&|_| 0.0), []);
    }
}
