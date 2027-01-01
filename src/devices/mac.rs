//! Mac: gamepads from the GameController framework, which calls us in the thread of the window, and is silent by itself while another
//! program is in front. MIDI from CoreMIDI, in a thread of its own that begins when somebody wants MIDI for the first time. Jog wheels come with a program of their maker that presses keys.
use super::pad::{self, Look};
use super::{Feed, Kind, midi};
use crate::lock::Mutex;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2::{class, msg_send};
use objc2_foundation::{NSArray, NSNotification, NSNotificationCenter, NSString, ns_string};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::ptr::{NonNull, null, null_mut};
use std::rc::Rc;
use std::sync::mpsc::channel;
use std::sync::{Arc, OnceLock};

type Ref = u32;
type Text = *const NSString; // a CFString is the same thing

#[link(name = "GameController", kind = "framework")]
unsafe extern "C" {}

#[link(name = "CoreMIDI", kind = "framework")]
unsafe extern "C" {
    fn MIDIClientCreate(name: Text, news: extern "C" fn(*const i32, *mut c_void), about: *mut c_void, out: *mut Ref) -> i32;
    fn MIDIInputPortCreate(
        client: Ref,
        name: Text,
        read: extern "C" fn(*const u8, *mut c_void, *mut c_void),
        about: *mut c_void,
        out: *mut Ref,
    ) -> i32;
    fn MIDIPortDispose(port: Ref) -> i32;
    fn MIDIPortConnectSource(port: Ref, source: Ref, about: *mut c_void) -> i32;
    fn MIDIGetNumberOfSources() -> usize;
    fn MIDIGetSource(i: usize) -> Ref;
    fn MIDIObjectGetStringProperty(of: Ref, what: Text, out: *mut *mut NSString) -> i32;
    static kMIDIPropertyDisplayName: Text;
}

/// CFRunLoopSourceContext of version 0
#[repr(C)]
struct Context {
    version: isize,
    about: *mut c_void,
    /// five functions for `about`, and two for when it is put into a loop and taken out
    none: [*const c_void; 7],
    perform: extern "C" fn(*mut c_void),
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRunLoopGetCurrent() -> *mut c_void;
    fn CFRunLoopSourceCreate(memory: *const c_void, order: isize, context: *mut Context) -> *mut c_void;
    fn CFRunLoopAddSource(run: *mut c_void, source: *mut c_void, mode: *const c_void);
    fn CFRunLoopSourceSignal(source: *mut c_void);
    fn CFRunLoopWakeUp(run: *mut c_void);
    fn CFRunLoopRun();
    static kCFRunLoopDefaultMode: *const c_void;
}

struct Pad {
    id: u64,
    controller: Retained<AnyObject>,
    told: Option<Look>,
    trigger: [bool; 2],
}
type Pads = Rc<RefCell<Vec<Pad>>>;

pub struct Source {
    feed: Feed,
    music: bool,
    pads: Pads,
    seen: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

pub fn open(feed: Feed) -> Source {
    let pads = Pads::default();
    let mut s = Source { music: false, feed, pads, seen: vec![] };
    for name in [ns_string!("GCControllerDidConnectNotification"), ns_string!("GCControllerDidDisconnectNotification")] {
        let (feed, pads) = (s.feed.clone(), s.pads.clone());
        let look = RcBlock::new(move |_: NonNull<NSNotification>| pads_there(&feed, &pads));
        let center = NSNotificationCenter::defaultCenter();
        // SAFETY: both are posted in the thread of the window, which is where the block was made
        s.seen.push(unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &look) });
    }
    pads_there(&s.feed, &s.pads);
    s
}

impl Source {
    pub fn bell(&mut self) {
        if self.feed.music() != self.music {
            self.music = !self.music;
            *WANTED.lock().unwrap() = self.music.then(|| self.feed.clone());
            ring();
        }
        if self.feed.front() && !self.feed.over() {
            // where the sticks are now, and nothing is pressed
            for p in self.pads.borrow_mut().iter_mut() {
                p.told = None;
                p.read(&self.feed);
            }
        }
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        for s in &self.seen {
            // SAFETY: what `addObserverForName` gave, taken away once
            unsafe { NSNotificationCenter::defaultCenter().removeObserver(s.as_ref()) };
        }
        for p in self.pads.borrow().iter() {
            p.hear(None);
        }
    }
}

