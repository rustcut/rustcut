//! Opens .vst3 files and runs what is in them. Only in the process of a plugin, see side.rs. A plugin has two halves here: one
//! that makes the sound and one that knows its values, often in one object.
use super::parts::*;
use super::shared::Moment;
use super::side::Msg;
use super::window::{self, Inside};
use crate::audio::{CHUNK, Chunk};
use crate::model::{SR, STATE_MOST};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::Sender;
#[cfg(target_os = "linux")]
use vst3::ComRef;
use vst3::Steinberg::Vst::IAttributeList_::AttrID;
use vst3::Steinberg::Vst::*;
use vst3::Steinberg::*;
use vst3::{Class, ComPtr, ComWrapper, Interface};

const BUSES_MOST: i32 = 16;

fn yes(r: tresult) -> bool {
    r == kResultOk
}
fn text8(text: &[c_char]) -> String {
    let bytes: Vec<u8> = text.iter().take_while(|c| **c != 0).map(|c| *c as u8).collect();
    String::from_utf8_lossy(&bytes).chars().filter(|c| !c.is_control()).take(100).collect()
}
fn text16(text: &[TChar]) -> String {
    let units: Vec<u16> = text.iter().take_while(|c| **c != 0).map(|c| *c as u16).collect();
    String::from_utf16_lossy(&units).chars().filter(|c| !c.is_control()).take(100).collect()
}

/// The number of a class as everybody writes it. Windows keeps the first half in another order.
fn hex(id: &TUID) -> String {
    let order: [usize; 16] =
        if cfg!(windows) { [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15] } else { std::array::from_fn(|i| i) };
    order.iter().map(|i| format!("{:02X}", id[*i] as u8)).collect()
}

/// It can be a folder with a program for each system in it.
pub fn program(path: &Path) -> PathBuf {
    if path.is_file() {
        return path.into();
    }
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let cpu = if cfg!(target_arch = "aarch64") { "aarch64" } else { "x86_64" };
    // stays English
    let (folder, file) = match () {
        _ if cfg!(windows) => (if cpu == "aarch64" { "arm64-win".into() } else { format!("{cpu}-win") }, format!("{name}.vst3")),
        _ if cfg!(target_os = "macos") => ("MacOS".into(), name.to_string()),
        _ => (format!("{cpu}-linux"), format!("{name}.so")),
    };
    let folder = path.join("Contents").join(folder);
    let first = || std::fs::read_dir(&folder).ok()?.flatten().map(|f| f.path()).next();
    let named = folder.join(file);
    if named.is_file() { named } else { first().unwrap_or(named) }
}

#[cfg(target_os = "macos")]
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFURLCreateFromFileSystemRepresentation(a: *const c_void, path: *const u8, len: isize, folder: u8) -> *const c_void;
    fn CFBundleCreate(a: *const c_void, url: *const c_void) -> *const c_void;
}

pub struct Library {
    factory: ComPtr<IPluginFactory>,
    /// last, the one above lies in it. Never closed, many do not survive that, and the process ends anyway.
    _file: Option<libloading::Library>,
}

impl Library {
    pub fn open(path: &Path) -> Result<Library, String> {
        #[cfg(feature = "testing")]
        if path.starts_with(super::test_plugin::FILE) {
            return Ok(Library { factory: super::test_vst3::factory(), _file: None });
        }
        let no = || t!("This isn't a VST3 plugin").to_string();
        // SAFETY: this runs code of somebody else, that is why it has a process of its own. From here on the plugin keeps to the
        // standard or brings down only this process: each function is called as the standard says, on the main thread
        unsafe {
            #[cfg(unix)]
            let file = {
                use libloading::os::unix;
                let raw = unix::Library::new(program(path)).map_err(|e| e.to_string())?.into_raw();
                #[cfg(target_os = "macos")]
                let (start, with) = {
                    use std::os::unix::ffi::OsStrExt;
                    let name = path.as_os_str().as_bytes();
                    let url = CFURLCreateFromFileSystemRepresentation(std::ptr::null(), name.as_ptr(), name.len() as isize, 1);
                    let bundle = if url.is_null() { std::ptr::null() } else { CFBundleCreate(std::ptr::null(), url) };
                    (&b"bundleEntry\0"[..], bundle.cast_mut())
                };
                #[cfg(not(target_os = "macos"))]
                let (start, with) = (&b"ModuleEntry\0"[..], raw);
                let file = unix::Library::from_raw(raw);
                let entry = *file.get::<unsafe extern "C" fn(*mut c_void) -> bool>(start).map_err(|_| no())?;
                if !entry(with) {
                    return Err(refused(&String::from_utf8_lossy(&start[..start.len() - 1])));
                }
                libloading::Library::from(file)
            };
            #[cfg(windows)]
            let file = {
                let file = libloading::Library::new(program(path)).map_err(|e| e.to_string())?;
                // only some have it
                if let Ok(entry) = file.get::<unsafe extern "system" fn() -> bool>(b"InitDll\0")
                    && !entry()
                {
                    return Err(refused("InitDll"));
                }
                file
            };
            let get = *file.get::<unsafe extern "system" fn() -> *mut IPluginFactory>(b"GetPluginFactory\0").map_err(|_| no())?;
            let factory = ComPtr::from_raw(get()).ok_or_else(|| refused("GetPluginFactory"))?;
            Ok(Library { factory, _file: Some(file) })
        }
    }

