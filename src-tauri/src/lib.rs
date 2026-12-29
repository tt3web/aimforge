//! AIMFORGE desktop shell: wires the SQLite store, the engine worker and the
//! global hotkey thread, then hands the frontend its command surface.

mod commands;
mod db;
mod devtools;
mod engine;
mod hotkeys;
mod model;
mod seed;
mod time;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tauri::Manager;

fn io_error(message: String) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::Other, message)
}

pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            eprintln!("[aimforge] setup: begin");
            let data_dir = app
                .path()
                .app_data_dir()
                .map_err(|error| io_error(format!("resolve app data dir: {error}")))?;
            std::fs::create_dir_all(&data_dir)
                .map_err(|error| io_error(format!("create data dir {}: {error}", data_dir.display())))?;
            let exports_dir = data_dir.join("exports");
            std::fs::create_dir_all(&exports_dir)
                .map_err(|error| io_error(format!("create exports dir {}: {error}", exports_dir.display())))?;
            let db_path = data_dir.join("aimforge.db");
            eprintln!("[aimforge] setup: dirs ready at {}", data_dir.display());

            let conn = db::open(&db_path).map_err(io_error)?;
            db::ensure_seeded(&conn, seed::load()).map_err(io_error)?;
            eprintln!("[aimforge] setup: database ready at {}", db_path.display());

            let ctx = engine::Ctx {
                app: app.handle().clone(),
                db: Arc::new(Mutex::new(conn)),
                status: Arc::new(Mutex::new(model::EngineStatus::idle())),
                telemetry: Arc::new(Mutex::new(model::EngineTelemetry::empty())),
                data_dir: Arc::new(data_dir),
                db_path: Arc::new(db_path),
                exports_dir: Arc::new(exports_dir),
            };
            let tx = engine::spawn_worker(ctx.clone());
            hotkeys::spawn(ctx.clone(), tx.clone());
            app.manage(commands::AppState {
                ctx,
                tx: Mutex::new(Some(tx)),
                scans: Arc::new(Mutex::new(HashMap::new())),
            });
            eprintln!("[aimforge] setup: engine worker and hotkeys started");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::bootstrap,
            commands::app_info,
            commands::catalog_list,
            commands::preset_list,
            commands::preset_save,
            commands::preset_duplicate,
            commands::preset_delete,
            commands::preset_verify,
            commands::process_list,
            commands::module_list,
            commands::signature_test,
            commands::value_scan_start,
            commands::value_scan_next,
            commands::value_scan_rows,
            commands::value_scan_close,
            commands::pointer_scan,
            commands::struct_inspect,
            commands::memory_peek,
            commands::attach_game,
            commands::detach_game,
            commands::engine_start,
            commands::engine_stop,
            commands::engine_status,
            commands::engine_telemetry,
            commands::session_list,
            commands::session_get,
            commands::settings_get,
            commands::settings_set,
            commands::export_preset,
            commands::export_session,
            commands::reset_demo_data,
        ])
        .run(tauri::generate_context!())
        .expect("error while running AIMFORGE");
}
