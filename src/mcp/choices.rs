//! What there is to put on clips, with the names and ranges the other tools take.
use super::report::{short, slug};
use super::tools::read;
use crate::lang::fits;
use crate::model::*;
use serde::Deserialize;

pub const KINDS: [&str; 7] = ["ready_edit", "effect", "look", "transition", "animation", "text_style", "sound"];
/// so many are described with their values, of more only the names
const FEW: usize = 8;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Want {
    kind: String,
    #[serde(default)]
    find: String,
}

/// what one can set a value to
pub(super) fn range(v: &Value) -> String {
    let n = |x: f32| short((x * v.show) as f64);
    let what = match v.kind {
        ValueKind::Number | ValueKind::Angle => format!("{} to {}{}, usually {}", n(v.min), n(v.max), v.unit, n(v.default[0])),
        ValueKind::Colour => "#rrggbb".into(),
        ValueKind::Point => "[x, y] in percent from the middle".into(),
        ValueKind::Switch => format!("true or false, usually {}", v.default[0] > 0.5),
        ValueKind::Choice(all) => format!("one of {}", all.iter().map(|a| slug(a)).collect::<Vec<_>>().join("|")),
        ValueKind::Path | ValueKind::Tint | ValueKind::Curve => return String::new(),
    };
    format!("  {}: {what}\n", v.key)
}

pub(super) fn motions(when: When) -> Vec<MotionKind> {
    if when == When::Loop { MotionKind::LOOP.to_vec() } else { MotionKind::IN.to_vec() }
}

/// `all`: name, what people call it, and its values
fn tell(all: Vec<(String, Vec<&str>, String)>, find: &str) -> String {
    let found: Vec<_> = all.iter().filter(|(key, words, _)| fits(find, &[&[key.as_str()], &words[..]].concat())).collect();
    // one word of several is better than nothing
    let found: Vec<_> = match found.is_empty() {
        false => found,
        true => {
            all.iter().filter(|(key, words, _)| find.split_whitespace().any(|w| fits(w, &[&[key.as_str()], &words[..]].concat()))).collect()
        }
    };
    if found.is_empty() {
        let names: Vec<_> = all.iter().map(|a| a.0.as_str()).collect();
        return format!("Nothing is called so. There is: {}", names.join(", "));
    }
    if find.is_empty() || found.len() > FEW {
        return found.iter().map(|a| a.0.as_str()).collect::<Vec<_>>().join(", ")
            + "\nAsk with find for what one of them does and its values";
    }
    found.iter().map(|(key, words, values)| format!("{key}: {}\n{values}", words[1..].join(", "))).collect()
}

pub fn choices(args: &serde_json::Value) -> Result<String, String> {
    let w: Want = read(args)?;
    let values = |k: &EffectKind| k.values().map(range).collect::<String>();
    let all: Vec<(String, Vec<&str>, String)> = match w.kind.as_str() {
        "ready_edit" => {
            let about =
                |e: &Edit| if e.counts() { "  strength 10 to 200 %, every 1, 2, 4 or 8 beats\n" } else { "  strength 10 to 200 %\n" };
            Edit::ALL.iter().map(|e| (e.key.into(), vec![e.name, e.search], about(e).into())).collect()
        }
        "effect" => EffectKind::all()
            .filter(|k| k.key != BACKDROP || !w.find.is_empty())
            .map(|k| (k.key.into(), vec![k.name, k.group, k.search], values(k)))
            .collect(),
        "look" => Look::ALL.iter().map(|l| (l.key.into(), vec![l.name, l.group, l.search], "  strength 0 to 100 %\n".into())).collect(),
        "transition" => TransKind::all()
            .filter(|t| !t.picture)
            .map(|t| (t.look.key.into(), vec![t.look.name, t.look.search], values(&t.look)))
            .collect(),
        "animation" => {
            let of = |k: &MotionKind, when: &'static str| {
                let i = k.info();
                let letters = if i.letters { " only for texts, letter by letter" } else { "" };
                (slug(i.name), vec![i.name, when], format!("  usually {} s{letters}\n", short(i.secs)))
            };
            let come = MotionKind::IN.iter().map(|k| of(k, "for when=in and when=out"));
            come.chain(MotionKind::LOOP.iter().map(|k| of(k, "for when=loop"))).collect()
        }
        "text_style" => text_styles()
            .into_iter()
            .map(|s| (s.0.to_string(), vec![s.0, "text title caption"], format!("  size {}\n", short(s.1.size as f64))))
            .collect(),
        "sound" => {
            let fx = Fx::all()
                .into_iter()
                .filter(|f| !matches!(f, Fx::Plugin(_)))
                .map(|f| (slug(f.name()), vec![f.name(), f.hint()], String::new()));
            fx.chain(voices().map(|v| (slug(v), vec![v, "voice preset"], String::new()))).collect()
        }
        other => return Err(format!("There is no kind {other:?}, but: {}", KINDS.join(", "))),
    };
    Ok(tell(all, w.find.trim()))
}
