//! AIMFORGE headless core: SQLite store, engine worker, global hotkeys and dev
//! tools, exposed as synchronous methods that `main.rs` serves over
//! line-delimited JSON-RPC on stdio.

pub mod commands;
pub mod db;
pub mod devtools;
pub mod engine;
pub mod fields;
pub mod hotkeys;
pub mod model;
pub mod seed;
pub mod time;
pub mod watcher;

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use crate::commands::AppState;
use crate::engine::{Ctx, EventSink};
use crate::model::{EngineStatus, EngineTelemetry};

/// Windows defaults to a 15.625 ms timer, which quantises `recv_timeout` in
/// the engine worker and caps 60 Hz presets at ~32 ticks/s. Requesting 1 ms
/// resolution keeps the worker at the preset's `output.hz`.
#[cfg(windows)]
mod platform {
    #[link(name = "winmm")]
    extern "system" {
        fn timeBeginPeriod(period: u32) -> u32;
        fn timeEndPeriod(period: u32) -> u32;
    }

    pub fn raise_timer_resolution() {
        // SAFETY: no preconditions; the matching timeEndPeriod is called on shutdown.
        unsafe {
            timeBeginPeriod(1);
        }
    }

    pub fn restore_timer_resolution() {
        // SAFETY: matches the timeBeginPeriod(1) call in raise_timer_resolution.
        unsafe {
            timeEndPeriod(1);
        }
    }
}

#[cfg(not(windows))]
mod platform {
    pub fn raise_timer_resolution() {}
    pub fn restore_timer_resolution() {}
}

pub struct Core {
    pub state: Arc<AppState>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl Core {
    /// Opens the SQLite store in `data_dir` (creating directories and seeding a
    /// fresh database), then starts the engine worker and the hotkey thread.
    pub fn open(data_dir: &Path, events: EventSink) -> Result<Core, String> {
        platform::raise_timer_resolution();
        std::fs::create_dir_all(data_dir)
            .map_err(|error| format!("create data dir {}: {error}", data_dir.display()))?;
        let exports_dir = data_dir.join("exports");
        std::fs::create_dir_all(&exports_dir)
            .map_err(|error| format!("create exports dir {}: {error}", exports_dir.display()))?;
        let db_path = data_dir.join("aimforge.db");
        let conn = db::open(&db_path)?;
        db::ensure_seeded(&conn, seed::load())?;

        let ctx = Ctx {
            events,
            db: Arc::new(Mutex::new(conn)),
            status: Arc::new(Mutex::new(EngineStatus::idle())),
            telemetry: Arc::new(Mutex::new(EngineTelemetry::empty())),
            data_dir: Arc::new(data_dir.to_path_buf()),
            db_path: Arc::new(db_path),
            exports_dir: Arc::new(exports_dir),
            shutdown: Arc::new(AtomicBool::new(false)),
            app_focus: Arc::new(AtomicBool::new(false)),
        };
        let (tx, worker) = engine::spawn_worker(ctx.clone());
        hotkeys::spawn(ctx.clone(), tx.clone());
watcher::spawn(ctx.clone(), tx.clone());
        Ok(Core {
            state: Arc::new(AppState {
                ctx,
                tx: Mutex::new(Some(tx)),
                scans: Arc::new(Mutex::new(HashMap::new())),
            }),
            worker: Mutex::new(Some(worker)),
        })
    }

    pub fn invoke(&self, method: &str, params: &serde_json::Value) -> Result<serde_json::Value, String> {
        commands::dispatch(&self.state, method, params)
    }

    /// Stops the engine worker (which flushes an active session as aborted) and
    /// signals the hotkey thread to release its registrations.
    pub fn shutdown(&self) {
        self.state.ctx.shutdown.store(true, Ordering::SeqCst);
        if let Ok(mut guard) = self.state.tx.lock() {
            guard.take();
        }
        let handle = self.worker.lock().ok().and_then(|mut guard| guard.take());
        if let Some(handle) = handle {
            let _ = handle.join();
        }
        platform::restore_timer_resolution();
    }
}
