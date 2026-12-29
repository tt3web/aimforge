// One-shot patch for the aimforge-core crate copied from src-tauri.
// Every replacement asserts the old text exists exactly once.
import { readFileSync, writeFileSync } from "node:fs";

const root = new URL("../crates/aimforge-core/src/", import.meta.url);
const patches = [];

function patch(file, oldText, newText) {
  patches.push({ file, oldText, newText });
}

patch(
  "engine.rs",
  `//! All shared state exposed to Tauri commands (\`status\`, \`telemetry\`, \`db\`) is
//! mirrored in \`Ctx\`, which is \`Clone\` (Arcs + an \`AppHandle\`).`,
  `//! All shared state exposed to the RPC layer (\`status\`, \`telemetry\`, \`db\`) is
//! mirrored in \`Ctx\`, which is \`Clone\` (Arcs + the event sink).`,
);

patch(
  "engine.rs",
  `use rusqlite::Connection;
use tauri::{AppHandle, Emitter};

use crate::db;
use crate::model::*;
use crate::time::{iso_now, now_ms, uid};`,
  `use rusqlite::Connection;
use serde::Serialize;

use crate::db;
use crate::model::*;
use crate::time::{iso_now, now_ms, uid};

/// Event sink: receives every push notification (\`engine://telemetry\`,
/// \`engine://status\`, \`engine://log\`, \`hotkey://action\`). The core wires it to
/// a JSON line on stdout; tests wire it to a \`Vec\`.
pub type EventSink = Arc<dyn Fn(&str, serde_json::Value) + Send + Sync>;

pub fn emit_event<T: Serialize>(events: &EventSink, name: &str, payload: &T) {
    match serde_json::to_value(payload) {
        Ok(value) => events(name, value),
        Err(error) => eprintln!("[aimforge] event '{name}' could not be encoded: {error}"),
    }
}`,
);

patch(
  "engine.rs",
  `#[derive(Clone)]
pub struct Ctx {
    pub app: AppHandle,
    pub db: Arc<Mutex<Connection>>,
    pub status: Arc<Mutex<EngineStatus>>,
    pub telemetry: Arc<Mutex<EngineTelemetry>>,
    pub data_dir: Arc<PathBuf>,
    pub db_path: Arc<PathBuf>,
    pub exports_dir: Arc<PathBuf>,
}

impl Ctx {
    pub fn app_info(&self) -> AppInfo {
        AppInfo {
            name: "AIMFORGE".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            tauri_version: tauri::VERSION.into(),
            platform: std::env::consts::OS.into(),
            db_path: self.db_path.display().to_string(),
            data_dir: self.data_dir.display().to_string(),
            environment: "tauri".into(),
            simulated_available: true,
        }
    }

    pub fn status(&self) -> EngineStatus {
        self.status.lock().expect("status lock").clone()
    }

    pub fn set_status(&self, next: EngineStatus) {
        *self.status.lock().expect("status lock") = next.clone();
        let _ = self.app.emit("engine://status", &next);
    }

    pub fn telemetry(&self) -> EngineTelemetry {
        self.telemetry.lock().expect("telemetry lock").clone()
    }

    pub fn emit_telemetry(&self, next: EngineTelemetry) {
        *self.telemetry.lock().expect("telemetry lock") = next.clone();
        let _ = self.app.emit("engine://telemetry", &next);
    }

    pub fn emit_hotkey(&self, action: &str) {
        let _ = self.app.emit("hotkey://action", HotkeyEvent { action: action.into() });
    }`,
  `#[derive(Clone)]
pub struct Ctx {
    pub events: EventSink,
    pub db: Arc<Mutex<Connection>>,
    pub status: Arc<Mutex<EngineStatus>>,
    pub telemetry: Arc<Mutex<EngineTelemetry>>,
    pub data_dir: Arc<PathBuf>,
    pub db_path: Arc<PathBuf>,
    pub exports_dir: Arc<PathBuf>,
    pub shutdown: Arc<std::sync::atomic::AtomicBool>,
}

impl Ctx {
    pub fn app_info(&self) -> AppInfo {
        AppInfo {
            name: "AIMFORGE".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            runtime_version: option_env!("AIMFORGE_RUNTIME_VERSION")
                .unwrap_or("unknown")
                .into(),
            platform: std::env::consts::OS.into(),
            db_path: self.db_path.display().to_string(),
            data_dir: self.data_dir.display().to_string(),
            environment: "electron".into(),
            simulated_available: true,
        }
    }

    pub fn status(&self) -> EngineStatus {
        self.status.lock().expect("status lock").clone()
    }

    pub fn set_status(&self, next: EngineStatus) {
        *self.status.lock().expect("status lock") = next.clone();
        emit_event(&self.events, "engine://status", &next);
    }

    pub fn telemetry(&self) -> EngineTelemetry {
        self.telemetry.lock().expect("telemetry lock").clone()
    }

    pub fn emit_telemetry(&self, next: EngineTelemetry) {
        *self.telemetry.lock().expect("telemetry lock") = next.clone();
        emit_event(&self.events, "engine://telemetry", &next);
    }

    pub fn emit_hotkey(&self, action: &str) {
        emit_event(&self.events, "hotkey://action", &HotkeyEvent { action: action.into() });
    }`,
);

