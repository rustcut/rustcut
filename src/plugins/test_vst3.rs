//! A VST3 file inside of the test program: one plugin that makes everything half as loud, one that is 1000 samples late too, and one
//! for each way in which real ones answer when rustcut turns their gain.
// SAFETY, for all of this file: only our own host calls it, with pointers that are good as long as the call
#![allow(clippy::undocumented_unsafe_blocks)]
use super::test_plugin::DELAY;
use crate::audio::CHUNK;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::{c_char, c_void};
use vst3::Steinberg::Vst::*;
use vst3::Steinberg::*;
use vst3::{Class, ComPtr, ComRef, ComWrapper};

/// The first says nothing. The others say the same value, a rounded one, the one before it a moment later, that something is not
/// saved, that values have changed, or all of that. "Many" has more values than are shown at once,
/// and "Crash" does so when it is turned up.
// stays English
const NAMES: [&str; 12] = ["Half", "Late", "Same", "Rounded", "Old", "Dirty", "Changed", "All", "Many", "Slow", "Crash", "Clock"];
/// the number of the one with this name
#[cfg(feature = "testing")]
pub fn id(name: &str) -> String {
    let i = NAMES.iter().position(|n| n.eq_ignore_ascii_case(name)).unwrap();
    format!("{:02X}", i + 1).repeat(16)
}
/// where the gain is among the many
const MANY: i32 = 40;

struct Factory;
pub fn factory() -> ComPtr<IPluginFactory> {
    ComWrapper::new(Factory).to_com_ptr().unwrap()
}
impl Class for Factory {
    type Interfaces = (IPluginFactory,);
}
fn put(to: &mut [c_char], text: &str) {
    to.iter_mut().zip(text.bytes()).for_each(|(to, b)| *to = b as c_char);
}
impl IPluginFactoryTrait for Factory {
    unsafe fn getFactoryInfo(&self, info: *mut PFactoryInfo) -> tresult {
        unsafe { put(&mut (*info).vendor, "rustcut") };
        kResultOk
    }
    unsafe fn countClasses(&self) -> int32 {
        NAMES.len() as i32 + 1
    }
    // stays English
    unsafe fn getClassInfo(&self, i: int32, info: *mut PClassInfo) -> tresult {
        unsafe {
            (*info).cid = [i as c_char + 1; 16];
            let name = NAMES.get(i as usize);
            put(&mut (*info).name, name.unwrap_or(&"Its window"));
            put(&mut (*info).category, if name.is_some() { "Audio Module Class" } else { "Component Controller Class" });
        }
        kResultOk
    }
    unsafe fn createInstance(&self, cid: FIDString, iid: FIDString, obj: *mut *mut c_void) -> tresult {
        let name = NAMES[unsafe { *cid } as usize - 1];
        let line = RefCell::new([[0.0; 2]; DELAY].into());
        let new = State { name, late: name == "Late", gain: Cell::new(0.5), line, told: Cell::new(0.5), host: Default::default() };
        let p = ComWrapper::new(new).to_com_ptr::<FUnknown>().unwrap();
        let p = std::mem::ManuallyDrop::new(p);
        unsafe {
            let r = ((*(*p.as_ptr()).vtbl).queryInterface)(p.as_ptr(), iid.cast(), obj);
            ((*(*p.as_ptr()).vtbl).release)(p.as_ptr());
            r
        }
    }
}

struct State {
    name: &'static str,
    late: bool,
    /// what its half with the values was told last, and who wants to hear about them
    told: Cell<f64>,
    host: RefCell<Option<ComPtr<IComponentHandler>>>,
    gain: Cell<f32>,
    line: RefCell<VecDeque<[f32; 2]>>,
}
impl State {
    // stays English
    fn answer(&self, v: f64) {
        let before = self.told.replace(v);
        let Some(host) = self.host.borrow().clone() else { return };
        let is = |name: &str| self.name == name || self.name == "All";
        let hand = |host: &ComPtr<IComponentHandler>, v: f64| unsafe {
            host.beginEdit(7);
            host.performEdit(7, v);
            host.endEdit(7);
        };
        if is("Same") {
            hand(&host, v);
        }
        if is("Rounded") {
            hand(&host, (v * 5.0).round() / 5.0);
        }
        if is("Dirty") {
            unsafe { host.cast::<IComponentHandler2>().unwrap().setDirty(1) };
        }
        if is("Changed") {
            unsafe { host.restartComponent(RestartFlags_::kParamValuesChanged as i32) };
        }
        if is("Old") {
            let host = Everywhere(host);
            std::thread::spawn(move || {
                let host = host;
                std::thread::sleep(std::time::Duration::from_millis(12));
                hand(&host.0, before);
            });
        }
    }
}
/// others do that with a clock on the main thread, and our host takes it from everywhere
struct Everywhere(ComPtr<IComponentHandler>);
unsafe impl Send for Everywhere {}

