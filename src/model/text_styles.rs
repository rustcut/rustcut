//! How a text can look, ready to choose from.
use crate::model::*;

const WHITE: [u8; 4] = [255; 4];
const BLACK: [u8; 4] = [0, 0, 0, 255];
const YELLOW: [u8; 4] = [255, 222, 60, 255];

/// Name, look, and where it sits on the canvas. The name is in English, others look for it.
pub type Style<S = &'static str> = (S, TextStyle, f32, f32);

/// The ready styles of texts, all in English.
pub fn text_styles() -> Vec<Style<&'static str>> {
    let s = |text: &str, size: f32, bold: bool| TextStyle { text: text.into(), size, bold, ..Default::default() };
    vec![
        ("Plain", s("Your text", 90.0, false), 0.0, 0.0),
        ("Title", TextStyle { shadow: 8.0, ..s("TITLE", 190.0, true) }, 0.0, 0.0),
        ("Subtitle", TextStyle { back: Some([0, 0, 0, 170]), ..s("What was said", 54.0, false) }, 0.0, 0.38),
        ("Caption", TextStyle { outline: 7.0, outline_color: BLACK, ..s("Say it loud", 84.0, true) }, 0.0, 0.3),
        ("Yellow caption", TextStyle { color: YELLOW, outline: 7.0, outline_color: BLACK, ..s("Say it loud", 84.0, true) }, 0.0, 0.3),
        ("Lower third", TextStyle { align: -1, back: Some([18, 19, 20, 225]), ..s("Name\nWhat they do", 50.0, true) }, -0.3, 0.32),
        ("Name tag", TextStyle { color: [18, 19, 20, 255], back: Some(WHITE), ..s("Name", 64.0, true) }, 0.0, 0.34),
        ("Quote", TextStyle { italic: true, shadow: 6.0, ..s("\u{201c}Something\nworth quoting\u{201d}", 84.0, false) }, 0.0, 0.0),
        ("Meme", TextStyle { outline: 12.0, outline_color: BLACK, ..s("TOP TEXT", 150.0, true) }, 0.0, -0.36),
        ("Alert", TextStyle { back: Some([208, 48, 44, 255]), ..s("WATCH THIS", 96.0, true) }, 0.0, 0.0),
        ("Comic", TextStyle { color: YELLOW, outline: 14.0, outline_color: [178, 34, 40, 255], ..s("BOOM!", 190.0, true) }, 0.0, 0.0),
        ("Soft shadow", TextStyle { shadow: 26.0, ..s("Good morning", 110.0, true) }, 0.0, 0.0),
    ]
}

impl Project {
    /// How new captions look: like those there are, else like the style with this name, or as it is usual.
    pub fn caption_look(&self, style: Option<&str>, loud: bool) -> Clip {
        let there = || self.tracks.iter().filter(|t| t.captions).flat_map(|t| &t.clips).find(|c| c.words().is_some());
        if let Some(c) = there().filter(|_| style.is_none()) {
            return c.clone();
        }
        // stays English, it is looked up
        let usual = if loud { "Caption" } else { "Subtitle" };
        let find = |name: &str| text_styles().into_iter().find(|s| s.0 == name);
        let (_, mut look, _, mut y) = style.and_then(find).or_else(|| find(usual)).expect("it is in the list");
        if self.h > self.w {
            // sizes go with the height, and the lower quarter of a phone is full of buttons
            look.grow(TALL);
            y = TALL_Y;
        }
        let mut c = Clip::new(0, Kind::Text(look), 0, 1);
        c.anim(Param::Y).v = y;
        c
    }
}
