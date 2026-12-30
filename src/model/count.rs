//! Numbers in a text that count to what is written, with the signs around them, their separators and decimal places.
use crate::model::*;
use std::ops::Range;

/// more figures than this are a card or a telephone, and no `f64` holds them
const FIGURES: usize = 15;

struct Number {
    /// with a minus in front of it
    at: Range<usize>,
    value: f64,
    /// its last sign is one of these when it has decimal places
    places: usize,
    /// what is written in front of those
    whole: String,
    point: Option<char>,
}

fn figure(c: char) -> bool {
    c.is_ascii_digit()
}
fn blank(c: char) -> bool {
    matches!(c, ' ' | '\u{a0}' | '\u{2009}' | '\u{202f}' | '\'' | '\u{2019}')
}

/// Of figures with separators between them: how many bytes from the end the decimal places take, their point included. None when it
/// is no number, like a date.
fn split(token: &str) -> Option<usize> {
    let seps: Vec<(usize, char)> = token.char_indices().filter(|(_, c)| !figure(*c)).collect();
    let groups: Vec<usize> = token.split(|c| !figure(c)).map(str::len).collect();
    let Some(&(at, last)) = seps.last() else { return Some(0) };
    let alone = seps.iter().filter(|s| s.1 == last).count() == 1;
    let thousands = seps.len() == 1 && groups[1] == 3 && groups[0] < 4 && !token.starts_with('0');
    let point = !blank(last) && alone && !thousands;
    let before = seps.len() - point as usize;
    let even = seps[..before].windows(2).all(|w| w[0].1 == w[1].1);
    // three each, in India two each up to the last
    let grouped = before == 0 || even && groups[0] < 4 && groups[before] == 3 && groups[1..before].iter().all(|n| (2..4).contains(n));
    grouped.then_some(if point { token.len() - at } else { 0 })
}

fn numbers(text: &str) -> Vec<Number> {
    let mut out = vec![];
    let mut from = 0;
    while let Some(start) = text[from..].find(figure).map(|i| from + i) {
        let run = |at: usize| text[at..].find(|c| !figure(c)).map_or(text.len(), |i| at + i);
        let first = run(start);
        let mut end = first;
        while let Some(sep) = text[end..].chars().next().filter(|c| blank(*c) || matches!(c, '.' | ',')) {
            let next = end + sep.len_utf8();
            let to = run(next);
            if to == next || blank(sep) && to - next != 3 {
                break;
            }
            end = to;
        }
        let mut places = split(&text[start..end]);
        if places.is_none() {
            (end, places) = (first, Some(0));
        }
        from = end;
        let before = text[..start].chars().next_back();
        let token = &text[start..end];
        // "Q3" and "v2" are names
        if before.is_some_and(char::is_alphabetic) || token.chars().filter(|c| figure(*c)).count() > FIGURES {
            continue;
        }
        let (whole, rest) = token.split_at(token.len() - places.unwrap_or(0));
        let plain: String = whole.chars().filter(|c| figure(*c)).chain(rest.chars().map(|c| if figure(c) { c } else { '.' })).collect();
        let minus = before.filter(|c| matches!(c, '-' | '\u{2212}'));
        // "10-20" is from one to the other
        let minus = minus.filter(|c| !text[..start - c.len_utf8()].ends_with(char::is_alphanumeric));
        out.push(Number {
            at: start - minus.map_or(0, char::len_utf8)..end,
            value: plain.parse::<f64>().unwrap_or(0.0) * if minus.is_some() { -1.0 } else { 1.0 },
            places: rest.len().saturating_sub(1),
            whole: whole.into(),
            point: rest.chars().next(),
        });
    }
    out
}

