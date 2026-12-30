//! What one would cut out of speech anyway: sounds of thinking, words that only fill, and sentences that were begun anew.
//! Nothing is cut here, it is only found.
use super::spoken::bare;
use crate::model::*;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Why {
    /// "um", it means nothing
    Filler,
    /// "like", which can mean something. Nobody but the speaker knows
    Maybe,
    /// said again right after it, the last time counts
    Twice,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Find {
    pub why: Why,
    /// places in the transcript, in the order they are said
    pub words: Vec<usize>,
    /// somebody else speaks at the same time
    pub over: bool,
}

struct Tongue {
    /// the commonest words tell the language
    common: &'static str,
    filler: &'static str,
    /// several words with "_" between them
    maybe: &'static str,
}

// stays English
const TONGUES: [Tongue; 9] = [
    Tongue {
        common: "the and is of to that it you we this was in for have are",
        filler: "um umm ummm uh uhh uhm er err erm hmm hm mm mmm",
        maybe: "like well basically actually literally okay you_know i_mean sort_of kind_of",
    },
    Tongue {
        common: "и в не на что я это с он как мы но то а у все есть",
        filler: "э ээ эээ ээээ эм эмм эммм мм ммм гм хм ааа",
        maybe: "ну вот типа короче значит как_бы это_самое так_сказать в_общем как_говорится собственно слушай",
    },
    Tongue {
        common: "і в не на що я це з він як ми але та у є від",
        filler: "е ее еее ем емм мм ммм гм хм",
        maybe: "ну от типу коротше значить як_би так_би_мовити власне",
    },
    Tongue {
        common: "der die das und ist nicht ich ein es wir zu mit auf den",
        filler: "äh ähh ähm ähmm öh öhm hm hmm mm",
        maybe: "halt also quasi sozusagen eben naja irgendwie genau",
    },
    Tongue {
        common: "le la les et est pas je que un une des vous nous pour",
        filler: "euh euhh heu hum hm hmm mm",
        maybe: "ben bah genre voilà quoi enfin du_coup en_fait tu_vois",
    },
    Tongue {
        common: "el los las es que y no por una lo con para se de",
        filler: "eh ehh ehm em mm mmm hm",
        maybe: "este pues bueno tipo digamos o_sea es_decir",
    },
    Tongue {
        common: "o os as e não que uma é com para se de eu",
        filler: "hum hã ahn éé hm hmm mm",
        maybe: "tipo né então assim bom quer_dizer sei_lá",
    },
    Tongue {
        common: "il che di la non è e un una per sono con si le",
        filler: "ehm eh uhm mm mmm hm",
        maybe: "cioè allora tipo insomma praticamente diciamo ecco",
    },
    Tongue {
        common: "i w nie na to się jest że z do jak ale co tak",
        filler: "yyy yy eee ee ym ymm hm hmm mm",
        maybe: "no znaczy jakby wiesz po_prostu tak_jakby w_sensie",
    },
];

/// the shortest and the longest that counts as said again, in words
const AGAIN: std::ops::RangeInclusive<usize> = 3..=50;

fn tongue(words: &[String]) -> &'static Tongue {
    let mut count: HashMap<&str, usize> = HashMap::new();
    words.iter().for_each(|w| *count.entry(w).or_default() += 1);
    let hits = |t: &Tongue| t.common.split(' ').filter_map(|w| count.get(w)).sum::<usize>();
    TONGUES.iter().rev().max_by_key(|t| hits(t)).expect("there are some")
}

/// English swear words can be ordinary ones in other languages with the same letters.
pub(super) fn knows_swears(words: &[String]) -> bool {
    let t = tongue(words);
    TONGUES[..3].iter().any(|x| x.common == t.common)
}

/// How many words of `a` come in `b` too, in the same order, and how many of `b` it takes for that.
fn alike(a: &[String], b: &[String]) -> (usize, usize) {
    let mut row = vec![0; b.len() + 1];
    for x in a {
        let mut corner = 0;
        for (k, y) in b.iter().enumerate() {
            let up = std::mem::replace(&mut row[k + 1], 0);
            row[k + 1] = if x == y { corner + 1 } else { up.max(row[k]) };
            corner = up;
        }
    }
    let most = row[b.len()];
    (most, row.iter().position(|n| *n == most).unwrap_or(0))
}

/// How many words before place `i` are said again from there on, and in how many. Both times begin with the same two words.
fn again(all: &[String], i: usize) -> Option<(usize, usize)> {
    let begins = |n: usize| all[i - n] == all[i] && all[i - n + 1] == all[i + 1];
    let same = |n: usize| {
        let (a, b) = (&all[i - n..i], &all[i..(i + n + n / 4).min(all.len())]);
        // three short words can be anything
        if !a.iter().zip(b).any(|(a, b)| a.chars().count() > 3 && a == b) {
            return None;
        }
        let (both, long) = alike(a, b);
        // the first time may have broken off
        (both * 4 >= n * 3).then_some((n, long))
    };
    AGAIN.filter(|n| *n <= i && i + 1 < all.len() && begins(*n)).filter_map(same).last()
}

impl Transcript {
    /// In the order they are said. No word is in two of them.
    pub fn finds(&self, p: &Project) -> Vec<Find> {
        let mut out = vec![];
        for lane in self.lanes() {
            let text: Vec<String> = lane.iter().map(|i| p.word(self.words[*i].word).map_or(String::new(), |w| bare(&w.text))).collect();
            let t = tongue(&text);
            let is = |list: &str, w: &str| list.split(' ').any(|x| x == w);
            let filler: Vec<bool> = text.iter().map(|w| is(t.filler, w)).collect();
            // a sentence is the same with another "um" in it
            let (real, plain): (Vec<usize>, Vec<String>) = (0..text.len()).filter(|i| !filler[*i]).map(|i| (i, text[i].clone())).unzip();
            let mut taken = vec![false; text.len()];
            let mut add = |why, r: std::ops::Range<usize>| {
                let words: Vec<usize> = r.clone().filter(|i| !taken[*i]).map(|i| lane[i]).collect();
                taken[r].fill(true);
                if !words.is_empty() {
                    out.push(Find { why, words, over: false });
                }
            };
            let mut i = 0;
            while i < plain.len() {
                let (n, long) = again(&plain, i).unwrap_or((0, 1));
                if n > 0 {
                    add(Why::Twice, real[i - n]..real[i]);
                }
                i += long;
            }
            for i in (0..text.len()).filter(|i| filler[*i]) {
                add(Why::Filler, i..i + 1);
            }
            for i in 0..text.len() {
                let fits = |m: &str| m.split('_').enumerate().all(|(k, w)| text.get(i + k).is_some_and(|x| x == w));
                let long = t.maybe.split(' ').filter(|m| fits(m)).map(|m| m.split('_').count()).max();
                long.into_iter().for_each(|n| add(Why::Maybe, i..i + n));
            }
        }
        let lanes = self.lanes();
        for f in &mut out {
            let (a, b) = (&self.words[f.words[0]], &self.words[f.words[f.words.len() - 1]]);
            let near = 0.05 * p.fps.f64();
            f.over = lanes.iter().enumerate().filter(|(t, _)| *t != a.track).any(|(_, l)| {
                let first = l.partition_point(|i| self.words[*i].from < b.to - near);
                l[..first].iter().rev().take(50).any(|i| self.words[*i].to > a.from + near)
            });
        }
        out.sort_by(|a, b| self.words[a.words[0]].from.total_cmp(&self.words[b.words[0]].from));
        out
    }
}
