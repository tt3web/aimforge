//! SQLite persistence: catalog, presets, sessions, session logs, settings.
//!
//! One connection guarded by a `Mutex` lives in `AppState`. Every function
//! below takes `&Connection` so it can run inside a transaction or a lock.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use aim_engine::{ChainRole, Preset, Provider};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

use crate::model::{
    CatalogEntry, DiffEntry, LogEntry, PresetSaveResult, SessionDetail, SessionSummary, Settings,
    SignatureStatus, ChainStatus,
};
use crate::seed::SeedBundle;
use crate::time::iso_now;

pub type DbResult<T> = Result<T, String>;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS catalog (
    id       TEXT PRIMARY KEY,
    position INTEGER NOT NULL,
    json     TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS presets (
    id         TEXT PRIMARY KEY,
    position   INTEGER NOT NULL,
    builtin    INTEGER NOT NULL DEFAULT 0,
    game_id    TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    json       TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS presets_game ON presets(game_id);
CREATE TABLE IF NOT EXISTS sessions (
    id         TEXT PRIMARY KEY,
    started_at TEXT NOT NULL,
    status     TEXT NOT NULL,
    json       TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS sessions_started ON sessions(started_at DESC);
CREATE TABLE IF NOT EXISTS session_logs (
    session_id TEXT NOT NULL,
    id         INTEGER NOT NULL,
    ts         TEXT NOT NULL,
    kind       TEXT NOT NULL,
    level      TEXT NOT NULL,
    message    TEXT NOT NULL,
    detail     TEXT,
    PRIMARY KEY (session_id, id)
);
CREATE TABLE IF NOT EXISTS settings (
    id   INTEGER PRIMARY KEY CHECK (id = 1),
    json TEXT NOT NULL
);
"#;

fn db_err(context: &str, error: rusqlite::Error) -> String {
    format!("{context}: {error}")
}

/// Opens (creating if needed) the database file and applies the schema.
pub fn open(path: &Path) -> DbResult<Connection> {
    let conn = Connection::open(path).map_err(|e| db_err("open database", e))?;
    conn.pragma_update(None, "journal_mode", "WAL")
        .map_err(|e| db_err("set journal_mode", e))?;
    conn.pragma_update(None, "synchronous", "NORMAL")
        .map_err(|e| db_err("set synchronous", e))?;
    conn.pragma_update(None, "foreign_keys", "ON")
        .map_err(|e| db_err("set foreign_keys", e))?;
    conn.execute_batch(SCHEMA).map_err(|e| db_err("apply schema", e))?;
    Ok(conn)
}

pub fn meta_get(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", params![key], |row| row.get(0))
        .optional()
        .ok()
        .flatten()
}

/* ------------------------------------------------------------------ */
/*  Seed                                                               */
/* ------------------------------------------------------------------ */

/// Writes the whole seed bundle. Presets from the bundle are flagged
/// `builtin = 1`: the UI never offers deleting them (mirrors the preview,
/// where built-in ids are the ones present at first run).
pub fn install_seed(conn: &Connection, seed: &SeedBundle) -> DbResult<()> {
    let tx = conn.unchecked_transaction().map_err(|e| db_err("begin seed", e))?;
    for (index, entry) in seed.catalog.iter().enumerate() {
        let json = serde_json::to_string(entry).map_err(|e| format!("encode catalog '{}': {e}", entry.id))?;
        tx.execute(
            "INSERT OR REPLACE INTO catalog(id, position, json) VALUES (?1, ?2, ?3)",
            params![entry.id, index as i64, json],
        )
        .map_err(|e| db_err("insert catalog", e))?;
    }
    for (index, preset) in seed.presets.iter().enumerate() {
        let json = serde_json::to_string(preset).map_err(|e| format!("encode preset '{}': {e}", preset.id))?;
        tx.execute(
            "INSERT OR REPLACE INTO presets(id, position, builtin, game_id, updated_at, json) VALUES (?1, ?2, 1, ?3, ?4, ?5)",
            params![preset.id, index as i64, preset.game_id, preset.updated_at, json],
        )
        .map_err(|e| db_err("insert seed preset", e))?;
    }
    let settings_json = serde_json::to_string(&seed.settings).map_err(|e| format!("encode settings: {e}"))?;
    tx.execute(
        "INSERT OR REPLACE INTO settings(id, json) VALUES (1, ?1)",
        params![settings_json],
    )
    .map_err(|e| db_err("insert settings", e))?;
    for session in &seed.sessions {
        write_session_rows(&tx, &session.summary, &session.logs)?;
    }
    tx.execute(
        "INSERT INTO meta(key, value) VALUES ('seeded_at', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![iso_now()],
    )
    .map_err(|e| db_err("write seeded_at", e))?;
    tx.commit().map_err(|e| db_err("commit seed", e))?;
    Ok(())
}

/// Seeds on a fresh database only. `meta.seeded_at` is the marker.
pub fn ensure_seeded(conn: &Connection, seed: &SeedBundle) -> DbResult<bool> {
    if meta_get(conn, "seeded_at").is_some() {
        return Ok(false);
    }
    install_seed(conn, seed)?;
    Ok(true)
}

/// Wipes everything and reinstalls the seed (Settings → "Reset demo data").
pub fn reset_to_seed(conn: &Connection, seed: &SeedBundle) -> DbResult<()> {
    conn.execute_batch(
        "DELETE FROM session_logs; DELETE FROM sessions; DELETE FROM presets; DELETE FROM catalog; DELETE FROM settings; DELETE FROM meta;",
    )
    .map_err(|e| db_err("clear tables", e))?;
    install_seed(conn, seed)
}

/* ------------------------------------------------------------------ */
/*  Catalog                                                            */
/* ------------------------------------------------------------------ */

pub fn catalog_all(conn: &Connection) -> DbResult<Vec<CatalogEntry>> {
    let mut stmt = conn
        .prepare("SELECT json FROM catalog ORDER BY position")
        .map_err(|e| db_err("prepare catalog", e))?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|e| db_err("query catalog", e))?;
    let mut entries: Vec<CatalogEntry> = Vec::new();
    for row in rows {
        let json = row.map_err(|e| db_err("read catalog row", e))?;
        entries.push(serde_json::from_str(&json).map_err(|e| format!("decode catalog entry: {e}"))?);
    }
    let mut counts: HashMap<String, i64> = HashMap::new();
    {
        let mut stmt = conn
            .prepare("SELECT game_id, COUNT(*) FROM presets GROUP BY game_id")
            .map_err(|e| db_err("prepare preset counts", e))?;
        let rows = stmt
            .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)))
            .map_err(|e| db_err("query preset counts", e))?;
        for row in rows {
            let (game_id, count) = row.map_err(|e| db_err("read preset count", e))?;
            counts.insert(game_id, count);
        }
    }
    for entry in &mut entries {
        entry.preset_count = counts.get(&entry.id).copied().unwrap_or(0);
    }
    Ok(entries)
}

