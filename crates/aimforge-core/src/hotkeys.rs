//! Global hotkeys through `GetAsyncKeyState` polling (raw user32 FFI, no
//! extra crates).
//!
//! One thread polls the bindings from Settings every ~8 ms, reloading the
//! settings row every 200 ms:
//!
//! * `toggle`, `cycle_bone`, `panic`, `overlay_toggle` fire on the press edge;
//! * `hold_aim` fires `Command::HoldAim { active }` on press **and** release,
//!   so aim output only flows while the key is held;
//! * mouse side buttons are supported (`mouse4` = XBUTTON1, `mouse5` =
//!   XBUTTON2) because polling reads any VK — `RegisterHotKey` cannot register
//!   mouse buttons and has no key-up event.
//!
//! While the AIMFORGE window is focused (`Ctx::app_focus`), every binding is
//! treated as released: no action fires and a held aim key is let go, so using
//! the app itself never triggers the engine.

use std::sync::mpsc::Sender;

use crate::engine::{Command, Ctx};

/// Action names in polling order.
pub const ACTIONS: [&str; 5] = [
    "toggle",
    "cycle_bone",
    "panic",
    "hold_aim",
    "overlay_toggle",
];

pub fn spawn(ctx: Ctx, tx: Sender<Command>) {
    let spawned = std::thread::Builder::new()
        .name("aimforge-hotkeys".into())
        .spawn(move || run(ctx, tx));
    if let Err(error) = spawned {
        eprintln!("[aimforge] global hotkeys disabled — could not spawn thread: {error}");
    }
}

