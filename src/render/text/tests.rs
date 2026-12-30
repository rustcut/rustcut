use crate::model::*;
use crate::render::*;

fn title(s: TextStyle) -> Project {
    let mut p = Project { w: 1920, h: 1080, magnetic: false, ..Default::default() };
    p.place_above(Clip::new(1, Kind::Text(s), 0, 90));
    p
}

/// `SHEET=1 cargo test text_sheet -- --ignored` draws every form behind a text into `shots/`.
#[test]
#[ignore]
fn text_sheet() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    std::fs::create_dir_all("shots").unwrap();
    let forms = [Behind::BOX, Behind::ROUND, Behind::LINES, Behind::BUBBLE, Behind::BUBBLE_RIGHT, Behind::MARKER, Behind::UNDERLINE];
    let texts = ["Hello", "Three lines of\ntext that differ\nmuch", "Say something\nreally nice today"];
    for (n, text) in texts.into_iter().enumerate() {
        for (i, behind) in forms.into_iter().enumerate() {
            let s = TextStyle { text: text.into(), size: 120.0, back: Some([70, 90, 230, 255]), behind, ..Default::default() };
            r.draw(&title(s), 45, (960, 540), true);
            save(&r.grab(false).read(&gpu).unwrap(), 960, &format!("form-{n}-{i}"));
        }
    }
}

/// `cargo test bend_sheet -- --ignored`: bent, turned and in columns, into `shots/`. `FONT=file` for the Japanese one.
#[test]
#[ignore]
fn bend_sheet() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    std::fs::create_dir_all("shots").unwrap();
    let font = std::env::var("FONT").ok().map_or(String::new(), |f| {
        let font = read_font(std::fs::read(f).unwrap()).unwrap();
        r.text.fonts.db_mut().load_font_source(cosmic_text::fontdb::Source::Binary(font.bytes));
        font.names[0].clone()
    });
    let mut shot = |s: TextStyle, name: &str| {
        r.draw(&title(s), 45, (960, 540), true);
        save(&r.grab(false).read(&gpu).unwrap(), 960, name);
    };
    let base = TextStyle { size: 110.0, outline: 5.0, ..Default::default() };
    let back = Some([70, 90, 230, 255]);
    let all = [
        TextStyle { text: "Bent a little, \u{1f525} hot".into(), bend: 0.2, ..base.clone() },
        TextStyle { text: "All the way around \u{1f525}".into(), bend: 1.0, ..base.clone() },
        TextStyle { text: "Smile like this\nin two lines".into(), bend: -0.45, ..base.clone() },
        TextStyle { text: "Left on a\nlong round line".into(), bend: 0.5, align: -1, back, behind: Behind::LINES, ..base.clone() },
        TextStyle { text: "Marker around".into(), bend: 0.4, back, behind: Behind::MARKER, ..base.clone() },
        TextStyle { text: "Hey there\nyou".into(), bend: -0.5, back, behind: Behind::UNDERLINE, ..base.clone() },
        TextStyle { text: "DOWN\nhere \u{1f525}".into(), flow: Flow::Down, ..base.clone() },
        TextStyle { text: "Turned\nround".into(), flow: Flow::Turned, back, behind: Behind::LINES, ..base.clone() },
        TextStyle { text: "\u{300c}\u{6771}\u{4eac}\u{30bf}\u{30ef}\u{30fc}\u{300d}\u{3078}\u{3001}\n\u{884c}\u{304d}\u{307e}\u{3057}\u{3087}\u{3046}\u{3002}".into(), flow: Flow::Down, font: font.clone(), align: -1, ..base.clone() },
        TextStyle { text: "A long text that has to go into more than one column".into(), flow: Flow::Down, back, behind: Behind::LINES, size: 70.0, ..base.clone() },
    ];
    for (i, s) in all.into_iter().enumerate() {
        shot(s, &format!("bend-{i}"));
    }
}

pub fn save(rgba: &[u8], w: u32, name: &str) {
    let size = format!("{w}x{}", rgba.len() as u32 / 4 / w);
    let mut c = crate::media::ffmpeg();
    c.args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &size, "-i", "pipe:0"]).arg(format!("shots/{name}.png"));
    let mut child = c.stdin(std::process::Stdio::piped()).spawn().unwrap();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), rgba).unwrap();
    assert!(child.wait().unwrap().success());
}