/// a window with nothing in it
struct View;
impl Class for View {
    type Interfaces = (IPlugView,);
}
impl IPlugViewTrait for View {
    unsafe fn isPlatformTypeSupported(&self, _: FIDString) -> tresult {
        kResultOk
    }
    unsafe fn attached(&self, _: *mut c_void, _: FIDString) -> tresult {
        kResultOk
    }
    unsafe fn removed(&self) -> tresult {
        kResultOk
    }
    unsafe fn onWheel(&self, _: f32) -> tresult {
        kResultFalse
    }
    unsafe fn onKeyDown(&self, _: char16, _: int16, _: int16) -> tresult {
        kResultFalse
    }
    unsafe fn onKeyUp(&self, _: char16, _: int16, _: int16) -> tresult {
        kResultFalse
    }
    unsafe fn getSize(&self, size: *mut ViewRect) -> tresult {
        unsafe { size.write(ViewRect { left: 0, top: 0, right: 240, bottom: 120 }) };
        kResultOk
    }
    unsafe fn onSize(&self, _: *mut ViewRect) -> tresult {
        kResultOk
    }
    unsafe fn onFocus(&self, _: TBool) -> tresult {
        kResultOk
    }
    unsafe fn setFrame(&self, _: *mut IPlugFrame) -> tresult {
        kResultOk
    }
    unsafe fn canResize(&self) -> tresult {
        kResultFalse
    }
    unsafe fn checkSizeConstraint(&self, _: *mut ViewRect) -> tresult {
        kResultFalse
    }
}