    /// class numbers with what is known about them
    fn classes(&self) -> Vec<(TUID, About)> {
        let mut all = vec![];
        // SAFETY: the plugin fills in the structs when it says yes, zeros are good ones until then
        unsafe {
            let mut whole: PFactoryInfo = std::mem::zeroed();
            self.factory.getFactoryInfo(&mut whole);
            let two = self.factory.cast::<IPluginFactory2>();
            for i in 0..self.factory.countClasses().clamp(0, 1000) {
                let mut c: PClassInfo = std::mem::zeroed();
                if !yes(self.factory.getClassInfo(i, &mut c)) || text8(&c.category) != "Audio Module Class" {
                    continue;
                }
                let mut more: PClassInfo2 = std::mem::zeroed();
                let known = two.as_ref().is_some_and(|f| yes(f.getClassInfo2(i, &mut more)));
                // what plays notes has nothing to do with a sound that is there
                let sorts = text8(&more.subCategories);
                if sorts.contains("Instrument") && !sorts.contains("Fx") {
                    continue;
                }
                let maker = Some(text8(&more.vendor)).filter(|v| known && !v.is_empty()).unwrap_or(text8(&whole.vendor));
                all.push((c.cid, About { id: format!("vst3:{}", hex(&c.cid)), name: text8(&c.name), maker }));
            }
        }
        all
    }
    pub fn all(&self) -> Vec<About> {
        self.classes().into_iter().map(|c| c.1).collect()
    }

    /// # Safety
    /// `id` is the number of a class of this factory that has the interface `I`.
    unsafe fn create<I: Interface>(&self, id: &TUID) -> Option<ComPtr<I>> {
        let mut to = null_mut();
        // SAFETY: as promised above, and it gives a reference that belongs to us
        unsafe {
            let r = self.factory.createInstance(id.as_ptr(), I::IID.as_ptr().cast(), &mut to);
            if yes(r) { ComPtr::from_raw(to.cast()) } else { None }
        }
    }

    /// One of them, ready to get sound. `n` is what it is called in `Msg`.
    pub fn make(&self, id: &str, n: u32, tx: Sender<Msg>, state: Option<&[u8]>, offline: bool) -> Result<Running, String> {
        // these are our own, so this is for the compiler
        let gone = || refused("host");
        let whole = format!("vst3:{id}");
        let (class, _) = self.classes().into_iter().find(|c| c.1.id == whole).ok_or_else(not_in_file)?;
        let host = ComWrapper::new(Host).to_com_ptr::<IHostApplication>().ok_or_else(gone)?;
        let restarts = Arc::new(AtomicBool::new(false));
        let handler = ComWrapper::new(Handler { n, tx: tx.clone(), restarts: restarts.clone() })
            .to_com_ptr::<IComponentHandler>()
            .ok_or_else(gone)?;
        // SAFETY: on the main thread, in the order the standard asks for. `Main` keeps everything the plugin got a pointer to
        unsafe {
            let sound: ComPtr<IComponent> = self.create(&class).ok_or_else(|| refused("createInstance"))?;
            if !yes(sound.initialize(host.as_ptr().cast())) {
                return Err(refused("initialize"));
            }
            let works: ComPtr<IAudioProcessor> = sound.cast().ok_or_else(|| refused("IAudioProcessor"))?;
            let mut other: TUID = [0; 16];
            let (values, apart) = match sound.cast::<IEditController>() {
                Some(c) => (Some(c), false),
                None if yes(sound.getControllerClassId(&mut other)) => {
                    let c: Option<ComPtr<IEditController>> = self.create(&other);
                    (c.filter(|c| yes(c.initialize(host.as_ptr().cast()))), true)
                }
                None => (None, false),
            };
            if let Some(c) = &values {
                c.setComponentHandler(handler.as_ptr());
                if let (true, Some(a), Some(b)) = (apart, sound.cast::<IConnectionPoint>(), c.cast::<IConnectionPoint>()) {
                    a.connect(b.as_ptr());
                    b.connect(a.as_ptr());
                }
            }
            let view = Default::default();
            let main = Main { n, tx, sound, works: works.clone(), values, view, _host: host, _handler: handler };
            main.tell_values();
            state.map_or(Ok(()), |s| main.load(s))?;
            let heard = ComWrapper::new(Changes::default()).to_com_ptr::<IParameterChanges>().ok_or_else(gone)?;
            let mut r = Running { main, works, ports: [vec![], vec![]], goes: false, offline, heard, restarts };
            r.activate()?;
            Ok(r)
        }
    }
}

