//! Background watcher: diffs visible game windows against the catalog every 2 s
//! and pushes `watch://game` events; closes the run when the attached game's
//! window disappears.

use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::engine::{emit_event, Command, Ctx};
use crate::{db, fields};

/// One visible game window (process image name when readable, else title).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningGame {
    pub pid: u32,
    pub process: String,
    pub window_title: String,
}

/// One catalog game for watcher matching.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameInfo {
    pub game_id: String,
    pub title: String,
    pub process: String,
}

/// Pushed on `watch://game`; `kind` is `detected`, `running` or `closed`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchEvent {
    pub kind: String,
    pub game_id: Option<String>,
    pub pid: Option<u32>,
    pub process: Option<String>,
}

/// Pure diff: new pids become `detected`, the attached pid heartbeats as
/// `running`, disappeared pids become `closed`.
pub fn diff_runs(
    previous: &[RunningGame],
    current: &[RunningGame],
    catalog: &[GameInfo],
    running_pid: Option<u32>,
) -> Vec<WatchEvent> {
    let mut events = Vec::new();
    let was: std::collections::HashSet<u32> = previous.iter().map(|g| g.pid).collect();
    for game in current {
        if !was.contains(&game.pid) {
            events.push(WatchEvent {
                kind: "detected".to_string(),
                game_id: catalog_game_id(catalog, &game.process),
                pid: Some(game.pid),
                process: Some(game.process.clone()),
            });
        }
    }
    if let Some(pid) = running_pid {
        if let Some(game) = current.iter().find(|g| g.pid == pid) {
            events.push(WatchEvent {
                kind: "running".to_string(),
                game_id: catalog_game_id(catalog, &game.process),
                pid: Some(pid),
                process: Some(game.process.clone()),
            });
        }
    }
    let now: std::collections::HashSet<u32> = current.iter().map(|g| g.pid).collect();
    for game in previous {
        if !now.contains(&game.pid) {
            events.push(WatchEvent {
                kind: "closed".to_string(),
                game_id: catalog_game_id(catalog, &game.process),
                pid: Some(game.pid),
                process: Some(game.process.clone()),
            });
        }
    }
    events
}

fn catalog_game_id(catalog: &[GameInfo], process: &str) -> Option<String> {
    let needle = process.to_lowercase();
    catalog
        .iter()
        .find(|g| g.process.to_lowercase() == needle)
        .map(|g| g.game_id.clone())
}

/// Catalog games from the database plus every dumped manifest in the dumps
/// directory.
fn load_catalog(ctx: &Ctx) -> Vec<GameInfo> {
    let mut games: Vec<GameInfo> = Vec::new();
    if let Ok(conn) = ctx.db.lock() {
        if let Ok(entries) = db::catalog_all(&conn) {
            for entry in entries {
                games.push(GameInfo {
                    game_id: entry.id,
                    title: entry.title,
                    process: entry.process,
                });
            }
        }
    }
    if let Ok(read_dir) = std::fs::read_dir(fields::dumps_dir(&ctx.data_dir)) {
        for entry in read_dir.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let Ok(manifest) = serde_json::from_str::<aim_engine::fieldmap::Manifest>(&text) else {
                continue;
            };
            for m in manifest.entries {
                games.push(GameInfo {
                    game_id: m.game.clone(),
                    title: m.game.clone(),
                    process: m.process.clone(),
                });
            }
        }
    }
    games
}

/// Visible top-level windows with a title, deduplicated by pid.
pub fn list_visible_games() -> Vec<RunningGame> {
    #[cfg(windows)]
    return list_visible_games_win();
    #[cfg(not(windows))]
    return Vec::new();
}

#[cfg(windows)]
fn list_visible_games_win() -> Vec<RunningGame> {
    use std::cell::RefCell;
    thread_local! {
        static COLLECTED: RefCell<Vec<RunningGame>> = const { RefCell::new(Vec::new()) };
    }
    unsafe extern "system" {
        fn EnumWindows(
            enum_proc: Option<unsafe extern "system" fn(isize, isize) -> i32>,
            lparam: isize,
        ) -> i32;
        fn IsWindowVisible(hwnd: isize) -> i32;
        fn GetWindowTextW(hwnd: isize, text: *mut u16, max_count: i32) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    }
    COLLECTED.with(|collected| {
        collected.borrow_mut().clear();
        unsafe extern "system" fn callback(hwnd: isize, _: isize) -> i32 {
            // SAFETY: `hwnd` comes from EnumWindows and is a valid window handle.
            unsafe {
                if IsWindowVisible(hwnd) == 0 {
                    return 1;
                }
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, &mut pid);
                if pid == 0 {
                    return 1;
                }
                let mut title = [0u16; 512];
                let len = GetWindowTextW(hwnd, title.as_mut_ptr(), 511);
                let title = if len > 0 {
                    String::from_utf16_lossy(&title[..len as usize])
                } else {
                    String::new()
                };
                let process = process_image_name(pid).unwrap_or_else(|| title.clone());
                COLLECTED.with(|collected| {
                    let mut guard = collected.borrow_mut();
                    if !guard.iter().any(|g| g.pid == pid) {
                        guard.push(RunningGame {
                            pid,
                            process,
                            window_title: title,
                        });
                    }
                });
                1
            }
        }
        // SAFETY: `callback` is a valid EnumWindows procedure with a null lparam.
        unsafe {
            EnumWindows(Some(callback), 0);
        }
        COLLECTED.with(|collected| collected.borrow().clone())
    })
}

