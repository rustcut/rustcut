//! Gives a picture the colours of another one. Each channel gets a curve that brings its dark, middle and bright tones to where they
//! are in the other picture (histogram matching, here at a few places only, so it stays smooth and can be changed by hand).
use crate::model::*;

/// how much of the picture is darker than the tones that are brought together
const AT: [f32; 5] = [0.03, 0.25, 0.5, 0.75, 0.97];
/// Tones are pulled apart or together by this much at most. More shows the noise and the steps of a file.
const SLOPE: [f32; 2] = [0.4, 2.5];
/// two tones closer than this are one
const NEAR: f32 = 0.04;
/// fewer pixels say nothing
const ENOUGH: usize = 200;

/// The tones of a picture, RGBA with the colours multiplied by alpha. What is clear is not looked at, nor the black bars around.
fn tones(rgba: &[u8]) -> Option<[[f32; 5]; 3]> {
    let seen: Vec<&[u8]> = rgba.chunks_exact(4).filter(|p| p[3] > 250).collect();
    (seen.len() >= ENOUGH).then(|| {
        std::array::from_fn(|i| {
            let mut count = [0usize; 256];
            seen.iter().for_each(|p| count[p[i] as usize] += 1);
            AT.map(|at| {
                let (mut sum, want) = (0, (seen.len() as f32 * at) as usize);
                count.iter().position(|n| (sum += n, sum > want).1).unwrap_or(255) as f32 / 255.0
            })
        })
    })
}

fn curve(from: [f32; 5], to: [f32; 5]) -> Vec<[f32; 2]> {
    let mut mid: Vec<[f32; 2]> = vec![];
    for (x, y) in from.into_iter().zip(to) {
        match mid.last() {
            Some(l) if x - l[0] < NEAR => {}
            Some(l) => mid.push([x, y.clamp(l[1] + SLOPE[0] * (x - l[0]), l[1] + SLOPE[1] * (x - l[0]))]),
            None => mid.push([x, y]),
        }
    }
    // black and white go along, as steep as they may
    let (first, last) = (mid[0], mid[mid.len() - 1]);
    let low = (first[1] - first[0] * SLOPE[1]).max(0.0).min(first[1]);
    let high = (last[1] + (1.0 - last[0]) * SLOPE[1]).min(1.0);
    let mut all = vec![];
    all.extend((first[0] >= 0.01).then_some([0.0, low]));
    all.extend(mid);
    all.extend((last[0] <= 0.99).then_some([1.0, high]));
    all.iter_mut().for_each(|p| p[1] = p[1].clamp(0.0, 1.0));
    all
}

/// Curves that give the picture `from` the colours of `to`. None when there is too little to see in one of them.
pub fn like_that(from: &[u8], to: &[u8]) -> Option<VisualEffect> {
    let (from, to) = (tones(from)?, tones(to)?);
    let kind = EffectKind::find("curves")?;
    let mut e = VisualEffect::new(1, kind);
    for (i, key) in ["red", "green", "blue"].into_iter().enumerate() {
        let v = kind.values.iter().find(|v| v.key == key)?;
        let points = curve(from[i], to[i]);
        for n in 0..BENDS {
            let p = points.get(n).copied().unwrap_or([NOWHERE; 2]);
            e.anim(v, 2 * n as u8)?.v = p[0];
            e.anim(v, 2 * n as u8 + 1)?.v = p[1];
        }
    }
    Some(e)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a picture with all tones, changed by `f`
    fn scene(f: impl Fn(f32, usize) -> f32) -> Vec<u8> {
        let tone = |n: usize| 0.1 + 0.7 * (n % 997) as f32 / 997.0;
        (0..9000)
            .flat_map(|n| [0, 1, 2, 3].map(|i| if i == 3 { 255 } else { (f(tone(n), i).clamp(0.0, 1.0) * 255.0).round() as u8 }))
            .collect()
    }
    fn through(e: &VisualEffect, key: &str, x: f32) -> f32 {
        let all: Vec<f32> = e.values[key].iter().map(|a| a.v).collect();
        heights(&bends(&all.try_into().unwrap()), [x].into_iter())[0]
    }

    #[test]
    fn a_warm_dark_camera_looks_like_the_other_one() {
        let warm = |x: f32, i: usize| x * [1.0, 0.8, 0.6][i];
        let e = like_that(&scene(warm), &scene(|x, _| x)).unwrap();
        for x in [0.15, 0.4, 0.7] {
            for (i, key) in ["red", "green", "blue"].into_iter().enumerate() {
                let now = through(&e, key, warm(x, i));
                assert!((now - x).abs() < 0.02, "{key} {x}: {now}");
            }
        }
        let same = like_that(&scene(|x, _| x), &scene(|x, _| x)).unwrap();
        assert!([0.0, 0.3, 1.0].iter().all(|x| (through(&same, "red", *x) - x).abs() < 0.01));
    }

    #[test]
    fn one_colour_and_clear_pictures_do_no_harm() {
        let all = [scene(|_, _| 0.5), scene(|_, _| 0.0), scene(|_, _| 1.0), scene(|x, i| if i == 0 { x } else { 0.0 })];
        for (a, b) in all.iter().flat_map(|a| all.iter().map(move |b| (a, b))) {
            let e = like_that(a, b).unwrap();
            for key in ["red", "green", "blue"] {
                let ys: Vec<f32> = (0..=20).map(|x| through(&e, key, x as f32 / 20.0)).collect();
                assert!(ys.windows(2).all(|w| w[1] >= w[0]) && ys.iter().all(|y| (0.0..=1.0).contains(y)), "{key} {ys:?}");
            }
        }
        assert!(like_that(&[0; 9000], &all[0]).is_none());
    }
}
