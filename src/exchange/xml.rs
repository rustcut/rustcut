//! Writes XML. Names and texts can come from strangers, so everything that is no tag goes through `plain`.
use std::fmt::{Display, Write};

pub struct Xml {
    pub out: String,
    deep: usize,
}

/// Without signs that have a meaning in XML, or that it may not have at all.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\n' => out += "&#10;",
            '\t' => out += "&#9;",
            '\0'..='\x1f' | '\u{fffe}' | '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

impl Xml {
    /// a whole file of this kind
    pub fn file(kind: &str) -> Xml {
        Xml { out: format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE {kind}>\n"), deep: 0 }
    }
    /// a part that is put into another one later, so many steps in
    pub fn part(deep: usize) -> Xml {
        Xml { out: String::new(), deep }
    }
    fn begin(&mut self, tag: &str, with: &[(&str, String)]) {
        let _ = write!(self.out, "{:1$}<{tag}", "", self.deep * 2);
        for (name, v) in with {
            let _ = write!(self.out, " {name}=\"{}\"", plain(v));
        }
    }
    /// a tag with others in it
    pub fn node(&mut self, tag: &str, with: &[(&str, String)], inside: impl FnOnce(&mut Xml)) {
        self.begin(tag, with);
        self.out += ">\n";
        let empty = self.out.len();
        self.deep += 1;
        inside(self);
        self.deep -= 1;
        if self.out.len() == empty {
            self.out.truncate(empty - 2);
            self.out += "/>\n";
        } else {
            let _ = writeln!(self.out, "{:1$}</{tag}>", "", self.deep * 2);
        }
    }
    pub fn empty(&mut self, tag: &str, with: &[(&str, String)]) {
        self.node(tag, with, |_| {});
    }
    pub fn leaf(&mut self, tag: &str, text: impl Display) {
        self.text(tag, &[], text);
    }
    pub fn text(&mut self, tag: &str, with: &[(&str, String)], text: impl Display) {
        self.begin(tag, with);
        let _ = writeln!(self.out, ">{}</{tag}>", plain(&text.to_string()));
    }
}
