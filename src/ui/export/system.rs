//! Opens files, folders and web pages with what the system uses for them.
use std::path::Path;
use std::process::Command;

#[cfg(not(windows))]
const OPEN: &str = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };

/// Open a file or a folder with whatever the system uses for it.
pub fn open_with_system(path: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // without quotes a comma in the path ends it
        run(Command::new("explorer").raw_arg(format!("\"{}\"", path.display())));
    }
    #[cfg(not(windows))]
    run(Command::new(OPEN).arg(path));
}

/// a web page in the browser
pub fn open_page(url: &str) {
    #[cfg(windows)]
    run(Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]));
    #[cfg(not(windows))]
    run(Command::new(OPEN).arg(url));
}

/// The folder of a file, with the file selected where the system can do that.
pub fn show_in_folder(path: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // explorer reads this in its own way, normal quoting breaks it
        run(Command::new("explorer").raw_arg(format!("/select,\"{}\"", path.display())));
    }
    #[cfg(target_os = "macos")]
    run(Command::new(OPEN).arg("-R").arg(path));
    #[cfg(not(any(windows, target_os = "macos")))]
    open_with_system(path.parent().unwrap_or(path));
}

/// The file itself in the clipboard, as a file manager puts it there.
pub fn copy_file(path: &Path) -> Result<(), String> {
    use std::cell::RefCell;
    // on X11 what was copied is gone with whoever has copied it
    thread_local!(static KEPT: RefCell<Option<arboard::Clipboard>> = const { RefCell::new(None) });
    KEPT.with_borrow_mut(|kept| {
        let mut board = arboard::Clipboard::new().map_err(|e| e.to_string())?;
        board.set().file_list(&[path]).map_err(|e| e.to_string())?;
        *kept = Some(board);
        Ok(())
    })
}

fn run(c: &mut Command) {
    if let Ok(mut child) = c.spawn() {
        std::thread::spawn(move || child.wait());
    }
}

pub fn size_name(bytes: u64) -> String {
    match bytes as f64 {
        b if b >= 1e9 => tf!("{:.1} GB", b / 1e9),
        b if b >= 1e7 => tf!("{:.0} MB", b / 1e6),
        b if b >= 1e5 => tf!("{:.1} MB", b / 1e6),
        b => tf!("{:.0} KB", (b / 1e3).ceil()),
    }
}
