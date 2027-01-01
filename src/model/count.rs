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
    /// how many parts a time has, like three in 1:20:00. 0 when it is no time
    clock: usize,
}

/// A time like 1:30 or 1:20:00.5 at the beginning of this: how long it is, its parts and its seconds.
fn time(text: &str) -> Option<(usize, usize, f64)> {
    let end = text.find(|c| !figure(c) && c != ':').unwrap_or(text.len());
    let parts: Vec<&str> = text[..end].split(':').collect();
    let good = |p: &&str| p.len() == 2 && p.as_bytes()[0] < b'6';
    if !(2..4).contains(&parts.len()) || !(1..4).contains(&parts[0].len()) || !parts[1..].iter().all(good) {
        return None;
    }
    let secs = parts.iter().fold(0.0, |s, p| s * 60.0 + p.parse::<f64>().unwrap_or(0.0));
    let places = text[end..].strip_prefix(['.', ',']).map_or(0, |t| t.find(|c| !figure(c)).unwrap_or(t.len()));
    if !(1..4).contains(&places) {
        return Some((end, parts.len(), secs));
    }
    let to = end + 1 + places;
    Some((to, parts.len(), secs + text[end + 1..to].parse::<f64>().ok()? / 10f64.powi(places as i32)))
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
        let inside = text[..start].ends_with(':');
        if let Some((long, clock, value)) = time(&text[start..]).filter(|_| !inside) {
            from = start + long;
            let (whole, rest) = text[start..from].split_at(text[start..from].find(['.', ',']).unwrap_or(long));
            let places = rest.len().saturating_sub(1);
            out.push(Number { at: start..from, value, places, whole: whole.into(), point: rest.chars().next(), clock });
            continue;
        }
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
            clock: 0,
        });
    }
    out
}

/// `v` seconds written the way `n` is. A clock shows a second when it is over, one that runs `down` while it lasts.
fn clock(n: &Number, v: f64, down: bool) -> String {
    let scale = 10f64.powi(n.places as i32);
    let all = (v.abs() * scale).min(1e15);
    let all = if down != (v < 0.0) { (all - 1e-6).ceil() } else { (all + 1e-6).floor() } as u64;
    let (secs, rest) = (all / scale as u64, all % scale as u64);
    let first = n.whole.find(':').unwrap_or(1);
    let first = if n.whole.starts_with('0') { first } else { 1 };
    let mut out = if v < 0.0 && all > 0 { "\u{2212}".to_string() } else { String::new() };
    out += &if n.clock == 3 {
        format!("{:0first$}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{:0first$}:{:02}", secs / 60, secs % 60)
    };
    if let Some(point) = n.point {
        out += &format!("{point}{rest:0width$}", width = n.places);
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
        let v = from + (n.value - from) * x;
        let mut now = if n.clock > 0 { clock(&n, v, n.value < from) } else { like(&n, v) };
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

/// The seconds of the first time in a text, like 90 for 1:30. None when there is none.
pub fn time_in(text: &str) -> Option<f64> {
    numbers(text).iter().find(|n| n.clock > 0).map(|n| n.value)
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
    fn a_time_runs_like_a_clock() {
        let up = |text: &str, x: f64| count(text, 0.0, x).0;
        assert_eq!([0.0, 0.0166, 0.0167, 0.999, 1.0].map(|x| up("1:00", x)), ["0:00", "0:00", "0:01", "0:59", "1:00"]);
        let down = |x: f64| count("0:00", 90.0, x).0;
        assert_eq!([0.0, 0.01, 0.0112, 0.5, 0.999, 1.0].map(down), ["1:30", "1:30", "1:29", "0:45", "0:01", "0:00"]);
        assert_eq!(up("Left 01:00:00,0!", 0.50001), "Left 00:30:00,0!");
        assert_eq!(up("10:00.50", 0.1), "1:00.05");
        // no time of a clock, or no time at all
        assert_eq!([up("3:1", 0.0), up("1:75", 0.0), up("1:2:03", 0.0), up("12:30:45:10", 0.0)], ["0:0", "0:0", "0:0:00", "0:0:0:0"]);
        for text in ["1:30", "007:05", "1:20:00.5", "0:59."] {
            assert_eq!(up(text, 1.0), text);
        }
        assert_eq!((time_in("Back in 1:30"), time_in("130")), (Some(90.0), None));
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
        let signs: Vec<char> = "0123:.,'-\u{2212}\u{a0}a₽\n٣".chars().collect();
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
