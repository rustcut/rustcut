//! One click on a hole in speech, and it sounds like the room.
use crate::audio::{room, write_all};
use crate::media::probe;
use crate::model::*;
use crate::ui::{Editor, Msg};

impl Editor {
    /// what the command means: the marked range, or the holes at the selected clips or the playhead
    pub fn holes(&self) -> Result<Vec<Hole>, &'static str> {
        let p = &self.p;
        let speaks = |t: &usize, r: (i64, i64)| p.tracks[*t].clips.iter().any(|c| c.start < r.1 && c.end() > r.0 && p.sounds(c));
        if let Some(r) = p.range {
            let on: Vec<usize> =
                if self.sel.is_empty() { (0..p.tracks.len()).collect() } else { p.tracks_of(&self.sel).into_iter().collect() };
            let on: Vec<usize> = on.into_iter().filter(|t| !p.tracks[*t].lock && speaks(t, r)).collect();
            match on[..] {
                [] => {}
                [t] => return Ok(p.hole(t, r).into_iter().collect()),
                _ => return Err("Several tracks have sound in the marked range. Select the clip with the voice first"),
            }
        }
        let found = p.holes(&self.sel, self.head());
        if found.is_empty() {
            return Err("There is no gap here. Right click a gap between two clips, or mark the part that should be quiet");
        }
        Ok(found)
    }

    /// Make the noise in the background, write it next to the project like a recording, and lay it into the holes.
    pub fn fill_room(&mut self, holes: Vec<Hole>) {
        let (p, bank, dir) = (self.p.clone(), self.bank.clone(), self.recordings());
        self.spawn(move || {
            let make = |h: Hole| {
                let (sound, channels) = room(&p, &bank, &h)?;
                Ok((h, probe(&write_all(&sound, channels, &dir, "Room")?)?))
            };
            let made: Vec<Result<(Hole, Media), String>> = holes.into_iter().map(make).collect();
            Msg::Do(Box::new(move |ed| {
                let mut new = vec![];
                for m in made {
                    let (h, m) = match m {
                        Ok(m) => m,
                        Err(e) => {
                            ed.complain(e);
                            continue;
                        }
                    };
                    // it was made for these clips, and they may be somewhere else by now
                    let still =
                        p.find(h.like).zip(ed.p.find(h.like)).is_some_and(|((a, _), (b, _))| p.tracks[a].clips == ed.p.tracks[b].clips);
                    if !still && new.is_empty() {
                        let _ = std::fs::remove_file(&m.path);
                        ed.say("The clips have changed in the meantime, try again");
                        return;
                    }
                    let media = ed.adopt(m);
                    new.extend(ed.edit().fill_hole(&h, media));
                }
                if !new.is_empty() {
                    ed.edit().range = None;
                    ed.sel = new.into_iter().collect();
                }
            }))
        });
    }
}
