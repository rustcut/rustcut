use super::net::*;
use std::time::Instant;

/// THINGS=folder cargo test --release same_as_its_authors -- --ignored --nocapture
/// The folder has `edgetam.pt` and what the network of its authors made of some pictures, see tools/things.py.
#[test]
#[ignore]
fn same_as_its_authors() {
    let d = std::path::PathBuf::from(std::env::var("THINGS").unwrap());
    let numbers = |name: String| -> Vec<f32> {
        std::fs::read(d.join(name)).unwrap().as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
    };
    let start = Instant::now();
    let threads = std::env::var("THREADS").map_or(4, |t| t.parse().unwrap());
    let net = Net::new(&std::fs::read(d.join("edgetam.pt")).unwrap(), threads).unwrap();
    println!("read in {:.2?}", start.elapsed());
    let mut memory = None;
    for i in 0.. {
        let Ok(rgb) = std::fs::read(d.join(format!("{i}.rgb"))) else { break };
        let start = Instant::now();
        let sight = net.see(&rgb);
        let seen = start.elapsed();
        let start = Instant::now();
        let found = match &mut memory {
            None => net.click(&sight, &[([0.476, 0.6], true)]),
            Some(m) => net.follow(&sight, m),
        };
        let decided = start.elapsed();
        if memory.is_none() {
            memory = Some(net.remember(&sight, &found));
        }
        let right = numbers(format!("{i}.mask"));
        let off = found.mask.iter().zip(&right).map(|(a, b)| (a - b).abs()).sum::<f32>() / right.len() as f32;
        let (both, any) = found
            .mask
            .iter()
            .zip(&right)
            .fold((0, 0), |(b, a), (x, y)| (b + (*x > 0.0 && *y > 0.0) as u32, a + (*x > 0.0 || *y > 0.0) as u32));
        println!(
            "{i}: seen in {seen:.2?}, decided in {decided:.2?}, there {:.2}, off by {off:.4}, overlap {:.4}",
            found.there,
            both as f32 / any as f32
        );
        assert!(both as f32 > 0.98 * any as f32);
    }
}
