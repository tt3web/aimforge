//! Field-map pipeline I/O: directories, WinHTTP download, dumper executable
//! resolution (tools folder first, manifest download with checksum otherwise)
//! and the 90 s dumper runner. Pure field-map logic lives in
//! `aim_engine::fieldmap`; this file only touches the operating system.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use aim_engine::fieldmap::{
    default_dumper_args, dumper_tool_name, expand_dumper_args, sha256_file, DumperSpec,
};

/// Hard limit for one dumper execution.
pub const DUMPER_TIMEOUT: Duration = Duration::from_secs(90);
/// Largest manifest accepted from the network (bytes).
pub const MAX_MANIFEST_BYTES: usize = 16 * 1024 * 1024;
/// Largest dumper executable accepted from the network (bytes).
pub const MAX_DUMPER_BYTES: usize = 128 * 1024 * 1024;

/// Directory of the dump cache: `AIMFORGE_DUMPS_DIR`, else
/// `%APPDATA%\aimforge\dumps`, else `<data_dir>\dumps`.
pub fn dumps_dir(data_dir: &Path) -> PathBuf {
    if let Ok(value) = std::env::var("AIMFORGE_DUMPS_DIR") {
        if !value.trim().is_empty() {
            return PathBuf::from(value.trim());
        }
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        if !appdata.trim().is_empty() {
            return PathBuf::from(appdata).join("aimforge").join("dumps");
        }
    }
    data_dir.join("dumps")
}

/// Folder holding the dumper executables: `AIMFORGE_TOOLS_DIR` wins; otherwise
/// the first `tools` directory found walking up from the core executable and
/// the working directory.
pub fn tools_dir() -> PathBuf {
    if let Ok(value) = std::env::var("AIMFORGE_TOOLS_DIR") {
        if !value.trim().is_empty() {
            return PathBuf::from(value.trim());
        }
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            roots.push(dir.to_path_buf());
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd);
    }
    for root in &roots {
        for ancestor in root.ancestors().take(8) {
            let candidate = ancestor.join("tools");
            if candidate.is_dir() {
                return candidate;
            }
        }
    }
    PathBuf::from("tools")
}

/// Manifest URL in force: `AIMFORGE_MANIFEST_URL` overrides the setting.
pub fn manifest_url(setting: &str) -> String {
    if let Ok(value) = std::env::var("AIMFORGE_MANIFEST_URL") {
        if !value.trim().is_empty() {
            return value.trim().to_string();
        }
    }
    setting.trim().to_string()
}

/// Executable name for a dumper: the spec name (`.exe` appended when absent),
/// else the engine default, else `None`.
pub fn dumper_file_name(engine: &str, spec: Option<&DumperSpec>) -> Option<String> {
    if let Some(spec) = spec {
        let name = spec.name.trim();
        if !name.is_empty() {
            let lower = name.to_ascii_lowercase();
            return Some(if lower.ends_with(".exe") { name.to_string() } else { format!("{name}.exe") });
        }
    }
    dumper_tool_name(engine).map(str::to_string)
}

/// Ensures a dumper is available in `tools_dir`. The local tool is used when
/// present; otherwise it is downloaded from the manifest spec and its SHA-256
/// is verified. A checksum mismatch deletes the file and retries the download
/// once (the caller sees a note); a second mismatch is a hard error.
pub fn ensure_dumper(
    tools_dir: &Path,
    engine: &str,
    spec: Option<&DumperSpec>,
    notes: &mut Vec<String>,
) -> Result<PathBuf, String> {
    let Some(file_name) = dumper_file_name(engine, spec) else {
        return Err(format!("engine '{engine}' não tem dumper conhecido"));
    };
    let local = tools_dir.join(&file_name);
    if local.is_file() {
        return Ok(local);
    }
    let Some(spec) = spec else {
        return Err(format!(
            "dumper '{file_name}' ausente em '{}' e sem entrada de download no manifesto",
            tools_dir.display()
        ));
    };
    if spec.url.trim().is_empty() {
        return Err(format!(
            "dumper '{file_name}' ausente em '{}' e o manifesto não traz URL",
            tools_dir.display()
        ));
    }
    let expected = spec.sha256.trim().to_ascii_lowercase();
    if expected.is_empty() {
        return Err(format!("manifesto sem sha256 para o dumper '{file_name}'"));
    }
    fs::create_dir_all(tools_dir)
        .map_err(|error| format!("não foi possível criar '{}': {error}", tools_dir.display()))?;
    for attempt in 1..=2 {
        let bytes = http_get(spec.url.trim(), MAX_DUMPER_BYTES)
            .map_err(|error| format!("download do dumper '{file_name}' falhou: {error}"))?;
        let actual = aim_engine::fieldmap::sha256_hex(&bytes);
        if actual != expected {
            if attempt == 1 {
                notes.push(format!(
                    "checksum do dumper '{file_name}' não conferiu (obtido {actual}); baixando de novo"
                ));
                continue;
            }
            return Err(format!(
                "checksum do dumper '{file_name}' não confere: esperado {expected}, obtido {actual}"
            ));
        }
        let tmp = tools_dir.join(format!("{file_name}.download"));
        fs::write(&tmp, &bytes)
            .map_err(|error| format!("não foi possível gravar '{}': {error}", tmp.display()))?;
        fs::rename(&tmp, &local)
            .map_err(|error| format!("não foi possível instalar '{}': {error}", local.display()))?;
        if attempt == 2 {
            notes.push(format!("dumper '{file_name}' baixado de novo após falha de checksum"));
        }
        return Ok(local);
    }
    Err(format!("dumper '{file_name}' não pôde ser baixado"))
}

