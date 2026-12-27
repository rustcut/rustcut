//! A plugin of somebody else as an effect in the mixer. It runs in another process, see plugins/.
use crate::audio::*;
use crate::model::*;
use crate::plugins::{self, AHEAD, Hold, No};
use std::collections::{BTreeMap, VecDeque};

/// chunks in a second, so long one may be too slow
const LOOKS: u32 = SR as u32 / CHUNK as u32;

pub struct PluginDsp {
    /// what it should be told, from the project
    pub state: Option<PluginState>,
    pub turned: Vec<(u32, f32)>,
    /// where it is, for the window of the plugin
    pub seat: Option<plugins::Seat>,
    /// what it knows of that already
    told: BTreeMap<u32, f32>,
    /// None before the first chunk, and when it is worth looking again
    hold: Option<Result<Hold, No>>,
    /// what was handed out and is not back
    out: VecDeque<Option<u32>>,
    /// what came back, the newest last. None where it did not.
    back: VecDeque<Option<Chunk>>,
    dry: VecDeque<Chunk>,
    /// the last sample that was heard, whether the plugin was in it, and what is left of the step between the two
    last: (Frame, bool),
    step: Frame,
    /// chunks since it is there, and how many of them did not come in time
    seen: (u32, u32),
}

impl PluginDsp {
    pub fn late(p: &Plugin) -> usize {
        AHEAD + p.delay.div_ceil(CHUNK as u32) as usize
    }

    pub fn new(_: &Plugin, _: i64) -> PluginDsp {
        PluginDsp {
            state: None,
            turned: vec![],
            seat: None,
            told: BTreeMap::new(),
            hold: None,
            out: VecDeque::new(),
            back: VecDeque::new(),
            dry: VecDeque::new(),
            last: ([0.0; 2], false),
            step: [0.0; 2],
            seen: (0, 0),
        }
    }

    /// has one that suits what the project says now
    fn look(&mut self, p: &Plugin) {
        // one that somebody has let go of is as the state has it, and only a new plugin knows how that is
        if self.told.keys().any(|id| !self.turned.iter().any(|t| t.0 == *id)) {
            self.told.clear();
            if self.plug().is_some() {
                self.gone(None);
            }
        }
        match &self.hold {
            Some(Ok(h)) => h.tell(self.state.as_ref()),
            Some(Err(_)) => {}
            None => {
                self.told.clear();
                let new = plugins::hold(p, self.state.as_ref(), &self.turned, self.seat);
                if let Err(no) = &new {
                    PluginDsp::missing(p, no);
                }
                self.hold = Some(new);
            }
        }
    }

    /// Whoever has time to wait must not go on without it.
    fn missing(p: &Plugin, why: &No) {
        if plugins::hurries() {
            return;
        }
        plugins::fail(why.says(&p.of.name));
    }

    pub fn run(&mut self, p: &Plugin, _: &Levels, buf: &mut Chunk) -> Work {
        let late = PluginDsp::late(p);
        self.dry.push_back(*buf);
        let dry = if self.dry.len() > late { self.dry.pop_front().unwrap() } else { [[0.0; 2]; CHUNK] };

        self.look(p);
        let told = &self.told;
        let new: Vec<(u32, f32)> = self.turned.iter().copied().filter(|(id, v)| told.get(id) != Some(v)).collect();
        let handed = self.plug().map(|h| h.hand(buf, &new));
        if handed.is_some() {
            self.told.extend(new);
        }
        self.out.push_back(handed);
        if self.out.len() > AHEAD {
            let k = self.out.pop_front().unwrap();
            let got = match (&self.hold, k) {
                (Some(Ok(h)), Some(k)) => h.take(k),
                (Some(Err(no)), _) => Err(no.clone()),
                _ => Err(No::Loads),
            };
            let came = match got {
                Ok(c) => {
                    self.count(p, true);
                    Some(c)
                }
                Err(why) => {
                    self.went_wrong(p, why);
                    None
                }
            };
            self.back.push_back(came);
        }

        // `delay` samples behind what went in is what the plugin made of it. The rest up to whole chunks we wait ourselves.
        let delay = self.plug().map_or(Ok(0), |h| h.state()).unwrap_or(0) as usize;
        let wait = ((late - AHEAD) * CHUNK).saturating_sub(delay);
        let (whole, rest) = (wait / CHUNK, wait % CHUNK);
        while self.back.len() > (late - AHEAD) + 2 {
            self.back.pop_front();
        }
        let nth = |i: usize| self.back.len().checked_sub(1 + i).map_or(Some([[0.0; 2]; CHUNK]), |i| self.back[i]);
        let wet = match (nth(whole), if rest > 0 { nth(whole + 1) } else { Some([[0.0; 2]; CHUNK]) }) {
            (Some(new), Some(old)) => {
                let mut c = [[0.0; 2]; CHUNK];
                c[..rest].copy_from_slice(&old[CHUNK - rest..]);
                c[rest..].copy_from_slice(&new[..CHUNK - rest]);
                Some(c)
            }
            _ => None,
        };
        let now = wet.unwrap_or(dry);
        // from one to the other without a click
        if wet.is_some() != self.last.1 {
            self.step = [0, 1].map(|c| self.last.0[c] - now[0][c]);
        }
        *buf = now;
        if self.step != [0.0; 2] {
            for (i, v) in buf.iter_mut().enumerate() {
                let x = (1.0 - i as f32 / CHUNK as f32).powi(2);
                *v = [v[0] + self.step[0] * x, v[1] + self.step[1] * x];
            }
            self.step = [0.0; 2];
        }
        self.last = (buf[CHUNK - 1], wet.is_some());
        NO_WORK
    }

    fn plug(&self) -> Option<&Hold> {
        self.hold.as_ref()?.as_ref().ok()
    }
    fn gone(&mut self, why: Option<No>) {
        self.hold = why.map(Err);
        self.out.iter_mut().for_each(|k| *k = None);
    }

    fn went_wrong(&mut self, p: &Plugin, why: No) {
        match why {
            No::Loads if plugins::hurries() => {
                // it may never see what was turned in a chunk that it leaves out
                self.told.values_mut().for_each(|v| *v = f32::NAN);
                if self.plug().is_some_and(|h| h.state().is_ok()) {
                    self.count(p, false);
                }
            }
            // somebody may say yes, or add it, while it plays
            No::Stranger | No::Missing if plugins::hurries() => {
                self.seen.0 += 1;
                if self.seen.0 >= LOOKS {
                    self.seen = (0, 0);
                    self.gone(None);
                }
            }
            why => {
                PluginDsp::missing(p, &why);
                // one that has crashed may be there again
                let again = plugins::hurries() && matches!(why, No::Broken(_)) && self.plug().is_some();
                self.gone((!again).then_some(why));
            }
        }
    }

    fn count(&mut self, p: &Plugin, came: bool) {
        self.seen = (self.seen.0 + 1, self.seen.1 + !came as u32);
        if self.seen.0 >= LOOKS {
            if plugins::hurries() && self.seen.1 > LOOKS / 2 {
                plugins::too_slow(&p.of.id, &p.of.name);
                self.gone(Some(No::Off));
            }
            self.seen = (0, 0);
        }
    }
}
