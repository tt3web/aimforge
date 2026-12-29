//! Raw Win32 FFI (kernel32 / user32) used by the engine.
//!
//! This is the only module with `unsafe` FFI declarations. Every `extern`
//! function is wrapped in a small safe helper that returns `Result<_, u32>`
//! with the Win32 error code, so the rest of the crate never calls into
//! `unsafe` except for `Drop` on owned handles.
//!
//! Struct layouts are verified against the Windows SDK headers and asserted in
//! the unit tests at the bottom of this file (x64 sizes):
//!
//! * `PROCESSENTRY32W` = 568 bytes
//! * `MODULEENTRY32W` = 1080 bytes
//! * `MEMORY_BASIC_INFORMATION` = 48 bytes
//! * `MOUSEINPUT` = 32 bytes, `INPUT` = 40 bytes
//! * `DCB` = 28 bytes, `COMMTIMEOUTS` = 20 bytes

#![allow(non_snake_case)]

use core::ffi::c_void;

type Bool = i32;
type Handle = *mut c_void;
type Lpcwstr = *const u16;

const PROCESS_VM_READ: u32 = 0x0010;
const PROCESS_VM_WRITE: u32 = 0x0020;
const PROCESS_VM_OPERATION: u32 = 0x0008;
const PROCESS_QUERY_INFORMATION: u32 = 0x0400;

const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
const TH32CS_SNAPMODULE: u32 = 0x0000_0008;
const TH32CS_SNAPMODULE32: u32 = 0x0000_0010;

const ERROR_NO_MORE_FILES: u32 = 18;
const ERROR_PARTIAL_COPY: u32 = 299;

const INPUT_MOUSE: u32 = 0;
const MOUSEEVENTF_MOVE: u32 = 0x0001;

const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const OPEN_EXISTING: u32 = 3;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x0000_0080;
const ERROR_GEN_FAILURE: u32 = 31;

#[repr(C)]
struct ProcessEntry32W {
    dw_size: u32,
    cnt_usage: u32,
    th32_process_id: u32,
    th32_default_heap_id: usize,
    th32_module_id: u32,
    cnt_threads: u32,
    th32_parent_process_id: u32,
    pc_pri_class_base: i32,
    dw_flags: u32,
    sz_exe_file: [u16; 260],
}

#[repr(C)]
struct ModuleEntry32W {
    dw_size: u32,
    th32_module_id: u32,
    th32_process_id: u32,
    glblcnt_usage: u32,
    proccnt_usage: u32,
    mod_base_addr: *mut u8,
    mod_base_size: u32,
    h_module: *mut c_void,
    sz_module: [u16; 256],
    sz_exe_path: [u16; 260],
}

