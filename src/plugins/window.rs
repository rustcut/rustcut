//! The windows of plugins, in their process, see side.rs. The frame is ours and what is in it comes from the plugin. Also the clocks
//! and the files a plugin wants to hear of on the main thread.
use super::kinds::Main;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize, Size};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::platform::pump_events::EventLoopExtPumpEvents;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowId, WindowLevel};

/// how often the window has a turn while nothing happens
const TURN: Duration = Duration::from_millis(8);

/// What a plugin wants to be called for: every so often, or when there is something at a file.
struct Call {
    /// the plugin, and what it is called there
    of: (u32, usize),
    every: Duration,
    next: Instant,
    /// the file and what about it, as `poll` has it
    file: Option<(i32, i16)>,
    call: Rc<dyn Fn(i16)>,
}
thread_local!(static CALLS: RefCell<Vec<Call>> = const { RefCell::new(vec![]) });

pub fn call_every(of: (u32, usize), every: Duration, call: impl Fn(i16) + 'static) {
    let every = every.max(Duration::from_millis(5));
    CALLS.with_borrow_mut(|c| c.push(Call { of, every, next: Instant::now() + every, file: None, call: Rc::new(call) }));
}
#[cfg(unix)]
pub fn call_when(of: (u32, usize), file: i32, what: i16, call: impl Fn(i16) + 'static) {
    CALLS.with_borrow_mut(|c| c.push(Call { of, every: TURN, next: Instant::now(), file: Some((file, what)), call: Rc::new(call) }));
}
/// False when there was none.
pub fn call_no_more(of: (u32, usize)) -> bool {
    CALLS.with_borrow_mut(|c| c.extract_if(.., |c| c.of == of).count() > 0)
}
/// The plugin is taken apart.
pub fn forget(n: u32) {
    CALLS.with_borrow_mut(|c| c.retain(|c| c.of.0 != n));
}
/// Calls whoever is due, and says how long nobody will be.
pub fn call_all() -> Duration {
    let now = Instant::now();
    let due = |c: &mut Call| {
        let due = c.next <= now;
        if due {
            c.next = now + c.every;
        }
        due.then(|| (c.of, c.file, c.call.clone()))
    };
    // a call can end others, and begin some
    for (of, file, call) in CALLS.with_borrow_mut(|c| c.iter_mut().filter_map(due).collect::<Vec<_>>()) {
        if CALLS.with_borrow(|c| c.iter().any(|c| c.of == of))
            && let Some(what) = file.map_or(Some(0), ready)
        {
            call(what);
        }
    }
    let next = CALLS.with_borrow(|c| c.iter().map(|c| c.next).min());
    next.map_or(Duration::from_secs(3600), |n| n.saturating_duration_since(Instant::now()))
}
#[cfg(unix)]
fn ready((fd, events): (i32, i16)) -> Option<i16> {
    let mut p = libc::pollfd { fd, events, revents: 0 };
    // SAFETY: it is one, and it does not wait
    let n = unsafe { libc::poll(&mut p, 1, 0) };
    (n > 0).then_some(p.revents)
}
#[cfg(not(unix))]
fn ready(_: (i32, i16)) -> Option<i16> {
    None
}

pub fn nothing() -> String {
    t!("It has no window of its own").into()
}
/// it has one and said no at this step
pub fn refused(step: &str) -> String {
    format!("{} ({step})", t!("Its window didn't open"))
}

/// Windows brings a plugin its clocks and calls as messages to windows that nobody sees, on the thread that has made it.
pub fn messages() {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn PeekMessageW(m: *mut [u64; 6], window: isize, first: u32, last: u32, how: u32) -> i32;
            fn TranslateMessage(m: *const [u64; 6]) -> i32;
            fn DispatchMessageW(m: *const [u64; 6]) -> isize;
        }
        // more than one takes in any kind of program
        let mut m = [0u64; 6];
        // SAFETY: on the main thread, and there is room for a message
        unsafe {
            while PeekMessageW(&mut m, 0, 0, 0, 1) != 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
}

/// what is in a window, and how large that is
pub struct Inside {
    pub size: (u32, u32),
    pub resizes: bool,
}

struct Open {
    n: u32,
    frame: Window,
    main: Main,
    resizes: bool,
    /// what the plugin made of the last size, so that it and the system do not go on correcting each other
    asked: (u32, u32),
    focus: bool,
}

#[derive(Default)]
struct App {
    new: Vec<(u32, String, Main)>,
    open: Vec<Open>,
    /// the window of rustcut is in use
    front: bool,
    /// somebody has clicked their cross
    crossed: Vec<u32>,
    /// Whose window is there now, or not any more, and why it could not be opened.
    news: Vec<(u32, Result<bool, String>)>,
}

#[derive(Default)]
pub struct Windows {
    /// The plugin knows nothing of screens with more than 96 points an inch, so Windows makes its window larger there.
    #[cfg_attr(not(windows), expect(dead_code))]
    old: bool,
    events: Option<EventLoop<()>>,
    app: App,
    turn: Option<Instant>,
}

impl Windows {
    pub fn new(old: bool) -> Windows {
        Windows { old, ..Default::default() }
    }
    pub fn any(&self) -> bool {
        !self.app.open.is_empty() || !self.app.new.is_empty()
    }
    pub fn has(&self, n: u32) -> bool {
        self.app.open.iter().any(|o| o.n == n)
    }
    /// Somebody works in one of them and not in the window of rustcut. That one says so, as the system may take a part of the plugin
    /// for another window.
    pub fn in_use(&self) -> bool {
        !self.app.front
    }
    pub fn news(&mut self) -> Option<(u32, Result<bool, String>)> {
        self.app.news.pop()
    }

