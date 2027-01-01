//! Parts of a text that look different from the rest, and how they stay on their words while the text changes.
use crate::model::spoken::found_again;
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// What a part of a text has for itself, None: like the rest.
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Own {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// so many times as large as the rest
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 4]>,
}
pub static LIKE_THE_REST: Own = Own { font: None, size: None, bold: None, italic: None, color: None };

/// `at` counts in bytes. In a text the parts are in order, none over another and none empty.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TextPart {
    pub at: Range<usize>,
    pub own: Own,
}

/// how many times as large as the rest a part can be
pub const PART_SIZES: (f32, f32) = (0.1, 10.0);

fn both(a: &Range<usize>, b: &Range<usize>) -> Range<usize> {
    a.start.max(b.start)..a.end.min(b.end)
}

impl TextStyle {
    /// The text from end to end, with what each piece has for itself.
    pub fn pieces(&self) -> Vec<(Range<usize>, &Own)> {
        let (mut out, mut done) = (vec![], 0);
        for p in &self.parts {
            out.extend([(done..p.at.start, &LIKE_THE_REST), (p.at.clone(), &p.own)]);
            done = p.at.end;
        }
        out.push((done..self.text.len(), &LIKE_THE_REST));
        out.retain(|p| !p.0.is_empty());
        out
    }

    /// the part that this byte belongs to
    pub fn own_at(&self, byte: usize) -> &Own {
        let next = self.parts.partition_point(|p| p.at.end <= byte);
        self.parts.get(next).filter(|p| p.at.start <= byte).map_or(&LIKE_THE_REST, |p| &p.own)
    }

    /// What the letters of `at` have where the rest has `rest`, and whether they differ.
    pub fn in_part<T: PartialEq>(&self, at: &Range<usize>, rest: T, own: impl Fn(&Own) -> Option<T>) -> (T, bool) {
        let mine: Vec<Option<T>> = self.pieces().into_iter().filter(|p| !both(&p.0, at).is_empty()).map(|p| own(p.1)).collect();
        let is = |v: &Option<T>, other: &Option<T>| v.as_ref().unwrap_or(&rest) == other.as_ref().unwrap_or(&rest);
        let mixed = mine.iter().any(|v| !is(v, &mine[0]));
        (mine.into_iter().next().flatten().unwrap_or(rest), mixed)
    }

    /// Gives the letters of `at` something for themselves. What is the same as in the rest is forgotten, a colour is not: the
    /// one of the rest can move.
    pub fn change_part(&mut self, at: &Range<usize>, f: impl Fn(&mut Own)) {
        let mut out = vec![];
        for (all, own) in self.pieces() {
            let mine = at.start.clamp(all.start, all.end)..at.end.clamp(all.start, all.end);
            let mut new = own.clone();
            f(&mut new);
            new.font = new.font.filter(|f| *f != self.font);
            new.size = new.size.filter(|k| *k != 1.0);
            new.bold = new.bold.filter(|b| *b != self.bold);
            new.italic = new.italic.filter(|i| *i != self.italic);
            let part = |at, own: &Own| TextPart { at, own: own.clone() };
            out.extend([part(all.start..mine.start, own), part(mine.clone(), &new), part(mine.end..all.end, own)]);
        }
        self.parts = out;
        self.tidy_parts();
    }

    /// Something for the letters of `at`, or for the whole text: then no part has its own any more. `own` is told which.
    pub fn give(&mut self, at: Option<&Range<usize>>, whole: impl Fn(&mut TextStyle), own: impl Fn(&mut Own, bool)) {
        match at {
            Some(at) => self.change_part(at, |o| own(o, true)),
            None => {
                whole(self);
                self.change_part(&(0..self.text.len()), |o| own(o, false));
            }
        }
    }

    /// Puts another text in place of this one. Every part stays on its words, and new letters look like those they stand for or
    /// come after.
    pub fn write(&mut self, text: String) {
        self.write_at(text, None);
    }