/// `v` written the way `n` is
fn like(n: &Number, v: f64) -> String {
    let plain = format!("{:.*}", n.places, v.abs());
    let (whole, places) = plain.split_once('.').unwrap_or((&plain, ""));
    let mut left: Vec<char> = whole.chars().collect();
    let sep = n.whole.chars().find(|c| !figure(*c));
    let zeros = n.whole.starts_with('0') && n.whole.len() > 1;
    let mut out: Vec<char> = vec![];
    for c in n.whole.chars().rev() {
        match (figure(c), left.is_empty()) {
            (true, false) => out.extend(left.pop()),
            (true, true) if zeros => out.push('0'),
            (false, false) => out.push(c),
            _ => {}
        }
    }
    while let Some(c) = left.pop() {
        let since = out.iter().rev().take_while(|c| figure(**c)).count();
        out.extend(sep.filter(|_| since == 3));
        out.push(c);
    }
    let less = v < 0.0 && plain.contains(|c| ('1'..='9').contains(&c));
    let sign = if less { "\u{2212}" } else { "" };
    let mut out: String = sign.chars().chain(out.into_iter().rev()).collect();
    out.extend(n.point);
    out + places
}

/// The text while its numbers are at `x` on the way from `from` to what is written, 1 is there. And where numbers stood in it, with
/// how long they are now.
pub fn count(text: &str, from: f64, x: f64) -> (String, Vec<(Range<usize>, usize)>) {
    let (mut out, mut done, mut told) = (String::new(), 0, vec![]);
    for n in numbers(text) {
        let mut now = like(&n, from + (n.value - from) * x);
        if text[n.at.clone()].starts_with('-') {
            now = now.replacen('\u{2212}', "-", 1);
        }
        out += &text[done..n.at.start];
        out += &now;
        done = n.at.end;
        told.push((n.at, now.len()));
    }
    (out + &text[done..], told)
}

/// Is there something to count?
pub fn counts(text: &str) -> bool {
    !numbers(text).is_empty()
}

/// where byte `at` of a text is after `count`
pub fn counted(at: usize, told: &[(Range<usize>, usize)]) -> usize {
    let (mut old, mut new) = (0, 0);
    for (was, now) in told.iter().take_while(|t| t.0.start < at) {
        new += was.start - old;
        if at < was.end {
            return new;
        }
        (old, new) = (was.end, new + now);
    }
    new + at - old
}

