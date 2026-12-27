//! A number for some bytes, and bytes as text. The program for 32 bit plugins has this file too.

/// FNV-1a. What it gives stands in projects and in names of files, so it never changes.
pub fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().copied().fold(FNV, more)
}
pub(super) const FNV: u64 = 0xcbf2_9ce4_8422_2325;
pub(super) fn more(h: u64, b: u8) -> u64 {
    (h ^ b as u64).wrapping_mul(0x100_0000_01b3)
}

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// without filling up at the end: tables have six bytes for each colour, and trails 36 for each picture
pub fn to_base64(bytes: &[u8]) -> String {
    let four = |b: &[u8]| {
        let n = u32::from_be_bytes([0, b[0], b[1], b[2]]);
        [18, 12, 6, 0].map(|by| LETTERS[(n >> by) as usize & 63] as char)
    };
    bytes.chunks_exact(3).flat_map(four).collect()
}
pub fn from_base64(text: &str) -> Option<Vec<u8>> {
    let mut back = [255u8; 256];
    LETTERS.iter().zip(0..).for_each(|(c, i)| back[*c as usize] = i);
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    for c in text.as_bytes().chunks_exact(4) {
        let n = c.iter().map(|c| back[*c as usize]).try_fold(0, |n, v| (v < 64).then_some(n << 6 | v as u32))?;
        out.extend_from_slice(&n.to_be_bytes()[1..]);
    }
    Some(out)
}
