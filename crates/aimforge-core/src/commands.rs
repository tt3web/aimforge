//! JSON-RPC dispatch: one function per method, same names and parameter shapes
//! the Tauri command layer had (`gameId`, `presetId`, `handleId`, â€¦). Every
//! method returns `Result<serde_json::Value, String>` and fails loud: rejections
//! carry the offending field or the engine message.

use std::collections::HashMap;
use std::sync::mpsc::{self, Sender, SyncSender};
use std::sync::{Arc, Mutex};

use aim_engine::fieldmap::{
    build_preset, detect_engine, validate_target, validate_vtable, CacheState, DumpCache, Manifest,
    ManifestEntry, PresetInputs,
};
use aim_engine::{
    bind_preset_module, find_process, AimTuning, HotkeyConfig, Preset, ProcessReader,
};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::db;
use crate::devtools;
use crate::engine::{self, Command, Ctx};
use crate::fields;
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
fn ask<T: Send + 'static>(
    state: &AppState,
    build: impl FnOnce(SyncSender<T>) -> Command,
) -> Result<T, String> {
    let tx = channel(state)?;
    let (reply_tx, reply_rx) = mpsc::sync_channel::<T>(1);
    tx.send(build(reply_tx))
        .map_err(|_| "engine worker is not running".to_string())?;
    reply_rx
        .recv()
        .map_err(|_| "engine worker dropped the reply".to_string())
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

fn write_export(dir: &std::path::Path, name: &str, body: &str) -> Result<ExportResult, String> {
    std::fs::create_dir_all(dir).map_err(|error| format!("create {}: {error}", dir.display()))?;
    let path = dir.join(name);
    std::fs::write(&path, body).map_err(|error| format!("write {}: {error}", path.display()))?;
    Ok(ExportResult {
        path: path.display().to_string(),
        bytes: body.len() as u64,
    })
}

/* ------------------------------------------------------------------ */
/*  Parameter decoding                                                 */
/* ------------------------------------------------------------------ */

fn param<T: DeserializeOwned>(params: &Value, key: &str) -> Result<T, String> {
    let raw = params
        .get(key)
        .ok_or_else(|| format!("missing parameter '{key}'"))?;
    serde_json::from_value(raw.clone()).map_err(|error| format!("invalid parameter '{key}': {error}"))
}

fn to_value<T: serde::Serialize>(value: T) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|error| format!("encode response: {error}"))
}

/* ------------------------------------------------------------------ */
/*  App + data                                                         */
/* ------------------------------------------------------------------ */

fn bootstrap(state: &AppState) -> Result<Bootstrap, String> {
    build_bootstrap(state)
}

fn app_info(state: &AppState) -> AppInfo {
    state.ctx.app_info()
}

fn catalog_list(state: &AppState) -> Result<Vec<CatalogEntry>, String> {
    let conn = state.ctx.db.lock().expect("db lock");
    db::catalog_all(&conn)
}

fn catalog_add_game(state: &AppState, request: AddGameRequest) -> Result<AddGameResult, String> {
    let conn = state.ctx.db.lock().expect("db lock");
    db::add_game(&conn, &request)
}

fn preset_import(state: &AppState, preset: Preset) -> Result<PresetImportResult, String> {
    let conn = state.ctx.db.lock().expect("db lock");
    db::import_preset(&conn, preset)
}

fn preset_list(state: &AppState) -> Result<Vec<Preset>, String> {
    let conn = state.ctx.db.lock().expect("db lock");
    db::presets_all(&conn)
}

fn preset_save(state: &AppState, preset: Preset) -> Result<PresetSaveResult, String> {
    let conn = state.ctx.db.lock().expect("db lock");
    db::preset_save(&conn, &preset)
}

