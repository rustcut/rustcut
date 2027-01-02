//! The thread that people, things and footage each have to look through files: one of a kind, started when there is something to do.
use crate::lock::{Condvar, Mutex};
use std::time::Duration;

/// Lies under the same lock as what the thread works on.
pub(super) struct Hand {
    pub running: bool,
    /// rustcut is closed
    pub leaving: bool,
    /// the file with the model is not what it should be
    pub broken: bool,
}

impl Hand {
    pub const IDLE: Hand = Hand { running: false, leaving: false, broken: false };
}

pub(super) trait Works: Send + Sized + 'static {
    /// its lock, and what is told whenever there is something new to do or to see
    fn at() -> (&'static Mutex<Self>, &'static Condvar);
    fn hand(&mut self) -> &mut Hand;
    fn work();

    /// Only when it is not running.
    fn start(&mut self) {
        self.hand().running = true;
        std::thread::spawn(|| {
            let r = std::panic::catch_unwind(Self::work);
            let (shop, news) = Self::at();
            let mut s = shop.lock().unwrap();
            s.hand().running = false;
            // nobody may wait for something that never comes
            s.hand().broken |= r.is_err();
            news.notify_all();
        });
    }

    /// Stay until the thread has ended, or for three seconds without news of it.
    fn ended() {
        let (shop, news) = Self::at();
        let mut s = shop.lock().unwrap();
        while s.hand().running {
            let (next, late) = news.wait_timeout(s, Duration::from_secs(3)).unwrap();
            s = next;
            if late.timed_out() {
                return;
            }
        }
    }

    /// rustcut is closed. When this is over no ffmpeg of the thread runs any more, an update may be replacing it.
    fn leave() {
        let (shop, news) = Self::at();
        shop.lock().unwrap().hand().leaving = true;
        news.notify_all();
        Self::ended();
    }
}

/// Half of what the system counts are the real cores, and somebody goes on editing meanwhile.
pub(super) fn threads() -> usize {
    std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 12))
}
