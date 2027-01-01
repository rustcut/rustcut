use crate::model::*;
use std::collections::BTreeSet;

impl Project {
    /// Show another file in these clips. Place, length, effects, keyframes and transitions stay, and sound follows when the new file has some.
    /// `same_part` keeps the moment they start at, otherwise the file shows from its beginning. Returns the clips that became shorter.
    pub fn replace(&mut self, ids: &BTreeSet<Id>, media: Id, same_part: bool) -> Result<BTreeSet<Id>, String> {
        let m = self.media(media).ok_or(t!("this file is not in the project"))?.clone();
        if let Some(why) = self.refuses(media) {
            return Err(t!(why).to_lowercase());
        }
        // separated sound of the same file goes along with its picture
        let mut all = ids.clone();
        for c in ids.iter().filter_map(|id| self.clip(*id)).filter(|c| c.group.is_some()) {
            let sound = |o: &&Clip| o.group == c.group && o.kind == c.kind;
            all.extend(self.tracks.iter().filter(|t| t.kind == TrackKind::Audio).flat_map(|t| &t.clips).filter(sound).map(|c| c.id));
        }
        let (fps, mut shorter, mut done, mut why) = (self.fps, BTreeSet::new(), 0, t!("this clip is locked"));
        for id in all {
            let Some((t, i)) = self.edit(id) else { continue };
            let picture = self.tracks[t].kind == TrackKind::Video;
            let c = &mut self.tracks[t].clips[i];
            if !matches!(c.kind, Kind::Media(_)) {
                why = t!("a text has no file to replace");
                continue;
            }
            if if picture { !m.video } else { !m.audio } {
                why = if picture { t!("a sound can't take the place of a picture") } else { t!("the new file has no sound") };
                continue;
            }
            if m.is_line() && !c.takes.is_empty() {
                why = t!("a compound clip can't be a take");
                continue;
            }
            let (take, was) = (c.take(), c.src_in);
            c.kind = Kind::Media(media);
            done += 1;
            if c.sound as usize >= m.sounds.len() {
                (c.sound, c.side) = (0, Channel::Both);
            }
            if !same_part {
                c.move_source(-c.src_in);
            }
            if m.still {
                (c.src_in, c.speed, c.reverse, c.freeze, c.ramp) = (0.0, 1.0, false, false, None);
                c.params.remove(&Param::Time);
                c.took(take, media, was, fps);
                continue;
            }
            // the same part can be past the end of the new file, then it shows what comes before that
            let fits = c.back_into(m.dur, fps);
            if fits < c.len {
                c.len = fits.max(1);
                c.fade_in = c.fade_in.min(c.len);
                c.fade_out = c.fade_out.min(c.len - c.fade_in);
                if let Some(t) = &mut c.trans {
                    t.len = t.len.min(c.len);
                }
                shorter.insert(id);
            }
            c.took(take, media, was, fps);
        }
        if done == 0 { Err(why.into()) } else { Ok(shorter) }
    }

    pub fn users(&self, media: Id) -> BTreeSet<Id> {
        self.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.kind == Kind::Media(media)).map(|c| c.id).collect()
    }
}
