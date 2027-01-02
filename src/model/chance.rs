//! The same chance on every computer, for noise and for picking things. Xorshift by George Marsaglia, it must not begin with 0.
pub struct Chance(pub u32);

impl Chance {
    pub fn roll(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }
    /// -1 to 1
    pub fn noise(&mut self) -> f32 {
        self.roll() as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

#[test]
fn sounds_and_songs_stay_what_they_were() {
    let mut c = Chance(0x2545_f491);
    assert_eq!([c.roll(), c.roll(), c.roll()], [0xe124b63a, 0x8b9a74ab, 0x64e1b3ac]);
}
