//! A few sounds that are always there: made by rustcut out of noise and sines, so there is no file and nobody to name. And what is
//! measured of any sound to see what it suits (model/fitting.rs).
use crate::audio::*;
use crate::model::*;
use std::f32::consts::TAU;

pub struct MadeSound {
    pub name: &'static str,
    pub kind: Wants,
    make: fn() -> Vec<Frame>,
}

pub const MADE_SOUNDS: [MadeSound; 11] = [
    MadeSound { name: "Whoosh", kind: Wants::Whoosh, make: || whoosh(0.75, 0.48, (350.0, 2600.0), 0.5, 1) },
    MadeSound { name: "Quick whoosh", kind: Wants::Whoosh, make: || whoosh(0.36, 0.45, (700.0, 4800.0), 0.25, 2) },
    MadeSound { name: "Deep whoosh", kind: Wants::Whoosh, make: || whoosh(1.3, 0.55, (110.0, 750.0), 1.0, 3) },
    MadeSound { name: "Hit", kind: Wants::Hit, make: || hit(0.9, 58.0, 0.55, 4) },
    MadeSound { name: "Deep hit", kind: Wants::Hit, make: || hit(2.4, 38.0, 0.35, 5) },
    MadeSound { name: "Soft hit", kind: Wants::Hit, make: || hit(0.5, 75.0, 0.12, 6) },
    MadeSound { name: "Riser", kind: Wants::Riser, make: || riser(2.0, 7) },
    MadeSound { name: "Long riser", kind: Wants::Riser, make: || riser(4.0, 8) },
    MadeSound { name: "Click", kind: Wants::Click, make: || click(&[(2300.0, 0.004), (4300.0, 0.0025)], 0.35, 9) },
    MadeSound { name: "Key", kind: Wants::Click, make: || click(&[(190.0, 0.012), (1500.0, 0.005), (3200.0, 0.003)], 0.8, 10) },
    MadeSound { name: "Pop", kind: Wants::Click, make: pop },
];

impl MadeSound {
    /// Always the same samples, with their highest at half of what fits.
    pub fn samples(&self) -> Vec<Frame> {
        let mut out = (self.make)();
        let top = out.iter().flatten().fold(1e-9f32, |a, v| a.max(v.abs()));
        out.iter_mut().flatten().for_each(|v| *v *= 0.5 / top);
        out
    }
}

struct Noise(u32);
impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// A filter whose frequency may change with every sample: what is below it, around it and above it (after Andrew Simper, 2013).
#[derive(Default, Clone, Copy)]
struct Sweep {
    a: f32,
    b: f32,
}
impl Sweep {
    fn step(&mut self, x: f32, hz: f32, q: f32) -> [f32; 3] {
        let g = (std::f32::consts::PI * (hz / SR as f32).min(0.45)).tan();
        let k = 1.0 / q;
        let a1 = 1.0 / (1.0 + g * (g + k));
        let v1 = a1 * (self.a + g * (x - self.b));
        let v2 = self.b + g * v1;
        (self.a, self.b) = (2.0 * v1 - self.a, 2.0 * v2 - self.b);
        [v2, v1 * k, x - k * v1 - v2]
    }
}

fn length(secs: f32) -> usize {
    (secs * SR as f32) as usize
}
/// a sound must not begin or end with a jump
fn edge(i: usize, n: usize) -> f32 {
    (i as f32 / 96.0).min((n - i) as f32 / 480.0).min(1.0)
}