impl Clip {
    pub(super) fn count(&self, s: &mut TextStyle, t: f64, tail: i64) {
        if !counts(&s.text) {
            return;
        }
        s.steady = true;
        let Some((m, x, _)) = self.coming(MotionKind::Counter, t, tail) else { return };
        let (text, told) = count(&s.text, m.from, m.ease.at(x) as f64);
        s.text = text;
        s.parts.iter_mut().for_each(|p| p.at = counted(p.at.start, &told)..counted(p.at.end, &told));
        if let Some(l) = &mut s.lit {
            l.at = counted(l.at.start, &told)..counted(l.at.end, &told);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_keep_how_they_are_written() {
        let half = |text: &str| count(text, 0.0, 0.5).0;
        let all = [
            ("$1,250", "$625"),
            ("$12,500 a month", "$6,250 a month"),
            ("87 %", "44 %"),
            ("1\u{a0}250 ₽", "625 ₽"),
            ("3 000 250 ₽", "1 500 125 ₽"),
            ("4.8 of 5", "2.4 of 2"),
            ("3,75 €", "1,88 €"),
            ("1.234,50 €", "617,25 €"),
            ("1,00,00,000", "50,00,000"),
            ("1'000'000", "500'000"),
            ("007", "004"),
            ("0.50", "0.25"),
            ("-15 °C", "-8 °C"),
            ("\u{2212}0.4", "\u{2212}0.2"),
            ("10-20", "5-10"),
            ("100K+", "50K+"),
            ("Q3: 40", "Q3: 20"),
            ("30.12.2026", "15.6.1013"),
            ("+7 9991234567890123", "+4 9991234567890123"),
            ("no number", "no number"),
        ];
        for (text, want) in all {
            assert_eq!(half(text), want, "{text}");
            assert_eq!(count(text, 0.0, 1.0).0, text, "it ends with what is written");
        }
    }

    #[test]
    fn down_and_over_zero() {
        assert_eq!(count("0", 10.0, 0.25).0, "8");
        assert_eq!(count("1,250", 1_000_000.0, 0.0).0, "1,000,000");
        assert_eq!(count("20", 5000.0, 0.0).0, "5000");
        assert_eq!(["-20"; 3].map(|t| count(t, 20.0, 0.75).0), ["-10"; 3]);
        assert_eq!(count("15", -5.0, 0.1).0, "\u{2212}3");
        assert_eq!(count("15", -5.0, 0.24).0, "0", "there is no minus nothing");
    }

    #[test]
    fn places_go_along() {
        let text = "From 1,250 to 9 now";
        let (new, told) = count(text, 0.0, 0.004);
        assert_eq!(new, "From 5 to 0 now");
        let at = |word: &str| (counted(text.find(word).unwrap(), &told), new.find(word).unwrap_or(5));
        for word in ["From", "1,250", " to", "now"] {
            let (now, want) = at(word);
            assert_eq!(now, want, "{word}");
        }
        assert_eq!((counted(7, &told), counted(text.len(), &told)), (5, new.len()));
    }

    #[test]
    fn a_text_counts_and_ends_with_what_is_written() {
        let fps = Fps { num: 30, den: 1 };
        let style = TextStyle { text: "Over 1,000 now".into(), say: Some(Say { how: How::Colour, color: [9; 4] }), ..Default::default() };
        let mut c = Clip::new(3, Kind::Text(style.clone()), 0, 90);
        let m = Motion { len: 30, ease: Ease::Linear, from: 100.0, ..Motion::new(MotionKind::Counter, fps) };
        (c.anim_in, c.anim_out) = (vec![m.clone()], vec![m]);
        let text = |t: i64| c.style(t as f64).unwrap().text.clone();
        assert_eq!(
            [0, 14, 29, 30, 59, 60, 89].map(text),
            ["115", "535", "985", "1,000", "1,000", "985", "115"].map(|n| format!("Over {n} now"))
        );
        // the last word is said while the number before it is shorter than the one that is written
        let now = c.style(80.0).unwrap();
        assert_eq!((&now.text[now.lit.clone().unwrap().at], now.steady), ("now", true));
        // a transition out of it takes 15 frames, and it goes on that long
        assert_eq!(c.style_under(104.0, 15).unwrap().text, "Over 115 now");
        assert_eq!(c.words(), Some("Over 1,000 now"));
        // and words with a colour of their own keep it
        let Kind::Text(s) = &mut c.kind else { unreachable!() };
        s.parts = [0..4, 5..10, 11..14].map(|at| TextPart { at, own: Own { bold: Some(false), ..Default::default() } }).into();
        let now = c.style(0.0).unwrap();
        assert_eq!(now.parts.iter().map(|p| &now.text[p.at.clone()]).collect::<Vec<_>>(), ["Over", "115", "now"]);
    }

    #[test]
    fn any_text_survives() {
        let signs: Vec<char> = "0123 .,'-\u{2212}\u{a0}a₽\n٣".chars().collect();
        let mut seed = 7u64;
        for _ in 0..20000 {
            let mut text = String::new();
            for _ in 0..12 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                text.push(signs[(seed >> 33) as usize % signs.len()]);
            }
            let (new, told) = count(&text, -1234.5, 0.37);
            assert!((0..=text.len()).all(|i| counted(i, &told) <= new.len()));
            assert!(told.iter().all(|t| new.is_char_boundary(counted(t.0.start, &told)) && new.is_char_boundary(counted(t.0.end, &told))));
            count(&text, f64::MAX / 2.0, 1.4);
        }
    }
}
