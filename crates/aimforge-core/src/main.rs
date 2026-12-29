//! `aimforge-core` — line-delimited JSON-RPC over stdio.
//!
//! Request  (stdin):  {"jsonrpc":"2.0","id":1,"method":"bootstrap","params":{}}
//! Response (stdout): {"jsonrpc":"2.0","id":1,"result":{…}}
//!                    {"jsonrpc":"2.0","id":1,"error":"…"}
//! Event    (stdout): {"jsonrpc":"2.0","method":"event","params":{"name":"engine://telemetry","payload":{…}}}
//!
//! Each request runs on its own thread so blocking calls (scans, engine start,
//! pointer scan) never stall telemetry events or concurrent status polls. All
//! stdout writes go through one mutex so a line is never interleaved.
//!
//! Flags: `--data-dir <path>` (default `%APPDATA%\com.aimforge.desktop`),
//! `--version`.

use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use aimforge_core::engine::EventSink;
use aimforge_core::Core;
use serde_json::{json, Value};

type Out = Arc<Mutex<BufWriter<io::Stdout>>>;

fn write_line(out: &Out, line: &str) {
    let mut guard = match out.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let _ = writeln!(guard, "{line}");
    let _ = guard.flush();
}

fn default_data_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        if !appdata.trim().is_empty() {
            return PathBuf::from(appdata).join("com.aimforge.desktop");
        }
    }
    PathBuf::from(".aimforge-data")
}

fn parse_args() -> Result<(PathBuf, bool), String> {
    let mut data_dir: Option<PathBuf> = None;
    let mut version = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--version" | "-V" => version = true,
            "--data-dir" => {
                let value = args.next().ok_or_else(|| "--data-dir needs a path".to_string())?;
                data_dir = Some(PathBuf::from(value));
            }
            other if other.starts_with("--data-dir=") => {
                data_dir = Some(PathBuf::from(&other["--data-dir=".len()..]));
            }
            other => return Err(format!("unknown argument '{other}' (usage: aimforge-core [--data-dir <path>] [--version])")),
        }
    }
    Ok((data_dir.unwrap_or_else(default_data_dir), version))
}

fn main() {
    let (data_dir, version) = match parse_args() {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("[aimforge-core] {message}");
            std::process::exit(2);
        }
    };
    if version {
        println!("aimforge-core {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    let out: Out = Arc::new(Mutex::new(BufWriter::new(io::stdout())));
    let event_out = out.clone();
    let events: EventSink = Arc::new(move |name: &str, payload: Value| {
        let line = json!({
            "jsonrpc": "2.0",
            "method": "event",
            "params": { "name": name, "payload": payload },
        });
        if let Ok(text) = serde_json::to_string(&line) {
            write_line(&event_out, &text);
        }
    });

    let core = match Core::open(&data_dir, events) {
        Ok(core) => Arc::new(core),
        Err(message) => {
            eprintln!("[aimforge-core] fatal: {message}");
            std::process::exit(1);
        }
    };
    eprintln!(
        "[aimforge-core] ready — data dir {}, pid {}",
        data_dir.display(),
        std::process::id()
    );

    let stdin = io::stdin();
    let mut reader = BufReader::new(stdin.lock());
    let mut buffer = String::new();
    loop {
        buffer.clear();
        match reader.read_line(&mut buffer) {
            Ok(0) => break,
            Ok(_) => {}
            Err(error) => {
                eprintln!("[aimforge-core] stdin read failed: {error}");
                break;
            }
        }
        let line = buffer.trim();
        if line.is_empty() {
            continue;
        }
        let request: Value = match serde_json::from_str(line) {
            Ok(request) => request,
            Err(error) => {
                eprintln!("[aimforge-core] invalid request line: {error}");
                write_line(
                    &out,
                    &json!({ "jsonrpc": "2.0", "id": Value::Null, "error": format!("invalid request: {error}") }).to_string(),
                );
                continue;
            }
        };
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let method = match request.get("method").and_then(Value::as_str) {
            Some(method) if !method.is_empty() => method.to_string(),
            _ => {
                write_line(
                    &out,
                    &json!({ "jsonrpc": "2.0", "id": id, "error": "request has no method" }).to_string(),
                );
                continue;
            }
        };
        let params = request.get("params").cloned().unwrap_or(Value::Null);
        let core = core.clone();
        let out_for_thread = out.clone();
        let spawned = std::thread::Builder::new()
            .name(format!("rpc-{method}"))
            .spawn(move || {
                let response = match core.invoke(&method, &params) {
                    Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
                    Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error }),
                };
                if let Ok(text) = serde_json::to_string(&response) {
                    write_line(&out_for_thread, &text);
                }
            });
        if let Err(error) = spawned {
            eprintln!("[aimforge-core] could not spawn request thread: {error}");
            write_line(
                &out,
                &json!({ "jsonrpc": "2.0", "id": Value::Null, "error": format!("spawn failed: {error}") }).to_string(),
            );
        }
    }

    // Electron closed stdin (quit or crash): flush the active session and exit.
    eprintln!("[aimforge-core] stdin closed — shutting down");
    core.shutdown();
}