    /// The same for somebody who types. `cursor` is the byte of the new text the cursor stands before: of two equal letters it
    /// tells which one is new.
    pub fn write_at(&mut self, text: String, cursor: Option<usize>) {
        if !self.parts.is_empty() {
            let mut out = vec![];
            for (new, from) in origins(&self.text, &text, cursor) {
                match from {
                    From::Same(old) => out.extend(self.parts_of(&(old..old + new.len()), new.start)),
                    From::Like(byte) => out.push(TextPart { at: new, own: self.own_at(byte).clone() }),
                    From::Between(byte) => {
                        let around = self.parts.iter().find(|p| p.at.start < byte && byte < p.at.end);
                        out.extend(around.map(|p| TextPart { at: new, own: p.own.clone() }));
                    }
                }
            }
            self.parts = out;
        }
        self.text = text;
        self.tidy_parts();
    }

    /// Back to how it was before it was cut down to `left`, also its parts when nobody has changed those that stayed.
    pub(super) fn write_back(&mut self, left: &str, was: TextStyle) {
        let mut cut = TextStyle { text: was.text.clone(), parts: was.parts.clone(), ..Default::default() };
        cut.write(left.into());
        let untouched = cut.parts == self.parts;
        self.write(was.text);
        if untouched {
            self.parts = was.parts;
            self.tidy_parts();
        }
    }

    /// The parts of these bytes, as if the bytes began at `to`.
    fn parts_of(&self, at: &Range<usize>, to: usize) -> Vec<TextPart> {
        let mine = self.parts.iter().map(|p| (both(&p.at, at), &p.own)).filter(|p| !p.0.is_empty());
        mine.map(|(r, own)| TextPart { at: r.start - at.start + to..r.end - at.start + to, own: own.clone() }).collect()
    }

    /// Only these bytes are left, without the space around them. False when that is nothing.
    pub fn keep(&mut self, at: Range<usize>) -> bool {
        let some = &self.text[at.clone()];
        let from = at.start + some.len() - some.trim_start().len();
        let at = from..from + some.trim().len();
        self.parts = self.parts_of(&at, 0);
        self.text = self.text[at].into();
        !self.text.is_empty()
    }

    /// Another text behind this one, with its parts.
    pub fn append(&mut self, between: &str, other: &TextStyle) {
        self.text += between;
        self.parts.extend(other.parts_of(&(0..other.text.len()), self.text.len()));
        self.text += &other.text;
        self.tidy_parts();
    }

    /// Looks like `new` from now on. The words stay, and so does what some of them have for themselves.
    pub fn look_like(&mut self, new: &TextStyle) {
        let (text, parts) = (std::mem::take(&mut self.text), std::mem::take(&mut self.parts));
        *self = TextStyle { text, parts, ..new.clone() };
    }

    /// the fonts it asks for by name
    pub fn fonts(&self) -> impl Iterator<Item = &str> {
        let all = [&self.font].into_iter().chain(self.parts.iter().filter_map(|p| p.own.font.as_ref()));
        all.map(|f| &f[..]).filter(|f| !f.is_empty() && *f != EMOJI)
    }

    /// Does it have something that came with several styles in one text?
    pub(super) fn is_mixed(&self) -> bool {
        !self.parts.is_empty() || self.letter_gap != 0.0 || self.line_gap != 1.0
    }

    /// Projects come from strangers: in order, on borders of letters, none over another.
    pub(super) fn tidy_parts(&mut self) {
        let text = &self.text;
        let border = |i: usize| (0..=i.min(text.len())).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0);
        self.parts.sort_by_key(|p| p.at.start);
        let mut out: Vec<TextPart> = vec![];
        for mut p in std::mem::take(&mut self.parts) {
            p.at = border(p.at.start).max(out.last().map_or(0, |o| o.at.end))..border(p.at.end);
            p.own.size = p.own.size.filter(|k| k.is_finite()).map(|k| k.clamp(PART_SIZES.0, PART_SIZES.1));
            if p.at.is_empty() || p.own == LIKE_THE_REST {
                continue;
            }
            match out.last_mut().filter(|o| o.at.end == p.at.start && o.own == p.own) {
                Some(o) => o.at.end = p.at.end,
                None => out.push(p),
            }
        }
        self.parts = out;
    }
}