/// what the plugin sees of rustcut
struct Host;
impl Class for Host {
    type Interfaces = (IHostApplication,);
}
impl IHostApplicationTrait for Host {
    unsafe fn getName(&self, name: *mut String128) -> tresult {
        let mut all: String128 = [0; 128];
        all.iter_mut().zip("rustcut".encode_utf16()).for_each(|(to, c)| *to = c as TChar);
        // SAFETY: the plugin gives room for one
        unsafe { name.write(all) };
        kResultOk
    }
    /// the notes its two halves send each other
    unsafe fn createInstance(&self, cid: *mut TUID, _: *mut TUID, obj: *mut *mut c_void) -> tresult {
        // SAFETY: the plugin gives a number and room for a pointer, the reference is its own then
        unsafe {
            let id = std::mem::transmute::<TUID, [u8; 16]>(cid.read_unaligned());
            let made = match id {
                i if i == IMessage::IID => ComWrapper::new(Note::default()).to_com_ptr::<IMessage>().map(|p| p.into_raw().cast()),
                i if i == IAttributeList::IID => {
                    ComWrapper::new(List::default()).to_com_ptr::<IAttributeList>().map(|p| p.into_raw().cast())
                }
                _ => None,
            };
            obj.write(made.unwrap_or(null_mut()));
            if made.is_some() { kResultOk } else { kNoInterface }
        }
    }
}

struct Note {
    id: RefCell<CString>,
    list: ComPtr<IAttributeList>,
}
impl Default for Note {
    fn default() -> Note {
        Note { id: Default::default(), list: ComWrapper::new(List::default()).to_com_ptr().expect("a list is one") }
    }
}
impl Class for Note {
    type Interfaces = (IMessage,);
}
impl IMessageTrait for Note {
    unsafe fn getMessageID(&self) -> FIDString {
        self.id.borrow().as_ptr()
    }
    unsafe fn setMessageID(&self, id: FIDString) {
        if !id.is_null() {
            // SAFETY: the plugin gives a text that ends with a zero
            *self.id.borrow_mut() = unsafe { CStr::from_ptr(id) }.into();
        }
    }
    unsafe fn getAttributes(&self) -> *mut IAttributeList {
        self.list.as_ptr()
    }
}

enum Item {
    Int(i64),
    Float(f64),
    Text(Vec<TChar>),
    Bytes(Vec<u8>),
}
#[derive(Default)]
struct List(RefCell<HashMap<CString, Item>>);
impl List {
    /// # Safety
    /// `id` is null or ends with a zero.
    unsafe fn put(&self, id: AttrID, item: Item) -> tresult {
        if id.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: as promised above
        self.0.borrow_mut().insert(unsafe { CStr::from_ptr(id) }.into(), item);
        kResultOk
    }
    /// # Safety
    /// As for `put`.
    unsafe fn with(&self, id: AttrID, f: impl FnOnce(&Item) -> Option<()>) -> tresult {
        if id.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: as promised above
        let there = self.0.borrow().get(unsafe { CStr::from_ptr(id) }).and_then(f).is_some();
        if there { kResultOk } else { kResultFalse }
    }
}
impl Class for List {
    type Interfaces = (IAttributeList,);
}
// SAFETY: the plugin gives names that end with a zero, and room for what it asks for
#[allow(clippy::undocumented_unsafe_blocks)] // said once for all above
impl IAttributeListTrait for List {
    unsafe fn setInt(&self, id: AttrID, value: int64) -> tresult {
        unsafe { self.put(id, Item::Int(value)) }
    }
    unsafe fn getInt(&self, id: AttrID, value: *mut int64) -> tresult {
        unsafe { self.with(id, |i| if let Item::Int(v) = i { Some(value.write(*v)) } else { None }) }
    }
    unsafe fn setFloat(&self, id: AttrID, value: f64) -> tresult {
        unsafe { self.put(id, Item::Float(value)) }
    }
    unsafe fn getFloat(&self, id: AttrID, value: *mut f64) -> tresult {
        unsafe { self.with(id, |i| if let Item::Float(v) = i { Some(value.write(*v)) } else { None }) }
    }
    unsafe fn setString(&self, id: AttrID, string: *const TChar) -> tresult {
        // without an address it is an empty one, as for the bytes below
        let all = |i: &usize| !string.is_null() && unsafe { *string.add(*i) } != 0;
        let text = (0..STATE_MOST).take_while(all).map(|i| unsafe { *string.add(i) }).collect();
        unsafe { self.put(id, Item::Text(text)) }
    }
    unsafe fn getString(&self, id: AttrID, string: *mut TChar, bytes: uint32) -> tresult {
        let room = bytes as usize / size_of::<TChar>();
        unsafe {
            self.with(id, |i| {
                let Item::Text(t) = i else { return None };
                let n = t.len().min(room.checked_sub(1)?);
                string.copy_from_nonoverlapping(t.as_ptr(), n);
                string.add(n).write(0);
                Some(())
            })
        }
    }
    unsafe fn setBinary(&self, id: AttrID, data: *const c_void, bytes: uint32) -> tresult {
        if data.is_null() && bytes > 0 {
            return kInvalidArgument;
        }
        let all = if bytes == 0 { vec![] } else { unsafe { std::slice::from_raw_parts(data.cast(), bytes as usize) }.to_vec() };
        unsafe { self.put(id, Item::Bytes(all)) }
    }
    unsafe fn getBinary(&self, id: AttrID, data: *mut *const c_void, bytes: *mut uint32) -> tresult {
        unsafe {
            self.with(id, |i| {
                let Item::Bytes(b) = i else { return None };
                data.write(b.as_ptr().cast());
                bytes.write(b.len() as u32);
                Some(())
            })
        }
    }
}

