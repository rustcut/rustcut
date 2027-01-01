//! A plugin of somebody else as an effect in the mixer. It runs in another process, see plugins/.
use crate::audio::*;
use crate::model::*;
use crate::plugins::{self, AHEAD, Hold, No};
use std::collections::{BTreeMap, VecDeque};

/// chunks in a second, so long one may be too slow
const LOOKS: u32 = SR as u32 / CHUNK as u32;
/// Two seconds in which it does not count when it is slow: it begins, or works out what a change needs.
const GRACE: u32 = 2 * LOOKS;
/// After so many chunks it is quiet when most of them were missing, and heard again when less than a quarter is. A second of that
/// would be a stutter.
const SHORT: u32 = LOOKS / 4;

pub struct PluginDsp {
    /// what it should be told, from the project
    pub state: Option<PluginState>,
    pub turned: Vec<(u32, f32)>,
    /// see `Effect::settings`
    pub settings: u64,
    /// where the next chunk is
    pub at: plugins::Moment,
    /// where it is, for the window of the plugin
    pub seat: Option<plugins::Seat>,
    /// what it knows of that already, and with which chunk it was told
    told: BTreeMap<u32, (f32, u32)>,
    /// None before the first chunk, and when it is worth looking again
    hold: Option<Result<Hold, No>>,
    /// what was handed out and is not back
    out: VecDeque<Option<u32>>,
    /// what came back, the newest last. None where it did not.
    back: VecDeque<Option<Chunk>>,
    /// samples it was late with the last one that did
    delay: u32,
    /// for the end, when nobody says any more which one it is
    of: Option<Plugin>,
    /// the state with which it did not work, only another one is worth trying again
    tried: Option<u64>,
    works: bool,
    /// nobody has said yet that it is missing
    asks: bool,
    dry: VecDeque<Chunk>,
    /// the last sample that was heard, whether the plugin was in it, and what is left of the step between the two
    last: (Frame, bool),
    step: Frame,
    /// chunks since it is there, how many of them did not come in time, and with how many of these it said that it could not
    seen: (u32, u32, u32),
    /// the first two of these since a moment ago, and that it is quiet because of them
    short: (u32, u32),
    rests: bool,
    /// chunks it has been quiet for when that counted
    rested: u32,
    /// the settings it had in the last chunk, and chunks until it counts again when it is slow
    known: u64,
    grace: u32,
    /// it was in that time when `seen` began
    excused: bool,
    /// see `plugins::tries`
    tries: u32,
}

impl PluginDsp {
    pub fn late(p: &Plugin) -> usize {
        if !p.here() {
            return 0;
        }
        AHEAD + p.delay.div_ceil(CHUNK as u32) as usize
    }

    pub fn new(_: &Plugin, _: i64) -> PluginDsp {
        PluginDsp {
            state: None,
            turned: vec![],
            settings: 0,
            at: plugins::Moment::NONE,
            seat: None,
            told: BTreeMap::new(),
            hold: None,
            out: VecDeque::new(),
            back: VecDeque::new(),
            delay: 0,
            of: None,
            tried: None,
            works: false,
            asks: true,
            dry: VecDeque::new(),
            last: ([0.0; 2], false),
            step: [0.0; 2],
            seen: (0, 0, 0),
            short: (0, 0),
            rests: false,
            rested: 0,
            known: 0,
            grace: GRACE,
            excused: true,
            tries: plugins::tries(),
        }
    }
    fn state_id(&self) -> Option<u64> {
        self.state.as_ref().map(PluginState::id)
    }

    fn is_changed(&mut self) -> bool {
        let changed = std::mem::replace(&mut self.known, self.settings) != self.settings;
        if changed {
            (self.grace, self.excused) = (GRACE, true);
        }
        changed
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
        if matches!(self.hold, Some(Err(No::Broken(_) | No::Errs))) && self.tried != self.state_id() {
            self.hold = None;
        }
        let changed = self.is_changed();
        // somebody has pressed Play or wants it to be tried again, or it may be fast enough like this
        let again = std::mem::replace(&mut self.tries, plugins::tries()) != self.tries;
        if again && matches!(self.hold, Some(Err(_))) || changed && self.hold.as_ref().is_some_and(|h| h.as_ref().err() == Some(&No::Slow))
        {
            self.hold = None;
        }
        match &self.hold {
            Some(Ok(h)) => {
                if h.tell(self.state.as_ref()) {
                    self.told.clear();
                }
                // Only what it has never seen: many work something out again with each value, and would never get done.
                let lost = h.lost();
                self.told.values_mut().filter(|t| lost.contains(&t.1)).for_each(|t| t.0 = f32::NAN);
            }
            Some(Err(_)) => {}
            None => {
                self.told.clear();
                (self.grace, self.seen, self.short, self.rests, self.rested) = (GRACE, (0, 0, 0), (0, 0), false, 0);
                let slow = plugins::hurries() && plugins::is_slow(&p.of.id, self.settings);
                let new = if slow { Err(No::Slow) } else { plugins::hold(p, self.state.as_ref(), &self.turned, self.seat) };
                let new = new.and_then(|h| self.prepared(h));
                if let Err(no) = &new {
                    PluginDsp::missing(p, no);
                }
                self.hold = Some(new);
            }
        }
    }