fn pads_there(feed: &Feed, pads: &Pads) {
    // SAFETY: a list of controllers, as the header says
    let all: Retained<NSArray<AnyObject>> = unsafe { msg_send![class!(GCController), controllers] };
    let there: Vec<Retained<AnyObject>> = all.iter().collect();
    let mut known = pads.borrow_mut();
    known.retain(|p| {
        there.iter().any(|t| Retained::as_ptr(t) == Retained::as_ptr(&p.controller)) || {
            feed.gone(p.id);
            false
        }
    });
    for c in there {
        if known.iter().any(|p| Retained::as_ptr(&p.controller) == Retained::as_ptr(&c)) || extended(&c).is_none() {
            continue;
        }
        // SAFETY: a text or nothing
        let name: Option<Retained<NSString>> = unsafe { msg_send![&*c, vendorName] };
        let id = feed.id();
        feed.came(id, Kind::Pad, &name.map_or(String::new(), |n| n.to_string()), None);
        let mut p = Pad { id, controller: c, told: None, trigger: [false; 2] };
        p.read(feed);
        let (f, all) = (feed.clone(), pads.clone());
        p.hear(Some(&RcBlock::new(move |_: NonNull<AnyObject>, _: *mut AnyObject| {
            all.borrow_mut().iter_mut().filter(|p| p.id == id).for_each(|p| p.read(&f));
        })));
        known.push(p);
    }
}

/// None for one without the usual two sticks, like the remote of a television
fn extended(controller: &AnyObject) -> Option<Retained<AnyObject>> {
    // SAFETY: an object or nothing
    unsafe { msg_send![controller, extendedGamepad] }
}

type Moved = RcBlock<dyn Fn(NonNull<AnyObject>, *mut AnyObject)>;

impl Pad {
    /// `call` comes in the thread of the window whenever something on it moves.
    fn hear(&self, call: Option<&Moved>) {
        if let Some(g) = extended(&self.controller) {
            // SAFETY: the block takes what the header says, and is copied
            unsafe { msg_send![&*g, setValueChangedHandler: call.map(|c| &**c)] }
        }
    }

    fn read(&mut self, feed: &Feed) {
        let Some(g) = extended(&self.controller) else { return };
        macro_rules! part {
            ($of:expr, $name:ident) => {{
                // SAFETY: a part of the gamepad, or nothing where it has none
                let p: Option<Retained<AnyObject>> = unsafe { msg_send![$of, $name] };
                p
            }};
        }
        // SAFETY: these are buttons and axes, each has one
        let at = |b: Option<Retained<AnyObject>>| b.map_or(0.0, |b| unsafe { msg_send![&*b, value] });
        let cross = part!(&*g, dpad);
        let arm = |name: fn(&AnyObject) -> Option<Retained<AnyObject>>| at(cross.as_ref().and_then(|c| name(c))) > 0.5;
        for (was, now) in self.trigger.iter_mut().zip([at(part!(&*g, leftTrigger)), at(part!(&*g, rightTrigger))]) {
            *was = pad::trigger(*was, now);
        }
        let on = |b: Option<Retained<AnyObject>>| at(b) > 0.5;
        // in the order of `pad::BUTTONS`
        let buttons = vec![
            on(part!(&*g, buttonA)),
            on(part!(&*g, buttonB)),
            on(part!(&*g, buttonX)),
            on(part!(&*g, buttonY)),
            on(part!(&*g, leftShoulder)),
            on(part!(&*g, rightShoulder)),
            self.trigger[0],
            self.trigger[1],
            on(part!(&*g, buttonOptions)),
            on(part!(&*g, buttonMenu)),
            on(part!(&*g, leftThumbstickButton)),
            on(part!(&*g, rightThumbstickButton)),
            arm(|c| part!(c, up)),
            arm(|c| part!(c, down)),
            arm(|c| part!(c, left)),
            arm(|c| part!(c, right)),
        ];
        let stick = |s: Option<Retained<AnyObject>>| {
            let way = |name: fn(&AnyObject) -> Option<Retained<AnyObject>>| at(s.as_ref().and_then(|s| name(s)));
            [way(|s| part!(s, xAxis)), way(|s| part!(s, yAxis))]
        };
        let sticks = [stick(part!(&*g, leftThumbstick)), stick(part!(&*g, rightThumbstick))].concat();
        let now = Look { buttons, sticks };
        now.tell(&mut self.told, feed, self.id);
    }
}

/// who hears MIDI devices, None: nobody
static WANTED: Mutex<Option<Feed>> = Mutex::new(None);

