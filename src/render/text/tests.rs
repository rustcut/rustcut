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
    for behind in [Behind::BOX, Behind::ROUND, Behind::LINES, Behind::BUBBLE, Behind::MARKER, Behind::UNDERLINE] {
        let mut p =
            title(TextStyle { text: "Two lines\nof it".into(), size: 150.0, back: Some([70, 90, 230, 255]), behind, ..Default::default() });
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