fn preset_duplicate(state: &AppState, id: String) -> Result<Preset, String> {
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

fn preset_delete(state: &AppState, id: String) -> Result<bool, String> {
    let conn = state.ctx.db.lock().expect("db lock");
    db::preset_delete(&conn, &id)
}

fn preset_verify(preset: Preset) -> Result<VerifyReport, String> {
    Ok(engine::verify_preset(&preset))
}

fn process_list() -> Vec<ProcessOption> {
    devtools::process_options()
}

fn module_list(pid: u32, process_name: String) -> Result<Vec<ModuleOption>, String> {
    devtools::module_options(pid, &process_name)
}

fn session_list(state: &AppState) -> Result<Vec<SessionSummary>, String> {
    let conn = state.ctx.db.lock().expect("db lock");
    db::sessions_list(&conn)
}

fn session_get(state: &AppState, id: String) -> Result<Option<SessionDetail>, String> {
    let conn = state.ctx.db.lock().expect("db lock");
    db::session_get(&conn, &id)
}

fn settings_get(state: &AppState) -> Result<Settings, String> {
    let conn = state.ctx.db.lock().expect("db lock");
    db::settings_get(&conn)
}

fn settings_set(state: &AppState, mut settings: Settings) -> Result<Settings, String> {
    settings.schema_version = 1;
    settings.session_retention = settings.session_retention.min(500);
    settings.default_hz = settings.default_hz.clamp(30, 1000);
    settings.cv_confidence = settings.cv_confidence.clamp(0.05, 0.95);
    settings.manifest_url = settings.manifest_url.trim().chars().take(500).collect();
    settings.aim_tuning.smoothing = settings.aim_tuning.smoothing.clamp(0.0, 0.98);
    settings.aim_tuning.fov_px = settings.aim_tuning.fov_px.clamp(10.0, 2000.0);
    settings.aim_tuning.max_step = settings.aim_tuning.max_step.clamp(1.0, 240.0);
    settings.aim_tuning.predict_ms = settings.aim_tuning.predict_ms.clamp(0.0, 250.0);
    if !settings.aim_tuning.smoothing.is_finite()
        || !settings.aim_tuning.fov_px.is_finite()
        || !settings.aim_tuning.max_step.is_finite()
        || !settings.aim_tuning.predict_ms.is_finite()
    {
        return Err("ajustes de mira com valor não numérico".into());
    }
    let conn = state.ctx.db.lock().expect("db lock");
    db::settings_set(&conn, &settings)?;
    db::sessions_prune(&conn, settings.session_retention)?;
    db::settings_get(&conn)
}

/* ------------------------------------------------------------------ */
/*  Engine                                                             */
/* ------------------------------------------------------------------ */

fn attach_game(state: &AppState, game_id: String) -> Result<AttachResult, String> {
    ask(state, move |reply| Command::Attach { game_id, reply })
}

fn detach_game(state: &AppState) -> Result<AttachResult, String> {
    ask(state, |reply| Command::Detach { reply })
}

fn engine_start(state: &AppState, preset_id: String) -> Result<RunResult, String> {
    ask(state, move |reply| Command::Start { preset_id, reply })
}

fn engine_stop(state: &AppState) -> Result<RunResult, String> {
    ask(state, |reply| Command::Stop { reply })
}

fn engine_status(state: &AppState) -> EngineStatus {
    state.ctx.status()
}

fn engine_telemetry(state: &AppState) -> EngineTelemetry {
    state.ctx.telemetry()
}

/// Reports whether the AIMFORGE window currently owns focus. The Electron
/// shell calls this on focus/blur; the hotkey thread suppresses every binding
/// while the flag is true.
fn app_focus(state: &AppState, focused: bool) -> bool {
    state
        .ctx
        .app_focus
        .store(focused, std::sync::atomic::Ordering::SeqCst);
    focused
}

/* ------------------------------------------------------------------ */
/*  Dev tools                                                          */
/* ------------------------------------------------------------------ */

fn signature_test(request: SignatureTestRequest) -> Result<SignatureTestResult, String> {
    Ok(devtools::signature_test(&request))
}

fn value_scan_start(state: &AppState, request: ScanStartRequest) -> Result<ScanSession, String> {
    let handle = uid("scan");
    let (session, slot) = devtools::scan_open(&request, &handle)?;
    state.scans.lock().expect("scans lock").insert(handle, slot);
    Ok(session)
}

fn value_scan_next(state: &AppState, request: ScanNextRequest) -> Result<ScanSession, String> {
    let handle = request.handle_id.clone();
    let slot = state
        .scans
        .lock()
        .expect("scans lock")
        .remove(&handle)
        .ok_or_else(|| "Scan session not found or closed".to_string())?;
    let started = std::time::Instant::now();
    let mut slot = slot;
    let response = devtools::scan_refine(&mut slot, &request, started);
    state.scans.lock().expect("scans lock").insert(handle, slot);
    response
}

fn value_scan_rows(
    state: &AppState,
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

fn value_scan_close(state: &AppState, handle_id: String) -> bool {
    state.scans.lock().expect("scans lock").remove(&handle_id).is_some()
}

fn pointer_scan(request: PointerScanRequest) -> Result<PointerScanResult, String> {
    Ok(devtools::pointer_scan_run(&request))
}

fn struct_inspect(preset: Preset) -> Result<StructInspectResult, String> {
    let screen = engine::screen_size();
    Ok(devtools::struct_inspect(&preset, screen))
}

fn memory_peek(
    process_name: String,
    address_hex: String,
    length: usize,
) -> Result<MemoryPeekResult, String> {
    Ok(devtools::memory_peek(&process_name, &address_hex, length))
}

/* ------------------------------------------------------------------ */
/*  Exports + reset                                                    */
/* ------------------------------------------------------------------ */

fn export_preset(state: &AppState, preset_id: String) -> Result<ExportResult, String> {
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

fn export_session(state: &AppState, session_id: String) -> Result<ExportResult, String> {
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
fn reset_demo_data(state: &AppState) -> Result<Bootstrap, String> {
    if let Ok(tx) = channel(state) {
        let (stop_tx, stop_rx) = mpsc::sync_channel::<RunResult>(1);
        if tx.send(Command::Stop { reply: stop_tx }).is_ok() {
            let _ = stop_rx.recv();
        }
        let (detach_tx, detach_rx) = mpsc::sync_channel::<AttachResult>(1);
        if tx.send(Command::Detach { reply: detach_tx }).is_ok() {
            let _ = detach_rx.recv();
        }
    }
    state.scans.lock().expect("scans lock").clear();
    {
        let conn = state.ctx.db.lock().expect("db lock");
        db::reset_to_seed(&conn, seed::load())?;
    }
    build_bootstrap(state)
}


/* ------------------------------------------------------------------ */
/*  Aplicar (field-map pipeline)                                       */
/* ------------------------------------------------------------------ */

fn apply_step(steps: &mut Vec<ApplyStep>, step: &str, detail: impl Into<String>, ok: bool) {
    steps.push(ApplyStep {
        step: step.to_string(),
        detail: detail.into(),
        ok,
    });
}

/// Resultado vermelho com a linha de progresso e os passos já feitos.
fn apply_red(
    game_id: &str,
    message: String,
    source: Option<String>,
    engine: Option<String>,
    module_hash: Option<String>,
    preset_id: Option<String>,
    steps: Vec<ApplyStep>,
) -> ApplyResult {
    ApplyResult {
        game_id: game_id.to_string(),
        state: "red".into(),
        message,
        source,
        engine,
        module_hash,
        preset_id,
        running: false,
        steps,
    }
}

/// Estado de uma linha da tela Aplicar (sem rede, sem dumper).
fn overview_row(
    entry: &CatalogEntry,
    cache: &DumpCache,
    tools: &std::path::Path,
    has_manifest: bool,
) -> (String, String) {
    if entry.simulated {
        return ("red".into(), "alvo simulado — use o Radar".into());
    }
    let process = match find_process(&entry.process) {
        Ok(process) => process,
        Err(_) => {
            return (
                "red".into(),
                format!("processo '{}' não está em execução", entry.process),
            )
        }
    };
    let reader = match ProcessReader::attach(process.pid) {
        Ok(reader) => reader,
        Err(error) => return ("red".into(), format!("não foi possível abrir o processo: {}", error.message)),
    };
    let module = match reader.module(&entry.module) {
        Ok(module) => module,
        Err(_) => {
            return (
                "red".into(),
                format!("módulo '{}' não está carregado", entry.module),
            )
        }
    };
    if module.path.trim().is_empty() {
        return ("red".into(), "módulo sem caminho em disco".into());
    }
    let module_path = std::path::Path::new(&module.path);
    let hash = match aim_engine::fieldmap::sha256_file(module_path) {
        Ok(hash) => hash,
        Err(error) => return ("red".into(), error),
    };
    let mtime = std::fs::metadata(module_path).ok().and_then(|meta| meta.modified().ok());
    match cache.lookup(&hash, mtime) {
        CacheState::Valid(found) => (
            "green".into(),
            format!(
                "pronto — dump em cache ({})",
                found.source.as_deref().unwrap_or("cache")
            ),
        ),
        CacheState::Stale(_) => ("yellow".into(), "dump antigo — será refeito ao aplicar".into()),
        CacheState::Invalid(_) => ("yellow".into(), "dump inválido — será refeito ao aplicar".into()),
        CacheState::Missing => {
            if has_manifest {
                ("yellow".into(), "sem dump — consulta o manifesto ao aplicar".into())
            } else {
                let detection = detect_engine(&entry.process, &module.name, module_path);
                let tool = aim_engine::fieldmap::dumper_tool_name(&detection.engine)
                    .map(|name| tools.join(name));
                match tool {
                    Some(tool) if tool.is_file() => (
                        "yellow".into(),
                        format!("sem dump — o dumper '{}' será executado ao aplicar", detection.engine),
                    ),
                    _ => (
                        "red".into(),
                        format!(
                            "sem dump, sem dumper em '{}' e sem manifesto configurado",
                            tools.display()
                        ),
                    ),
                }
            }
        }
    }
}

fn apply_overview(state: &AppState) -> Result<ApplyOverview, String> {
    let (catalog, settings) = {
        let conn = state.ctx.db.lock().expect("db lock");
        (db::catalog_all(&conn)?, db::settings_get(&conn)?)
    };
    let manifest_url = fields::manifest_url(&settings.manifest_url);
    let cache = DumpCache::new(fields::dumps_dir(state.ctx.data_dir.as_path()));
    let tools = fields::tools_dir();
    let has_manifest = !manifest_url.is_empty();
    let mut games = Vec::with_capacity(catalog.len());
    for entry in &catalog {
        let (state_name, detail) = overview_row(entry, &cache, &tools, has_manifest);
        games.push(ApplyRow {
            game_id: entry.id.clone(),
            title: entry.title.clone(),
            process: entry.process.clone(),
            state: state_name,
            detail,
        });
    }
    Ok(ApplyOverview {
        manifest_url,
        tuning: settings.aim_tuning.clone(),
        hz: settings.default_hz,
        hotkeys: ApplyHotkeys {
            toggle: settings.hotkeys.toggle.clone(),
            hold_aim: settings.hotkeys.hold_aim.clone(),
            panic: settings.hotkeys.panic.clone(),
        },
        games,
    })
}

/// Aplicar: detectar -> manifesto -> dumper se preciso -> validar -> motor rodando.
fn apply_game(state: &AppState, game_id: String) -> Result<ApplyResult, String> {
    let (entry, settings) = {
        let conn = state.ctx.db.lock().expect("db lock");
        (db::catalog_get(&conn, &game_id)?, db::settings_get(&conn)?)
    };
    let Some(catalog) = entry else {
        return Err(format!("jogo '{game_id}' não está no catálogo"));
    };
    let mut steps: Vec<ApplyStep> = Vec::new();
    if catalog.simulated {
        return Ok(apply_red(
            &game_id,
            "alvo simulado — não há módulo em disco; use o Radar".into(),
            None,
            None,
            None,
            None,
            steps,
        ));
    }

    // 1. Detectar: processo, módulo e hash do módulo.
    let process = match find_process(&catalog.process) {
        Ok(process) => process,
        Err(_) => {
            return Ok(apply_red(
                &game_id,
                format!("processo '{}' não está em execução", catalog.process),
                None,
                None,
                None,
                None,
                steps,
            ))
        }
    };
    let reader = match ProcessReader::attach(process.pid) {
        Ok(reader) => reader,
        Err(error) => {
            apply_step(&mut steps, "detectar", &error.message, false);
            return Ok(apply_red(&game_id, error.message, None, None, None, None, steps));
        }
    };
    let module = match reader.module(&catalog.module) {
        Ok(module) => module,
        Err(_) => {
            let message = format!("módulo '{}' não está carregado em '{}'", catalog.module, catalog.process);
            apply_step(&mut steps, "detectar", &message, false);
            return Ok(apply_red(&game_id, message, None, None, None, None, steps));
        }
    };
    if module.path.trim().is_empty() {
        let message = format!("módulo '{}' sem caminho em disco", module.name);
        apply_step(&mut steps, "detectar", &message, false);
        return Ok(apply_red(&game_id, message, None, None, None, None, steps));
    }
    let module_path = std::path::PathBuf::from(&module.path);
    let module_mtime = std::fs::metadata(&module_path).ok().and_then(|meta| meta.modified().ok());
    let hash = match aim_engine::fieldmap::sha256_file(&module_path) {
        Ok(hash) => hash,
        Err(error) => {
            apply_step(&mut steps, "detectar", &error, false);
            return Ok(apply_red(&game_id, error, None, None, None, None, steps));
        }
    };
    apply_step(
        &mut steps,
        "detectar",
        format!("processo {} · módulo {} · hash {}…", catalog.process, module.name, &hash[..12]),
        true,
    );

    let cache = DumpCache::new(fields::dumps_dir(state.ctx.data_dir.as_path()));
    let mut engine_name: Option<String> = None;
    let mut resolved: Option<(ManifestEntry, &'static str)> = None;

    // 2. Cache: hash igual + dump não mais velho que o módulo = zero trabalho.
    match cache.lookup(&hash, module_mtime) {
        CacheState::Valid(found) => {
            apply_step(&mut steps, "cache", "dump em cache confere com o hash do módulo", true);
            engine_name = Some(found.engine.clone());
            resolved = Some((*found, "cache"));
        }
        CacheState::Stale(reason) => apply_step(&mut steps, "cache", format!("{reason} — descartado"), false),
        CacheState::Invalid(reason) => apply_step(&mut steps, "cache", format!("{reason} — descartado"), false),
        CacheState::Missing => apply_step(&mut steps, "cache", "sem dump para este hash de módulo", false),
    }

    // 3. Manifesto remoto (só quando não há cache válido).
    let manifest_url = fields::manifest_url(&settings.manifest_url);
    let mut manifest: Option<Manifest> = None;
    if resolved.is_none() {
        if manifest_url.is_empty() {
            apply_step(&mut steps, "manifesto", "URL de manifesto vazia — modo offline", false);
        } else {
            match fields::http_get(&manifest_url, fields::MAX_MANIFEST_BYTES)
                .and_then(|bytes| String::from_utf8(bytes).map_err(|error| format!("manifesto não é UTF-8: {error}")))
                .and_then(|text| Manifest::parse(&text))
            {
                Ok(document) => {
                    if let Some(found) = document.find(&hash).cloned() {
                        let mut stored = found.clone();
                        stored.source = Some("manifest".into());
                        stored.created_at = Some(iso_now());
                        match cache.write(&stored) {
                            Ok(path) => apply_step(
                                &mut steps,
                                "manifesto",
                                format!("entrada encontrada para o hash; cache gravado em {}", path.display()),
                                true,
                            ),
                            Err(error) => apply_step(&mut steps, "manifesto", format!("entrada encontrada; {error}"), false),
                        }
                        engine_name = Some(found.engine.clone());
                        resolved = Some((found, "manifest"));
                    } else {
                        apply_step(&mut steps, "manifesto", "hash do módulo sem entrada no manifesto", false);
                    }
                    manifest = Some(document);
                }
                Err(error) => apply_step(&mut steps, "manifesto", format!("indisponível: {error}"), false),
            }
        }
    }

    // 4. Dumper: detecção por engine, executa do tools/ ou baixa do manifesto.
    if resolved.is_none() {
        let detection = detect_engine(&catalog.process, &module.name, &module_path);
        engine_name = Some(detection.engine.clone());
        apply_step(
            &mut steps,
            "engine",
            format!("{} ({})", detection.engine, detection.reason),
            detection.engine != "unknown",
        );
        let tools = fields::tools_dir();
        let spec = manifest
            .as_ref()
            .and_then(|document| document.dumpers.get(&detection.engine).cloned());
        let mut notes: Vec<String> = Vec::new();
        let tool = match fields::ensure_dumper(&tools, &detection.engine, spec.as_ref(), &mut notes) {
            Ok(tool) => {
                for note in notes.drain(..) {
                    apply_step(&mut steps, "dumper", &note, false);
                }
                apply_step(&mut steps, "dumper", format!("usando {}", tool.display()), true);
                tool
            }
            Err(error) => {
                apply_step(&mut steps, "dumper", &error, false);
                return Ok(apply_red(
                    &game_id,
                    error,
                    None,
                    engine_name,
                    Some(hash),
                    None,
                    steps,
                ));
            }
        };
        let out_path = cache.dir().join(format!(".out-{hash}.json"));
        let log_path = cache.dir().join(format!(".dumper-{hash}.log"));
        let spec_args: Vec<String> = spec.as_ref().map(|spec| spec.args.clone()).unwrap_or_default();
        match fields::run_dumper_to_entry(&tool, &spec_args, &module_path, &out_path, &log_path, &tools) {
            Ok(mut dumped) => {
                let _ = std::fs::remove_file(&out_path);
                let reported = dumped.module_hash.trim().to_ascii_lowercase();
                if !reported.is_empty() && reported != hash {
                    let message = format!(
                        "dumper devolveu hash '{}' em vez de '{hash}' — dump descartado",
                        dumped.module_hash
                    );
                    apply_step(&mut steps, "dumper", &message, false);
                    return Ok(apply_red(&game_id, message, None, engine_name, Some(hash), None, steps));
                }
                dumped.module_hash = hash.clone();
                dumped.source = Some("dumper".into());
                dumped.created_at = Some(iso_now());
                if dumped.engine.trim().is_empty() {
                    dumped.engine = detection.engine.clone();
                }
                match cache.write(&dumped) {
                    Ok(path) => apply_step(
                        &mut steps,
                        "dumper",
                        format!("dump gravado em {}", path.display()),
                        true,
                    ),
                    Err(error) => apply_step(&mut steps, "dumper", format!("dump gerado, mas {error}"), false),
                }
                resolved = Some((dumped, "dump"));
            }
            Err(error) => {
                apply_step(&mut steps, "dumper", &error, false);
                return Ok(apply_red(&game_id, error, None, engine_name, Some(hash), None, steps));
            }
        }
    }

    let Some((field_map, source)) = resolved else {
        let message = "sem mapa de campos: cache, manifesto e dumper não resolveram".to_string();
        return Ok(apply_red(&game_id, message, None, engine_name, Some(hash), None, steps));
    };

    // 5. Preset por nome de classe e campo (zero offset no código).
    let tuning: AimTuning = settings.aim_tuning.clone();
    let hotkeys = HotkeyConfig {
        toggle: settings.hotkeys.toggle.clone(),
        panic: settings.hotkeys.panic.clone(),
        cycle_bone: settings.hotkeys.cycle_bone.clone(),
    };
    let now = iso_now();
    let preset = match build_preset(
        &field_map,
        &PresetInputs {
            game_id: &game_id,
            game_title: &catalog.title,
            process: &catalog.process,
            module: &catalog.module,
            tuning: &tuning,
            hz: settings.default_hz,
            now: &now,
            hotkeys: &hotkeys,
        },
    ) {
        Ok(preset) => preset,
        Err(error) => {
            apply_step(&mut steps, "campos", &error, false);
            return Ok(apply_red(&game_id, error, Some(source.into()), engine_name, Some(hash), None, steps));
        }
    };
    apply_step(
        &mut steps,
        "campos",
        format!(
            "{} campos por nome -> preset {} ({} assinaturas, layout stride {})",
            field_map.fields.len(),
            preset.id,
            preset.sigset.len(),
            preset.layout.stride
        ),
        true,
    );

    // 6. Validação: ponteiros, vtable (quando o mapa declara), contagem e caixas.
    let bindings = match bind_preset_module(&reader, module.base, module.size, &preset) {
        Ok(bindings) => bindings,
        Err(error) => {
            apply_step(&mut steps, "validar", &error.message, false);
            return Ok(apply_red(
                &game_id,
                format!("hop falhou: {}", error.message),
                Some(source.into()),
                engine_name,
                Some(hash),
                Some(preset.id.clone()),
                steps,
            ));
        }
    };
    let validation = validate_target(&reader, &preset, &bindings, engine::screen_size());
    for check in &validation.checks {
        apply_step(&mut steps, &check.name, &check.detail, check.ok);
    }
    if !validation.ok {
        let message = validation
            .error
            .unwrap_or_else(|| "validação da cadeia falhou".to_string());
        return Ok(apply_red(
            &game_id,
            message,
            Some(source.into()),
            engine_name,
            Some(hash),
            Some(preset.id.clone()),
            steps,
        ));
    }
    if let Some(offset) = field_map.field_opt("Entity", "vtable") {
        let offset = offset as i32;
        match validate_vtable(&reader, bindings.entity_list, offset) {
            Ok(pointer) => apply_step(&mut steps, "Entity.vtable", format!("vtable 0x{pointer:X} em seção executável"), true),
            Err(error) => {
                apply_step(&mut steps, "Entity.vtable", &error, false);
                return Ok(apply_red(
                    &game_id,
                    error,
                    Some(source.into()),
                    engine_name,
                    Some(hash),
                    Some(preset.id.clone()),
                    steps,
                ));
            }
        }
    } else {
        apply_step(&mut steps, "Entity.vtable", "mapa não declara vtable", true);
    }

    // 7. Persistir o preset derivado e iniciar o motor.
    {
        let conn = state.ctx.db.lock().expect("db lock");
        if let Err(error) = db::preset_save(&conn, &preset) {
            apply_step(&mut steps, "preset", &error, false);
            return Ok(apply_red(&game_id, error, Some(source.into()), engine_name, Some(hash), Some(preset.id.clone()), steps));
        }
    }
    let attach = attach_game(state, game_id.clone())?;
    if !attach.ok {
        let message = attach
            .status
            .message
            .clone()
            .unwrap_or_else(|| "falha ao anexar ao jogo".to_string());
        apply_step(&mut steps, "anexar", &message, false);
        return Ok(apply_red(&game_id, message, Some(source.into()), engine_name, Some(hash), Some(preset.id.clone()), steps));
    }
    let run = engine_start(state, preset.id.clone())?;
    if !run.ok {
        let message = run
            .error
            .clone()
            .unwrap_or_else(|| "o motor não iniciou a mira".to_string());
        apply_step(&mut steps, "motor", &message, false);
        return Ok(apply_red(&game_id, message, Some(source.into()), engine_name, Some(hash), Some(preset.id.clone()), steps));
    }
    apply_step(
        &mut steps,
        "motor",
        format!("rodando — sink {}", engine::sink_name(preset.output.sink)),
        true,
    );
    if let Some(engine_family) = engine_name.as_deref() {
        if let Ok(tx) = channel(state) {
            let _ = tx.send(Command::SetEngine { engine: engine_family.to_string() });
        }
    }
    Ok(ApplyResult {
        game_id: game_id.clone(),
        state: "green".into(),
        message: format!(
            "mirando — {} · fonte {} · hash {}…",
            preset.name,
            source,
            &hash[..12]
        ),
        source: Some(source.into()),
        engine: engine_name,
        module_hash: Some(hash),
        preset_id: Some(preset.id),
        running: true,
        steps,
    })
}
/* ------------------------------------------------------------------ */
/*  Dispatch                                                           */
/* ------------------------------------------------------------------ */

/// Executes one RPC method. Blocking is fine: the stdio loop runs each request
/// on its own worker thread.
pub fn dispatch(state: &AppState, method: &str, params: &Value) -> Result<Value, String> {
    let empty = Value::Object(Default::default());
    let params = if params.is_null() { &empty } else { params };
    match method {
        "bootstrap" => to_value(bootstrap(state)?),
        "app_info" => to_value(app_info(state)),
        "catalog_list" => to_value(catalog_list(state)?),
        "catalog_add_game" => to_value(catalog_add_game(state, param::<AddGameRequest>(params, "request")?)?),
        "preset_list" => to_value(preset_list(state)?),
        "preset_save" => to_value(preset_save(state, param::<Preset>(params, "preset")?)?),
        "preset_import" => to_value(preset_import(state, param::<Preset>(params, "preset")?)?),
        "preset_duplicate" => to_value(preset_duplicate(state, param::<String>(params, "id")?)?),
        "preset_delete" => to_value(preset_delete(state, param::<String>(params, "id")?)?),
        "preset_verify" => to_value(preset_verify(param::<Preset>(params, "preset")?)?),
        "process_list" => to_value(process_list()),
        "module_list" => to_value(module_list(
            param::<u32>(params, "pid")?,
            param::<String>(params, "processName")?,
        )?),
        "signature_test" => to_value(signature_test(param::<SignatureTestRequest>(params, "request")?)?),
        "value_scan_start" => to_value(value_scan_start(
            state,
            param::<ScanStartRequest>(params, "request")?,
        )?),
        "value_scan_next" => to_value(value_scan_next(
            state,
            param::<ScanNextRequest>(params, "request")?,
        )?),
        "value_scan_rows" => to_value(value_scan_rows(
            state,
            param::<String>(params, "handleId")?,
            param::<usize>(params, "offset")?,
            param::<usize>(params, "limit")?,
        )?),
        "value_scan_close" => to_value(value_scan_close(state, param::<String>(params, "handleId")?)),
        "pointer_scan" => to_value(pointer_scan(param::<PointerScanRequest>(params, "request")?)?),
        "struct_inspect" => to_value(struct_inspect(param::<Preset>(params, "preset")?)?),
        "memory_peek" => to_value(memory_peek(
            param::<String>(params, "processName")?,
            param::<String>(params, "addressHex")?,
            param::<usize>(params, "length")?,
        )?),
        "attach_game" => to_value(attach_game(state, param::<String>(params, "gameId")?)?),
        "detach_game" => to_value(detach_game(state)?),
        "engine_start" => to_value(engine_start(state, param::<String>(params, "presetId")?)?),
        "apply_overview" => to_value(apply_overview(state)?),
        "apply_game" => to_value(apply_game(state, param::<String>(params, "gameId")?)?),
        "engine_stop" => to_value(engine_stop(state)?),
        "engine_status" => to_value(engine_status(state)),
        "engine_telemetry" => to_value(engine_telemetry(state)),
        "app_focus" => to_value(app_focus(state, param::<bool>(params, "focused")?)),
        "session_list" => to_value(session_list(state)?),
        "session_get" => to_value(session_get(state, param::<String>(params, "id")?)?),
        "settings_get" => to_value(settings_get(state)?),
        "settings_set" => to_value(settings_set(state, param::<Settings>(params, "settings")?)?),
        "export_preset" => to_value(export_preset(state, param::<String>(params, "presetId")?)?),
        "export_session" => to_value(export_session(state, param::<String>(params, "sessionId")?)?),
        "reset_demo_data" => to_value(reset_demo_data(state)?),
        other => Err(format!("unknown core method '{other}'")),
    }
}
