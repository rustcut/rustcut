//! Mac: MIDI from CoreMIDI, gamepads from the GameController framework. Both call us, so there is no thread. Gamepads are silent by
//! themselves while another program is in front. Jog wheels come with a program of their maker that presses keys.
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
use std::ptr::{NonNull, null_mut};
use std::rc::Rc;

type Ref = u32;
type Text = *const NSString; // a CFString is the same thing

#[link(name = "GameController", kind = "framework")]
unsafe extern "C" {}

#[link(name = "CoreMIDI", kind = "framework")]
unsafe extern "C" {
    fn MIDIClientCreate(name: Text, news: extern "C" fn(*const i32, *mut c_void), about: *mut c_void, out: *mut Ref) -> i32;
    fn MIDIClientDispose(client: Ref) -> i32;
    fn MIDIInputPortCreate(
        client: Ref,
        name: Text,
        read: extern "C" fn(*const u8, *mut c_void, *mut c_void),
        about: *mut c_void,
        out: *mut Ref,
    ) -> i32;
    fn MIDIPortConnectSource(port: Ref, source: Ref, about: *mut c_void) -> i32;
    fn MIDIGetNumberOfSources() -> usize;
    fn MIDIGetSource(i: usize) -> Ref;
    fn MIDIObjectGetStringProperty(of: Ref, what: Text, out: *mut *mut NSString) -> i32;
    static kMIDIPropertyDisplayName: Text;
}

/// Never freed: nobody says when the last call with it is over, and it is made once for each time the switch goes on.
struct Music {
    feed: Feed,
    port: Mutex<Ref>,
    from: Mutex<BTreeMap<Ref, u64>>,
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
    client: Ref,
    pads: Pads,
    seen: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

pub fn open(feed: Feed) -> Source {
    let pads = Pads::default();
    let mut s = Source { client: music(feed.clone()), feed, pads, seen: vec![] };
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
        // SAFETY: ours, and not used after this
        unsafe { MIDIClientDispose(self.client) };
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
        now.tell(self.told.as_ref(), feed, self.id);
        self.told = Some(now);
    }
}

/// 0 when there is no MIDI
fn music(feed: Feed) -> Ref {
    let m: &'static Music = Box::leak(Box::new(Music { feed, port: Mutex::new(0), from: Mutex::default() }));
    let about = (m as *const Music).cast_mut().cast();
    let (mut client, mut port) = (0, 0);
    // SAFETY: the names live for ever, `about` too, and the functions have the forms of the header
    let ok = unsafe {
        MIDIClientCreate(ns_string!("rustcut"), plugged, about, &mut client) == 0
            && MIDIInputPortCreate(client, ns_string!("rustcut"), heard, about, &mut port) == 0
    };
    if ok {
        *m.port.lock().unwrap() = port;
        m.look();
    }
    client
}

/// called in the thread that has made the client, that of the window
extern "C" fn plugged(what: *const i32, about: *mut c_void) {
    const SETUP: i32 = 1;
    // SAFETY: it begins with its kind, and `about` is the one of `music`
    let (what, m) = unsafe { (*what, &*about.cast::<Music>()) };
    if what == SETUP && !m.feed.over() {
        m.look();
    }
}

/// Called by a thread of CoreMIDI with a list of packets: how many, then for each its time in 8 bytes, its length in 2, and its bytes.
extern "C" fn heard(list: *const u8, about: *mut c_void, from: *mut c_void) {
    // SAFETY: see `music`
    let m = unsafe { &*about.cast::<Music>() };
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
        midi::packet(bytes, |b| midi::message(b).into_iter().for_each(|(c, v)| m.feed.did(from as u64, c, v)));
        let next = bytes.as_ptr_range().end;
        // on ARM each begins at a multiple of 4
        let gap = if cfg!(target_arch = "aarch64") { next.align_offset(4) } else { 0 };
        // SAFETY: see above
        at = unsafe { next.add(gap) };
    }
}

impl Music {
    fn look(&self) {
        // SAFETY: they only count and give numbers
        let there: Vec<Ref> = unsafe { (0..MIDIGetNumberOfSources()).map(|i| MIDIGetSource(i)).filter(|s| *s != 0).collect() };
        let mut from = self.from.lock().unwrap();
        from.retain(|s, id| {
            there.contains(s) || {
                self.feed.gone(*id);
                false
            }
        });
        for s in there {
            if from.contains_key(&s) {
                continue;
            }
            let id = self.feed.id();
            let mut name = null_mut();
            // SAFETY: it writes a text that is ours to free, or leaves it at nothing
            let name = unsafe {
                MIDIObjectGetStringProperty(s, kMIDIPropertyDisplayName, &mut name);
                Retained::from_raw(name)
            };
            // SAFETY: both are numbers of CoreMIDI, and the last is only handed back to `heard`
            if unsafe { MIDIPortConnectSource(*self.port.lock().unwrap(), s, id as *mut c_void) } == 0 {
                from.insert(s, id);
                self.feed.came(id, Kind::Midi, &name.map_or(String::new(), |n| n.to_string()), None);
            }
        }
    }
}