#[test]
fn a_form_stays_when_the_letters_move() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let mut shot = |p: &Project| {
        assert!(r.draw(p, 45, (960, 540), true));
        r.grab(false).read(&gpu).unwrap()
    };
    let forms = [Behind::BOX, Behind::ROUND, Behind::LINES, Behind::BUBBLE, Behind::MARKER, Behind::UNDERLINE];
    for (behind, bend) in forms.map(|f| (f, 0.0)).into_iter().chain([(Behind::LINES, 0.4), (Behind::MARKER, -0.7)]) {
        let back = Some([70, 90, 230, 255]);
        let mut p = title(TextStyle { text: "Two lines\nof it".into(), size: 150.0, back, behind, bend, ..Default::default() });
        let still = shot(&p);
        let blue = still.chunks(4).filter(|c| c[2] > 200 && c[0] < 100).count();
        assert!(blue > 1500, "{behind:?} {blue}");
        // letters that could move and do not
        let c = p.clip_mut(1).unwrap();
        c.anim_loop = vec![Motion { strength: 0.0, ..Motion::new(MotionKind::Wave, Fps { num: 30, den: 1 }) }];
        assert!(c.moves_letters(45.0, 0));
        let moved = shot(&p);
        let off = still.iter().zip(&moved).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(off <= 8, "{behind:?} {off}");
    }
}

fn text(text: &str, size: f32) -> TextStyle {
    TextStyle { text: text.into(), size, ..Default::default() }
}

/// where the ink is: left, top, right, bottom in pixels
fn ink(f: &crate::media::Frame) -> [i32; 4] {
    let all = f.data.chunks(4).take((f.w * f.h) as usize).enumerate().filter(|(_, p)| p[3] > 127);
    all.map(|(i, _)| [i as i32 % f.w as i32, i as i32 / f.w as i32])
        .fold([i32::MAX, i32::MAX, i32::MIN, i32::MIN], |b, [x, y]| [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)])
}

#[test]
fn a_bent_text_goes_around_a_circle() {
    let mut t = Text::default();
    let s = text("HHHHHHHHHHHHHHHH", 60.0);
    let line = t.letters(&s, 1920, 1080);
    let long = line.frame.w as f32 - 4.0;
    for bend in [0.25, 0.5, 1.0, -0.5, -1.0] {
        let l = t.letters(&TextStyle { bend, ..s.clone() }, 1920, 1080);
        assert_eq!((l.boxes.len(), l.turns.len()), (16, 16));
        // half of a letter is missing at both ends, and a full circle leaves a space
        let far = bend * std::f32::consts::TAU / 2.0;
        assert!((l.turns[15] - far * 0.94).abs() < far.abs() * 0.04 + 0.01, "{bend}: {:?}", l.turns);
        assert!((l.turns[0] + l.turns[15]).abs() < 0.01 && l.turns.is_sorted_by(|a, b| (a < b) == (bend > 0.0)));
        // all letters are equally far from the middle of the circle
        let radius = long / (bend.abs() * std::f32::consts::TAU);
        let [w, h] = [l.frame.w as f32, l.frame.h as f32];
        let mid = |i: usize| [(l.boxes[i][0] + l.boxes[i][2]) / 2.0 * w, (l.boxes[i][1] + l.boxes[i][3]) / 2.0 * h];
        let (a, b, c) = (mid(1), mid(7), mid(12));
        let round = circle(a, b, c);
        assert!((round.1 / radius - 1.0).abs() < 0.12, "{bend}: {} and {radius}", round.1);
        assert!((0..16).all(|i| ((mid(i)[0] - round.0[0]).hypot(mid(i)[1] - round.0[1]) - round.1).abs() < 1.5));
        assert_eq!(round.0[1] > b[1], bend > 0.0, "above or below");
    }
}

/// the circle through three points
fn circle(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> ([f32; 2], f32) {
    let sq = |p: [f32; 2]| p[0] * p[0] + p[1] * p[1];
    let d = 2.0 * (a[0] * (b[1] - c[1]) + b[0] * (c[1] - a[1]) + c[0] * (a[1] - b[1]));
    let x = (sq(a) * (b[1] - c[1]) + sq(b) * (c[1] - a[1]) + sq(c) * (a[1] - b[1])) / d;
    let y = (sq(a) * (c[0] - b[0]) + sq(b) * (a[0] - c[0]) + sq(c) * (b[0] - a[0])) / d;
    ([x, y], (a[0] - x).hypot(a[1] - y))
}

#[test]
fn bending_begins_without_a_jump() {
    let mut t = Text::default();
    for (s, name) in [
        (text("Begin gently", 120.0), "one line"),
        (text("\u{1ea8}\u{1ea8} gently", 120.0), "higher than its line"),
        (TextStyle { align: -1, wide: Some(0.8), ..text("Begin\ngently", 120.0) }, "with a length of its own"),
    ] {
        let mut at = |bend: f32| {
            let f = t.draw(&TextStyle { bend, ..s.clone() }, 1920, 1080);
            let i = ink(&f);
            [i[0] - f.w as i32 / 2, i[1] - f.h as i32 / 2, i[2] - f.w as i32 / 2, i[3] - f.h as i32 / 2]
        };
        let (still, up, down) = (at(0.0), at(0.002), at(-0.002));
        for b in [up, down] {
            assert!(still.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3), "{name}: {still:?} {b:?}");
        }
    }
}