pub fn catalog_get(conn: &Connection, game_id: &str) -> DbResult<Option<CatalogEntry>> {
    Ok(catalog_all(conn)?.into_iter().find(|entry| entry.id == game_id))
}

/* ------------------------------------------------------------------ */
/*  Presets                                                            */
/* ------------------------------------------------------------------ */

fn preset_from_json(json: &str) -> DbResult<Preset> {
    serde_json::from_str(json).map_err(|e| format!("decode preset: {e}"))
}

pub fn presets_all(conn: &Connection) -> DbResult<Vec<Preset>> {
    let mut stmt = conn
        .prepare("SELECT json FROM presets ORDER BY builtin DESC, position")
        .map_err(|e| db_err("prepare presets", e))?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|e| db_err("query presets", e))?;
    let mut presets = Vec::new();
    for row in rows {
        let json = row.map_err(|e| db_err("read preset row", e))?;
        presets.push(preset_from_json(&json)?);
    }
    Ok(presets)
}

pub fn preset_get(conn: &Connection, id: &str) -> DbResult<Option<Preset>> {
    let json: Option<String> = conn
        .query_row("SELECT json FROM presets WHERE id = ?1", params![id], |row| row.get(0))
        .optional()
        .map_err(|e| db_err("query preset", e))?;
    match json {
        Some(json) => Ok(Some(preset_from_json(&json)?)),
        None => Ok(None),
    }
}

pub fn preset_exists(conn: &Connection, id: &str) -> DbResult<bool> {
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM presets WHERE id = ?1", params![id], |row| row.get(0))
        .map_err(|e| db_err("count preset", e))?;
    Ok(count > 0)
}