/// Where some bytes of a new text come from.
enum From {
    /// they are those that began here in the old one
    Same(usize),
    /// they are new and look like the letter that was here
    Like(usize),
    /// whole words that came in here, no matter in which look the ones beside them are
    Between(usize),
}

type Origin = (Range<usize>, From);

fn origins(old: &str, new: &str, cursor: Option<usize>) -> Vec<Origin> {
    let mut out = vec![];
    if let Some(end) = cursor.and_then(|c| new.get(c..)).filter(|end| old.ends_with(end)) {
        one_change(old, 0..old.len(), new, 0..new.len(), Some(end.len()), &mut out);
        return out;
    }
    // each word with the space behind it, so nothing lies between them
    let tokens = |text: &str| -> Vec<Range<usize>> {
        let mut at: Vec<usize> = words_of(text).into_iter().map(|w| w.start).chain([text.len()]).collect();
        at[0] = 0;
        at.windows(2).map(|w| w[0]..w[1]).collect()
    };
    let (a, b) = (tokens(new), tokens(old));
    if a.is_empty() || b.is_empty() {
        one_change(old, 0..old.len(), new, 0..new.len(), None, &mut out);
        return out;
    }
    let names = |text: &str, all: &[Range<usize>]| all.iter().map(|r| bare(&text[r.clone()])).collect::<Vec<_>>();
    let (mut i, mut k) = (0, 0);
    for (x, y) in found_again(&names(new, &a), &names(old, &b)).into_iter().chain([(a.len(), b.len())]) {
        if x - i == y - k {
            (0..x - i).for_each(|n| one_change(old, b[k + n].clone(), new, a[i + n].clone(), None, &mut out));
        } else if i < x {
            let at = b.get(k).map_or(old.len(), |w| w.start);
            out.push((a[i].start..a[x - 1].end, if k < y { From::Like(at) } else { From::Between(at) }));
        }
        if x < a.len() {
            one_change(old, b[y].clone(), new, a[x].clone(), None, &mut out);
        }
        (i, k) = (x + 1, y + 1);
    }
    out
}

/// The letter that something looks like that is written at this place: the one before, at the start of a line the one behind.
fn beside(text: &str, at: usize) -> usize {
    text[..at].char_indices().next_back().filter(|c| c.1 != '\n').map_or(at, |c| c.0)
}

/// `n` of the new text stands for `o` of the old one, and something in one place of it is different. `end`: so many bytes at
/// its end are known to be the same.
fn one_change(old: &str, o: Range<usize>, new: &str, n: Range<usize>, end: Option<usize>, out: &mut Vec<Origin>) {
    let (a, b) = (&old[o.clone()], &new[n.clone()]);
    let known = end.unwrap_or(0);
    let same = a[..a.len() - known].chars().zip(b[..b.len() - known].chars()).take_while(|(x, y)| x == y);
    let front: usize = same.map(|c| c.0.len_utf8()).sum();
    let same = || a[front..].chars().rev().zip(b[front..].chars().rev()).take_while(|(x, y)| x == y);
    let back = end.unwrap_or_else(|| same().map(|c| c.0.len_utf8()).sum());
    let (gone, fresh) = (o.start + front..o.end - back, n.start + front..n.end - back);
    let like = if gone.is_empty() { beside(old, gone.start) } else { gone.start };
    out.push((n.start..fresh.start, From::Same(o.start)));
    if !fresh.is_empty() {
        out.push((fresh.clone(), From::Like(like)));
    }
    out.push((fresh.end..n.end, From::Same(gone.end)));
}

#[cfg(feature = "testing")]
pub mod tests {
    use super::*;

    const RED: [u8; 4] = [255, 0, 0, 255];