/// x64 `MEMORY_BASIC_INFORMATION`: BaseAddress (8), AllocationBase (8),
/// AllocationProtect (4), PartitionId (2), 6 bytes of padding, RegionSize (8),
/// State (4), Protect (4), Type (4), 4 bytes of trailing padding → 48 bytes.
#[repr(C)]
struct MemoryBasicInformation {
    base_address: *mut c_void,
    allocation_base: *mut c_void,
    allocation_protect: u32,
    partition_id: u16,
    region_size: usize,
    state: u32,
    protect: u32,
    region_type: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MouseInput {
    dx: i32,
    dy: i32,
    mouse_data: u32,
    dw_flags: u32,
    time: u32,
    dw_extra_info: usize,
}

/// `INPUT` with the mouse union member inlined: type (4) + padding (4) +
/// MOUSEINPUT (32) = 40 bytes, matching the native x64 layout.
#[repr(C)]
#[derive(Clone, Copy)]
struct Input {
    input_type: u32,
    pad: u32,
    mi: MouseInput,
}

#[repr(C)]
struct Dcb {
    dcblength: u32,
    baud_rate: u32,
    flags: u32,
    w_reserved: u16,
    xon_lim: u16,
    xoff_lim: u16,
    byte_size: u8,
    parity: u8,
    stop_bits: u8,
    xon_char: u8,
    xoff_char: u8,
    error_char: u8,
    eof_char: u8,
    evt_char: u8,
    w_reserved1: u16,
}

#[repr(C)]
struct CommTimeouts {
    read_interval_timeout: u32,
    read_total_timeout_multiplier: u32,
    read_total_timeout_constant: u32,
    write_total_timeout_multiplier: u32,
    write_total_timeout_constant: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(dwDesiredAccess: u32, bInheritHandle: Bool, dwProcessId: u32) -> Handle;
    fn CloseHandle(hObject: Handle) -> Bool;
    fn ReadProcessMemory(
        hProcess: Handle,
        lpBaseAddress: *const c_void,
        lpBuffer: *mut c_void,
        nSize: usize,
        lpNumberOfBytesRead: *mut usize,
    ) -> Bool;
    fn WriteProcessMemory(
        hProcess: Handle,
        lpBaseAddress: *mut c_void,
        lpBuffer: *const c_void,
        nSize: usize,
        lpNumberOfBytesWritten: *mut usize,
    ) -> Bool;
    fn VirtualQueryEx(
        hProcess: Handle,
        lpAddress: *const c_void,
        lpBuffer: *mut MemoryBasicInformation,
        dwLength: usize,
    ) -> usize;
    fn CreateToolhelp32Snapshot(dwFlags: u32, th32ProcessID: u32) -> Handle;
    fn Process32FirstW(hSnapshot: Handle, lppe: *mut ProcessEntry32W) -> Bool;
    fn Process32NextW(hSnapshot: Handle, lppe: *mut ProcessEntry32W) -> Bool;
    fn Module32FirstW(hSnapshot: Handle, lpme: *mut ModuleEntry32W) -> Bool;
    fn Module32NextW(hSnapshot: Handle, lpme: *mut ModuleEntry32W) -> Bool;
    fn GetLastError() -> u32;
    fn CreateFileW(
        lpFileName: Lpcwstr,
        dwDesiredAccess: u32,
        dwShareMode: u32,
        lpSecurityAttributes: *const c_void,
        dwCreationDisposition: u32,
        dwFlagsAndAttributes: u32,
        hTemplateFile: Handle,
    ) -> Handle;
    fn WriteFile(
        hFile: Handle,
        lpBuffer: *const c_void,
        nNumberOfBytesToWrite: u32,
        lpNumberOfBytesWritten: *mut u32,
        lpOverlapped: *mut c_void,
    ) -> Bool;
    fn GetCommState(hFile: Handle, lpDCB: *mut Dcb) -> Bool;
    fn SetCommState(hFile: Handle, lpDCB: *const Dcb) -> Bool;
    fn SetCommTimeouts(hFile: Handle, lpCommTimeouts: *const CommTimeouts) -> Bool;
}

#[link(name = "user32")]
extern "system" {
    fn SendInput(cInputs: u32, pInputs: *const Input, cbSize: i32) -> u32;
    fn GetCursorPos(lpPoint: *mut CursorPoint) -> Bool;
    fn GetSystemMetrics(nIndex: i32) -> i32;
}

/// x64 `POINT`: two 32-bit signed integers (8 bytes).
#[repr(C)]
struct CursorPoint {
    x: i32,
    y: i32,
}

const MOUSEEVENTF_ABSOLUTE: u32 = 0x8000;
const SM_CXSCREEN: i32 = 0;
const SM_CYSCREEN: i32 = 1;

fn invalid_handle() -> Handle {
    (-1isize) as Handle
}

fn last_error() -> u32 {
    // SAFETY: GetLastError is always safe to call and has no preconditions.
    unsafe { GetLastError() }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn wide_to_string(chars: &[u16]) -> String {
    let end = chars.iter().position(|&c| c == 0).unwrap_or(chars.len());
    String::from_utf16_lossy(&chars[..end])
}

/// Raw result of `VirtualQueryEx`.
pub(crate) struct RawQuery {
    pub base: u64,
    pub size: u64,
    pub state: u32,
    pub protect: u32,
    pub allocation_type: u32,
}

/// `OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, FALSE, pid)`.
/// Returns the handle as `usize`, or the Win32 error code.
pub(crate) fn open_process(pid: u32) -> Result<usize, u32> {
    // SAFETY: plain Win32 call; a null return means failure.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid) };
    if handle.is_null() {
        Err(last_error())
    } else {
        Ok(handle as usize)
    }
}

/// `OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ | PROCESS_VM_WRITE |
/// PROCESS_VM_OPERATION, FALSE, pid)` — the handle the angle sink needs.
/// Returns the handle as `usize`, or the Win32 error code.
pub(crate) fn open_process_write(pid: u32) -> Result<usize, u32> {
    // SAFETY: plain Win32 call; a null return means failure.
    let handle = unsafe {
        OpenProcess(
            PROCESS_QUERY_INFORMATION | PROCESS_VM_READ | PROCESS_VM_WRITE | PROCESS_VM_OPERATION,
            0,
            pid,
        )
    };
    if handle.is_null() {
        Err(last_error())
    } else {
        Ok(handle as usize)
    }
}

/// Writes exactly `buf.len()` bytes with `WriteProcessMemory`.
pub(crate) fn write_process_memory(handle: usize, address: u64, buf: &[u8]) -> Result<(), u32> {
    if buf.is_empty() {
        return Ok(());
    }
    let mut written: usize = 0;
    // SAFETY: `buf` is a valid readable slice of `buf.len()` bytes.
    let ok = unsafe {
        WriteProcessMemory(
            handle as Handle,
            address as *mut c_void,
            buf.as_ptr() as *const c_void,
            buf.len(),
            &mut written,
        )
    };
    if ok != 0 && written == buf.len() {
        return Ok(());
    }
    let code = if ok == 0 { last_error() } else { ERROR_PARTIAL_COPY };
    Err(if code == 0 { ERROR_GEN_FAILURE } else { code })
}

/// `CloseHandle` for a handle previously returned by this module. No-op for 0
/// and `INVALID_HANDLE_VALUE`.
pub(crate) fn close_handle(handle: usize) {
    if handle == 0 || handle as Handle == invalid_handle() {
        return;
    }
    // SAFETY: `handle` is an owned handle produced by this module.
    unsafe {
        CloseHandle(handle as Handle);
    }
}

/// Reads exactly `buf.len()` bytes with `ReadProcessMemory`.
///
/// On any failure the buffer is zeroed and the Win32 error code is returned
/// (`ERROR_PARTIAL_COPY` for a short read, which Windows reports without
/// setting the last error).
pub(crate) fn read_process_memory(handle: usize, address: u64, buf: &mut [u8]) -> Result<(), u32> {
    if buf.is_empty() {
        return Ok(());
    }
    let mut bytes_read: usize = 0;
    // SAFETY: `buf` is a valid writable slice of `buf.len()` bytes.
    let ok = unsafe {
        ReadProcessMemory(
            handle as Handle,
            address as *const c_void,
            buf.as_mut_ptr() as *mut c_void,
            buf.len(),
            &mut bytes_read,
        )
    };
    if ok != 0 && bytes_read == buf.len() {
        return Ok(());
    }
    let code = if ok == 0 {
        last_error()
    } else {
        ERROR_PARTIAL_COPY
    };
    buf.fill(0);
    Err(if code == 0 { ERROR_GEN_FAILURE } else { code })
}

/// `VirtualQueryEx` for one address.
pub(crate) fn virtual_query(handle: usize, address: u64) -> Result<RawQuery, u32> {
    // SAFETY: MemoryBasicInformation is a POD struct; zeroing is valid.
    let mut info: MemoryBasicInformation = unsafe { std::mem::zeroed() };
    // SAFETY: the buffer is `size_of::<MemoryBasicInformation>()` bytes long.
    let written = unsafe {
        VirtualQueryEx(
            handle as Handle,
            address as *const c_void,
            &mut info,
            std::mem::size_of::<MemoryBasicInformation>(),
        )
    };
    if written == 0 {
        return Err(last_error());
    }
    Ok(RawQuery {
        base: info.base_address as usize as u64,
        size: info.region_size as u64,
        state: info.state,
        protect: info.protect,
        allocation_type: info.region_type,
    })
}

/// Toolhelp process snapshot: `(pid, exe name)` for every process.
pub(crate) fn snapshot_processes() -> Result<Vec<(u32, String)>, u32> {
    // SAFETY: plain Win32 call; INVALID_HANDLE_VALUE / NULL mean failure.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == invalid_handle() || snapshot.is_null() {
        return Err(last_error());
    }
    let mut out = Vec::new();
    // SAFETY: ProcessEntry32W is a POD struct; zeroing is valid.
    let mut entry: ProcessEntry32W = unsafe { std::mem::zeroed() };
    entry.dw_size = std::mem::size_of::<ProcessEntry32W>() as u32;
    // SAFETY: `entry` is valid for writes for the duration of the call.
    if unsafe { Process32FirstW(snapshot, &mut entry) } == 0 {
        let code = last_error();
        close_handle(snapshot as usize);
        return if code == ERROR_NO_MORE_FILES {
            Ok(out)
        } else {
            Err(code)
        };
    }
    loop {
        out.push((entry.th32_process_id, wide_to_string(&entry.sz_exe_file)));
        // SAFETY: `entry` stays valid for the duration of the call.
        if unsafe { Process32NextW(snapshot, &mut entry) } == 0 {
            break;
        }
    }
    close_handle(snapshot as usize);
    Ok(out)
}

/// Toolhelp module snapshot of `pid`: `(name, path, base, size)`.
pub(crate) fn snapshot_modules(pid: u32) -> Result<Vec<(String, String, u64, u64)>, u32> {
    // SAFETY: plain Win32 call; INVALID_HANDLE_VALUE / NULL mean failure.
    let snapshot =
        unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid) };
    if snapshot == invalid_handle() || snapshot.is_null() {
        return Err(last_error());
    }
    let mut out = Vec::new();
    // SAFETY: ModuleEntry32W is a POD struct; zeroing is valid.
    let mut entry: ModuleEntry32W = unsafe { std::mem::zeroed() };
    entry.dw_size = std::mem::size_of::<ModuleEntry32W>() as u32;
    // SAFETY: `entry` is valid for writes for the duration of the call.
    if unsafe { Module32FirstW(snapshot, &mut entry) } == 0 {
        let code = last_error();
        close_handle(snapshot as usize);
        return if code == ERROR_NO_MORE_FILES {
            Ok(out)
        } else {
            Err(code)
        };
    }
    loop {
        out.push((
            wide_to_string(&entry.sz_module),
            wide_to_string(&entry.sz_exe_path),
            entry.mod_base_addr as usize as u64,
            entry.mod_base_size as u64,
        ));
        // SAFETY: `entry` stays valid for the duration of the call.
        if unsafe { Module32NextW(snapshot, &mut entry) } == 0 {
            break;
        }
    }
    close_handle(snapshot as usize);
    Ok(out)
}

