//! Which pictures of a film are worth a look, and how those that were found become moments with a beginning and an end. Only math.
use super::net::{DEEP, SIDE, even};
use std::collections::HashSet;
use std::sync::Arc;

/// seconds between two pictures of a film
pub const STEP: f64 = 0.25;
/// one in so many pictures is looked at, when nothing else happens
const SPAN: usize = 4;
/// Two pictures are compared by the mean colours of so many places across and down.
const PLACES: usize = 16;
/// That much apart, of 255, is another shot, and that little is the same picture still.
const CUT: f32 = 22.0;
const SAME: (f32, f32) = (1.5, 9.0);
/// what does not change is written down after so many seconds all the same
const LONG: f64 = 60.0;
/// pictures that are so alike show the same, those of one shot are
const ALIKE: f32 = 0.85;
/// and these are the same shot again, which goes behind all others of its file
const AGAIN: f32 = 0.93;
/// nobody looks through more
const MOST: usize = 30;

/// What one look has found out, as it lies in the cache: seconds of the file, and 768 numbers that are multiplied by `by`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable, Debug)]
pub struct Piece {
    pub from: f32,
    pub to: f32,
    /// the second of the picture that was looked at
    pub at: f32,
    by: f32,
    v: [[i8; 64]; DEEP / 64],
}

impl Piece {
    /// stands at the end of a file that was looked through
    pub const END: Piece = Piece { from: -1.0, to: -1.0, at: -1.0, by: 0.0, v: [[0; 64]; DEEP / 64] };

    pub fn new((from, to, at): (f64, f64, f64), v: Vec<f32>) -> Piece {
        let v = even(v);
        let by = v.iter().fold(1e-9f32, |a, v| a.max(v.abs())) / 127.0;
        let mut p = Piece { from: from as f32, to: to as f32, at: at as f32, by, v: [[0; 64]; DEEP / 64] };
        p.v.as_flattened_mut().iter_mut().zip(v).for_each(|(p, v)| *p = (v / by).round() as i8);
        p
    }
    pub fn is_end(&self) -> bool {
        self.from < 0.0
    }
    /// what came out of a file that somebody else may have written
    pub fn is_good(&self) -> bool {
        self.is_end() || self.to >= self.from && [self.from, self.to, self.at, self.by].iter().all(|v| v.is_finite())
    }
    /// how alike two are, 1 for the same
    pub fn like(&self, other: &Piece) -> f32 {
        let sum: i32 = self.v.as_flattened().iter().zip(other.v.as_flattened()).map(|(a, b)| (*a as i16 * *b as i16) as i32).sum();
        sum as f32 * self.by * other.by
    }
}

/// a picture that is worth a look, and from when to when something like it is seen
pub struct Look {
    pub from: f64,
    pub to: f64,
    pub at: f64,
    pub rgb: Vec<u8>,
}

type Small = Vec<[f32; 3]>;

fn small(rgb: &[u8]) -> Small {
    let n = SIDE / PLACES;
    let mut out = vec![[0f32; 3]; PLACES * PLACES];
    for (i, p) in rgb.as_chunks::<3>().0.iter().enumerate() {
        let to = &mut out[i / SIDE / n * PLACES + i % SIDE / n];
        (0..3).for_each(|c| to[c] += p[c] as f32);
    }
    out.iter_mut().flatten().for_each(|v| *v /= (n * n) as f32);
    out
}
/// how far two are apart on the whole, and where they are furthest
fn apart(a: &Small, b: &Small) -> (f32, f32) {
    let each = a.iter().zip(b).map(|(a, b)| (0..3).map(|c| (a[c] - b[c]).abs()).sum::<f32>() / 3.0);
    each.fold((0.0, 0.0), |(sum, most), d| (sum + d / a.len() as f32, f32::max(most, d)))
}
/// black, white, or a colour and nothing else
fn blank(s: &Small) -> bool {
    (0..3).all(|c| {
        let (low, high) = s.iter().fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p[c]), h.max(p[c])));
        high - low < 6.0
    })
}