#[test]
fn turned_letters_are_as_sharp() {
    let mut t = Text::default();
    let soft = |f: &crate::media::Frame| {
        let count = |from: u8, to: u8| f.data.chunks(4).filter(|p| (from..=to).contains(&p[3])).count() as f32;
        count(20, 235) / count(236, 255)
    };
    let s = text("Sharp letters", 100.0);
    let still = soft(&t.draw(&s, 1920, 1080));
    for s in
        [TextStyle { bend: 0.5, ..s.clone() }, TextStyle { flow: Flow::Turned, ..s.clone() }, TextStyle { flow: Flow::Down, ..s.clone() }]
    {
        let now = soft(&t.draw(&s, 1920, 1080));
        assert!(now < still * 1.6, "{:?} {}: {now} and {still}", s.flow, s.bend);
    }
    // an emoji stays as large as it is, whichever way it lies
    let fire = |f: &crate::media::Frame| f.data.chunks(4).filter(|p| p[3] > 127 && p[0] > 200 && p[2] < 120).count() as f32;
    let s = text("a\u{1f525}a", 200.0);
    let (a, b) = (fire(&t.draw(&s, 1920, 1080)), fire(&t.draw(&TextStyle { flow: Flow::Turned, ..s }, 1920, 1080)));
    assert!(a > 5000.0 && (a / b - 1.0).abs() < 0.03, "{a} {b}");
}

#[test]
fn columns_go_the_way_of_their_language() {
    let mut t = Text::default();
    let down = |s: &str| TextStyle { flow: Flow::Down, ..text(s, 100.0) };
    let mids = |t: &mut Text, s: &TextStyle| -> Vec<[f32; 2]> {
        let l = t.letters(s, 1920, 1080);
        l.boxes.iter().map(|b| [(b[0] + b[2]) / 2.0 * l.frame.w as f32, (b[1] + b[3]) / 2.0 * l.frame.h as f32]).collect()
    };
    let m = mids(&mut t, &down("HI\nHO"));
    assert!((m[1][1] - m[0][1] - 100.0).abs() < 2.0 && (m[0][0] - m[1][0]).abs() < 2.0, "{m:?}");
    assert!((m[2][0] - m[0][0] - 120.0).abs() < 2.0, "the second one is on the right: {m:?}");
    // every sign has a picture, also where the font has none for it
    let m = mids(&mut t, &TextStyle { letter_gap: 0.5, line_gap: 2.0, ..down("HI\nHO") });
    assert!((m[1][1] - m[0][1] - 150.0).abs() < 2.0 && (m[2][0] - m[0][0] - 240.0).abs() < 2.0, "with more room: {m:?}");
    let mut s = down("HHH");
    s.change_part(&(1..2), |o| o.size = Some(2.0));
    let m = mids(&mut t, &s);
    assert!((m[2][1] - m[0][1] - 300.0).abs() < 2.0 && (m[1][0] - m[0][0]).abs() < 2.0, "a large one in the middle: {m:?}");
    let m = mids(&mut t, &down("\u{6771}\u{4eac}\n\u{6771}\u{4eac}"));
    assert!((m[0][0] - m[2][0] - 120.0).abs() < 2.0, "and here on the left: {m:?}");
    // nine letters fit into 90 % of the height, words stay whole
    let l = t.places(&down("12345 6789 abc"), 1920, 1080);
    let lines: Vec<(usize, usize)> = l.iter().map(|c| (c.byte, c.line)).filter(|c| [0, 5, 6, 11, 14].contains(&c.0)).collect();
    assert_eq!(lines, [(0, 0), (5, 0), (6, 0), (6, 1), (11, 1), (14, 1)]);
    let l = t.places(&down("1234567890123"), 1920, 1080);
    assert_eq!(l.last().map(|c| (c.byte, c.line)), Some((13, 1)), "one word longer than a column");
    assert!(l[0].head[1] == l[0].foot[1] && l[0].head[0] != l[0].foot[0], "the cursor lies");
    assert!(t.places(&down("a\n\nb"), 1920, 1080).iter().any(|c| (c.byte, c.line) == (2, 1)));
}

