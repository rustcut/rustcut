//! The screen or a window of a Mac, by ScreenCaptureKit. It is there from macOS 12.3 on, so it is opened when it is needed and its
//! classes are called by their names: a program that is linked with it does not start on an older Mac.
use super::Cast;
use crate::capture::Screen;
use crate::capture::screens::screen_of;
use block2::RcBlock;
use objc2::encode::{Encode, Encoding, RefEncode};
use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_foundation::{NSArray, NSError, NSPoint, NSRect, NSString};
use std::ffi::c_void;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Weak};
use std::time::Duration;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
    fn CGMainDisplayID() -> u32;
    fn CGDisplayBounds(display: u32) -> NSRect;
    fn CGDisplayCopyDisplayMode(display: u32) -> *mut c_void;
    fn CGDisplayModeGetPixelWidth(mode: *mut c_void) -> usize;
    fn CGDisplayModeGetPixelHeight(mode: *mut c_void) -> usize;
    fn CGDisplayModeRelease(mode: *mut c_void);
    fn CGWindowListCopyWindowInfo(which: u32, window: u32) -> *mut AnyObject;
    fn CGRectMakeWithDictionaryRepresentation(from: *const AnyObject, to: *mut NSRect) -> bool;
    fn CGEventCreate(source: *const c_void) -> *mut c_void;
    fn CGEventGetLocation(event: *const c_void) -> NSPoint;
    fn CGEventSourceButtonState(source: i32, button: u32) -> bool;
    static kCGColorSpaceSRGB: *const CfString;
    static kCGWindowBounds: *const AnyObject;
}
#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C" {
    fn CMSampleBufferGetImageBuffer(sample: *const c_void) -> *mut c_void;
}
#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    fn CVPixelBufferLockBaseAddress(picture: *mut c_void, how: u64) -> i32;
    fn CVPixelBufferUnlockBaseAddress(picture: *mut c_void, how: u64) -> i32;
    fn CVPixelBufferGetBaseAddress(picture: *mut c_void) -> *const u8;
    fn CVPixelBufferGetBytesPerRow(picture: *mut c_void) -> usize;
    fn CVPixelBufferGetWidth(picture: *mut c_void) -> usize;
    fn CVPixelBufferGetHeight(picture: *mut c_void) -> usize;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(what: *const c_void);
}

#[repr(C)]
struct CfString {
    _unknown: [u8; 0],
}
// SAFETY: what the headers call it
// stays English
unsafe impl RefEncode for CfString {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("__CFString", &[]));
}

/// CMTime
#[repr(C)]
struct Moment {
    value: i64,
    scale: i32,
    flags: u32,
    epoch: i64,
}
// SAFETY: these are its parts
unsafe impl Encode for Moment {
    const ENCODING: Encoding = Encoding::Struct("?", &[i64::ENCODING, i32::ENCODING, u32::ENCODING, i64::ENCODING]);
}

define_class!(
    // SAFETY: NSObject asks nothing of those that are made from it, and this one has no Drop
    #[unsafe(super(NSObject))]
    #[name = "RustcutCast"]
    #[ivars = Weak<Cast>]
    struct Ears;

    impl Ears {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn arrived(&self, _: &AnyObject, sample: *const c_void, _: isize) {
            if let Some(cast) = self.ivars().upgrade() {
                // SAFETY: ScreenCaptureKit keeps the sample while it calls this
                unsafe { look(&cast, sample) }
            }
        }
        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self, _: &AnyObject, why: &NSError) {
            if let Some(cast) = self.ivars().upgrade() {
                cast.close(tf!("macOS has ended it: {}", why.localizedDescription()));
            }
        }
    }
);

