//! What a text wears besides its one colour, outline and shadow: more of them, glow, and a gradient or a picture in its letters.
//! The pictures are kept as the tables of LUTs are: shared in memory, once in a project file.
use crate::model::*;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::sync::Arc;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};

/// the longer side of a picture in letters
pub const FILL_SIDE: usize = 1024;
/// how many a file can bring, and how large one is as base64
const FILLS_MOST: usize = 32;
const FILL_LETTERS: usize = 4 << 20;

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Dress {
    pub fill: Fill,
    /// the first one is the closest to the letters
    pub around: Vec<Around>,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum Fill {
    /// the colour of the text
    #[default]
    Plain,
    /// from the colour of the text to this one. 0 degrees goes to the right, 90 down
    Gradient {
        to: [u8; 4],
        angle: f32,
    },
    Picture(FillPicture),
}

/// All lengths are pixels on a canvas 1080 high.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Around {
    pub on: bool,
    pub color: [u8; 4],
    pub what: AroundKind,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum AroundKind {
    /// around those before it
    Outline {
        wide: f32,
    },
    Shadow {
        soft: f32,
        far: f32,
        angle: f32,
    },
    Glow {
        size: f32,
        strength: f32,
    },
}

impl Around {
    pub const OUTLINE: Around = Around { on: true, color: [208, 48, 44, 255], what: AroundKind::Outline { wide: 8.0 } };
    pub const SHADOW: Around = Around { on: true, color: [0, 0, 0, 190], what: AroundKind::Shadow { soft: 4.0, far: 14.0, angle: 45.0 } };
    pub const GLOW: Around = Around { on: true, color: [70, 150, 230, 255], what: AroundKind::Glow { size: 40.0, strength: 1.5 } };

    pub fn is_outline(&self) -> bool {
        matches!(self.what, AroundKind::Outline { .. })
    }
    /// everything with a slider: name, value, most
    pub fn values(&mut self) -> Vec<(&'static str, &mut f32, f32)> {
        match &mut self.what {
            AroundKind::Outline { wide } => vec![("Width", wide, 40.0)],
            AroundKind::Shadow { soft, far, angle } => vec![("Softness", soft, 100.0), ("Distance", far, 100.0), ("Angle", angle, 360.0)],
            AroundKind::Glow { size, strength } => vec![("Size", size, 100.0), ("Strength", strength, 4.0)],
        }
    }
}

impl Dress {
    pub fn is_plain(&self) -> bool {
        self.fill == Fill::Plain && self.around.is_empty()
    }
    pub fn grow(&mut self, k: f32) {
        for a in &mut self.around {
            match &mut a.what {
                AroundKind::Outline { wide } => *wide *= k,
                AroundKind::Shadow { soft, far, .. } => (*soft, *far) = (*soft * k, *far * k),
                AroundKind::Glow { size, .. } => *size *= k,
            }
        }
    }
    pub(super) fn tidy(&mut self) {
        self.around.truncate(AROUND_MOST.most);
        for (_, v, most) in self.around.iter_mut().flat_map(|a| a.values()) {
            *v = if v.is_finite() { v.clamp(0.0, most) } else { 0.0 };
        }
        if let Fill::Gradient { angle, .. } = &mut self.fill {
            *angle = if angle.is_finite() { angle.clamp(0.0, 360.0) } else { 0.0 };
        }
    }
    /// The one before it of its kind. What is not an outline is always below all outlines.
    pub fn before(&self, i: usize) -> Option<usize> {
        let kind = self.around.get(i)?.is_outline();
        (0..i).rev().find(|j| self.around[*j].is_outline() == kind)
    }
    /// how wide all outlines are together
    pub fn outlines(&self) -> f32 {
        let wide = |a: &Around| if let AroundKind::Outline { wide } = a.what { wide } else { 0.0 };
        self.around.iter().filter(|a| a.on).map(wide).sum()
    }
    /// how far it goes beyond the text without it
    pub fn room(&self) -> f32 {
        let far = |a: &Around| match a.what {
            AroundKind::Outline { .. } => 0.0,
            AroundKind::Shadow { soft, far, .. } => far + soft * 1.5,
            AroundKind::Glow { size, .. } => size,
        };
        self.outlines() + self.around.iter().filter(|a| a.on).map(far).fold(0.0, f32::max)
    }
}

/// A picture in letters, in a file only its number.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(from = "u64", into = "u64")]
pub struct FillPicture {
    id: u64,
    /// None when the file did not have it
    pub picture: Option<Arc<Picture>>,
}
impl PartialEq for FillPicture {
    fn eq(&self, o: &FillPicture) -> bool {
        self.id == o.id && self.picture.is_some() == o.picture.is_some()
    }
}
impl From<u64> for FillPicture {
    fn from(id: u64) -> FillPicture {
        FillPicture { id, picture: None }
    }
}
impl From<FillPicture> for u64 {
    fn from(f: FillPicture) -> u64 {
        f.id
    }
}
impl From<Arc<Picture>> for FillPicture {
    fn from(p: Arc<Picture>) -> FillPicture {
        FillPicture { id: p.id, picture: Some(p) }
    }
}

/// made of a JPEG, and written as one in base64
#[derive(PartialEq, Debug)]
pub struct Picture {
    text: String,
    id: u64,
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<u8>,
}

impl Serialize for Picture {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.text)
    }
}