#[cfg(windows)]
fn process_image_name(pid: u32) -> Option<String> {
    unsafe extern "system" {
        fn OpenProcess(desired: u32, inherit: i32, pid: u32) -> usize;
        fn QueryFullProcessImageNameW(
            handle: usize,
            flags: u32,
            name: *mut u16,
            size: *mut u32,
        ) -> i32;
        fn CloseHandle(handle: usize) -> i32;
    }
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x0800;
    // SAFETY: `pid` is a live process id; the handle is owned and closed below.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle == 0 {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        if ok == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize])
            .trim_end_matches('\0')
            .to_string();
        Some(
            full.rsplit(['\\', '/'])
                .next()
                .unwrap_or(&full)
                .to_string(),
        )
    }
}

#[cfg(not(windows))]
fn process_image_name(_pid: u32) -> Option<String> {
    None
}

/// Watch cadence.
pub const WATCH_INTERVAL: Duration = Duration::from_secs(2);

pub fn spawn(ctx: Ctx, tx: Sender<Command>) {
    std::thread::Builder::new()
        .name("aimforge-watch".to_string())
        .spawn(move || {
            let mut previous: Vec<RunningGame> = Vec::new();
            loop {
                if ctx.shutdown.load(Ordering::Relaxed) {
                    break;
                }
                let catalog = load_catalog(&ctx);
                let current = list_visible_games();
                let running_pid = ctx.status().pid;
                for event in diff_runs(&previous, &current, &catalog, running_pid) {
                    emit_event(&ctx.events, "watch://game", &event);
                }
                if let Some(pid) = running_pid {
                    if !current.iter().any(|g| g.pid == pid) {
                        let (reply_tx, reply_rx) = std::sync::mpsc::sync_channel(1);
                        let _ = tx.send(Command::CloseGame { reply: reply_tx });
                        let _ = reply_rx.recv();
                    }
                }
                previous = current;
                std::thread::sleep(WATCH_INTERVAL);
            }
        })
        .expect("spawn aimforge-watch");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(pid: u32, process: &str) -> RunningGame {
        RunningGame {
            pid,
            process: process.to_string(),
            window_title: String::new(),
        }
    }

    fn info(process: &str, game_id: &str) -> GameInfo {
        GameInfo {
            game_id: game_id.to_string(),
            title: game_id.to_string(),
            process: process.to_string(),
        }
    }

    #[test]
    fn new_process_is_detected_with_catalog_match() {
        let catalog = vec![info("Arena.exe", "arena-demo")];
        let events = diff_runs(&[], &[game(10, "Arena.exe")], &catalog, None);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, "detected");
        assert_eq!(events[0].game_id.as_deref(), Some("arena-demo"));
    }

    #[test]
    fn attached_process_heartbeats_running() {
        let catalog = vec![info("Arena.exe", "arena-demo")];
        let events = diff_runs(
            &[game(10, "Arena.exe")],
            &[game(10, "Arena.exe")],
            &catalog,
            Some(10),
        );
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, "running");
        assert_eq!(events[0].pid, Some(10));
    }

    #[test]
    fn gone_process_closes() {
        let catalog = vec![info("Arena.exe", "arena-demo")];
        let events = diff_runs(&[game(10, "Arena.exe")], &[], &catalog, None);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, "closed");
        assert_eq!(events[0].pid, Some(10));
    }

    #[test]
    fn process_match_is_case_insensitive() {
        let catalog = vec![info("arena.exe", "arena-demo")];
        let events = diff_runs(&[], &[game(10, "ARENA.EXE")], &catalog, None);
        assert_eq!(events[0].game_id.as_deref(), Some("arena-demo"));
    }

    #[test]
    fn unknown_process_detected_without_game_id() {
        let events = diff_runs(&[], &[game(20, "Unknown.exe")], &[], None);
        assert_eq!(events[0].kind, "detected");
        assert_eq!(events[0].game_id, None);
    }
}