impl Class for State {
    type Interfaces = (IComponent, IAudioProcessor, IEditController);
}
impl IPluginBaseTrait for State {
    unsafe fn initialize(&self, host: *mut FUnknown) -> tresult {
        if host.is_null() { kResultFalse } else { kResultOk }
    }
    unsafe fn terminate(&self) -> tresult {
        kResultOk
    }
}
impl IComponentTrait for State {
    unsafe fn getControllerClassId(&self, _: *mut TUID) -> tresult {
        kNotImplemented
    }
    unsafe fn setIoMode(&self, _: IoMode) -> tresult {
        kNotImplemented
    }
    unsafe fn getBusCount(&self, _: MediaType, _: BusDirection) -> int32 {
        1
    }
    unsafe fn getBusInfo(&self, _: MediaType, _: BusDirection, _: int32, bus: *mut BusInfo) -> tresult {
        unsafe { (*bus).channelCount = 2 };
        kResultOk
    }
    unsafe fn getRoutingInfo(&self, _: *mut RoutingInfo, _: *mut RoutingInfo) -> tresult {
        kNotImplemented
    }
    unsafe fn activateBus(&self, _: MediaType, _: BusDirection, _: int32, _: TBool) -> tresult {
        kResultOk
    }
    unsafe fn setActive(&self, on: TBool) -> tresult {
        if on == 0 {
            self.line.borrow_mut().iter_mut().for_each(|v| *v = [0.0; 2]);
        }
        kResultOk
    }
    unsafe fn setState(&self, from: *mut IBStream) -> tresult {
        let (mut b, mut n) = ([0u8; 4], 0);
        unsafe { ComRef::from_raw(from).unwrap().read(b.as_mut_ptr().cast(), 4, &mut n) };
        if n != 4 {
            return kResultFalse;
        }
        self.gain.set(f32::from_le_bytes(b));
        kResultOk
    }
    unsafe fn getState(&self, to: *mut IBStream) -> tresult {
        let mut b = self.gain.get().to_le_bytes();
        unsafe {
            let to = ComRef::from_raw(to).unwrap();
            // real ones write lists that are empty
            assert_eq!(to.write(std::ptr::null_mut(), 0, std::ptr::null_mut()), kResultOk);
            to.write(b.as_mut_ptr().cast(), 4, std::ptr::null_mut())
        }
    }
}
impl IAudioProcessorTrait for State {
    unsafe fn setBusArrangements(&self, _: *mut SpeakerArrangement, _: int32, _: *mut SpeakerArrangement, _: int32) -> tresult {
        kResultOk
    }
    unsafe fn getBusArrangement(&self, _: BusDirection, _: int32, arr: *mut SpeakerArrangement) -> tresult {
        unsafe { arr.write(SpeakerArr::kStereo) };
        kResultOk
    }
    unsafe fn canProcessSampleSize(&self, size: int32) -> tresult {
        if size == 0 { kResultOk } else { kResultFalse }
    }
    unsafe fn getLatencySamples(&self) -> uint32 {
        if self.late { DELAY as u32 } else { 0 }
    }
    unsafe fn setupProcessing(&self, _: *mut ProcessSetup) -> tresult {
        kResultOk
    }
    unsafe fn setProcessing(&self, on: TBool) -> tresult {
        if on == 0 {
            self.line.borrow_mut().iter_mut().for_each(|v| *v = [0.0; 2]);
        }
        kNotImplemented
    }
    // stays English
    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        unsafe {
            let d = &*data;
            assert!(d.numSamples as usize == CHUNK && d.numInputs == 1 && d.numOutputs == 1);
            let new = ComRef::from_raw(d.inputParameterChanges).unwrap();
            for i in 0..new.getParameterCount() {
                let q = ComRef::from_raw(new.getParameterData(i)).unwrap();
                let (mut at, mut v) = (0, 0.0);
                q.getPoint(q.getPointCount() - 1, &mut at, &mut v);
                if q.getParameterId() == 7 {
                    self.gain.set(v as f32);
                }
            }
            if self.name == "Slow" {
                std::thread::sleep(std::time::Duration::from_millis(8));
            }
            if self.name == "Crash" && self.gain.get() > 0.8 {
                std::process::abort();
            }
            let (from, to) = ((*d.inputs).__field0.channelBuffers32, (*d.outputs).__field0.channelBuffers32);
            if self.name == "Clock" {
                let t = &*d.processContext;
                let v = [t.projectTimeMusic / 100.0, t.tempo / 1000.0];
                (0..2).for_each(|c| std::slice::from_raw_parts_mut(*to.add(c), CHUNK).fill(v[c] as f32));
                return kResultOk;
            }
            let mut line = self.line.borrow_mut();
            for i in 0..CHUNK {
                let mut v = [0, 1].map(|c| *(*from.add(c)).add(i));
                if self.late {
                    line.push_back(v);
                    v = line.pop_front().unwrap();
                }
                (0..2).for_each(|c| *(*to.add(c)).add(i) = v[c] * self.gain.get());
            }
        }
        kResultOk
    }
    unsafe fn getTailSamples(&self) -> uint32 {
        0
    }
}
impl IEditControllerTrait for State {
    unsafe fn setComponentState(&self, _: *mut IBStream) -> tresult {
        kResultOk
    }
    unsafe fn setState(&self, _: *mut IBStream) -> tresult {
        kNotImplemented
    }
    unsafe fn getState(&self, _: *mut IBStream) -> tresult {
        kNotImplemented
    }
    unsafe fn getParameterCount(&self) -> int32 {
        if self.name == "Many" { MANY + 1 } else { 1 }
    }
    // stays English
    unsafe fn getParameterInfo(&self, i: int32, info: *mut ParameterInfo) -> tresult {
        let gain = i + 1 == unsafe { self.getParameterCount() };
        let name = if gain { "Gain".into() } else { format!("Number {i}") };
        unsafe {
            (*info).id = if gain { 7 } else { 100 + i as u32 };
            (*info).title.iter_mut().zip(name.encode_utf16()).for_each(|(to, c)| *to = c as TChar);
            (*info).defaultNormalizedValue = 0.5;
            (*info).flags = ParameterInfo_::ParameterFlags_::kCanAutomate as i32;
        }
        kResultOk
    }
    // stays English
    unsafe fn getParamStringByValue(&self, _: ParamID, v: ParamValue, to: *mut String128) -> tresult {
        unsafe { (*to).iter_mut().zip(format!("{:.0} per cent", v * 100.0).encode_utf16()).for_each(|(to, c)| *to = c as TChar) };
        kResultOk
    }
    unsafe fn getParamValueByString(&self, _: ParamID, _: *mut TChar, _: *mut ParamValue) -> tresult {
        kNotImplemented
    }
    unsafe fn normalizedParamToPlain(&self, _: ParamID, v: ParamValue) -> ParamValue {
        v
    }
    unsafe fn plainParamToNormalized(&self, _: ParamID, v: ParamValue) -> ParamValue {
        v
    }
    unsafe fn getParamNormalized(&self, _: ParamID) -> ParamValue {
        self.gain.get() as f64
    }
    unsafe fn setParamNormalized(&self, id: ParamID, v: ParamValue) -> tresult {
        if id == 7 {
            self.answer(v);
        }
        kResultOk
    }
    unsafe fn setComponentHandler(&self, host: *mut IComponentHandler) -> tresult {
        *self.host.borrow_mut() = unsafe { ComRef::from_raw(host) }.map(|h| h.to_com_ptr());
        kResultOk
    }
    unsafe fn createView(&self, _: FIDString) -> *mut IPlugView {
        ComWrapper::new(View).to_com_ptr::<IPlugView>().unwrap().into_raw()
    }
}
