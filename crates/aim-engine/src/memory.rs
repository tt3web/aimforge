//! Process memory access: attach to a process, enumerate its modules, query
//! regions and read memory. Windows uses raw `kernel32` FFI declared in
//! [`crate::winapi`]; every other platform compiles to `Unsupported` stubs.

use serde::Serialize;

use crate::chain::MemoryReader;
use crate::error::{EngineError, EngineResult, ErrorCode};

/// Window state / protection flags (from `winnt.h`).
pub(crate) const MEM_COMMIT: u32 = 0x1000;
pub(crate) const PAGE_NOACCESS: u32 = 0x01;
pub(crate) const PAGE_READWRITE: u32 = 0x04;
pub(crate) const PAGE_WRITECOPY: u32 = 0x08;
pub(crate) const PAGE_EXECUTE: u32 = 0x10;
pub(crate) const PAGE_EXECUTE_READ: u32 = 0x20;
pub(crate) const PAGE_EXECUTE_READWRITE: u32 = 0x40;
pub(crate) const PAGE_EXECUTE_WRITECOPY: u32 = 0x80;
pub(crate) const PAGE_GUARD: u32 = 0x100;
/// `MEM_IMAGE` allocation type.
pub(crate) const MEM_IMAGE: u32 = 0x0100_0000;
/// `MEM_MAPPED` allocation type.
pub(crate) const MEM_MAPPED: u32 = 0x0004_0000;
/// `MEM_PRIVATE` allocation type.
pub(crate) const MEM_PRIVATE: u32 = 0x0002_0000;
/// First address walked by [`ProcessReader::regions`]: allocation granularity.
const FIRST_WALK_ADDRESS: u64 = 0x1_0000;
/// Upper bound on `VirtualQueryEx` steps while walking the address space.
const MAX_WALK_STEPS: u32 = 2_000_000;

/// A committed memory region of a process.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegionInfo {
    /// Base address of the region.
    pub base: u64,
    /// Region size in bytes.
    pub size: u64,
    /// Committed and readable (not `PAGE_NOACCESS`, not `PAGE_GUARD`).
    pub readable: bool,
    /// Readable and writable.
    pub writable: bool,
    /// Readable and executable.
    pub executable: bool,
    /// `"private"`, `"image"`, `"mapped"` or `"virtual"`.
    pub kind: String,
}

/// A loaded module (executable or DLL) of a process.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleInfo {
    /// Module file name (`range9.exe`, `kernel32.dll`, ...).
    pub name: String,
    /// Full path reported by the loader snapshot.
    pub path: String,
    /// Load base address.
    pub base: u64,
    /// Size of the module image in bytes.
    pub size: u64,
}

/// A handle to another process with `PROCESS_QUERY_INFORMATION | PROCESS_VM_READ`.
///
/// The handle is closed by [`Drop`]. On non-Windows targets the type still
/// exists but every method fails with [`ErrorCode::Unsupported`].
pub struct ProcessReader {
    #[cfg(windows)]
    handle: usize,
    pid: u32,
    /// True when the handle was opened with `PROCESS_VM_WRITE | PROCESS_VM_OPERATION`.
    writable: bool,
}

impl ProcessReader {
    /// Opens the process `pid` with `PROCESS_QUERY_INFORMATION | PROCESS_VM_READ`.
    ///
    /// Failure returns `ProcessAttachFailed` with the Windows error code.
    #[cfg(windows)]
    pub fn attach(pid: u32) -> EngineResult<Self> {
        match crate::winapi::open_process(pid) {
            Ok(handle) => Ok(Self {
                handle,
                pid,
                writable: false,
            }),
            Err(os_code) => Err(EngineError::new(
                ErrorCode::ProcessAttachFailed,
                format!("failed to open process {pid} with PROCESS_QUERY_INFORMATION | PROCESS_VM_READ: os error {os_code}"),
            )),
        }
    }

    /// Opens the process `pid` with write access too
    /// (`PROCESS_VM_WRITE | PROCESS_VM_OPERATION`), required by the angle sink.
    #[cfg(windows)]
    pub fn attach_write(pid: u32) -> EngineResult<Self> {
        match crate::winapi::open_process_write(pid) {
            Ok(handle) => Ok(Self {
                handle,
                pid,
                writable: true,
            }),
            Err(os_code) => Err(EngineError::new(
                ErrorCode::ProcessAttachFailed,
                format!("failed to open process {pid} with PROCESS_VM_WRITE | PROCESS_VM_OPERATION: os error {os_code}"),
            )),
        }
    }