/// Air that comes closer, passes at `peak` of its length from left to right, and goes. `deep`: how much of it one feels.
fn whoosh(secs: f32, peak: f32, (low, high): (f32, f32), deep: f32, seed: u32) -> Vec<Frame> {
    let (n, mut dice) = (length(secs), Noise(seed * 7919));
    let (mut air, mut body, mut hiss) = ([Sweep::default(); 2], [Sweep::default(); 2], [Sweep::default(); 2]);
    (0..n)
        .map(|i| {
            let x = i as f32 / n as f32;
            let near = if x < peak { x / peak } else { 1.0 - (x - peak) / (1.0 - peak) };
            let loud = near.powf(if x < peak { 2.6 } else { 2.0 }) * edge(i, n);
            // it sounds lower once it is past
            let hz = low * (high / low).powf(near.powf(1.3)) * if x > peak { 0.85 } else { 1.0 };
            let side = ((x - peak) * 2.5).clamp(-1.0, 1.0) * 0.65;
            let both = dice.next();
            std::array::from_fn(|c| {
                let v = both * 0.6 + dice.next() * 0.55;
                let [_, band, _] = air[c].step(v, hz, 1.1);
                let [_, _, top] = hiss[c].step(v, hz * 3.0, 0.7);
                let [deeper, ..] = body[c].step(v, 90.0 + hz * 0.12, 0.8);
                let pan = if c == 0 { 1.0 - side } else { 1.0 + side };
                (band + 0.12 * top * near + deep * 2.2 * deeper) * loud * pan
            })
        })
        .collect()
}

/// Something heavy lands: a low tone that falls to `hz`, the knock of it, and a room that rings on.
fn hit(secs: f32, hz: f32, knock: f32, seed: u32) -> Vec<Frame> {
    let (n, mut dice) = (length(secs), Noise(seed * 7919));
    let (mut turn, mut burst, mut room) = (0f32, [Sweep::default(); 2], [Sweep::default(); 2]);
    (0..n)
        .map(|i| {
            let t = i as f32 / SR as f32;
            turn += (hz + hz * 3.5 * (-t / 0.028).exp()) / SR as f32;
            let tone = (TAU * turn).sin() * (-t / (secs * 0.22)).exp();
            let end = (1.0 - i as f32 / n as f32).powi(2) * (i as f32 / 24.0).min(1.0);
            std::array::from_fn(|c| {
                let v = dice.next();
                let [_, band, top] = burst[c].step(v, 1700.0, 0.6);
                let short = (band + 0.5 * top) * (-t / 0.022).exp() * knock * 1.6;
                let [deep, ..] = room[c].step(v, 900.0 * (-t / (secs * 0.3)).exp() + 120.0, 0.7);
                let rings = deep * (1.0 - (-t / 0.02).exp()) * (-t / (secs * 0.28)).exp() * 0.5;
                ((tone * 1.5 + short).tanh() + rings) * end
            })
        })
        .collect()
}

/// It gets louder, higher and quicker, and stops where something happens.
fn riser(secs: f32, seed: u32) -> Vec<Frame> {
    let (n, mut dice) = (length(secs), Noise(seed * 7919));
    let (mut air, mut dull, mut turns, mut beat) = ([Sweep::default(); 2], [Sweep::default(); 2], [0f32; 6], 0f32);
    (0..n)
        .map(|i| {
            let x = i as f32 / n as f32;
            let loud = (0.02 + 0.98 * x.powf(2.3)) * (i as f32 / 4800.0).min(1.0) * ((n - i) as f32 / 1200.0).min(1.0);
            beat += (3.0 + 15.0 * x * x) / SR as f32;
            let shiver = 1.0 - 0.35 * x * (0.5 + 0.5 * (TAU * beat).cos());
            let hz = 110.0 * 2f32.powf(2.0 * x);
            let mut tones = [0f32; 2];
            for (k, turn) in turns.iter_mut().enumerate() {
                let off = [1.0, 1.006, 0.995, 1.498, 1.504, 2.003][k];
                *turn = (*turn + hz * off / SR as f32).fract();
                // a saw without its jump, or it would fold back
                let step = hz * off / SR as f32;
                let soft = |t: f32| {
                    if t < step {
                        let t = t / step;
                        2.0 * t - t * t - 1.0
                    } else if t > 1.0 - step {
                        let t = (t - 1.0) / step;
                        t * t + 2.0 * t + 1.0
                    } else {
                        0.0
                    }
                };
                tones[k % 2] += 2.0 * *turn - 1.0 - soft(*turn);
            }
            std::array::from_fn(|c| {
                let [_, band, _] = air[c].step(dice.next(), 400.0 * 20f32.powf(x), 0.9);
                let [low, ..] = dull[c].step(tones[c] * 0.16 + tones[1 - c] * 0.05, 300.0 + 3800.0 * x * x, 0.8);
                (band * 0.9 + low) * loud * shiver
            })
        })
        .collect()
}

