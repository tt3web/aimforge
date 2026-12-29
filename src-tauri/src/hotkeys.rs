//! Global hotkeys through `RegisterHotKey` (raw user32 FFI, no extra crates).
//!
//! One thread owns a private message queue; it registers `toggle`, `cycleBone`
//! and `panic` from Settings, re-registers when the settings row changes, and
//! forwards `WM_HOTKEY` into the engine command channel. Registration failures
//! (another app already owns the key) are logged, never fatal.

use std::sync::mpsc::Sender;

use crate::engine::{Command, Ctx};

/// Key id → action name. Order matches the `desired` array below.
const SLOTS: [(i32, &str); 3] = [(1, "toggle"), (2, "cycle_bone"), (3, "panic")];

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
        let _ = (ctx, tx);
    }
}

#[cfg(windows)]
mod imp {
    use super::SLOTS;
    use crate::engine::{Command, Ctx};
    use crate::model::Settings;
    use std::ffi::c_void;
    use std::sync::mpsc::Sender;
    use std::time::Duration;

    type Hwnd = *mut c_void;
    type Wparam = usize;
    type Lparam = isize;

    const WM_HOTKEY: u32 = 0x0312;
    const PM_REMOVE: u32 = 0x0001;
    const MOD_ALT: u32 = 0x0001;
    const MOD_CONTROL: u32 = 0x0002;
    const MOD_SHIFT: u32 = 0x0004;
    const MOD_WIN: u32 = 0x0008;
    const MOD_NOREPEAT: u32 = 0x4000;

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct Msg {
        hwnd: Hwnd,
        message: u32,
        w_param: Wparam,
        l_param: Lparam,
        time: u32,
        pt: Point,
        l_private: u32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterHotKey(hwnd: Hwnd, id: i32, modifiers: u32, vk: u32) -> i32;
        fn UnregisterHotKey(hwnd: Hwnd, id: i32) -> i32;
        fn PeekMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32, remove: u32) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetLastError() -> u32;
    }

    /// Parses `"F8"`, `"ctrl+shift+F6"`, `"Insert"`, `"A"` → (modifiers, vk).
    pub fn parse_hotkey(text: &str) -> Option<(u32, u32)> {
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
                other => vk = vk_for(other),
            }
        }
        vk.map(|vk| (modifiers | MOD_NOREPEAT, vk))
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
            _ => None,
        }
    }

    fn wanted(settings: &Settings) -> [(&'static str, Option<(u32, u32)>); 3] {
        if !settings.global_hotkeys_enabled {
            return [("toggle", None), ("cycle_bone", None), ("panic", None)];
        }
        [
            ("toggle", parse_hotkey(&settings.hotkeys.toggle)),
            ("cycle_bone", parse_hotkey(&settings.hotkeys.cycle_bone)),
            ("panic", parse_hotkey(&settings.hotkeys.panic)),
        ]
    }

    pub fn run(ctx: Ctx, tx: Sender<Command>) {
        let mut active: [Option<(u32, u32)>; 3] = [None, None, None];
        let mut reported: [String; 3] = [String::new(), String::new(), String::new()];
        // Creates this thread's message queue before the first RegisterHotKey.
        let mut probe: Msg = unsafe { std::mem::zeroed() };
        unsafe {
            PeekMessageW(&mut probe, std::ptr::null_mut(), 0, 0, 0);
        }

        loop {
            let settings = {
                let conn = ctx.db.lock().expect("db lock");
                crate::db::settings_get(&conn).unwrap_or_default()
            };
            let desired = wanted(&settings);
            for (index, (action, binding)) in desired.iter().enumerate() {
                if active[index] == *binding {
                    continue;
                }
                if active[index].is_some() {
                    unsafe {
                        UnregisterHotKey(std::ptr::null_mut(), SLOTS[index].0);
                    }
                    active[index] = None;
                }
                if let Some((modifiers, vk)) = binding {
                    let registered = unsafe { RegisterHotKey(std::ptr::null_mut(), SLOTS[index].0, *modifiers, *vk) };
                    if registered != 0 {
                        active[index] = Some((*modifiers, *vk));
                        reported[index].clear();
                    } else {
                        let os_error = unsafe { GetLastError() };
                        let label = hotkey_label(settings_text(&settings, action));
                        if reported[index] != label {
                            reported[index] = label.clone();
                            eprintln!(
                                "[aimforge] global hotkey '{action}' ({label}) was refused by Windows (os error {os_error}); another application already owns it"
                            );
                        }
                    }
                }
            }
            pump(&tx);
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    fn settings_text<'a>(settings: &'a Settings, action: &str) -> &'a str {
        match action {
            "toggle" => &settings.hotkeys.toggle,
            "cycle_bone" => &settings.hotkeys.cycle_bone,
            _ => &settings.hotkeys.panic,
        }
    }

    fn hotkey_label(text: &str) -> String {
        text.trim().to_string()
    }

    fn pump(tx: &Sender<Command>) {
        for _ in 0..32 {
            let mut msg: Msg = unsafe { std::mem::zeroed() };
            let has_message = unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) };
            if has_message == 0 {
                return;
            }
            if msg.message == WM_HOTKEY {
                let id = msg.w_param as i32;
                if let Some((_, action)) = SLOTS.iter().find(|(slot, _)| *slot == id) {
                    let _ = tx.send(Command::Hotkey {
                        action: (*action).to_string(),
                    });
                }
            }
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
}