    /// Non-Windows stub: always `Unsupported`.
    #[cfg(not(windows))]
    pub fn attach(_pid: u32) -> EngineResult<Self> {
        Err(EngineError::unsupported("process attach"))
    }

    /// Non-Windows stub: always `Unsupported`.
    #[cfg(not(windows))]
    pub fn attach_write(_pid: u32) -> EngineResult<Self> {
        Err(EngineError::unsupported("process attach with write access"))
    }

    /// Process id this reader is attached to.
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// `true` while the attached process is still alive.
    pub fn is_alive(&self) -> bool {
        #[cfg(windows)]
        return self.is_alive_win();
        #[cfg(not(windows))]
        return true;
    }

    #[cfg(windows)]
    fn is_alive_win(&self) -> bool {
        const STILL_ACTIVE: u32 = 259;
        unsafe extern "system" {
            fn GetExitCodeProcess(handle: usize, exit_code: *mut u32) -> i32;
        }
        let mut exit_code = 0u32;
        // SAFETY: `self.handle` is a valid process handle owned by this reader;
        // `exit_code` is a valid out-parameter.
        unsafe {
            if GetExitCodeProcess(self.handle, &mut exit_code) == 0 {
                return false;
            }
        }
        exit_code == STILL_ACTIVE
    }

    /// Whether this handle was opened with write access.
    pub fn writable(&self) -> bool {
        self.writable
    }

    /// Writes `bytes` at `address` (the handle must have been opened with
    /// [`ProcessReader::attach_write`]). Fails loud when the handle is read-only.
    #[cfg(windows)]
    pub fn write(&self, address: u64, bytes: &[u8]) -> EngineResult<()> {
        if !self.writable {
            return Err(EngineError::new(
                ErrorCode::SinkWriteFailed,
                format!("write of {} bytes at 0x{address:X} rejected: process handle is read-only (use ProcessReader::attach_write)", bytes.len()),
            ));
        }
        match crate::winapi::write_process_memory(self.handle, address, bytes) {
            Ok(()) => Ok(()),
            Err(os_code) => Err(EngineError::new(
                ErrorCode::SinkWriteFailed,
                format!("write of {} bytes at 0x{address:X} failed: os error {os_code}", bytes.len()),
            )),
        }
    }

    /// Non-Windows stub: always `Unsupported`.
    #[cfg(not(windows))]
    pub fn write(&self, _address: u64, _bytes: &[u8]) -> EngineResult<()> {
        Err(EngineError::unsupported("process memory writes"))
    }

    /// Enumerates the modules of the process through a Toolhelp snapshot
    /// (`TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32`), in snapshot order.
    #[cfg(windows)]
    pub fn modules(&self) -> EngineResult<Vec<ModuleInfo>> {
        match crate::winapi::snapshot_modules(self.pid) {
            Ok(entries) => Ok(entries
                .into_iter()
                .map(|(name, path, base, size)| ModuleInfo {
                    name,
                    path,
                    base,
                    size,
                })
                .collect()),
            Err(os_code) => Err(EngineError::new(
                ErrorCode::ProcessAttachFailed,
                format!(
                    "failed to enumerate modules of process {}: os error {os_code}",
                    self.pid
                ),
            )),
        }
    }

    /// Non-Windows stub: always `Unsupported`.
    #[cfg(not(windows))]
    pub fn modules(&self) -> EngineResult<Vec<ModuleInfo>> {
        Err(EngineError::unsupported("module enumeration"))
    }

    /// Finds a loaded module by name. Matching is case-insensitive against the
    /// module name, the path basename or the full path; when `name` has no
    /// dot, `name + ".exe"` is also accepted.
    pub fn module(&self, name: &str) -> EngineResult<ModuleInfo> {
        let target = name.trim().to_lowercase();
        if target.is_empty() {
            return Err(EngineError::new(
                ErrorCode::ModuleNotFound,
                format!("module name is empty (process {})", self.pid),
            ));
        }
        let mut candidates = vec![target.clone()];
        if !target.contains('.') {
            candidates.push(format!("{target}.exe"));
        }
        for module in self.modules()? {
            let module_name = module.name.to_lowercase();
            let base_name = module
                .path
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or("")
                .to_lowercase();
            let full_path = module.path.to_lowercase();
            if candidates.iter().any(|candidate| {
                *candidate == module_name || *candidate == base_name || *candidate == full_path
            }) {
                return Ok(module);
            }
        }
        Err(EngineError::new(
            ErrorCode::ModuleNotFound,
            format!("module '{name}' not found in process {}", self.pid),
        ))
    }

