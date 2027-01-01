//! Windows: gamepads from Windows.Gaming.Input, MIDI from winmm, jog wheels as HID devices. One thread that sleeps until the system
//! says that something was plugged in. Only while a gamepad is there and the window is in front it looks at it again and again, as
//! Windows does not tell when a button is pressed.
use super::pad::{self, Look};
use super::wheel::{self, Report};
use super::{Feed, Kind, Trouble, midi};
use crate::lock::Mutex;
use std::collections::BTreeSet;
use std::ffi::c_void;
use std::io::Read;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};
use windows::Foundation::EventHandler;
use windows::Gaming::Input::{GameControllerSwitchPosition, Gamepad, GamepadButtons, RawGameController};
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::core::{GUID, PCWSTR};

/// quick enough for a hand, and slower when nobody has touched it for a while
const QUICK: Duration = Duration::from_millis(8);
const SLOW: Duration = Duration::from_millis(30);
const RESTS: Duration = Duration::from_secs(10);
/// some are known to winmm only a while after the system has told of them
const LATER: Duration = Duration::from_millis(800);

enum Bell {
    /// front or over may have changed
    Ring,
    /// something was plugged in or out
    Plug,
}

pub struct Source(Sender<Bell>);

pub fn open(feed: Feed) -> Source {
    let (tx, rx) = channel();
    let plug = tx.clone();
    std::thread::spawn(move || listen(&feed, &rx, plug));
    Source(tx)
}

impl Source {
    pub fn bell(&mut self) {
        let _ = self.0.send(Bell::Ring);
    }
}

fn listen(feed: &Feed, bell: &Receiver<Bell>, plug: Sender<Bell>) {
    // SAFETY: once, at the beginning of a thread of our own
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let told = Told::new(plug.clone());
    let handler = || {
        let plug = plug.clone();
        EventHandler::<RawGameController>::new(move |_, _| {
            let _ = plug.send(Bell::Plug);
            Ok(())
        })
    };
    let added = RawGameController::RawGameControllerAdded(&handler());
    let removed = RawGameController::RawGameControllerRemoved(&handler());

    let (mut pads, mut music) = (Vec::<Pad>::new(), Music::default());
    let wheels = Arc::new(Mutex::new(BTreeSet::new()));
    let (mut front, mut look, mut used) = (false, None, Instant::now());
    while !feed.over() {
        if feed.front() != front {
            front = !front;
            // one program at a time can have a MIDI device, so the next one gets it
            music.close();
            pads.iter_mut().for_each(|p| p.told = None);
            look = Some(Instant::now());
        }
        if front && look.is_some_and(|l| l <= Instant::now()) {
            look = None;
            pads_there(feed, &mut pads);
            music.look(feed);
            wheels_there(feed, &wheels);
        }
        let mut wait = look.filter(|_| front).map(|l| l.saturating_duration_since(Instant::now()));
        if front && !pads.is_empty() {
            if pads.iter_mut().fold(false, |any, p| p.read(feed) | any) {
                used = Instant::now();
            }
            let pace = if used.elapsed() < RESTS { QUICK } else { SLOW };
            wait = Some(wait.map_or(pace, |w| w.min(pace)));
        }
        let rung = match wait {
            Some(w) => bell.recv_timeout(w),
            None => bell.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match rung {
            Ok(Bell::Plug) => look = Some(Instant::now() + LATER),
            Err(RecvTimeoutError::Disconnected) => break,
            _ => {}
        }
    }
    let _ = added.map(RawGameController::RemoveRawGameControllerAdded);
    let _ = removed.map(RawGameController::RemoveRawGameControllerRemoved);
    drop(told);
}

/// The system calls this when anything is plugged in or out, whatever it is.
struct Told(HCMNOTIFICATION, *mut Sender<Bell>);

impl Told {
    fn new(plug: Sender<Bell>) -> Told {
        unsafe extern "system" fn call(
            _: HCMNOTIFICATION,
            plug: *const c_void,
            _: CM_NOTIFY_ACTION,
            _: *const CM_NOTIFY_EVENT_DATA,
            _: u32,
        ) -> u32 {
            // SAFETY: `drop` takes it back only after the system has stopped to call
            let _ = unsafe { &*plug.cast::<Sender<Bell>>() }.send(Bell::Plug);
            0
        }
        let filter = CM_NOTIFY_FILTER {
            cbSize: size_of::<CM_NOTIFY_FILTER>() as u32,
            Flags: CM_NOTIFY_FILTER_FLAG_ALL_INTERFACE_CLASSES,
            ..Default::default()
        };
        let (plug, mut handle) = (Box::into_raw(Box::new(plug)), HCMNOTIFICATION::default());
        // SAFETY: the filter is only read during the call, `plug` lives as long as `self`
        unsafe { CM_Register_Notification(&filter, Some(plug.cast_const().cast()), Some(call), &mut handle) };
        Told(handle, plug)
    }
}

impl Drop for Told {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: it waits until no call is going on. Not called by one itself
            unsafe { CM_Unregister_Notification(self.0) };
        }
        // SAFETY: made by `Box::into_raw`, and nobody else has it any more
        drop(unsafe { Box::from_raw(self.1) });
    }
}