struct Handler {
    n: u32,
    tx: Sender<Msg>,
    /// see `Running::restarts`
    restarts: Arc<AtomicBool>,
}
impl Class for Handler {
    type Interfaces = (IComponentHandler, IComponentHandler2);
}
impl IComponentHandlerTrait for Handler {
    unsafe fn beginEdit(&self, id: ParamID) -> tresult {
        _ = self.tx.send(Msg::Hand(self.n, id, true));
        kResultOk
    }
    unsafe fn performEdit(&self, id: ParamID, v: ParamValue) -> tresult {
        // the half with the sound knows nothing of it yet
        _ = self.tx.send(Msg::Pass(self.n, id, v as f32));
        _ = self.tx.send(Msg::Turned(self.n, id, v as f32));
        kResultOk
    }
    unsafe fn endEdit(&self, id: ParamID) -> tresult {
        _ = self.tx.send(Msg::Hand(self.n, id, false));
        kResultOk
    }
    unsafe fn restartComponent(&self, flags: int32) -> tresult {
        // its delay, its channels, or all of it
        const NEW: int32 = (RestartFlags_::kLatencyChanged | RestartFlags_::kIoChanged | RestartFlags_::kReloadComponent) as int32;
        if flags & NEW != 0 && !self.restarts.swap(true, SeqCst) {
            _ = self.tx.send(Msg::Restart(self.n));
        }
        // somebody has chosen a sound in its window
        if flags & RestartFlags_::kParamValuesChanged as int32 != 0 {
            _ = self.tx.send(Msg::Dirty(self.n));
        }
        kResultOk
    }
}
impl IComponentHandler2Trait for Handler {
    unsafe fn setDirty(&self, state: TBool) -> tresult {
        if state != 0 {
            _ = self.tx.send(Msg::Dirty(self.n));
        }
        kResultOk
    }
    unsafe fn requestOpenEditor(&self, _: FIDString) -> tresult {
        kResultFalse
    }
    unsafe fn startGroupEdit(&self) -> tresult {
        kResultOk
    }
    unsafe fn finishGroupEdit(&self) -> tresult {
        kResultOk
    }
}

/// what the window of a plugin sees of ours
struct Frame {
    n: u32,
    tx: Sender<Msg>,
}
impl Class for Frame {
    #[cfg(target_os = "linux")]
    type Interfaces = (IPlugFrame, Linux::IRunLoop);
    #[cfg(not(target_os = "linux"))]
    type Interfaces = (IPlugFrame,);
}
fn wide(r: &ViewRect) -> (u32, u32) {
    ((r.right - r.left).max(1) as u32, (r.bottom - r.top).max(1) as u32)
}
fn rect((w, h): (u32, u32)) -> ViewRect {
    ViewRect { left: 0, top: 0, right: w as i32, bottom: h as i32 }
}
impl IPlugFrameTrait for Frame {
    unsafe fn resizeView(&self, _: *mut IPlugView, size: *mut ViewRect) -> tresult {
        // SAFETY: the plugin gives one
        _ = self.tx.send(Msg::Resize(self.n, wide(unsafe { &*size })));
        kResultOk
    }
}
// SAFETY: the plugin gives pointers to objects of its own, and each is held until it takes it back
#[cfg(target_os = "linux")]
#[allow(clippy::undocumented_unsafe_blocks)] // said once for all above
impl Linux::IRunLoopTrait for Frame {
    unsafe fn registerEventHandler(&self, handler: *mut Linux::IEventHandler, fd: Linux::FileDescriptor) -> tresult {
        let Some(h) = (unsafe { ComRef::from_raw(handler) }).map(|h| h.to_com_ptr()) else { return kInvalidArgument };
        let what = libc::POLLIN | libc::POLLERR | libc::POLLHUP;
        window::call_when((self.n, handler as usize), fd, what, move |_| unsafe { Linux::IEventHandlerTrait::onFDIsSet(&h, fd) });
        kResultOk
    }
    unsafe fn unregisterEventHandler(&self, handler: *mut Linux::IEventHandler) -> tresult {
        if window::call_no_more((self.n, handler as usize)) { kResultOk } else { kResultFalse }
    }
    unsafe fn registerTimer(&self, handler: *mut Linux::ITimerHandler, ms: Linux::TimerInterval) -> tresult {
        let Some(h) = (unsafe { ComRef::from_raw(handler) }).map(|h| h.to_com_ptr()) else { return kInvalidArgument };
        let every = std::time::Duration::from_millis(ms);
        window::call_every((self.n, handler as usize), every, move |_| unsafe { Linux::ITimerHandlerTrait::onTimer(&h) });
        kResultOk
    }
    unsafe fn unregisterTimer(&self, handler: *mut Linux::ITimerHandler) -> tresult {
        if window::call_no_more((self.n, handler as usize)) { kResultOk } else { kResultFalse }
    }
}

