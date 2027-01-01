//! What a MIDI message says, the same bytes on every system.
use super::Move;

/// One whole message: which control, and what it did. None for everything that is not done by hand, like the clock, and for what
/// is no message at all.
pub fn message(m: &[u8]) -> Option<(String, Move)> {
    let (&status, rest) = m.split_first()?;
    let channel = (status & 0x0f) + 1;
    let data = |i: usize| rest.get(i).copied().filter(|b| *b < 0x80);
    match status & 0xf0 {
        0x80 => Some((format!("note {channel} {}", data(0)?), Move::Up)),
        0x90 => Some((format!("note {channel} {}", data(0)?), if data(1)? == 0 { Move::Up } else { Move::Down })),
        0xb0 => match data(0)? {
            // the numbers of parameters that other controls mean, and orders for the whole channel
            98..=101 | 120.. => None,
            n => Some((format!("cc {channel} {n}"), Move::At(data(1)? as f32 / 127.0))),
        },
        // foot switches often send these, nobody says when they are let go
        0xc0 => Some((format!("program {channel} {}", data(0)?), Move::Down)),
        0xe0 => Some((format!("bend {channel}"), Move::At((data(0)? as u16 | (data(1)? as u16) << 7) as f32 / 16383.0))),
        _ => None,
    }
}

/// Cuts a packet into its messages. A Mac puts several into one, and may leave out a status that stays the same.
pub fn packet(bytes: &[u8], mut each: impl FnMut(&[u8])) {
    let (mut status, mut at) = (0, 0);
    while let Some(&b) = bytes.get(at) {
        match b {
            // the clock and others may stand in the middle of anything
            0xf8.. => at += 1,
            0xf0..=0xf7 => {
                status = 0;
                at += 1;
            }
            0x80..=0xef => {
                status = b;
                at += 1;
            }
            _ if status == 0 => at += 1,
            _ => {
                let long = if matches!(status & 0xf0, 0xc0 | 0xd0) { 1 } else { 2 };
                let Some(data) = bytes.get(at..at + long) else { return };
                // cut off and a new one begins
                if let Some(bad) = data.iter().position(|b| *b >= 0x80) {
                    at += bad;
                    continue;
                }
                let m = [status, data[0], data.get(1).copied().unwrap_or(0)];
                each(&m[..1 + long]);
                at += long;
            }
        }
    }
}