    pub fn show(&mut self, n: u32, title: &str, main: Main) {
        if let Some(o) = self.app.open.iter().find(|o| o.n == n) {
            o.frame.set_minimized(false);
            o.frame.focus_window();
            return self.app.news.push((n, Ok(true)));
        }
        if !main.shows() {
            return self.app.news.push((n, Err(nothing())));
        }
        if self.events.is_none() {
            let mut new = EventLoop::builder();
            // plugins know no Wayland
            #[cfg(target_os = "linux")]
            winit::platform::x11::EventLoopBuilderExtX11::with_x11(&mut new);
            // one program is enough at the bottom of the screen
            #[cfg(target_os = "macos")]
            winit::platform::macos::EventLoopBuilderExtMacOS::with_activation_policy(
                &mut new,
                winit::platform::macos::ActivationPolicy::Accessory,
            );
            #[cfg(windows)]
            winit::platform::windows::EventLoopBuilderExtWindows::with_dpi_aware(&mut new, !self.old);
            match new.build() {
                Ok(e) => self.events = Some(e),
                Err(e) => return self.app.news.push((n, Err(e.to_string()))),
            }
        }
        self.app.new.push((n, title.into(), main));
    }
    /// The window of rustcut is in use, or not any more: those of plugins stay over it, and over no other program.
    pub fn front(&mut self, on: bool) {
        self.app.front = on;
        self.app.levels();
    }
    /// what the plugin asks for
    pub fn resize(&mut self, n: u32, size: (u32, u32)) {
        let Some(o) = self.app.open.iter_mut().find(|o| o.n == n) else { return };
        o.asked = size;
        o.main.fit(size);
        _ = o.frame.request_inner_size(exactly(size));
    }
    pub fn hide(&mut self, n: u32) {
        let Some(i) = self.app.open.iter().position(|o| o.n == n) else { return };
        let o = self.app.open.swap_remove(i);
        o.main.close();
        drop(o);
        self.app.news.push((n, Ok(false)));
        self.turn(Duration::ZERO); // or it stays on the screen
    }

    /// The windows work for so long, and not longer than TURN.
    pub fn turn(&mut self, most: Duration) {
        if let Some(e) = &mut self.events {
            e.pump_app_events(Some(most.min(TURN)), &mut self.app);
        }
        self.turn = Some(Instant::now());
        std::mem::take(&mut self.app.crossed).into_iter().for_each(|n| self.hide(n));
    }
    /// They had no turn for a while.
    pub fn waits(&self) -> bool {
        self.any() && self.turn.is_none_or(|t| t.elapsed() > 2 * TURN)
    }
}

impl App {
    fn levels(&self) {
        let on = self.front || self.open.iter().any(|o| o.focus);
        let level = if on { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal };
        self.open.iter().for_each(|o| o.frame.set_window_level(level));
    }

    fn open(&mut self, events: &ActiveEventLoop, n: u32, title: &str, main: Main) -> Result<(), String> {
        let how = Window::default_attributes().with_title(title).with_visible(false).with_window_level(WindowLevel::AlwaysOnTop);
        #[cfg(target_os = "linux")]
        let how = {
            use winit::platform::x11::{WindowAttributesExtX11, WindowType};
            // stays English
            how.with_name("rustcut", "rustcut").with_x11_window_type(vec![WindowType::Utility, WindowType::Normal])
        };
        #[cfg(windows)]
        let how = winit::platform::windows::WindowAttributesExtWindows::with_skip_taskbar(how, true);
        let frame = events.create_window(how).map_err(|e| e.to_string())?;
        let parent = match frame.window_handle().map_err(|e| e.to_string())?.as_raw() {
            #[cfg(target_os = "linux")]
            RawWindowHandle::Xlib(h) => h.window as usize,
            #[cfg(windows)]
            RawWindowHandle::Win32(h) => h.hwnd.get() as usize,
            #[cfg(target_os = "macos")]
            RawWindowHandle::AppKit(h) => h.ns_view.as_ptr() as usize,
            _ => 0,
        };
        let inside = main.open(parent, frame.scale_factor())?;
        _ = frame.request_inner_size(exactly(inside.size));
        frame.set_resizable(inside.resizes);
        frame.set_visible(true);
        frame.focus_window();
        self.open.push(Open { n, frame, main, resizes: inside.resizes, asked: inside.size, focus: true });
        Ok(())
    }
}

/// Plugins count the points of the screen, on a Mac those of a window.
fn exactly((w, h): (u32, u32)) -> Size {
    if cfg!(target_os = "macos") { LogicalSize::new(w, h).into() } else { PhysicalSize::new(w, h).into() }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, _: &ActiveEventLoop) {}
    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        for (n, title, main) in std::mem::take(&mut self.new) {
            let r = self.open(events, n, &title, main);
            self.news.push((n, r.map(|()| true)));
        }
    }
    fn window_event(&mut self, _: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(o) = self.open.iter_mut().find(|o| o.frame.id() == id) else { return };
        match event {
            // the plugin takes its part out before the frame goes, see `turn`
            WindowEvent::CloseRequested => self.crossed.push(o.n),
            WindowEvent::Focused(on) => {
                o.focus = on;
                self.levels();
            }
            WindowEvent::Resized(size) if o.resizes => {
                let size: (u32, u32) =
                    if cfg!(target_os = "macos") { size.to_logical::<u32>(o.frame.scale_factor()).into() } else { size.into() };
                if size == o.asked || size.0 == 0 || size.1 == 0 {
                    return;
                }
                let fits = o.main.fit(size);
                if fits != size && fits != o.asked {
                    _ = o.frame.request_inner_size(exactly(fits));
                }
                o.asked = fits;
            }
            _ => {}
        }
    }
}