#[test]
fn an_emptied_text_is_nothing_in_any_direction() {
    let mut t = Text::default();
    for (flow, bend) in [(Flow::Across, 0.0), (Flow::Across, 0.5), (Flow::Down, 0.0), (Flow::Turned, -0.1)] {
        for text in ["", " ", "\n\n"] {
            let f = t.draw(&TextStyle { text: text.into(), flow, bend, ..Default::default() }, 160, 90);
            assert!(f.data.iter().all(|v| *v == 0), "{flow:?} {text:?}");
        }
    }
}

#[test]
fn far_too_much_of_it_is_drawn_smaller() {
    let mut t = Text { most: 1024, ..Default::default() };
    for text in ["A line of a very long story\n".repeat(150), "word ".repeat(700), "\u{6771}".repeat(2000), "\n".repeat(900) + "a"] {
        for (flow, bend) in [(Flow::Across, 1.0), (Flow::Across, -0.01), (Flow::Down, 0.0), (Flow::Turned, 0.0)] {
            let s = TextStyle { text: text.clone(), flow, bend, back: Some([9; 4]), behind: Behind::LINES, ..Default::default() };
            let f = t.draw(&s, 640, 360);
            assert!(t.fits(f.w as f32, f.h as f32), "{flow:?} {bend}: {} x {}", f.w, f.h);
        }
    }
}

#[test]
fn bands_are_not_seen_on_a_circle() {
    let (mut one, mut many) = (Text::default(), Text::default());
    (one.band, many.band) = (usize::MAX, 200_000);
    let fill = Fill::Gradient { to: [200, 0, 0, 255], angle: 30.0 };
    let s = TextStyle {
        bend: 0.8,
        outline: 5.0,
        back: Some([9, 90, 9, 200]),
        behind: Behind::LINES,
        ..text("All around it\nin two lines", 150.0)
    };
    let s = TextStyle { dress: Dress { fill, around: vec![] }, ..s };
    let (a, b) = (one.draw(&s, 1920, 1080), many.draw(&s, 1920, 1080));
    let off = a.data.iter().zip(&b.data).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    assert!((a.w, a.h) == (b.w, b.h) && a.h > 700 && off <= 1, "{} x {} {off}", a.w, a.h);
}

#[test]
fn letters_rise_to_the_line_from_inside_the_circle() {
    let gpu = Gpu::headless().unwrap();
    let mut r = Renderer::new(gpu.clone());
    let mut p = title(TextStyle { bend: 1.0, ..text("HHHHHHHHHHHHHHHH", 120.0) });
    let mut lit = |p: &Project, frame: i64| -> Vec<f32> {
        assert!(r.draw(p, frame, (960, 540), true));
        let all = r.grab(false).read(&gpu).unwrap();
        let on = all.chunks(4).enumerate().filter(|(_, c)| c[0] > 40);
        on.map(|(i, _)| (i as f32 % 960.0 - 480.0).hypot(i as f32 / 960.0 - 270.0)).collect()
    };
    let still = lit(&p, 45);
    let (near, far) = still.iter().fold((f32::MAX, 0f32), |r, d| (r.0.min(*d), r.1.max(*d)));
    p.clip_mut(1).unwrap().add_motion(When::In, Motion { len: 30, ..Motion::new(MotionKind::LettersRise, Fps { num: 30, den: 1 }) });
    let some: Vec<Vec<f32>> = (4..26).map(|f| lit(&p, f)).collect();
    assert!(some.iter().flatten().all(|d| *d < far + 2.0), "nothing comes from outside");
    assert!(some.iter().flatten().any(|d| *d < near - 8.0), "and it comes from the middle");
    assert_eq!(lit(&p, 45).len(), still.len());
}

/// `cargo test bend_speed -- --ignored --nocapture`: what one step of the slider costs.
#[test]
#[ignore]
fn bend_speed() {
    let mut t = Text::default();
    let plain = text("Around and around it goes", 120.0);
    let outlined = TextStyle { outline: 8.0, shadow: 12.0, back: Some([9, 9, 90, 255]), behind: Behind::LINES, ..plain.clone() };
    for (name, s) in [("plain", plain), ("all of it", outlined)] {
        for bend in [0.0, 0.1, 0.3, 0.6, 1.0] {
            let of = |i: usize| TextStyle { bend: if bend == 0.0 { 0.0 } else { bend + i as f32 * 1e-3 }, ..s.clone() };
            t.draw(&of(0), 1920, 1080);
            let one = |i: usize| {
                let begin = std::time::Instant::now();
                let f = t.draw(&of(i), 1920, 1080);
                (begin.elapsed(), (f.w, f.h))
            };
            // the quickest one, others may be busy
            println!("{name}, bend {bend}: {:?}", (0..30).map(one).min().unwrap());
        }
    }
}