pub fn preset_is_builtin(conn: &Connection, id: &str) -> DbResult<bool> {
    let builtin: Option<i64> = conn
        .query_row("SELECT builtin FROM presets WHERE id = ?1", params![id], |row| row.get(0))
        .optional()
        .map_err(|e| db_err("read builtin flag", e))?;
    Ok(builtin.unwrap_or(0) != 0)
}

pub fn presets_for_game(conn: &Connection, game_id: &str) -> DbResult<Vec<Preset>> {
    Ok(presets_all(conn)?.into_iter().filter(|preset| preset.game_id == game_id).collect())
}

/// Flattens a JSON value into dotted paths (`aim.smoothing`, `sigset[0].pattern`).
fn flatten(value: &Value, prefix: &str, out: &mut BTreeMap<String, String>) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                let path = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
                flatten(child, &path, out);
            }
        }
        Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                flatten(child, &format!("{prefix}[{index}]"), out);
            }
        }
        Value::Null => {
            out.insert(prefix.to_string(), "null".into());
        }
        Value::String(text) => {
            out.insert(prefix.to_string(), text.clone());
        }
        Value::Number(number) => {
            // JS prints 320.0 as "320"; keep the diff looking the same.
            let text = match number.as_f64() {
                Some(value) if value.is_finite() && value.fract() == 0.0 && value.abs() < 9.0e15 => {
                    format!("{}", value as i64)
                }
                _ => number.to_string(),
            };
            out.insert(prefix.to_string(), text);
        }
        other => {
            out.insert(prefix.to_string(), other.to_string());
        }
    }
}

fn diff_values(before: &Value, after: &Value) -> Vec<DiffEntry> {
    let mut old = BTreeMap::new();
    let mut new = BTreeMap::new();
    flatten(before, "", &mut old);
    flatten(after, "", &mut new);
    let mut keys: Vec<&String> = old.keys().chain(new.keys()).collect();
    keys.sort();
    keys.dedup();
    let mut diff = Vec::new();
    for key in keys {
        let a = old.get(key).cloned().unwrap_or_else(|| "—".into());
        let b = new.get(key).cloned().unwrap_or_else(|| "—".into());
        if a != b {
            diff.push(DiffEntry {
                path: key.clone(),
                before: a,
                after: b,
            });
            if diff.len() >= 80 {
                break;
            }
        }
    }
    diff
}