/// Something small is struck: a few tones that are over at once, and the touch itself.
fn click(tones: &[(f32, f32)], touch: f32, seed: u32) -> Vec<Frame> {
    let (n, mut dice, mut soft) = (length(0.09), Noise(seed * 7919), Sweep::default());
    (0..n)
        .map(|i| {
            let t = i as f32 / SR as f32;
            let ring: f32 = tones.iter().map(|(hz, long)| (TAU * hz * t).sin() * (-t / long).exp()).sum();
            let [low, ..] = soft.step(dice.next(), 5200.0, 0.7);
            [(ring + low * touch * (-t / 0.0022).exp()) * edge(i * 8, n * 8); 2]
        })
        .collect()
}

fn pop() -> Vec<Frame> {
    let (n, mut turn) = (length(0.13), 0f32);
    (0..n)
        .map(|i| {
            let t = i as f32 / SR as f32;
            turn += (260.0 + 720.0 * (t / 0.05).min(1.0).powi(2)) / SR as f32;
            let loud = (t / 0.004).min(1.0) * (-(t - 0.004).max(0.0) / 0.022).exp();
            [((TAU * turn).sin() + 0.2 * (2.0 * TAU * turn).sin()) * loud * edge(i * 8, n * 8); 2]
        })
        .collect()
}

/// The same sound again at each of these seconds, now a little louder and now softer, as fingers are.
pub fn again_and_again(s: &[Frame], at: &[f64]) -> Vec<Frame> {
    let last = at.iter().fold(0f64, |a, b| a.max(*b));
    let mut out = vec![[0f32; 2]; (last * SR as f64) as usize + s.len()];
    let mut dice = Noise(4711);
    for t in at {
        let (from, loud) = ((t * SR as f64) as usize, 0.82 + 0.18 * dice.next());
        for (o, v) in out[from..].iter_mut().zip(s) {
            *o = [0, 1].map(|c| o[c] + v[c] * loud);
        }
    }
    out
}