/// # Safety
/// `sample` has to be a CMSampleBuffer.
unsafe fn look(cast: &Cast, sample: *const c_void) {
    const READ: u64 = 1;
    // SAFETY: the picture belongs to the sample, its pixels lie there while it is locked, and every line has `stride` bytes
    unsafe {
        let p = CMSampleBufferGetImageBuffer(sample);
        // it only says that nothing has moved
        if p.is_null() || CVPixelBufferLockBaseAddress(p, READ) != 0 {
            return;
        }
        let (at, stride, size) =
            (CVPixelBufferGetBaseAddress(p), CVPixelBufferGetBytesPerRow(p), [CVPixelBufferGetWidth(p), CVPixelBufferGetHeight(p)]);
        if !at.is_null() && size[0] > 0 && size[1] > 0 && stride >= size[0] * 4 {
            let all = std::slice::from_raw_parts(at, stride * (size[1] - 1) + size[0] * 4);
            cast.picture(size, |out| {
                out.chunks_exact_mut(size[0] * 4).enumerate().for_each(|(y, row)| row.copy_from_slice(&all[y * stride..][..size[0] * 4]))
            });
        }
        CVPixelBufferUnlockBaseAddress(p, READ);
    }
}

fn class(name: &std::ffi::CStr) -> Result<&'static AnyClass, String> {
    // stays English
    const PLACE: &str = "/System/Library/Frameworks/ScreenCaptureKit.framework/ScreenCaptureKit";
    // SAFETY: a part of the system, which stays open for ever
    let _ = unsafe { libloading::Library::new(PLACE) }.map(std::mem::forget);
    AnyClass::get(name).ok_or_else(|| t!("To record the screen of a Mac, rustcut needs macOS 12.3 or newer.").into())
}

/// Ask macOS for the right to record the screen. It shows its question only once, so its settings open as well.
pub fn permit() {
    // SAFETY: it takes nothing
    if !unsafe { CGRequestScreenCaptureAccess() } {
        // stays English
        let place = "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";
        let _ = std::process::Command::new("open").arg(place).spawn();
    }
}

pub fn allowed() -> bool {
    // SAFETY: it takes nothing, and only looks
    unsafe { CGPreflightScreenCaptureAccess() }
}

/// What ScreenCaptureKit answers to a question it takes a while for.
type Answer<T> = Result<T, String>;

fn wait<T>(ask: impl FnOnce(Sender<Answer<T>>)) -> Answer<T> {
    let (tell, hear) = channel();
    ask(tell);
    hear.recv_timeout(Duration::from_secs(10)).unwrap_or_else(|_| Err(t!("macOS did not answer.").into()))
}

fn words(e: *mut NSError) -> String {
    // SAFETY: null, or an error that lives during the call
    unsafe { e.as_ref() }.map_or_else(String::new, |e| e.localizedDescription().to_string())
}

/// Everything that is on the screens. An object that is only read, so it may go to another thread.
struct There(Retained<AnyObject>);
// SAFETY: SCShareableContent and what is in it never changes
unsafe impl Send for There {}

fn there() -> Answer<There> {
    if !allowed() {
        return Err(t!(
            "macOS does not let rustcut record the screen yet. Open System Settings, Privacy & Security, Screen Recording, switch rustcut on there and start it again. If it is on already, take it out of the list with the minus and add it again: macOS takes every new version for another program."
        )
        .into());
    }
    // stays English
    let class = class(c"SCShareableContent")?;
    // SAFETY: it takes nothing. A program without a window, like the tests, ends in ScreenCaptureKit without a call like this
    unsafe { CGMainDisplayID() };
    wait(|tell| {
        let done = RcBlock::new(move |all: *mut AnyObject, e: *mut NSError| {
            // SAFETY: null, or an object that we keep
            let all = unsafe { Retained::retain(all) };
            let _ = tell.send(all.map(There).ok_or_else(|| words(e)));
        });
        // SAFETY: the method takes two switches and a block for an object and an error
        unsafe {
            let _: () = msg_send![class, getShareableContentExcludingDesktopWindows: Bool::YES, onScreenWindowsOnly: Bool::YES, completionHandler: &*done];
        }
    })
}

/// how many pixels a screen has, and how many of them make a point
fn pixels(display: u32) -> ([u32; 2], f64) {
    // SAFETY: null when there is no such screen any more, else it is ours to let go
    let (size, points) = unsafe {
        let points = CGDisplayBounds(display).size;
        let mode = CGDisplayCopyDisplayMode(display);
        if mode.is_null() {
            return ([points.width as u32, points.height as u32], 1.0);
        }
        let size = [CGDisplayModeGetPixelWidth(mode) as u32, CGDisplayModeGetPixelHeight(mode) as u32];
        CGDisplayModeRelease(mode);
        (size, points)
    };
    (size, size[0] as f64 / points.width.max(1.0))
}

