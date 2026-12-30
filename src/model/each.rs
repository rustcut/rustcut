//! What letter animations move as one: letters, words or lines.
use super::words_of;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Each {
    #[default]
    Letter,
    Word,
    Line,
}

/// which one of how many something is, and the box l t r b around all that moves with it
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Unit {
    pub nth: usize,
    pub of: usize,
    pub area: [f32; 4],
    /// how far it is turned on its line, clockwise
    pub lies: f32,
}

impl Each {
    pub const ALL: [(Each, &'static str); 3] = [(Each::Letter, "Letters"), (Each::Word, "Words"), (Each::Line, "Lines")];

    pub(super) fn is_letter(&self) -> bool {
        *self == Each::Letter
    }

    /// For every sign of a text but the ends of its lines: which unit it is in, and of how many.
    pub(super) fn of(self, text: &str) -> Vec<(usize, usize)> {
        let starts = word_starts(text);
        let signs = text.char_indices().filter(|(_, c)| *c != '\n');
        let all: Vec<usize> = match self {
            Each::Letter => (0..signs.count()).collect(),
            Each::Word => signs.map(|(i, _)| word_at(&starts, i)).collect(),
            Each::Line => text.split('\n').filter(|l| !l.is_empty()).enumerate().flat_map(|(i, l)| l.chars().map(move |_| i)).collect(),
        };
        let n = all.last().map_or(1, |i| i + 1);
        all.into_iter().map(|i| (i, n)).collect()
    }
}

/// where the words of a text begin
pub fn word_starts(text: &str) -> Vec<usize> {
    words_of(text).into_iter().map(|r| r.start).collect()
}
/// the word a byte belongs to, what follows a word is a part of it
pub fn word_at(starts: &[usize], byte: usize) -> usize {
    starts.partition_point(|s| *s <= byte).saturating_sub(1)
}
