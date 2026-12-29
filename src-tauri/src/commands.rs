//! Tauri command surface. Argument names are camelCase on the JS side
//! (`gameId`, `presetId`, `handleId`, …), which Tauri maps to the snake_case
//! parameters below. Every command returns `Result<T, String>` and fails loud:
//! rejections carry the offending field or the engine message.

use std::collections::HashMap;
use std::sync::mpsc::{self, Sender, SyncSender};
use std::sync::{Arc, Mutex};

use aim_engine::Preset;
use tauri::State;

use crate::db;
use crate::devtools;
use crate::engine::{self, Command, Ctx};
use crate::model::*;
use crate::seed;
use crate::time::{iso_now, uid};

pub struct AppState {
    pub ctx: Ctx,
    pub tx: Mutex<Option<Sender<Command>>>,
    pub scans: Arc<Mutex<HashMap<String, devtools::ScanSlot>>>,
}

fn channel(state: &AppState) -> Result<Sender<Command>, String> {
    state
        .tx
        .lock()
        .expect("engine channel lock")
        .clone()
        .ok_or_else(|| "engine worker is not running".to_string())
}

/// Sends a command to the engine worker and awaits its typed reply.
async fn ask<T: Send + 'static>(
    state: &AppState,
    build: impl FnOnce(SyncSender<T>) -> Command + Send + 'static,
) -> Result<T, String> {
    let tx = channel(state)?;
    let (reply_tx, reply_rx) = mpsc::sync_channel::<T>(1);
    tx.send(build(reply_tx))
        .map_err(|_| "engine worker is not running".to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        reply_rx
            .recv()
            .map_err(|_| "engine worker dropped the reply".to_string())
    })
    .await
    .map_err(|error| format!("engine reply task failed: {error}"))?
}

fn build_bootstrap(state: &AppState) -> Result<Bootstrap, String> {
    let ctx = &state.ctx;
    let (catalog, presets, sessions, settings) = {
        let conn = ctx.db.lock().expect("db lock");
        (
            db::catalog_all(&conn)?,
            db::presets_all(&conn)?,
            db::sessions_list(&conn)?,
            db::settings_get(&conn)?,
        )
    };
    Ok(Bootstrap {
        info: ctx.app_info(),
        catalog,
        presets,
        sessions,
        settings,
        engine: ctx.status(),
        processes: devtools::process_options(),
    })
}

/* ------------------------------------------------------------------ */
/*  App + data                                                         */
/* ------------------------------------------------------------------ */

#[tauri::command]
pub fn bootstrap(state: State<'_, AppState>) -> Result<Bootstrap, String> {
    build_bootstrap(&state)
}

#[tauri::command]
pub fn app_info(state: State<'_, AppState>) -> AppInfo {
    state.ctx.app_info()
}

#[tauri::command]
pub fn catalog_list(state: State<'_, AppState>) -> Result<Vec<CatalogEntry>, String> {
    let conn = state.ctx.db.lock().expect("db lock");
    db::catalog_all(&conn)
}

#[tauri::command]
pub fn preset_list(state: State<'_, AppState>) -> Result<Vec<Preset>, String> {
    let conn = state.ctx.db.lock().expect("db lock");
    db::presets_all(&conn)
}

#[tauri::command]
pub fn preset_save(state: State<'_, AppState>, preset: Preset) -> Result<PresetSaveResult, String> {
    let conn = state.ctx.db.lock().expect("db lock");
    db::preset_save(&conn, &preset)
}

#[tauri::command]
pub fn preset_duplicate(state: State<'_, AppState>, id: String) -> Result<Preset, String> {
    let conn = state.ctx.db.lock().expect("db lock");
    let source = db::preset_get(&conn, &id)?.ok_or_else(|| "Preset not found".to_string())?;
    let mut copy = source.clone();
    copy.id = uid("preset");
    // Same rule as the preview bridge: the copy suffix never pushes the name
    // past 64 characters.
    let stem: String = source.name.chars().take(57).collect();
    copy.name = format!("{} (copy)", stem.trim_end());
    let now = iso_now();
    copy.created_at = now.clone();
    copy.updated_at = now;
    let saved = db::preset_save(&conn, &copy)?;
    Ok(saved.preset)
}

#[tauri::command]
pub fn preset_delete(state: State<'_, AppState>, id: String) -> Result<bool, String> {
    let conn = state.ctx.db.lock().expect("db lock");
    db::preset_delete(&conn, &id)
}

