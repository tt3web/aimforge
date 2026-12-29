//! Wire types shared with the frontend. Every struct serializes as camelCase;
//! the shapes mirror `src/schemas/index.ts` field for field. Anything the UI
//! parses with Zod must keep these names.

use aim_engine::{ClassifiedEntity, Preset, Provider, ScanCompare, ScanValueType, ScreenTarget, SignatureKind};
use serde::{Deserialize, Serialize};

/* ------------------------------------------------------------------ */
/*  Catalog + settings                                                 */
/* ------------------------------------------------------------------ */

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogEntry {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub studio: String,
    pub year: i64,
    pub process: String,
    pub module: String,
    pub mode: String,
    pub anticheat: String,
    pub build: String,
    pub cover: String,
    pub tags: Vec<String>,
    pub signature_health: String,
    pub signature_note: Option<String>,
    pub last_verified_at: Option<String>,
    pub preset_count: i64,
    #[serde(default)]
    pub simulated: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeysSetting {
    pub toggle: String,
    pub panic: String,
    pub cycle_bone: String,
    /// Hold-to-aim binding (`mouse5`, `F6`, ...). Empty = aim continuously
    /// while a run is active; non-empty = movement only while held.
    #[serde(default = "default_hold_aim")]
    pub hold_aim: String,
    /// Toggles the Electron overlay window.
    #[serde(default = "default_overlay_toggle")]
    pub overlay_toggle: String,
}

fn default_hold_aim() -> String {
    "mouse5".into()
}

fn default_overlay_toggle() -> String {
    "F9".into()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub schema_version: u32,
    pub first_run_done: bool,
    pub onboarded_at: Option<String>,
    pub active_game_id: Option<String>,
    pub active_preset_id: Option<String>,
    pub reduce_motion: String,
    pub density: String,
    pub show_hotkey_hints: bool,
    pub global_hotkeys_enabled: bool,
    pub hotkeys: HotkeysSetting,
    pub default_sink: String,
    pub default_port: String,
    pub default_hz: u32,
    pub cv_model_path: String,
    pub cv_confidence: f64,
    pub session_retention: u32,
    /// UI language: "pt-BR" (default) or "en".
    #[serde(default = "default_language")]
    pub language: String,
    /// Electron starts hidden in the tray when true (window opens from the
    /// tray icon; the core keeps running).
    #[serde(default)]
    pub start_minimized: bool,
    /// Remote field-map manifest URL. Empty = offline: cache and local tools only.
    #[serde(default)]
    pub manifest_url: String,
    /// Slider tuning applied over every field map (never memory offsets).
    #[serde(default)]
    pub aim_tuning: aim_engine::AimTuning,
}

fn default_language() -> String {
    "pt-BR".into()
}

/* ------------------------------------------------------------------ */
/*  Engine status + telemetry                                          */
/* ------------------------------------------------------------------ */

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub kind: String,
    pub message: Option<String>,
    pub game_id: Option<String>,
    pub preset_id: Option<String>,
    pub process_name: Option<String>,
    pub process_found: bool,
    pub simulated: bool,
    pub pid: Option<u32>,
    pub session_id: Option<String>,
    pub running: bool,
    pub signatures_ok: i64,
    pub signatures_total: i64,
    pub since: String,
}

impl EngineStatus {
    pub fn idle() -> Self {
        Self {
            kind: "idle".into(),
            message: None,
            game_id: None,
            preset_id: None,
            process_name: None,
            process_found: false,
            simulated: false,
            pid: None,
            session_id: None,
            running: false,
            signatures_ok: 0,
            signatures_total: 0,
            since: crate::time::iso_now(),
        }
    }

