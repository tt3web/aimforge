//! Acceptance F — the six apply-pipeline paths against the Arena target:
//! manifest hit, dumper download + run, second launch (cache), offline,
//! checksum verification, and three consecutive attaches.
//!
//! Each test isolates its own data/tools/dumps directories and overrides the
//! process-global env knobs (`AIMFORGE_DUMPS_DIR`, `AIMFORGE_TOOLS_DIR`,
//! `AIMFORGE_MANIFEST_URL`) under a shared lock, so tests serialize safely.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use aim_engine::fieldmap::{sha256_hex, CacheState, DumpCache, DumperSpec};
use aimforge_core::{fields, Core};

/* ------------------------------------------------------------------ */
/*  Isolation: env knobs are process-global; serialize the tests.      */
/* ------------------------------------------------------------------ */

fn env_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    // into_inner() keeps the lock usable after a panicking test: the env
    // knobs it set are still valid for the next test, which overrides them.
    LOCK.get_or_init(|| Mutex::new(())).lock().unwrap_or_else(|e| e.into_inner())
}

fn temp_dir(name: &str) -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    // Under the crate's target dir: guaranteed writable regardless of what
    // %TEMP% resolves to inside the sandbox.
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("acceptance-f-tmp")
        .join(format!(
            "{name}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn crate_bin(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../")
        .join(name)
        .join("target")
        .join("debug")
        .join(format!("{name}.exe"));
    assert!(
        path.is_file(),
        "missing {} — run `cargo build` in crates/{name} first",
        path.display()
    );
    path
}

/* ------------------------------------------------------------------ */
/*  Tiny HTTP server (std only) serving one JSON body per request.     */
/* ------------------------------------------------------------------ */

