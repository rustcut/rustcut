//! A thing in a video that somebody clicked on, as a mask: the clicks are saved, its outline in every picture is found again by
//! `media::things` and stays in the cache.
use super::*;
use serde::{Deserialize, Serialize};

/// It says "this belongs to it", or with `yes` off "this does not". The place is a part of the width and height of the file's picture.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Click {
    /// seconds of the file
    pub secs: f64,
    pub at: [f32; 2],
    pub yes: bool,
}

/// Closed lines around a thing and around its holes, in parts of the picture around its middle, like `MaskNow::centre`.
pub type Rings = Vec<Vec<[f32; 2]>>;

impl Click {
    pub(super) fn sane(&self) -> bool {
        (0.0..=MOST_SECONDS).contains(&self.secs) && self.at.iter().all(|v| (0.0..=1.0).contains(v))
    }
}

/// is a place inside, not in a hole
pub fn within_rings(all: &Rings, [x, y]: [f32; 2]) -> bool {
    let crosses = |a: [f32; 2], b: [f32; 2]| (a[1] > y) != (b[1] > y) && x < a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
    all.iter().flat_map(|r| r.iter().zip(r.iter().cycle().skip(1))).filter(|(a, b)| crosses(**a, **b)).count() % 2 == 1
}

/// The place inside that is furthest away from every edge.
pub fn heart_of(all: &Rings) -> Option<[f32; 2]> {
    const N: usize = 48;
    let far = |p: [f32; 2]| all.iter().flatten().map(|q| (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).fold(f32::MAX, f32::min);
    let places = (0..N * N).map(|i| [i % N, i / N].map(|v| (v as f32 + 0.5) / N as f32 - 0.5));
    places.filter(|p| within_rings(all, *p)).map(|p| (far(p), p)).max_by(|a, b| a.0.total_cmp(&b.0)).map(|p| p.1)
}

impl Mask {
    /// One more click on the picture of this moment. `now` is what is seen of the thing there: where nobody has clicked yet its middle
    /// is kept too, or a click on a second part would let go of the first.
    pub fn click(&mut self, click: Click, frame: f64, now: Option<&Rings>) {
        let here = |c: &Click| (c.secs - click.secs).abs() < frame / 2.0;
        if !self.clicks.iter().any(here)
            && !self.clicks.is_empty()
            && let Some([x, y]) = now.and_then(heart_of)
        {
            self.clicks.push(Click { at: [x + 0.5, y + 0.5], yes: true, ..click });
        }
        // the first one has to say what it is
        let yes = click.yes || !self.clicks.iter().any(here);
        self.clicks.push(Click { yes, ..click });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// only its corners are looked at when something asks how far away it is
    fn square(from: f32, to: f32) -> Vec<[f32; 2]> {
        vec![[from, from], [to, from], [to, to], [from, to]]
    }

    #[test]
    fn a_ring_has_an_inside_and_a_heart() {
        let all = vec![square(-0.4, 0.4), square(-0.3, 0.1)];
        assert!(within_rings(&all, [0.3, 0.3]) && !within_rings(&all, [0.0, 0.0]) && !within_rings(&all, [0.45, 0.0]));
        // the band around the hole is widest at its lower right corner
        let [x, y] = heart_of(&all).unwrap();
        assert!(within_rings(&all, [x, y]) && x.max(y) > 0.2, "{x} {y}");
        assert_eq!(heart_of(&vec![]), None);
    }

    #[test]
    fn clicks_on_another_picture_keep_what_was_found() {
        let mut m = Mask::new(1, Form::Thing, [1.0; 2]);
        let click = |secs, x, yes| Click { secs, at: [x, 0.5], yes };
        m.click(click(1.0, 0.2, false), 0.04, None);
        assert!(m.clicks[0].yes, "the first one is always the thing");
        m.click(click(1.0, 0.8, false), 0.04, None);
        assert_eq!(m.clicks.len(), 2);
        m.click(click(2.0, 0.9, false), 0.04, Some(&vec![square(-0.4, 0.0)]));
        assert_eq!(m.clicks.len(), 4);
        assert!(m.clicks[2].yes && m.clicks[2].secs == 2.0 && (m.clicks[2].at[0] - 0.3).abs() < 0.03 && !m.clicks[3].yes);
    }
}