patch(
  "engine.rs",
  `        let payload = LogLineEvent {
            session_id: session_id.to_string(),
            entry: entry.clone(),
        };
        let _ = self.app.emit("engine://log", &payload);
        entry
    }
}

pub fn hex(value: u64) -> String {
    format!("0x{value:X}")
}

pub fn screen_size(app: &AppHandle) -> (u32, u32) {
    if let Ok(Some(monitor)) = app.primary_monitor() {
        let size = monitor.size();
        if size.width >= 320 && size.height >= 240 {
            return (size.width, size.height);
        }
    }
    (1920, 1080)
}`,
  `        let payload = LogLineEvent {
            session_id: session_id.to_string(),
            entry: entry.clone(),
        };
        emit_event(&self.events, "engine://log", &payload);
        entry
    }
}

pub fn hex(value: u64) -> String {
    format!("0x{value:X}")
}

#[cfg(windows)]
fn primary_screen() -> (u32, u32) {
    #[link(name = "user32")]
    extern "system" {
        fn GetSystemMetrics(index: i32) -> i32;
    }
    const SM_CXSCREEN: i32 = 0;
    const SM_CYSCREEN: i32 = 1;
    // SAFETY: GetSystemMetrics has no preconditions.
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    if width >= 320 && height >= 240 {
        (width as u32, height as u32)
    } else {
        (1920, 1080)
    }
}

#[cfg(not(windows))]
fn primary_screen() -> (u32, u32) {
    (1920, 1080)
}

/// Primary monitor size in physical pixels (engine projection space).
pub fn screen_size() -> (u32, u32) {
    primary_screen()
}`,
);

patch("engine.rs", `    let screen = screen_size(&ctx.app);`, `    let screen = screen_size();`);

patch(
  "model.rs",
  `pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub tauri_version: String,
    pub platform: String,
    pub db_path: String,
    pub data_dir: String,
    pub environment: String,
    pub simulated_available: bool,
}`,
  `pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub runtime_version: String,
    pub platform: String,
    pub db_path: String,
    pub data_dir: String,
    pub environment: String,
    pub simulated_available: bool,
}`,
);

patch(
  "seed.rs",
  `/// Parses the embedded seed once. Invalid JSON panics at first use: the app
/// cannot run without its catalog, and a silent fallback would hide a broken
/// seed dump.
pub fn load() -> &'static SeedBundle {
    BUNDLE.get_or_init(|| match serde_json::from_str::<SeedBundle>(include_str!("../seed.json")) {
        Ok(bundle) => bundle,
        Err(error) => panic!("src-tauri/seed.json is invalid ({error}); run \`npm run seed:dump\`"),
    })
}`,
  `/// Parses the embedded seed once. Invalid JSON panics at first use: the app
/// cannot run without its catalog, and a silent fallback would hide a broken
/// seed dump.
pub fn load() -> &'static SeedBundle {
    BUNDLE.get_or_init(|| match serde_json::from_str::<SeedBundle>(include_str!("../seed.json")) {
        Ok(bundle) => bundle,
        Err(error) => panic!("crates/aimforge-core/seed.json is invalid ({error}); run \`npm run seed:dump\`"),
    })
}`,
);

patch(
  "seed.rs",
  `//! Seed fixtures. \`seed.json\` is generated from the TypeScript single source
//! (\`npm run seed:dump\`) and embedded at compile time, so the catalog, presets,
//! settings and demo sessions can never drift between preview and desktop.`,
  `//! Seed fixtures. \`seed.json\` is generated from the TypeScript single source
//! (\`npm run seed:dump\`) and embedded at compile time, so the catalog, presets,
//! settings and demo sessions can never drift between preview and desktop.`,
);

for (const { file, oldText, newText } of patches) {
  const path = new URL(file, root);
  const source = readFileSync(path, "utf8");
  const first = source.indexOf(oldText);
  if (first < 0) throw new Error(`${file}: old text not found:\n${oldText.slice(0, 120)}`);
  const second = source.indexOf(oldText, first + 1);
  if (second >= 0) throw new Error(`${file}: old text matches more than once`);
  writeFileSync(path, source.replace(oldText, newText), "utf8");
  console.log(`patched ${file}`);
}