fn run(ctx: Ctx, tx: Sender<Command>) {
    #[cfg(windows)]
    imp::run(ctx, tx);
    #[cfg(not(windows))]
    {
        let _ = tx;
        while !ctx.shutdown.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::ACTIONS;
    use crate::engine::{Command, Ctx};
    use crate::model::Settings;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc::Sender;
    use std::time::{Duration, Instant};

    const MOD_ALT: u32 = 0x0001;
    const MOD_CONTROL: u32 = 0x0002;
    const MOD_SHIFT: u32 = 0x0004;
    const MOD_WIN: u32 = 0x0008;
    #[allow(dead_code)] // kept for parse_hotkey compatibility (RegisterHotKey tuple)
    const MOD_NOREPEAT: u32 = 0x4000;

    const VK_SHIFT: i32 = 0x10;
    const VK_CONTROL: i32 = 0x11;
    const VK_MENU: i32 = 0x12;
    const VK_LWIN: i32 = 0x5B;
    const VK_RWIN: i32 = 0x5C;

    /// Poll cadence and settings reload cadence.
    const POLL_INTERVAL: Duration = Duration::from_millis(8);
    const SETTINGS_RELOAD: Duration = Duration::from_millis(200);

    #[link(name = "user32")]
    extern "system" {
        fn GetAsyncKeyState(vk: i32) -> i16;
    }

    /// One parsed binding: modifier mask (`MOD_*` bits) plus the virtual key.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Binding {
        pub modifiers: u32,
        pub vk: u32,
    }

    fn vk_for(name: &str) -> Option<u32> {
        let upper = name.to_ascii_uppercase();
        if let Some(rest) = upper.strip_prefix('F') {
            if let Ok(number) = rest.parse::<u32>() {
                if (1..=24).contains(&number) {
                    return Some(0x70 + number - 1);
                }
            }
        }
        let bytes = upper.as_bytes();
        if bytes.len() == 1 && (bytes[0].is_ascii_uppercase() || bytes[0].is_ascii_digit()) {
            return Some(u32::from(bytes[0]));
        }
        match upper.as_str() {
            "INSERT" => Some(0x2D),
            "DELETE" => Some(0x2E),
            "HOME" => Some(0x24),
            "END" => Some(0x23),
            "PAGEUP" => Some(0x21),
            "PAGEDOWN" => Some(0x22),
            "PAUSE" => Some(0x13),
            "SCROLLLOCK" => Some(0x91),
            "NUMLOCK" => Some(0x90),
            "TAB" => Some(0x09),
            "SPACE" => Some(0x20),
            "CAPSLOCK" => Some(0x14),
            // Mouse side buttons (GetAsyncKeyState VK_XBUTTON1/2).
            "MOUSE4" | "X1" | "XBUTTON1" | "XFORWARD" => Some(0x05),
            "MOUSE5" | "X2" | "XBUTTON2" | "XBACK" => Some(0x06),
            _ => None,
        }
    }

    /// Parses `"F8"`, `"ctrl+shift+F6"`, `"mouse5"` into a [`Binding`].
    /// Modifier-only or empty text is `None`; the last key token wins.
    pub fn parse_binding(text: &str) -> Option<Binding> {
        let mut modifiers = 0u32;
        let mut vk: Option<u32> = None;
        for raw in text.split('+') {
            let part = raw.trim().to_ascii_lowercase();
            if part.is_empty() {
                continue;
            }
            match part.as_str() {
                "ctrl" | "control" => modifiers |= MOD_CONTROL,
                "alt" => modifiers |= MOD_ALT,
                "shift" => modifiers |= MOD_SHIFT,
                "win" | "super" | "meta" => modifiers |= MOD_WIN,
                other => {
                    if let Some(code) = vk_for(other) {
                        vk = Some(code);
                    }
                }
            }
        }
        vk.map(|vk| Binding { modifiers, vk })
    }

    /// Legacy parser kept for the unit test and callers that need the
    /// `RegisterHotKey` tuple `(modifiers | MOD_NOREPEAT, vk)`.
    #[allow(dead_code)]
    pub fn parse_hotkey(text: &str) -> Option<(u32, u32)> {
        parse_binding(text).map(|b| (b.modifiers | MOD_NOREPEAT, b.vk))
    }

    fn key_down(vk: u32) -> bool {
        // SAFETY: GetAsyncKeyState has no preconditions; the high bit is the
        // current down state.
        (unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000) != 0
    }

    fn modifiers_down(modifiers: u32) -> bool {
        let pairs = [
            (MOD_CONTROL, VK_CONTROL),
            (MOD_ALT, VK_MENU),
            (MOD_SHIFT, VK_SHIFT),
        ];
        let generic = pairs
            .iter()
            .all(|(flag, vk)| modifiers & flag == 0 || key_down(*vk as u32));
        let win = modifiers & MOD_WIN == 0 || key_down(VK_LWIN as u32) || key_down(VK_RWIN as u32);
        generic && win
    }

    fn binding_down(binding: Binding) -> bool {
        modifiers_down(binding.modifiers) && key_down(binding.vk)
    }

    fn settings_text<'a>(settings: &'a Settings, action: &str) -> &'a str {
        match action {
            "toggle" => &settings.hotkeys.toggle,
            "cycle_bone" => &settings.hotkeys.cycle_bone,
            "panic" => &settings.hotkeys.panic,
            "hold_aim" => &settings.hotkeys.hold_aim,
            _ => &settings.hotkeys.overlay_toggle,
        }
    }

    fn wanted(settings: &Settings) -> [Option<Binding>; ACTIONS.len()] {
        let mut out = [None; ACTIONS.len()];
        if !settings.global_hotkeys_enabled {
            return out;
        }
        for (index, action) in ACTIONS.iter().enumerate() {
            out[index] = parse_binding(settings_text(settings, action));
        }
        out
    }

    pub fn run(ctx: Ctx, tx: Sender<Command>) {
        let mut bindings: [Option<Binding>; ACTIONS.len()] = [None; ACTIONS.len()];
        let mut previous_down = [false; ACTIONS.len()];
        let mut hold_sent = false;
        let mut last_reload = Instant::now() - SETTINGS_RELOAD;
        loop {
            if ctx.shutdown.load(Ordering::Relaxed) {
                if hold_sent {
                    let _ = tx.send(Command::HoldAim { active: false });
                }
                return;
            }
            if last_reload.elapsed() >= SETTINGS_RELOAD {
                last_reload = Instant::now();
                let settings = {
                    let conn = ctx.db.lock().expect("db lock");
                    crate::db::settings_get(&conn).unwrap_or_default()
                };
                bindings = wanted(&settings);
            }
            // Focus gate: never fire anything while AIMFORGE itself is focused.
            let gated = ctx.app_focus.load(Ordering::SeqCst);
            for (index, action) in ACTIONS.iter().enumerate() {
                let down = !gated
                    && bindings[index]
                        .map(binding_down)
                        .unwrap_or(false);
                let was_down = previous_down[index];
                previous_down[index] = down;
                if *action == "hold_aim" {
                    if hold_sent != down {
                        hold_sent = down;
                        let _ = tx.send(Command::HoldAim { active: down });
                    }
                } else if down && !was_down {
                    let _ = tx.send(Command::Hotkey {
                        action: (*action).to_string(),
                    });
                }
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn parses_function_and_modifier_hotkeys() {
        use super::imp::parse_hotkey;
        assert_eq!(parse_hotkey("F6"), Some((0x4000, 0x75)));
        assert_eq!(parse_hotkey("ctrl+shift+F6"), Some((0x4006, 0x75)));
        assert_eq!(parse_hotkey("F24"), Some((0x4000, 0x87)));
        assert_eq!(parse_hotkey("insert"), Some((0x4000, 0x2D)));
        assert_eq!(parse_hotkey(""), None);
        assert_eq!(parse_hotkey("banana"), None);
    }

    #[cfg(windows)]
    #[test]
    fn parses_mouse_side_buttons_and_rejects_modifier_only() {
        use super::imp::{parse_binding, Binding};
        assert_eq!(
            parse_binding("mouse5"),
            Some(Binding {
                modifiers: 0,
                vk: 0x06
            })
        );
        assert_eq!(
            parse_binding("mouse4"),
            Some(Binding {
                modifiers: 0,
                vk: 0x05
            })
        );
        assert_eq!(
            parse_binding("ctrl+Mouse4"),
            Some(Binding {
                modifiers: 0x0002,
                vk: 0x05
            })
        );
        assert_eq!(parse_binding("ctrl+shift"), None);
        assert_eq!(parse_binding(""), None);
    }
}