struct TestServer {
    url: String,
    addr: std::net::SocketAddr,
    fetches: Arc<AtomicUsize>,
    body: Arc<Mutex<Vec<u8>>>,
    dumper_body: Arc<Mutex<Vec<u8>>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl TestServer {
    fn start(body: Vec<u8>) -> TestServer {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
        let addr = listener.local_addr().expect("local addr");
        let fetches = Arc::new(AtomicUsize::new(0));
        let body = Arc::new(Mutex::new(body));
        let dumper_body = Arc::new(Mutex::new(body.lock().expect("body").clone()));
        let stop = Arc::new(AtomicBool::new(false));
        let (f, b, s, d) = (fetches.clone(), body.clone(), stop.clone(), dumper_body.clone());
        let handle = thread::spawn(move || {
            for stream in listener.incoming() {
                if s.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut stream) = stream else { continue };
                f.fetch_add(1, Ordering::SeqCst);
                let mut buf = Vec::new();
                let mut chunk = [0u8; 2048];
                loop {
                    match stream.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => {
                            buf.extend_from_slice(&chunk[..n]);
                            if buf.len() > 65536 || buf.windows(4).any(|w| w == b"\r\n\r\n") {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                // Route by request: anything mentioning "dumper" gets the
                // dumper binary; everything else gets the manifest JSON.
                let data = if buf.windows(6).any(|w| w == b"dumper") {
                    d.lock().expect("dumper body").clone()
                } else {
                    b.lock().expect("server body").clone()
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    data.len()
                );
                let _ = stream
                    .write_all(head.as_bytes())
                    .and_then(|_| stream.write_all(&data))
                    .and_then(|_| stream.flush());
            }
        });
        TestServer {
            url: format!("http://{addr}/manifest.json"),
            addr,
            fetches,
            body,
            dumper_body,
            stop,
            handle: Some(handle),
        }
    }

    fn set_body(&self, body: Vec<u8>) {
        *self.body.lock().expect("server body") = body;
    }

    fn set_dumper_body(&self, body: Vec<u8>) {
        *self.dumper_body.lock().expect("dumper body") = body;
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Unblock accept() so the server thread can settle.
        let _ = TcpStream::connect(self.addr);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/* ------------------------------------------------------------------ */
/*  Arena process + core helpers                                       */
/* ------------------------------------------------------------------ */

struct ArenaGuard(Child);

impl Drop for ArenaGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn spawn_arena() -> ArenaGuard {
    ArenaGuard(
        Command::new(crate_bin("aimforge-arena"))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn aimforge-arena"),
    )
}

fn open_core(data_dir: &Path) -> Core {
    let sink: aimforge_core::engine::EventSink = Arc::new(|_, _| {});
    Core::open(data_dir, sink).expect("Core::open")
}

/// apply_game with a retry for the process-spawn race; red states that are
/// not "process not running" are returned as-is so tests can assert on them.
fn apply_arena(core: &Core) -> serde_json::Value {
    let mut last = serde_json::Value::Null;
    for _ in 0..5 {
        last = core
            .invoke("apply_game", &serde_json::json!({ "gameId": "arena" }))
            .expect("apply_game");
        let message = last["message"].as_str().unwrap_or_default().to_string();
        if last["state"].as_str() != Some("red") || !message.contains("processo") {
            return last;
        }
        thread::sleep(Duration::from_millis(700));
    }
    last
}

/// Runs the real aimforge-dump against the arena module and returns the
/// manifest-entry JSON it produced (the same shape the manifest serves).
fn dumper_entry() -> serde_json::Value {
    let out_dir = temp_dir("dump-entry");
    let out = out_dir.join("entry.json");
    let status = Command::new(crate_bin("aimforge-dump"))
        .args([
            "--module",
            crate_bin("aimforge-arena").to_str().expect("utf8 arena path"),
            "--out",
            out.to_str().expect("utf8 out path"),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("run aimforge-dump");
    assert!(status.success(), "aimforge-dump failed on the arena module");
    serde_json::from_str(&std::fs::read_to_string(&out).expect("dump output"))
        .expect("dump output is valid JSON")
}

fn manifest_body(entries: Vec<serde_json::Value>) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({ "entries": entries })).expect("manifest json")
}

fn step(result: &serde_json::Value, name: &str) -> Option<serde_json::Value> {
    result["steps"]
        .as_array()?
        .iter()
        .find(|s| s["step"].as_str() == Some(name))
        .cloned()
}

/* ------------------------------------------------------------------ */
/*  F1 — manifest hit: no dumper, cache written                         */
/* ------------------------------------------------------------------ */

#[test]
fn f1_manifest_hit_skips_dumper() {
    let _env = env_lock();
    let root = temp_dir("f1");
    let data = root.join("data");
    let tools = root.join("tools");
    let dumps = root.join("dumps");
    for dir in [&data, &tools, &dumps] {
        std::fs::create_dir_all(dir).expect("dirs");
    }
    std::env::set_var("AIMFORGE_DUMPS_DIR", &dumps);
    std::env::set_var("AIMFORGE_TOOLS_DIR", &tools);
    let server = TestServer::start(manifest_body(vec![dumper_entry()]));
    std::env::set_var("AIMFORGE_MANIFEST_URL", &server.url);

    let _arena = spawn_arena();
    let core = open_core(&data);
    let result = apply_arena(&core);
    assert_eq!(result["state"], serde_json::json!("green"), "{result}");
    assert_eq!(result["source"], serde_json::json!("manifest"), "{result}");
    assert_eq!(
        server.fetches.load(Ordering::SeqCst),
        1,
        "manifest fetched exactly once on a hit"
    );
    assert!(
        step(&result, "dumper").is_none(),
        "dumper must not run on a manifest hit: {result}"
    );
    let hash = result["moduleHash"].as_str().expect("moduleHash");
    match DumpCache::new(&dumps).lookup(hash, None) {
        CacheState::Valid(found) => {
            assert_eq!(found.source.as_deref(), Some("manifest"));
        }
        other => panic!("cache invalid after manifest apply: {other:?}"),
    }
    core.shutdown();
}

/* ------------------------------------------------------------------ */
/*  F2 — dumper: downloaded by checksum, installed, run                 */
/* ------------------------------------------------------------------ */

#[test]
fn f2_dumper_downloaded_checked_and_run() {
    let _env = env_lock();
    let root = temp_dir("f2");
    let data = root.join("data");
    let tools = root.join("tools");
    let dumps = root.join("dumps");
    for dir in [&data, &tools, &dumps] {
        std::fs::create_dir_all(dir).expect("dirs");
    }
    std::env::set_var("AIMFORGE_DUMPS_DIR", &dumps);
    std::env::set_var("AIMFORGE_TOOLS_DIR", &tools);

    let dump_bytes = std::fs::read(crate_bin("aimforge-dump")).expect("read dump exe");
    let sha = sha256_hex(&dump_bytes);
    let server = TestServer::start(manifest_body(vec![dumper_entry()]));
    server.set_dumper_body(dump_bytes.clone());
    std::env::set_var("AIMFORGE_MANIFEST_URL", &server.url);

    // The dumper spec is keyed by detected engine name; cover every plausible
    // detection result so the test does not depend on the heuristic output.
    let spec = serde_json::json!({
        "name": "aimforge-dump.exe",
        "version": "acceptance-f",
        "url": format!("http://{}/dumper.exe", server.addr),
        "sha256": sha,
        "args": [],
    });
    let manifest = serde_json::json!({
        "dumpers": {
            "arena": spec,
            "generic": spec.clone(),
            "unreal": spec.clone(),
            "unity": spec.clone(),
            "source2": spec.clone(),
            "il2cpp": spec.clone(),
        },
        // No entry for the module hash: the manifest resolves nothing, so the
        // dumper branch (download by checksum + run) must take over.
        "entries": [],
    });
    server.set_body(serde_json::to_vec(&manifest).expect("manifest with dumper"));

    let _arena = spawn_arena();
    let core = open_core(&data);
    let result = apply_arena(&core);
    assert_eq!(result["state"], serde_json::json!("green"), "{result}");
    assert_eq!(result["source"], serde_json::json!("dump"), "{result}");
    assert_eq!(
        server.fetches.load(Ordering::SeqCst),
        2,
        "one manifest fetch + one dumper download"
    );
    let installed = tools.join("aimforge-dump.exe");
    assert!(installed.is_file(), "dumper installed into tools dir");
    assert_eq!(std::fs::read(&installed).expect("read installed"), dump_bytes);
    let dumper_step = step(&result, "dumper").expect("dumper step");
    assert_eq!(dumper_step["ok"], serde_json::json!(true), "{dumper_step}");
    core.shutdown();
}

/* ------------------------------------------------------------------ */
/*  F3 — checksum: mismatch retries once then fails; match installs     */
/* ------------------------------------------------------------------ */

#[test]
fn f3_checksum_mismatch_retries_then_fails() {
    let _env = env_lock();
    let root = temp_dir("f3");
    let tools = root.join("tools");
    std::fs::create_dir_all(&tools).expect("tools");
    let bytes = std::fs::read(crate_bin("aimforge-dump")).expect("read dump exe");
    let server = TestServer::start(bytes.clone());
    std::env::set_var("AIMFORGE_MANIFEST_URL", &server.url);

    let wrong = DumperSpec {
        name: "aimforge-dump.exe".into(),
        version: String::new(),
        url: server.url.clone(),
        sha256: "0".repeat(64),
        args: vec![],
    };
    let mut notes = Vec::new();
    let error = fields::ensure_dumper(&tools, "arena", Some(&wrong), &mut notes)
        .expect_err("wrong sha256 must fail");
    assert!(error.contains("checksum"), "error names the checksum: {error}");
    assert!(!notes.is_empty(), "retry note recorded");
    assert!(
        !tools.join("aimforge-dump.exe").exists(),
        "no tool installed after checksum failure"
    );

    let good = DumperSpec {
        sha256: sha256_hex(&bytes),
        ..wrong.clone()
    };
    let mut notes2 = Vec::new();
    let tool = fields::ensure_dumper(&tools, "arena", Some(&good), &mut notes2)
        .expect("correct sha256 installs the dumper");
    assert_eq!(std::fs::read(&tool).expect("read installed tool"), bytes);
}

/* ------------------------------------------------------------------ */
/*  F4 — second launch: cache hit, no manifest refetch                  */
/* ------------------------------------------------------------------ */

#[test]
fn f4_second_apply_hits_cache_without_refetch() {
    let _env = env_lock();
    let root = temp_dir("f4");
    let data = root.join("data");
    let tools = root.join("tools");
    let dumps = root.join("dumps");
    for dir in [&data, &tools, &dumps] {
        std::fs::create_dir_all(dir).expect("dirs");
    }
    std::env::set_var("AIMFORGE_DUMPS_DIR", &dumps);
    std::env::set_var("AIMFORGE_TOOLS_DIR", &tools);
    let server = TestServer::start(manifest_body(vec![dumper_entry()]));
    std::env::set_var("AIMFORGE_MANIFEST_URL", &server.url);

    let _arena = spawn_arena();
    let core = open_core(&data);

    let first = apply_arena(&core);
    assert_eq!(first["state"], serde_json::json!("green"), "{first}");
    assert_eq!(first["source"], serde_json::json!("manifest"), "{first}");
    assert_eq!(server.fetches.load(Ordering::SeqCst), 1);

    let second = apply_arena(&core);
    assert_eq!(second["state"], serde_json::json!("green"), "{second}");
    assert_eq!(
        second["source"],
        serde_json::json!("cache"),
        "second launch resolves from the dump cache"
    );
    assert_eq!(
        server.fetches.load(Ordering::SeqCst),
        1,
        "no manifest refetch on a cache hit"
    );
    let cache_step = step(&second, "cache").expect("cache step on second apply");
    assert_eq!(cache_step["ok"], serde_json::json!(true), "{cache_step}");
    core.shutdown();
}

/* ------------------------------------------------------------------ */
/*  F5 — offline: empty manifest URL, local dumper in tools             */
/* ------------------------------------------------------------------ */

#[test]
fn f5_offline_falls_back_to_local_dumper() {
    let _env = env_lock();
    let root = temp_dir("f5");
    let data = root.join("data");
    let tools = root.join("tools");
    let dumps = root.join("dumps");
    for dir in [&data, &tools, &dumps] {
        std::fs::create_dir_all(dir).expect("dirs");
    }
    std::env::set_var("AIMFORGE_DUMPS_DIR", &dumps);
    std::env::set_var("AIMFORGE_TOOLS_DIR", &tools);
    std::env::set_var("AIMFORGE_MANIFEST_URL", "");
    std::fs::copy(crate_bin("aimforge-dump"), tools.join("aimforge-dump.exe"))
        .expect("copy dumper into tools dir");

    let _arena = spawn_arena();
    let core = open_core(&data);
    let result = apply_arena(&core);
    assert_eq!(result["state"], serde_json::json!("green"), "{result}");
    assert_eq!(
        result["source"],
        serde_json::json!("dump"),
        "offline resolve runs the local dumper"
    );
    let manifesto = step(&result, "manifesto").expect("manifesto step");
    assert!(
        manifesto["detail"]
            .as_str()
            .unwrap_or_default()
            .contains("offline"),
        "{manifesto}"
    );
    core.shutdown();
}

/* ------------------------------------------------------------------ */
/*  F6 — three consecutive attach/detach cycles                         */
/* ------------------------------------------------------------------ */

#[test]
fn f6_three_consecutive_attaches() {
    let _env = env_lock();
    let root = temp_dir("f6");
    let data = root.join("data");
    std::fs::create_dir_all(&data).expect("data");
    std::env::set_var("AIMFORGE_DUMPS_DIR", &root.join("dumps"));
    std::env::set_var("AIMFORGE_TOOLS_DIR", &root.join("tools"));
    std::env::set_var("AIMFORGE_MANIFEST_URL", "");

    let _arena = spawn_arena();
    let core = open_core(&data);
    for attempt in 1..=3usize {
        let mut attached = serde_json::Value::Null;
        for _ in 0..6 {
            attached = core
                .invoke("attach_game", &serde_json::json!({ "gameId": "arena" }))
                .expect("attach_game");
            if attached["ok"].as_bool() == Some(true) {
                break;
            }
            thread::sleep(Duration::from_millis(500));
        }
        assert_eq!(
            attached["ok"],
            serde_json::json!(true),
            "attach {attempt} never succeeded: {attached}"
        );
        let detached = core
            .invoke("detach_game", &serde_json::json!(null))
            .expect("detach_game");
        assert_eq!(
            detached["ok"],
            serde_json::json!(true),
            "detach {attempt} failed: {detached}"
        );
    }
    core.shutdown();
}