    /// Same status, `since` bumped: used whenever a field changes.
    pub fn touched(&self) -> Self {
        let mut next = self.clone();
        next.since = crate::time::iso_now();
        next
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Crosshair {
    pub x: f32,
    pub y: f32,
}

/// One projected target as the UI sees it (mirror of `TargetViewSchema`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetView {
    pub index: u32,
    pub x: f32,
    pub y: f32,
    pub depth: f32,
    pub health: i32,
    pub team: i32,
    pub enemy: bool,
    pub visible: bool,
    pub in_fov: bool,
    pub distance_px: f32,
    /// Head-to-feet overlay box relative to the screen centre; absent when the
    /// preset has no feet bone or the feet leave the frustum.
    #[serde(rename = "box", default, skip_serializing_if = "Option::is_none")]
    pub bbox: Option<aim_engine::ScreenBox>,
}

impl From<&ScreenTarget> for TargetView {
    fn from(target: &ScreenTarget) -> Self {
        Self {
            index: target.index,
            x: target.x,
            y: target.y,
            depth: target.depth,
            health: target.health,
            team: target.team,
            enemy: target.enemy,
            visible: target.visible,
            in_fov: target.in_fov,
            distance_px: target.distance_px,
            bbox: target.bbox,
        }
    }
}

/// One classified entity row as the UI sees it (mirror of `EntityRowSchema`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntityRowView {
    /// Stable entity id (base address in game memory).
    pub id: u64,
    /// Team id.
    pub team: i32,
    /// Health (dead entities are dropped before pushing).
    pub health: i32,
    /// World position `[x, y, z]` of the aimed bone.
    pub world_pos: [f32; 3],
    /// Head-to-feet overlay box; absent when the preset has no feet bone.
    #[serde(rename = "box", default, skip_serializing_if = "Option::is_none")]
    pub bbox: Option<aim_engine::ScreenBox>,
    /// Distance from the screen centre in pixels.
    pub distance_px: f32,
    /// `true` when the entity is on the local player's team.
    pub ally: bool,
}

impl From<&ClassifiedEntity> for EntityRowView {
    fn from(e: &ClassifiedEntity) -> Self {
        Self {
            id: e.id,
            team: e.team,
            health: e.health,
            world_pos: e.world_pos,
            bbox: e.screen_box,
            distance_px: e.distance,
            ally: e.ally,
        }
    }
}

/// One ~30 Hz entity snapshot pushed on `engine://entities`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntitySnapshot {
    /// Monotonic per-session sequence number.
    pub seq: u64,
    pub game_id: Option<String>,
    pub preset_id: Option<String>,
    /// `"ok"`, `"frozen"` (read error, last entities kept) or `"closed"`.
    pub status: String,
    pub frozen_hop: Option<String>,
    pub entities: Vec<EntityRowView>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineTelemetry {
    pub ts: f64,
    pub session_id: Option<String>,
    pub preset_id: Option<String>,
    pub game_id: Option<String>,
    pub running: bool,
    pub status: String,
    pub tick: i64,
    pub tick_hz: f64,
    pub tick_ms: f64,
    pub p95_tick_ms: f64,
    pub fps: f64,
    pub uptime_ms: f64,
    pub targets: Vec<TargetView>,
    pub target_index: Option<u32>,
    pub move_dx: f32,
    pub move_dy: f32,
    pub crosshair: Crosshair,
    pub dropped_frames: i64,
    pub read_errors: i64,
    pub signatures_ok: i64,
    pub signatures_total: i64,
    pub sent_packets: i64,
    pub sample: Vec<f32>,
}

impl EngineTelemetry {
    pub fn empty() -> Self {
        Self {
            ts: 0.0,
            session_id: None,
            preset_id: None,
            game_id: None,
            running: false,
            status: "idle".into(),
            tick: 0,
            tick_hz: 0.0,
            tick_ms: 0.0,
            p95_tick_ms: 0.0,
            fps: 0.0,
            uptime_ms: 0.0,
            targets: Vec::new(),
            target_index: None,
            move_dx: 0.0,
            move_dy: 0.0,
            crosshair: Crosshair { x: 0.0, y: 0.0 },
            dropped_frames: 0,
            read_errors: 0,
            signatures_ok: 0,
            signatures_total: 0,
            sent_packets: 0,
            sample: Vec::new(),
        }
    }
}