    /// Queries the memory region that contains `address` with `VirtualQueryEx`.
    ///
    /// `readable` is `false` for uncommitted regions, `PAGE_NOACCESS` and
    /// `PAGE_GUARD` pages.
    #[cfg(windows)]
    pub fn query(&self, address: u64) -> EngineResult<RegionInfo> {
        match crate::winapi::virtual_query(self.handle, address) {
            Ok(raw) => Ok(region_from_raw(
                raw.base,
                raw.size,
                raw.state,
                raw.protect,
                raw.allocation_type,
            )),
            Err(os_code) => Err(EngineError::new(
                ErrorCode::RegionQueryFailed,
                format!("VirtualQueryEx failed at 0x{address:X}: os error {os_code}"),
            )),
        }
    }

    /// Non-Windows stub: always `Unsupported`.
    #[cfg(not(windows))]
    pub fn query(&self, _address: u64) -> EngineResult<RegionInfo> {
        Err(EngineError::unsupported("memory region queries"))
    }

    /// Reads the module image of `module` into a buffer of `module.size` bytes.
    ///
    /// * `module.size > max_bytes` → `ModuleTooLarge` (the read is refused, not
    ///   truncated);
    /// * unreadable pages (or failed page reads) are zero-filled so scanning
    ///   and signature matching still work on image gaps.
    #[cfg(windows)]
    pub fn read_module_image(
        &self,
        module: &ModuleInfo,
        max_bytes: usize,
    ) -> EngineResult<Vec<u8>> {
        let size = module.size;
        if size == 0 {
            return Ok(Vec::new());
        }
        if size > max_bytes as u64 {
            return Err(EngineError::new(
                ErrorCode::ModuleTooLarge,
                format!(
                    "module '{}' is {size} bytes, which exceeds the {max_bytes}-byte image read limit",
                    module.name
                ),
            ));
        }
        let total = size as usize;
        let mut buffer = vec![0u8; total];
        let mut cursor: u64 = 0;
        while cursor < size {
            let address = match module.base.checked_add(cursor) {
                Some(value) => value,
                None => {
                    return Err(EngineError::new(
                        ErrorCode::RegionQueryFailed,
                        format!(
                            "module '{}' base 0x{:X} + {cursor} overflows the address space",
                            module.name, module.base
                        ),
                    ));
                }
            };
            let region = self.query(address)?;
            let region_end = match region.base.checked_add(region.size) {
                Some(value) if region.size > 0 && address >= region.base && address < value => {
                    value
                }
                _ => {
                    return Err(EngineError::new(
                        ErrorCode::RegionQueryFailed,
                        format!(
                            "VirtualQueryEx returned an unusable region (base 0x{:X}, size {}) for module '{}' at 0x{address:X}",
                            region.base, region.size, module.name
                        ),
                    ));
                }
            };
            let chunk = (region_end - address).min(size - cursor) as usize;
            if region.readable {
                let start = cursor as usize;
                let slice = &mut buffer[start..start + chunk];
                // A failed page read leaves the chunk zero-filled (best effort).
                let _ = crate::winapi::read_process_memory(self.handle, address, slice);
            }
            cursor += chunk as u64;
        }
        Ok(buffer)
    }

    /// Non-Windows stub: always `Unsupported`.
    #[cfg(not(windows))]
    pub fn read_module_image(
        &self,
        _module: &ModuleInfo,
        _max_bytes: usize,
    ) -> EngineResult<Vec<u8>> {
        Err(EngineError::unsupported("module image reads"))
    }
}

#[cfg(windows)]
impl Drop for ProcessReader {
    fn drop(&mut self) {
        crate::winapi::close_handle(self.handle);
    }
}

#[cfg(windows)]
impl MemoryReader for ProcessReader {
    fn read(&self, address: u64, out: &mut [u8]) -> EngineResult<()> {
        if out.is_empty() {
            return Ok(());
        }
        match crate::winapi::read_process_memory(self.handle, address, out) {
            Ok(()) => Ok(()),
            Err(os_code) => Err(EngineError::new(
                ErrorCode::ReadFailed,
                format!(
                    "read of {} bytes at 0x{address:X} failed: os error {os_code}",
                    out.len()
                ),
            )),
        }
    }

    fn is_readable(&self, address: u64, len: usize) -> bool {
        if len == 0 {
            return true;
        }
        let Some(end) = address.checked_add(len as u64) else {
            return false;
        };
        if address < 0x1_0000 || end > 0x0000_8000_0000_0000 {
            return false;
        }
        let mut cursor = address;
        while cursor < end {
            match self.query(cursor) {
                Ok(region) => {
                    let Some(region_end) = region.base.checked_add(region.size) else {
                        return false;
                    };
                    if !region.readable
                        || region.size == 0
                        || cursor < region.base
                        || cursor >= region_end
                    {
                        return false;
                    }
                    cursor = region_end.min(end);
                }
                Err(_) => return false,
            }
        }
        true
    }