/// Structural validation. The UI already constrains these fields; this is the
/// authority, and it fails loud with the offending field and value.
pub fn validate_preset(preset: &Preset) -> DbResult<()> {
    let id = preset.id.trim();
    if id.len() < 2 || id.len() > 40 {
        return Err(format!("preset id '{id}' must be 2–40 characters"));
    }
    if !id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-') {
        return Err(format!(
            "preset id '{id}' must be lowercase ascii: letters, digits, '_' or '-'"
        ));
    }
    if preset.name.trim().is_empty() {
        return Err(format!("preset '{id}' needs a name"));
    }
    if preset.process.trim().is_empty() {
        return Err(format!("preset '{id}' needs a target process"));
    }
    if preset.module.trim().is_empty() {
        return Err(format!("preset '{id}' needs a module name"));
    }
    if preset.game.trim().is_empty() {
        return Err(format!("preset '{id}' needs a game title"));
    }
    let layout = &preset.layout;
    if layout.stride == 0 || layout.stride > 0x4000 {
        return Err(format!("preset '{id}': layout.stride {} is out of range 1–16384", layout.stride));
    }
    if layout.entity_count == 0 || layout.entity_count > 4096 {
        return Err(format!(
            "preset '{id}': layout.entityCount {} is out of range 1–4096",
            layout.entity_count
        ));
    }
    if layout.bone_stride < 12 || layout.bone_stride > 4096 {
        return Err(format!(
            "preset '{id}': layout.boneStride {} is out of range 12–4096",
            layout.bone_stride
        ));
    }
    let aim = &preset.aim;
    if !(0.0..=0.98).contains(&aim.smoothing) {
        return Err(format!("preset '{id}': aim.smoothing {} must be within 0–0.98", aim.smoothing));
    }
    if aim.deadzone_px < 0.0 || aim.deadzone_px > 400.0 {
        return Err(format!("preset '{id}': aim.deadzonePx {} must be within 0–400", aim.deadzone_px));
    }
    if aim.fov_px <= 0.0 || aim.fov_px > 4000.0 {
        return Err(format!("preset '{id}': aim.fovPx {} must be within 1–4000", aim.fov_px));
    }
    if aim.max_step <= 0.0 || aim.max_step > 400.0 {
        return Err(format!("preset '{id}': aim.maxStep {} must be within 1–400", aim.max_step));
    }
    if aim.predict_ms < 0.0 || aim.predict_ms > 500.0 {
        return Err(format!("preset '{id}': aim.predictMs {} must be within 0–500", aim.predict_ms));
    }
    if aim.bone.trim().is_empty() {
        return Err(format!("preset '{id}': aim.bone cannot be empty"));
    }
    if preset.output.hz < 10 || preset.output.hz > 1000 {
        return Err(format!("preset '{id}': output.hz {} must be within 10–1000", preset.output.hz));
    }
    if !preset.bones.is_empty() && !preset.bones.iter().any(|bone| bone.name == aim.bone) {
        return Err(format!(
            "preset '{id}': aim.bone '{}' is not one of the preset's bones",
            aim.bone
        ));
    }
    if preset.provider != Provider::Cv {
        if preset.sigset.is_empty() {
            return Err(format!(
                "preset '{id}': provider '{}' needs at least one signature",
                provider_name(preset.provider)
            ));
        }
        let mut ids: Vec<&str> = preset.sigset.iter().map(|sig| sig.id.as_str()).collect();
        ids.sort_unstable();
        let before = ids.len();
        ids.dedup();
        if ids.len() != before {
            return Err(format!("preset '{id}': signature ids must be unique"));
        }
        for chain in &preset.chains {
            if !preset.sigset.iter().any(|sig| sig.id == chain.signature_id) {
                return Err(format!(
                    "preset '{id}': chain '{}' references unknown signature '{}'",
                    chain.label, chain.signature_id
                ));
            }
        }
        for role in [ChainRole::EntityList, ChainRole::LocalPlayer, ChainRole::ViewMatrix] {
            if !preset.chains.iter().any(|chain| chain.role == role) {
                return Err(format!(
                    "preset '{id}': missing {} chain (provider '{}' reads memory)",
                    role.as_str(),
                    provider_name(preset.provider)
                ));
            }
        }
    }
    Ok(())
}

pub fn provider_name(provider: Provider) -> &'static str {
    match provider {
        Provider::Cv => "cv",
        Provider::Mem => "mem",
        Provider::Hybrid => "hybrid",
    }
}

/// Inserts or updates a preset and returns it with `updatedAt` refreshed and
/// the field-level diff the UI shows after saving.
pub fn preset_save(conn: &Connection, preset: &Preset) -> DbResult<PresetSaveResult> {
    validate_preset(preset)?;
    let tx = conn.unchecked_transaction().map_err(|e| db_err("begin preset save", e))?;
    let existing: Option<String> = tx
        .query_row("SELECT json FROM presets WHERE id = ?1", params![preset.id], |row| row.get(0))
        .optional()
        .map_err(|e| db_err("lookup preset", e))?;

    let mut next = preset.clone();
    next.schema_version = 1;
    let now = iso_now();
    next.updated_at = now.clone();
    if next.created_at.trim().is_empty() {
        next.created_at = now;
    }
    let new_json = serde_json::to_string(&next).map_err(|e| format!("encode preset: {e}"))?;
    let new_value: Value = serde_json::to_value(&next).map_err(|e| format!("encode preset: {e}"))?;

    let (created, diff) = match existing {
        Some(old_json) => {
            let old_value: Value = serde_json::from_str(&old_json).map_err(|e| format!("decode stored preset: {e}"))?;
            let diff = diff_values(&old_value, &new_value);
            tx.execute(
                "UPDATE presets SET game_id = ?2, updated_at = ?3, json = ?4 WHERE id = ?1",
                params![next.id, next.game_id, next.updated_at, new_json],
            )
            .map_err(|e| db_err("update preset", e))?;
            (false, diff)
        }
        None => {
            let position: i64 = tx
                .query_row("SELECT COALESCE(MAX(position), 0) + 1 FROM presets", [], |row| row.get(0))
                .map_err(|e| db_err("next preset position", e))?;
            tx.execute(
                "INSERT INTO presets(id, position, builtin, game_id, updated_at, json) VALUES (?1, ?2, 0, ?3, ?4, ?5)",
                params![next.id, position, next.game_id, next.updated_at, new_json],
            )
            .map_err(|e| db_err("insert preset", e))?;
            (true, Vec::new())
        }
    };
    tx.commit().map_err(|e| db_err("commit preset save", e))?;
    Ok(PresetSaveResult {
        preset: next,
        created,
        diff,
    })
}