/// Injects one relative mouse move with `SendInput`.
pub(crate) fn send_input_mouse(dx: i32, dy: i32) -> Result<(), u32> {
    let input = Input {
        input_type: INPUT_MOUSE,
        pad: 0,
        mi: MouseInput {
            dx,
            dy,
            mouse_data: 0,
            dw_flags: MOUSEEVENTF_MOVE,
            time: 0,
            dw_extra_info: 0,
        },
    };
    // SAFETY: `input` points to one valid INPUT of the size passed along.
    let sent = unsafe { SendInput(1, &input, std::mem::size_of::<Input>() as i32) };
    if sent == 0 {
        Err(last_error())
    } else {
        Ok(())
    }
}

/// Injects one absolute mouse move (`MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE`)
/// to normalized primary-monitor coordinates `0..=65535`.
pub(crate) fn send_input_mouse_absolute(nx: i32, ny: i32) -> Result<(), u32> {
    let input = Input {
        input_type: INPUT_MOUSE,
        pad: 0,
        mi: MouseInput {
            dx: nx.clamp(0, 65_535),
            dy: ny.clamp(0, 65_535),
            mouse_data: 0,
            dw_flags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE,
            time: 0,
            dw_extra_info: 0,
        },
    };
    // SAFETY: `input` points to one valid INPUT of the size passed along.
    let sent = unsafe { SendInput(1, &input, std::mem::size_of::<Input>() as i32) };
    if sent == 0 {
        Err(last_error())
    } else {
        Ok(())
    }
}

