use crate::lock::{Condvar, Mutex};
use crate::media::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// the last picture that was decoded for a clip
struct Shown {
    proxy: Arc<Proxy>,
    i: usize,
    frame: Arc<Frame>,
    used: Instant,
}

#[derive(Default)]
struct Desk {
    want: Vec<(u64, Arc<Proxy>, usize)>,
    have: HashMap<u64, Shown>,
    /// the clips it is decoding for right now
    busy: Vec<u64>,
    /// somebody went away without the right picture
    late: bool,
    over: bool,
}

/// Decodes pictures of proxies on threads of its own. For every clip only the newest wish counts.
pub(super) struct Reader(Arc<(Mutex<Desk>, Condvar)>, bool);

impl Reader {
    /// With `many` on screen at once nobody waits for a single one: they are there for the next picture of the window.
    pub fn new(many: bool, news: Option<News>) -> Reader {
        let desk = Arc::new((Mutex::new(Desk::default()), Condvar::new()));
        for _ in 0..if many { 3 } else { 1 } {
            let (me, news) = (desk.clone(), news.clone());
            std::thread::spawn(move || {
                let mut d = me.0.lock().unwrap();
                loop {
                    // one at a time for each clip, or an older picture could come after a newer one
                    let next = |d: &Desk| d.want.iter().position(|w| !d.busy.contains(&w.0));
                    d = me.1.wait_while(d, |d| next(d).is_none() && !d.over).unwrap();
                    let Some(n) = next(&d).filter(|_| !d.over) else { return };
                    let (clip, proxy, i) = d.want.remove(n);
                    d.busy.push(clip);
                    drop(d);
                    let frame = proxy.picture(i);
                    d = me.0.lock().unwrap();
                    if let Some(at) = d.busy.iter().position(|b| *b == clip) {
                        d.busy.swap_remove(at);
                    }
                    if let Some(f) = frame {
                        d.have.insert(clip, Shown { proxy, i, frame: Arc::new(f), used: Instant::now() });
                    }
                    me.1.notify_all();
                    if std::mem::take(&mut d.late)
                        && let Some(news) = &news
                    {
                        drop(d);
                        news();
                        d = me.0.lock().unwrap();
                    }
                }
            });
        }
        Reader(desk, many)
    }

    /// Picture `i`, or the one before it when this takes longer than the window should wait.
    /// The bool says whether it is the right one.
    pub fn get(&self, clip: u64, proxy: &Arc<Proxy>, i: usize) -> Option<(Arc<Frame>, bool)> {
        let there = |d: &Desk| d.have.get(&clip).is_some_and(|s| s.i == i && Arc::ptr_eq(&s.proxy, proxy));
        let mut d = self.0.0.lock().unwrap();
        d.want.retain(|w| w.0 != clip);
        if !there(&d) {
            d.want.push((clip, proxy.clone(), i));
            self.0.1.notify_all();
            // Mostly it is there after one or two milliseconds. That is a whole refresh earlier than looking again.
            // With nothing at all to show a clip would flash black, so that is worth a longer wait.
            let old = d.have.get(&clip).is_some_and(|s| Arc::ptr_eq(&s.proxy, proxy));
            let most = Duration::from_millis(match (self.1, old) {
                (true, _) => 0,
                (_, true) => 4,
                _ => 40,
            });
            let more = |d: &mut Desk| !there(d) && (d.want.iter().any(|w| w.0 == clip) || d.busy.contains(&clip));
            d = self.0.1.wait_timeout_while(d, most, more).unwrap().0;
        }
        let right = there(&d);
        d.late |= !right;
        let s = d.have.get_mut(&clip).filter(|s| Arc::ptr_eq(&s.proxy, proxy))?;
        s.used = Instant::now();
        Some((s.frame.clone(), right))
    }

    pub fn forget(&self, after: Duration) {
        self.0.0.lock().unwrap().have.retain(|_, s| s.used.elapsed() < after);
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.0.0.lock().unwrap().over = true;
        self.0.1.notify_all();
    }
}