    /// It has the values from the project and has got over them before the first sound, or that would be cut where it is started
    /// again for a new delay. Only when there is time.
    fn prepared(&self, h: Hold) -> Result<Hold, No> {
        if !plugins::hurries() {
            h.prepare(&self.turned)?;
        }
        Ok(h)
    }

    /// Whoever has time to wait must not go on without it.
    fn missing(p: &Plugin, why: &No) {
        if plugins::hurries() {
            return;
        }
        plugins::fail(p, why.says(p.of.name));
    }

    pub fn run(&mut self, p: &Plugin, _: &Levels, buf: &mut Chunk) -> Work {
        let late = PluginDsp::late(p);
        if late == 0 {
            if std::mem::take(&mut self.asks) {
                PluginDsp::missing(p, &No::Missing);
                if plugins::hurries() {
                    plugins::does_not_work(p, self.state_id(), No::Missing.says(p.of.name));
                }
            }
            return NO_WORK;
        }
        let room = ((late - AHEAD) * CHUNK) as u32;
        self.of = Some(*p);
        self.dry.push_back(*buf);
        let dry = if self.dry.len() > late { self.dry.pop_front().unwrap() } else { [[0.0; 2]; CHUNK] };

        self.look(p);
        let told = &self.told;
        let new: Vec<(u32, f32)> = self.turned.iter().copied().filter(|(id, v)| told.get(id).map(|t| t.0) != Some(*v)).collect();
        let handed = self.plug().map(|h| h.hand_at(buf, &new, self.at));
        if let Some(k) = handed {
            self.told.extend(new.into_iter().map(|(id, v)| (id, (v, k))));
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
                Ok((c, delay)) => {
                    self.count(p, true);
                    self.is_late(p, delay, room);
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
        let wait = room.saturating_sub(self.delay) as usize;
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
        let wet = wet.filter(|_| !self.rests);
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
    /// Later than there is `room` for in the mix: the player hears that the project has to know, an export must not go on.
    fn is_late(&mut self, p: &Plugin, delay: u32, room: u32) {
        let new = std::mem::replace(&mut self.delay, delay) != delay;
        if !plugins::hurries() {
            if delay > room {
                PluginDsp::does_not_fit(p);
            }
        } else if let (true, Some(seat)) = (delay > room && (new || !self.works), self.seat) {
            plugins::is_later(seat, p, self.state_id(), delay);
        }
        if !std::mem::replace(&mut self.works, true) && plugins::hurries() {
            plugins::works(p, self.state_id());
        }
    }
    fn does_not_fit(p: &Plugin) {
        plugins::fail(
            p,
            tf!(
                "The plugin {} changed its delay during the export, so its sound would no longer be in sync. It helps to keep the values that change its delay the same",
                p.of.name
            ),
        );
    }
    fn gone(&mut self, why: Option<No>) {
        self.works = false;
        self.hold = why.map(Err);
        self.out.iter_mut().for_each(|k| *k = None);
    }

    fn went_wrong(&mut self, p: &Plugin, why: No) {
        match why {
            No::Loads | No::Errs if plugins::hurries() => {
                if why == No::Errs {
                    self.seen.2 += 1;
                    // nobody knows what it has looked at before it said that
                    self.told.values_mut().for_each(|t| t.0 = f32::NAN);
                }
                if self.plug().is_some_and(|h| h.state().is_ok()) {
                    self.count(p, false);
                }
            }
            // somebody may say yes, or add it, while it plays
            No::Stranger | No::Missing if plugins::hurries() => {
                if why == No::Missing {
                    plugins::does_not_work(p, self.state_id(), why.says(p.of.name));
                }
                self.seen.0 += 1;
                if self.seen.0 >= LOOKS {
                    self.seen = (0, 0, 0);
                    self.gone(None);
                }
            }
            why => {
                PluginDsp::missing(p, &why);
                // one that has crashed may be there again
                let again = plugins::hurries() && self.plug().is_some_and(|h| h.died());
                if !again && plugins::hurries() && matches!(why, No::Broken(_)) {
                    self.tried = self.state_id();
                    plugins::does_not_work(p, self.tried, why.says(p.of.name));
                }
                self.gone((!again).then_some(why));
            }
        }
    }

    fn is_slow(&mut self, p: &Plugin) {
        plugins::too_slow(p, self.settings);
        self.gone(Some(No::Slow));
    }
    fn count(&mut self, p: &Plugin, came: bool) {
        #[cfg(feature = "testing")]
        COUNTED.with_borrow_mut(|all| all.push((came, self.rests)));
        if self.seen.0 == 0 {
            self.excused = self.grace > 0;
        }
        self.grace = self.grace.saturating_sub(1);
        self.short = (self.short.0 + 1, self.short.1 + !came as u32);
        if self.short.0 >= SHORT {
            self.rests = plugins::hurries() && self.short.1 > if self.rests { SHORT / 4 } else { SHORT / 2 };
            self.short = (0, 0);
        }
        self.rested = if self.rests && self.grace == 0 { self.rested + 1 } else { 0 };
        // not late enough for the second below, but nobody has heard it for as long
        if self.rested >= LOOKS {
            return self.is_slow(p);
        }
        self.seen = (self.seen.0 + 1, self.seen.1 + !came as u32, self.seen.2);
        if self.seen.0 >= LOOKS {
            if plugins::hurries() && self.seen.1 <= LOOKS / 4 {
                plugins::keeps_up(&p.of.id, self.settings);
            }
            if plugins::hurries() && self.seen.1 > LOOKS / 2 {
                if self.seen.2 > self.seen.1 / 2 {
                    self.tried = self.state_id();
                    plugins::does_not_work(p, self.tried, No::Errs.says(p.of.name));
                    self.gone(Some(No::Errs));
                } else if !self.excused {
                    self.is_slow(p);
                }
            }
            self.seen = (0, 0, 0);
        }
    }
}

#[cfg(feature = "testing")]
thread_local! {
    /// for each chunk whether it came in time, and whether it was quiet then
    pub static COUNTED: std::cell::RefCell<Vec<(bool, bool)>> = const { std::cell::RefCell::new(vec![]) };
}

/// In an export it is asked once more at the end, or a change in the last moment would go unseen.
impl Drop for PluginDsp {
    fn drop(&mut self) {
        let Some(p) = self.of.filter(|_| !plugins::hurries() && !std::thread::panicking()) else { return };
        let room = (PluginDsp::late(&p).saturating_sub(AHEAD) * CHUNK) as u32;
        if self.plug().is_some_and(|h| h.delay().is_ok_and(|d| d > room)) {
            PluginDsp::does_not_fit(&p);
        }
    }
}

#[test]
fn one_that_was_quiet_is_heard_again_or_somebody_is_told() {
    // after a change nothing comes for 1.6 seconds, then every so manieth chunk is late
    let after = |late: fn(u32) -> bool| {
        let p = Plugin::new("clap:counted", "Counted", "");
        let mut d = PluginDsp::new(&p, 0);
        plugins::hurry(std::time::Duration::ZERO);
        (0..LOOKS * 8 / 5).for_each(|_| d.count(&p, false));
        assert!(d.rests);
        let quiet = (0..LOOKS * 5).take_while(|k| {
            d.count(&p, !late(*k));
            d.rests && d.hold.is_none()
        });
        (quiet.count() as f32 / LOOKS as f32, matches!(d.hold, Some(Err(No::Slow))))
    };
    let (secs, off) = after(|k| k % 20 == 0);
    assert!(secs < 0.6 && !off, "{secs} s, {off}");
    let (secs, off) = after(|k| k % 5 < 2);
    assert!(secs < 1.6 && off, "{secs} s, {off}");
}

#[test]
fn a_change_is_excused_wherever_the_count_is() {
    for before in (0..LOOKS).step_by(20) {
        let p = Plugin::new("clap:changed", "Changed", "");
        let mut d = PluginDsp::new(&p, 0);
        plugins::hurry(std::time::Duration::ZERO);
        (0..GRACE + LOOKS + before).for_each(|_| d.count(&p, true));
        d.settings = 1;
        d.is_changed();
        (0..LOOKS * 3 / 2).for_each(|_| d.count(&p, false));
        assert!(d.hold.is_none(), "{before} chunks into a second");
    }
}
