//! SQLite persistence: catalog, presets, sessions, session logs, settings.
//!
//! One connection guarded by a `Mutex` lives in `AppState`. Every function
//! below takes `&Connection` so it can run inside a transaction or a lock.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use aim_engine::{
    AimConfig, BoneDef, ChainRole, HotkeyConfig, Layout, OutputConfig, Preset, Provider, SinkKind,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

use crate::model::{
    AddGameRequest, AddGameResult, CatalogEntry, DiffEntry, LogEntry, PresetImportResult,
    PresetSaveResult, SessionDetail, SessionSummary, Settings, SignatureStatus, ChainStatus,
};
use crate::seed::SeedBundle;
use crate::time::{iso_now, uid};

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
            let dynamic_fields = chain.count_offset.is_some() || chain.max_slots.is_some();
            if dynamic_fields && chain.role != ChainRole::EntityList {
                return Err(format!(
                    "preset '{id}': chain '{}' ({}) sets countOffset/maxSlots; only the entityList chain supports a dynamic count",
                    chain.label,
                    chain.role.as_str()
                ));
            }
            if chain.count_offset.is_none() && chain.max_slots.is_some() {
                return Err(format!(
                    "preset '{id}': chain '{}' sets maxSlots without countOffset",
                    chain.label
                ));
            }
            if let Some(count_offset) = chain.count_offset {
                if !(-0x7fff_ffff..=0x7fff_ffff).contains(&count_offset) {
                    return Err(format!(
                        "preset '{id}': chain '{}' countOffset {count_offset} is out of range -2147483647–2147483647",
                        chain.label
                    ));
                }
            }
            if let Some(max_slots) = chain.max_slots {
                if max_slots == 0 || max_slots > 4096 {
                    return Err(format!(
                        "preset '{id}': chain '{}' maxSlots {max_slots} is out of range 1–4096",
                        chain.label
                    ));
                }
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
/*  Add game + import preset                                           */
/* ------------------------------------------------------------------ */

/// Covers a custom title may use, cycled by the game id byte sum. Mirrors
/// `pickCover` in the TypeScript mock; the seed-only `range9` cover is never
/// assigned to a new entry.
const COVERS: [&str; 5] = ["kestrel", "hollow", "onyx", "nightfall", "steel"];

fn pick_cover(game_id: &str) -> String {
    let index = game_id.bytes().map(|byte| byte as usize).sum::<usize>() % COVERS.len();
    COVERS[index].to_string()
}

/// Base catalog id for a custom game: `custom_` + a slug derived from the
/// executable (`Foo.exe` and `foo` share the same slug).
fn game_id_base(process: &str) -> String {
    let process = process.trim();
    let lower = process.to_ascii_lowercase();
    let stem = if lower.ends_with(".exe") { &process[..process.len() - 4] } else { process };
    let mut slug = String::new();
    for ch in stem.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.ends_with('_') {
            slug.push('_');
        }
    }
    let slug: String = slug.chars().take(28).collect();
    let slug = slug.trim_matches('_');
    let slug = if slug.is_empty() { "game" } else { slug };
    format!("custom_{slug}")
}

/// A game id is taken when it collides with a catalog id, or with any
/// preset's `gameId` or `id`: `preset_count` and preset lookups key on it.
fn game_id_taken(conn: &Connection, id: &str) -> DbResult<bool> {
    let catalog: i64 = conn
        .query_row("SELECT COUNT(*) FROM catalog WHERE id = ?1", params![id], |row| row.get(0))
        .map_err(|e| db_err("count catalog id", e))?;
    if catalog > 0 {
        return Ok(true);
    }
    let presets: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM presets WHERE game_id = ?1 OR id = ?1",
            params![id],
            |row| row.get(0),
        )
        .map_err(|e| db_err("count preset references", e))?;
    Ok(presets > 0)
}

/// `base`, else `base_2`, `base_3`, … until the id is free. The suffix is
/// appended to the full id and never truncated.
fn unique_game_id(conn: &Connection, base: &str) -> DbResult<String> {
    if !game_id_taken(conn, base)? {
        return Ok(base.to_string());
    }
    let mut suffix = 2u64;
    loop {
        let candidate = format!("{base}_{suffix}");
        if !game_id_taken(conn, &candidate)? {
            return Ok(candidate);
        }
        suffix += 1;
    }
}

fn valid_serial_port(port: &str) -> bool {
    let bytes = port.as_bytes();
    if bytes.len() < 4 || !bytes[..3].eq_ignore_ascii_case(b"COM") {
        return false;
    }
    let mut parts = port[3..].split('@');
    let digits = parts.next().unwrap_or("");
    let baud = parts.next();
    if parts.next().is_some() {
        return false;
    }
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    match baud {
        None => true,
        Some(baud) => !baud.is_empty() && baud.bytes().all(|byte| byte.is_ascii_digit()),
    }
}

fn valid_udp_port(port: &str) -> bool {
    let Some((host, port_part)) = port.rsplit_once(':') else {
        return false;
    };
    if host.is_empty()
        || !host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-')
    {
        return false;
    }
    if port_part.is_empty()
        || port_part.len() > 5
        || !port_part.bytes().all(|byte| byte.is_ascii_digit())
    {
        return false;
    }
    match port_part.parse::<u32>() {
        Ok(value) => (1..=65535).contains(&value),
        Err(_) => false,
    }
}

/// Output config for a draft preset: the user's default sink when its port
/// makes sense, else the safe virtual sink at 60 Hz.
fn output_from_settings(settings: &Settings) -> OutputConfig {
    let sink = match settings.default_sink.as_str() {
        "sendinput" => SinkKind::SendInput,
        "sendinputabsolute" | "sendinputAbsolute" | "sendinput_absolute" => SinkKind::SendInputAbsolute,
        "serial" => SinkKind::Serial,
        "udp" => SinkKind::Udp,
        _ => SinkKind::Virtual,
    };
    let port = settings.default_port.trim();
    let valid = match sink {
        SinkKind::SendInput | SinkKind::SendInputAbsolute | SinkKind::Virtual => true,
        SinkKind::Hid | SinkKind::Angle => false, // not a draft default: falls back to the virtual sink
        SinkKind::Serial => valid_serial_port(port),
        SinkKind::Udp => valid_udp_port(port),
    };
    if valid {
        OutputConfig {
            sink,
            port: port.to_string(),
            hz: settings.default_hz.clamp(30, 1000),
        }
    } else {
        OutputConfig {
            sink: SinkKind::Virtual,
            port: String::new(),
            hz: 60,
        }
    }
}