/// Deletes a user preset. Built-in presets return `Ok(false)` (the UI shows
/// "built-in presets cannot be deleted"); a missing id is an error.
pub fn preset_delete(conn: &Connection, id: &str) -> DbResult<bool> {
    if !preset_exists(conn, id)? {
        return Err(format!("preset '{id}' does not exist"));
    }
    if preset_is_builtin(conn, id)? {
        return Ok(false);
    }
    let changed = conn
        .execute("DELETE FROM presets WHERE id = ?1", params![id])
        .map_err(|e| db_err("delete preset", e))?;
    Ok(changed > 0)
}

/* ------------------------------------------------------------------ */
/*  Sessions                                                           */
/* ------------------------------------------------------------------ */

fn write_session_rows(conn: &Connection, summary: &SessionSummary, logs: &[LogEntry]) -> DbResult<()> {
    let json = serde_json::to_string(summary).map_err(|e| format!("encode session: {e}"))?;
    conn.execute(
        "INSERT OR REPLACE INTO sessions(id, started_at, status, json) VALUES (?1, ?2, ?3, ?4)",
        params![summary.id, summary.started_at, summary.status, json],
    )
    .map_err(|e| db_err("write session", e))?;
    for log in logs {
        conn.execute(
            "INSERT OR REPLACE INTO session_logs(session_id, id, ts, kind, level, message, detail) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![log.session_id, log.id, log.ts, log.kind, log.level, log.message, log.detail],
        )
        .map_err(|e| db_err("write session log", e))?;
    }
    Ok(())
}

pub fn session_insert(conn: &Connection, summary: &SessionSummary) -> DbResult<()> {
    let json = serde_json::to_string(summary).map_err(|e| format!("encode session: {e}"))?;
    conn.execute(
        "INSERT OR REPLACE INTO sessions(id, started_at, status, json) VALUES (?1, ?2, ?3, ?4)",
        params![summary.id, summary.started_at, summary.status, json],
    )
    .map_err(|e| db_err("insert session", e))?;
    Ok(())
}

pub fn session_update(conn: &Connection, summary: &SessionSummary) -> DbResult<()> {
    let json = serde_json::to_string(summary).map_err(|e| format!("encode session: {e}"))?;
    conn.execute(
        "UPDATE sessions SET status = ?2, json = ?3 WHERE id = ?1",
        params![summary.id, summary.status, json],
    )
    .map_err(|e| db_err("update session", e))?;
    Ok(())
}

/// Appends one log entry with the next per-session id and returns it.
pub fn session_log_push(
    conn: &Connection,
    session_id: &str,
    kind: &str,
    level: &str,
    message: &str,
    detail: Option<&str>,
) -> DbResult<LogEntry> {
    let next_id: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(id), 0) + 1 FROM session_logs WHERE session_id = ?1",
            params![session_id],
            |row| row.get(0),
        )
        .map_err(|e| db_err("next log id", e))?;
    let entry = LogEntry {
        id: next_id,
        session_id: session_id.to_string(),
        ts: iso_now(),
        kind: kind.to_string(),
        level: level.to_string(),
        message: message.to_string(),
        detail: detail.map(str::to_string),
    };
    conn.execute(
        "INSERT INTO session_logs(session_id, id, ts, kind, level, message, detail) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![entry.session_id, entry.id, entry.ts, entry.kind, entry.level, entry.message, entry.detail],
    )
    .map_err(|e| db_err("insert session log", e))?;
    Ok(entry)
}

