//! Less movement in the window, by the switch here or because the system says so. What moves in a video is not meant.
use crate::ui::{Editor, Settings};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// this computer is set up so that windows do not move
static SYSTEM: AtomicBool = AtomicBool::new(false);

/// Asks the system, in the background: on Linux that is a program.
pub fn ask(ctx: &eframe::egui::Context) {
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let now = still();
        if SYSTEM.swap(now, Relaxed) != now {
            ctx.request_repaint();
        }
    });
}

#[cfg(windows)]
fn still() -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(what: u32, size: u32, to: *mut i32, tell: u32) -> i32;
    }
    const GET_CLIENT_AREA_ANIMATION: u32 = 0x1042;
    let mut moves = 1;
    // SAFETY: this question writes one BOOL, and it lives until the call is over
    unsafe { SystemParametersInfoW(GET_CLIENT_AREA_ANIMATION, 0, &mut moves, 0) != 0 && moves == 0 }
}

#[cfg(target_os = "macos")]
fn still() -> bool {
    use objc2::{msg_send, runtime::AnyClass, runtime::AnyObject};
    let Some(class) = AnyClass::get(c"NSWorkspace") else { return false };
    // SAFETY: the one workspace is never freed, and both functions take nothing and give what stands here
    unsafe {
        let it: *mut AnyObject = msg_send![class, sharedWorkspace];
        !it.is_null() && msg_send![it, accessibilityDisplayShouldReduceMotion]
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn still() -> bool {
    let gnome = std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "enable-animations"]).output();
    let kde = std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".config/kdeglobals")).and_then(|f| std::fs::read(f).ok());
    says_still(
        &gnome.map_or(String::new(), |o| String::from_utf8_lossy(&o.stdout).into()),
        &String::from_utf8_lossy(&kde.unwrap_or_default()),
    )
}

/// what GNOME answers, and the file KDE keeps it in
#[cfg(all(unix, not(target_os = "macos")))]
fn says_still(gnome: &str, kde: &str) -> bool {
    let factor = kde.lines().find_map(|l| l.trim().strip_prefix("AnimationDurationFactor=")).and_then(|v| v.trim().parse::<f32>().ok());
    gnome.trim() == "false" || factor == Some(0.0)
}

impl Settings {
    pub fn is_calm(&self) -> bool {
        // the tests do not ask the computer they run on
        self.calm.unwrap_or(!cfg!(test) && SYSTEM.load(Relaxed))
    }
}

impl Editor {
    /// once for each picture of the window
    pub(super) fn calm_tick(&mut self, weak: bool) {
        let usual = eframe::egui::Style::default();
        let calm = self.settings.is_calm();
        let moves = if weak || calm { 0.0 } else { usual.animation_time };
        let now = self.ctx.global_style();
        if now.animation_time != moves || now.visuals.text_cursor.blink == calm {
            self.ctx.global_style_mut(|s| {
                s.animation_time = moves;
                s.scroll_animation = if calm { eframe::egui::style::ScrollAnimation::none() } else { usual.scroll_animation };
                s.visuals.text_cursor.blink = !calm;
            });
        }
    }
}

#[cfg(all(test, unix, not(target_os = "macos")))]
#[test]
fn desktops_say_whether_windows_move() {
    let kde = |v: &str| format!("[General]\nName=x\n\n[KDE]\nAnimationDurationFactor={v}\nSingleClick=false\n");
    assert!(says_still("false\n", "") && says_still("", &kde("0")));
    assert!(!says_still("true\n", &kde("0.5")) && !says_still("", ""));
}