struct Pad {
    id: u64,
    raw: RawGameController,
    /// one whose buttons Windows knows by name
    known: Option<Gamepad>,
    told: Option<Look>,
    trigger: [bool; 2],
}

fn pads_there(feed: &Feed, pads: &mut Vec<Pad>) {
    let there: Vec<RawGameController> = RawGameController::RawGameControllers().into_iter().flatten().collect();
    pads.retain(|p| {
        there.contains(&p.raw) || {
            feed.gone(p.id);
            false
        }
    });
    for raw in there {
        // a jog wheel is none
        if pads.iter().any(|p| p.raw == raw) || raw.HardwareVendorId().is_ok_and(|v| v == wheel::VENDOR) {
            continue;
        }
        let id = feed.id();
        feed.came(id, Kind::Pad, &raw.DisplayName().unwrap_or_default().to_string(), None);
        pads.push(Pad { id, known: Gamepad::FromGameController(&raw).ok(), raw, told: None, trigger: [false; 2] });
    }
}

impl Pad {
    /// True when something on it was moved.
    fn read(&mut self, feed: &Feed) -> bool {
        let now = match self.known.clone() {
            Some(g) => self.by_name(&g),
            None => self.by_number(),
        };
        let Some(now) = now.filter(|n| self.told.as_ref() != Some(n)) else { return false };
        now.tell(self.told.as_ref(), feed, self.id);
        self.told = Some(now);
        true
    }

    fn by_name(&mut self, g: &Gamepad) -> Option<Look> {
        use GamepadButtons as B;
        let r = g.GetCurrentReading().ok()?;
        for (was, at) in self.trigger.iter_mut().zip([r.LeftTrigger, r.RightTrigger]) {
            *was = pad::trigger(*was, at as f32);
        }
        // in the order of `pad::BUTTONS`
        let all = [
            B::A,
            B::B,
            B::X,
            B::Y,
            B::LeftShoulder,
            B::RightShoulder,
            B::None,
            B::None,
            B::View,
            B::Menu,
            B::LeftThumbstick,
            B::RightThumbstick,
            B::DPadUp,
            B::DPadDown,
            B::DPadLeft,
            B::DPadRight,
            B::Paddle1,
            B::Paddle2,
            B::Paddle3,
            B::Paddle4,
        ];
        let mut buttons = all.map(|b| b != B::None && r.Buttons.contains(b)).to_vec();
        buttons[6..8].copy_from_slice(&self.trigger);
        let sticks = [r.LeftThumbstickX, r.LeftThumbstickY, r.RightThumbstickX, r.RightThumbstickY];
        Some(Look { buttons, sticks: sticks.map(|s| s as f32).into() })
    }

    /// One that Windows only knows as a number of buttons and axes. Those of Sony are all alike, the others have to be learnt.
    fn by_number(&self) -> Option<Look> {
        let many = |n: windows::core::Result<i32>| n.unwrap_or(0).clamp(0, 128) as usize;
        let mut on = vec![false; many(self.raw.ButtonCount())];
        let mut crosses = vec![GameControllerSwitchPosition::Center; many(self.raw.SwitchCount())];
        let mut axes = vec![0.0; many(self.raw.AxisCount())];
        self.raw.GetCurrentReading(&mut on, &mut crosses, &mut axes).ok()?;
        let sony = self.raw.HardwareVendorId().is_ok_and(|v| v == 0x054c) && on.len() >= 13 && axes.len() >= 6;
        let (mut buttons, mut sticks) = (vec![false; pad::BUTTONS.len()], vec![0.0; pad::STICKS.len()]);
        let way = |a: f64| (a * 2.0 - 1.0) as f32;
        if sony {
            for (i, to) in [2, 0, 1, 3, 4, 5, 6, 7, 8, 9, 10, 11].into_iter().enumerate() {
                buttons[to] = on[i];
            }
            sticks = vec![way(axes[0]), -way(axes[1]), way(axes[2]), -way(axes[5])];
        } else {
            buttons.extend(on);
            sticks.extend(axes.into_iter().map(way));
        }
        // from up on clockwise, 0 is the middle
        if let Some(&GameControllerSwitchPosition(at)) = crosses.first() {
            for (i, near) in [[8, 1, 2], [4, 5, 6], [6, 7, 8], [2, 3, 4]].iter().enumerate() {
                buttons[12 + i] = near.contains(&at);
            }
        }
        Some(Look { buttons, sticks })
    }
}

struct Ear {
    feed: Feed,
    id: u64,
}

/// one MIDI device. Without a handle another program has it, or we are not in front
struct Port {
    name: String,
    id: u64,
    open: Option<(HMIDIIN, *mut Ear)>,
}

#[derive(Default)]
struct Music(Vec<Port>);

const MESSAGE: u32 = 0x3c3; // MIM_DATA
const CALL: MIDI_WAVE_OPEN_TYPE = MIDI_WAVE_OPEN_TYPE(0x30000); // CALLBACK_FUNCTION