fn utc_year(iso: &str) -> DbResult<i64> {
    iso.get(..4)
        .and_then(|year| year.parse().ok())
        .ok_or_else(|| format!("parse current year from '{iso}'"))
}

/// Creates a custom catalog title and its draft preset in one transaction.
///
/// The draft is intentionally NOT passed through `validate_preset`: MEM and
/// HYBRID drafts have an empty sigset and no chains yet, which is exactly what
/// "unknown health" means in the catalog. The editor completes them later.
pub fn add_game(conn: &Connection, request: &AddGameRequest) -> DbResult<AddGameResult> {
    let name = request.name.trim();
    let process = request.process.trim();
    let module = request.module.trim();
    if name.is_empty() {
        return Err("Game name is required".to_string());
    }
    if name.chars().count() > 64 {
        return Err("Game name must be at most 64 characters".to_string());
    }
    if process.is_empty() {
        return Err("Executable is required".to_string());
    }
    if process.chars().count() > 80 {
        return Err("Executable must be at most 80 characters".to_string());
    }
    if module.is_empty() {
        return Err("Module is required".to_string());
    }
    if module.chars().count() > 80 {
        return Err("Module must be at most 80 characters".to_string());
    }
    let build = request
        .build
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("1.0.0");
    if build.chars().count() > 32 {
        return Err("Build must be at most 32 characters".to_string());
    }
    let build = build.to_string();
    let catalog_rows = catalog_all(conn)?;
    if catalog_rows
        .iter()
        .any(|entry| entry.process.trim().eq_ignore_ascii_case(process))
    {
        return Err(format!("A catalog entry already uses the executable '{process}'"));
    }

    let game_id = unique_game_id(conn, &game_id_base(process))?;
    let preset_id = uid("preset");
    let settings = settings_get(conn)?;
    let now = iso_now();
    let year = utc_year(&now)?;
    let mode = provider_name(request.provider);

    // Same cap as `preset_duplicate`: the " · Default" suffix never pushes the
    // name past 64 characters.
    let stem: String = name.chars().take(54).collect();
    let preset = Preset {
        schema_version: 1,
        id: preset_id,
        game_id: game_id.clone(),
        name: format!("{} · Default", stem.trim_end()),
        game: name.to_string(),
        build: build.clone(),
        provider: request.provider,
        process: process.to_string(),
        module: module.to_string(),
        sigset: Vec::new(),
        chains: Vec::new(),
        layout: Layout {
            stride: 0x100,
            health: 0,
            team: 4,
            spotted: 8,
            bonematrix: 16,
            bone_stride: 48,
            entity_count: 32,
        },
        bones: vec![BoneDef {
            name: "head".into(),
            index: 6,
        }],
        aim: AimConfig {
            smoothing: 0.35,
            deadzone_px: 3.0,
            fov_px: 240.0,
            max_step: 28.0,
            predict_ms: 40.0,
            bone: "head".into(),
            fov_y_deg: None,
        },
        output: output_from_settings(&settings),
        angle: None,
        hotkeys: HotkeyConfig {
            toggle: settings.hotkeys.toggle.clone(),
            panic: settings.hotkeys.panic.clone(),
            cycle_bone: settings.hotkeys.cycle_bone.clone(),
        },
        created_at: now.clone(),
        updated_at: now,
    };
    let entry = CatalogEntry {
        id: game_id,
        title: name.to_string(),
        subtitle: "Custom title · untested".into(),
        studio: "Local".into(),
        year,
        process: process.to_string(),
        module: module.to_string(),
        mode: mode.to_string(),
        anticheat: "Unknown".into(),
        build,
        cover: pick_cover(&preset.game_id),
        tags: vec!["Custom".to_string(), mode.to_uppercase()],
        signature_health: "unknown".into(),
        signature_note: Some(
            "No signatures resolved yet — test anchors in Dev tools, then verify in the preset editor."
                .to_string(),
        ),
        last_verified_at: None,
        preset_count: 1,
        simulated: false,
    };

    let tx = conn.unchecked_transaction().map_err(|e| db_err("begin add game", e))?;
    let preset_json = serde_json::to_string(&preset).map_err(|e| format!("encode preset: {e}"))?;
    let preset_position: i64 = tx
        .query_row("SELECT COALESCE(MAX(position), 0) + 1 FROM presets", [], |row| row.get(0))
        .map_err(|e| db_err("next preset position", e))?;
    tx.execute(
        "INSERT INTO presets(id, position, builtin, game_id, updated_at, json) VALUES (?1, ?2, 0, ?3, ?4, ?5)",
        params![preset.id, preset_position, preset.game_id, preset.updated_at, preset_json],
    )
    .map_err(|e| db_err("insert preset", e))?;
    let catalog_json = serde_json::to_string(&entry).map_err(|e| format!("encode catalog '{}': {e}", entry.id))?;
    let catalog_position: i64 = tx
        .query_row("SELECT COALESCE(MAX(position), 0) + 1 FROM catalog", [], |row| row.get(0))
        .map_err(|e| db_err("next catalog position", e))?;
    tx.execute(
        "INSERT INTO catalog(id, position, json) VALUES (?1, ?2, ?3)",
        params![entry.id, catalog_position, catalog_json],
    )
    .map_err(|e| db_err("insert catalog", e))?;
    tx.commit().map_err(|e| db_err("commit add game", e))?;
    Ok(AddGameResult {
        catalog: entry,
        preset,
    })
}

