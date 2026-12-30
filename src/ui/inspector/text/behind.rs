//! What is behind the letters: small pictures of the forms, then the values of the one that is chosen.
use super::*;

const DARK: [u8; 4] = [0, 0, 0, 160];
const BLUE: [u8; 4] = [70, 150, 230, 255];

/// name, form, and the colour it begins with
const FORMS: [(&str, Behind, [u8; 4]); 7] = [
    ("Box", Behind::BOX, DARK),
    ("Rounded box", Behind::ROUND, DARK),
    ("Around each line", Behind::LINES, DARK),
    ("Bubble with its tail on the left", Behind::BUBBLE, BLUE),
    ("Bubble with its tail on the right", Behind::BUBBLE_RIGHT, BLUE),
    ("Marker stroke", Behind::MARKER, [208, 48, 44, 255]),
    ("Underline", Behind::UNDERLINE, [255, 222, 60, 255]),
];

/// which of `FORMS` it is, however round and wide it was made
fn which(b: &Behind) -> usize {
    let rounded = |b: &Behind| b.form == BackForm::Box && b.round > 0.0;
    FORMS.iter().position(|f| (f.1.form, f.1.right, rounded(&f.1)) == (b.form, b.right, rounded(b))).unwrap_or(0)
}

pub fn show(ed: &mut Editor, ui: &mut Ui, sel: &Sel) {
    let (now, mixed) = look(sel, |s| s.back.map(|_| s.behind));
    if group(ui, "Background", now.is_some() || mixed) {
        reset(ed, sel, &[Param::BackR]);
        style(ed, sel, |s| (s.back, s.behind) = (None, Behind::BOX));
    }
    let names: Vec<&str> = [t!("None")].into_iter().chain(FORMS.iter().map(|f| t!(f.0))).collect();
    let is = (!mixed).then(|| now.map_or(0, |b| which(&b) + 1));
    let (_, hit) = tiles(ui, &names, is, &mut |ui, i, rect, _| match i.checked_sub(1) {
        None => {
            theme::dark(rect);
            let inside = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
            icons::paint(&inside, rect.center(), icons::PROHIBIT, 16.0, theme::DIM, false)
        }
        Some(i) => {
            let (_, behind, colour) = FORMS[i];
            // something dark is not seen on a dark tile
            let back = Some(if colour == DARK { [96, 98, 102, 255] } else { colour });
            let text = if behind.form == BackForm::Lines { t!("Abcde\nAbc") } else { t!("Abc") };
            let look = TextStyle { text: text.into(), size: 110.0, back, behind, ..Default::default() };
            let t = library::text::text_texture(ed, ui, egui::Id::unique(("behind", i)), &look);
            library::text::paint_style(ui.painter(), rect, &t, 250.0);
        }
    });
    match hit.map(|i| i.checked_sub(1)) {
        Some(None) => style(ed, sel, |s| (s.back, s.behind) = (None, Behind::BOX)),
        Some(Some(i)) => {
            let (_, form, colour) = FORMS[i];
            // a colour and a space somebody has chosen stay
            style(ed, sel, |s| {
                let own = s.back.filter(|c| *c != FORMS[which(&s.behind)].2);
                s.behind = Behind { room: if s.back.is_some() { s.behind.room } else { form.room }, ..form };
                s.back = own.or(Some(colour));
            })
        }
        None => {}
    }
    let Some(b) = look(sel, |s| s.back.map(|_| s.behind)).0.filter(|_| !mixed) else { return };
    ui.add_space(4.0);
    row::show(ed, ui, sel, "Colour", Param::BackR);
    let share = |most: f64| row::Num { min: 0.0, max: most, slide: (0.0, 100.0), log: false, step: 0.5, decimals: 0, unit: "%" };
    let room = (b.room as f64 * 100.0, false);
    if let Some(v) = row::plain(ui, "Space around", room, &share(Behind::ROOM_MOST as f64 * 100.0), 30.0) {
        style(ed, sel, |s| s.behind.room = v as f32 / 100.0);
    }
    if b.has_corners()
        && let Some(v) = row::plain(ui, "Corners", (b.round as f64 * 100.0, false), &share(100.0), FORMS[which(&b)].1.round as f64 * 100.0)
    {
        style(ed, sel, |s| s.behind.round = v as f32 / 100.0);
    }
}
