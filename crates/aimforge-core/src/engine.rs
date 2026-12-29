//! The engine: one worker thread owns every mutable handle (process reader,
//! virtual sandbox, bindings, aim runtime, input sink) and answers commands
//! over an `mpsc` channel. Commands that finish quickly reply through a
//! `SyncSender`; running ticks are driven by `recv_timeout` so a stop/panic
//! command is handled within one tick interval.
//!
//! All shared state exposed to the RPC layer (`status`, `telemetry`, `db`) is
//! mirrored in `Ctx`, which is `Clone` (Arcs + the event sink).

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aim_engine::{
    bind_preset_module, clamp_tick_delta, create_sink, find_process, inspect_preset_module,
    AimRuntime, ClassifiedEntity, entity_source_for, EntitySourceCtx, InputSink, MemoryReader,
    Preset,
    PresetInspection, ProcessReader, Provider, ResolvedBindings, SinkKind, VirtualProcess,
    SANDBOX_MODULE_BASE, SANDBOX_MODULE_SIZE, SANDBOX_PROCESS,
};
use rusqlite::Connection;
use serde::Serialize;

use crate::db;
use crate::model::*;
use crate::time::{iso_now, now_ms, uid};

/// Event sink: receives every push notification (`engine://telemetry`,
/// `engine://status`, `engine://log`, `hotkey://action`). The core wires it to
/// a JSON line on stdout; tests wire it to a `Vec`.
pub type EventSink = Arc<dyn Fn(&str, serde_json::Value) + Send + Sync>;

pub fn emit_event<T: Serialize>(events: &EventSink, name: &str, payload: &T) {
    match serde_json::to_value(payload) {
        Ok(value) => events(name, value),
        Err(error) => eprintln!("[aimforge] event '{name}' could not be encoded: {error}"),
    }
}

/// Telemetry is emitted at most this often (30 Hz) regardless of the tick rate.
const TELEMETRY_EMIT_INTERVAL: Duration = Duration::from_millis(33);
/// Entity snapshot cadence: ~30 Hz.
const SNAPSHOT_EMIT_INTERVAL: Duration = Duration::from_millis(33);
/// Session row counters are flushed to SQLite this often while running.
const SESSION_PERSIST_INTERVAL: Duration = Duration::from_millis(500);
/// Log flood guards.
const TARGET_LOG_MIN_INTERVAL_MS: f64 = 2_000.0;
const FRAME_LOG_MIN_INTERVAL_MS: f64 = 1_000.0;
/// Consecutive ticks where every entity read failed before declaring the
/// target lost.
const LOST_TARGET_TICKS: u32 = 120;

/* ------------------------------------------------------------------ */
/*  Shared context                                                     */
/* ------------------------------------------------------------------ */

#[derive(Clone)]
pub struct Ctx {
    pub events: EventSink,
    pub db: Arc<Mutex<Connection>>,
    pub status: Arc<Mutex<EngineStatus>>,
    pub telemetry: Arc<Mutex<EngineTelemetry>>,
    pub data_dir: Arc<PathBuf>,
    pub db_path: Arc<PathBuf>,
    pub exports_dir: Arc<PathBuf>,
    pub shutdown: Arc<std::sync::atomic::AtomicBool>,
    /// True while the AIMFORGE window itself is focused. Global hotkeys are
    /// suppressed (and hold-to-aim released) in that state, so typing or
    /// clicking inside the app never fires an action.
    pub app_focus: Arc<AtomicBool>,
}