/// Takes the pictures of a film one after the other, `STEP` seconds apart, and says which to look at: about one a second, at least
/// one of each shot, and one for as long as nothing changes.
pub struct Cutter {
    now: f64,
    /// Only key frames are decoded, so far apart in seconds. Nobody knows what was between the last one and another shot.
    gap: f64,
    /// since when the picture is exactly this one
    since: f64,
    last: Option<Small>,
    from: f64,
    span: Vec<(Vec<u8>, Small)>,
    held: Option<(Look, Small)>,
}

impl Cutter {
    pub fn new(from: f64, gap: f64) -> Cutter {
        Cutter { now: from, gap, since: from, last: None, from, span: vec![], held: None }
    }
    pub fn now(&self) -> f64 {
        self.now
    }

    pub fn add(&mut self, rgb: Vec<u8>) -> Vec<Look> {
        let s = small(&rgb);
        let mut out = vec![];
        let far = self.last.as_ref().map_or(0.0, |l| apart(l, &s).0);
        if far > CUT {
            let end = self.now.min((self.since + STEP).max(self.now - self.gap));
            // a flash is no shot
            if self.span.len() > 1 && end > self.from {
                out.extend(self.close(end));
            } else if let Some((h, _)) = &mut self.held {
                h.to = h.to.min(end).max(h.from);
                h.at = h.at.min(h.to - STEP).max(h.from);
            }
            self.span.clear();
            out.extend(self.held.take().map(|h| h.0));
        }
        if far > 0.0 {
            self.since = self.now;
        }
        if self.span.is_empty() {
            self.from = self.now;
        }
        self.last = Some(s.clone());
        self.span.push((rgb, s));
        self.now += STEP;
        if self.span.len() == SPAN {
            out.extend(self.close(self.now));
        }
        out
    }

    /// what is left when there are no more pictures, in a file of `dur` seconds
    pub fn end(mut self, dur: f64) -> Vec<Look> {
        let to = self.now.min(dur).max(self.from);
        let mut out: Vec<Look> = if self.span.is_empty() { None } else { self.close(to) }.into_iter().collect();
        out.extend(self.held.take().map(|h| h.0));
        out.iter_mut().for_each(|l| l.to = l.to.min(dur).max(l.from));
        out
    }

    fn close(&mut self, to: f64) -> Option<Look> {
        // the middle one of those that are surely from before `to`
        let (from, i) = (self.from, (((to - self.from) / STEP).ceil() as usize).clamp(1, self.span.len()) / 2);
        let (rgb, s) = self.span.drain(..).nth(i)?;
        if blank(&s) {
            return self.held.take().map(|h| h.0);
        }
        if let Some((h, was)) = &mut self.held {
            let (all, most) = apart(was, &s);
            if all < SAME.0 && most < SAME.1 && to - h.from < LONG {
                h.to = to;
                return None;
            }
        }
        let look = Look { from, to, at: from + i as f64 * STEP, rgb };
        self.held.replace((look, s)).map(|h| h.0)
    }
}

/// A part of a file that shows one thing, in seconds, and the best picture of it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Found {
    pub film: usize,
    pub from: f64,
    pub to: f64,
    pub at: f64,
}