    /// "one [red] {large}"
    pub fn marked(text: &str) -> TextStyle {
        let mut s = TextStyle { text: String::new(), ..Default::default() };
        for c in text.chars() {
            let at = s.text.len();
            match c {
                '[' => s.parts.push(TextPart { at: at..at, own: Own { color: Some(RED), ..Default::default() } }),
                '{' => s.parts.push(TextPart { at: at..at, own: Own { size: Some(2.0), ..Default::default() } }),
                ']' | '}' => s.parts.last_mut().unwrap().at.end = at,
                c => s.text.push(c),
            }
        }
        s
    }
    fn shown(s: &TextStyle) -> String {
        let each = s.pieces().into_iter().map(|(at, own)| match own {
            Own { color: Some(_), size: None, .. } => format!("[{}]", &s.text[at]),
            Own { size: Some(_), color: None, .. } => format!("{{{}}}", &s.text[at]),
            own if *own == LIKE_THE_REST => s.text[at].to_string(),
            _ => format!("<{}>", &s.text[at]),
        });
        each.collect()
    }

    #[test]
    fn parts_stay_on_their_words() {
        for (was, text, now) in [
            // one place
            ("one [two] three", "one two and three", "one [two] and three"),
            ("one [two] three", "zero one two three", "zero one [two] three"),
            ("one [two] three", "one three", "one three"),
            ("one [two] three", "one tw0 three", "one [tw0] three"),
            ("one [two] three", "", ""),
            ("[two]", "two!", "[two!]"),
            ("[two] one", "Two one", "[Two] one"),
            ("[Мой] фильм", "Мои фильмы", "[Мои] фильмы"),
            // everywhere at once
            ("a cat, [a cat] and {a cat}", "a dog, a dog and a dog", "a dog, [a dog] and {a dog}"),
            ("the [quik] broun {foks}", "the quick brown fox", "the [quick] brown {fox}"),
            ("no no [no] no", "no no NO! no", "no no [NO!] no"),
            // words that are cut out
            ("so [this] is uhm the {end}", "this is the end", "[this] is the {end}"),
            ("so\n[this] is", "so this is", "so [this] is"),
            // another text with as many words, and with others
            ("Your [title]", "My film", "My [film]"),
            ("[so much text]", "so very much text", "[so very much text]"),
            ("Your [title]", "Holidays", "Holidays"),
            ("Your [title] here", "The title of my film", "The [title] of my film"),
            ("[Sale] today", "Soon: Sale today", "Soon: [Sale] today"),
            // no letters in it
            ("[!]?", "!!?", "[!!]?"),
        ] {
            let mut s = marked(was);
            s.write(text.into());
            assert_eq!((shown(&s).as_str(), s.text.as_str()), (now, text), "{was}");
        }
    }

    /// `|` is the cursor.
    #[test]
    fn typing_goes_on_in_the_look_it_is_in() {
        for (was, typed, now) in [
            ("one [two] three", "one twoo| three", "one [twoo] three"),
            ("one [two] three", "one x|two three", "one x[two] three"),
            ("[one] two", "x|one two", "[xone] two"),
            ("one\n[two]", "one\nx|two", "one\n[xtwo]"),
            // of equal letters the right one
            ("[a]aa", "aa|aa", "[aa]aa"),
            ("[a]aa", "aaa|a", "[a]aaa"),
            ("[a]aa", "|aa", "aa"),
            ("[a]aa", "a|a", "[a]a"),
            // typed or pasted over what was selected
            ("one [two] three", "one 2| three", "one [2] three"),
            ("one [two] three", "x|", "x"),
            ("[one] two", "x|", "[x]"),
        ] {
            let mut s = marked(was);
            s.write_at(typed.replace('|', ""), typed.find('|'));
            assert_eq!(shown(&s), now, "{was} and {typed}");
        }
    }

    #[test]
    fn a_part_is_changed_and_changed_back() {
        let mut s = marked("one two three");
        let (two, all) = (4..7, 0..13);
        s.change_part(&two, |o| o.color = Some(RED));
        assert_eq!(shown(&s), "one [two] three");
        s.change_part(&(0..6), |o| o.size = Some(2.0));
        assert_eq!(shown(&s), "{one }<tw>[o] three");
        let size = |at: &Range<usize>| s.in_part(at, 1.0, |o| o.size);
        assert_eq!([size(&two), size(&(0..5)), size(&(7..9)), size(&all)], [(2.0, true), (2.0, false), (1.0, false), (2.0, true)]);
        assert_eq!(s.in_part(&two, [0; 4], |o| o.color), (RED, false));
        s.change_part(&all, |o| o.size = Some(1.0));
        assert_eq!(shown(&s), "one [two] three");
        s.change_part(&two, |o| (o.bold, o.color) = (Some(TextStyle::default().bold), None));
        assert!(s.parts.is_empty(), "as bold as the rest is nothing of its own");
        s.change_part(&(3..3), |o| o.color = Some(RED));
        assert!(s.parts.is_empty());
    }

