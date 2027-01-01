//! Timelines and their shape: a 9:16 version beside the 16:9 one, that fills its picture and has its texts in it.
use super::Call;
use super::edit::{filling, fit_text};
use super::report::project;
use super::tools::{Kit, read};
use crate::model::*;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Line_ {
    #[serde(rename = "do")]
    what: String,
    shape: Option<String>,
    fill: Option<bool>,
    name: Option<String>,
    id: Option<Id>,
}

pub fn timeline(kit: &Kit, c: &Call) -> Result<String, String> {
    let a: Line_ = read(&c.args)?;
    kit.change(c, None, Box::new(move |p| line(p, &a).map(|_| String::new())))?;
    project(&kit.desk.now()?, &json!({}))
}

fn line(p: &mut Project, a: &Line_) -> Result<(), String> {
    let size = a.shape.as_deref().map(|s| {
        let two = s.split_once([':', 'x']).and_then(|(a, b)| Some((a.trim().parse::<u32>().ok()?, b.trim().parse::<u32>().ok()?)));
        two.filter(|(a, b)| (1..=7680).contains(a) && (1..=7680).contains(b)).ok_or(format!("{s:?} is no shape, write 9:16"))
    });
    let size = size.transpose()?;
    match a.what.as_str() {
        "open" => {
            let id =
                a.id.filter(|id| p.media(*id).is_some_and(|m| m.is_line())).ok_or("needs the id of a timeline, `project` lists them")?;
            p.open_line(id);
            return Ok(());
        }
        "shape" if size.is_none() => return Err("needs a shape such as 9:16".into()),
        "shape" => {}
        "new" | "copy" => {
            p.name_the_open_one();
            let id = if a.what == "new" { p.new_line() } else { p.copy_line(p.open).ok_or("This timeline can not be copied")? };
            if let (Some(n), Some(m)) = (&a.name, p.media.iter_mut().find(|m| m.id == id)) {
                m.name = n.chars().filter(|c| !c.is_control()).take(80).collect();
            }
            p.open_line(id);
        }
        other => return Err(format!("do is copy, new, open or shape, not {other:?}")),
    }
    if let Some((w, h)) = size {
        shape(p, reshape(p.w, p.h, w, h), a.fill.unwrap_or(true));
    }
    Ok(())
}

/// Another size of the canvas. Clips that covered all of it do so again, or are seen whole.
fn shape(p: &mut Project, size: (u32, u32), fill: bool) {
    let covers = |p: &Project, c: &Clip| {
        let plain = [Param::X, Param::Y].iter().all(|x| c.params.get(x).is_none_or(|a| a.keys.is_empty() && a.v.abs() < 0.01));
        let still = c.params.get(&Param::Scale).is_none_or(|a| a.keys.is_empty());
        plain && still && c.media().is_some() && !c.is_globe() && c.get(Param::Scale, 0.0) >= filling(p, c) * 0.98
    };
    let all: Vec<Id> = p.tracks.iter().flat_map(|t| &t.clips).filter(|c| covers(p, c)).map(|c| c.id).collect();
    let wide = p.w as f32 / p.h as f32;
    p.set_canvas(size);
    for id in all {
        let v = p.clip(id).filter(|_| fill).map_or(1.0, |c| filling(p, c));
        p.clip_mut(id).into_iter().for_each(|c| *c.anim(Param::Scale) = Anim { v, ..Default::default() });
    }
    let (was, wide) = (wide, p.w as f32 / p.h as f32);
    captions_again(p, was, wide);
    for s in p
        .tracks
        .iter_mut()
        .filter(|t| !t.captions)
        .flat_map(|t| &mut t.clips)
        .filter_map(|c| if let Kind::Text(s) = &mut c.kind { Some(s) } else { None })
    {
        fit_text(s, wide, false);
    }
}

/// Captions come in lines already, so none of them may break once more: all get the size at which the longest line fits.
pub(super) fn whole_lines(like: &mut Clip, cues: &[Cue], wide: f32) {
    let letters = cues.iter().flat_map(|c| c.text.lines()).map(|l| l.chars().count()).max().unwrap_or(1).max(1) as f32;
    if let Kind::Text(s) = &mut like.kind {
        s.size = s.size.min(0.92 * 1080.0 * wide / letters / if s.bold { 0.64 } else { 0.56 });
    }
}

/// Captions from speech break their lines for another shape, all of them in one size.
fn captions_again(p: &mut Project, was: f32, wide: f32) {
    if (was < 1.0) == (wide < 1.0) {
        return;
    }
    let fps = p.fps;
    let ms = |f: i64| (fps.secs(f) * 1000.0).round() as i64;
    for name in p.caption_names().into_iter().map(|n| n.0) {
        let mine = |t: &Track| t.captions && !t.lock && t.name == name && t.clips.iter().all(|c| !c.said.is_empty());
        let clips: Vec<Clip> = p.tracks.iter().filter(|t| mine(t)).flat_map(|t| t.clips.clone()).collect();
        let Some(mut like) = clips.first().cloned() else { continue };
        let word =
            |c: &Clip, w: &Word| Said { text: w.text.clone(), start: ms(c.start + w.t), end: ms(c.start + w.t + w.len), sure: w.sure };
        let mut words: Vec<Said> = clips.iter().flat_map(|c| c.said.iter().map(|w| word(c, w))).collect();
        words.sort_by_key(|w| w.start);
        let amount = match words.len() / clips.len() {
            ..=1 => Amount::One,
            2..=4 => Amount::Few,
            _ => Amount::Lines,
        };
        let usual = p.caption_look(Some("Subtitle"), false).get(Param::Y, 0.0);
        if let Kind::Text(s) = &mut like.kind {
            s.grow(if wide < 1.0 { TALL } else { 1.0 / TALL });
        }
        *like.anim(Param::Y) = Anim { v: usual, ..Default::default() };
        p.tracks.retain(|t| !mine(t));
        let cues = captions_of(&words, amount, wide);
        whole_lines(&mut like, &cues, wide);
        p.add_captions(&name, cues, 0, &like);
    }
}