/// The moments that come closest to `asked`, the best first. There are always some, nobody can say from which on they are wrong.
pub fn closest(films: &[Arc<Vec<Piece>>], asked: &Piece) -> Vec<Found> {
    let mut all: Vec<(f32, usize, usize)> = std::thread::scope(|s| {
        let jobs: Vec<_> = films
            .chunks(films.len().div_ceil(4).max(1))
            .enumerate()
            .map(|(n, part)| {
                s.spawn(move || {
                    let first = n * films.len().div_ceil(4).max(1);
                    let one = |(f, all): (usize, &Arc<Vec<Piece>>)| {
                        all.iter().enumerate().map(|(i, p)| (p.like(asked), first + f, i)).collect::<Vec<_>>()
                    };
                    part.iter().enumerate().flat_map(one).collect::<Vec<_>>()
                })
            })
            .collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap()).collect()
    });
    // more than that would only be pieces of the same few shots
    const FIRST: usize = 5000;
    let order = |a: &(f32, usize, usize), b: &(f32, usize, usize)| b.0.total_cmp(&a.0).then((a.1, a.2).cmp(&(b.1, b.2)));
    if all.len() > FIRST {
        all.select_nth_unstable_by(FIRST, order);
        all.truncate(FIRST);
    }
    all.sort_by(order);
    let (mut out, mut again): (Vec<(Found, &Piece)>, Vec<Found>) = (vec![], vec![]);
    let mut taken = HashSet::new();
    for (_, film, i) in all {
        if out.len() == MOST {
            break;
        }
        if taken.contains(&(film, i)) {
            continue;
        }
        let pieces = &films[film][..];
        let best = &pieces[i];
        let goes_on = |a: usize, b: usize| {
            pieces[b].from - pieces[a].to < 0.6 && !taken.contains(&(film, a)) && !taken.contains(&(film, b)) && {
                let far = if a < i { a } else { b };
                pieces[far].like(best) > ALIKE
            }
        };
        let first = (0..i).rev().take_while(|k| goes_on(*k, k + 1)).last().unwrap_or(i);
        let last = (i + 1..pieces.len()).take_while(|k| goes_on(k - 1, *k)).last().unwrap_or(i);
        taken.extend((first..=last).map(|k| (film, k)));
        let found = Found { film, from: pieces[first].from as f64, to: pieces[last].to as f64, at: best.at as f64 };
        if out.iter().any(|(f, p)| f.film == film && p.like(best) > AGAIN) {
            again.push(found);
        } else {
            out.push((found, best));
        }
    }
    let mut out: Vec<Found> = out.into_iter().map(|f| f.0).collect();
    out.extend(again);
    out.truncate(MOST);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a grey picture with a bright field, as far to the right as `x` says
    fn picture(grey: u8, x: usize) -> Vec<u8> {
        let on = |i: usize| (x..x + 64).contains(&(i % SIDE)) && (64..192).contains(&(i / SIDE));
        (0..SIDE * SIDE).flat_map(|i| [if on(i) { 250 } else { grey }; 3]).collect()
    }
    fn cut(all: &[Vec<u8>], gap: f64, dur: f64) -> Vec<(f64, f64, f64)> {
        let mut c = Cutter::new(0.0, gap);
        let mut out: Vec<Look> = all.iter().flat_map(|p| c.add(p.clone())).collect();
        out.extend(c.end(dur));
        out.iter().map(|l| (l.from, l.to, l.at)).collect()
    }

    #[test]
    fn one_look_a_second_and_one_for_each_shot() {
        // two seconds of something that moves, a shot of half a second, and ten in which nothing happens
        let mut all: Vec<Vec<u8>> = (0..8).map(|i| picture(20, i * 20)).collect();
        all.extend(vec![picture(120, 100); 2]);
        all.extend(vec![picture(200, 10); 40]);
        let want = [(0.0, 1.0, 0.5), (1.0, 2.0, 1.5), (2.0, 2.5, 2.25), (2.5, 12.5, 3.0)];
        assert_eq!(cut(&all, 0.0, 12.5), want);
        // the file is over a little before its last picture would be
        assert_eq!(cut(&all, 0.0, 12.4)[3].1, 12.4);
    }

    #[test]
    fn black_and_flashes_are_left_out() {
        let black = vec![0; SIDE * SIDE * 3];
        let mut all = vec![black; 8];
        all.extend(vec![picture(20, 0); 4]);
        all.push(picture(200, 0));
        all.extend(vec![picture(20, 0); 4]);
        assert_eq!(cut(&all, 0.0, 9.0), [(2.0, 3.0, 2.5), (3.25, 4.25, 3.75)]);
        assert_eq!(cut(&[], 0.0, 9.0), []);
        assert_eq!(cut(&[picture(20, 0)], 0.0, 0.1), [(0.0, 0.1, 0.0)], "a file with one picture");
    }

    #[test]
    fn key_frames_do_not_reach_into_the_next_shot() {
        // one each second, the shot changes somewhere between the third and the fourth
        let all: Vec<Vec<u8>> =
            [(20, 0), (20, 40), (20, 80), (200, 0), (200, 40)].iter().flat_map(|p| vec![picture(p.0, p.1); 4]).collect();
        let found = cut(&all, 1.0, 5.0);
        assert_eq!(found[2], (2.0, 2.25, 2.0));
        // it changes in the middle of four pictures
        let odd: Vec<Vec<u8>> = [(20, 0), (20, 0), (200, 0), (200, 40)].iter().flat_map(|p| vec![picture(p.0, p.1); 3]).collect();
        assert_eq!(cut(&odd, 0.75, 3.0)[..2], [(0.0, 0.75, 0.5), (1.5, 2.5, 2.0)]);
        assert_eq!(found[3].0, 3.0);
    }

    fn piece(from: f64, angle: f32) -> Piece {
        let mut v = vec![0.0; DEEP];
        (v[0], v[1]) = (angle.to_radians().cos(), angle.to_radians().sin());
        Piece::new((from, from + 1.0, from + 0.5), v)
    }

    #[test]
    fn neighbours_are_one_moment_and_the_best_comes_first() {
        let a: Vec<Piece> = [80.0, 70.0, 30.0, 25.0, 20.0, 90.0, 22.0].iter().enumerate().map(|(i, a)| piece(i as f64, *a)).collect();
        let b = vec![piece(0.0, 60.0), piece(1.0, 5.0)];
        let found = closest(&[Arc::new(a), Arc::new(b)], &piece(0.0, 0.0));
        let short: Vec<_> = found.iter().map(|f| (f.film, f.from, f.to, f.at)).collect();
        // seconds 5 and 6 of the first film show again what 1 and 4 did, so they go to the end
        assert_eq!(
            short,
            [(1, 1.0, 2.0, 1.5), (0, 2.0, 5.0, 4.5), (1, 0.0, 1.0, 0.5), (0, 0.0, 2.0, 1.5), (0, 6.0, 7.0, 6.5), (0, 5.0, 6.0, 5.5)]
        );
        assert!(closest(&[], &piece(0.0, 0.0)).is_empty());
    }

    #[test]
    fn eight_bit_are_enough_and_fifty_hours_are_quick() {
        let noise = |seed: u32| -> Vec<f32> {
            let mut x = seed.wrapping_mul(2654435761) | 1;
            let mut next = || {
                (x ^= x << 13, x ^= x >> 17, x ^= x << 5);
                x as f32 / u32::MAX as f32 - 0.5
            };
            (0..DEEP).map(|_| next()).collect()
        };
        let (a, b) = (even(noise(1)), even(noise(2)));
        let mix = even(a.iter().zip(&b).map(|(a, b)| a + b * 0.5).collect());
        let real: f32 = a.iter().zip(&mix).map(|(a, b)| a * b).sum();
        let p = |v: &Vec<f32>| Piece::new((0.0, 1.0, 0.0), v.clone());
        assert!((p(&a).like(&p(&mix)) - real).abs() < 0.002);

        let some: Vec<Piece> = (0..3600).map(|i| Piece { from: i as f32, to: i as f32 + 1.0, ..p(&noise(i + 1)) }).collect();
        let hours = vec![Arc::new(some); 50];
        let begin = std::time::Instant::now();
        let found = closest(&hours, &p(&noise(77)));
        println!("50 hours in {:?}", begin.elapsed());
        assert_eq!((found[0].from, found.len()), (76.0, MOST));
    }
}
