//! How many of everything a project can have, and what is said when there is one more.
//! Opening a file goes by the same numbers, so nothing that could be made is lost.
use super::*;
use std::collections::BTreeMap;

/// The most there can be in one list, and what is said when somebody wants more.
pub struct Limit {
    pub most: usize,
    pub says: &'static str,
}

macro_rules! limits {
    ($($name:ident $most:literal $says:literal;)*) => {
        $(pub const $name: Limit = Limit { most: $most, says: $says };)*
    };
}
limits! {
    EFFECTS_MOST 64 "A clip can have up to 64 effects";
    EFFECT_FILES_MOST 100 "A project can have up to 100 different effects from files";
    MASKS_MOST 32 "A clip or an effect can have up to 32 masks";
    CORNERS_MOST 2000 "The outline of a mask can have up to 2000 points";
    CLICKS_MOST 200 "An object can have up to 200 clicks";
    MOTIONS_MOST 16 "A clip can have up to 16 animations of a kind at once";
    DRIVES_MOST 64 "Up to 64 values of a clip can be moved by something else";
    SOUND_EFFECTS_MOST 32 "A clip or a track can have up to 32 sound effects";
    SENDS_MOST 16 "A track can go into up to 16 shared effects";
    BUSES_MOST 64 "A timeline can have up to 64 groups and shared effects";
    REPAIRS_MOST 1000 "The sound of a clip can be repaired in up to 1000 places";
    TAKES_MOST 500 "A clip can have up to 500 takes";
    STROKES_MOST 20000 "A drawing can have up to 20000 strokes";
    STROKE_POINTS_MOST 100000 "This stroke is too long, draw it in pieces";
    MARKS_MOST 200000 "A clip can have up to 200000 markers";
    TRACES_MOST 200 "Up to 200 things can be followed in a file";
    TALKS_MOST 64 "A file can have the words of up to 64 sounds";
    WORDS_MOST 200000 "Up to 200000 words can be known of a sound";
    SPEEDS_MOST 1000 "A speed curve can have up to 1000 points";
    BEATS_MOST 200000 "A file can have up to 200000 beats";
    FOLDERS_MOST 1000 "A project can have up to 1000 folders";
    NOTE_MOST 5000 "A note can have up to 5000 characters";
    AROUND_MOST 12 "A text can have up to 12 more outlines, shadows and glows";
    PARTS_MOST 2000 "A text can have up to 2000 parts that look different";
    MOUSE_MOST 500000 "A recording can have up to 500000 movements of the mouse";
    PRESSES_MOST 100000 "A recording can have up to 100000 clicks or keys";
    LETTERS_MOST 200000 "The script can have up to 200000 characters";
}

impl Project {
    /// Calls `see` for every list that has a limit, with how much is in it.
    fn each_list(&self, see: &mut dyn FnMut(&'static Limit, usize)) {
        let masks = |all: &[Mask], see: &mut dyn FnMut(&'static Limit, usize)| {
            see(&MASKS_MOST, all.len());
            all.iter().for_each(|m| see(&CORNERS_MOST, m.path.len()));
            all.iter().for_each(|m| see(&CLICKS_MOST, m.clicks.len()));
        };
        see(&EFFECT_FILES_MOST, self.count_from_files());
        see(&FOLDERS_MOST, self.folders.len());
        for m in &self.media {
            see(&NOTE_MOST, m.filed.note.chars().count());
            see(&TRACES_MOST, m.traces.len());
            see(&BEATS_MOST, m.beats.at.len());
            see(&TALKS_MOST, m.talks.len());
            if let Some(h) = &m.hands {
                see(&MOUSE_MOST, h.mouse.len());
                see(&PRESSES_MOST, h.clicks.len().max(h.keys.len()));
            }
            m.talks.iter().for_each(|t| see(&WORDS_MOST, t.words.len().max(t.hidden.len())));
        }
        let closed = self.media.iter().filter(|m| m.id != self.open).filter_map(|m| m.line.as_ref());
        see(&LETTERS_MOST, self.script.chars().count());
        for buses in [&self.buses].into_iter().chain(closed.map(|l| &l.0.buses)) {
            see(&BUSES_MOST, buses.len());
            buses.iter().for_each(|b| {
                see(&SOUND_EFFECTS_MOST, b.effects.len());
                see(&SENDS_MOST, b.sends.len());
            });
        }
        for t in self.kept_tracks() {
            see(&SOUND_EFFECTS_MOST, t.effects.len());
            see(&SENDS_MOST, t.sends.len());
            for c in &t.clips {
                see(&EFFECTS_MOST, c.effects.len());
                see(&DRIVES_MOST, c.drives.len());
                see(&SOUND_EFFECTS_MOST, c.sound_effects.len());
                see(&REPAIRS_MOST, c.repairs.len());
                see(&TAKES_MOST, c.takes.len());
                c.takes.iter().for_each(|t| see(&REPAIRS_MOST, t.repairs.len()));
                see(&MARKS_MOST, c.marks.len());
                see(&SPEEDS_MOST, c.ramp.as_ref().map_or(0, |r| r.points.len()));
                When::ALL.iter().for_each(|w| see(&MOTIONS_MOST, c.moves(*w).len()));
                masks(&c.masks, see);
                c.effects.iter().for_each(|e| masks(&e.masks, see));
                if let Kind::Text(s) = &c.kind {
                    see(&AROUND_MOST, s.dress.around.len());
                    see(&PARTS_MOST, s.parts.len());
                }
                if let Some(s) = c.shape() {
                    see(&STROKES_MOST, s.strokes.len());
                    s.strokes.iter().for_each(|s| see(&STROKE_POINTS_MOST, s.points.len()));
                }
            }
        }
    }

    /// Why this can not be, None when it can.
    pub fn too_many(&self) -> Option<&'static str> {
        let mut why = None;
        self.each_list(&mut |l, n| why = why.or((n > l.most).then_some(l.says)));
        why
    }

    /// `check` for a project made here. Err says why it can not be saved.
    pub fn as_saved(&mut self) -> Result<(), String> {
        match self.too_many() {
            Some(why) => Err(t!(why).into()),
            None => self.check().map_err(|_| t!("This can't be saved, so it was undone").into()),
        }
    }

    /// `check` for one from a file, and what it had to leave out.
    pub fn check_and_tell(&mut self) -> Result<Vec<String>, String> {
        let count = |p: &Project| {
            let mut all = BTreeMap::new();
            p.each_list(&mut |l, n| *all.entry(l.says).or_insert(0) += n);
            all
        };
        let (before, over) = (count(self), self.too_many());
        self.check()?;
        let after = count(self);
        let lost = before.iter().any(|(k, n)| after.get(k).is_none_or(|m| m < n));
        Ok(match over {
            Some(why) => vec![tf!("{}. This project had more, the rest was left out", t!(why))],
            None if lost => vec![t!("A part of this project is damaged and was left out").into()],
            None => vec![],
        })
    }
}
