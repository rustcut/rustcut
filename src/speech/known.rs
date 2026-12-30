//! The words somebody has written into the settings, names and terms mostly, and how what was heard becomes one of them.
//! Whoever listens does not know the list: Parakeet takes no hints, so its words are compared afterwards. A word that was
//! understood well is never touched, only one that sounds alike and was in doubt.
use crate::model::{STOPS, Said, bare, ends_with};
use std::collections::HashSet;

/// A word of the engine that is right is hardly ever below the first of these, a name that it guessed nearly always is. One that is
/// not a name has to be below the second.
const NAME: u8 = 95;
const WORD: u8 = 60;

#[derive(Default)]
pub struct Known {
    names: Vec<Vec<String>>,
    /// what was heard, word by word as `bare` has it, and what to write
    pairs: Vec<(Vec<String>, String)>,
    /// every single word, as `bare` has it
    all: HashSet<String>,
}

fn small(w: &str) -> bool {
    w.chars().next().is_some_and(char::is_lowercase)
}
/// signs before the word, the word, "'s", and signs behind it
fn parts(w: &str) -> (&str, &str, &str) {
    let core = w.trim_start_matches(|c: char| !c.is_alphanumeric());
    let lead = &w[..w.len() - core.len()];
    let own = core.trim_end_matches(|c: char| !c.is_alphanumeric());
    let own = ["'s", "’s"].iter().find_map(|s| own.strip_suffix(s)).unwrap_or(own);
    (lead, own, &core[own.len()..])
}

/// Letters that people and computers take for each other
const ALIKE: [&str; 12] = ["aeiou", "bp", "dt", "gk", "vf", "sʃ", "аеиоуыэюяй", "бп", "дт", "гкх", "вф", "зсцжшч"];

/// A word as it sounds, roughly.
fn sound(w: &str) -> Vec<char> {
    let mut s = bare(w);
    for (from, to) in [
        ("chr", "kr"),
        ("sch", "ʃ"),
        ("sh", "ʃ"),
        ("ch", "ʃ"),
        ("ph", "f"),
        ("th", "t"),
        ("ck", "k"),
        ("ce", "se"),
        ("ci", "si"),
        ("cy", "si"),
        ("c", "k"),
        ("q", "k"),
        ("x", "ks"),
        ("w", "v"),
        ("z", "s"),
        ("y", "i"),
        ("тс", "ц"),
        ("дж", "ж"),
        ("щ", "ш"),
        ("ё", "е"),
        ("ь", ""),
        ("ъ", ""),
    ] {
        s = s.replace(from, to);
    }
    let plain = |c: char| match c {
        'à'..='å' => 'a',
        'è'..='ë' => 'e',
        'ì'..='ï' => 'i',
        'ò'..='ö' | 'ø' => 'o',
        'ù'..='ü' => 'u',
        c => c,
    };
    let mut out: Vec<char> = s.chars().map(plain).collect();
    out.dedup();
    out
}

/// How far two words are apart: 1 for a vowel more or a letter that sounds alike, 2 for any other.
fn apart(a: &[char], b: &[char]) -> usize {
    let vowel = |c: char| ALIKE[0].contains(c) || ALIKE[6].contains(c);
    let one = |c: char| if vowel(c) { 1 } else { 2 };
    let swap = |x: char, y: char| match () {
        _ if x == y => 0,
        _ if ALIKE.iter().any(|g| g.contains(x) && g.contains(y)) => 1,
        _ => 2,
    };
    let mut row: Vec<usize> = std::iter::once(0).chain(b.iter().scan(0, |n, c| (*n += one(*c), Some(*n)).1)).collect();
    for &x in a {
        let mut corner = row[0];
        row[0] += one(x);
        for (i, &y) in b.iter().enumerate() {
            let best = (corner + swap(x, y)).min(row[i] + one(y)).min(row[i + 1] + one(x));
            corner = std::mem::replace(&mut row[i + 1], best);
        }
    }
    row[b.len()]
}
fn alike(a: &[char], b: &[char]) -> bool {
    let most = match a.len() + b.len() {
        0..=6 => return false,
        7..=8 => 0,
        9..=13 => 1,
        14..=16 => 2,
        _ => 3,
    };
    !a.is_empty() && !b.is_empty() && apart(&a[..1], &b[..1]) < 2 && apart(a, b) <= most
}

