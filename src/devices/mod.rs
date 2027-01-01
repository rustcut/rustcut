//! Gamepads, MIDI controllers and jog wheels: which are connected, and what somebody does with them. What that means for the
//! window is in ui/devices. Each system has a file that waits for its devices and sleeps until one says something.
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod mac;
pub mod midi;
pub mod pad;
#[cfg(debug_assertions)]
mod pretend;
#[cfg(test)]
mod tests;
pub mod wheel;
#[cfg(windows)]
mod windows;

use crate::lock::Mutex;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};

#[cfg(target_os = "linux")]
use linux as system;
#[cfg(target_os = "macos")]
use mac as system;
#[cfg(windows)]
use windows as system;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Midi,
    Pad,
    Wheel,
}

/// it is there and can not be used
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trouble {
    /// another program has it, Windows gives a MIDI device to one at a time
    Taken,
    /// Linux lets only the administrator read it
    Locked,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Device {
    /// another one each time it is plugged in
    pub id: u64,
    pub kind: Kind,
    /// what it calls itself, tidied
    pub name: String,
    pub trouble: Option<Trouble>,
}

/// What a control does. Which one it is stands beside it as text: "pad south", "cc 1 7", "wheel jog".
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Move {
    Down,
    Up,
    /// where a knob or a fader with ends stands, 0 to 1. An endless one and many buttons of MIDI devices say it like that too
    At(f32),
    /// a stick or ring that springs back, -1 to 1
    Push(f32),
    /// so many steps further, to the right is more
    Turn(f32),
}

#[derive(Clone, PartialEq, Debug)]
pub enum News {
    /// plugged in, or one that is known has or has no more trouble
    Came(Device),
    Gone(u64),
    Did(u64, String, Move),
    /// so much came at once that a part is missing, buttons let go may be among it
    Lost,
}

/// more than any hand can do in the time of one picture
const MOST: usize = 4096;

struct Inner {
    news: Mutex<Vec<News>>,
    wake: Box<dyn Fn() + Send + Sync>,
    front: AtomicBool,
    /// somebody has a use for MIDI devices
    music: AtomicBool,
    over: AtomicBool,
    next: AtomicU64,
}

/// where the files of the systems put what they hear
#[derive(Clone)]
struct Feed(Arc<Inner>);

impl Feed {
    fn new(wake: impl Fn() + Send + Sync + 'static) -> Feed {
        Feed(Arc::new(Inner {
            news: Mutex::default(),
            wake: Box::new(wake),
            front: false.into(),
            music: false.into(),
            over: false.into(),
            next: 1.into(),
        }))
    }
    fn front(&self) -> bool {
        self.0.front.load(SeqCst)
    }
    /// MIDI devices are open only as long as this is true: on some systems no other program gets them meanwhile.
    fn music(&self) -> bool {
        self.front() && self.0.music.load(SeqCst) && !self.over()
    }
    /// nobody listens any more
    fn over(&self) -> bool {
        self.0.over.load(SeqCst)
    }
    fn id(&self) -> u64 {
        self.0.next.fetch_add(1, SeqCst)
    }
    fn came(&self, id: u64, kind: Kind, name: &str, trouble: Option<Trouble>) {
        self.put(News::Came(Device { id, kind, name: tidy(name, kind), trouble }));
    }
    fn gone(&self, id: u64) {
        self.put(News::Gone(id));
    }
    /// Nothing while another program is in front: what a gamepad does then belongs to a game.
    fn did(&self, id: u64, control: impl Into<String>, what: Move) {
        if self.front() {
            self.put(News::Did(id, control.into(), what));
        }
    }
    fn put(&self, n: News) {
        let mut all = self.0.news.lock().unwrap();
        if all.len() >= MOST {
            all.retain(|n| !matches!(n, News::Did(..) | News::Lost));
            all.push(News::Lost);
        }
        all.push(n);
        let first = all.len() == 1;
        drop(all);
        if first {
            (self.0.wake)();
        }
    }
}

/// The name without what the system adds to it, so an assignment is found again in another socket and on another system.
fn tidy(name: &str, kind: Kind) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).take(80).collect();
    let mut name = name.trim();
    // Windows: "2- nanoKONTROL2" for the same device in another socket
    if let Some((n, rest)) = name.split_once("- ")
        && !n.is_empty()
        && n.chars().all(|c| c.is_ascii_digit())
    {
        name = rest.trim();
    }
    // stays English
    let none = ["MIDI", "Gamepad", "Jog wheel"][kind as usize];
    if name.is_empty() { none.into() } else { name.into() }
}

/// Listens as long as it is there. Has to be made and dropped in the thread of the window, a Mac wants that.
pub struct Devices {
    inner: Arc<Inner>,
    system: system::Source,
}

impl Devices {
    /// `wake` is called from other threads, when there is something to `take`. Nobody is heard before `listen` says so.
    pub fn open(wake: impl Fn() + Send + Sync + 'static) -> Devices {
        let feed = Feed::new(wake);
        #[cfg(debug_assertions)]
        pretend::open(feed.clone());
        Devices { inner: feed.0.clone(), system: system::open(feed) }
    }
    /// `front`: the window has the keyboard, and not another program. `music`: MIDI devices are wanted as well.
    pub fn listen(&mut self, front: bool, music: bool) {
        let was = (self.inner.front.swap(front, SeqCst), self.inner.music.swap(music, SeqCst));
        if was != (front, music) {
            self.system.bell();
        }
    }
    pub fn take(&self) -> Vec<News> {
        std::mem::take(&mut *self.inner.news.lock().unwrap())
    }
}

impl Drop for Devices {
    fn drop(&mut self) {
        self.inner.over.store(true, SeqCst);
        self.system.bell();
    }
}