unsafe extern "system" fn heard(_: HMIDIIN, what: u32, ear: usize, message: usize, _: usize) {
    if what == MESSAGE {
        // SAFETY: the one given to `midiInOpen`, which `close` frees only after `midiInClose`
        let ear = unsafe { &*(ear as *const Ear) };
        let bytes = (message as u32).to_le_bytes();
        midi::message(&bytes[..3]).into_iter().for_each(|(c, m)| ear.feed.did(ear.id, c, m));
    }
}

impl Music {
    fn look(&mut self, feed: &Feed) {
        // SAFETY: it only counts
        let many = unsafe { midiInGetNumDevs() };
        let names: Vec<String> = (0..many)
            .map(|i| {
                let mut c = MIDIINCAPSW::default();
                // SAFETY: it writes one of these, and that is the size it is told
                unsafe { midiInGetDevCapsW(i as usize, &mut c, size_of::<MIDIINCAPSW>() as u32) };
                let name = c.szPname; // out of a packed struct
                String::from_utf16_lossy(&name).trim_end_matches('\0').to_string()
            })
            .collect();
        // their numbers are their places in this list, so all of them are others when it changes
        if !self.0.iter().map(|p| &p.name).eq(&names) {
            self.close();
            let mut old = std::mem::take(&mut self.0);
            for name in names {
                let known = old.iter().position(|p| p.name == name).map(|i| old.remove(i));
                self.0.push(known.unwrap_or_else(|| Port { name, id: feed.id(), open: None }));
            }
            old.iter().for_each(|p| feed.gone(p.id));
        }
        for (i, p) in self.0.iter_mut().enumerate().filter(|p| p.1.open.is_none()) {
            let ear = Box::into_raw(Box::new(Ear { feed: feed.clone(), id: p.id }));
            let mut handle = HMIDIIN::default();
            // SAFETY: the function has the form that winmm calls it with, and `ear` lives until the device is closed
            let ok = unsafe { midiInOpen(&mut handle, i as u32, Some(heard as *const () as usize), Some(ear as usize), CALL) == 0 };
            if ok {
                // SAFETY: it was just opened
                unsafe { midiInStart(handle) };
                p.open = Some((handle, ear));
            } else {
                // SAFETY: made above, and nobody was given it
                drop(unsafe { Box::from_raw(ear) });
            }
            feed.came(p.id, Kind::Midi, &p.name, (!ok).then_some(Trouble::Taken));
        }
    }
    fn close(&mut self) {
        for (handle, ear) in self.0.iter_mut().filter_map(|p| p.open.take()) {
            // SAFETY: opened by us. After this nobody calls with `ear` any more, which was made by `Box::into_raw`
            unsafe {
                midiInReset(handle);
                midiInClose(handle);
                drop(Box::from_raw(ear));
            }
        }
    }
}

impl Drop for Music {
    fn drop(&mut self) {
        self.close();
    }
}

/// GUID_DEVINTERFACE_HID
const HID: GUID = GUID::from_u128(0x4d1e55b2_f16f_11cf_88cb_001111000030);

/// Each has a thread of its own that waits for what it says, and ends when it is pulled out. One whose `Devices` are gone ends with
/// the next thing it hears.
fn wheels_there(feed: &Feed, known: &Arc<Mutex<BTreeSet<String>>>) {
    let mut long = 0;
    // SAFETY: it writes one number
    unsafe { CM_Get_Device_Interface_List_SizeW(&mut long, &HID, PCWSTR::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) };
    let mut all = vec![0; long as usize];
    if all.is_empty() {
        return;
    }
    // SAFETY: the binding hands on the length of the list
    unsafe { CM_Get_Device_Interface_ListW(&HID, PCWSTR::null(), &mut all, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) };
    for path in String::from_utf16_lossy(&all).split('\0') {
        let Some(name) = contour(path) else { continue };
        if known.lock().unwrap().contains(path) {
            continue;
        }
        let Ok(mut file) = std::fs::File::open(path) else { continue };
        known.lock().unwrap().insert(path.into());
        let (feed, known, path, id) = (feed.clone(), known.clone(), path.to_string(), feed.id());
        feed.came(id, Kind::Wheel, name, None);
        std::thread::spawn(move || {
            // the number of the report, and the report
            let (mut buf, mut was) = ([0; 6 * 8], None);
            while let Ok(n) = file.read(&mut buf) {
                if n == 0 || feed.over() {
                    break;
                }
                for now in buf[..n].chunks_exact(6).filter_map(|r| Report::read(&r[1..])) {
                    now.tell(was, &feed, id);
                    was = Some(now);
                }
            }
            known.lock().unwrap().remove(&path);
            feed.gone(id);
        });
    }
}

fn contour(path: &str) -> Option<&'static str> {
    let path = path.to_lowercase();
    let after = path.split_once("vid_0b33&pid_")?.1;
    Some(match after.get(..4)? {
        "0020" => "ShuttleXpress",
        "0010" | "0030" => "ShuttlePRO",
        // their mice
        _ => return None,
    })
}