/// The endings of Russian names, the empty one first. A name is on the list once, and people bend it.
const ENDINGS: [&str; 24] = [
    "", "а", "я", "у", "ю", "е", "ы", "и", "ой", "ей", "ом", "ем", "ым", "им", "ый", "ий", "ая", "ую", "ого", "его", "ому", "ему", "ыми",
    "ими",
];
/// `name` as it has to be written for `heard`, None when the two are not alike.
fn bent(name: &str, heard: &str) -> Option<String> {
    let low = heard.to_lowercase();
    let end = |w: &str| ENDINGS.into_iter().filter(|e| w.ends_with(e)).max_by_key(|e| e.len()).unwrap_or("");
    // Соловский and Соловского, Салават and Салавата, Салавата and Салават
    for (own, its) in [(end(name), end(&low)), ("", end(&low)), (end(name), "")] {
        let (one, other) = (&name[..name.len() - own.len()], &low[..low.len() - its.len()]);
        if own != its && alike(&sound(one), &sound(other)) {
            return Some(format!("{one}{its}"));
        }
    }
    alike(&sound(name), &sound(heard)).then(|| name.into())
}

impl Known {
    /// One on each line. "Solawski = Solovski" writes the second for the first, whenever that is heard.
    pub fn read(text: &str) -> Known {
        let mut k = Known::default();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()).take(5000) {
            let written = match line.split_once('=') {
                Some((heard, written)) => {
                    let heard: Vec<String> = heard.split_whitespace().map(bare).filter(|w| !w.is_empty()).collect();
                    if !heard.is_empty() && !written.trim().is_empty() {
                        k.pairs.push((heard, written.trim().into()));
                    }
                    written.trim()
                }
                None => line,
            };
            let words: Vec<String> = written.split_whitespace().map(|w| parts(w).1.to_string()).filter(|w| !w.is_empty()).collect();
            k.all.extend(words.iter().map(|w| bare(w)));
            if !words.is_empty() {
                k.names.push(words);
            }
        }
        k.pairs.sort_by_key(|p| std::cmp::Reverse(p.0.len()));
        k
    }

    /// Is this word on the list, however it is bent?
    pub fn has(&self, word: &str) -> bool {
        let word = bare(parts(word).1);
        self.all.contains(&word) || ENDINGS.iter().any(|e| !e.is_empty() && word.strip_suffix(e).is_some_and(|w| self.all.contains(w)))
    }

    /// Write the words of the list where they were meant.
    pub fn fix(&self, words: &mut Vec<Said>) {
        let mut i = 0;
        while i < words.len() {
            let first = i == 0 || ends_with(&words[i - 1].text, STOPS);
            let found = self.pair(&words[i..], first).or_else(|| self.name(&words[i..], first));
            let Some((n, text, sure)) = found else {
                i += 1;
                continue;
            };
            let (lead, last) = (parts(&words[i].text).0.to_string(), parts(&words[i + n - 1].text).2.to_string());
            let new: Vec<&str> = text.split_whitespace().collect();
            if new.len() == n {
                for (k, (w, new)) in words[i..i + n].iter_mut().zip(new).enumerate() {
                    let (a, z) = (if k == 0 { &lead[..] } else { "" }, if k + 1 == n { &last[..] } else { parts(&w.text).2 });
                    (w.text, w.sure) = (format!("{a}{new}{z}"), sure.unwrap_or(w.sure));
                }
                i += n;
            } else {
                let (end, least) = (words[i + n - 1].end, words[i..i + n].iter().map(|w| w.sure).min().unwrap_or(100));
                words.drain(i + 1..i + n);
                let w = &mut words[i];
                (w.text, w.end, w.sure) = (format!("{lead}{text}{last}"), end, sure.unwrap_or(least));
                i += 1;
            }
        }
    }

    /// how many words, what to write, and how sure that is, None for as sure as they were
    fn pair(&self, words: &[Said], first: bool) -> Option<(usize, String, Option<u8>)> {
        let is = |p: &&(Vec<String>, String)| words.len() >= p.0.len() && p.0.iter().zip(words).all(|(a, w)| *a == bare(parts(&w.text).1));
        let (heard, written) = self.pairs.iter().find(is)?;
        let mut text = written.clone();
        if first && small(&text) && !small(parts(&words[0].text).1) {
            let mut c = text.chars();
            text = c.next().into_iter().flat_map(char::to_uppercase).chain(c).collect();
        }
        Some((heard.len(), text, Some(100)))
    }

    fn name(&self, words: &[Said], first: bool) -> Option<(usize, String, Option<u8>)> {
        let own: Vec<&str> = words.iter().take(8).map(|w| parts(&w.text).1).collect();
        // written the same but for large letters, or in several words
        for name in &self.names {
            let whole = name.concat();
            let same = |n: &usize| own.len() >= *n && bare(&own[..*n].concat()) == bare(&whole);
            let several = if whole.chars().count() < 5 { 1 } else { 3 };
            let Some(n) = (1..=several.max(name.len())).find(same) else { continue };
            let as_heard = match () {
                _ if n != name.len() => false,
                _ if whole.chars().skip(1).any(char::is_uppercase) => own[..n] == name[..],
                // a sentence begins with a large letter, and a name can be a common word too
                _ if small(&whole) => small(own[0]) || first,
                _ => !small(own[0]) || words[0].sure >= WORD,
            };
            return (!as_heard).then(|| (n, name.join(" "), Some(100)));
        }
        let near = |name: &&Vec<String>| {
            let n = name.len();
            let doubt = |i: usize| match (small(&name[i]), small(own[i])) {
                (true, _) => words[i].sure < WORD,
                (_, common) => !common && words[i].sure < NAME,
            };
            if own.len() < n || !(0..n).any(doubt) {
                return None;
            }
            let each = (0..n).map(|i| {
                if bare(own[i]) == bare(&name[i]) {
                    return Some(name[i].clone());
                }
                bent(&name[i], own[i]).filter(|_| doubt(i))
            });
            Some((n, each.collect::<Option<Vec<_>>>()?.join(" "), None))
        };
        // the one that is closest, and of several words the longest
        let far = |f: &(usize, String, Option<u8>)| apart(&sound(&f.1), &sound(&own[..f.0].concat()));
        self.names.iter().filter_map(|n| near(&n)).min_by_key(|f| (std::cmp::Reverse(f.0), far(f)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "word/40" was in doubt, all others were understood well
    fn fixed(list: &str, text: &str) -> String {
        let word = |(i, w): (usize, &str)| {
            let (text, sure) = w.split_once('/').map_or((w, 100), |(w, s)| (w, s.parse().unwrap()));
            Said { text: text.into(), start: i as i64 * 400, end: i as i64 * 400 + 300, sure }
        };
        let mut words: Vec<Said> = text.split(' ').enumerate().map(word).collect();
        let end = words.last().unwrap().end;
        Known::read(list).fix(&mut words);
        assert!(words.windows(2).all(|w| w[0].end <= w[1].start) && words.last().unwrap().end == end);
        words.iter().map(|w| &w.text[..]).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn names_are_written_as_on_the_list() {
        for (list, heard, right) in [
            ("Solovski", "officer Solawski,/37 said", "officer Solovski, said"),
            ("Chandra Solovski", "(Shandra/44 Solawski's/37 car)", "(Chandra Solovski's car)"),
            ("Карпанедо", "в среду Карпендо/90 принимал", "в среду Карпанедо принимал"),
            ("Адденбрукс", "в госпиталь Оденбрук/46 в Кембридже", "в госпиталь Адденбрукс в Кембридже"),
            ("rustcut", "in Rust cut, and Rustcut is", "in rustcut, and rustcut is"),
            ("rustcut", "Rustcut is free. Rustcut", "Rustcut is free. Rustcut"),
            ("iPhone\nUSB", "an iphone with usb. Iphone", "an iPhone with USB. iPhone"),
            // people bend names in Russian
            ("Соловский", "видел Салавского/60 вчера и Салавскому/70", "видел Соловского вчера и Соловскому"),
            ("Салаватов", "у Солаватова/55 дома", "у Салаватова дома"),
            ("Müller", "Herr Muller/80 kommt", "Herr Müller kommt"),
        ] {
            assert_eq!(fixed(list, heard), right);
        }
    }

    #[test]
    fn what_was_understood_is_left_alone() {
        for (list, heard) in [
            ("Solovski", "officer Solawski said"),
            ("Will\nMark\nВера", "he will mark it. Вера и вера"),
            ("Marina", "the marine/90 and Martina/70 at the marina"),
            ("Bishkek", "a biscuit/50 and Basket/60"),
            ("Kate\nIan", "Late/40 or Kite/90 and"),
            ("Соколов", "около/50 Соколова и Колосов/60"),
            ("Соловский", "словацкий/55 Словакии/70 соловьи/40"),
            ("Anna", "an a/40 and Hannah/70"),
            ("into", "in to it"),
            ("", "nothing/10 at/20 all/30"),
            ("=\n = \nx =\n= y", "x/10 y/10"),
        ] {
            let plain = heard.split(' ').map(|w| w.split('/').next().unwrap()).collect::<Vec<_>>().join(" ");
            assert_eq!(fixed(list, heard), plain, "{list}");
        }
    }

    #[test]
    fn always_written_like_this() {
        let list = "Solawski = Solovski\nsalts burg=Salzburg\nкоуд = код\nnew york = New York City";
        assert_eq!(fixed(list, "Mr Solawski's \"salts burg\" show, solawski."), "Mr Solovski's \"Salzburg\" show, Solovski.");
        assert_eq!(fixed(list, "Коуд работает. Это коуд"), "Код работает. Это код");
        assert_eq!(fixed(list, "in new york today"), "in New York City today");
        assert_eq!(fixed("a = b\nb = a", "a b"), "b a", "each word once");
    }

    #[test]
    fn words_of_the_list_are_known() {
        let k = Known::read("Соловский\nшейдер\nSolawski = Solovski\nNew York");
        assert!(["Шейдер", "шейдером,", "Solovski's", "york"].iter().all(|w| k.has(w)));
        assert!(["Solawski", "шейд", "new-york", ""].iter().all(|w| !k.has(w)));
    }
}