impl Picture {
    /// None when it is broken or too large
    pub fn from_jpeg(mut jpeg: Vec<u8>) -> Option<Picture> {
        jpeg.resize(jpeg.len().next_multiple_of(3), 0);
        let text = to_base64(&jpeg);
        let set = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB).set_max_width(FILL_SIDE).set_max_height(FILL_SIDE);
        let mut d = JpegDecoder::new_with_options(ZCursor::new(&jpeg), set);
        let rgb = d.decode().ok()?;
        let (w, h) = d.dimensions()?;
        (text.len() <= FILL_LETTERS && w * h > 0 && rgb.len() == w * h * 3).then(|| Picture { id: fnv(&jpeg), text, w, h, rgb })
    }
}

/// those of a file, a broken one is left out and does not take the project with it
pub(super) fn good_fills<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Arc<Picture>>, D::Error> {
    let all = Vec::<String>::deserialize(d)?;
    let good = all.into_iter().take(FILLS_MOST).filter(|t| t.len() <= FILL_LETTERS);
    Ok(good.filter_map(|t| Picture::from_jpeg(from_base64(&t)?)).map(Arc::new).collect())
}

fn picture(c: &mut Clip) -> Option<&mut FillPicture> {
    if let Kind::Text(TextStyle { dress: Dress { fill: Fill::Picture(f), .. }, .. }) = &mut c.kind { Some(f) } else { None }
}

impl Project {
    fn dresses(&self) -> impl Iterator<Item = &Dress> {
        let all = self.kept_tracks().flat_map(|t| &t.clips);
        all.filter_map(|c| if let Kind::Text(s) = &c.kind { Some(&s.dress) } else { None }).filter(|d| !d.is_plain())
    }
    /// Does a text wear something an older rustcut would forget?
    pub(super) fn dressed(&self) -> bool {
        self.dresses().next().is_some()
    }
    pub(super) fn needed_fills(&self) -> Vec<Arc<Picture>> {
        let all = self.dresses().filter_map(|d| if let Fill::Picture(f) = &d.fill { f.picture.clone() } else { None });
        all.map(|p| (p.id, p)).collect::<BTreeMap<_, _>>().into_values().take(FILLS_MOST).collect()
    }
    pub(super) fn unpack_fills(&mut self) {
        let all: BTreeMap<u64, Arc<Picture>> = std::mem::take(&mut self.fills).into_iter().map(|p| (p.id, p)).collect();
        self.everywhere(|p| {
            let texts = p.tracks.iter_mut().flat_map(|t| &mut t.clips).filter_map(picture);
            texts.filter(|f| f.picture.is_none()).for_each(|f| f.picture = all.get(&f.id).cloned());
        });
    }
}

