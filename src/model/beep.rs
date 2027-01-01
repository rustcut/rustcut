//! Words that nobody should hear. The mark lies on the words of the file, so every clip that plays them beeps there, see
//! audio/clips.rs, and whatever is done to clips needs to know nothing about it. Captions get stars instead of letters.
use super::spoken::bare;
use crate::model::*;
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::sync::Arc;

/// beeps closer than this are one, in milliseconds
const NEAR: i64 = 50;
/// Two microphones, or two models, write down the same word up to so many seconds apart.
const APART: f64 = 0.5;

// stays English
/// "x*" begins with it, "*x*" has it somewhere, all others are whole words. Mild ones are left out.
const SWEARS: &str = "*fuck* shit shits shitt* shitty shite shithead* shithole* shitshow* bullshit* horseshit dipshit* batshit \
    apeshit dogshit chickenshit bitch* cunt* asshole* arsehole* arse ass asses asshat* asswipe* dumbass* jackass* smartass* fatass* \
    dick dicks dickhead* cock cocks cocksuck* pussy pussies bastard bastards whore* whoring slut sluts slutty goddamn* piss pissed \
    pisses pissing twat twats wank wanker* wanking prick pricks bollocks nigga niggas niggaz nigger niggers fag fags faggot* retard \
    retards retarded tits titties cum cumming cumshot* jizz douche douchebag* wtf stfu";
const MAT: &str = "*пизд* пздц бля блять блят *бляд* ебт йоб* сука суки суку суке сукой сучка сучки сучку сучкой сучара сучий \
    мудак* мудац* мудил* мудозвон* залуп* манда манды манду манде мандой мандавош* гандон* гондон* пидор* пидар* педик педики педика \
    педиков шлюх* шлюш* жоп* поджоп* говн* дерьм* срать срал срала срали сраный сраная сраное сраные сраного насра* обосра* засран* \
    просрал* просрат* обосс* ссать ссал ссыт поссать нассать *дроч* задрот* хер хера херу хером херня херню херни херней херово херовый \
    нахер похер нихера дохера охере* курва курвы курву трахат* трахал* трахае* трахн* оттрах* ниггер* фак факинг";
/// Roots with what can stand before them. Anywhere in a word they would find плохую, застрахуй, хлебал and тебе.
const ROOTS: [(&str, &str); 2] = [
    ("на по ни до о а за от вы при не под недо пере про с у", "хуй хуя хую хуе хуи"),
    ("за на вы по про у до при пере недо под долбо долба мозго остое взъ въ съ сь отъ оть объ обь подъ подь разъ разь изъ надъ невъ", "еб"),
];

/// Is this a swear word? `latin`: also look for all of the English ones, "dick" is an ordinary word of German.
pub(super) fn swears(word: &str, latin: bool) -> bool {
    let is = |list: &str, w: &str| {
        list.split_whitespace().any(|x| match (x.strip_prefix('*'), x.strip_suffix('*')) {
            (Some(x), _) => w.contains(x.trim_end_matches('*')),
            (_, Some(x)) => w.starts_with(x),
            _ => w == x,
        })
    };
    let w = bare(word).replace('ё', "е");
    let root = |(before, roots): &(&str, &str)| {
        let mut rest = before.split(' ').chain([""]).filter_map(|b| w.strip_prefix(b));
        rest.any(|r| roots.split(' ').any(|x| r.starts_with(x)))
    };
    // some models write the stars themselves, the word is heard all the same
    let stars = word.split('*').filter(|p| p.contains(char::is_alphabetic)).count() > 1 || word.contains("**");
    stars || is(MAT, &w) || ROOTS.iter().any(root) || is(if latin { SWEARS } else { "*fuck*" }, &w)
}

/// Is that the word that is hidden there? Another model hears it a little earlier or longer.
fn covers(h: &(i64, i64), w: &Said) -> bool {
    let end = w.end.max(w.start + 1);
    2 * (h.1.min(end) - h.0.max(w.start)) > (h.1 - h.0).min(end - w.start)
}

impl Talk {
    fn mark(&self, w: &Said) -> Option<usize> {
        let end = self.hidden.partition_point(|h| h.0 <= w.end);
        (0..end).rev().take(8).find(|i| covers(&self.hidden[*i], w))
    }
    pub fn hides(&self, n: usize) -> bool {
        !self.hidden.is_empty() && self.words.get(n).is_some_and(|w| self.mark(w).is_some())
    }
    fn hide(&mut self, n: usize, on: bool) {
        let Some(w) = self.words.get(n).cloned() else { return };
        while let Some(i) = self.mark(&w).filter(|_| !on) {
            self.hidden.remove(i);
        }
        if on && self.mark(&w).is_none() && self.hidden.len() < WORDS_MOST.most {
            let at = self.hidden.partition_point(|h| h.0 <= w.start);
            self.hidden.insert(at, (w.start, w.end.max(w.start + 1)));
        }
    }
    /// The same sound was listened to again: what was hidden stays so. A word that was not understood this time stays too, or
    /// nobody could take its beep back.
    pub fn hide_like(&mut self, old: &Talk) {
        self.hidden = old.hidden.clone();
        let lost = old.hidden.iter().filter(|h| !self.words.iter().any(|w| covers(h, w)));
        let lost: Vec<Said> = lost.filter_map(|h| old.words.iter().find(|w| covers(h, w)).cloned()).collect();
        if !lost.is_empty() {
            let words = Arc::make_mut(&mut self.words);
            words.extend(lost);
            words.sort_by_key(|w| w.start);
        }
    }
    pub(super) fn tidy_hidden(&mut self, far: i64) {
        self.hidden.retain(|h| 0 <= h.0 && h.0 < h.1 && h.1 <= far);
        self.hidden.sort();
        self.hidden.truncate(WORDS_MOST.most);
    }
}