/// Imports a preset as a new user preset. The preset is fully validated; an
/// existing id is never overwritten (a fresh id is assigned instead). A
/// missing catalog entry for the preset's game is created on the fly, and the
/// returned catalog entry is re-read after commit so `presetCount` is real.
pub fn import_preset(conn: &Connection, mut preset: Preset) -> DbResult<PresetImportResult> {
    if preset.game_id.trim().is_empty() {
        return Err(format!("preset '{}' has no gameId", preset.id));
    }
    validate_preset(&preset)?;

    let tx = conn.unchecked_transaction().map_err(|e| db_err("begin preset import", e))?;
    let existing: Option<String> = tx
        .query_row("SELECT json FROM presets WHERE id = ?1", params![preset.id], |row| row.get(0))
        .optional()
        .map_err(|e| db_err("lookup preset", e))?;
    if existing.is_some() {
        preset.id = uid("preset");
    }
    preset.schema_version = 1;
    let now = iso_now();
    preset.created_at = now.clone();
    preset.updated_at = now.clone();
    let year = utc_year(&now)?;

    let preset_json = serde_json::to_string(&preset).map_err(|e| format!("encode preset: {e}"))?;
    let preset_position: i64 = tx
        .query_row("SELECT COALESCE(MAX(position), 0) + 1 FROM presets", [], |row| row.get(0))
        .map_err(|e| db_err("next preset position", e))?;
    tx.execute(
        "INSERT INTO presets(id, position, builtin, game_id, updated_at, json) VALUES (?1, ?2, 0, ?3, ?4, ?5)",
        params![preset.id, preset_position, preset.game_id, preset.updated_at, preset_json],
    )
    .map_err(|e| db_err("insert preset", e))?;

    let catalog_exists: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM catalog WHERE id = ?1",
            params![preset.game_id],
            |row| row.get(0),
        )
        .map_err(|e| db_err("lookup catalog entry", e))?;
    let mut catalog_created = false;
    if catalog_exists == 0 {
        let mode = provider_name(preset.provider);
        let entry = CatalogEntry {
            id: preset.game_id.clone(),
            title: preset.game.clone(),
            subtitle: "Imported preset".into(),
            studio: "Imported".into(),
            year,
            process: preset.process.clone(),
            module: preset.module.clone(),
            mode: mode.to_string(),
            anticheat: "Unknown".into(),
            build: preset.build.clone(),
            cover: pick_cover(&preset.game_id),
            tags: vec!["Imported".to_string(), mode.to_uppercase()],
            signature_health: "unknown".into(),
            signature_note: Some("Imported preset — signatures not verified yet.".into()),
            last_verified_at: None,
            preset_count: 0,
            simulated: false,
        };
        let catalog_json =
            serde_json::to_string(&entry).map_err(|e| format!("encode catalog '{}': {e}", entry.id))?;
        let catalog_position: i64 = tx
            .query_row("SELECT COALESCE(MAX(position), 0) + 1 FROM catalog", [], |row| row.get(0))
            .map_err(|e| db_err("next catalog position", e))?;
        tx.execute(
            "INSERT INTO catalog(id, position, json) VALUES (?1, ?2, ?3)",
            params![entry.id, catalog_position, catalog_json],
        )
        .map_err(|e| db_err("insert catalog", e))?;
        catalog_created = true;
    }
    tx.commit().map_err(|e| db_err("commit preset import", e))?;
    let catalog = catalog_get(conn, &preset.game_id)?
        .ok_or_else(|| format!("catalog entry '{}' missing after import", preset.game_id))?;
    Ok(PresetImportResult {
        preset,
        catalog,
        catalog_created,
    })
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
    fn dynamic_entity_list_fields_are_validated_loudly() {
        let seed = crate::seed::load();
        let base = seed
            .presets
            .iter()
            .find(|p| p.provider == Provider::Mem)
            .expect("mem preset")
            .clone();
        let entity_index = base
            .chains
            .iter()
            .position(|chain| chain.role == ChainRole::EntityList)
            .expect("entityList chain");

        // Dynamic fields on the entityList chain are valid.
        let mut ok = base.clone();
        ok.chains[entity_index].count_offset = Some(0x40);
        ok.chains[entity_index].max_slots = Some(64);
        validate_preset(&ok).expect("dynamic entityList");

        // countOffset alone is valid: maxSlots defaults to layout.entityCount.
        let mut offset_only = base.clone();
        offset_only.chains[entity_index].count_offset = Some(-8);
        validate_preset(&offset_only).expect("countOffset only");

        // maxSlots without countOffset is rejected.
        let mut no_offset = base.clone();
        no_offset.chains[entity_index].max_slots = Some(32);
        let error = validate_preset(&no_offset).expect_err("maxSlots without countOffset");
        assert!(error.contains("maxSlots without countOffset"), "{error}");

        // maxSlots out of range.
        let mut zero = base.clone();
        zero.chains[entity_index].count_offset = Some(0);
        zero.chains[entity_index].max_slots = Some(0);
        assert!(validate_preset(&zero)
            .expect_err("maxSlots 0")
            .contains("maxSlots 0 is out of range 1–4096"));

        let mut big = base.clone();
        big.chains[entity_index].count_offset = Some(0);
        big.chains[entity_index].max_slots = Some(4097);
        assert!(validate_preset(&big)
            .expect_err("maxSlots 4097")
            .contains("maxSlots 4097 is out of range 1–4096"));

        // Dynamic fields on another role are rejected.
        let mut wrong_role = base;
        let local = wrong_role
            .chains
            .iter_mut()
            .find(|chain| chain.role == ChainRole::LocalPlayer)
            .expect("localPlayer chain");
        local.count_offset = Some(0);
        assert!(validate_preset(&wrong_role)
            .expect_err("dynamic localPlayer")
            .contains("only the entityList chain supports a dynamic count"));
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

    fn add_request(name: &str, process: &str, module: &str, provider: Provider) -> AddGameRequest {
        AddGameRequest {
            name: name.into(),
            process: process.into(),
            module: module.into(),
            provider,
            build: None,
        }
    }

    fn current_year() -> i64 {
        iso_now()[..4].parse().expect("current year")
    }

    /// `CatalogEntry` has no `PartialEq`; compare its wire shape instead.
    fn catalog_json(entry: &CatalogEntry) -> Value {
        serde_json::to_value(entry).expect("encode catalog entry")
    }

    #[test]
    fn add_game_mem_returns_draft_catalog_entry_and_preset() {
        let conn = memory_db();
        let seed = crate::seed::load();
        ensure_seeded(&conn, seed).expect("seed");

        let request = add_request("  Range Nine Remake  ", "  r9remake.exe  ", " r9remake.exe ", Provider::Mem);
        let result = add_game(&conn, &request).expect("add game");

        let catalog = &result.catalog;
        assert_eq!(catalog.id, "custom_r9remake");
        assert_eq!(catalog.title, "Range Nine Remake");
        assert_eq!(catalog.process, "r9remake.exe");
        assert_eq!(catalog.module, "r9remake.exe");
        assert_eq!(catalog.mode, "mem");
        assert_eq!(catalog.subtitle, "Custom title · untested");
        assert_eq!(catalog.studio, "Local");
        assert_eq!(catalog.year, current_year());
        assert_eq!(catalog.anticheat, "Unknown");
        assert_eq!(catalog.build, "1.0.0");
        assert_eq!(catalog.cover, pick_cover("custom_r9remake"));
        assert_ne!(catalog.cover, "range9");
        assert_eq!(catalog.tags, vec!["Custom".to_string(), "MEM".to_string()]);
        assert_eq!(catalog.signature_health, "unknown");
        assert_eq!(
            catalog.signature_note.as_deref(),
            Some("No signatures resolved yet — test anchors in Dev tools, then verify in the preset editor.")
        );
        assert!(catalog.last_verified_at.is_none());
        assert_eq!(catalog.preset_count, 1);
        assert!(!catalog.simulated);

        let preset = &result.preset;
        assert!(preset.id.starts_with("preset_"));
        assert_eq!(preset.schema_version, 1);
        assert_eq!(preset.game_id, catalog.id);
        assert_eq!(preset.name, "Range Nine Remake · Default");
        assert_eq!(preset.game, "Range Nine Remake");
        assert_eq!(preset.build, "1.0.0");
        assert_eq!(preset.provider, Provider::Mem);
        assert_eq!(preset.process, "r9remake.exe");
        assert_eq!(preset.module, "r9remake.exe");
        assert!(preset.sigset.is_empty());
        assert!(preset.chains.is_empty());
        assert_eq!(preset.layout.stride, 0x100);
        assert_eq!(preset.layout.health, 0);
        assert_eq!(preset.layout.team, 4);
        assert_eq!(preset.layout.spotted, 8);
        assert_eq!(preset.layout.bonematrix, 16);
        assert_eq!(preset.layout.bone_stride, 48);
        assert_eq!(preset.layout.entity_count, 32);
        assert_eq!(preset.bones, vec![BoneDef { name: "head".into(), index: 6 }]);
        assert_eq!(preset.aim.smoothing, 0.35);
        assert_eq!(preset.aim.deadzone_px, 3.0);
        assert_eq!(preset.aim.fov_px, 240.0);
        assert_eq!(preset.aim.max_step, 28.0);
        assert_eq!(preset.aim.predict_ms, 40.0);
        assert_eq!(preset.aim.bone, "head");
        // Default settings: sendinput, empty port, 125 Hz.
        assert_eq!(
            preset.output,
            OutputConfig {
                sink: SinkKind::SendInput,
                port: String::new(),
                hz: 125,
            }
        );
        assert_eq!(
            preset.hotkeys,
            HotkeyConfig {
                toggle: "F6".into(),
                panic: "F8".into(),
                cycle_bone: "F7".into(),
            }
        );
        assert!(!preset.created_at.is_empty());
        assert_eq!(preset.created_at, preset.updated_at);

        // Both rows persisted: catalog list carries the new entry with its
        // preset count, preset list carries the draft.
        let catalog_after = catalog_all(&conn).expect("catalog");
        assert_eq!(catalog_after.len(), seed.catalog.len() + 1);
        let found = catalog_after.iter().find(|entry| entry.id == "custom_r9remake").expect("new entry");
        assert_eq!(found.preset_count, 1);
        let presets = presets_all(&conn).expect("presets");
        assert_eq!(presets.len(), seed.presets.len() + 1);
        assert!(presets.iter().any(|item| item.id == preset.id && item.game_id == catalog.id));
        assert!(!preset_is_builtin(&conn, &preset.id).expect("builtin flag"));
        assert_eq!(preset_get(&conn, &preset.id).expect("get").expect("exists"), *preset);
        assert!(preset_get(&conn, &preset.id).expect("get").expect("exists").game_id == preset.game_id);

        // MEM drafts are invalid on purpose: empty sigset/chains is what
        // "unknown health" means until the editor resolves signatures.
        let error = validate_preset(preset).expect_err("mem draft is not valid");
        assert!(error.contains("needs at least one signature"), "unexpected error: {error}");
    }

    #[test]
    fn add_game_cv_skeleton_is_a_valid_draft() {
        let conn = memory_db();
        let result = add_game(&conn, &add_request("Aim Lab", "AimLab.exe", "AimLab.exe", Provider::Cv))
            .expect("add game");

        assert_eq!(result.catalog.id, "custom_aimlab");
        assert_eq!(result.catalog.mode, "cv");
        assert_eq!(result.catalog.tags, vec!["Custom".to_string(), "CV".to_string()]);
        assert_eq!(result.catalog.cover, pick_cover("custom_aimlab"));
        assert_eq!(result.catalog.signature_health, "unknown");

        assert_eq!(result.preset.game_id, "custom_aimlab");
        assert_eq!(result.preset.provider, Provider::Cv);
        assert_eq!(result.preset.name, "Aim Lab · Default");
        assert_eq!(result.preset.game, "Aim Lab");
        assert!(result.preset.sigset.is_empty());
        assert!(result.preset.chains.is_empty());
        assert_eq!(
            result.preset.output,
            OutputConfig {
                sink: SinkKind::SendInput,
                port: String::new(),
                hz: 125,
            }
        );
        assert!(validate_preset(&result.preset).is_ok());

        let catalog = catalog_all(&conn).expect("catalog");
        assert_eq!(catalog.len(), 1);
        assert_eq!(catalog[0].preset_count, 1);
        assert_eq!(preset_get(&conn, &result.preset.id).expect("get").expect("exists"), result.preset);
    }

    #[test]
    fn add_game_stores_provided_build_and_defaults_empty_to_1_0_0() {
        let conn = memory_db();
        let seed = crate::seed::load();
        ensure_seeded(&conn, seed).expect("seed");

        // A provided build is trimmed and stored in both the draft preset and the catalog entry.
        let mut request = add_request("Range Build", "r9build.exe", "r9build.exe", Provider::Mem);
        request.build = Some("  2.7.1-beta  ".into());
        let added = add_game(&conn, &request).expect("provided build");
        assert_eq!(added.preset.build, "2.7.1-beta");
        assert_eq!(added.catalog.build, "2.7.1-beta");
        let stored_preset = preset_get(&conn, &added.preset.id).expect("get preset").expect("exists");
        assert_eq!(stored_preset.build, "2.7.1-beta");
        let stored_catalog = catalog_get(&conn, &added.catalog.id).expect("get catalog").expect("exists");
        assert_eq!(stored_catalog.build, "2.7.1-beta");

        // None and whitespace-only builds fall back to the default label.
        let none = add_request("No Build", "nobuild.exe", "nobuild.exe", Provider::Cv);
        assert!(none.build.is_none());
        let added = add_game(&conn, &none).expect("none build");
        assert_eq!(added.preset.build, "1.0.0");
        assert_eq!(added.catalog.build, "1.0.0");

        let mut blank = add_request("Blank Build", "blankbuild.exe", "blankbuild.exe", Provider::Cv);
        blank.build = Some("   ".into());
        let added = add_game(&conn, &blank).expect("blank build");
        assert_eq!(added.preset.build, "1.0.0");
        assert_eq!(added.catalog.build, "1.0.0");

        // 32 characters pass, 33 are rejected before anything is written.
        let mut edge = add_request("Edge Build", "edgebuild.exe", "edgebuild.exe", Provider::Mem);
        edge.build = Some("b".repeat(32));
        let added = add_game(&conn, &edge).expect("32 chars ok");
        assert_eq!(added.preset.build, "b".repeat(32));
        assert_eq!(added.catalog.build, "b".repeat(32));

        let mut long = add_request("Long Build", "longbuild.exe", "longbuild.exe", Provider::Mem);
        long.build = Some("b".repeat(33));
        let error = add_game(&conn, &long).expect_err("33 chars");
        assert_eq!(error, "Build must be at most 32 characters");
        assert!(catalog_get(&conn, "custom_longbuild").expect("catalog").is_none());
    }

    #[test]
    fn add_game_rejects_invalid_fields_with_exact_messages() {
        let conn = memory_db();
        let mem = Provider::Mem;

        let error = add_game(&conn, &add_request("   ", "game.exe", "game.exe", mem)).expect_err("empty name");
        assert_eq!(error, "Game name is required");
        let error = add_game(&conn, &add_request(&"x".repeat(65), "game.exe", "game.exe", mem))
            .expect_err("long name");
        assert_eq!(error, "Game name must be at most 64 characters");
        let error = add_game(&conn, &add_request("Game", "  ", "game.exe", mem)).expect_err("empty process");
        assert_eq!(error, "Executable is required");
        let error = add_game(&conn, &add_request("Game", &"p".repeat(81), "game.exe", mem))
            .expect_err("long process");
        assert_eq!(error, "Executable must be at most 80 characters");
        let error = add_game(&conn, &add_request("Game", "game.exe", "   ", mem)).expect_err("empty module");
        assert_eq!(error, "Module is required");
        let error = add_game(&conn, &add_request("Game", "game.exe", &"m".repeat(81), mem))
            .expect_err("long module");
        assert_eq!(error, "Module must be at most 80 characters");

        // Rejections write nothing.
        assert!(catalog_all(&conn).expect("catalog").is_empty());
        assert!(presets_all(&conn).expect("presets").is_empty());

        // Limits count characters, not bytes: 64 multibyte chars are accepted
        // and the preset name stem is capped at 54 chars.
        let long_name = "é".repeat(64);
        let added = add_game(&conn, &add_request(&long_name, "unicode.exe", "unicode.exe", mem))
            .expect("64 chars ok");
        assert_eq!(added.catalog.title, long_name);
        assert_eq!(added.preset.game, long_name);
        assert_eq!(added.preset.name, format!("{} · Default", "é".repeat(54)));

        let error = add_game(&conn, &add_request(&"é".repeat(65), "other.exe", "other.exe", mem))
            .expect_err("65 chars");
        assert_eq!(error, "Game name must be at most 64 characters");

        let error = add_game(&conn, &add_request("Game", &"é".repeat(81), "other.exe", mem))
            .expect_err("81 multibyte process chars");
        assert_eq!(error, "Executable must be at most 80 characters");
    }

    #[test]
    fn add_game_rejects_duplicate_executable_case_insensitively() {
        let conn = memory_db();
        let seed = crate::seed::load();
        ensure_seeded(&conn, seed).expect("seed");

        let error = add_game(&conn, &add_request("Range 9 Again", " RANGE9.EXE ", "range9.exe", Provider::Mem))
            .expect_err("duplicate of seed entry");
        assert_eq!(error, "A catalog entry already uses the executable 'RANGE9.EXE'");
        assert_eq!(catalog_all(&conn).expect("catalog").len(), seed.catalog.len());
        assert!(catalog_all(&conn).expect("catalog").iter().all(|entry| entry.id != "custom_range9"));
        assert_eq!(presets_all(&conn).expect("presets").len(), seed.presets.len());

        add_game(&conn, &add_request("Dup", "Dup.exe", "Dup.exe", Provider::Cv)).expect("first");
        let error = add_game(&conn, &add_request("Dup Two", "DUP.exe", "DUP.EXE", Provider::Cv))
            .expect_err("case-only duplicate");
        assert_eq!(error, "A catalog entry already uses the executable 'DUP.exe'");
        assert_eq!(presets_all(&conn).expect("presets").len(), seed.presets.len() + 1);
    }

    #[test]
    fn game_id_base_derives_stable_slugs() {
        assert_eq!(game_id_base("Foo.exe"), "custom_foo");
        assert_eq!(game_id_base("  Foo.EXE  "), "custom_foo");
        assert_eq!(game_id_base("foo"), "custom_foo");
        assert_eq!(game_id_base("my game!!.exe"), "custom_my_game");
        assert_eq!(game_id_base("!!!"), "custom_game");
        assert_eq!(game_id_base(".exe"), "custom_game");
        assert_eq!(game_id_base("   "), "custom_game");
        assert_eq!(game_id_base("Café.exe"), "custom_caf");
        // Slug capped at 28 chars; longer stems share the same base.
        assert_eq!(
            game_id_base("abcdefghijklmnopqrstuvwxyz12.exe"),
            "custom_abcdefghijklmnopqrstuvwxyz12"
        );
        assert_eq!(
            game_id_base("abcdefghijklmnopqrstuvwxyz1234567890.exe"),
            "custom_abcdefghijklmnopqrstuvwxyz12"
        );
        // A separator landing at the cut point is trimmed after truncation.
        assert_eq!(
            game_id_base("abcdefghijklmnopqrstuvwxyz1!.exe"),
            "custom_abcdefghijklmnopqrstuvwxyz1"
        );
    }

    #[test]
    fn add_game_suffixes_colliding_ids_without_truncating() {
        let conn = memory_db();
        // "foo.exe", "foo" and "foo!!" are distinct executables sharing one slug.
        let first = add_game(&conn, &add_request("Foo", "foo.exe", "foo.exe", Provider::Cv)).expect("first");
        let second = add_game(&conn, &add_request("Foo bare", "foo", "foo", Provider::Cv)).expect("second");
        let third = add_game(&conn, &add_request("Foo bang", "foo!!", "foo!!", Provider::Cv)).expect("third");
        assert_eq!(first.catalog.id, "custom_foo");
        assert_eq!(second.catalog.id, "custom_foo_2");
        assert_eq!(third.catalog.id, "custom_foo_3");
        assert_eq!(second.preset.game_id, "custom_foo_2");
        assert_eq!(third.preset.game_id, "custom_foo_3");
        assert_eq!(unique_game_id(&conn, "custom_foo").expect("unique"), "custom_foo_4");

        // The suffix is appended to the full base, never truncated.
        let long_a = add_game(&conn, &add_request("Long A", "abcdefghijklmnopqrstuvwxyz12.exe", "m", Provider::Cv))
            .expect("long a");
        let long_b = add_game(&conn, &add_request("Long B", "abcdefghijklmnopqrstuvwxyz1234567890.exe", "m", Provider::Cv))
            .expect("long b");
        assert_eq!(long_a.catalog.id, "custom_abcdefghijklmnopqrstuvwxyz12");
        assert_eq!(long_b.catalog.id, "custom_abcdefghijklmnopqrstuvwxyz12_2");
        assert_eq!(long_b.preset.game_id, "custom_abcdefghijklmnopqrstuvwxyz12_2");

        let catalog = catalog_all(&conn).expect("catalog");
        let ids: Vec<&str> = catalog.iter().map(|entry| entry.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "custom_foo",
                "custom_foo_2",
                "custom_foo_3",
                "custom_abcdefghijklmnopqrstuvwxyz12",
                "custom_abcdefghijklmnopqrstuvwxyz12_2",
            ]
        );
        assert_eq!(catalog.iter().map(|entry| entry.preset_count).sum::<i64>(), 5);
    }

    #[test]
    fn unique_game_id_avoids_preset_ids_and_game_ids() {
        let conn = memory_db();
        let seed = crate::seed::load();
        ensure_seeded(&conn, seed).expect("seed");

        // A preset whose id equals the candidate game id blocks it.
        let mut by_id = seed.presets.iter().find(|p| p.id == "preset_range9_default").expect("range9 preset").clone();
        by_id.id = "custom_shared".into();
        preset_save(&conn, &by_id).expect("save preset with colliding id");
        assert_eq!(unique_game_id(&conn, "custom_shared").expect("unique"), "custom_shared_2");
        assert_eq!(unique_game_id(&conn, "custom_shared_2").expect("free"), "custom_shared_2");

        // A preset whose gameId equals the candidate game id blocks it too.
        let mut by_game = seed.presets.iter().find(|p| p.id == "preset_kestrel_head").expect("kestrel preset").clone();
        by_game.id = "preset_shared_game".into();
        by_game.game_id = "custom_sharedgame".into();
        preset_save(&conn, &by_game).expect("save preset with colliding game id");
        assert_eq!(unique_game_id(&conn, "custom_sharedgame").expect("unique"), "custom_sharedgame_2");

        // add_game goes through the same uniqueness check.
        let added = add_game(&conn, &add_request("Shared", "shared.exe", "shared.exe", Provider::Cv))
            .expect("add game");
        assert_eq!(added.catalog.id, "custom_shared_2");
        assert_eq!(added.preset.game_id, "custom_shared_2");
    }

    #[test]
    fn output_from_settings_falls_back_to_virtual_on_bad_ports() {
        let base = Settings::default();
        assert_eq!(
            output_from_settings(&base),
            OutputConfig {
                sink: SinkKind::SendInput,
                port: String::new(),
                hz: 125,
            }
        );

        let mut settings = base.clone();
        settings.default_sink = "serial".into();
        settings.default_port = "  COM3  ".into();
        assert_eq!(
            output_from_settings(&settings),
            OutputConfig {
                sink: SinkKind::Serial,
                port: "COM3".into(),
                hz: 125,
            }
        );
        settings.default_port = "com4@115200".into();
        assert_eq!(
            output_from_settings(&settings),
            OutputConfig {
                sink: SinkKind::Serial,
                port: "com4@115200".into(),
                hz: 125,
            }
        );
        for bad in ["", "COM", "COMx", "COM3@", "COM3@fast", "COM3@115200@2", "COM-3"] {
            settings.default_port = bad.into();
            assert_eq!(
                output_from_settings(&settings),
                OutputConfig {
                    sink: SinkKind::Virtual,
                    port: String::new(),
                    hz: 60,
                },
                "serial port {bad:?} must fall back"
            );
        }

        settings.default_sink = "udp".into();
        settings.default_port = " 127.0.0.1:27015 ".into();
        settings.default_hz = 1000;
        assert_eq!(
            output_from_settings(&settings),
            OutputConfig {
                sink: SinkKind::Udp,
                port: "127.0.0.1:27015".into(),
                hz: 1000,
            }
        );
        settings.default_port = "localhost:1234".into();
        assert_eq!(
            output_from_settings(&settings),
            OutputConfig {
                sink: SinkKind::Udp,
                port: "localhost:1234".into(),
                hz: 1000,
            }
        );
        for bad in [
            "127.0.0.1",
            ":27015",
            "host:0",
            "host:65536",
            "host:123456",
            "host:12345x",
            "bad host:80",
            "http://a:80",
            "host:",
        ] {
            settings.default_port = bad.into();
            assert_eq!(
                output_from_settings(&settings),
                OutputConfig {
                    sink: SinkKind::Virtual,
                    port: String::new(),
                    hz: 60,
                },
                "udp port {bad:?} must fall back"
            );
        }

        // Hz is clamped on a valid sink and ignored by the fallback.
        settings.default_sink = "sendinput".into();
        settings.default_port = String::new();
        settings.default_hz = 5;
        assert_eq!(
            output_from_settings(&settings),
            OutputConfig {
                sink: SinkKind::SendInput,
                port: String::new(),
                hz: 30,
            }
        );
        settings.default_hz = 5000;
        assert_eq!(
            output_from_settings(&settings),
            OutputConfig {
                sink: SinkKind::SendInput,
                port: String::new(),
                hz: 1000,
            }
        );
        settings.default_sink = "serial".into();
        settings.default_port = "nope".into();
        assert_eq!(
            output_from_settings(&settings),
            OutputConfig {
                sink: SinkKind::Virtual,
                port: String::new(),
                hz: 60,
            }
        );

        // Unknown sink names map to the virtual sink (port and clamped hz kept).
        settings.default_sink = "bogus".into();
        settings.default_port = "ignored".into();
        settings.default_hz = 240;
        assert_eq!(
            output_from_settings(&settings),
            OutputConfig {
                sink: SinkKind::Virtual,
                port: "ignored".into(),
                hz: 240,
            }
        );
    }

    #[test]
    fn import_preset_creates_missing_catalog_entry_and_fresh_ids() {
        let conn = memory_db();
        let seed = crate::seed::load();
        ensure_seeded(&conn, seed).expect("seed");
        let before_catalog = catalog_all(&conn).expect("catalog");
        let before_presets = presets_all(&conn).expect("presets");

        let source = seed.presets.iter().find(|p| p.id == "preset_kestrel_head").expect("kestrel preset");
        let mut incoming = source.clone();
        incoming.id = "preset_imported_new".into();
        incoming.game_id = "custom_imported".into();
        incoming.game = "Imported World".into();
        incoming.name = "Imported World · Default".into();
        incoming.process = "imported.exe".into();
        incoming.module = "imported.exe".into();
        // Stale document fields must be replaced on import.
        incoming.schema_version = 7;
        incoming.created_at = "1999-01-01T00:00:00.000Z".into();
        incoming.updated_at = "1999-01-01T00:00:00.000Z".into();

        let imported = import_preset(&conn, incoming.clone()).expect("import");
        assert!(imported.catalog_created);
        assert_eq!(imported.preset.id, "preset_imported_new");
        assert_eq!(imported.preset.game_id, "custom_imported");
        assert_eq!(imported.preset.schema_version, 1);
        assert_ne!(imported.preset.created_at, "1999-01-01T00:00:00.000Z");
        assert_eq!(imported.preset.created_at, imported.preset.updated_at);
        assert_eq!(imported.preset.name, "Imported World · Default");

        let catalog = &imported.catalog;
        assert_eq!(catalog.id, "custom_imported");
        assert_eq!(catalog.title, "Imported World");
        assert_eq!(catalog.subtitle, "Imported preset");
        assert_eq!(catalog.studio, "Imported");
        assert_eq!(catalog.year, current_year());
        assert_eq!(catalog.process, "imported.exe");
        assert_eq!(catalog.module, "imported.exe");
        assert_eq!(catalog.mode, "mem");
        assert_eq!(catalog.anticheat, "Unknown");
        assert_eq!(catalog.build, incoming.build);
        assert_eq!(catalog.cover, pick_cover("custom_imported"));
        assert_ne!(catalog.cover, "range9");
        assert_eq!(catalog.tags, vec!["Imported".to_string(), "MEM".to_string()]);
        assert_eq!(catalog.signature_health, "unknown");
        assert_eq!(
            catalog.signature_note.as_deref(),
            Some("Imported preset — signatures not verified yet.")
        );
        assert!(catalog.last_verified_at.is_none());
        assert_eq!(catalog.preset_count, 1);
        assert!(!catalog.simulated);
        let stored = catalog_get(&conn, "custom_imported").expect("lookup").expect("exists");
        assert_eq!(catalog_json(&stored), catalog_json(catalog));
        assert_eq!(catalog_all(&conn).expect("catalog").len(), before_catalog.len() + 1);
        assert_eq!(presets_all(&conn).expect("presets").len(), before_presets.len() + 1);
        assert!(presets_all(&conn).expect("presets").iter().any(|p| p.id == "preset_imported_new"));
        assert!(!preset_is_builtin(&conn, "preset_imported_new").expect("builtin"));

        // Importing the same document again never overwrites: fresh id, the
        // original row stays byte-for-byte the same, preset count grows.
        let again = import_preset(&conn, incoming).expect("import again");
        assert_ne!(again.preset.id, "preset_imported_new");
        assert!(again.preset.id.starts_with("preset_"));
        assert!(!again.catalog_created);
        assert_eq!(again.catalog.id, "custom_imported");
        assert_eq!(again.catalog.preset_count, 2);
        assert_eq!(
            preset_get(&conn, "preset_imported_new").expect("get").expect("kept"),
            imported.preset
        );
        assert_eq!(
            preset_get(&conn, &again.preset.id).expect("get").expect("fresh"),
            again.preset
        );
        assert_eq!(presets_all(&conn).expect("presets").len(), before_presets.len() + 2);
    }

    #[test]
    fn import_preset_keeps_existing_catalog_and_counts_presets() {
        let conn = memory_db();
        let seed = crate::seed::load();
        ensure_seeded(&conn, seed).expect("seed");
        let before = catalog_get(&conn, "range9").expect("catalog").expect("range9");
        assert_eq!(before.preset_count, 1);

        let mut incoming = seed
            .presets
            .iter()
            .find(|p| p.id == "preset_range9_default")
            .expect("range9 preset")
            .clone();
        incoming.id = "preset_range9_import".into();
        incoming.name = "Range 9 · Imported".into();

        let imported = import_preset(&conn, incoming).expect("import");
        assert!(!imported.catalog_created);
        assert_eq!(imported.catalog.id, "range9");
        assert_eq!(imported.catalog.preset_count, 2);
        let mut expected = before.clone();
        expected.preset_count = 2;
        assert_eq!(catalog_json(&imported.catalog), catalog_json(&expected));
        assert_eq!(
            preset_get(&conn, "preset_range9_import").expect("get").expect("exists"),
            imported.preset
        );
        assert!(!preset_is_builtin(&conn, "preset_range9_import").expect("builtin"));
        assert_eq!(catalog_all(&conn).expect("catalog").len(), seed.catalog.len());
        assert_eq!(presets_all(&conn).expect("presets").len(), seed.presets.len() + 1);

        // Importing under an existing built-in id never overwrites that preset.
        let mut hijack = seed
            .presets
            .iter()
            .find(|p| p.id == "preset_range9_default")
            .expect("range9 preset")
            .clone();
        hijack.name = "Hijacked".into();
        let renamed = import_preset(&conn, hijack).expect("import under existing id");
        assert_ne!(renamed.preset.id, "preset_range9_default");
        assert_eq!(renamed.preset.name, "Hijacked");
        assert!(!renamed.catalog_created);
        assert_eq!(renamed.catalog.preset_count, 3);
        let original = preset_get(&conn, "preset_range9_default").expect("get").expect("exists");
        assert_eq!(original.name, "Range 9 · Default");
        assert_eq!(original.updated_at, seed.presets.iter().find(|p| p.id == "preset_range9_default").expect("seed preset").updated_at);
        assert!(preset_is_builtin(&conn, "preset_range9_default").expect("builtin"));
        assert_eq!(presets_all(&conn).expect("presets").len(), seed.presets.len() + 2);
    }

    #[test]
    fn import_preset_rejects_invalid_presets_and_missing_game_id() {
        let conn = memory_db();
        let seed = crate::seed::load();
        ensure_seeded(&conn, seed).expect("seed");
        let before_presets = presets_all(&conn).expect("presets");
        let before_catalog = catalog_all(&conn).expect("catalog");

        let base = seed
            .presets
            .iter()
            .find(|p| p.id == "preset_range9_default")
            .expect("range9 preset")
            .clone();

        // MEM preset without its viewMatrix chain is structurally invalid.
        let mut no_view = base.clone();
        no_view.id = "preset_import_broken".into();
        no_view.chains.retain(|chain| chain.role != ChainRole::ViewMatrix);
        let error = import_preset(&conn, no_view).expect_err("invalid preset");
        assert!(error.contains("missing viewMatrix chain"), "unexpected error: {error}");

        // Out-of-range output hz is invalid too (full validation, no drafts).
        let mut bad_hz = base;
        bad_hz.id = "preset_import_bad_hz".into();
        bad_hz.output.hz = 5;
        assert!(import_preset(&conn, bad_hz).expect_err("bad hz").contains("output.hz"));

        // Empty gameId fails before validation even looks at the rest.
        let mut no_game = seed
            .presets
            .iter()
            .find(|p| p.id == "preset_kestrel_head")
            .expect("kestrel preset")
            .clone();
        no_game.id = "preset_import_nogame".into();
        no_game.game_id = "   ".into();
        let error = import_preset(&conn, no_game).expect_err("no gameId");
        assert_eq!(error, "preset 'preset_import_nogame' has no gameId");

        // Nothing was written by any rejected import.
        assert_eq!(presets_all(&conn).expect("presets").len(), before_presets.len());
        assert_eq!(catalog_all(&conn).expect("catalog").len(), before_catalog.len());
        assert!(preset_get(&conn, "preset_import_broken").expect("get").is_none());
        assert!(preset_get(&conn, "preset_import_bad_hz").expect("get").is_none());
        assert!(preset_get(&conn, "preset_import_nogame").expect("get").is_none());
    }

    #[test]
    fn pick_cover_is_deterministic_and_never_range9() {
        assert_eq!(COVERS.len(), 5);
        assert!(!COVERS.contains(&"range9"));
        assert_eq!(pick_cover("range9"), "onyx");
        assert_eq!(pick_cover("custom_testgame"), "kestrel");
        for id in [
            "",
            "a",
            "range9",
            "kestrel",
            "custom_foo",
            "custom_aimlab",
            "custom_abcdefghijklmnopqrstuvwxyz12_2",
            "jogo_çã",
        ] {
            let first = pick_cover(id);
            assert_eq!(first, pick_cover(id), "stable for {id:?}");
            assert!(COVERS.contains(&first.as_str()), "{first} must be one of the custom covers");
            assert_ne!(first, "range9");
            let expected = COVERS[id.bytes().map(|byte| byte as usize).sum::<usize>() % 5];
            assert_eq!(first, expected, "byte-sum rule for {id:?}");
        }
        // Different ids spread across all five covers.
        let mut seen = std::collections::BTreeSet::new();
        for n in 0..50 {
            assert!(COVERS.contains(&pick_cover(&format!("custom_game_{n}")).as_str()));
            seen.insert(pick_cover(&format!("custom_game_{n}")));
        }
        assert_eq!(seen.len(), 5);
    }
}