/// bytes that a plugin reads or writes
#[derive(Default)]
struct Bytes {
    all: RefCell<Vec<u8>>,
    at: Cell<usize>,
    full: Cell<bool>,
}
impl Class for Bytes {
    type Interfaces = (IBStream,);
}
// SAFETY: the plugin has as many bytes, or room for them, as it says. The pointers for how many it was may be null.
#[allow(clippy::undocumented_unsafe_blocks)] // said once for all above
impl IBStreamTrait for Bytes {
    unsafe fn read(&self, to: *mut c_void, n: int32, was: *mut int32) -> tresult {
        let all = self.all.borrow();
        let n = (n.max(0) as usize).min(all.len().saturating_sub(self.at.get()));
        unsafe {
            if n > 0 {
                to.cast::<u8>().copy_from_nonoverlapping(all.as_ptr().add(self.at.get()), n);
            }
            if !was.is_null() {
                was.write(n as i32);
            }
        }
        self.at.set(self.at.get() + n);
        kResultOk
    }
    unsafe fn write(&self, from: *mut c_void, n: int32, was: *mut int32) -> tresult {
        let (n, at, mut all) = (n.max(0) as usize, self.at.get(), self.all.borrow_mut());
        self.full.set(self.full.get() || at + n > STATE_MOST);
        if at + n > STATE_MOST || from.is_null() && n > 0 {
            return kResultFalse;
        }
        unsafe {
            if n > 0 {
                let end = all.len().max(at + n);
                all.resize(end, 0);
                all[at..at + n].copy_from_slice(std::slice::from_raw_parts(from.cast(), n));
            }
            if !was.is_null() {
                was.write(n as i32);
            }
        }
        self.at.set(at + n);
        kResultOk
    }
    unsafe fn seek(&self, pos: int64, mode: int32, now: *mut int64) -> tresult {
        let from = match mode {
            0 => 0,
            1 => self.at.get() as i64,
            _ => self.all.borrow().len() as i64,
        };
        let at = from.saturating_add(pos).clamp(0, STATE_MOST as i64);
        self.at.set(at as usize);
        if !now.is_null() {
            unsafe { now.write(at) };
        }
        kResultOk
    }
    unsafe fn tell(&self, pos: *mut int64) -> tresult {
        if pos.is_null() {
            return kInvalidArgument;
        }
        unsafe { pos.write(self.at.get() as i64) };
        kResultOk
    }
}
fn stream(bytes: &[u8]) -> (ComWrapper<Bytes>, ComPtr<IBStream>) {
    let s = ComWrapper::new(Bytes { all: RefCell::new(bytes.to_vec()), ..Default::default() });
    let p = s.to_com_ptr().expect("it is one");
    (s, p)
}

/// Values that are other ones from this chunk on, or what a plugin says about them, which nobody reads yet.
#[derive(Default)]
struct Changes(Vec<ComPtr<IParamValueQueue>>);
impl Class for Changes {
    type Interfaces = (IParameterChanges,);
}
impl IParameterChangesTrait for Changes {
    unsafe fn getParameterCount(&self) -> int32 {
        self.0.len() as i32
    }
    unsafe fn getParameterData(&self, i: int32) -> *mut IParamValueQueue {
        self.0.get(i as usize).map_or(null_mut(), |q| q.as_ptr())
    }
    unsafe fn addParameterData(&self, _: *const ParamID, _: *mut int32) -> *mut IParamValueQueue {
        null_mut()
    }
}
struct Queue(ParamID, ParamValue);
impl Class for Queue {
    type Interfaces = (IParamValueQueue,);
}
impl IParamValueQueueTrait for Queue {
    unsafe fn getParameterId(&self) -> ParamID {
        self.0
    }
    unsafe fn getPointCount(&self) -> int32 {
        1
    }
    unsafe fn getPoint(&self, i: int32, at: *mut int32, value: *mut ParamValue) -> tresult {
        if i != 0 {
            return kInvalidArgument;
        }
        // SAFETY: the plugin gives room for both
        unsafe {
            at.write(0);
            value.write(self.1);
        }
        kResultOk
    }
    unsafe fn addPoint(&self, _: int32, _: ParamValue, _: *mut int32) -> tresult {
        kResultFalse
    }
}