impl Ctx {
    pub fn app_info(&self) -> AppInfo {
        AppInfo {
            name: "AIMFORGE".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            runtime_version: std::env::var("AIMFORGE_RUNTIME_VERSION").unwrap_or_else(|_| "unknown".into()),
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
    }

    /// Persists a session log line and broadcasts it. A failed insert is
    /// reported on stderr and still returned (non-zero id) so the run keeps
    /// going; disk failures must not kill an active session.
    pub fn push_log(
        &self,
        session_id: &str,
        kind: &str,
        level: &str,
        message: &str,
        detail: Option<&str>,
    ) -> LogEntry {
        let entry = {
            let conn = self.db.lock().expect("db lock");
            match db::session_log_push(&conn, session_id, kind, level, message, detail) {
                Ok(entry) => entry,
                Err(error) => {
                    eprintln!("[aimforge] session log not persisted: {error}");
                    LogEntry {
                        id: 0,
                        session_id: session_id.to_string(),
                        ts: iso_now(),
                        kind: kind.to_string(),
                        level: level.to_string(),
                        message: message.to_string(),
                        detail: detail.map(str::to_string),
                    }
                }
            }
        };
        let payload = LogLineEvent {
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
}

/* ------------------------------------------------------------------ */
/*  Target memory                                                      */
/* ------------------------------------------------------------------ */

/// Whatever the app reads from: the simulated range or a real process.
pub enum TargetReader {
    Sandbox(Box<VirtualProcess>),
    Real(ProcessReader),
}

impl TargetReader {
    pub fn open(process: &str) -> Result<Self, String> {
        if process.eq_ignore_ascii_case(SANDBOX_PROCESS) {
            return Ok(TargetReader::Sandbox(Box::new(VirtualProcess::new())));
        }
        let entry = find_process(process).map_err(|error| error.message)?;
        let reader = ProcessReader::attach(entry.pid).map_err(|error| error.message)?;
        Ok(TargetReader::Real(reader))
    }

    pub fn memory(&self) -> &dyn MemoryReader {
        match self {
            TargetReader::Sandbox(process) => process.as_ref() as &dyn MemoryReader,
            TargetReader::Real(reader) => reader as &dyn MemoryReader,
        }
    }
}

/// Module name, base and mapped size of an opened target. The image itself is
/// never copied: scans parse the PE header and walk its executable sections in
/// 8 MiB chunks through the target reader.
pub struct TargetModule {
    pub name: String,
    pub base: u64,
    pub size: u64,
}

/// Opens `process` and resolves `module` (its base and mapped size). The
/// sandbox's module name must match `range9.exe`.
pub fn open_target(process: &str, module: &str) -> Result<(TargetReader, TargetModule), String> {
    if process.eq_ignore_ascii_case(SANDBOX_PROCESS) {
        let reader = TargetReader::open(process)?;
        if !module.eq_ignore_ascii_case(SANDBOX_PROCESS) {
            return Err(format!(
                "module '{module}' not found in process '{process}' (the sandbox only maps '{SANDBOX_PROCESS}')"
            ));
        }
        let info = TargetModule {
            name: SANDBOX_PROCESS.to_string(),
            base: SANDBOX_MODULE_BASE,
            size: SANDBOX_MODULE_SIZE,
        };
        return Ok((reader, info));
    }
    let reader = TargetReader::open(process)?;
    let TargetReader::Real(real) = &reader else {
        unreachable!("non-sandbox process must open as real");
    };
    let module_info = real.module(module).map_err(|error| error.message)?;
    let info = TargetModule {
        name: module_info.name.clone(),
        base: module_info.base,
        size: module_info.size,
    };
    Ok((reader, info))
}

/* ------------------------------------------------------------------ */
/*  Verification                                                       */
/* ------------------------------------------------------------------ */

fn empty_report(preset: &Preset) -> VerifyReport {
    VerifyReport {
        ok: false,
        took_ms: 0.0,
        skipped_memory: false,
        note: None,
        process: ProcessStatus {
            found: false,
            pid: None,
            name: preset.process.clone(),
            simulated: false,
        },
        module: ModuleStatus {
            found: false,
            name: preset.module.clone(),
            base_hex: None,
            size: None,
        },
        signatures: Vec::new(),
        chains: Vec::new(),
        first_fault: None,
        warnings: Vec::new(),
    }
}

fn apply_inspection(report: &mut VerifyReport, inspection: &PresetInspection) {
    report.signatures = inspection.signatures.iter().map(db::signature_status).collect();
    report.chains = inspection.chains.iter().map(db::chain_status).collect();
    report.warnings = inspection.warnings.clone();
    report.ok = report.signatures.iter().all(|sig| sig.ok) && report.chains.iter().all(|chain| chain.ok);
    if report.first_fault.is_none() {
        report.first_fault = inspection.first_fault.clone().or_else(|| {
            report
                .signatures
                .iter()
                .find_map(|sig| sig.error.clone())
                .or_else(|| report.chains.iter().find_map(|chain| chain.error.clone()))
        });
    }
}

/// Verifies a preset from scratch: opens the process (or the sandbox), reads
/// the module image and inspects every signature and chain. Never has side
/// effects on a running session.
pub fn verify_preset(preset: &Preset) -> VerifyReport {
    let started = Instant::now();
    let mut report = empty_report(preset);
    if preset.provider == Provider::Cv {
        report.ok = true;
        report.skipped_memory = true;
        report.note = Some(
            "CV provider â€” memory verification skipped by design. The ONNX detector drives this preset."
                .into(),
        );
        report.took_ms = started.elapsed().as_secs_f64() * 1000.0;
        return report;
    }
    if preset.process.eq_ignore_ascii_case(SANDBOX_PROCESS) {
        report.process = ProcessStatus {
            found: true,
            pid: None,
            name: preset.process.clone(),
            simulated: true,
        };
        if !preset.module.eq_ignore_ascii_case(SANDBOX_PROCESS) {
            report.first_fault = Some(format!(
                "module '{}' not found in the simulated range (only '{SANDBOX_PROCESS}' is mapped)",
                preset.module
            ));
            report.took_ms = started.elapsed().as_secs_f64() * 1000.0;
            return report;
        }
        report.module = ModuleStatus {
            found: true,
            name: SANDBOX_PROCESS.to_string(),
            base_hex: Some(hex(SANDBOX_MODULE_BASE)),
            size: Some(SANDBOX_MODULE_SIZE),
        };
        let sandbox = VirtualProcess::new();
        let inspection = inspect_preset_module(&sandbox, SANDBOX_MODULE_BASE, SANDBOX_MODULE_SIZE, preset);
        apply_inspection(&mut report, &inspection);
        report.took_ms = started.elapsed().as_secs_f64() * 1000.0;
        return report;
    }
    let entry = match find_process(&preset.process) {
        Ok(entry) => entry,
        Err(_) => {
            report.first_fault = Some(format!("process '{}' is not running", preset.process));
            report.took_ms = started.elapsed().as_secs_f64() * 1000.0;
            return report;
        }
    };
    report.process = ProcessStatus {
        found: true,
        pid: Some(entry.pid),
        name: entry.name.clone(),
        simulated: false,
    };
    let reader = match ProcessReader::attach(entry.pid) {
        Ok(reader) => reader,
        Err(error) => {
            report.first_fault = Some(error.message);
            report.took_ms = started.elapsed().as_secs_f64() * 1000.0;
            return report;
        }
    };
    let module_info = match reader.module(&preset.module) {
        Ok(info) => info,
        Err(error) => {
            report.first_fault = Some(error.message);
            report.took_ms = started.elapsed().as_secs_f64() * 1000.0;
            return report;
        }
    };
    report.module = ModuleStatus {
        found: true,
        name: module_info.name.clone(),
        base_hex: Some(hex(module_info.base)),
        size: Some(module_info.size),
    };
    let inspection = inspect_preset_module(&reader, module_info.base, module_info.size, preset);
    apply_inspection(&mut report, &inspection);
    report.took_ms = started.elapsed().as_secs_f64() * 1000.0;
    report
}

/* ------------------------------------------------------------------ */
/*  Attached target + run state (worker-thread owned)                  */
/* ------------------------------------------------------------------ */

pub struct Attached {
    pub preset_id: String,
    pub simulated: bool,
    pub pid: Option<u32>,
    /// Engine family of the attached game (`EntitySource` selection).
    pub engine: String,
    /// `None` for CV presets: they never read memory.
    pub reader: Option<TargetReader>,
    pub bindings: Option<ResolvedBindings>,
}

struct Run {
    preset: Preset,
    runtime: AimRuntime,
    sink: Box<dyn InputSink>,
    /// Focal length in pixels for the angle sink (`(H/2)/tan(fovY/2)`);
    /// `0.0` when the sink is not `Angle`.
    angle_focal: f32,
    session: SessionSummary,
    started: Instant,
    next_tick: Instant,
    interval: Duration,
    budget_ms: f64,
    last_mono_ms: f64,
    tick: i64,
    target_index: Option<u32>,
    paused: bool,
    crosshair: (f32, f32),
    screen: (u32, u32),
    sent_packets: i64,
    locks: i64,
    dropped: i64,
    read_errors: i64,
    sink_errors: i64,
    sample: VecDeque<f64>,
    avg_ms: f64,
    p95_ms: f64,
    hz_window_start: Instant,
    hz_ticks: u32,
    tick_hz: f64,
    last_emit: Instant,
    last_persist: Instant,
    last_target_log_ms: f64,
    last_frame_log_ms: f64,
    empty_read_ticks: u32,
    last_targets: Vec<TargetView>,
    last_dx: f32,
    last_dy: f32,
    /// When true, movement is only sent while `hold_active` is set by the
    /// global hold-to-aim binding.
    hold_aim_required: bool,
    hold_active: bool,
    /// Engine family of the attached game (`EntitySource` selection).
    engine: String,
    /// Monotonic sequence number of the last emitted entity snapshot.
    snapshot_seq: u64,
    /// Cadence gate for the ~30 Hz entity snapshot.
    last_snapshot: Instant,
    /// Entities of the last snapshot (kept for frozen snapshots).
    last_entities: Vec<ClassifiedEntity>,
}

impl Run {
    fn uptime_ms(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.0
    }

    fn summary(&self, status: &str, ended_at: Option<String>) -> SessionSummary {
        SessionSummary {
            status: status.to_string(),
            ended_at,
            duration_ms: self.uptime_ms() as i64,
            ticks: self.tick,
            target_locks: self.locks,
            dropped_frames: self.dropped,
            read_errors: self.read_errors,
            avg_tick_ms: round4(self.avg_ms),
            p95_tick_ms: round4(self.p95_ms),
            ..self.session.clone()
        }
    }

    fn telemetry(&self) -> EngineTelemetry {
        let targets = self.last_targets.clone();
        EngineTelemetry {
            ts: now_ms(),
            session_id: Some(self.session.id.clone()),
            preset_id: Some(self.preset.id.clone()),
            game_id: Some(self.preset.game_id.clone()),
            running: true,
            status: "connected".into(),
            tick: self.tick,
            tick_hz: self.tick_hz,
            tick_ms: round4(self.avg_ms),
            p95_tick_ms: round4(self.p95_ms),
            fps: self.tick_hz,
            uptime_ms: self.uptime_ms(),
            targets,
            target_index: self.target_index,
            move_dx: self.last_dx,
            move_dy: self.last_dy,
            crosshair: Crosshair {
                x: self.crosshair.0,
                y: self.crosshair.1,
            },
            dropped_frames: self.dropped,
            read_errors: self.read_errors,
            signatures_ok: self.session.signatures_ok,
            signatures_total: self.session.signatures_total,
            sent_packets: self.sent_packets,
            sample: self.sample.iter().map(|value| *value as f32).collect(),
        }
    }
}

fn round4(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

/* ------------------------------------------------------------------ */
/*  Commands                                                           */
/* ------------------------------------------------------------------ */

pub enum Command {
    Attach { game_id: String, reply: SyncSender<AttachResult> },
    Detach { reply: SyncSender<AttachResult> },
    Start { preset_id: String, reply: SyncSender<RunResult> },
    Stop { reply: SyncSender<RunResult> },
    Hotkey { action: String },
    /// Edge transition of the global hold-to-aim key (`active` = held down).
    HoldAim { active: bool },
    /// Selects the engine family of the attached game (entity source).
    SetEngine { engine: String },
    /// The watcher saw the attached game's window disappear: close the run.
    CloseGame { reply: std::sync::mpsc::SyncSender<RunResult> },
}

/// Spawns the engine worker and returns the command channel plus its join
/// handle so shutdown can wait for the final session flush.
pub fn spawn_worker(ctx: Ctx) -> (Sender<Command>, std::thread::JoinHandle<()>) {
    let (tx, rx) = mpsc::channel::<Command>();
    let handle = std::thread::Builder::new()
        .name("aimforge-engine".into())
        .spawn(move || worker(ctx, rx))
        .expect("spawn aimforge engine worker");
    (tx, handle)
}

fn worker(ctx: Ctx, rx: Receiver<Command>) {
    let mut attached: Option<Attached> = None;
    let mut run: Option<Run> = None;

    loop {
        let wait = match run.as_ref() {
            Some(active) => Some(active.next_tick.saturating_duration_since(Instant::now())),
            None => None,
        };
        let command = match wait {
            Some(timeout) => match rx.recv_timeout(timeout.max(Duration::from_millis(1))) {
                Ok(command) => Some(command),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            },
            None => match rx.recv() {
                Ok(command) => Some(command),
                Err(_) => break,
            },
        };
        match command {
            None => worker_tick(&ctx, &mut attached, &mut run),
            Some(Command::Attach { game_id, reply }) => {
                let result = cmd_attach(&ctx, &mut attached, &mut run, &game_id);
                let _ = reply.send(result);
            }
            Some(Command::Detach { reply }) => {
                let result = cmd_detach(&ctx, &mut attached, &mut run);
                let _ = reply.send(result);
            }
            Some(Command::Start { preset_id, reply }) => {
                let result = cmd_start(&ctx, &mut attached, &mut run, &preset_id);
                let _ = reply.send(result);
            }
            Some(Command::Stop { reply }) => {
                let result = if run.is_some() {
                    stop_run(&ctx, &mut run, "completed", None)
                } else {
                    RunResult {
                        ok: false,
                        status: ctx.status(),
                        session: None,
                        error: Some("No run is active".into()),
                    }
                };
                let _ = reply.send(result);
            }
            Some(Command::SetEngine { engine }) => {
                if let Some(target) = attached.as_mut() {
                    target.engine = engine;
                }
            }
            Some(Command::CloseGame { reply }) => {
                let result = if run.is_some() {
                    stop_run(&ctx, &mut run, "closed", Some("Game process exited"))
                } else {
                    RunResult {
                        ok: false,
                        status: ctx.status(),
                        session: None,
                        error: Some("No run is active".into()),
                    }
                };
                let _ = reply.send(result);
            }
            Some(Command::Hotkey { action }) => {
                cmd_hotkey(&ctx, &mut attached, &mut run, &action);
            }
            Some(Command::HoldAim { active }) => {
                cmd_hold_aim(&ctx, &mut run, active);
            }
        }
    }
    if run.is_some() {
        let _ = stop_run(&ctx, &mut run, "aborted", Some("Engine shut down"));
    }
    ctx.set_status(EngineStatus::idle());
}

/* ---------------------------- attach ------------------------------ */

/// Opens the target with write access when the preset uses the angle sink
/// (it patches yaw/pitch in the local player struct); read-only otherwise.
fn attach_target(pid: u32, preset: &Preset) -> Result<ProcessReader, aim_engine::EngineError> {
    if preset.output.sink == SinkKind::Angle {
        ProcessReader::attach_write(pid)
    } else {
        ProcessReader::attach(pid)
    }
}

fn attach_result(ctx: &Ctx, ok: bool, verify: Option<VerifyReport>) -> AttachResult {
    AttachResult {
        ok,
        status: ctx.status(),
        verify,
    }
}

fn cmd_attach(
    ctx: &Ctx,
    attached: &mut Option<Attached>,
    run: &mut Option<Run>,
    game_id: &str,
) -> AttachResult {
    let entry = {
        let conn = ctx.db.lock().expect("db lock");
        match db::catalog_get(&conn, game_id) {
            Ok(Some(entry)) => entry,
            Ok(None) => {
                let mut status = ctx.status().touched();
                status.kind = "error".into();
                status.message = Some(format!("Unknown game '{game_id}'"));
                ctx.set_status(status);
                return attach_result(ctx, false, None);
            }
            Err(error) => {
                let mut status = ctx.status().touched();
                status.kind = "error".into();
                status.message = Some(error);
                ctx.set_status(status);
                return attach_result(ctx, false, None);
            }
        }
    };

    if run.is_some() {
        let _ = stop_run(ctx, run, "aborted", Some("Detached by user"));
    }
    *attached = None;

    let preset = {
        let conn = ctx.db.lock().expect("db lock");
        let mut presets = db::presets_for_game(&conn, game_id).unwrap_or_default();
        if presets.is_empty() {
            presets = db::presets_all(&conn).unwrap_or_default();
        }
        let mut settings = db::settings_get(&conn).unwrap_or_default();
        settings.active_game_id = Some(game_id.to_string());
        let _ = db::settings_set(&conn, &settings);
        presets.into_iter().next()
    };

    if entry.simulated {
        let Some(preset) = preset else {
            let mut status = ctx.status().touched();
            status.kind = "error".into();
            status.message = Some(format!("No preset exists for game '{game_id}'"));
            ctx.set_status(status);
            return attach_result(ctx, false, None);
        };
        let sandbox = VirtualProcess::new();
        let inspection = inspect_preset_module(&sandbox, SANDBOX_MODULE_BASE, SANDBOX_MODULE_SIZE, &preset);
        let mut report = empty_report(&preset);
        report.process = ProcessStatus {
            found: true,
            pid: None,
            name: preset.process.clone(),
            simulated: true,
        };
        report.module = ModuleStatus {
            found: true,
            name: SANDBOX_PROCESS.to_string(),
            base_hex: Some(hex(SANDBOX_MODULE_BASE)),
            size: Some(SANDBOX_MODULE_SIZE),
        };
        apply_inspection(&mut report, &inspection);
        let bindings = bind_preset_module(&sandbox, SANDBOX_MODULE_BASE, SANDBOX_MODULE_SIZE, &preset).ok();
        let signatures_ok = report.signatures.iter().filter(|sig| sig.ok).count() as i64;
        let signatures_total = report.signatures.len() as i64;
        let ok = bindings.is_some() && report.ok;
        *attached = Some(Attached {
            preset_id: preset.id.clone(),
            simulated: true,
            engine: "arena".to_string(),
            pid: None,
            reader: Some(TargetReader::Sandbox(Box::new(sandbox))),
            bindings,
        });
        let mut status = ctx.status().touched();
        status.kind = if ok { "connected".into() } else { "signature_broken".into() };
        status.message = if ok { None } else { report.first_fault.clone() };
        status.game_id = Some(game_id.to_string());
        status.preset_id = Some(preset.id.clone());
        status.process_name = Some(preset.process.clone());
        status.process_found = true;
        status.simulated = true;
        status.pid = None;
        status.session_id = None;
        status.running = false;
        status.signatures_ok = signatures_ok;
        status.signatures_total = signatures_total;
        ctx.set_status(status);
        return attach_result(ctx, ok, Some(report));
    }

    let fail = |ctx: &Ctx, kind: &str, message: String, preset: Option<&Preset>, pid: Option<u32>| {
        let mut status = ctx.status().touched();
        status.kind = kind.into();
        status.message = Some(message);
        status.game_id = Some(game_id.to_string());
        status.preset_id = preset.map(|p| p.id.clone());
        status.process_name = Some(preset.map(|p| p.process.clone()).unwrap_or_else(|| entry.process.clone()));
        status.process_found = pid.is_some();
        status.simulated = false;
        status.pid = pid;
        status.session_id = None;
        status.running = false;
        status.signatures_ok = 0;
        status.signatures_total = preset.map(|p| p.sigset.len() as i64).unwrap_or(0);
        ctx.set_status(status);
        attach_result(ctx, false, None)
    };

    let Some(preset) = preset else {
        return fail(ctx, "error", format!("No preset exists for game '{game_id}'"), None, None);
    };

    // CV presets never open the process for memory: presence is all that matters.
    if preset.provider == Provider::Cv {
        let process = find_process(&preset.process);
        let mut report = verify_preset(&preset);
        match process {
            Ok(entry) => {
                *attached = Some(Attached {
                    preset_id: preset.id.clone(),
                    simulated: false,
                    engine: "generic".to_string(),
                    pid: Some(entry.pid),
                    reader: None,
                    bindings: None,
                });
                let mut status = ctx.status().touched();
                status.kind = "connected".into();
                status.message = None;
                status.game_id = Some(game_id.to_string());
                status.preset_id = Some(preset.id.clone());
                status.process_name = Some(preset.process.clone());
                status.process_found = true;
                status.simulated = false;
                status.pid = Some(entry.pid);
                status.session_id = None;
                status.running = false;
                status.signatures_ok = 0;
                status.signatures_total = 0;
                ctx.set_status(status);
                report.process = ProcessStatus {
                    found: true,
                    pid: Some(entry.pid),
                    name: preset.process.clone(),
                    simulated: false,
                };
                attach_result(ctx, true, Some(report))
            }
            Err(_) => {
                report.process = ProcessStatus {
                    found: false,
                    pid: None,
                    name: preset.process.clone(),
                    simulated: false,
                };
                let message = format!("process '{}' is not running", preset.process);
                let mut result = fail(ctx, "game_not_found", message, Some(&preset), None);
                result.verify = Some(report);
                result
            }
        }
    } else {
        let entry = match find_process(&preset.process) {
            Ok(entry) => entry,
            Err(_) => {
                return fail(
                    ctx,
                    "game_not_found",
                    format!("process '{}' is not running", preset.process),
                    Some(&preset),
                    None,
                );
            }
        };
        let reader = match attach_target(entry.pid, &preset) {
            Ok(reader) => reader,
            Err(error) => {
                return fail(ctx, "error", error.message, Some(&preset), None);
            }
        };
        let report = match open_for_verify(&reader, &preset) {
            Ok(report) => report,
            Err(message) => {
                return fail(ctx, "error", message, Some(&preset), Some(entry.pid));
            }
        };
        let signatures_ok = report.signatures.iter().filter(|sig| sig.ok).count() as i64;
        let signatures_total = report.signatures.len() as i64;
        if !report.ok {
            let message = report
                .first_fault
                .clone()
                .unwrap_or_else(|| format!("signature verification failed on build {}", preset.build));
            let mut result = fail(ctx, "signature_broken", message, Some(&preset), Some(entry.pid));
            result.verify = Some(report);
            return result;
        }
        let module_info = match reader.module(&preset.module) {
            Ok(info) => info,
            Err(error) => return fail(ctx, "error", error.message, Some(&preset), Some(entry.pid)),
        };
        let bindings = match bind_preset_module(&reader, module_info.base, module_info.size, &preset) {
            Ok(bindings) => bindings,
            Err(error) => {
                let mut result = fail(ctx, "signature_broken", error.message, Some(&preset), Some(entry.pid));
                result.verify = Some(report);
                return result;
            }
        };
        *attached = Some(Attached {
            preset_id: preset.id.clone(),
            simulated: false,
            engine: "generic".to_string(),
            pid: Some(entry.pid),
            reader: Some(TargetReader::Real(reader)),
            bindings: Some(bindings),
        });
        let mut status = ctx.status().touched();
        status.kind = "connected".into();
        status.message = None;
        status.game_id = Some(game_id.to_string());
        status.preset_id = Some(preset.id.clone());
        status.process_name = Some(preset.process.clone());
        status.process_found = true;
        status.simulated = false;
        status.pid = Some(entry.pid);
        status.session_id = None;
        status.running = false;
        status.signatures_ok = signatures_ok;
        status.signatures_total = signatures_total;
        ctx.set_status(status);
        attach_result(ctx, true, Some(report))
    }
}

fn open_for_verify(reader: &ProcessReader, preset: &Preset) -> Result<VerifyReport, String> {
    let module_info = reader.module(&preset.module).map_err(|error| error.message)?;
    let inspection = inspect_preset_module(reader, module_info.base, module_info.size, preset);
    let mut report = empty_report(preset);
    report.process = ProcessStatus {
        found: true,
        pid: Some(reader.pid()),
        name: preset.process.clone(),
        simulated: false,
    };
    report.module = ModuleStatus {
        found: true,
        name: module_info.name.clone(),
        base_hex: Some(hex(module_info.base)),
        size: Some(module_info.size),
    };
    apply_inspection(&mut report, &inspection);
    Ok(report)
}

/* ---------------------------- detach ------------------------------ */

fn cmd_detach(ctx: &Ctx, attached: &mut Option<Attached>, run: &mut Option<Run>) -> AttachResult {
    if run.is_some() {
        let _ = stop_run(ctx, run, "aborted", Some("Detached by user"));
    }
    *attached = None;
    let mut status = EngineStatus::idle();
    status.since = iso_now();
    ctx.set_status(status);
    let mut telemetry = ctx.telemetry();
    telemetry.running = false;
    telemetry.target_index = None;
    telemetry.move_dx = 0.0;
    telemetry.move_dy = 0.0;
    telemetry.status = "idle".into();
    ctx.emit_telemetry(telemetry);
    attach_result(ctx, true, None)
}

/* ---------------------------- start ------------------------------- */

fn ensure_bound(ctx: &Ctx, attached: &mut Option<Attached>, preset: &Preset) -> Result<(), String> {
    if let Some(current) = attached.as_ref() {
        if current.preset_id == preset.id && current.bindings.is_some() {
            return Ok(());
        }
    }
    if preset.provider == Provider::Cv {
        return Err("CV presets cannot be bound to memory".into());
    }
    if preset.process.eq_ignore_ascii_case(SANDBOX_PROCESS) {
        let sandbox = VirtualProcess::new();
        if !preset.module.eq_ignore_ascii_case(SANDBOX_PROCESS) {
            let message = format!(
                "module '{}' is not mapped by the simulated range",
                preset.module
            );
            set_fault(ctx, "signature_broken", &message);
            return Err(message);
        }
        match bind_preset_module(&sandbox, SANDBOX_MODULE_BASE, SANDBOX_MODULE_SIZE, preset) {
            Ok(bindings) => {
                let total = bindings.signatures.len() as i64;
                let ok = bindings.signatures.iter().filter(|sig| sig.ok).count() as i64;
                *attached = Some(Attached {
                    preset_id: preset.id.clone(),
                    simulated: true,
                    engine: "arena".to_string(),
                    pid: None,
                    reader: Some(TargetReader::Sandbox(Box::new(sandbox))),
                    bindings: Some(bindings),
                });
                let mut status = ctx.status().touched();
                status.kind = "connected".into();
                status.message = None;
                status.game_id = Some(preset.game_id.clone());
                status.preset_id = Some(preset.id.clone());
                status.process_name = Some(preset.process.clone());
                status.process_found = true;
                status.simulated = true;
                status.pid = None;
                status.signatures_ok = ok;
                status.signatures_total = total;
                ctx.set_status(status);
                Ok(())
            }
            Err(error) => {
                set_fault(ctx, "signature_broken", &error.message);
                Err(error.message)
            }
        }
    } else {
        let entry = match find_process(&preset.process) {
            Ok(entry) => entry,
            Err(_) => {
                let message = format!("process '{}' is not running", preset.process);
                set_fault(ctx, "game_not_found", &message);
                return Err(message);
            }
        };
        let reader = match attach_target(entry.pid, &preset) {
            Ok(reader) => reader,
            Err(error) => {
                set_fault(ctx, "error", &error.message);
                return Err(error.message);
            }
        };
        let module_info = match reader.module(&preset.module) {
            Ok(info) => info,
            Err(error) => {
                set_fault(ctx, "error", &error.message);
                return Err(error.message);
            }
        };
        match bind_preset_module(&reader, module_info.base, module_info.size, preset) {
            Ok(bindings) => {
                let total = bindings.signatures.len() as i64;
                let ok = bindings.signatures.iter().filter(|sig| sig.ok).count() as i64;
                *attached = Some(Attached {
                    preset_id: preset.id.clone(),
                    simulated: false,
                    engine: "generic".to_string(),
                    pid: Some(entry.pid),
                    reader: Some(TargetReader::Real(reader)),
                    bindings: Some(bindings),
                });
                let mut status = ctx.status().touched();
                status.kind = "connected".into();
                status.message = None;
                status.game_id = Some(preset.game_id.clone());
                status.preset_id = Some(preset.id.clone());
                status.process_name = Some(preset.process.clone());
                status.process_found = true;
                status.simulated = false;
                status.pid = Some(entry.pid);
                status.signatures_ok = ok;
                status.signatures_total = total;
                ctx.set_status(status);
                Ok(())
            }
            Err(error) => {
                set_fault(ctx, "signature_broken", &error.message);
                Err(error.message)
            }
        }
    }
}

fn set_fault(ctx: &Ctx, kind: &str, message: &str) {
    let mut status = ctx.status().touched();
    status.kind = kind.into();
    status.message = Some(message.to_string());
    status.running = false;
    status.session_id = None;
    ctx.set_status(status);
}

fn cmd_start(
    ctx: &Ctx,
    attached: &mut Option<Attached>,
    run: &mut Option<Run>,
    preset_id: &str,
) -> RunResult {
    let preset = {
        let conn = ctx.db.lock().expect("db lock");
        match db::preset_get(&conn, preset_id) {
            Ok(Some(preset)) => preset,
            Ok(None) => {
                return RunResult {
                    ok: false,
                    status: ctx.status(),
                    session: None,
                    error: Some(format!("Preset '{preset_id}' not found")),
                };
            }
            Err(error) => {
                return RunResult {
                    ok: false,
                    status: ctx.status(),
                    session: None,
                    error: Some(error),
                };
            }
        }
    };

    if run.is_some() {
        let _ = stop_run(ctx, run, "aborted", Some("Superseded by a new run"));
    }

    let settings = {
        let conn = ctx.db.lock().expect("db lock");
        db::settings_get(&conn).unwrap_or_default()
    };

    if preset.provider == Provider::Cv {
        let message = if settings.cv_model_path.trim().is_empty() {
            "ONNX model not configured â€” set a detector path in Settings".to_string()
        } else {
            "CV provider is not available in this build â€” aim-engine was compiled without the 'onnx' feature; memory presets are unaffected".to_string()
        };
        let mut status = ctx.status().touched();
        status.kind = "model_missing".into();
        status.message = Some(message.clone());
        status.game_id = Some(preset.game_id.clone());
        status.preset_id = Some(preset.id.clone());
        status.process_name = Some(preset.process.clone());
        status.process_found = true;
        status.session_id = None;
        status.running = false;
        ctx.set_status(status);
        return RunResult {
            ok: false,
            status: ctx.status(),
            session: None,
            error: Some(message),
        };
    }

    if let Err(message) = ensure_bound(ctx, attached, &preset) {
        return RunResult {
            ok: false,
            status: ctx.status(),
            session: None,
            error: Some(message),
        };
    }

    let Some(current) = attached.as_ref() else {
        let message = "Target is not attached".to_string();
        set_fault(ctx, "error", &message);
        return RunResult {
            ok: false,
            status: ctx.status(),
            session: None,
            error: Some(message),
        };
    };
    let Some(bindings) = current.bindings.clone() else {
        let message = "Preset has no memory bindings".to_string();
        set_fault(ctx, "error", &message);
        return RunResult {
            ok: false,
            status: ctx.status(),
            session: None,
            error: Some(message),
        };
    };

    let session_id = uid("ses");
    let summary = SessionSummary {
        id: session_id.clone(),
        preset_id: preset.id.clone(),
        preset_name: preset.name.clone(),
        game_id: preset.game_id.clone(),
        game_title: preset.game.clone(),
        provider: db::provider_name(preset.provider).to_string(),
        sink: sink_name(preset.output.sink).to_string(),
        status: "running".into(),
        started_at: iso_now(),
        ended_at: None,
        duration_ms: 0,
        ticks: 0,
        target_locks: 0,
        dropped_frames: 0,
        read_errors: 0,
        signatures_ok: bindings.signatures.iter().filter(|sig| sig.ok).count() as i64,
        signatures_total: bindings.signatures.len() as i64,
        avg_tick_ms: 0.0,
        p95_tick_ms: 0.0,
    };
    {
        let conn = ctx.db.lock().expect("db lock");
        if let Err(error) = db::session_insert(&conn, &summary) {
            set_fault(ctx, "error", &error);
            return RunResult {
                ok: false,
                status: ctx.status(),
                session: None,
                error: Some(error),
            };
        }
    }

    ctx.push_log(
        &session_id,
        "lifecycle",
        "info",
        &format!(
            "Session started â€” {} @ {} Hz, sink {}",
            preset.name,
            preset.output.hz,
            sink_name(preset.output.sink)
        ),
        Some(&format!("preset {} Â· build {}", preset.id, preset.build)),
    );
    let sig_detail: String = bindings
        .signatures
        .iter()
        .map(|sig| match sig.address {
            Some(address) => format!("{} â†’ {}", sig.id, hex(address)),
            None => format!("{} â†’ unresolved", sig.id),
        })
        .collect::<Vec<_>>()
        .join(" Â· ");
    ctx.push_log(
        &session_id,
        "signature",
        if summary.signatures_ok == summary.signatures_total { "ok" } else { "warn" },
        &format!(
            "Resolved {}/{} signatures in module '{}'",
            summary.signatures_ok, summary.signatures_total, preset.module
        ),
        Some(&sig_detail),
    );
    ctx.push_log(
        &session_id,
        "chain",
        "ok",
        "Resolved entityList, localPlayer and viewMatrix chains",
        Some(&format!(
            "entityList {} Â· localPlayer {} Â· viewMatrix {}",
            hex(bindings.entity_list),
            hex(bindings.local_player),
            hex(bindings.view_matrix)
        )),
    );

    let sink = match create_sink(&preset.output) {
        Ok(sink) => sink,
        Err(error) => {
            let mut failed = summary.clone();
            failed.status = "failed".into();
            failed.ended_at = Some(iso_now());
            {
                let conn = ctx.db.lock().expect("db lock");
                let _ = db::session_update(&conn, &failed);
            }
            ctx.push_log(
                &session_id,
                "lifecycle",
                "error",
                &format!("Input sink '{}' could not start â€” {}", sink_name(preset.output.sink), error.message),
                None,
            );
            set_fault(ctx, "error", &error.message);
            reemit_lifecycle_status(ctx, &preset);
            return RunResult {
                ok: false,
                status: ctx.status(),
                session: Some(failed),
                error: Some(error.message),
            };
        }
    };

    let screen = screen_size();
    // Angle sink: focal length from the vertical FOV; refuse to start when the
    // preset lacks the angle offsets or a valid fovYDeg instead of guessing.
    let angle_focal = if preset.output.sink == SinkKind::Angle {
        let focal = preset.aim.fov_y_deg.and_then(|fov| aim_engine::focal_px(screen.1, fov));
        match (preset.angle.is_some(), focal) {
            (true, Some(focal)) => focal,
            _ => {
                let message = "sink de ângulo exige 'angle' (yawOffset/pitchOffset) e aim.fovYDeg válidos no preset".to_string();
                let mut failed = summary.clone();
                failed.status = "failed".into();
                failed.ended_at = Some(iso_now());
                {
                    let conn = ctx.db.lock().expect("db lock");
                    let _ = db::session_update(&conn, &failed);
                }
                ctx.push_log(&session_id, "lifecycle", "error", &message, None);
                set_fault(ctx, "error", &message);
                reemit_lifecycle_status(ctx, &preset);
                return RunResult {
                    ok: false,
                    status: ctx.status(),
                    session: Some(failed),
                    error: Some(message),
                };
            }
        }
    } else {
        0.0
    };
    let interval = Duration::from_secs_f64(1.0 / f64::from(preset.output.hz.max(1)));
    let runtime = AimRuntime::new(preset.clone(), screen);
    // An empty hold-to-aim binding means "aim continuously" (legacy). A
    // configured binding requires the key to be held; hotkeys disabled in
    // Settings also disable the gate so the run keeps working continuously.
    let hold_aim_required =
        settings.global_hotkeys_enabled && !settings.hotkeys.hold_aim.trim().is_empty();
    let now = Instant::now();
    *run = Some(Run {
        preset: preset.clone(),
        runtime,
        sink,
        angle_focal,
        session: summary.clone(),
        started: now,
        next_tick: now,
        interval,
        budget_ms: 1000.0 / f64::from(preset.output.hz.max(1)),
        last_mono_ms: 0.0,
        tick: 0,
        target_index: None,
        paused: false,
        crosshair: (0.0, 0.0),
        screen,
        sent_packets: 0,
        locks: 0,
        dropped: 0,
        read_errors: 0,
        sink_errors: 0,
        sample: VecDeque::with_capacity(48),
        avg_ms: 0.0,
        p95_ms: 0.0,
        hz_window_start: now,
        hz_ticks: 0,
        tick_hz: f64::from(preset.output.hz),
        last_emit: now - TELEMETRY_EMIT_INTERVAL,
        last_persist: now - SESSION_PERSIST_INTERVAL,
        last_target_log_ms: f64::NEG_INFINITY,
        last_frame_log_ms: f64::NEG_INFINITY,
        empty_read_ticks: 0,
        last_targets: Vec::new(),
        last_dx: 0.0,
        last_dy: 0.0,
        hold_aim_required,
        hold_active: false,
        engine: current.engine.clone(),
        snapshot_seq: 0,
        last_snapshot: now,
        last_entities: Vec::new(),
    });

    let mut status = ctx.status().touched();
    status.kind = "connected".into();
    status.message = None;
    status.game_id = Some(preset.game_id.clone());
    status.preset_id = Some(preset.id.clone());
    status.process_name = Some(preset.process.clone());
    status.process_found = true;
    status.simulated = current.simulated;
    status.pid = current.pid;
    status.session_id = Some(session_id.clone());
    status.running = true;
    status.signatures_ok = summary.signatures_ok;
    status.signatures_total = summary.signatures_total;
    ctx.set_status(status);

    if let Some(active) = run.as_ref() {
        let mut telemetry = active.telemetry();
        telemetry.tick = 0;
        telemetry.targets = Vec::new();
        telemetry.target_index = None;
        telemetry.move_dx = 0.0;
        telemetry.move_dy = 0.0;
        telemetry.uptime_ms = 0.0;
        ctx.emit_telemetry(telemetry);
    }

    RunResult {
        ok: true,
        status: ctx.status(),
        session: Some(summary),
        error: None,
    }
}

fn reemit_lifecycle_status(ctx: &Ctx, preset: &Preset) {
    let mut status = ctx.status().touched();
    status.game_id = Some(preset.game_id.clone());
    status.preset_id = Some(preset.id.clone());
    status.process_name = Some(preset.process.clone());
    ctx.set_status(status);
}

pub fn sink_name(kind: SinkKind) -> &'static str {
    match kind {
        SinkKind::SendInput => "sendinput",
        SinkKind::SendInputAbsolute => "sendinputAbsolute",
        SinkKind::Hid => "hid",
        SinkKind::Serial => "serial",
        SinkKind::Udp => "udp",
        SinkKind::Virtual => "virtual",
        SinkKind::Angle => "angle",
    }
}

/* ---------------------------- stop -------------------------------- */

fn stop_run(ctx: &Ctx, run: &mut Option<Run>, status_kind: &str, message: Option<&str>) -> RunResult {
    let Some(active) = run.take() else {
        return RunResult {
            ok: false,
            status: ctx.status(),
            session: None,
            error: Some("No run is active".into()),
        };
    };
    let summary = active.summary(status_kind, Some(iso_now()));
    {
        let conn = ctx.db.lock().expect("db lock");
        if let Err(error) = db::session_update(&conn, &summary) {
            eprintln!("[aimforge] session not updated: {error}");
        }
    }
    let level = if status_kind == "completed" {
        "ok"
    } else if status_kind == "failed" {
        "error"
    } else {
        "warn"
    };
    let default_message = format!(
        "Run stopped â€” {} ticks, {} target locks, {:.1}s uptime",
        summary.ticks,
        summary.target_locks,
        summary.duration_ms as f64 / 1000.0
    );
    ctx.push_log(
        &summary.id,
        "lifecycle",
        level,
        message.unwrap_or(&default_message),
        Some(&format!(
            "{} ticks Â· {} locks Â· {} dropped Â· {} read errors",
            summary.ticks, summary.target_locks, summary.dropped_frames, summary.read_errors
        )),
    );
    if active.preset.output.sink == SinkKind::Virtual {
        ctx.push_log(
            &summary.id,
            "sink",
            "info",
            &format!(
                "Virtual sink released {} deltas â€” {} Hz",
                active.sent_packets, active.preset.output.hz
            ),
            None,
        );
    }

    let mut telemetry = active.telemetry();
    telemetry.running = false;
    telemetry.target_index = None;
    telemetry.move_dx = 0.0;
    telemetry.move_dy = 0.0;
    telemetry.dropped_frames = summary.dropped_frames;
    telemetry.read_errors = summary.read_errors;
    telemetry.ts = now_ms();
    telemetry.status = "connected".into();
    ctx.emit_telemetry(telemetry);

    let mut status = ctx.status().touched();
    status.running = false;
    status.session_id = None;
    if status_kind == "failed" {
        status.kind = "error".into();
        status.message = message.map(str::to_string);
    } else if status_kind == "closed" {
        status.kind = "game_closed".into();
        status.message = message.map(str::to_string);
    }
    if status_kind == "closed" {
        if let Some(active) = run.as_ref() {
            let snapshot = EntitySnapshot {
                seq: active.snapshot_seq + 1,
                game_id: status.game_id.clone(),
                preset_id: status.preset_id.clone(),
                status: "closed".to_string(),
                frozen_hop: None,
                entities: Vec::new(),
            };
            emit_event(&ctx.events, "engine://entities", &snapshot);
        }
    }
    ctx.set_status(status);
    RunResult {
        ok: true,
        status: ctx.status(),
        session: Some(summary),
        error: None,
    }
}

/* ---------------------------- tick -------------------------------- */

enum TickEnd {
    Continue,
    Stop(&'static str, String),
}

fn worker_tick(ctx: &Ctx, attached: &mut Option<Attached>, run: &mut Option<Run>) {
    let Some(active) = run.as_mut() else {
        return;
    };
    let end = match attached.as_mut() {
        Some(target) => tick_once(ctx, target, active),
        None => TickEnd::Stop("failed", "Target was detached while the run was active".to_string()),
    };
    if let TickEnd::Stop(kind, message) = end {
        let _ = stop_run(ctx, run, kind, Some(message.as_str()));
    }
}

/// Applies one pixel step by patching the camera yaw/pitch in the local player
/// struct (angle sink). Fails loud naming the address when the preset has no
/// angle offsets or the target memory is not writable.
fn write_angles(
    reader: &TargetReader,
    bindings: &aim_engine::ResolvedBindings,
    run: &Run,
    step_dx: f32,
    step_dy: f32,
) -> aim_engine::EngineResult<()> {
    let Some(angle) = run.preset.angle else {
        return Err(aim_engine::EngineError::new(
            aim_engine::ErrorCode::InvalidRequest,
            "sink de ângulo sem offsets de yaw/pitch no preset".to_string(),
        ));
    };
    match reader {
        TargetReader::Real(process) => aim_engine::apply_angle_step(
            process,
            process,
            bindings.local_player,
            &angle,
            step_dx,
            step_dy,
            run.angle_focal,
        )
        .map(|_| ()),
        TargetReader::Sandbox(_) => Err(aim_engine::EngineError::new(
            aim_engine::ErrorCode::Unsupported,
            "sink de ângulo não funciona no alvo simulado".to_string(),
        )),
    }
}

fn tick_once(ctx: &Ctx, target: &mut Attached, run: &mut Run) -> TickEnd {
    let tick_start = Instant::now();
    let mono_ms = run.started.elapsed().as_secs_f64() * 1000.0;
    let dt_ms = (mono_ms - run.last_mono_ms).clamp(0.0, 250.0);
    run.last_mono_ms = mono_ms;
    if let Some(TargetReader::Sandbox(sandbox)) = target.reader.as_mut() {
        sandbox.step(dt_ms);
    }
    let Some(bindings) = target.bindings.as_ref() else {
        return TickEnd::Stop(
            "failed",
            "Preset has no memory bindings to tick against".to_string(),
        );
    };
    let Some(reader) = target.reader.as_ref() else {
        return TickEnd::Stop(
            "failed",
            "Preset has no memory reader to tick against".to_string(),
        );
    };
    let out = match run.runtime.tick(reader.memory(), bindings, mono_ms) {
        Ok(out) => out,
        Err(error) => {
            // A game process that exited is a clean close, not a failure.
            if let TargetReader::Real(process) = reader {
                if !process.is_alive() {
                    return TickEnd::Stop("closed", "Game process exited".to_string());
                }
            }
            return TickEnd::Stop("failed", error.message);
        }
    };
    let tick_ms = tick_start.elapsed().as_secs_f64() * 1000.0;
    run.tick += 1;
    run.read_errors += i64::from(out.read_errors);

    /* ---- output ---- */
    // Last gate before the sink: per-tick clamp against aim.maxStep (the
    // controller already clamps, the worker enforces it again so no sink ever
    // receives more than one maxStep per axis in a tick), then the pause and
    // hold-to-aim gates.
    let max_step = if run.preset.aim.max_step.is_finite() {
        run.preset.aim.max_step.max(0.0)
    } else {
        0.0
    };
    let (step_dx, step_dy) = clamp_tick_delta(out.move_dx, out.move_dy, max_step);
    let output_allowed = !run.paused && (!run.hold_aim_required || run.hold_active);
    let mut dx = 0.0f32;
    let mut dy = 0.0f32;
    if output_allowed && (step_dx != 0.0 || step_dy != 0.0) {
        let sent = if run.preset.output.sink == SinkKind::Angle {
            write_angles(reader, bindings, run, step_dx, step_dy)
        } else {
            run.sink.send(step_dx, step_dy)
        };
        match sent {
            Ok(()) => {
                run.sent_packets += 1;
                dx = step_dx;
                dy = step_dy;
            }
            Err(error) => {
                run.sink_errors += 1;
                if run.sink_errors <= 3 {
                    ctx.push_log(
                        &run.session.id,
                        "sink",
                        "error",
                        &format!("Input sink '{}' rejected a delta â€” {}", run.sink.name(), error.message),
                        Some(&format!("tick {} Â· error #{}", run.tick, run.sink_errors)),
                    );
                }
            }
        }
    }
    run.last_dx = dx;
    run.last_dy = dy;
    let half_w = run.screen.0 as f32 * 0.5;
    let half_h = run.screen.1 as f32 * 0.5;
    let limit_x = half_w * 0.6;
    let limit_y = half_h * 0.6;
    run.crosshair.0 = (run.crosshair.0 + dx).clamp(-limit_x, limit_x);
    run.crosshair.1 = (run.crosshair.1 + dy).clamp(-limit_y, limit_y);

    /* ---- target lock bookkeeping ---- */
    match out.target_index {
        Some(index) => {
            if run.target_index != Some(index) {
                run.locks += 1;
                run.target_index = Some(index);
                if mono_ms - run.last_target_log_ms >= TARGET_LOG_MIN_INTERVAL_MS {
                    run.last_target_log_ms = mono_ms;
                    if let Some(hit) = out.target.as_ref() {
                        ctx.push_log(
                            &run.session.id,
                            "target",
                            "info",
                            &format!(
                                "Target #{} acquired â€” {:.0} px from crosshair, hp {}",
                                hit.index, hit.distance_px, hit.health
                            ),
                            Some(&format!("depth {:.0} Â· team {}", hit.depth, hit.team)),
                        );
                    }
                }
            }
        }
        None => {
            run.target_index = None;
        }
    }
    let had_targets = !out.targets.is_empty();
    run.last_targets = out.targets.iter().map(TargetView::from).collect();
    run.last_dx = dx;
    run.last_dy = dy;

    /* ---- timing stats ---- */
    run.sample.push_back(tick_ms);
    while run.sample.len() > 48 {
        run.sample.pop_front();
    }
    let mut sorted: Vec<f64> = run.sample.iter().copied().collect();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    run.avg_ms = sorted.iter().sum::<f64>() / sorted.len() as f64;
    let p95_index = ((sorted.len() as f64 * 0.95).floor() as usize).min(sorted.len().saturating_sub(1));
    run.p95_ms = sorted.get(p95_index).copied().unwrap_or(0.0);
    if tick_ms > run.budget_ms {
        run.dropped += 1;
        if mono_ms - run.last_frame_log_ms >= FRAME_LOG_MIN_INTERVAL_MS {
            run.last_frame_log_ms = mono_ms;
            ctx.push_log(
                &run.session.id,
                "dropped_frame",
                "warn",
                &format!(
                    "Frame budget exceeded â€” tick took {:.2} ms against a {:.2} ms budget",
                    tick_ms, run.budget_ms
                ),
                Some(&format!("tick {} Â· OS scheduling jitter", run.tick)),
            );
        }
    }
    run.hz_ticks += 1;
    if run.hz_window_start.elapsed() >= Duration::from_secs(1) {
        let elapsed = run.hz_window_start.elapsed().as_secs_f64();
        run.tick_hz = f64::from(run.hz_ticks) / elapsed;
        run.hz_window_start = Instant::now();
        run.hz_ticks = 0;
    }

    /* ---- persistence + telemetry ---- */
    if run.last_persist.elapsed() >= SESSION_PERSIST_INTERVAL {
        run.last_persist = Instant::now();
        let summary = run.summary("running", None);
        let conn = ctx.db.lock().expect("db lock");
        if let Err(error) = db::session_update(&conn, &summary) {
            eprintln!("[aimforge] session counters not flushed: {error}");
        }
    }
    if run.last_emit.elapsed() >= TELEMETRY_EMIT_INTERVAL {
        run.last_emit = Instant::now();
        ctx.emit_telemetry(run.telemetry());
    }
    if run.last_snapshot.elapsed() >= SNAPSHOT_EMIT_INTERVAL {
        run.last_snapshot = Instant::now();
        let status_view = ctx.status();
        let (entities, frozen_hop) =
            match entity_source_for(&run.engine).read(&EntitySourceCtx {
                reader: reader.memory(),
                bindings,
                layout: &run.preset.layout,
                bones: &run.preset.bones,
                bone: &run.preset.aim.bone,
                screen: run.screen,
                fov_px: run.preset.aim.fov_px,
                fov_y_deg: run.preset.aim.fov_y_deg,
            }) {
                Ok(rows) => (rows, None),
                Err(error) => (run.last_entities.clone(), Some(error.message)),
            };
        run.snapshot_seq += 1;
        run.last_entities = entities.clone();
        let snapshot = EntitySnapshot {
            seq: run.snapshot_seq,
            game_id: status_view.game_id.clone(),
            preset_id: status_view.preset_id.clone(),
            status: if frozen_hop.is_some() { "frozen" } else { "ok" }.to_string(),
            frozen_hop,
            entities: entities.iter().map(EntityRowView::from).collect(),
        };
        emit_event(&ctx.events, "engine://entities", &snapshot);
    }

    /* ---- lost target detection ---- */
    let entity_count = out.slots.max(1);
    if out.read_errors >= entity_count && !had_targets {
        run.empty_read_ticks += 1;
    } else {
        run.empty_read_ticks = 0;
    }
    if run.empty_read_ticks >= LOST_TARGET_TICKS {
        return TickEnd::Stop(
            "failed",
            "Target process lost â€” every entity read fails since the last full tick".to_string(),
        );
    }

    /* ---- schedule ---- */
    run.next_tick = tick_start + run.interval;
    let now = Instant::now();
    if run.next_tick < now {
        // Behind schedule: skip the missed slots instead of accumulating debt.
        let behind = now.duration_since(run.next_tick);
        let skipped = (behind.as_secs_f64() / run.interval.as_secs_f64()).ceil() as u32;
        run.next_tick += run.interval * skipped.max(1);
    }
    TickEnd::Continue
}

/* ---------------------------- hotkeys ----------------------------- */

fn cmd_hotkey(ctx: &Ctx, attached: &mut Option<Attached>, run: &mut Option<Run>, action: &str) {
    ctx.emit_hotkey(action);
    match action {
        "toggle" => {
            let Some(active) = run.as_mut() else {
                ctx.push_log(
                    "system",
                    "lifecycle",
                    "info",
                    "Toggle hotkey pressed with no active run",
                    None,
                );
                return;
            };
            active.paused = !active.paused;
            ctx.push_log(
                &active.session.id,
                "lifecycle",
                "info",
                if active.paused {
                    "Aim output paused by hotkey"
                } else {
                    "Aim output resumed by hotkey"
                },
                None,
            );
        }
        "panic" => {
            if run.is_some() {
                let _ = stop_run(ctx, run, "aborted", Some("Panic hotkey â€” run aborted"));
            }
        }
        "cycle_bone" => {
            let Some(active) = run.as_mut() else {
                return;
            };
            let names: Vec<String> = active.preset.bones.iter().map(|bone| bone.name.clone()).collect();
            if names.is_empty() {
                return;
            }
            let current = active.preset.aim.bone.clone();
            let next = names
                .iter()
                .position(|name| *name == current)
                .map(|index| names[(index + 1) % names.len()].clone())
                .unwrap_or_else(|| names[0].clone());
            active.preset.aim.bone = next.clone();
            active.runtime.set_preset(active.preset.clone());
            let session_id = active.session.id.clone();
            ctx.push_log(
                &session_id,
                "lifecycle",
                "info",
                &format!("Aim bone cycled to '{next}' by hotkey"),
                Some(&names.join(" Â· ")),
            );
        }
        "overlay_toggle" => {
            ctx.push_log(
                "system",
                "lifecycle",
                "info",
                "Overlay toggled by hotkey",
                None,
            );
        }
        other => eprintln!("[aimforge] unknown hotkey action '{other}'"),
    }
    let _ = attached;
}

/// Handles the edge transition of the global hold-to-aim key. Movement is only
/// allowed while `active` is true on a run started with a configured binding.
fn cmd_hold_aim(ctx: &Ctx, run: &mut Option<Run>, active: bool) {
    let Some(active_run) = run.as_mut() else {
        return;
    };
    if !active_run.hold_aim_required || active_run.hold_active == active {
        return;
    }
    active_run.hold_active = active;
    ctx.emit_hotkey(if active { "hold_aim_down" } else { "hold_aim_up" });
    ctx.push_log(
        &active_run.session.id,
        "lifecycle",
        "info",
        if active {
            "Hold-to-aim pressed — output enabled"
        } else {
            "Hold-to-aim released — output stopped"
        },
        None,
    );
}