    #[test]
    fn what_a_stranger_wrote_is_put_in_order() {
        let part = |at, size| TextPart { at, own: Own { size: Some(size), ..Default::default() } };
        let mut s = TextStyle { text: "жук и 👨‍👩‍👧".into(), ..Default::default() };
        let end = s.text.len();
        s.parts = vec![
            part(3..usize::MAX, f32::INFINITY),
            part(usize::MAX..usize::MAX, 2.0),
            part(5..99, 1e30),
            part(3..6, 0.0),
            #[expect(clippy::reversed_empty_ranges)]
            part(4..1, 3.0),
            part(1..3, 3.0),
        ];
        s.tidy_parts();
        assert_eq!(s.parts, [part(0..2, 3.0), part(2..6, 0.1), part(6..end, 10.0)].map(|p| p));
        assert_eq!(s.pieces().iter().map(|p| &s.text[p.0.clone()]).collect::<String>(), s.text);
    }

    #[test]
    fn captions_are_split_and_joined_with_their_parts() {
        let mut p = Project::default();
        let like = Clip::new(0, Kind::Text(marked("a [word]")), 0, 1);
        let cue = Cue { start: 0, end: 4000, text: "no no no no".into(), said: vec![] };
        let id = p.add_captions("Captions", vec![cue], 0, &like).0.unwrap();
        let style = |p: &Project, id| if let Kind::Text(s) = &p.clip(id).unwrap().kind { s.clone() } else { panic!() };
        assert!(style(&p, id).parts.is_empty(), "the words of somebody else are not red");
        p.clip_mut(id).unwrap().kind = Kind::Text(marked("no [no] no {no}"));
        let new = p.split_caption(id, SplitAt::Letter(5)).unwrap();
        assert_eq!((shown(&style(&p, id)), shown(&style(&p, new))), ("no [no]".into(), "no {no}".into()));
        p.join_captions(&[id, new].into()).unwrap();
        assert_eq!(shown(&style(&p, id)), "no [no] no {no}");

        let look = p.look_of(id).unwrap();
        assert!(style(&look, look.look().unwrap().id).parts.is_empty());
        p.clip_mut(id).unwrap().kind = Kind::Text(marked("[mine]"));
        p.put_look(&[id].into(), &look, false);
        assert_eq!(shown(&style(&p, id)), "[mine]", "another look for all, and the word is still red");
    }

    #[test]
    fn a_word_that_was_cut_out_comes_back_as_it_was() {
        let was = marked("one [two] three");
        for (after, now) in [("one three", "one [two] three"), ("{one} three", "{one} two three")] {
            let mut s = marked(after);
            s.write_back("one three", was.clone());
            assert_eq!(shown(&s), now);
        }
    }

    #[test]
    fn only_a_project_with_parts_needs_this_version() {
        let mut p = Project::default();
        let id = p.id();
        p.place_above(Clip::new(id, Kind::Text(TextStyle::default()), 0, 30));
        let (file, text) = p.for_a_file().unwrap();
        assert!(file.version < WRITES && !text.contains("parts\":[{\"at") && !text.contains("line_gap"), "{text}");
        let mut other = p.clone();
        other.clip_mut(id).unwrap().anim(Param::LetterGap).v = 0.2;
        assert_eq!(other.for_a_file().unwrap().0.version, WRITES);
        p.clip_mut(id).unwrap().kind = Kind::Text(marked("one [two]"));
        let (file, text) = p.for_a_file().unwrap();
        assert_eq!(file.version, WRITES);
        assert_eq!(Project::read(&text, "x").unwrap().clip(id), p.clip(id));
    }
}
