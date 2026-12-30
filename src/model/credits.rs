//! Lists of who did what, as people have them, set the way credits are.
use crate::model::*;

/// what somebody did, and who
fn pair(line: &str) -> Option<(&str, &str)> {
    let cut = |at: usize, long: usize| (line[..at].trim(), line[at + long..].trim());
    let tab = line.find('\t').map(|at| cut(at, 1));
    // no times and no addresses
    let colon = line.find(':').filter(|at| !line[at + 1..].starts_with(|c: char| c == '/' || c.is_ascii_digit())).map(|at| cut(at, 1));
    let dash = || [" \u{2014} ", " \u{2013} ", " - "].into_iter().find_map(|d| line.find(d).map(|at| cut(at, d.len())));
    tab.or(colon).or_else(dash).filter(|(what, _)| !what.is_empty())
}

/// "Role: Name" becomes two lines with an empty one after them, also with a tab out of a table or a dash. Everything else stays as
/// it is, so a list that is already set does not change.
pub(super) fn set_credits(text: &str) -> String {
    let mut out: Vec<&str> = vec![];
    let mut names = false;
    for line in text.lines().map(str::trim) {
        let found = pair(line);
        if (found.is_some() || names && !line.is_empty()) && out.last().is_some_and(|l| !l.is_empty()) {
            out.push("");
        }
        names = found.is_some_and(|f| !f.1.is_empty());
        match found {
            Some((what, "")) => out.push(what),
            Some((what, who)) => out.extend([what, who]),
            None => out.push(line),
        }
    }
    out.join("\n").trim_matches('\n').into()
}

impl TextStyle {
    /// Its text is a list of who did what: names stand below what they did, which is smaller and paler.
    pub fn set_as_credits(&mut self) {
        self.write(set_credits(&self.text));
        let [r, g, b, a] = self.color;
        let own = Own { size: Some(0.72), bold: Some(false), color: Some([r, g, b, (a as f32 * 0.7) as u8]), ..Default::default() };
        // one block alone is a list of names
        let begins = std::iter::once(0).filter(|_| self.text.contains("\n\n")).chain(self.text.match_indices("\n\n").map(|(i, _)| i + 2));
        let heads = begins.filter_map(|at| {
            let long = self.text[at..].find('\n')?;
            // a line alone is no head
            (!self.text[at + long + 1..].starts_with('\n')).then_some(at..at + long)
        });
        let parts = heads.take(PARTS_MOST.most).map(|at| TextPart { at, own: own.clone() }).collect();
        self.parts = parts;
        self.tidy_parts();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_somebody_did_is_smaller() {
        let mut s = TextStyle { text: "Ein Film\n\nRegie: Änne\nTon: Bo\n\n\nDanke".into(), ..Default::default() };
        s.set_as_credits();
        assert_eq!(s.text, "Ein Film\n\nRegie\nÄnne\n\nTon\nBo\n\n\nDanke");
        assert_eq!(s.parts.iter().map(|p| &s.text[p.at.clone()]).collect::<Vec<_>>(), ["Regie", "Ton"]);
        let mut s = TextStyle { text: "Ann\nBo\nCy".into(), ..Default::default() };
        s.set_as_credits();
        assert!(s.parts.is_empty());
    }

    #[test]
    fn lists_become_credits() {
        for list in [
            "Director: Ann Lee\nCamera: Bo\nSound: Cy",
            "Director\tAnn Lee\nCamera\tBo\n\nSound\tCy\n",
            "Director - Ann Lee\r\nCamera \u{2014} Bo\r\nSound \u{2013} Cy",
        ] {
            let set = set_credits(list);
            assert_eq!(set, "Director\nAnn Lee\n\nCamera\nBo\n\nSound\nCy", "{list:?}");
            assert_eq!(set_credits(&set), set, "a second time changes nothing");
        }
        // names below a heading stay together, and what is no pair stays as it is
        let list = "Cast:\nAnn-Marie Lee\nBo\nCamera: Cy\nMade in 2026";
        assert_eq!(set_credits(list), "Cast\nAnn-Marie Lee\nBo\n\nCamera\nCy\n\nMade in 2026");
        for text in ["", "Thank you\n\nhttps://rustcut.github.io\n12:30", "Regie\nAnn\n\nTon\nBo"] {
            assert_eq!(set_credits(text), text);
        }
    }
}