/// Has the thread for MIDI look at `WANTED`. It is never ended: CoreMIDI tells of new devices only in the thread that has made the
/// first client of a program.
fn ring() {
    static THREAD: OnceLock<[usize; 2]> = OnceLock::new();
    let [run, source] = *THREAD.get_or_init(|| {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let mut c = Context { version: 0, about: null_mut(), none: [null(); 7], perform: look };
            // SAFETY: the context is copied. The loop is that of this thread, and both live as long as the program
            unsafe {
                let (run, source) = (CFRunLoopGetCurrent(), CFRunLoopSourceCreate(null(), 0, &mut c));
                CFRunLoopAddSource(run, source, kCFRunLoopDefaultMode);
                let _ = tx.send([run as usize, source as usize]);
                CFRunLoopRun();
            }
        });
        rx.recv().unwrap_or_default()
    });
    if run != 0 {
        // SAFETY: both may be called from any thread, and see above
        unsafe {
            CFRunLoopSourceSignal(source as *mut c_void);
            CFRunLoopWakeUp(run as *mut c_void);
        }
    }
}

/// what only the thread for MIDI knows
#[derive(Default)]
struct Music {
    feed: Option<Feed>,
    client: Ref,
    port: Ref,
    /// by source: its number, and whether the port hears it. They keep the number while nobody listens
    from: BTreeMap<Ref, (u64, bool)>,
}

/// called in the thread for MIDI by its loop
extern "C" fn look(_: *mut c_void) {
    thread_local!(static MUSIC: RefCell<Music> = RefCell::default());
    // making a client can come back here
    MUSIC.with(|m| _ = m.try_borrow_mut().map(|mut m| m.look()));
}

/// the same, something was plugged in or out
extern "C" fn plugged(what: *const i32, _: *mut c_void) {
    const SETUP: i32 = 1;
    // SAFETY: it begins with its kind
    if unsafe { *what } == SETUP {
        look(null_mut());
    }
}

/// Called by a thread of CoreMIDI with a list of packets: how many, then for each its time in 8 bytes, its length in 2, and its bytes.
extern "C" fn heard(list: *const u8, _: *mut c_void, from: *mut c_void) {
    let Some(feed) = WANTED.lock().unwrap().clone() else { return };
    // SAFETY: the list begins with this
    let many = unsafe { list.cast::<u32>().read_unaligned() };
    // SAFETY: as far as the lengths in the list say, which is how the header walks through it
    let mut at = unsafe { list.add(4) };
    for _ in 0..many {
        // SAFETY: see above
        let bytes = unsafe {
            let long = at.add(8).cast::<u16>().read_unaligned() as usize;
            std::slice::from_raw_parts(at.add(10), long)
        };
        midi::packet(bytes, |b| midi::message(b).into_iter().for_each(|(c, v)| feed.did(from as u64, c, v)));
        let next = bytes.as_ptr_range().end;
        // on ARM each begins at a multiple of 4
        let gap = if cfg!(target_arch = "aarch64") { next.align_offset(4) } else { 0 };
        // SAFETY: see above
        at = unsafe { next.add(gap) };
    }
}

impl Music {
    fn look(&mut self) {
        let Some(feed) = WANTED.lock().unwrap().clone() else {
            if self.port != 0 {
                // SAFETY: ours, and not used after this. It lets go of all devices
                unsafe { MIDIPortDispose(self.port) };
                self.port = 0;
                self.from.values_mut().for_each(|f| f.1 = false);
            }
            return;
        };
        // it was switched off and on, and counts anew
        if self.feed.as_ref().is_none_or(|f| !Arc::ptr_eq(&f.0, &feed.0)) {
            self.from.clear();
            self.feed = Some(feed.clone());
        }
        // SAFETY: the names live for ever, and the functions have the forms of the header
        let ok = unsafe {
            (self.client != 0 || MIDIClientCreate(ns_string!("rustcut"), plugged, null_mut(), &mut self.client) == 0)
                && (self.port != 0 || MIDIInputPortCreate(self.client, ns_string!("rustcut"), heard, null_mut(), &mut self.port) == 0)
        };
        if !ok {
            return;
        }
        // SAFETY: they only count and give numbers
        let there: Vec<Ref> = unsafe { (0..MIDIGetNumberOfSources()).map(|i| MIDIGetSource(i)).filter(|s| *s != 0).collect() };
        self.from.retain(|s, (id, _)| {
            there.contains(s) || {
                feed.gone(*id);
                false
            }
        });
        for s in there {
            let (id, on) = self.from.entry(s).or_insert_with(|| (feed.id(), false));
            // SAFETY: both are numbers of CoreMIDI, and the last is only handed back to `heard`
            if *on || unsafe { MIDIPortConnectSource(self.port, s, *id as *mut c_void) } != 0 {
                continue;
            }
            *on = true;
            let mut name = null_mut();
            // SAFETY: it writes a text that is ours to free, or leaves it at nothing
            let name = unsafe {
                MIDIObjectGetStringProperty(s, kMIDIPropertyDisplayName, &mut name);
                Retained::from_raw(name)
            };
            feed.came(*id, Kind::Midi, &name.map_or(String::new(), |n| n.to_string()), None);
        }
    }
}
