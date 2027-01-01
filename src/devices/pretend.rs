//! Devices that are not there, for looking at the window without any. A debug build reads them from the file or pipe
//! RUSTCUT_DEVICES, one line for each thing: `came 1 midi nanoKONTROL2`, `gone 1`, `midi 1 b0 07 40`, `wheel 1 RING JOG BUTTONS`,
//! `pad 1 south 1`, `pad 1 lx -0.5`, `locked 2 wheel ShuttleXpress`, `wait 0.1`.
use super::{Feed, Kind, Move, Trouble, midi, pad::STICKS, wheel::Report};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};

pub fn open(feed: Feed) {
    let Some(path) = std::env::var_os("RUSTCUT_DEVICES") else { return };
    std::thread::spawn(move || {
        let Ok(file) = std::fs::File::open(path) else { return };
        let mut wheels = HashMap::new();
        for l in BufReader::new(file).lines().map_while(Result::ok).take_while(|_| !feed.over()) {
            line(&feed, &l, &mut wheels);
        }
    });
}

pub(super) fn line(feed: &Feed, line: &str, wheels: &mut HashMap<u64, Report>) -> Option<()> {
    let w: Vec<&str> = line.split_whitespace().collect();
    if let ["wait", secs] = w[..] {
        std::thread::sleep(std::time::Duration::from_secs_f32(secs.parse().ok()?));
        return Some(());
    }
    let (&what, id) = (w.first()?, w.get(1)?.parse().ok()?);
    let rest = &w[2..];
    match what {
        "came" | "locked" | "taken" => {
            let kind = match *rest.first()? {
                "midi" => Kind::Midi,
                "pad" => Kind::Pad,
                _ => Kind::Wheel,
            };
            let trouble = [("locked", Trouble::Locked), ("taken", Trouble::Taken)].into_iter().find(|t| t.0 == what).map(|t| t.1);
            feed.came(id, kind, &rest[1..].join(" "), trouble);
            if kind == Kind::Pad {
                STICKS.iter().for_each(|s| feed.did(id, *s, Move::Push(0.0))); // as the real ones do
            }
        }
        "gone" => feed.gone(id),
        "midi" => {
            let bytes: Vec<u8> = rest.iter().filter_map(|b| u8::from_str_radix(b, 16).ok()).collect();
            midi::packet(&bytes, |m| midi::message(m).into_iter().for_each(|(c, v)| feed.did(id, c, v)));
        }
        "wheel" => {
            let n = |i: usize| rest.get(i)?.parse::<i32>().ok();
            let now = Report { ring: n(0)? as i8, jog: n(1)? as u8, buttons: n(2)? as u16 };
            now.tell(wheels.insert(id, now), feed, id);
        }
        "pad" => {
            let (name, at) = (format!("pad {}", rest.first()?), rest.get(1)?.parse::<f32>().ok()?);
            let down = if at > 0.0 { Move::Down } else { Move::Up };
            feed.did(id, name.clone(), if STICKS.contains(&&*name) { Move::Push(at) } else { down });
        }
        _ => return None,
    }
    Some(())
}