/// Runs a dumper with a hard timeout and returns the tail of its log on
/// failure. stdout/stderr go to `log_path` (never pipes, so the child cannot
/// block on a full pipe while we wait).
pub fn run_dumper(
    tool: &Path,
    args: &[String],
    log_path: &Path,
    timeout: Duration,
) -> Result<(), String> {
    let log = fs::File::create(log_path)
        .map_err(|error| format!("não foi possível criar '{}': {error}", log_path.display()))?;
    let stderr_log = log
        .try_clone()
        .map_err(|error| format!("log do dumper: {error}"))?;
    let mut child = Command::new(tool)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(stderr_log))
        .spawn()
        .map_err(|error| format!("não foi possível iniciar o dumper '{}': {error}", tool.display()))?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if status.success() {
                    return Ok(());
                }
                let tail = log_tail(log_path);
                return Err(format!(
                    "dumper '{}' falhou ({status}): {tail}",
                    tool.display()
                ));
            }
            Ok(None) => {
                if started.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "dumper '{}' excedeu o tempo limite de {}s e foi encerrado",
                        tool.display(),
                        timeout.as_secs()
                    ));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(error) => return Err(format!("dumper '{}' indisponível: {error}", tool.display())),
        }
    }
}

/// Last ~300 characters of a log file (single line).
pub fn log_tail(path: &Path) -> String {
    let text = fs::read_to_string(path).unwrap_or_default();
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return "sem saída".into();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    let start = chars.len().saturating_sub(300);
    chars[start..].iter().collect::<String>().replace(['\r', '\n'], " ")
}

/// Runs the dumper with the spec arguments (or the default template), reading
/// its output file and returning the manifest entry it wrote.
pub fn run_dumper_to_entry(
    tool: &Path,
    spec_args: &[String],
    module_path: &Path,
    out_path: &Path,
    log_path: &Path,
    tools_dir: &Path,
) -> Result<aim_engine::fieldmap::ManifestEntry, String> {
    let template: Vec<String> = if spec_args.is_empty() {
        default_dumper_args()
    } else {
        spec_args.to_vec()
    };
    let args = expand_dumper_args(&template, module_path, out_path, tools_dir);
    if out_path.exists() {
        let _ = fs::remove_file(out_path);
    }
    run_dumper(tool, &args, log_path, DUMPER_TIMEOUT)?;
    if !out_path.is_file() {
        return Err(format!(
            "dumper '{}' terminou sem gravar '{}'",
            tool.display(),
            out_path.display()
        ));
    }
    let text = fs::read_to_string(out_path)
        .map_err(|error| format!("não foi possível ler '{}': {error}", out_path.display()))?;
    aim_engine::fieldmap::ManifestEntry::parse(&text)
}

/// Result of one HTTP GET.
#[derive(Clone, Debug)]
pub struct HttpReply {
    pub status: u16,
    pub body: Vec<u8>,
}

