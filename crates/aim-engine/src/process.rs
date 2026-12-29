//! Process enumeration and lookup through a Toolhelp snapshot.
//!
//! `exe` is always an empty string: the engine only needs the executable
//! name (`szExeFile`) to find a process, so it skips
//! `QueryFullProcessImageNameW`. This keeps the snapshot to a single API.

use serde::Serialize;

use crate::error::{EngineError, EngineResult, ErrorCode};

/// One running process.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessEntry {
    /// Process id.
    pub pid: u32,
    /// Executable name reported by the Toolhelp snapshot (`range9.exe`).
    pub name: String,
    /// Full executable path. Always empty for now (see module docs).
    pub exe: String,
}

/// Lists running processes, skipping pid 0 and 4, sorted by lowercase name
/// and then by pid.
#[cfg(windows)]
pub fn list_processes() -> EngineResult<Vec<ProcessEntry>> {
    let entries = crate::winapi::snapshot_processes().map_err(|code| {
        EngineError::new(
            ErrorCode::ProcessAttachFailed,
            format!("failed to enumerate processes with a Toolhelp snapshot: os error {code}"),
        )
    })?;
    let mut out: Vec<ProcessEntry> = entries
        .into_iter()
        .filter(|(pid, _)| *pid != 0 && *pid != 4)
        .map(|(pid, name)| ProcessEntry {
            pid,
            name,
            exe: String::new(),
        })
        .collect();
    out.sort_by_cached_key(|entry| (entry.name.to_lowercase(), entry.pid));
    Ok(out)
}

/// Non-Windows stub: always `Unsupported`.
#[cfg(not(windows))]
pub fn list_processes() -> EngineResult<Vec<ProcessEntry>> {
    Err(EngineError::unsupported("process enumeration"))
}

/// Finds a running process by executable name.
///
/// Matching is case-insensitive; when `name` does not end with `.exe`,
/// `name + ".exe"` is accepted as well. When several processes match, the
/// lowest pid wins. Not found → [`ErrorCode::ProcessNotFound`] naming the
/// requested process.
pub fn find_process(name: &str) -> EngineResult<ProcessEntry> {
    let target = name.trim().to_lowercase();
    if target.is_empty() {
        return Err(EngineError::new(
            ErrorCode::ProcessNotFound,
            "process name is empty",
        ));
    }
    let mut candidates = vec![target.clone()];
    if !target.ends_with(".exe") {
        candidates.push(format!("{target}.exe"));
    }
    let mut best: Option<ProcessEntry> = None;
    for entry in list_processes()? {
        let lower = entry.name.to_lowercase();
        if !candidates.iter().any(|candidate| *candidate == lower) {
            continue;
        }
        let replace = match &best {
            Some(current) => entry.pid < current.pid,
            None => true,
        };
        if replace {
            best = Some(entry);
        }
    }
    best.ok_or_else(|| {
        EngineError::new(
            ErrorCode::ProcessNotFound,
            format!("process '{name}' not found"),
        )
    })
}