pub fn sessions_list(conn: &Connection) -> DbResult<Vec<SessionSummary>> {
    let mut stmt = conn
        .prepare("SELECT json FROM sessions ORDER BY started_at DESC")
        .map_err(|e| db_err("prepare sessions", e))?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|e| db_err("query sessions", e))?;
    let mut list = Vec::new();
    for row in rows {
        let json = row.map_err(|e| db_err("read session row", e))?;
        list.push(serde_json::from_str::<SessionSummary>(&json).map_err(|e| format!("decode session: {e}"))?);
    }
    Ok(list)
}

pub fn session_get(conn: &Connection, id: &str) -> DbResult<Option<SessionDetail>> {
    let json: Option<String> = conn
        .query_row("SELECT json FROM sessions WHERE id = ?1", params![id], |row| row.get(0))
        .optional()
        .map_err(|e| db_err("query session", e))?;
    let Some(json) = json else {
        return Ok(None);
    };
    let summary: SessionSummary = serde_json::from_str(&json).map_err(|e| format!("decode session: {e}"))?;
    let mut stmt = conn
        .prepare("SELECT id, session_id, ts, kind, level, message, detail FROM session_logs WHERE session_id = ?1 ORDER BY id")
        .map_err(|e| db_err("prepare session logs", e))?;
    let rows = stmt
        .query_map(params![id], |row| {
            Ok(LogEntry {
                id: row.get(0)?,
                session_id: row.get(1)?,
                ts: row.get(2)?,
                kind: row.get(3)?,
                level: row.get(4)?,
                message: row.get(5)?,
                detail: row.get(6)?,
            })
        })
        .map_err(|e| db_err("query session logs", e))?;
    let mut logs = Vec::new();
    for row in rows {
        logs.push(row.map_err(|e| db_err("read session log", e))?);
    }
    Ok(Some(SessionDetail { summary, logs }))
}