impl Media {
    pub fn hides(&self) -> bool {
        self.talks.iter().any(|t| !t.hidden.is_empty())
    }
    /// From when to when a sound of it is hidden, in milliseconds and in order. One side of it is heard in both of them too.
    pub fn hidden(&self, sound: u8, side: Channel) -> Vec<(i64, i64)> {
        let same = |t: &&Talk| t.sound == sound && (t.side == side || t.side == Channel::Both || side == Channel::Both);
        let all = self.talks.iter().filter(same).flat_map(|t| &t.hidden).map(|h| (h.0, h.1 + NEAR));
        in_order(all.collect()).into_iter().map(|h| (h.0, h.1 - NEAR)).collect()
    }
    /// what is hidden in the same file of another project
    pub(super) fn hide_too(&mut self, other: &Media) {
        for t in other.talks.iter().filter(|t| !t.hidden.is_empty()) {
            match self.talks.iter_mut().find(|o| (o.sound, o.side) == (t.sound, t.side)) {
                Some(o) => {
                    o.hidden.extend(&t.hidden);
                    o.hidden.sort();
                    o.hidden.dedup();
                }
                None => self.talks.push(t.clone()),
            }
        }
    }
}

impl Transcript {
    /// The swear words that are still heard, by their place.
    pub fn swears(&self, p: &Project) -> Vec<usize> {
        let mut out = vec![];
        for lane in self.lanes() {
            let said = |i: &usize| p.word(self.words[*i].word).map_or("", |w| &w.text);
            let latin = super::filler::knows_swears(&lane.iter().map(|i| bare(said(i))).collect::<Vec<_>>());
            out.extend(lane.iter().filter(|i| swears(said(i), latin) && !p.is_hidden(self.words[**i].word)));
        }
        out.sort();
        out
    }
}

/// a word without the signs around it
fn core(word: &str) -> Range<usize> {
    let letter = |c: char| c.is_alphanumeric() || c == '*';
    let end = word.char_indices().rfind(|c| letter(c.1)).map_or(0, |(i, c)| i + c.len_utf8());
    word.find(letter).unwrap_or(0)..end
}

/// "Shit!" as "S***!". The first letter stays, as people write it themselves: one can still follow, and nothing but stars looks
/// like a mistake.
pub fn starred(word: &str) -> String {
    let mut first = word.chars().filter(|c| c.is_alphanumeric()).count() > 1;
    word.chars().map(|c| if c.is_alphanumeric() && !std::mem::take(&mut first) { '*' } else { c }).collect()
}

/// is `word` what `starred` makes of `of`, whatever signs stand around them
fn stars_of(word: &str, of: &str) -> bool {
    word.contains('*') && word[core(word)].to_lowercase() == starred(&of[core(of)]).to_lowercase()
}

/// the letters of `of` in place of the stars
fn unstarred(word: &str, of: &str) -> String {
    let (at, of) = (core(word), &of[core(of)]);
    let large = word[at.clone()].starts_with(char::is_uppercase);
    let first = of.chars().next().map_or(String::new(), |c| if large { c.to_uppercase().collect() } else { c.to_string() });
    format!("{}{first}{}{}", &word[..at.start], of.chars().skip(1).collect::<String>(), &word[at.end..])
}

impl Project {
    pub fn is_hidden(&self, w: WordId) -> bool {
        self.media(w.media).and_then(|m| m.talks.get(w.talk)).is_some_and(|t| t.hides(w.n))
    }

    /// Beep over these words wherever they are heard, or take that back. The same voice in another microphone goes along.
    pub fn hide(&mut self, words: &[WordId], on: bool) {
        let mut all: BTreeSet<WordId> = words.iter().copied().collect();
        let told = self.transcript();
        let heard = || told.words.iter().filter(|w| w.gone.is_none());
        let text = |w: &Told| self.word(w.word).map_or(String::new(), |s| bare(&s.text));
        let mut said: HashMap<String, Vec<&Told>> = HashMap::new();
        heard().filter(|w| all.contains(&w.word)).for_each(|w| said.entry(text(w)).or_default().push(w));
        let near = APART * self.fps.f64();
        let echo = |w: &&Told| {
            let other = |o: &&&Told| (o.word.media, o.word.talk) != (w.word.media, w.word.talk);
            said.get(&text(w)).is_some_and(|all| all.iter().filter(other).any(|o| (o.from - w.from).abs() < near))
        };
        let more: Vec<WordId> = heard().filter(echo).map(|w| w.word).collect();
        all.extend(more);
        for w in &all {
            let talk = self.media.iter_mut().find(|m| m.id == w.media).and_then(|m| m.talks.get_mut(w.talk));
            talk.into_iter().for_each(|t| t.hide(w.n, on));
        }
        self.in_all_lines(|p| p.star(&|_, w| all.contains(&w).then_some(on), 0));
        self.settle_all_lines();
    }