/* ------------------------------------------------------------------ */
/*  Verification                                                       */
/* ------------------------------------------------------------------ */

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignatureStatus {
    pub id: String,
    pub label: String,
    pub ok: bool,
    pub address_hex: Option<String>,
    pub match_count: i64,
    pub match_address_hex: Option<String>,
    pub disp: Option<i32>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChainStatus {
    pub id: String,
    pub label: String,
    pub role: String,
    pub ok: bool,
    pub address_hex: Option<String>,
    pub hops_hex: Vec<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessStatus {
    pub found: bool,
    pub pid: Option<u32>,
    pub name: String,
    pub simulated: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleStatus {
    pub found: bool,
    pub name: String,
    pub base_hex: Option<String>,
    pub size: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyReport {
    pub ok: bool,
    pub took_ms: f64,
    pub skipped_memory: bool,
    pub note: Option<String>,
    pub process: ProcessStatus,
    pub module: ModuleStatus,
    pub signatures: Vec<SignatureStatus>,
    pub chains: Vec<ChainStatus>,
    pub first_fault: Option<String>,
    /// Non-fatal scan warnings (for example a scan above the 512 MiB soft
    /// limit). Verification still runs and can succeed.
    #[serde(default)]
    pub warnings: Vec<String>,
}

/* ------------------------------------------------------------------ */
/*  Sessions                                                           */
/* ------------------------------------------------------------------ */

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    pub id: String,
    pub preset_id: String,
    pub preset_name: String,
    pub game_id: String,
    pub game_title: String,
    pub provider: String,
    pub sink: String,
    pub status: String,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub duration_ms: i64,
    pub ticks: i64,
    pub target_locks: i64,
    pub dropped_frames: i64,
    pub read_errors: i64,
    pub signatures_ok: i64,
    pub signatures_total: i64,
    pub avg_tick_ms: f64,
    pub p95_tick_ms: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub id: i64,
    pub session_id: String,
    pub ts: String,
    pub kind: String,
    pub level: String,
    pub message: String,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionDetail {
    #[serde(flatten)]
    pub summary: SessionSummary,
    pub logs: Vec<LogEntry>,
}

/* ------------------------------------------------------------------ */
/*  Command payloads                                                   */
/* ------------------------------------------------------------------ */

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub runtime_version: String,
    pub platform: String,
    pub db_path: String,
    pub data_dir: String,
    pub environment: String,
    pub simulated_available: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessOption {
    pub pid: u32,
    pub name: String,
    pub exe: String,
    #[serde(default)]
    pub simulated: bool,
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleOption {
    pub name: String,
    pub path: String,
    pub base_hex: String,
    pub size: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub info: AppInfo,
    pub catalog: Vec<CatalogEntry>,
    pub presets: Vec<Preset>,
    pub sessions: Vec<SessionSummary>,
    pub settings: Settings,
    pub engine: EngineStatus,
    pub processes: Vec<ProcessOption>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachResult {
    pub ok: bool,
    pub status: EngineStatus,
    pub verify: Option<VerifyReport>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunResult {
    pub ok: bool,
    pub status: EngineStatus,
    pub session: Option<SessionSummary>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiffEntry {
    pub path: String,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetSaveResult {
    pub preset: Preset,
    pub created: bool,
    pub diff: Vec<DiffEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub path: String,
    pub bytes: u64,
}

/// Payload of `catalog_add_game`: a new custom title with a draft preset.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddGameRequest {
    pub name: String,
    pub process: String,
    pub module: String,
    pub provider: Provider,
    /// Optional build label; trimmed, at most 32 characters, falls back to "1.0.0".
    #[serde(default)]
    pub build: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddGameResult {
    pub catalog: CatalogEntry,
    pub preset: Preset,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetImportResult {
    pub preset: Preset,
    pub catalog: CatalogEntry,
    pub catalog_created: bool,
}

/* ------------------------------------------------------------------ */
/*  Dev tools                                                          */
/* ------------------------------------------------------------------ */

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanStartRequest {
    pub process: String,
    pub value_type: ScanValueType,
    pub value: String,
    pub alignment: u32,
    #[serde(default = "yes")]
    pub writable_only: bool,
    #[serde(default = "default_max_results")]
    pub max_results: usize,
}

fn yes() -> bool {
    true
}

fn default_max_results() -> usize {
    200_000
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanNextRequest {
    pub handle_id: String,
    pub compare: ScanCompare,
    pub value: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanSession {
    pub handle_id: String,
    pub count: i64,
    pub truncated: bool,
    pub took_ms: f64,
    pub scanned_bytes: u64,
    pub total_bytes: u64,
    pub scanned_regions: i64,
    pub previous_count: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanRow {
    pub address_hex: String,
    pub previous: String,
    pub current: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignatureTestRequest {
    pub process: String,
    pub module: String,
    pub pattern: String,
    pub kind: SignatureKind,
    pub xref_offset: Option<u32>,
    #[serde(default)]
    pub addend: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignatureMatchView {
    pub match_address_hex: String,
    pub offset_hex: String,
    pub resolved_hex: Option<String>,
    pub disp: Option<i32>,
    pub preview_hex: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignatureTestResult {
    pub ok: bool,
    pub match_count: i64,
    pub shown: i64,
    pub matches: Vec<SignatureMatchView>,
    pub confidence: f64,
    pub took_ms: f64,
    pub resolved_hex: Option<String>,
    pub error: Option<String>,
    /// Non-fatal scan warnings (for example a scan above the 512 MiB soft
    /// limit).
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PointerScanRequest {
    pub process: String,
    pub target_hex: String,
    #[serde(default = "default_depth")]
    pub max_depth: u32,
    #[serde(default = "default_max_offset")]
    pub max_offset: i32,
    pub module: String,
}

fn default_depth() -> u32 {
    4
}

fn default_max_offset() -> i32 {
    0x2000
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PointerHitView {
    pub base_hex: String,
    pub offsets: Vec<i64>,
    pub expression: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PointerScanResult {
    pub ok: bool,
    pub hits: Vec<PointerHitView>,
    pub levels: u32,
    pub took_ms: f64,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntityView {
    pub index: u32,
    pub address_hex: String,
    pub health: i32,
    pub team: i32,
    pub spotted: bool,
    pub enemy: bool,
    pub visible: bool,
    pub bone_pointer_hex: String,
    pub world: Option<[f32; 3]>,
    pub screen_x: Option<f32>,
    pub screen_y: Option<f32>,
    pub distance_px: Option<f32>,
    pub in_fov: bool,
    pub target: bool,
    pub raw_hex: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StructInspectResult {
    pub ok: bool,
    pub entities: Vec<EntityView>,
    pub local_team: Option<i32>,
    pub entity_list_hex: Option<String>,
    pub view_matrix_hex: Option<String>,
    pub took_ms: f64,
    pub error: Option<String>,
    pub from_engine: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegionView {
    pub base_hex: String,
    pub size: u64,
    pub readable: bool,
    pub writable: bool,
    pub executable: bool,
    pub kind: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryPeekResult {
    pub ok: bool,
    pub address_hex: String,
    pub bytes_hex: String,
    pub ascii: String,
    pub region: Option<RegionView>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogLineEvent {
    pub session_id: String,
    pub entry: LogEntry,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyEvent {
    pub action: String,
}

/* ------------------------------------------------------------------ */
/*  Apply flow (field-map pipeline)                                    */
/* ------------------------------------------------------------------ */

/// One row of the Aplicar screen.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyRow {
    pub game_id: String,
    pub title: String,
    pub process: String,
    /// `green` (ready), `yellow` (stale dump / missing field) or `red` (unsupported).
    pub state: String,
    /// One-line pt-BR reason.
    pub detail: String,
}

/// The three hotkeys exposed by the Ajustes block.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyHotkeys {
    pub toggle: String,
    pub hold_aim: String,
    pub panic: String,
}

/// Everything the Aplicar screen renders on load.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyOverview {
    pub manifest_url: String,
    pub tuning: aim_engine::AimTuning,
    pub hz: u32,
    pub hotkeys: ApplyHotkeys,
    pub games: Vec<ApplyRow>,
}

/// One executed step of the Aplicar pipeline (diagnostics).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyStep {
    pub step: String,
    pub detail: String,
    pub ok: bool,
}

/// Result of `apply_game`: final state, one line of progress and provenance.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyResult {
    pub game_id: String,
    pub state: String,
    pub message: String,
    pub source: Option<String>,
    pub engine: Option<String>,
    pub module_hash: Option<String>,
    pub preset_id: Option<String>,
    pub running: bool,
    #[serde(default)]
    pub steps: Vec<ApplyStep>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: 1,
            first_run_done: false,
            onboarded_at: None,
            active_game_id: None,
            active_preset_id: None,
            reduce_motion: "system".into(),
            density: "comfortable".into(),
            show_hotkey_hints: true,
            global_hotkeys_enabled: true,
            hotkeys: HotkeysSetting {
                toggle: "F6".into(),
                panic: "F8".into(),
                cycle_bone: "F7".into(),
                hold_aim: default_hold_aim(),
                overlay_toggle: default_overlay_toggle(),
            },
            default_sink: "sendinput".into(),
            default_port: String::new(),
            default_hz: 125,
            cv_model_path: String::new(),
            cv_confidence: 0.45,
            session_retention: 50,
            language: default_language(),
            start_minimized: false,
            manifest_url: String::new(),
            aim_tuning: aim_engine::AimTuning::default(),
        }
    }
}
