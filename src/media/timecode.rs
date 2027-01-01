//! The time that a camera or a recorder wrote into its file, to put recordings next to each other without listening to them.
use crate::media::inside::{ask, is_video, number, ratio};
use std::path::Path;

/// The second of the day at which a recording begins, exact to a picture of that camera. None when the file does not say, or says
/// midnight sharp: that is what all those write that have no clock.
pub fn timecode(path: &Path) -> Option<f64> {
    began(path).map(|b| b.0)
}

/// The same, and whether its clock leaves out numbers to stay with the real one.
pub fn began(path: &Path) -> Option<(f64, bool)> {
    let (j, _) = ask(path, &["-show_format", "-show_streams"]).ok()?;
    let streams = j["streams"].as_array().cloned().unwrap_or_default();
    let all = || std::iter::once(&j["format"]).chain(&streams);
    let tag = |name: &str| all().flat_map(|o| o["tags"].as_object()).flatten().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v);
    let video = streams.iter().find(|s| is_video(s));
    let fps = video.and_then(|v| ratio(&v["avg_frame_rate"]).or(ratio(&v["r_frame_rate"]))).unwrap_or(25.0);
    // recorders count samples since midnight
    let samples = tag("time_reference").and_then(|v| number(v));
    let hz = streams.iter().find_map(|s| number(&s["sample_rate"])).filter(|hz| *hz > 0.0);
    let code = || {
        let text = tag("timecode")?.as_str()?;
        Some((seconds(text, fps)?, text.contains([';', '.'])))
    };
    samples.zip(hz).map(|(n, hz)| (n / hz, false)).or_else(code).filter(|(s, _)| *s > 0.0 && *s < 2e5)
}

/// "10:20:30:12" in seconds. Behind a semicolon stand frames that leave out some numbers, so that 29.97 a second stay on the clock.
fn seconds(text: &str, fps: f64) -> Option<f64> {
    let drops = text.contains([';', '.']);
    let n: Vec<i64> = text.trim().split([':', ';', '.']).map(|n| n.parse::<u32>().ok().map(i64::from)).collect::<Option<_>>()?;
    let [h, m, s, f] = n[..] else { return None };
    let base = fps.round().max(1.0) as i64;
    let minutes = h * 60 + m;
    let left_out = if drops && (fps - base as f64).abs() > 0.001 { base / 15 * (minutes - minutes / 10) } else { 0 };
    Some(((minutes * 60 + s) * base + f - left_out) as f64 / fps)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::tests::{clear, counter, dir, make};

    #[test]
    fn a_timecode_is_a_time_of_the_day() {
        assert_eq!(seconds("01:00:00:12", 25.0), Some(3600.48));
        let ntsc = 30000.0 / 1001.0;
        assert!((seconds("01:00:00;00", ntsc).unwrap() - 3600.0).abs() < 0.004);
        assert!((seconds("10:00:00;00", ntsc).unwrap() - 36000.0).abs() < 0.04);
        assert!((seconds("01:00:00:00", ntsc).unwrap() - 3603.6).abs() < 1e-6);
        assert!((seconds("01:00:00;00", 2.0 * ntsc).unwrap() - 3600.0).abs() < 0.004);
        for bad in ["", "12", "a:b:c:d", "1:2:3", "1:2:3:4:5"] {
            assert_eq!(seconds(bad, 25.0), None, "{bad}");
        }
    }

    #[test]
    fn files_say_when_they_began() {
        let d = dir("timecode");
        let film = |code: &str, name: &str| {
            let out = d.join(name);
            let from = counter("25", 25);
            let from: Vec<&str> = from.iter().map(|s| s.as_str()).chain(["-timecode", code]).collect();
            make(&from, &out);
            timecode(&out)
        };
        assert_eq!(film("10:20:30:05", "a.mp4"), Some(37230.2));
        assert_eq!(film("00:00:00:00", "b.mov"), None);
        let wav = d.join("c.wav");
        let tone = "sine=d=1:r=48000";
        make(&["-f", "lavfi", "-i", tone, "-write_bext", "1", "-metadata", "time_reference=1728012000"], &wav);
        assert_eq!(timecode(&wav), Some(36000.25));
        clear(&d);
    }
}