pub fn screens() -> Answer<Vec<Screen>> {
    let all = there()?;
    // SAFETY: SCShareableContent has a list of SCDisplay, each has a number
    let (ids, main) = unsafe {
        let displays: Retained<NSArray<AnyObject>> = msg_send![&*all.0, displays];
        (displays.iter().map(|d| msg_send![&*d, displayID]).collect::<Vec<u32>>(), CGMainDisplayID())
    };
    let one = |id: u32| {
        // SAFETY: a number that is no screen any more gives an empty place
        let at = unsafe { CGDisplayBounds(id) }.origin;
        let (name, size) = (id.to_string(), pixels(id).0);
        Screen { name, handle: id as u64, at: [at.x as i32, at.y as i32], size, main: id == main, ..Default::default() }
    };
    Ok(ids.into_iter().map(one).collect())
}

pub fn windows() -> Answer<Vec<Screen>> {
    let all = there()?;
    let own = std::process::id() as i32;
    let screens = screens()?;
    let places: Vec<[f64; 4]> = screens.iter().map(|s| place(s).unwrap_or_default()).collect();
    // SAFETY: SCShareableContent has a list of SCWindow, and these are their properties. A title and a program may be missing
    let one = |w: &AnyObject| unsafe {
        let (id, layer, r): (u32, isize, NSRect) = (msg_send![w, windowID], msg_send![w, windowLayer], msg_send![w, frame]);
        let title: Option<Retained<NSString>> = msg_send![w, title];
        let program: Option<Retained<AnyObject>> = msg_send![w, owningApplication];
        let program = program?;
        let (process, name): (i32, Retained<NSString>) = (msg_send![&*program, processID], msg_send![&*program, applicationName]);
        if layer != 0 || process == own {
            return None;
        }
        let on = screen_of([r.origin.x, r.origin.y, r.size.width, r.size.height], &places);
        let k = on.or((!screens.is_empty()).then_some(0)).map_or(1.0, |i| pixels(screens[i].handle as u32).1);
        let title = title.map(|t| t.to_string()).filter(|t| !t.is_empty());
        Some(Screen {
            name: title.map_or(name.to_string(), |t| format!("{name}: {t}")),
            handle: id as u64,
            window: true,
            at: [r.origin.x as i32, r.origin.y as i32],
            size: [(r.size.width * k) as u32, (r.size.height * k) as u32],
            ..Default::default()
        })
    };
    // SAFETY: see above
    let list: Retained<NSArray<AnyObject>> = unsafe { msg_send![&*all.0, windows] };
    Ok(list.iter().filter_map(|w| one(&w)).collect())
}

