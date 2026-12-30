use crate::model::{Behind, Dress, Lit, Param, Say, Scrambled, TextPart};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TextStyle {
    pub text: String,
    pub font: String,
    /// pixels on a canvas 1080 high
    pub size: f32,
    pub color: [u8; 4],
    pub bold: bool,
    pub italic: bool,
    pub align: i8,
    pub outline: f32,
    pub outline_color: [u8; 4],
    pub shadow: f32,
    pub back: Option<[u8; 4]>,
    #[serde(default, skip_serializing_if = "Behind::is_usual")]
    pub behind: Behind,
    /// how long lines get at 100 %, as a part of the canvas width, or of its height when they go down. None: as long as they are
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wide: Option<f32>,
    #[serde(default, skip_serializing_if = "Flow::is_across")]
    pub flow: Flow,
    /// How much of a circle the longest line goes around, below 0 with its middle above. Only `Flow::Across` has it.
    #[serde(default, skip_serializing_if = "nothing")]
    pub bend: f32,
    /// how the word that is being said looks, None: like all others
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub say: Option<Say>,
    #[serde(default, skip_serializing_if = "Dress::is_plain")]
    pub dress: Dress,
    /// more room between letters, in sizes of the text
    #[serde(default, skip_serializing_if = "nothing")]
    pub letter_gap: f32,
    /// from line to line, so many times as far as usual
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub line_gap: f32,
    /// what looks different from the rest
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<TextPart>,
    /// which word that is, only filled in by `Clip::style`
    #[serde(skip)]
    pub lit: Option<Lit>,
    /// its numbers count, so all figures are equally wide and the picture goes by the line and not by the ink. From `Clip::style`
    #[serde(skip)]
    pub steady: bool,
    /// letters that show another sign, from `Clip::scrambled`
    #[serde(skip)]
    pub scrambled: Option<Scrambled>,
}

/// where the letters go
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Flow {
    #[default]
    Across,
    /// upright, below each other
    Down,
    /// all of it a quarter to the right
    Turned,
}

impl Flow {
    fn is_across(&self) -> bool {
        *self == Flow::Across
    }
}

fn nothing(v: &f32) -> bool {
    *v == 0.0
}
fn one() -> f32 {
    1.0
}
fn is_one(v: &f32) -> bool {
    *v == 1.0
}

pub const LINES_FROM: f32 = 0.02;
pub const LINES_TO: f32 = 2.0;

impl Default for TextStyle {
    fn default() -> Self {
        TextStyle {
            text: "Text".into(),
            font: String::new(),
            size: 96.0,
            color: [255; 4],
            bold: true,
            italic: false,
            align: 0,
            outline: 0.0,
            outline_color: [0, 0, 0, 255],
            shadow: 0.0,
            back: None,
            behind: Behind::BOX,
            wide: None,
            flow: Flow::Across,
            bend: 0.0,
            say: None,
            dress: Dress::default(),
            letter_gap: 0.0,
            line_gap: 1.0,
            parts: vec![],
            lit: None,
            steady: false,
            scrambled: None,
        }
    }
}

impl TextStyle {
    /// one of the numbers in `Param::TEXT`, None for any other
    pub fn get(&self, p: Param) -> Option<f32> {
        Some(match p {
            Param::TextSize => self.size,
            Param::Outline => self.outline,
            Param::Shadow => self.shadow,
            Param::Bend => self.bend,
            Param::LetterGap => self.letter_gap,
            Param::LineGap => self.line_gap,
            p => {
                let (which, part) = colour_part(p)?;
                [self.color, self.outline_color, self.back.unwrap_or_default()][which][part] as f32 / 255.0
            }
        })
    }
    /// lines like in a book, neither bent nor turned
    pub fn is_straight(&self) -> bool {
        self.flow == Flow::Across && self.bend == 0.0
    }
    /// every length in it so many times as long
    pub fn grow(&mut self, k: f32) {
        [&mut self.size, &mut self.outline, &mut self.shadow].into_iter().for_each(|v| *v *= k);
        self.dress.grow(k);
    }
    /// a background that is switched off stays off
    pub fn set(&mut self, p: Param, v: f32) {
        match p {
            Param::TextSize => self.size = v,
            Param::Outline => self.outline = v,
            Param::Shadow => self.shadow = v,
            // less than this is no more than a pixel
            Param::Bend => self.bend = if v.abs() < 1e-3 { 0.0 } else { v },
            Param::LetterGap => self.letter_gap = v,
            Param::LineGap => self.line_gap = v,
            p => {
                let colours = [Some(&mut self.color), Some(&mut self.outline_color), self.back.as_mut()];
                if let Some((which, part)) = colour_part(p)
                    && let Some(c) = colours.into_iter().nth(which).flatten()
                {
                    c[part] = (v * 255.0).round() as u8;
                }
            }
        }
    }
}

fn colour_part(p: Param) -> Option<(usize, usize)> {
    Param::COLOURS.iter().enumerate().find_map(|(i, c)| Some((i, c.iter().position(|x| *x == p)?)))
}