    fn regions(&self) -> EngineResult<Vec<RegionInfo>> {
        let mut regions = Vec::new();
        let mut address: u64 = FIRST_WALK_ADDRESS;
        let max_user = self.max_user_address();
        let mut steps: u32 = 0;
        while address <= max_user && steps < MAX_WALK_STEPS {
            steps += 1;
            match self.query(address) {
                Ok(region) => {
                    if region.size == 0 {
                        break;
                    }
                    let next = match region.base.checked_add(region.size) {
                        Some(next) if next > address => next,
                        _ => address.saturating_add(0x1000),
                    };
                    if region.readable {
                        regions.push(region);
                    }
                    if next <= address {
                        break;
                    }
                    address = next;
                }
                Err(_) => break,
            }
        }
        Ok(regions)
    }
}

#[cfg(not(windows))]
impl MemoryReader for ProcessReader {
    fn read(&self, _address: u64, _out: &mut [u8]) -> EngineResult<()> {
        Err(EngineError::unsupported("process memory reads"))
    }

    fn is_readable(&self, _address: u64, _len: usize) -> bool {
        false
    }

    fn regions(&self) -> EngineResult<Vec<RegionInfo>> {
        Err(EngineError::unsupported("process region enumeration"))
    }
}

/// Converts raw `VirtualQueryEx` fields into a [`RegionInfo`].
#[cfg(windows)]
fn region_from_raw(
    base: u64,
    size: u64,
    state: u32,
    protect: u32,
    allocation_type: u32,
) -> RegionInfo {
    let base_protect = protect & 0xFF;
    let committed = state == MEM_COMMIT;
    let readable = committed
        && base_protect != 0
        && base_protect != PAGE_NOACCESS
        && (protect & PAGE_GUARD) == 0;
    let writable = readable
        && matches!(
            base_protect,
            PAGE_READWRITE | PAGE_WRITECOPY | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY
        );
    let executable = readable
        && matches!(
            base_protect,
            PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY
        );
    let kind = match allocation_type {
        MEM_IMAGE => "image",
        MEM_MAPPED => "mapped",
        MEM_PRIVATE => "private",
        _ => "virtual",
    };
    RegionInfo {
        base,
        size,
        readable,
        writable,
        executable,
        kind: kind.to_string(),
    }
}

/// Reads a little-endian `u64` at `address`.
pub fn read_u64(reader: &dyn MemoryReader, address: u64) -> EngineResult<u64> {
    let mut bytes = [0u8; 8];
    reader.read(address, &mut bytes)?;
    Ok(u64::from_le_bytes(bytes))
}

/// Reads a little-endian `u32` at `address`.
pub fn read_u32(reader: &dyn MemoryReader, address: u64) -> EngineResult<u32> {
    let mut bytes = [0u8; 4];
    reader.read(address, &mut bytes)?;
    Ok(u32::from_le_bytes(bytes))
}

/// Reads a little-endian `i32` at `address`.
pub fn read_i32(reader: &dyn MemoryReader, address: u64) -> EngineResult<i32> {
    let mut bytes = [0u8; 4];
    reader.read(address, &mut bytes)?;
    Ok(i32::from_le_bytes(bytes))
}

/// Reads a little-endian `f32` at `address`.
pub fn read_f32(reader: &dyn MemoryReader, address: u64) -> EngineResult<f32> {
    let mut bytes = [0u8; 4];
    reader.read(address, &mut bytes)?;
    Ok(f32::from_le_bytes(bytes))
}

/// Reads 16 little-endian `f32` values (a 4x4 matrix) starting at `address`.
pub fn read_f32x16(reader: &dyn MemoryReader, address: u64) -> EngineResult<[f32; 16]> {
    let mut bytes = [0u8; 64];
    reader.read(address, &mut bytes)?;
    let mut out = [0f32; 16];
    for (index, slot) in out.iter_mut().enumerate() {
        let at = index * 4;
        *slot = f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    }
    Ok(out)
}

/// Reads `len` bytes at `address`.
pub fn read_bytes(reader: &dyn MemoryReader, address: u64, len: usize) -> EngineResult<Vec<u8>> {
    if len == 0 {
        return Ok(Vec::new());
    }
    let mut buffer = vec![0u8; len];
    reader.read(address, &mut buffer)?;
    Ok(buffer)
}