#[tauri::command]
pub async fn preset_verify(preset: Preset) -> Result<VerifyReport, String> {
    tauri::async_runtime::spawn_blocking(move || engine::verify_preset(&preset))
        .await
        .map_err(|error| format!("verify task failed: {error}"))
}

#[tauri::command]
pub fn process_list() -> Vec<ProcessOption> {
    devtools::process_options()
}

#[tauri::command]
pub async fn module_list(pid: u32, process_name: String) -> Result<Vec<ModuleOption>, String> {
    tauri::async_runtime::spawn_blocking(move || devtools::module_options(pid, &process_name))
        .await
        .map_err(|error| format!("module list task failed: {error}"))?
}

#[tauri::command]
pub fn session_list(state: State<'_, AppState>) -> Result<Vec<SessionSummary>, String> {
    let conn = state.ctx.db.lock().expect("db lock");
    db::sessions_list(&conn)
}

#[tauri::command]
pub fn session_get(state: State<'_, AppState>, id: String) -> Result<Option<SessionDetail>, String> {
    let conn = state.ctx.db.lock().expect("db lock");
    db::session_get(&conn, &id)
}

#[tauri::command]
pub fn settings_get(state: State<'_, AppState>) -> Result<Settings, String> {
    let conn = state.ctx.db.lock().expect("db lock");
    db::settings_get(&conn)
}

#[tauri::command]
pub fn settings_set(state: State<'_, AppState>, mut settings: Settings) -> Result<Settings, String> {
    settings.schema_version = 1;
    settings.session_retention = settings.session_retention.min(500);
    settings.default_hz = settings.default_hz.clamp(30, 1000);
    settings.cv_confidence = settings.cv_confidence.clamp(0.05, 0.95);
    let conn = state.ctx.db.lock().expect("db lock");
    db::settings_set(&conn, &settings)?;
    db::sessions_prune(&conn, settings.session_retention)?;
    db::settings_get(&conn)
}

/* ------------------------------------------------------------------ */
/*  Engine                                                             */
/* ------------------------------------------------------------------ */

#[tauri::command]
pub async fn attach_game(state: State<'_, AppState>, game_id: String) -> Result<AttachResult, String> {
    ask(&state, move |reply| Command::Attach { game_id, reply }).await
}

#[tauri::command]
pub async fn detach_game(state: State<'_, AppState>) -> Result<AttachResult, String> {
    ask(&state, |reply| Command::Detach { reply }).await
}

#[tauri::command]
pub async fn engine_start(state: State<'_, AppState>, preset_id: String) -> Result<RunResult, String> {
    ask(&state, move |reply| Command::Start { preset_id, reply }).await
}

#[tauri::command]
pub async fn engine_stop(state: State<'_, AppState>) -> Result<RunResult, String> {
    ask(&state, |reply| Command::Stop { reply }).await
}

#[tauri::command]
pub fn engine_status(state: State<'_, AppState>) -> EngineStatus {
    state.ctx.status()
}

#[tauri::command]
pub fn engine_telemetry(state: State<'_, AppState>) -> EngineTelemetry {
    state.ctx.telemetry()
}

/* ------------------------------------------------------------------ */
/*  Dev tools                                                          */
/* ------------------------------------------------------------------ */

#[tauri::command]
pub async fn signature_test(request: SignatureTestRequest) -> Result<SignatureTestResult, String> {
    tauri::async_runtime::spawn_blocking(move || devtools::signature_test(&request))
        .await
        .map_err(|error| format!("signature test task failed: {error}"))
}

#[tauri::command]
pub async fn value_scan_start(
    state: State<'_, AppState>,
    request: ScanStartRequest,
) -> Result<ScanSession, String> {
    let scans = state.scans.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let handle = uid("scan");
        let (session, slot) = devtools::scan_open(&request, &handle)?;
        scans.lock().expect("scans lock").insert(handle, slot);
        Ok::<ScanSession, String>(session)
    })
    .await
    .map_err(|error| format!("scan task failed: {error}"))?
}

#[tauri::command]
pub async fn value_scan_next(
    state: State<'_, AppState>,
    request: ScanNextRequest,
) -> Result<ScanSession, String> {
    let scans = state.scans.clone();
    let handle = request.handle_id.clone();
    let slot = scans
        .lock()
        .expect("scans lock")
        .remove(&handle)
        .ok_or_else(|| "Scan session not found or closed".to_string())?;
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let started = std::time::Instant::now();
        let mut slot = slot;
        let response = devtools::scan_refine(&mut slot, &request, started);
        (slot, response)
    })
    .await
    .map_err(|error| format!("scan task failed: {error}"))?;
    let (slot, response) = outcome;
    scans.lock().expect("scans lock").insert(handle, slot);
    response
}