/// Absolute-mode step: reads the current cursor position with `GetCursorPos`,
/// adds `(dx, dy)` pixels, clamps to the primary monitor and injects the new
/// position normalized to `0..=65535`.
pub(crate) fn send_input_mouse_absolute_step(dx: i32, dy: i32) -> Result<(), u32> {
    // SAFETY: `point` is a writable POINT.
    let mut point = CursorPoint { x: 0, y: 0 };
    let ok = unsafe { GetCursorPos(&mut point) };
    if ok == 0 {
        let code = last_error();
        return Err(if code == 0 { ERROR_GEN_FAILURE } else { code });
    }
    // SAFETY: GetSystemMetrics has no preconditions.
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    let max_x = i64::from(width.max(2) - 1);
    let max_y = i64::from(height.max(2) - 1);
    let next_x = (i64::from(point.x) + i64::from(dx)).clamp(0, max_x);
    let next_y = (i64::from(point.y) + i64::from(dy)).clamp(0, max_y);
    let nx = ((next_x * 65_535 + max_x / 2) / max_x) as i32;
    let ny = ((next_y * 65_535 + max_y / 2) / max_y) as i32;
    send_input_mouse_absolute(nx, ny)
}

/// Opens `\\\\.\\<port_name>` with `CreateFileW` and configures `8N1` at
/// `baud` through `GetCommState`/`SetCommState`, plus a 500 ms write timeout.
pub(crate) fn open_serial(port_name: &str, baud: u32) -> Result<usize, u32> {
    let device = if port_name.starts_with("\\\\.\\") {
        port_name.to_string()
    } else {
        format!("\\\\.\\{port_name}")
    };
    let device_wide = wide(&device);
    // SAFETY: `device_wide` is a NUL-terminated UTF-16 string that outlives the call.
    let handle = unsafe {
        CreateFileW(
            device_wide.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            0,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            std::ptr::null_mut(),
        )
    };
    if handle == invalid_handle() || handle.is_null() {
        let code = last_error();
        return Err(if code == 0 { ERROR_GEN_FAILURE } else { code });
    }
    // SAFETY: DCB is a POD struct; zeroing is valid.
    let mut dcb: Dcb = unsafe { std::mem::zeroed() };
    dcb.dcblength = std::mem::size_of::<Dcb>() as u32;
    // SAFETY: `handle` is a valid port handle and `dcb` is writable.
    if unsafe { GetCommState(handle, &mut dcb) } == 0 {
        let code = last_error();
        close_handle(handle as usize);
        return Err(if code == 0 { ERROR_GEN_FAILURE } else { code });
    }
    dcb.baud_rate = baud;
    dcb.flags = 1; // fBinary = 1
    dcb.byte_size = 8;
    dcb.parity = 0; // NOPARITY
    dcb.stop_bits = 0; // ONESTOPBIT
                       // SAFETY: `dcb` is a fully initialised DCB for a valid port handle.
    if unsafe { SetCommState(handle, &dcb) } == 0 {
        let code = last_error();
        close_handle(handle as usize);
        return Err(if code == 0 { ERROR_GEN_FAILURE } else { code });
    }
    let timeouts = CommTimeouts {
        read_interval_timeout: 0,
        read_total_timeout_multiplier: 0,
        read_total_timeout_constant: 0,
        write_total_timeout_multiplier: 0,
        write_total_timeout_constant: 500,
    };
    // SAFETY: `timeouts` is a valid COMMTIMEOUTS for the port handle. A failure
    // here only leaves the default timeouts in place, so it is ignored.
    let _ = unsafe { SetCommTimeouts(handle, &timeouts) };
    Ok(handle as usize)
}

