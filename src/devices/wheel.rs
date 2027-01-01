//! Jog wheels of Contour Design, ShuttleXpress and ShuttlePRO: a wheel without ends inside of a ring that springs back. What their
//! five bytes mean was found out by many, among them https://github.com/nanosyzygy/ShuttlePRO.
use super::{Feed, Move};

pub const VENDOR: u16 = 0x0b33;

/// what the device says each time anything on it moves
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Report {
    /// -7 to 7
    pub ring: i8,
    /// counts the steps of the wheel, and begins again after 255
    pub jog: u8,
    pub buttons: u16,
}

impl Report {
    /// without the number of the report that Windows puts in front
    pub fn read(b: &[u8]) -> Option<Report> {
        let &[ring, jog, _, low, high, ..] = b else { return None };
        Some(Report { ring: ring as i8, jog, buttons: u16::from_le_bytes([low, high]) })
    }

    /// What has changed since the one before. Of the first one only the ring counts.
    pub(super) fn tell(self, was: Option<Report>, feed: &Feed, id: u64) {
        if was.is_none_or(|w| w.ring != self.ring) {
            feed.did(id, "wheel ring", Move::Push((self.ring as f32 / 7.0).clamp(-1.0, 1.0)));
        }
        let Some(was) = was else { return };
        let steps = self.jog.wrapping_sub(was.jog) as i8;
        if steps != 0 {
            feed.did(id, "wheel jog", Move::Turn(steps as f32));
        }
        for i in (0..16).filter(|i| (self.buttons ^ was.buttons) >> i & 1 == 1) {
            let on = self.buttons >> i & 1 == 1;
            feed.did(id, format!("wheel button {}", i + 1), if on { Move::Down } else { Move::Up });
        }
    }
}
