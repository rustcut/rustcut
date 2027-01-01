//! Moving and trimming clips with keys. Pressed again and again it is one drag: it starts over from where the clips were, and one undo
//! takes all of it back.
use super::drag::{Grip, edge};
use crate::model::*;
use crate::ui::{Action, Editor, reach};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// how long after the last stroke it is still the same move
const PAUSE: Duration = Duration::from_millis(900);

#[derive(Clone, Copy, PartialEq)]
enum How {
    Time,
    Track,
    Edge { start: bool },
}

pub struct Nudge {
    how: How,
    /// frames, clips or tracks, to the right and up
    by: i64,
    of: BTreeSet<Id>,
    at: Instant,
    /// what came out, to notice that something else was changed since
    made: Arc<Project>,
}

/// Does what `a` says when it moves or trims clips. Any other command ends a move that was going on.
pub fn nudge(ed: &mut Editor, a: Action) -> bool {
    let (how, by) = match a {
        Action::MoveBack => (How::Time, -1),
        Action::MoveForward => (How::Time, 1),
        Action::MoveUp => (How::Track, 1),
        Action::MoveDown => (How::Track, -1),
        Action::StartBack => (How::Edge { start: true }, -1),
        Action::StartForward => (How::Edge { start: true }, 1),
        Action::EndBack => (How::Edge { start: false }, -1),
        Action::EndForward => (How::Edge { start: false }, 1),
        _ => {
            over(ed);
            return false;
        }
    };
    // chosen keyframes are meant before their clip
    if how == How::Time && ed.keys_act(a) {
        return true;
    }
    let of = ed.selected();
    if of.is_empty() {
        ed.say("Select a clip first");
        return true;
    }
    if ed.p.tracks.iter().filter(|t| t.clips.iter().any(|c| of.contains(&c.id))).all(|t| t.lock) {
        ed.say("This track is locked");
        return true;
    }
    let mut n = match ed.nudge.take() {
        Some(n) if n.how == how && n.of == of && Arc::ptr_eq(&n.made, &ed.p) => n,
        _ => {
            ed.commit();
            Nudge { how, by: 0, of, at: Instant::now(), made: ed.p.clone() }
        }
    };
    let was = ed.p.clone();
    (n.by, n.at) = (n.by + by, Instant::now());
    apply(ed, &n);
    // it can go no further, so the way back begins at once
    if ed.p == was {
        n.by -= by;
    }
    n.made = ed.p.clone();
    ed.nudge = Some(n);
    true
}

/// What was moved with keys is done and one step for undo.
fn over(ed: &mut Editor) {
    if ed.nudge.take().is_some() | reach::let_go(&ed.ctx) {
        ed.commit();
    }
}

/// Before anything else in a picture: a drag starts over from the project as it was, and would take the move with it.
pub fn mouse_ends_nudge(ed: &mut Editor) {
    if ed.ctx.input(|i| i.pointer.any_down()) {
        over(ed);
    }
}

fn apply(ed: &mut Editor, n: &Nudge) {
    let base = ed.base.clone();
    let Some(first) = base.tracks.iter().flat_map(|t| &t.clips).filter(|c| n.of.contains(&c.id)).min_by_key(|c| c.start).map(|c| c.id)
    else {
        return;
    };
    match n.how {
        How::Time => ed.redo_drag(|p| {
            let (start, kind) = p.find(first).map_or((0, TrackKind::Video), |(t, i)| (p.tracks[t].clips[i].start, p.tracks[t].kind));
            if !p.step_over(&n.of, n.by) && !on_magnet(p, &n.of) {
                p.move_clips(&n.of, n.by.max(-start), kind, 0);
            }
        }),
        How::Track => {
            let kind = base.find(first).map_or(TrackKind::Video, |(t, _)| base.tracks[t].kind);
            // the first track of sound is the uppermost, the first of pictures the lowest
            let by = if kind == TrackKind::Video { n.by } else { -n.by };
            ed.redo_drag(|p| p.move_clips(&n.of, 0, kind, by as i32));
        }
        How::Edge { start } => {
            let Grip::Edge { ids, at, ripple, .. } = edge(&base, ed.ripple, &n.of, first, start) else { return };
            ed.redo_drag(|p| {
                for id in &ids {
                    if start { p.trim_start(*id, at + n.by, ripple) } else { p.trim_end(*id, at + n.by, ripple) }
                }
            });
        }
    }
    super::bring(&ed.ctx, first);
}

/// do some of these lie where the magnet decides about their time
fn on_magnet(p: &Project, ids: &BTreeSet<Id>) -> bool {
    let main = p.of_kind(TrackKind::Video).first().copied();
    p.magnetic && main.is_some_and(|t| p.tracks[t].clips.iter().any(|c| ids.contains(&c.id)))
}

/// Is a move with keys still going on, or something else pulled with arrows? Then it is no step for undo yet.
pub fn nudged(ed: &mut Editor) -> bool {
    let left = ed.nudge.as_ref().map(|n| PAUSE.saturating_sub(n.at.elapsed())).filter(|l| !l.is_zero());
    match left {
        Some(l) => ed.ctx.request_repaint_after(l),
        None => ed.nudge = None,
    }
    left.is_some() | reach::pulling(&ed.ctx)
}
