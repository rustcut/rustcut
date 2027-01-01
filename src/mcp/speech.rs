//! What is said on the timeline, cutting by it, and captions out of it. The same as in the transcript of the window.
use super::report::{frame, quote, short, slug};
use super::tools::{Kit, MOVED_ON, Now, read};
use super::{Call, jobs};
use crate::audio::level;
use crate::model::*;
use serde::Deserialize;
use std::collections::BTreeSet;
use std::fmt::Write;
use std::sync::atomic::Ordering::Relaxed;

/// letters in one answer
const MOST: usize = 24_000;
const UNKNOWN: &str = "Nobody has listened to this yet. Call `analyse` with what=words first";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Want {
    from: Option<f64>,
    to: Option<f64>,
    find: Option<String>,
    #[serde(default)]
    each: bool,
}

fn known(p: &Project) -> Result<Transcript, String> {
    let t = p.transcript();
    if t.words.is_empty() {
        let heard = p.media.iter().any(|m| !m.talks.is_empty());
        return Err(if heard { "No words were recognised in what lies on the timeline".into() } else { UNKNOWN.into() });
    }
    Ok(t)
}

pub fn words(kit: &Kit, c: &Call) -> Result<String, String> {
    let (a, now): (Want, _) = (read(&c.args)?, kit.desk.now()?);
    let p = &*now.p;
    let t = known(p)?;
    let secs = |f: f64| short(f / p.fps.f64());
    let (from, to) = (a.from.map_or(-1.0, |s| frame(p, s) as f64), a.to.map_or(f64::MAX, |s| frame(p, s) as f64));
    let text = |i: usize| p.word(t.words[i].word).map_or("", |w| w.text.as_str());
    let seen = |i: &usize| t.words[*i].to > from && t.words[*i].from < to;
    let mut out = format!("state {}\n", now.state);
    let mut phrases: Vec<Vec<usize>> = vec![];
    for i in (0..t.words.len()).filter(seen) {
        let ends = |last: &Vec<usize>| {
            let (a, b) = (&t.words[*last.last().unwrap_or(&0)], &t.words[i]);
            a.gone.is_some() != b.gone.is_some()
                || a.track != b.track
                || b.from - a.to > 0.6 * p.fps.f64()
                || last.len() >= 14
                || text(last[last.len() - 1]).ends_with(['.', '!', '?', '…'])
        };
        match phrases.last_mut().filter(|l| !ends(l)) {
            Some(l) => l.push(i),
            None => phrases.push(vec![i]),
        }
    }
    let find = a.find.as_deref().map(crate::lang::low);
    for l in phrases {
        let (first, last) = (l[0], l[l.len() - 1]);
        let all = l.iter().map(|i| text(*i)).collect::<Vec<_>>().join(" ");
        if find.as_ref().is_some_and(|f| !crate::lang::low(&all).contains(f.trim())) {
            continue;
        }
        if out.len() > MOST {
            _ = writeln!(out, "and more, ask with from={}", secs(t.words[first].from));
            break;
        }
        let gone = if t.words[first].gone.is_some() { " [cut]" } else { "" };
        if a.each {
            for i in l {
                let w = &t.words[i];
                _ = writeln!(out, "{i} {}-{}{gone} {}", secs(w.from), secs(w.to), quote(text(i), 60));
            }
        } else {
            _ = writeln!(out, "{first}-{last} {}-{}{gone}: {}", secs(t.words[first].from), secs(t.words[last].to), quote(&all, 1000));
        }
    }
    Ok(out)
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Cut {
    #[serde(default)]
    cut: Vec<[usize; 2]>,
    #[serde(default)]
    back: Vec<[usize; 2]>,
    #[serde(default)]
    fillers: bool,
    #[serde(default)]
    twice: bool,
    pauses: Option<f64>,
    keep: Option<f64>,
    hide_jumps: Option<bool>,
    state: Option<u64>,
}

/// decode what speaks, or nobody knows where it is quiet
fn sounds(kit: &Kit, p: &Project, t: &Transcript) {
    let clips: BTreeSet<Id> = t.words.iter().map(|w| w.clip).collect();
    for (c, m) in clips.iter().filter_map(|id| p.clip(*id)).filter_map(|c| Some((c, p.media_of(c)?))) {
        kit.bank.sound(p, m, c, true);
    }
}

pub fn cut(kit: &Kit, c: &Call) -> Result<String, String> {
    let a: Cut = read(&c.args)?;
    if a.cut.is_empty() && a.back.is_empty() && !a.fillers && !a.twice && a.pauses.is_none() && a.hide_jumps.is_none() {
        return Err("needs cut, back, fillers, twice, pauses or hide_jumps".into());
    }
    kit.desk.allow(c)?;
    // somebody may edit while the sound is decoded, then it is worked out once more
    for _ in 0..3 {
        let now = kit.desk.now()?;
        if a.state.is_some_and(|s| s != now.state) {
            return Err(MOVED_ON.into());
        }
        let t = known(&now.p)?;
        sounds(kit, &now.p, &t);
        let (next, said) = without(kit, &now, &t, &a)?;
        if *now.p == next {
            return Ok(format!("{said}Nothing is different"));
        }
        let (seen, change) = (now.state, Box::new(move |p: &mut Project| Ok((*p = next, said).1)));
        match kit.change(c, Some(seen), change) {
            Err(e) if e == MOVED_ON && a.state.is_none() => {}
            r => return r,
        }
    }
    Err("Somebody is changing the project all the time, try again later".into())
}

fn without(kit: &Kit, now: &Now, t: &Transcript, a: &Cut) -> Result<(Project, String), String> {
    let mut p = (*now.p).clone();
    let near = |c: &Clip, k: f64| level(&now.p, &kit.bank, c, k);
    let take = |all: &[[usize; 2]], gone: bool| -> Result<BTreeSet<usize>, String> {
        let mut out = BTreeSet::new();
        for [x, y] in all {
            if x > y || *y >= t.words.len() {
                return Err(format!("[{x}, {y}] are no words, they go from 0 to {}", t.words.len() - 1));
            }
            out.extend((*x..=*y).filter(|i| t.words[*i].gone.is_some() == gone));
        }
        Ok(out)
    };
    let (by_hand, back) = (take(&a.cut, false)?, take(&a.back, true)?);
    let locked = |i: &usize| now.p.tracks.get(t.words[*i].track).is_some_and(|t| t.lock);
    if by_hand.iter().chain(&back).any(locked) {
        return Err("The person has locked this track".into());
    }
    let mut said = String::new();
    let mut out = by_hand.clone();
    let of = |t: &Transcript, all: &[usize]| {
        all.iter().filter_map(|i| now.p.word(t.words[*i].word)).map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
    };
    for (on, why, name) in [(a.fillers, Why::Filler, "fillers"), (a.twice, Why::Twice, "said twice")] {
        if !on {
            continue;
        }
        let found: Vec<Find> = t.finds(&now.p).into_iter().filter(|f| f.why == why && !f.over && !f.words.iter().any(locked)).collect();
        let words: Vec<String> = found.iter().take(20).map(|f| quote(&of(t, &f.words), 60)).collect();
        _ = writeln!(said, "{name}: {} {}", found.len(), words.join(" "));
        out.extend(found.into_iter().flat_map(|f| f.words));
    }
    if a.fillers {
        let maybe: Vec<String> = t
            .finds(&now.p)
            .iter()
            .filter(|f| f.why == Why::Maybe)
            .take(20)
            .map(|f| format!("{} {}", f.words[0], quote(&of(t, &f.words), 40)))
            .collect();
        if !maybe.is_empty() {
            _ = writeln!(said, "may be fillers too, cut them by id if they mean nothing: {}", maybe.join(", "));
        }
    }
    let is = |i: usize| out.contains(&i);
    let mut cuts = t.without(&now.p, &is, a.fillers || a.twice, &near);
    if let Some(longer) = a.pauses {
        if !(0.1..=60.0).contains(&longer) {
            return Err("pauses is a number of seconds from 0.1 to 60".into());
        }
        let keep = a.keep.unwrap_or(0.25).clamp(0.05, longer);
        let all = t.pauses(&now.p, &is, longer.max(keep + 0.05), &near);
        let quiet: Vec<&Pause> = all.iter().filter(|x| x.quiet && !locked(&x.after)).collect();
        let parts: Vec<(i64, i64)> = quiet.iter().filter_map(|x| t.shorten(&now.p, x, keep, &near)).collect();
        let secs: i64 = parts.iter().map(|x| x.1 - x.0).sum();
        _ = write!(said, "pauses: {} shortened, {} s less", parts.len(), short(now.p.fps.secs(secs)));
        if quiet.len() < all.len() {
            _ = write!(said, ", {} stay because something is heard in them", all.len() - quiet.len());
        }
        said.push('\n');
        cuts.extend(parts);
    }
    let cuts = in_order(cuts);
    let others = t.others(&now.p, &cuts, &is);
    if !others.is_empty() {
        _ = writeln!(said, "somebody else speaks there too and goes along: {}", quote(&of(t, &others), 200));
    }
    if !back.is_empty() {
        p.bring_back(t, &|i| back.contains(&i));
        if !cuts.is_empty() {
            return Err("Bring words back in one call and cut in another, the places move".into());
        }
    }
    p.cut_out(&cuts);
    if let Some(on) = a.hide_jumps {
        p.hide_jumps = on;
        if !on {
            p.show_word_jumps();
        }
    }
    if p.hide_jumps {
        let old: BTreeSet<Id> = if a.hide_jumps == Some(true) { BTreeSet::new() } else { now.p.word_jumps().into_iter().collect() };
        let fresh: Vec<Id> = p.word_jumps().into_iter().filter(|id| !old.contains(id)).collect();
        let len = (MORPH_SECS * p.fps.f64()).round() as i64;
        p.morph(&fresh, &Trans::new(MORPH, len));
    }
    Ok((p, said))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Look_ {
    style: Option<String>,
    amount: Option<String>,
    spoken: Option<String>,
    color: Option<String>,
    size: Option<f32>,
}

pub fn captions(kit: &Kit, c: &Call) -> Result<String, String> {
    let a: Look_ = read(&c.args)?;
    let amount = match a.amount.as_deref().unwrap_or("lines") {
        "lines" => Amount::Lines,
        "few" => Amount::Few,
        "one" => Amount::One,
        other => return Err(format!("amount is lines, few or one, not {other:?}")),
    };
    let how = match a.spoken.as_deref() {
        None | Some("none") => None,
        Some("colour" | "color") => Some(How::Colour),
        Some("box") => Some(How::Box),
        Some("pop") => Some(How::Pop),
        Some(other) => return Err(format!("spoken is none, colour, box or pop, not {other:?}")),
    };
    let names: Vec<&str> = text_styles().iter().map(|s| s.0).collect();
    let style = a
        .style
        .as_deref()
        .map(|s| names.iter().find(|n| slug(n) == slug(s)).copied().ok_or(format!("There is no style {s:?}, but {}", names.join(", "))))
        .transpose()?;
    let color = a.color.as_deref().map(super::edit::colour).transpose()?;
    if a.size.is_some_and(|s| !(4.0..=2000.0).contains(&s)) {
        return Err("size goes from 4 to 2000".into());
    }
    let change = move |p: &mut Project| {
        let t = known(p)?;
        let ms = |f: f64| (f * 1000.0 / p.fps.f64()).round() as i64;
        let heard = t.words.iter().filter(|w| w.gone.is_none());
        let one = |w: &Told| Some(Said { start: ms(w.from), end: ms(w.to).max(ms(w.from) + 1), ..p.word(w.word)?.clone() });
        let mut words: Vec<Said> = heard.filter_map(one).collect();
        words.sort_by_key(|w| w.start);
        let cues = captions_of(&words, amount, p.w as f32 / p.h as f32);
        let mut like = p.caption_look(style, amount != Amount::Lines);
        if let Kind::Text(s) = &mut like.kind {
            s.say = how.map(|how| Say { how, color: if how == How::Box { [208, 48, 44, 255] } else { [255, 222, 60, 255] } });
            color.into_iter().for_each(|c| s.color = c);
            a.size.into_iter().for_each(|v| s.size = v);
        }
        if a.size.is_none() {
            super::shape::whole_lines(&mut like, &cues, p.w as f32 / p.h as f32);
        }
        // those from speech make room for the new ones, those of a file stay
        p.tracks.retain(|t| !(t.captions && !t.lock && t.clips.iter().any(|c| !c.said.is_empty())));
        let (first, _) = p.add_captions("Captions", cues, 0, &like);
        let n = first.and_then(|id| p.find(id)).map_or(0, |(t, _)| p.caption_rows(&p.tracks[t].name.clone()).len());
        Ok(format!("{n} captions"))
    };
    kit.change(c, None, Box::new(change)).map(|s| s.lines().take(2).collect::<Vec<_>>().join("\n") + "\nSee them with `look`")
}

/// Listen to what nobody has listened to yet. Waits for all of it.
pub(super) fn listen(kit: &Kit, now: &Now, language: Option<String>, prog: &crate::speech::Progress) -> Result<String, String> {
    use crate::speech::{self, Known, MODELS, Order, Who};
    let p = &*now.p;
    let w = &now.wishes;
    let again = language.is_some();
    let there = |v: &speech::Voice| p.media(v.0).is_some_and(|m| m.path.is_file());
    let voices: Vec<speech::Voice> = speech::unheard(p, again).into_iter().filter(there).collect();
    if voices.is_empty() {
        return Ok("All of it is known already, call `words`".into());
    }
    let (language, which) = jobs::model(language, w)?;
    let item = MODELS[which].item;
    let path = item.path().filter(|_| item.right()).ok_or(jobs::NO_MODEL)?;
    let order = Order { who: Who::Tracks([0].into()), model: path, language, card: which == 1 };
    let mut talks = speech::listen_to(p, &voices, &kit.bank, &order, prog)?;
    if prog.stop.load(Relaxed) {
        return Err("This was stopped".into());
    }
    let fix = Known::read(&w.words);
    talks.iter_mut().for_each(|t| fix.fix(std::sync::Arc::make_mut(&mut t.words)));
    let n: usize = talks.iter().map(|t| t.words.len()).sum();
    let was: Vec<_> = voices.iter().map(|v| p.media(v.0).map(|m| m.path.clone())).collect();
    kit.desk.learn(Box::new(move |p| {
        for ((v, talk), path) in voices.iter().zip(&talks).zip(&was) {
            for m in p.media.iter_mut().filter(|m| m.id == v.0 && Some(&m.path) == path.as_ref()) {
                let mut talk = talk.clone();
                m.talks.iter().filter(|t| (t.sound, t.side) == (v.1, v.2)).for_each(|old| talk.hide_like(old));
                m.talks.retain(|t| (t.sound, t.side) != (v.1, v.2));
                m.talks.push(talk);
            }
        }
    }));
    Ok(if n == 0 { "Nobody was heard speaking".into() } else { format!("{n} words, call `words` to read them") })
}
