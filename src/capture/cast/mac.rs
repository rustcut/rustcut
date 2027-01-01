//! The screen or a window of a Mac, by ScreenCaptureKit. It is there from macOS 12.3 on, so it is opened when it is needed and its
//! classes are called by their names: a program that is linked with it does not start on an older Mac.
use super::Cast;
use crate::capture::Screen;
use block2::RcBlock;
use objc2::encode::{Encode, Encoding, RefEncode};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_foundation::{NSArray, NSError, NSPoint, NSRect, NSSize, NSString};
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
        let (at, stride, size) = (CVPixelBufferGetBaseAddress(p), CVPixelBufferGetBytesPerRow(p), [CVPixelBufferGetWidth(p), CVPixelBufferGetHeight(p)]);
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
    // SAFETY: a part of the system, which stays open for ever
    let _ = unsafe { libloading::Library::new("/System/Library/Frameworks/ScreenCaptureKit.framework/ScreenCaptureKit") }.map(std::mem::forget);
    AnyClass::get(name).ok_or_else(|| t!("To record the screen of a Mac, rustcut needs macOS 12.3 or newer.").into())
}

/// Ask macOS for the right to record the screen. It shows its question only once, so its settings open as well.
pub fn permit() {
    // SAFETY: it takes nothing
    if !unsafe { CGRequestScreenCaptureAccess() } {
        let place = "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"; // stays English
        let _ = std::process::Command::new("open").arg(place).spawn();
    }
}

fn allowed() -> Result<(), String> {
    // SAFETY: it takes nothing, and only looks
    if unsafe { CGPreflightScreenCaptureAccess() } {
        return Ok(());
    }
    Err(t!(
        "macOS does not let rustcut record the screen yet. Open System Settings, Privacy & Security, Screen Recording, switch rustcut on there and start it again. If it is on already, take it out of the list with the minus and add it again: macOS takes every new version for another program."
    )
    .into())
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
    allowed()?;
    let class = class(c"SCShareableContent")?;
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

/// left, top, width and height in points
fn place(r: NSRect) -> [f64; 4] {
    [r.origin.x, r.origin.y, r.size.width, r.size.height]
}

/// how many pixels a screen has
fn pixels(display: u32) -> [u32; 2] {
    // SAFETY: null when there is no such screen any more, else it is ours to let go
    unsafe {
        let mode = CGDisplayCopyDisplayMode(display);
        if mode.is_null() {
            return CGDisplayBounds(display).size.into_pixels();
        }
        let size = [CGDisplayModeGetPixelWidth(mode) as u32, CGDisplayModeGetPixelHeight(mode) as u32];
        CGDisplayModeRelease(mode);
        size
    }
}

trait Pixels {
    fn into_pixels(self) -> [u32; 2];
}
impl Pixels for NSSize {
    fn into_pixels(self) -> [u32; 2] {
        [self.width as u32, self.height as u32]
    }
}

pub fn screens() -> Answer<Vec<Screen>> {
    let all = there()?;
    // SAFETY: SCShareableContent has a list of SCDisplay, and those a number
    let displays: Retained<NSArray<AnyObject>> = unsafe { msg_send![&*all.0, displays] };
    Ok(displays
        .iter()
        .map(|d| {
            // SAFETY: see above
            let (id, main) = unsafe { (msg_send![&*d, displayID], CGMainDisplayID()) };
            // SAFETY: a number that is not a screen any more gives an empty place
            let [x, y, ..] = place(unsafe { CGDisplayBounds(id) });
            Screen { name: id.to_string(), handle: id as u64, at: [x as i32, y as i32], size: pixels(id), main: id == main, ..Default::default() }
        })
        .collect())
}