#[tauri::command]
pub fn value_scan_rows(
    state: State<'_, AppState>,
    handle_id: String,
    offset: usize,
    limit: usize,
) -> Result<Vec<ScanRow>, String> {
    let scans = state.scans.lock().expect("scans lock");
    let slot = scans
        .get(&handle_id)
        .ok_or_else(|| "Scan session not found or closed".to_string())?;
    Ok(devtools::scan_rows(slot, offset, limit))
}

#[tauri::command]
pub fn value_scan_close(state: State<'_, AppState>, handle_id: String) -> bool {
    state.scans.lock().expect("scans lock").remove(&handle_id).is_some()
}

#[tauri::command]
pub async fn pointer_scan(request: PointerScanRequest) -> Result<PointerScanResult, String> {
    tauri::async_runtime::spawn_blocking(move || devtools::pointer_scan_run(&request))
        .await
        .map_err(|error| format!("pointer scan task failed: {error}"))
}

#[tauri::command]
pub async fn struct_inspect(state: State<'_, AppState>, preset: Preset) -> Result<StructInspectResult, String> {
    let screen = engine::screen_size(&state.ctx.app);
    tauri::async_runtime::spawn_blocking(move || devtools::struct_inspect(&preset, screen))
        .await
        .map_err(|error| format!("struct inspect task failed: {error}"))
}

#[tauri::command]
pub async fn memory_peek(
    process_name: String,
    address_hex: String,
    length: usize,
) -> Result<MemoryPeekResult, String> {
    tauri::async_runtime::spawn_blocking(move || devtools::memory_peek(&process_name, &address_hex, length))
        .await
        .map_err(|error| format!("memory peek task failed: {error}"))
}

/* ------------------------------------------------------------------ */
/*  Exports + reset                                                    */
/* ------------------------------------------------------------------ */

fn write_export(dir: &std::path::Path, name: &str, body: &str) -> Result<ExportResult, String> {
    std::fs::create_dir_all(dir).map_err(|error| format!("create {}: {error}", dir.display()))?;
    let path = dir.join(name);
    std::fs::write(&path, body).map_err(|error| format!("write {}: {error}", path.display()))?;
    Ok(ExportResult {
        path: path.display().to_string(),
        bytes: body.len() as u64,
    })
}

#[tauri::command]
pub fn export_preset(state: State<'_, AppState>, preset_id: String) -> Result<ExportResult, String> {
    let preset = {
        let conn = state.ctx.db.lock().expect("db lock");
        db::preset_get(&conn, &preset_id)?.ok_or_else(|| format!("Preset '{preset_id}' not found"))?
    };
    let body = format!(
        "{}\n",
        serde_json::to_string_pretty(&preset).map_err(|error| format!("encode preset: {error}"))?
    );
    write_export(&state.ctx.exports_dir, &format!("{}.json", preset.id), &body)
}

#[tauri::command]
pub fn export_session(state: State<'_, AppState>, session_id: String) -> Result<ExportResult, String> {
    let detail = {
        let conn = state.ctx.db.lock().expect("db lock");
        db::session_get(&conn, &session_id)?.ok_or_else(|| format!("Session '{session_id}' not found"))?
    };
    let body = format!(
        "{}\n",
        serde_json::to_string_pretty(&detail).map_err(|error| format!("encode session: {error}"))?
    );
    write_export(&state.ctx.exports_dir, &format!("{}.json", detail.summary.id), &body)
}

/// Stops any run, detaches, wipes the database and reinstalls the seed.
#[tauri::command]
pub async fn reset_demo_data(state: State<'_, AppState>) -> Result<Bootstrap, String> {
    if let Ok(tx) = channel(&state) {
        let (stop_tx, stop_rx) = mpsc::sync_channel::<RunResult>(1);
        if tx.send(Command::Stop { reply: stop_tx }).is_ok() {
            let _ = tauri::async_runtime::spawn_blocking(move || stop_rx.recv()).await;
        }
        let (detach_tx, detach_rx) = mpsc::sync_channel::<AttachResult>(1);
        if tx.send(Command::Detach { reply: detach_tx }).is_ok() {
            let _ = tauri::async_runtime::spawn_blocking(move || detach_rx.recv()).await;
        }
    }
    state.scans.lock().expect("scans lock").clear();
    {
        let conn = state.ctx.db.lock().expect("db lock");
        db::reset_to_seed(&conn, seed::load())?;
    }
    build_bootstrap(&state)
}
