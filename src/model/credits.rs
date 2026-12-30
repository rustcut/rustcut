//! Lists of who did what, as people have them, set the way credits are.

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
pub fn set_credits(text: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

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