/// A capture that goes on, and who hears its pictures.
struct Running(Retained<AnyObject>, #[allow(dead_code)] Retained<Ears>);
// SAFETY: ScreenCaptureKit may be called from every thread, and nobody else has these
unsafe impl Send for Running {}

/// The pictures of a screen or window, in its size. It is scaled to that when it gets another one.
pub fn open(s: Screen, fps: u32, cursor: bool, go: &dyn Fn() -> bool) -> Answer<Screen> {
    let all = there()?;
    // stays English
    let (filters, configs, streams) = (class(c"SCContentFilter")?, class(c"SCStreamConfiguration")?, class(c"SCStream")?);
    let cast = Arc::<Cast>::default();
    let ears = Ears::alloc().set_ivars(Arc::downgrade(&cast));
    // SAFETY: the methods take what their headers say. Everything is kept by `Running` or by the stream itself
    let (running, started) = unsafe {
        let ears: Retained<Ears> = msg_send![super(ears), init];
        let list: Retained<NSArray<AnyObject>> = if s.window { msg_send![&*all.0, windows] } else { msg_send![&*all.0, displays] };
        let number = |o: &AnyObject| -> u32 { if s.window { msg_send![o, windowID] } else { msg_send![o, displayID] } };
        let found = list.iter().find(|o| number(o) as u64 == s.handle);
        let found = found.ok_or(t!("What you chose is not there any more. Look for screens and windows again."))?;
        let filter: Allocated<AnyObject> = msg_send![filters, alloc];
        let filter: Retained<AnyObject> = if s.window {
            msg_send![filter, initWithDesktopIndependentWindow: &*found]
        } else {
            msg_send![filter, initWithDisplay: &*found, excludingWindows: &*NSArray::<AnyObject>::new()]
        };
        let config: Retained<AnyObject> = msg_send![configs, new];
        let _: () = msg_send![&*config, setWidth: s.size[0] as usize];
        let _: () = msg_send![&*config, setHeight: s.size[1] as usize];
        let _: () = msg_send![&*config, setPixelFormat: u32::from_be_bytes(*b"BGRA")];
        let _: () = msg_send![&*config, setShowsCursor: cursor];
        let _: () = msg_send![&*config, setQueueDepth: 5isize];
        let _: () = msg_send![&*config, setColorSpaceName: kCGColorSpaceSRGB];
        const VALID: u32 = 1;
        let _: () = msg_send![&*config, setMinimumFrameInterval: Moment { value: 1, scale: fps as i32, flags: VALID, epoch: 0 }];
        let stream: Allocated<AnyObject> = msg_send![streams, alloc];
        let stream: Retained<AnyObject> = msg_send![stream, initWithFilter: &*filter, configuration: &*config, delegate: &*ears];
        const SCREEN: isize = 0;
        let added: Result<(), Retained<NSError>> =
            msg_send![&*stream, addStreamOutput: &*ears, type: SCREEN, sampleHandlerQueue: None::<&AnyObject>, error: _];
        added.map_err(|e| e.localizedDescription().to_string())?;
        let started = wait(|tell| {
            let done = RcBlock::new(move |e: *mut NSError| _ = tell.send(if e.is_null() { Ok(()) } else { Err(words(e)) }));
            let _: () = msg_send![&*stream, startCaptureWithCompletionHandler: &*done];
        });
        (Running(stream, ears), started)
    };
    started.map_err(|said| tf!("The screen could not be recorded: {said}"))?;
    let weak = Arc::downgrade(&cast);
    std::thread::spawn(move || {
        let Running(stream, _ears) = { running };
        while weak.strong_count() > 0 {
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = wait(|tell| {
            let done = RcBlock::new(move |_: *mut NSError| _ = tell.send(Ok(())));
            // SAFETY: as in `open`. An error says that it has ended already
            unsafe { msg_send![&*stream, stopCaptureWithCompletionHandler: &*done] }
        });
    });
    let size = cast.first(Duration::from_secs(8), go)?;
    Ok(Screen { size, cast: Some(cast), ..s })
}

/// Where a screen or window is now: left, above, width and height in points. None: it is gone.
pub fn place(s: &Screen) -> Option<[f64; 4]> {
    let of = |r: NSRect| Some([r.origin.x, r.origin.y, r.size.width, r.size.height]).filter(|r| r[2] > 0.0 && r[3] > 0.0);
    if !s.window {
        // SAFETY: it takes only a number
        return of(unsafe { CGDisplayBounds(s.handle as u32) });
    }
    const THIS_ONE: u32 = 8;
    // SAFETY: a list of dictionaries that is ours, and the place in them is a dictionary that stays while the list does
    autoreleasepool(|_| unsafe {
        let list = Retained::from_raw(CGWindowListCopyWindowInfo(THIS_ONE, s.handle as u32).cast::<NSArray<AnyObject>>())?;
        let bounds: Option<Retained<AnyObject>> = msg_send![&*list.firstObject()?, objectForKey: &*kCGWindowBounds];
        let mut r = NSRect::ZERO;
        CGRectMakeWithDictionaryRepresentation(&*bounds?, &mut r).then(|| of(r))?
    })
}

/// where the mouse is in points, and whether a button is down. macOS tells this to every program
pub fn mouse() -> Option<([f64; 2], bool)> {
    const EVERYBODY: i32 = 0;
    // SAFETY: an event of our own that nobody sends, let go once. The rest takes only numbers
    unsafe {
        let e = CGEventCreate(std::ptr::null());
        if e.is_null() {
            return None;
        }
        let at = CGEventGetLocation(e);
        CFRelease(e);
        Some(([at.x, at.y], CGEventSourceButtonState(EVERYBODY, 0) || CGEventSourceButtonState(EVERYBODY, 1)))
    }
}