/// Writes `data` to a serial handle with `WriteFile`; returns the byte count.
pub(crate) fn write_serial(handle: usize, data: &[u8]) -> Result<usize, u32> {
    let mut written: u32 = 0;
    // SAFETY: `data` is a valid readable slice; `written` is writable.
    let ok = unsafe {
        WriteFile(
            handle as Handle,
            data.as_ptr() as *const c_void,
            data.len() as u32,
            &mut written,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        let code = last_error();
        Err(if code == 0 { ERROR_GEN_FAILURE } else { code })
    } else {
        Ok(written as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win32_struct_layout_sizes_match_sdk_x64() {
        assert_eq!(std::mem::size_of::<ProcessEntry32W>(), 568);
        assert_eq!(std::mem::size_of::<ModuleEntry32W>(), 1080);
        assert_eq!(std::mem::size_of::<MemoryBasicInformation>(), 48);
        assert_eq!(std::mem::size_of::<MouseInput>(), 32);
        assert_eq!(std::mem::size_of::<Input>(), 40);
        assert_eq!(std::mem::size_of::<Dcb>(), 28);
        assert_eq!(std::mem::size_of::<CommTimeouts>(), 20);
    }

    #[test]
    fn memory_basic_information_offsets_match_sdk_x64() {
        let base = std::mem::offset_of!(MemoryBasicInformation, region_size);
        let state = std::mem::offset_of!(MemoryBasicInformation, state);
        let protect = std::mem::offset_of!(MemoryBasicInformation, protect);
        let region_type = std::mem::offset_of!(MemoryBasicInformation, region_type);
        assert_eq!(base, 24);
        assert_eq!(state, 32);
        assert_eq!(protect, 36);
        assert_eq!(region_type, 40);
    }

    #[test]
    fn wide_roundtrip() {
        let encoded = wide("range9.exe");
        assert_eq!(encoded.last().copied(), Some(0));
        assert_eq!(wide_to_string(&encoded), "range9.exe");
        assert_eq!(wide_to_string(&[0u16, 65]), "");
    }
}