    /// Everything can be heard again, for whoever has to understand it.
    pub fn hide_nothing(&mut self) {
        if self.media.iter().any(Media::hides) {
            self.media.iter_mut().flat_map(|m| &mut m.talks).for_each(|t| t.hidden.clear());
            self.settle_all_lines();
        }
    }

    /// Captions from track `first` on get stars for the words that are hidden.
    pub(super) fn star_hidden(&mut self, first: usize) {
        if self.media.iter().any(Media::hides) {
            self.star(&|p, w| p.is_hidden(w).then_some(true), first);
        }
    }

    /// `which` says for a word whether its captions get stars or their letters back.
    fn star(&mut self, which: &dyn Fn(&Project, WordId) -> Option<bool>, first: usize) {
        if !self.tracks.iter().skip(first).any(|t| t.captions && !t.clips.is_empty()) {
            return;
        }
        let told = self.transcript();
        let words = told.words.iter().filter(|w| w.gone.is_none());
        let words: Vec<(&Told, bool, String)> =
            words.filter_map(|w| Some((w, which(self, w.word)?, self.word(w.word)?.text.clone()))).collect();
        let slack = APART * self.fps.f64();
        for t in self.tracks.iter_mut().skip(first).filter(|t| t.captions) {
            // the words of each caption, and which were found already
            let mut known: HashMap<usize, Vec<(Spoken, bool)>> = HashMap::new();
            for (w, on, heard) in &words {
                let middle = (w.from + w.to) / 2.0;
                let near = t.clips.partition_point(|c| (c.end() as f64) < w.from - slack);
                let near = (near..t.clips.len()).take_while(|i| (t.clips[*i].start as f64) < w.to + slack);
                let mut all = vec![];
                for i in near {
                    let c = &t.clips[i];
                    let Some(text) = c.words() else { continue };
                    let known = known.entry(i).or_insert_with(|| c.spoken().into_iter().map(|s| (s, false)).collect());
                    for (n, (s, _)) in known.iter().enumerate().filter(|(_, s)| !s.1) {
                        let (word, raw) = (&text[s.at.clone()], c.said_at(s).map_or("", |k| &c.said[k].text));
                        let (from, to) = ((c.start + s.t) as f64, (c.start + s.t + s.len) as f64);
                        let far = (middle - (from + to) / 2.0).abs();
                        let same = bare(word) == bare(heard) || bare(raw) == bare(heard) || stars_of(word, heard);
                        // nobody heard the words of a caption that was typed, its times are guessed
                        let typed = c.said.is_empty();
                        let same = same && (far < slack || typed && (c.start..c.end()).contains(&(middle as i64)));
                        if (same || !typed && (from..to).contains(&middle)) && (*on || word.contains('*')) {
                            all.push((!same, far, i, n));
                        }
                    }
                }
                let Some((_, _, i, n)) = all.into_iter().min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))) else { continue };
                let known = known.get_mut(&i).expect("it was just looked at");
                known[n].1 = true;
                if t.clips[i].star(&known[n].0, *on, heard) {
                    known.iter_mut().zip(t.clips[i].spoken()).for_each(|(k, s)| k.0 = s);
                }
            }
        }
    }
}

impl Clip {
    /// which of the words that were heard this one is
    fn said_at(&self, s: &Spoken) -> Option<usize> {
        self.said.iter().position(|w| (w.t, w.len) == (s.t, s.len))
    }

    /// One word of a caption gets its stars, or its letters back. False when it is so already.
    fn star(&mut self, s: &Spoken, on: bool, heard: &str) -> bool {
        let mut text = self.words().unwrap_or("").to_string();
        let word = text[s.at.clone()].to_string();
        if on == word.contains('*') {
            return false;
        }
        let k = self.said_at(s);
        let new = if on {
            // as somebody corrected it, to come back like that
            if let Some(k) = k.filter(|k| bare(&self.said[*k].text) != bare(&word)) {
                let mut said = self.said.to_vec();
                said[k].text = word.clone();
                self.said = said.into();
            }
            starred(&word)
        } else {
            let raw = k.map(|k| &self.said[k].text).filter(|r| stars_of(&word, r));
            unstarred(&word, raw.map_or(heard, |r| r))
        };
        text.replace_range(s.at.clone(), &new);
        self.write(text);
        true
    }
}
