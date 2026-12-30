//! Files dragged out of the window into a folder, a chat or any other program. Only on Windows, where the shell does all of the work.
//! A Mac would need an object of our own as the source, X11 a loop that speaks XDND, and Wayland leaves it to the window library.
use crate::lock::Mutex;
use crate::ui::{Editor, theme, widgets};
use eframe::egui::{self, Context, CursorIcon, Event, Modifiers, PointerButton, Rect, Sense, Ui, vec2};
use std::path::{Path, PathBuf};

const CAN: bool = cfg!(windows);

static WANTED: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The system takes the file from here on, with the button still down. What rustcut had in the hand itself is let go.
fn hand_over(ctx: &Context, path: &Path) {
    *WANTED.lock().unwrap() = Some(path.into());
    egui::DragAndDrop::clear_payload(ctx);
    ctx.stop_dragging();
    ctx.request_repaint();
}

/// For something that is dragged inside of the window: once the mouse leaves it, it is the file at `path`.
pub fn when_outside(ctx: &Context, path: &Path) {
    if CAN && ctx.pointer_latest_pos().is_some_and(|p| !ctx.content_rect().contains(p)) {
        hand_over(ctx, path);
    }
}

/// A handle to drag a finished file by, where that works.
pub fn handle(ui: &mut Ui, path: &Path) {
    if !CAN {
        return;
    }
    let word = t!("Drag it out");
    let wide = widgets::toggle_room(ui, word, 104.0);
    let rect: Rect = ui.allocate_exact_size(vec2(wide, theme::BAR), Sense::hover()).0;
    widgets::toggle(ui, rect, widgets::icons::DOTS_SIX_VERTICAL, word, false);
    let r = ui.interact(rect, ui.scope_id().with("drag out"), Sense::drag()).on_hover_cursor(CursorIcon::Grab);
    if r.on_hover_text(t!("Hold it and drag the file into a folder, a chat or another program")).drag_started() {
        hand_over(ui.ctx(), path);
    }
}

/// Before a frame, as the window stands still until the file is let go. Gives what the window has missed meanwhile, and a problem.
pub fn run(ed: &mut Editor) -> Vec<Event> {
    let Some(path) = WANTED.lock().unwrap().take() else { return vec![] };
    if let Err(e) = drag(&path) {
        ed.complain(tf!("Dragging this file out did not work: {e}"));
    }
    // the system has kept the end of the drag to itself
    let pos = ed.ctx.pointer_latest_pos().unwrap_or_default();
    vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }, Event::PointerGone]
}

#[cfg(not(windows))]
fn drag(_: &Path) -> Result<(), String> {
    Ok(())
}
#[cfg(windows)]
fn drag(path: &Path) -> Result<(), String> {
    let file = shell::data(path)?;
    shell::drag(&file)
}

#[cfg(windows)]
mod shell {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr::null_mut;

    type Ptr = *mut c_void;
    #[repr(C)]
    pub struct Guid(u32, u16, u16, [u8; 8]);
    const ITEM: Guid = Guid(0x43826d1e, 0xe718, 0x42ee, [0xbc, 0x55, 0xa1, 0xe2, 0x61, 0xc3, 0x7b, 0xfe]);
    const DATA_OF_ITEM: Guid = Guid(0xb8c0bd9f, 0xed24, 0x455c, [0x83, 0xe6, 0xd5, 0x39, 0x0c, 0x4f, 0xe8, 0xc4]);
    const DATA: Guid = Guid(0x0000010e, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
    const COPY: u32 = 1;
    const LINK: u32 = 4;

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHCreateItemFromParsingName(path: *const u16, bind: Ptr, kind: *const Guid, out: *mut Ptr) -> i32;
        fn SHDoDragDrop(window: Ptr, data: Ptr, source: Ptr, allowed: u32, done: *mut u32) -> i32;
    }

    /// An object of COM. Its first word points at its functions, of which the third lets go of it.
    pub struct Object(Ptr);
    impl Object {
        /// # Safety
        /// `F` has to be the type of function number `n` of what this is.
        unsafe fn function<F: Copy>(&self, n: usize) -> F {
            const { assert!(size_of::<F>() == size_of::<usize>()) };
            // SAFETY: `self.0` is alive as long as `self`, and the caller knows the table
            unsafe { *(*self.0.cast::<*const usize>()).add(n).cast::<F>() }
        }
    }
    impl Drop for Object {
        fn drop(&mut self) {
            // SAFETY: every object has Release as its third function, and this one was never let go before
            unsafe { self.function::<unsafe extern "system" fn(Ptr) -> u32>(2)(self.0) };
        }
    }

    fn check(code: i32) -> Result<(), String> {
        if code >= 0 { Ok(()) } else { Err(std::io::Error::from_raw_os_error(code).to_string()) }
    }

    /// The file as the Explorer hands it out, with everything programs may ask for.
    pub fn data(path: &Path) -> Result<Object, String> {
        let path = std::path::absolute(path).map_err(|e| e.to_string())?;
        // the shell does not know the long way to write a path
        let name: Vec<u16> = path.as_os_str().encode_wide().map(|c| if c == b'/' as u16 { b'\\' as u16 } else { c }).collect();
        let long: Vec<u16> = r"\\?\".encode_utf16().collect();
        let name: Vec<u16> = name.strip_prefix(&long[..]).unwrap_or(&name).iter().copied().chain([0]).collect();
        let mut item = null_mut();
        // SAFETY: the name ends with 0, and `item` is written only when it worked
        check(unsafe { SHCreateItemFromParsingName(name.as_ptr(), null_mut(), &ITEM, &mut item) })?;
        let item = Object(item);
        let mut out = null_mut();
        type Bind = unsafe extern "system" fn(Ptr, Ptr, *const Guid, *const Guid, *mut Ptr) -> i32;
        // SAFETY: BindToHandler is the first function of IShellItem after the three that all objects have
        check(unsafe { item.function::<Bind>(3)(item.0, null_mut(), &DATA_OF_ITEM, &DATA, &mut out) })?;
        Ok(Object(out))
    }

    /// Returns when the file was let go. winit has started OLE on this thread, for files that are dropped here.
    pub fn drag(file: &Object) -> Result<(), String> {
        let mut done = 0;
        // SAFETY: the object is alive, without a window and a source the shell takes its own
        check(unsafe { SHDoDragDrop(null_mut(), file.0, null_mut(), COPY | LINK, &mut done) })
    }

    #[test]
    fn a_file_is_handed_out_as_a_file() {
        #[repr(C)]
        struct Format(u16, Ptr, u32, i32, u32);
        #[link(name = "ole32")]
        unsafe extern "system" {
            fn OleInitialize(nothing: Ptr) -> i32;
        }
        // SAFETY: once on this thread, which ends with the test
        check(unsafe { OleInitialize(null_mut()) }).unwrap();
        let d = crate::media::tests::dir("drag out");
        let file = d.join("Мой фильм.mp4");
        std::fs::write(&file, b"film").unwrap();
        for path in [file.clone(), file.canonicalize().unwrap()] {
            let data = data(&path).unwrap();
            type Has = unsafe extern "system" fn(Ptr, *const Format) -> i32;
            // a list of files (CF_HDROP) in memory
            let files = Format(15, null_mut(), 1, -1, 1);
            // SAFETY: QueryGetData is the sixth function of IDataObject
            assert_eq!(unsafe { data.function::<Has>(5)(data.0, &files) }, 0, "{}", path.display());
        }
        assert!(data(&d.join("nothing.mp4")).is_err());
        crate::media::tests::clear(&d);
    }
}
