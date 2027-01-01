use crate::lock::Mutex;
use eframe::wgpu;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

/// until then nobody but the window sends work
static WINDOW_ONLY: Mutex<Option<Instant>> = Mutex::new(None);
/// the thread that has the windows
static WINDOW: OnceLock<ThreadId> = OnceLock::new();
/// a window did not get its new size
static MISSED: AtomicBool = AtomicBool::new(false);

#[derive(Clone)]
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub name: String,
    pub backend: wgpu::Backend,
    /// the processor draws in place of a card, or a card from before 2010 does
    pub weak: bool,
}

impl Gpu {
    /// for the command line and tests, the window brings its own
    pub fn headless() -> Result<Gpu, String> {
        #[cfg(test)]
        crate::crash::watch(None);
        // a driver can show up and still refuse, so try the next backend
        let mut why = String::new();
        // An old laptop has a Vulkan that only the processor draws with, and a card that OpenGL knows. So that one comes last
        let mut slow = None;
        for backends in Gpu::backends() {
            let mut desc = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
            desc.backends = backends;
            let instance = wgpu::Instance::new(desc);
            let options = wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() };
            let adapter = match pollster::block_on(instance.request_adapter(&options)) {
                Ok(a) => a,
                Err(e) => {
                    why += &format!("\n{backends:?}: {e}");
                    continue;
                }
            };
            match pollster::block_on(adapter.request_device(&Gpu::wants(&adapter))) {
                Ok((device, queue)) => {
                    let (i, weak) = (adapter.get_info(), Gpu::is_weak(&adapter));
                    let gpu = Gpu { device, queue, backend: i.backend, name: format!("{} ({:?})", i.name, i.backend), weak };
                    if !weak {
                        return Ok(gpu);
                    }
                    slow = slow.or(Some(gpu));
                }
                Err(e) => why += &format!("\n{backends:?}: {e}"),
            }
        }
        slow.ok_or_else(|| tf!("no usable graphics driver{why}"))
    }

    pub fn is_weak(adapter: &wgpu::Adapter) -> bool {
        adapter.get_info().device_type == wgpu::DeviceType::Cpu || adapter.limits().max_texture_dimension_2d <= 8192
    }

    /// best first, WGPU_BACKEND picks one by hand
    pub fn backends() -> Vec<wgpu::Backends> {
        match wgpu::Backends::from_env() {
            Some(b) => vec![b],
            None => vec![wgpu::Backends::DX12, wgpu::Backends::VULKAN, wgpu::Backends::METAL, wgpu::Backends::GL],
        }
    }

    /// Everything we draw goes to the card through here. wgpu 30 can not give the window another size while another thread sends
    /// work (gfx-rs/wgpu#11111, wgpu 31 can), so the others wait while the window tries again. Its own
    /// thread does not: a window beside the main one tries in the middle of a frame, with work before and after it.
    pub fn submit(&self, enc: wgpu::CommandEncoder) -> wgpu::SubmissionIndex {
        let work = enc.finish();
        if WINDOW.get() == Some(&std::thread::current().id()) {
            return self.queue.submit([work]);
        }
        loop {
            let only = WINDOW_ONLY.lock().unwrap();
            if only.is_none_or(|until| until < Instant::now()) {
                return self.queue.submit([work]);
            }
            drop(only);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// On the thread of the window: `again` is called when it missed its new size, and has to lead to another frame.
    /// Whatever else wgpu complains about is a bug and a panic, as it is without this.
    pub fn watch_window(device: &wgpu::Device, again: impl Fn() + Send + Sync + 'static) {
        let window = *WINDOW.get_or_init(|| std::thread::current().id());
        device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
            // after a miss it may be drawn once for a size it does not have
            let size = MISSED.load(Ordering::Relaxed) || e.to_string().contains("GPU to come idle before reconfiguring");
            if !size || std::thread::current().id() != window {
                panic!("wgpu error: {e}");
            }
            if !MISSED.swap(true, Ordering::Relaxed) {
                again();
            }
        }));
    }
    /// At the end of a frame: has one of the windows missed its size, and do all have to take theirs again? Then the others wait until
    /// the end of the next frame, or half a second when none follows. The main window tries right after this, the ones beside it in
    /// the middle of that next frame.
    pub fn window_missed() -> bool {
        let missed = MISSED.swap(false, Ordering::Relaxed);
        *WINDOW_ONLY.lock().unwrap() = missed.then(|| Instant::now() + Duration::from_millis(500));
        missed
    }

    /// Before a window is opened beside the main one: the others wait until the end of this frame. A window that misses its very first
    /// size has none at all, and that is no error one can go on after.
    pub fn new_window() {
        *WINDOW_ONLY.lock().unwrap() = Some(Instant::now() + Duration::from_secs(3));
    }

    pub fn wants(adapter: &wgpu::Adapter) -> wgpu::DeviceDescriptor<'static> {
        let max = adapter.limits().max_texture_dimension_2d;
        wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits {
                max_texture_dimension_2d: max,
                ..wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits())
            },
            ..Default::default()
        }
    }
}

#[test]
fn the_others_wait_for_the_window() {
    let gpu = Gpu::headless().unwrap();
    let send = || _ = gpu.submit(gpu.device.create_command_encoder(&Default::default()));
    MISSED.store(true, Ordering::Relaxed);
    assert!(Gpu::window_missed());
    std::thread::scope(|s| {
        let other = s.spawn(send);
        std::thread::sleep(Duration::from_millis(100));
        assert!(!other.is_finished());
        assert!(!Gpu::window_missed(), "the next frame ends, all went well");
    });
    // a hidden window draws no frame, and an export goes on
    MISSED.store(true, Ordering::Relaxed);
    let begin = Instant::now();
    assert!(Gpu::window_missed());
    send();
    assert!(begin.elapsed() >= Duration::from_millis(500));
}

#[test]
fn everything_goes_through_submit() {
    let mut dirs = vec![std::path::PathBuf::from("src")];
    while let Some(d) = dirs.pop() {
        // the test program may have been started elsewhere
        for f in std::fs::read_dir(d).into_iter().flatten().map(|f| f.unwrap().path()) {
            if f.is_dir() {
                dirs.push(f);
            } else if f.extension().is_some_and(|e| e == "rs") && !f.ends_with("render/gpu.rs") {
                assert!(!std::fs::read_to_string(&f).unwrap().contains(".submit(["), "{}: take Gpu::submit", f.display());
            }
        }
    }
}