/// What the main thread may do with a plugin while another thread has it for sound.
#[derive(Clone)]
pub struct Main {
    n: u32,
    tx: Sender<Msg>,
    sound: ComPtr<IComponent>,
    works: ComPtr<IAudioProcessor>,
    values: Option<ComPtr<IEditController>>,
    /// what its window shows, while there is one
    view: Rc<RefCell<Option<ComPtr<IPlugView>>>>,
    _host: ComPtr<IHostApplication>,
    _handler: ComPtr<IComponentHandler>,
}

// SAFETY, for all of `Main`: it is on the main thread, and what a pointer leads to lives as long as the call.
#[allow(clippy::undocumented_unsafe_blocks)] // said once for all above
impl Main {
    /// the half with the values hears how the other one is set
    fn tell_values(&self) {
        let Some(c) = &self.values else { return };
        let (bytes, s) = stream(&[]);
        unsafe {
            if yes(self.sound.getState(s.as_ptr())) {
                bytes.at.set(0);
                c.setComponentState(s.as_ptr());
            }
        }
    }
    pub fn delay(&self) -> u32 {
        unsafe { self.works.getLatencySamples() }
    }
    /// The length of the first part, the state of the half with the sound, and the one of the half with the values.
    pub fn save(&self) -> Saved {
        let get = |f: &dyn Fn(*mut IBStream) -> tresult| {
            let (bytes, s) = stream(&[]);
            let done = yes(f(s.as_ptr()));
            match bytes.all.take() {
                _ if bytes.full.get() => Err(Unsaved::TooLarge),
                all if done || all.is_empty() => Ok(all),
                _ => Err(Unsaved::Refused),
            }
        };
        let sound = get(&|s| unsafe { self.sound.getState(s) })?;
        let values = get(&|s| self.values.as_ref().map_or(kResultFalse, |c| unsafe { c.getState(s) }))?;
        if sound.is_empty() && values.is_empty() {
            return Ok(vec![]);
        }
        let all = [&(sound.len() as u32).to_le_bytes()[..], &sound, &values].concat();
        if all.len() <= STATE_MOST { Ok(all) } else { Err(Unsaved::TooLarge) }
    }
    pub fn load(&self, state: &[u8]) -> Result<(), String> {
        let Some((len, rest)) = state.split_first_chunk::<4>() else { return Err(damaged_settings()) };
        let Some((sound, values)) = rest.split_at_checked(u32::from_le_bytes(*len) as usize) else {
            return Err(damaged_settings());
        };
        unsafe {
            if !sound.is_empty() && !yes(self.sound.setState(stream(sound).1.as_ptr())) {
                return Err(refused_settings());
            }
            if let Some(c) = &self.values {
                if !sound.is_empty() {
                    c.setComponentState(stream(sound).1.as_ptr());
                }
                if !values.is_empty() {
                    c.setState(stream(values).1.as_ptr());
                }
            }
        }
        Ok(())
    }
    /// a CLAP plugin asks for that
    pub fn call(&self) {}
    /// Its window shows these values, the half with the sound has them already.
    pub fn follow(&self, turned: &[(u32, f32)]) {
        let Some(c) = &self.values else { return };
        turned.iter().for_each(|(id, v)| _ = unsafe { c.setParamNormalized(*id, v.clamp(0.0, 1.0) as f64) });
    }
    /// Whether it has something for a window only turns out in `open`.
    pub fn shows(&self) -> bool {
        self.values.is_some()
    }
    /// Puts what it shows into this window.
    pub fn open(&self, parent: usize, scale: f64) -> Result<Inside, String> {
        let kind = match () {
            _ if cfg!(windows) => kPlatformTypeHWND,
            _ if cfg!(target_os = "macos") => kPlatformTypeNSView,
            _ => kPlatformTypeX11EmbedWindowID,
        };
        unsafe {
            let view = self.values.as_ref().and_then(|c| ComPtr::from_raw(c.createView(ViewType::kEditor))).ok_or_else(window::nothing)?;
            if !yes(view.isPlatformTypeSupported(kind)) {
                return Err(window::refused("isPlatformTypeSupported"));
            }
            let frame = ComWrapper::new(Frame { n: self.n, tx: self.tx.clone() }).to_com_ptr::<IPlugFrame>().ok_or_else(window::nothing)?;
            view.setFrame(frame.as_ptr());
            if let (false, Some(s)) = (cfg!(target_os = "macos"), view.cast::<IPlugViewContentScaleSupport>()) {
                s.setContentScaleFactor(scale as f32);
            }
            // some know their size only now, and some have to be asked before
            let mut size = rect((640, 480));
            view.getSize(&mut size);
            if !yes(view.attached(parent as *mut c_void, kind)) {
                view.setFrame(null_mut());
                return Err(window::refused("attached"));
            }
            view.getSize(&mut size);
            let resizes = yes(view.canResize());
            *self.view.borrow_mut() = Some(view);
            Ok(Inside { size: wide(&size), resizes })
        }
    }
    /// Be as large as this. Says how large it is then.
    pub fn fit(&self, size: (u32, u32)) -> (u32, u32) {
        let Some(view) = self.view.borrow().clone() else { return size };
        let mut to = rect(size);
        unsafe {
            if yes(view.canResize()) {
                view.checkSizeConstraint(&mut to);
            }
            view.onSize(&mut to);
        }
        wide(&to)
    }
    pub fn close(&self) {
        let view = self.view.borrow_mut().take();
        if let Some(v) = view {
            unsafe {
                v.setFrame(null_mut());
                v.removed();
            }
        }
    }
    /// All values go from 0 to 1 here.
    pub fn values(&self) -> Vec<Value> {
        let Some(c) = &self.values else { return vec![] };
        let one = |i: i32| unsafe {
            let mut v: ParameterInfo = std::mem::zeroed();
            let hidden = (ParameterInfo_::ParameterFlags_::kIsHidden | ParameterInfo_::ParameterFlags_::kIsReadOnly) as i32;
            let automates = ParameterInfo_::ParameterFlags_::kCanAutomate as i32;
            if !yes(c.getParameterInfo(i, &mut v)) || v.flags & hidden != 0 || v.flags & automates == 0 {
                return None;
            }
            let step = if v.stepCount > 0 { 1.0 / v.stepCount as f64 } else { 0.0 };
            let numbers = [0.0, 1.0, v.defaultNormalizedValue, c.getParamNormalized(v.id), step].map(|x| x as f32);
            Some(Value { id: v.id, name: text16(&v.title), part: String::new(), numbers })
        };
        let n = unsafe { c.getParameterCount() }.clamp(0, VALUES_MOST as i32);
        (0..n).filter_map(one).collect()
    }
    pub fn text(&self, id: u32, v: f32) -> String {
        let Some(c) = &self.values else { return String::new() };
        let mut text: String128 = [0; 128];
        if unsafe { yes(c.getParamStringByValue(id, v as f64, &mut text)) } { text16(&text) } else { String::new() }
    }
}

