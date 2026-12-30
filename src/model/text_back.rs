//! What is behind the letters of a text: its form, and how much room it leaves around them. The colour is `TextStyle::back`.
use crate::model::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Behind {
    pub form: BackForm,
    /// in sizes of the letters
    pub room: f32,
    /// 0 for sharp corners, 1 for half circles
    pub round: f32,
    /// the tail of a bubble is on the right
    pub right: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum BackForm {
    /// one around all of the text
    #[default]
    Box,
    /// one for each line, and those that touch are one thing
    Lines,
    Bubble,
    Marker,
    Underline,
}

impl Default for Behind {
    fn default() -> Behind {
        Behind::BOX
    }
}

impl Behind {
    pub const BOX: Behind = Behind { form: BackForm::Box, room: 0.3, round: 0.0, right: false };
    pub const ROUND: Behind = Behind { round: 0.5, ..Behind::BOX };
    pub const LINES: Behind = Behind { form: BackForm::Lines, round: 0.6, ..Behind::BOX };
    pub const BUBBLE: Behind = Behind { form: BackForm::Bubble, round: 0.7, ..Behind::BOX };
    pub const BUBBLE_RIGHT: Behind = Behind { right: true, ..Behind::BUBBLE };
    pub const MARKER: Behind = Behind { form: BackForm::Marker, ..Behind::BOX };
    pub const UNDERLINE: Behind = Behind { form: BackForm::Underline, ..Behind::BOX };

    pub const ROOM_MOST: f32 = 2.0;

    pub fn is_usual(&self) -> bool {
        *self == Behind::BOX
    }
    /// a box with sharp corners, which needs no form to be drawn
    pub fn is_plain(&self) -> bool {
        self.form == BackForm::Box && self.round == 0.0
    }
    pub fn has_corners(&self) -> bool {
        matches!(self.form, BackForm::Box | BackForm::Lines | BackForm::Bubble)
    }
    pub(super) fn tidy(&mut self) {
        let part = |v: f32, most: f32, usual: f32| if v.is_finite() { v.clamp(0.0, most) } else { usual };
        (self.room, self.round) = (part(self.room, Behind::ROOM_MOST, 0.3), part(self.round, 1.0, 0.0));
    }
}

impl Project {
    /// Does a text look like an older rustcut can not draw it?
    pub(super) fn writes_anew(&self) -> bool {
        self.kept_tracks()
            .flat_map(|t| &t.clips)
            .any(|c| c.params.contains_key(&Param::Bend) || matches!(&c.kind, Kind::Text(s) if !s.behind.is_usual() || !s.is_straight()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_form_is_kept_and_an_old_project_is_as_before() {
        let mut p = Project::default();
        p.place_above(Clip::new(1, Kind::Text(TextStyle { back: Some([9; 4]), ..Default::default() }), 0, 30));
        let old = p.text().unwrap();
        assert!(!old.contains("behind") && old.contains("\"version\":1"), "{old}");
        let Kind::Text(s) = &mut p.clip_mut(1).unwrap().kind else { panic!() };
        s.behind = Behind::BUBBLE_RIGHT;
        let new = p.text().unwrap();
        assert!(new.contains(&format!("\"version\":{WRITES}")));
        assert_eq!(Project::read(&new, "a").unwrap().tracks, p.tracks);
        let mut b = Behind { room: f32::NAN, round: 9.0, ..Behind::LINES };
        b.tidy();
        assert_eq!((b.room, b.round), (0.3, 1.0));
    }
}
