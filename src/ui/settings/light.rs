//! Light mode in the window, where it is called "For weak computers": it follows the setting at once, and says once that it has switched itself on.
use super::{HEIGHT, PROXIES, SNOW};
use crate::light::{self, Light, Short};
use crate::media::{kept_pictures, memory};
use crate::ui::{Editor, Settings};

/// What this computer is short of. None of the tests is about the one they run on.
fn here(ed: &Editor) -> Short {
    if cfg!(test) { Short::default() } else { Short::of(memory(), ed.renderer.gpu.weak) }
}

/// What is said when it has switched itself on, and why. None when it has not.
pub fn light_hint(ed: &Editor) -> Option<String> {
    let s = here(ed);
    let gb = (memory() as f64 / (1u64 << 30) as f64).ceil();
    let hint = if s.drawing {
        t!("rustcut goes easy on this computer, it has no graphics card that helps. Exports stay the same").into()
    } else {
        tf!("rustcut goes easy on this computer, it has {gb:.0} GB of memory. Exports stay the same")
    };
    (ed.settings.light == Light::Auto && s.any()).then_some(hint)
}

pub fn light_off(ed: &mut Editor) {
    ed.toasts.clear();
    ed.settings.light = Light::Off;
    ed.save_settings();
    ed.say("It is off now. You find it in the settings, under Playback: For weak computers");
}

/// The words below its name in the settings.
pub(super) fn about(ed: &Editor) -> String {
    let what = t!("Keeps less in memory, plays small copies of your videos and shows them less sharp. What you choose yourself stays");
    match (ed.settings.light, light_hint(ed)) {
        (Light::Auto, Some(hint)) => format!("{what}\n{hint}"),
        (Light::Auto, None) => format!("{what}\n{}", t!("It is off, this computer does not need it")),
        _ => what.into(),
    }
}

/// The words below a setting, or that light mode has decided about it.
pub(super) fn or_light(s: &Settings, name: &str, about: &'static str) -> &'static str {
    let changed = match name {
        HEIGHT => s.player_lines() != s.preview_height,
        PROXIES => s.use_proxies() != s.proxies,
        SNOW => s.snows() != s.snow,
        _ => false,
    };
    if changed { t!("Set by \"For weak computers\". Choose something else and it stays so") } else { about }
}

impl Editor {
    /// Once for each picture of the window. Nobody has to restart for it, and a video that plays goes on.
    pub fn light_tick(&mut self) {
        let now = light::set(self.settings.light, here(self));
        let pool = &mut self.renderer.pool;
        let first = pool.keep == 0;
        if first || pool.lean != now.memory {
            (pool.lean, pool.keep) = (now.memory, kept_pictures());
        }
        let moves = if now.drawing { 0.0 } else { eframe::egui::Style::default().animation_time };
        if self.ctx.global_style().animation_time != moves {
            self.ctx.global_style_mut(|s| s.animation_time = moves);
        }
        if !self.settings.light_told
            && !self.tutorial.welcome
            && self.tutorial.tour.is_none()
            && let Some(hint) = light_hint(self)
        {
            self.settings.light_told = true;
            self.save_settings();
            self.say(hint);
        }
    }
}
