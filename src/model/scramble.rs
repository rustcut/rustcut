//! Letters that show another sign until it is their turn. Which one only depends on the clip and the moment.
use super::animation::random;
use crate::model::*;
use std::borrow::Cow;

/// how many signs a letter shows in a second
const PACE: f32 = 9.0;

/// Which letters of a text are another sign right now: by the byte they stand at, with a number the sign is picked by.
#[derive(Clone, PartialEq, Debug)]
pub struct Scrambled(Vec<(usize, u32)>);

impl Scrambled {
    pub fn at(&self, byte: usize) -> Option<u32> {
        self.0.binary_search_by_key(&byte, |m| m.0).ok().map(|i| self.0[i].1)
    }
}

/// A letter has come when the way is at `x`. `at` is its place in the text, from 0 to 1.
pub(super) fn here(x: f32, at: f32) -> bool {
    x * 2.0 > at
}
/// and it is itself
fn settled(x: f32, at: f32) -> bool {
    x >= 0.35 + 0.65 * at
}

/// What can stand in the place of a sign: letters of the same alphabet and size, figures for figures, nothing for all others.
pub fn signs_like(c: char) -> Vec<char> {
    let all = |from: char, to: char| (from..=to).collect();
    match c {
        '0'..='9' => all('0', '9'),
        _ if !c.is_alphabetic() => vec![],
        '\0'..='\u{24f}' => {
            if c.is_uppercase() {
                all('A', 'Z')
            } else {
                all('a', 'z')
            }
        }
        '\u{400}'..='\u{52f}' => {
            if c.is_uppercase() {
                all('А', 'Я')
            } else {
                all('а', 'я')
            }
        }
        _ => {
            let from = c as u32 & !63;
            let same = |x: &char| x.is_alphabetic() && x.is_uppercase() == c.is_uppercase();
            (from..from + 64).filter_map(char::from_u32).filter(same).collect()
        }
    }
}

impl Clip {
    /// The style of a text at frame `t`, with the letters that are mixed up then.
    pub fn scrambled<'a>(&self, s: &'a TextStyle, t: f64, tail: i64, fps: Fps) -> Cow<'a, TextStyle> {
        let Some((m, x, seed)) = self.coming(MotionKind::Scramble, t, tail) else { return Cow::Borrowed(s) };
        let time = fps.secs(m.len) as f32 * x * PACE;
        let x = m.ease.at(x);
        let units = m.each.of(&s.text);
        let signs = s.text.char_indices().filter(|(_, c)| *c != '\n').zip(units);
        let signs = signs.enumerate().filter(|(_, ((_, c), (i, n)))| !settled(x, *i as f32 / *n as f32) && !signs_like(*c).is_empty());
        let one = |(k, ((byte, _), _)): (usize, ((usize, char), _))| {
            // each one changes at its own moment, so the text as a whole never flickers
            let turn = (time + random(seed, k as i64)) as i64;
            (byte, (random(seed ^ (k as u64 + 1) << 20, turn) * (1 << 24) as f32) as u32)
        };
        let mixed = Scrambled(signs.map(one).collect());
        if mixed.0.is_empty() { Cow::Borrowed(s) } else { Cow::Owned(TextStyle { scrambled: Some(mixed), ..s.clone() }) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FPS: Fps = Fps { num: 30, den: 1 };

    fn clip(text: &str, each: Each) -> Clip {
        let mut c = Clip::new(9, Kind::Text(TextStyle { text: text.into(), ..Default::default() }), 0, 200);
        (c.anim_in, c.anim_out) = (vec![Motion { len: 40, each, ..Motion::new(MotionKind::Scramble, FPS) }; 1], vec![]);
        c.anim_out = c.anim_in.clone();
        c
    }
    fn at(c: &Clip, t: i64) -> Vec<(usize, u32)> {
        c.scrambled(&c.style(0.0).unwrap(), t as f64, 0, FPS).scrambled.clone().map_or(vec![], |m| m.0)
    }

    #[test]
    fn it_settles_from_left_to_right() {
        let c = clip("Hello, wörld", Each::Letter);
        let left: Vec<Vec<usize>> = (0..41).map(|t| at(&c, t).into_iter().map(|m| m.0).collect()).collect();
        // neither the comma nor the space, and the last one stands behind a letter of two bytes
        assert_eq!(left[0], [0, 1, 2, 3, 4, 7, 8, 10, 11, 12]);
        assert!(left.windows(2).all(|w| w[0].ends_with(&w[1])), "whoever is there stays, the first ones first");
        assert!(left[13].len() == 10 && left[14].len() == 9 && left[39].is_empty() && left[40].is_empty(), "{left:?}");
        assert!((0..200).all(|t| at(&c, t) == at(&c.clone(), 199 - t)), "it leaves as it came, always the same");
        assert_ne!(at(&c, 3), at(&Clip { id: 10, ..c.clone() }, 3), "two texts are not mixed alike");
    }

    #[test]
    fn a_sign_stays_long_enough() {
        let c = clip("One long line of text", Each::Letter);
        let mut most = 0;
        for t in 0..12 {
            let (a, b) = (at(&c, t), at(&c, t + 1));
            most = most.max(a.iter().zip(&b).filter(|(a, b)| a.1 != b.1).count());
        }
        assert!((1..=11).contains(&most), "{most} of 17 letters change at once");
        let first: Vec<u32> = (0..13).map(|t| at(&c, t)[0].1).collect();
        assert!((3..=5).contains(&first.chunk_by(|a, b| a == b).count()), "{first:?}");
    }

    #[test]
    fn words_settle_as_one() {
        let c = clip("One two\nthree", Each::Word);
        let counts: Vec<usize> = (0..41).map(|t| at(&c, t).len()).collect();
        let steps: Vec<usize> = counts.chunk_by(|a, b| a == b).map(|c| c[0]).collect();
        assert_eq!(steps, [11, 8, 5, 0]);
        let c = clip("One two\nthree", Each::Line);
        let counts: Vec<usize> = (0..41).map(|t| at(&c, t).len()).collect();
        assert_eq!(counts.chunk_by(|a, b| a == b).map(|c| c[0]).collect::<Vec<_>>(), [11, 5, 0]);
    }

    #[test]
    fn signs_are_of_the_same_kind() {
        let all = |c: char| signs_like(c).into_iter().collect::<String>();
        assert_eq!(all('7'), "0123456789");
        assert_eq!((all('É').len(), all('q').len()), (26, 26));
        assert_eq!(all('ж'), "абвгдежзийклмнопрстуфхцчшщъыьэюя");
        assert!(all('Ё').chars().eq('А'..='Я'));
        assert!(all('λ').contains('θ') && !all('λ').contains('Ω'));
        assert!(all('か').contains('さ') && all('漢').chars().count() == 64);
        assert!([' ', '!', '\u{1f600}', '₽', ','].into_iter().all(|c| signs_like(c).is_empty()));
    }
}