/// What there is to know about a sound of some seconds, None for silence.
pub fn traits(s: &[Frame]) -> Option<Traits> {
    const STEP: usize = SR as usize / 500;
    let raw: Vec<f32> = s.chunks(STEP).map(|c| (c.iter().flatten().map(|v| v * v).sum::<f32>() / c.len() as f32 / 2.0).sqrt()).collect();
    // one wave of a deep tone is no peak of its own
    let env: Vec<f32> = (0..raw.len())
        .map(|i| {
            let near = &raw[i.saturating_sub(4)..(i + 5).min(raw.len())];
            near.iter().sum::<f32>() / near.len() as f32
        })
        .collect();
    let (at, top) = env.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1)).filter(|t| t.1 > 1e-4)?;
    let secs = |i: usize| i as f64 * STEP as f64 / SR as f64;
    let begins = env[..=at].iter().rposition(|v| *v < top * 0.1).unwrap_or(0);
    let over = env[at..].iter().position(|v| *v < top * 0.1).map_or(env.len(), |i| at + i);
    let end = env.iter().rposition(|v| *v > top * 0.7).unwrap_or(at);
    let size = 1024;
    let window = s.len().div_ceil(size).clamp(1, 64);
    let flat = each(window, size, |l, i| {
        let mut m = [0f32; 512];
        let from = (i * s.len() / window) as i64;
        l.look(|k| mono(s, from + k as i64), &mut m);
        let power: Vec<f32> = m[4..400].iter().map(|v| v * v + 1e-12).collect();
        let sum = power.iter().sum::<f32>();
        // the mean of their logarithms against that of themselves is 1 for noise, whatever its colour a few bins wide
        let near = power.chunks(12).map(|c| {
            let (log, mean) = (c.iter().map(|v| v.ln()).sum::<f32>() / c.len() as f32, c.iter().sum::<f32>() / c.len() as f32);
            log.exp() / mean * mean * c.len() as f32
        });
        (near.sum::<f32>() / sum, sum)
    });
    let all = flat.iter().map(|f| f.1).sum::<f32>().max(1e-12);
    let noise = (flat.iter().map(|f| f.0 * f.1).sum::<f32>() / all / 0.56).clamp(0.0, 1.0);
    let mut gauge = Gauge::default();
    gauge.push(s);
    gauge.push(&vec![[0.0; 2]; SR as usize / 10 - s.len() % (SR as usize / 10)]);
    let c = gauge.course();
    let loud = c.momentary.iter().fold(f32::NEG_INFINITY, |a, v| a.max(*v));
    Some(Traits {
        secs: s.len() as f64 / SR as f64,
        peak: secs(at),
        end: secs(end),
        rise: secs(at - begins),
        fall: secs(over - at),
        noise,
        loud,
        top: c.total.peak,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_we_make_is_what_it_is_called() {
        for m in &MADE_SOUNDS {
            let s = m.samples();
            let t = traits(&s).unwrap();
            let mut all: Vec<(f32, Wants)> =
                [Wants::Whoosh, Wants::Hit, Wants::Riser, Wants::Click].map(|w| (w.fits("without a name", &t), w)).into();
            all.sort_by(|a, b| b.0.total_cmp(&a.0));
            println!("{:13} {t:?} {all:?}", m.name);
            assert!(all[0].1 == m.kind && all[0].0 >= FITS, "{} is a {:?}", m.name, all[0]);
            // no jump at either end, nothing cut off, nothing that only moves the speaker, and the same on both sides of the head
            assert!(s[0].iter().chain(&s[s.len() - 1]).all(|v| v.abs() < 0.02), "{} begins {:?} ends {:?}", m.name, s[0], s[s.len() - 1]);
            assert!((t.top + 6.0).abs() < 1.5, "{}", t.top);
            let mean = s.iter().flatten().sum::<f32>() / s.len() as f32 / 2.0;
            assert!(mean.abs() < 0.01, "{}: {mean}", m.name);
            let side = |c: usize| (s.iter().map(|f| f[c] * f[c]).sum::<f32>() / s.len() as f32).sqrt();
            assert!((side(0) / side(1)).ln().abs() < 0.35, "{}: {} {}", m.name, side(0), side(1));
            let gain = m.kind.gain(&t);
            assert!((-20.0..=12.0).contains(&gain), "{}: {gain} dB", m.name);
            assert_eq!(s, m.samples(), "always the same");
        }
    }

    #[test]
    fn peaks_are_where_they_were_put() {
        // noise that is loud for 20 ms around second 0.7, and a tone that grows until 1.5 s
        let burst: Vec<Frame> =
            (0..SR as usize).map(|i| if i.abs_diff(SR as usize * 7 / 10) < 480 { [0.5; 2] } else { [0.001; 2] }).collect();
        let t = traits(&burst).unwrap();
        assert!((t.peak - 0.7).abs() < 0.012 && t.rise < 0.03 && t.top > -6.5, "{t:?}");
        let grows: Vec<Frame> = (0..SR as usize * 2)
            .map(|i| {
                let x = i as f32 / SR as f32;
                [if x < 1.5 { (x / 1.5).powi(2) * (x * 2000.0).sin() * 0.5 } else { 0.0 }; 2]
            })
            .collect();
        let t = traits(&grows).unwrap();
        assert!((t.end - 1.5).abs() < 0.02 && t.noise < 0.35 && t.rise > 0.8, "{t:?}");
        assert!(traits(&[[0.0; 2]; 5000]).is_none() && traits(&[]).is_none());
        let twice = again_and_again(&burst, &[0.0, 0.5]);
        assert_eq!(twice.len(), SR as usize * 3 / 2);
    }

    /// Writes them into shots/ and says what they look like, for who has ears.
    #[test]
    #[ignore]
    fn examples_of_made_sounds() {
        for m in &MADE_SOUNDS {
            write_all(bytemuck::cast_slice(&m.samples()), 2, std::path::Path::new("shots"), m.name).unwrap();
        }
    }
}