/// HTTP(S) GET with a size cap and WinHTTP timeouts. Returns the body of a 2xx
/// reply; any other status, transport error or oversized body is an error.
pub fn http_get(url: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    let reply = http_get_reply(url, max_bytes)?;
    if !(200..300).contains(&reply.status) {
        return Err(format!("HTTP {} para {url}", reply.status));
    }
    Ok(reply.body)
}

#[cfg(windows)]
mod winhttp {
    use core::ffi::c_void;

    use super::HttpReply;

    type Handle = *mut c_void;

    const WINHTTP_ACCESS_TYPE_NO_PROXY: u32 = 1;
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
    const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
    const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

    #[link(name = "winhttp")]
    extern "system" {
        fn WinHttpOpen(
            agent: *const u16,
            access_type: u32,
            proxy: *const u16,
            proxy_bypass: *const u16,
            flags: u32,
        ) -> Handle;
        fn WinHttpConnect(session: Handle, server: *const u16, port: u16, reserved: u32) -> Handle;
        fn WinHttpOpenRequest(
            connect: Handle,
            verb: *const u16,
            object: *const u16,
            version: *const u16,
            referrer: *const u16,
            accept_types: *const *const u16,
            flags: u32,
        ) -> Handle;
        fn WinHttpSendRequest(
            request: Handle,
            headers: *const u16,
            headers_len: u32,
            optional: *const c_void,
            optional_len: u32,
            total_len: u32,
            context: usize,
        ) -> i32;
        fn WinHttpReceiveResponse(request: Handle, reserved: *mut c_void) -> i32;
        fn WinHttpQueryHeaders(
            request: Handle,
            info_level: u32,
            name: *const u16,
            buffer: *mut c_void,
            buffer_len: *mut u32,
            index: *mut u32,
        ) -> i32;
        fn WinHttpQueryDataAvailable(request: Handle, available: *mut u32) -> i32;
        fn WinHttpReadData(
            request: Handle,
            buffer: *mut c_void,
            to_read: u32,
            read: *mut u32,
        ) -> i32;
        fn WinHttpSetTimeouts(
            session: Handle,
            resolve: i32,
            connect: i32,
            send: i32,
            receive: i32,
        ) -> i32;
        fn WinHttpCloseHandle(handle: Handle) -> i32;
        fn GetLastError() -> u32;
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    struct Url {
        host: String,
        port: u16,
        path: String,
        secure: bool,
    }

    fn parse_url(url: &str) -> Result<Url, String> {
        let (scheme, rest) = url
            .split_once("://")
            .ok_or_else(|| format!("URL sem esquema: '{url}'"))?;
        let secure = match scheme.to_ascii_lowercase().as_str() {
            "http" => false,
            "https" => true,
            other => return Err(format!("esquema '{other}' não suportado (use http ou https)")),
        };
        let (host_port, path) = match rest.find('/') {
            Some(index) => (&rest[..index], &rest[index..]),
            None => (rest, "/"),
        };
        let (host, port) = match host_port.rsplit_once(':') {
            Some((host, port)) => (
                host.to_string(),
                port.parse::<u16>()
                    .map_err(|_| format!("porta inválida em '{url}'"))?,
            ),
            None => (
                host_port.to_string(),
                if secure { 443 } else { 80 },
            ),
        };
        if host.is_empty() {
            return Err(format!("URL sem host: '{url}'"));
        }
        Ok(Url {
            host,
            port,
            path: path.to_string(),
            secure,
        })
    }

    pub fn get(url: &str, max_bytes: usize) -> Result<HttpReply, String> {
        let parsed = parse_url(url)?;
        let agent = wide("AIMFORGE/0.1");
        // SAFETY: plain Win32 calls with owned wide strings; every non-null
        // handle is closed below.
        let session = unsafe { WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_NO_PROXY, std::ptr::null(), std::ptr::null(), 0) };
        if session.is_null() {
            return Err(format!("WinHttpOpen falhou: erro {}", unsafe { GetLastError() }));
        }
        // SAFETY: valid session handle.
        unsafe {
            WinHttpSetTimeouts(session, 10_000, 10_000, 15_000, 30_000);
        }
        let result = (|| -> Result<HttpReply, String> {
            let host = wide(&parsed.host);
            // SAFETY: valid session, host wide string.
            let connect = unsafe { WinHttpConnect(session, host.as_ptr(), parsed.port, 0) };
            if connect.is_null() {
                return Err(format!("WinHttpConnect falhou para '{}': erro {}", parsed.host, unsafe { GetLastError() }));
            }
            let inner = (|| -> Result<HttpReply, String> {
                let verb = wide("GET");
                let object = wide(&parsed.path);
                let flags = if parsed.secure { WINHTTP_FLAG_SECURE } else { 0 };
                // SAFETY: valid connect handle and wide strings.
                let request = unsafe {
                    WinHttpOpenRequest(
                        connect,
                        verb.as_ptr(),
                        object.as_ptr(),
                        std::ptr::null(),
                        std::ptr::null(),
                        std::ptr::null(),
                        flags,
                    )
                };
                if request.is_null() {
                    return Err(format!("WinHttpOpenRequest falhou para '{url}': erro {}", unsafe { GetLastError() }));
                }
                let request_result = (|| -> Result<HttpReply, String> {
                    // SAFETY: valid request handle, no body, no extra headers.
                    let sent = unsafe {
                        WinHttpSendRequest(
                            request,
                            std::ptr::null(),
                            0,
                            std::ptr::null(),
                            0,
                            0,
                            0,
                        )
                    };
                    if sent == 0 {
                        return Err(format!("WinHttpSendRequest falhou para '{url}': erro {}", unsafe { GetLastError() }));
                    }
                    // SAFETY: valid request handle.
                    if unsafe { WinHttpReceiveResponse(request, std::ptr::null_mut()) } == 0 {
                        return Err(format!("WinHttpReceiveResponse falhou para '{url}': erro {}", unsafe { GetLastError() }));
                    }
                    let mut status: u32 = 0;
                    let mut status_len: u32 = 4;
                    // SAFETY: buffer is a valid u32, length says 4 bytes.
                    let got = unsafe {
                        WinHttpQueryHeaders(
                            request,
                            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                            std::ptr::null(),
                            (&mut status as *mut u32) as *mut c_void,
                            &mut status_len,
                            std::ptr::null_mut(),
                        )
                    };
                    if got == 0 {
                        return Err(format!("WinHttpQueryHeaders falhou para '{url}': erro {}", unsafe { GetLastError() }));
                    }
                    let mut body: Vec<u8> = Vec::new();
                    loop {
                        let mut available: u32 = 0;
                        // SAFETY: request handle and valid out pointer.
                        if unsafe { WinHttpQueryDataAvailable(request, &mut available) } == 0 {
                            return Err(format!("WinHttpQueryDataAvailable falhou: erro {}", unsafe { GetLastError() }));
                        }
                        if available == 0 {
                            break;
                        }
                        if body.len().saturating_add(available as usize) > max_bytes {
                            return Err(format!(
                                "resposta de '{url}' excede o limite de {max_bytes} bytes"
                            ));
                        }
                        let mut chunk = vec![0u8; available.min(256 * 1024) as usize];
                        let mut read: u32 = 0;
                        // SAFETY: chunk is a valid writable buffer of chunk.len().
                        if unsafe {
                            WinHttpReadData(
                                request,
                                chunk.as_mut_ptr() as *mut c_void,
                                chunk.len() as u32,
                                &mut read,
                            )
                        } == 0
                        {
                            return Err(format!("WinHttpReadData falhou: erro {}", unsafe { GetLastError() }));
                        }
                        if read == 0 {
                            break;
                        }
                        chunk.truncate(read as usize);
                        body.extend_from_slice(&chunk);
                    }
                    Ok(HttpReply {
                        status: status as u16,
                        body,
                    })
                })();
                // SAFETY: request belongs to this module.
                unsafe { WinHttpCloseHandle(request) };
                request_result
            })();
            // SAFETY: connect belongs to this module.
            unsafe { WinHttpCloseHandle(connect) };
            inner
        })();
        // SAFETY: session belongs to this module.
        unsafe { WinHttpCloseHandle(session) };
        result
    }
}

#[cfg(windows)]
pub fn http_get_reply(url: &str, max_bytes: usize) -> Result<HttpReply, String> {
    winhttp::get(url, max_bytes)
}

#[cfg(not(windows))]
pub fn http_get_reply(_url: &str, _max_bytes: usize) -> Result<HttpReply, String> {
    Err("download só está disponível no Windows".into())
}

/// Re-export so callers can verify a downloaded file's hash with the same
/// function the cache uses.
pub fn hash_file(path: &Path) -> Result<String, String> {
    sha256_file(path)
}