/// Deletes finished sessions beyond `keep` (newest first). Running sessions are
/// never pruned.
pub fn sessions_prune(conn: &Connection, keep: u32) -> DbResult<usize> {
    let keep = keep as i64;
    let mut stmt = conn
        .prepare("SELECT id FROM sessions WHERE status <> 'running' ORDER BY started_at DESC LIMIT -1 OFFSET ?1")
        .map_err(|e| db_err("prepare prune", e))?;
    let ids: Vec<String> = stmt
        .query_map(params![keep], |row| row.get::<_, String>(0))
        .map_err(|e| db_err("query prune", e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| db_err("read prune row", e))?;
    drop(stmt);
    let mut removed = 0usize;
    for id in ids {
        conn.execute("DELETE FROM session_logs WHERE session_id = ?1", params![id])
            .map_err(|e| db_err("delete session logs", e))?;
        removed += conn
            .execute("DELETE FROM sessions WHERE id = ?1", params![id])
            .map_err(|e| db_err("delete session", e))?;
    }
    Ok(removed)
}

/* ------------------------------------------------------------------ */
/*  Settings                                                           */
/* ------------------------------------------------------------------ */

pub fn settings_get(conn: &Connection) -> DbResult<Settings> {
    let json: Option<String> = conn
        .query_row("SELECT json FROM settings WHERE id = 1", [], |row| row.get(0))
        .optional()
        .map_err(|e| db_err("query settings", e))?;
    match json {
        Some(json) => serde_json::from_str(&json).map_err(|e| format!("decode settings: {e}")),
        None => Ok(Settings::default()),
    }
}

pub fn settings_set(conn: &Connection, settings: &Settings) -> DbResult<()> {
    let json = serde_json::to_string(settings).map_err(|e| format!("encode settings: {e}"))?;
    conn.execute(
        "INSERT INTO settings(id, json) VALUES (1, ?1) ON CONFLICT(id) DO UPDATE SET json = excluded.json",
        params![json],
    )
    .map_err(|e| db_err("write settings", e))?;
    Ok(())
}

/// Maps an engine signature resolution into the wire status.
pub fn signature_status(res: &aim_engine::SignatureResolution) -> SignatureStatus {
    SignatureStatus {
        id: res.id.clone(),
        label: res.label.clone(),
        ok: res.ok,
        address_hex: res.address.map(|value| format!("0x{value:X}")),
        match_count: i64::from(res.match_count),
        match_address_hex: res.match_address.map(|value| format!("0x{value:X}")),
        disp: res.disp,
        error: res.error.as_ref().map(|error| error.message.clone()),
    }
}

/// Maps an engine chain inspection into the wire status.
pub fn chain_status(res: &aim_engine::ChainInspection) -> ChainStatus {
    ChainStatus {
        id: res.id.clone(),
        label: res.label.clone(),
        role: res.role.as_str().to_string(),
        ok: res.ok,
        address_hex: res.address.map(|value| format!("0x{value:X}")),
        hops_hex: res.hops.iter().map(|value| format!("0x{value:X}")).collect(),
        error: res.error.as_ref().map(|error| error.message.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory_db() -> Connection {
        let conn = Connection::open_in_memory().expect("in-memory db");
        conn.execute_batch(SCHEMA).expect("schema");
        conn
    }

    #[test]
    fn seed_roundtrip_and_builtin_flags() {
        let conn = memory_db();
        let seed = crate::seed::load();
        assert!(ensure_seeded(&conn, seed).expect("seed"));
        assert!(!ensure_seeded(&conn, seed).expect("seed twice"));
        let catalog = catalog_all(&conn).expect("catalog");
        assert_eq!(catalog.len(), seed.catalog.len());
        let presets = presets_all(&conn).expect("presets");
        assert_eq!(presets.len(), seed.presets.len());
        assert!(preset_is_builtin(&conn, &presets[0].id).expect("builtin"));
        assert_eq!(catalog.iter().map(|c| c.preset_count).sum::<i64>(), presets.len() as i64);
        let sessions = sessions_list(&conn).expect("sessions");
        assert_eq!(sessions.len(), 3);
        let detail = session_get(&conn, &sessions[0].id).expect("session").expect("exists");
        assert!(!detail.logs.is_empty());
    }

    #[test]
    fn saving_a_new_preset_and_diffing_an_edit() {
        let conn = memory_db();
        let seed = crate::seed::load();
        ensure_seeded(&conn, seed).expect("seed");
        let base = presets_all(&conn).expect("presets").into_iter().find(|p| p.id == "preset_range9_default").expect("sandbox preset");
        let mut copy = base.clone();
        copy.id = "preset_user_test".into();
        copy.name = "User test".into();
        let created = preset_save(&conn, &copy).expect("create");
        assert!(created.created);
        assert!(created.diff.is_empty());
        assert!(!preset_is_builtin(&conn, "preset_user_test").expect("flag"));

        copy.aim.fov_px = 320.0;
        let edited = preset_save(&conn, &copy).expect("edit");
        assert!(!edited.created);
        assert!(edited.diff.iter().any(|entry| entry.path == "aim.fovPx" && entry.after == "320"));
        assert!(preset_delete(&conn, "preset_user_test").expect("delete"));
        assert!(!preset_delete(&conn, "preset_range9_default").expect("builtin refused"));
        assert!(preset_delete(&conn, "preset_missing").is_err());
    }

    #[test]
    fn invalid_presets_are_rejected_loudly() {
        let seed = crate::seed::load();
        let base = seed.presets.iter().find(|p| p.provider == Provider::Mem).expect("mem preset").clone();
        let mut bad = base.clone();
        bad.id = "Bad Id!".into();
        assert!(validate_preset(&bad).is_err());

        let mut no_chain = base.clone();
        no_chain.chains.retain(|chain| chain.role != ChainRole::ViewMatrix);
        assert!(validate_preset(&no_chain).is_err());

        let mut hz = base;
        hz.output.hz = 5;
        assert!(validate_preset(&hz).is_err());
    }

    #[test]
    fn pruning_keeps_the_newest_sessions() {
        let conn = memory_db();
        let seed = crate::seed::load();
        ensure_seeded(&conn, seed).expect("seed");
        let removed = sessions_prune(&conn, 1).expect("prune");
        assert_eq!(removed, 2);
        assert_eq!(sessions_list(&conn).expect("list").len(), 1);
    }

    #[test]
    fn settings_roundtrip() {
        let conn = memory_db();
        let seed = crate::seed::load();
        ensure_seeded(&conn, seed).expect("seed");
        let mut settings = settings_get(&conn).expect("get");
        settings.first_run_done = true;
        settings.active_game_id = Some("range9".into());
        settings_set(&conn, &settings).expect("set");
        let again = settings_get(&conn).expect("get again");
        assert!(again.first_run_done);
        assert_eq!(again.active_game_id.as_deref(), Some("range9"));
    }
}