pub struct Running {
    main: Main,
    works: ComPtr<IAudioProcessor>,
    /// what goes in and what comes out, the first of each is the main one
    ports: [Vec<Port>; 2],
    goes: bool,
    offline: bool,
    /// what the plugin says about its values goes in here
    heard: ComPtr<IParameterChanges>,
    restarts: Arc<AtomicBool>,
}

// SAFETY: a plugin may be handed from its main thread to the one for sound and back, the standard says which thread calls what.
// `Main` stays behind on the main thread, and both only count references in a way that threads may share.
unsafe impl Send for Running {}

impl Running {
    pub fn main(&self) -> Main {
        self.main.clone()
    }
    /// It wants to be started again, and what it makes until then is not right.
    pub fn restarts(&self) -> bool {
        self.restarts.load(SeqCst)
    }

    /// on the main thread
    pub fn activate(&mut self) -> Result<(), String> {
        self.restarts.store(false, SeqCst);
        let sound = &self.main.sound;
        // SAFETY: on the main thread, it is not active, and it fills in the structs when it says yes
        unsafe {
            let count = |dir: BusDirections| sound.getBusCount(MediaTypes_::kAudio as i32, dir as i32).clamp(0, BUSES_MOST);
            let ways = [BusDirections_::kInput, BusDirections_::kOutput];
            let arrangement = |dir: BusDirections, i: i32| {
                let mut now: SpeakerArrangement = 0;
                self.works.getBusArrangement(dir as i32, i, &mut now);
                now
            };
            let mut wanted =
                ways.map(|w| (0..count(w)).map(|i| if i == 0 { SpeakerArr::kStereo } else { arrangement(w, i) }).collect::<Vec<_>>());
            let [ins, outs] = &mut wanted;
            // when it says no it stays as it is, with one channel for example
            self.works.setBusArrangements(ins.as_mut_ptr(), ins.len() as i32, outs.as_mut_ptr(), outs.len() as i32);
            for (k, w) in ways.into_iter().enumerate() {
                self.ports[k].clear();
                for i in 0..count(w) {
                    let mut info: BusInfo = std::mem::zeroed();
                    let known = yes(sound.getBusInfo(MediaTypes_::kAudio as i32, w as i32, i, &mut info));
                    let channels = if known { info.channelCount.clamp(0, 64) } else { 0 };
                    self.ports[k].push((0..channels).map(|_| Box::new([0.0; CHUNK])).collect());
                    sound.activateBus(MediaTypes_::kAudio as i32, w as i32, i, (i == 0) as u8);
                }
            }
            let mode = if self.offline { ProcessModes_::kOffline } else { ProcessModes_::kRealtime };
            let mut setup = ProcessSetup {
                processMode: mode as i32,
                symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
                maxSamplesPerBlock: CHUNK as i32,
                sampleRate: SR as f64,
            };
            match () {
                _ if !yes(self.works.canProcessSampleSize(setup.symbolicSampleSize)) => Err(refused("canProcessSampleSize")),
                _ if !yes(self.works.setupProcessing(&mut setup)) => Err(refused("setupProcessing")),
                _ if !yes(sound.setActive(1)) => Err(refused("setActive")),
                _ => Ok(()),
            }
        }
    }
    /// on the main thread, after `rest`
    pub fn deactivate(&mut self) {
        // SAFETY: it is active and gets no sound now
        unsafe { self.main.sound.setActive(0) };
    }
    pub fn channels(&self) -> [usize; 2] {
        [0, 1].map(|i| self.ports[i].first().map_or(0, |p| p.len()))
    }
    /// on the thread for sound, like all below
    pub fn reset(&mut self) {
        self.rest();
    }
    pub fn rest(&mut self) {
        if std::mem::take(&mut self.goes) {
            // SAFETY: `run` has started it
            unsafe { self.works.setProcessing(0) };
        }
    }
    pub fn run(&mut self, chunk: &mut Chunk, side: Option<usize>, turned: &[(u32, f32)], at: Moment) -> bool {
        put_in(&mut self.ports[0], chunk, side);
        if !self.goes {
            // many do not know this and say no
            // SAFETY: it is active
            unsafe { self.works.setProcessing(1) };
            self.goes = true;
        }
        let queue = |t: &(u32, f32)| ComWrapper::new(Queue(t.0, t.1.clamp(0.0, 1.0) as f64)).to_com_ptr();
        let new = ComWrapper::new(Changes(turned.iter().filter_map(queue).collect())).to_com_ptr::<IParameterChanges>();
        let mut places = places(&mut self.ports);
        let buffer = |c: &mut Vec<*mut f32>| AudioBusBuffers {
            numChannels: c.len() as i32,
            silenceFlags: 0,
            __field0: AudioBusBuffers__type0 { channelBuffers32: c.as_mut_ptr() },
        };
        let [mut ins, mut outs] = places.each_mut().map(|p| p.iter_mut().map(buffer).collect::<Vec<_>>());
        use ProcessContext_::StatesAndFlags_::*;
        // SAFETY: zeros are a good one
        let mut song = ProcessContext {
            state: (kPlaying | kProjectTimeMusicValid | kTempoValid | kBarPositionValid | kTimeSigValid) as u32,
            sampleRate: SR as f64,
            projectTimeSamples: at.sample as i64,
            projectTimeMusic: at.beats,
            barPositionMusic: at.bar(),
            tempo: at.bpm,
            timeSigNumerator: 4,
            timeSigDenominator: 4,
            ..unsafe { std::mem::zeroed() }
        };
        let mut now = ProcessData {
            processMode: if self.offline { ProcessModes_::kOffline } else { ProcessModes_::kRealtime } as i32,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
            numSamples: CHUNK as i32,
            numInputs: ins.len() as i32,
            numOutputs: outs.len() as i32,
            inputs: ins.as_mut_ptr(),
            outputs: outs.as_mut_ptr(),
            inputParameterChanges: new.as_ref().map_or(null_mut(), |n| n.as_ptr()),
            outputParameterChanges: self.heard.as_ptr(),
            inputEvents: null_mut(),
            outputEvents: null_mut(),
            processContext: &mut song,
        };
        // SAFETY: all of it lives until the call is over, and every channel has room for CHUNK samples
        if !yes(unsafe { self.works.process(&mut now) }) {
            return false;
        }
        take_out(&self.ports[1], chunk, side);
        true
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        window::forget(self.main.n);
        // SAFETY: on the main thread, and nobody else has it. Its two halves let go of each other first
        unsafe {
            let m = &self.main;
            let apart = m.values.as_ref().filter(|_| m.sound.cast::<IEditController>().is_none());
            if let Some(c) = apart {
                if let (Some(a), Some(b)) = (m.sound.cast::<IConnectionPoint>(), c.cast::<IConnectionPoint>()) {
                    a.disconnect(b.as_ptr());
                    b.disconnect(a.as_ptr());
                }
                c.setComponentHandler(null_mut());
                c.terminate();
            }
            m.sound.terminate();
        }
    }
}

#[test]
#[allow(clippy::undocumented_unsafe_blocks)] // all pointers are to what lies here, or null with a length of 0
fn nothing_is_not_wrong() {
    let list = ComWrapper::new(List::default()).to_com_ptr::<IAttributeList>().unwrap();
    let (mut at, mut n) = (std::ptr::null(), 5);
    let id = c"a".as_ptr();
    unsafe {
        assert_eq!(list.setBinary(id, std::ptr::null(), 0), kResultOk);
        assert_eq!((list.getBinary(id, &mut at, &mut n), n), (kResultOk, 0));
        assert_eq!(list.setBinary(id, std::ptr::null(), 4), kInvalidArgument);
        let mut text = [7 as TChar; 4];
        assert_eq!(list.setString(id, std::ptr::null()), kResultOk);
        assert_eq!((list.getString(id, text.as_mut_ptr(), 8), text[0]), (kResultOk, 0));
        let (_, s) = stream(b"abc");
        let mut n = 5;
        assert_eq!((s.read(null_mut(), 0, &mut n), n), (kResultOk, 0));
        assert_eq!((s.write(null_mut(), 0, &mut n), n), (kResultOk, 0));
    }
}