#[cfg(feature = "testing")]
pub mod tests {
    use super::*;

    pub fn jpeg(rgb: [u8; 3], side: usize) -> Vec<u8> {
        use std::io::Write;
        let mut c = crate::media::ffmpeg();
        c.args([
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            &format!("{side}x{side}"),
            "-i",
            "pipe:0",
            "-q:v",
            "2",
            "-f",
            "mjpeg",
            "pipe:1",
        ]);
        let mut child = c.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(&rgb.repeat(side * side)).unwrap();
        child.wait_with_output().unwrap().stdout
    }

    #[test]
    fn a_picture_in_letters_is_in_the_project_once() {
        let pic = Arc::new(Picture::from_jpeg(jpeg([200, 40, 40], 32)).unwrap());
        assert_eq!((pic.w, pic.h), (32, 32));
        let mut p = Project::default();
        assert!(!p.text().unwrap().contains("dress"));
        let t = p.add_track(TrackKind::Video);
        for i in 0..5 {
            let id = p.id();
            let dress = Dress { fill: Fill::Picture(pic.clone().into()), around: vec![Around::GLOW, Around::OUTLINE] };
            p.tracks[t].clips.push(Clip::new(id, Kind::Text(TextStyle { dress, ..Default::default() }), i * 10, 10));
        }
        let text = p.text().unwrap();
        assert_eq!(text.matches(&pic.text[..]).count(), 1);
        assert!(text.contains(&format!("\"version\":{DRESSED}")));
        let q = Project::read(&text, "a").unwrap();
        assert!(q.fills.is_empty() && q.tracks == p.tracks);
        // a saved style brings its picture too
        let look = Project::read(&p.look_of(1).unwrap().text().unwrap(), "a").unwrap();
        assert!(matches!(&look.look().unwrap().kind, Kind::Text(s) if s.dress == q.dresses().next().cloned().unwrap()));
        // broken ones are only missing
        let q = Project::read(&text.replace(&pic.text[..], "AAAABBBB"), "a").unwrap();
        assert!(q.dresses().all(|d| matches!(&d.fill, Fill::Picture(f) if f.picture.is_none())));
        assert!(Picture::from_jpeg(jpeg([1, 2, 3], FILL_SIDE + 8)).is_none());
    }

    #[test]
    fn a_large_file_becomes_a_small_picture() {
        let d = crate::media::tests::dir("fill");
        let f = d.join("wide 100%d.png");
        crate::media::tests::make(&["-f", "lavfi", "-i", "color=0x2060A0:s=3000x1000", "-frames:v", "1"], &d.join("a.png"));
        std::fs::rename(d.join("a.png"), &f).unwrap();
        let p = crate::media::fill_picture(&f).unwrap();
        assert_eq!((p.w, p.h), (FILL_SIDE, 341));
        assert!(p.rgb[..3].iter().zip([0x20, 0x60, 0xa0]).all(|(a, b)| a.abs_diff(b) < 5), "{:?}", &p.rgb[..3]);
        std::fs::write(&f, "hello").unwrap();
        assert!(crate::media::fill_picture(&f).unwrap_err().contains("wide 100%d.png"));
        crate::media::tests::clear(&d);
    }

    #[test]
    fn what_a_stranger_writes_is_limited() {
        let wild = |what| Around { what, ..Around::GLOW };
        let mut d = Dress { fill: Fill::Gradient { to: [0; 4], angle: f32::NAN }, around: vec![Around::GLOW; 500] };
        d.around[0] = wild(AroundKind::Outline { wide: 1e9 });
        d.around[1] = wild(AroundKind::Shadow { soft: f32::INFINITY, far: -5.0, angle: 45.0 });
        d.tidy();
        assert_eq!((d.around.len(), d.room()), (AROUND_MOST.most, 80.0));
        assert_eq!((d.before(0), d.before(1), d.before(2)), (None, None, Some(1)));
    }
}
