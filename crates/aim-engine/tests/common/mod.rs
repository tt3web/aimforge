//! Shared helpers for the integration tests: an in-memory [`MemoryReader`]
//! with readable regions, a few write helpers and float assertions.
#![allow(dead_code)]

use aim_engine::{EngineError, EngineResult, ErrorCode, MemoryReader, RegionInfo};

/// A region of the mock address space.
pub struct MockRegion {
    pub info: RegionInfo,
    pub bytes: Vec<u8>,
}

/// A simple address-space mock: regions of readable / non-readable memory.
pub struct MockReader {
    regions: Vec<MockRegion>,
}

impl Default for MockReader {
    fn default() -> Self {
        Self::new()
    }
}

impl MockReader {
    pub fn new() -> Self {
        Self {
            regions: Vec::new(),
        }
    }

    /// Adds a region; returns `&mut Self` for chaining.
    pub fn add(
        &mut self,
        base: u64,
        size: u64,
        readable: bool,
        writable: bool,
        kind: &str,
    ) -> &mut Self {
        self.regions.push(MockRegion {
            info: RegionInfo {
                base,
                size,
                readable,
                writable,
                executable: false,
                kind: kind.to_string(),
            },
            bytes: vec![0u8; size as usize],
        });
        self
    }

    fn slice_mut(&mut self, address: u64, len: usize) -> Option<&mut [u8]> {
        for region in self.regions.iter_mut() {
            if address < region.info.base {
                continue;
            }
            let offset = (address - region.info.base) as usize;
            let end = offset.checked_add(len)?;
            if end <= region.bytes.len() {
                return Some(&mut region.bytes[offset..end]);
            }
        }
        None
    }

    pub fn write_bytes(&mut self, address: u64, bytes: &[u8]) {
        if let Some(slot) = self.slice_mut(address, bytes.len()) {
            slot.copy_from_slice(bytes);
        } else {
            panic!(
                "mock write of {} bytes at 0x{address:X} is outside the mock regions",
                bytes.len()
            );
        }
    }

    pub fn write_u64(&mut self, address: u64, value: u64) {
        self.write_bytes(address, &value.to_le_bytes());
    }

    pub fn write_i32(&mut self, address: u64, value: i32) {
        self.write_bytes(address, &value.to_le_bytes());
    }

    pub fn write_i64(&mut self, address: u64, value: i64) {
        self.write_bytes(address, &value.to_le_bytes());
    }

    pub fn write_f32(&mut self, address: u64, value: f32) {
        self.write_bytes(address, &value.to_le_bytes());
    }
}

impl MemoryReader for MockReader {
    fn read(&self, address: u64, out: &mut [u8]) -> EngineResult<()> {
        if out.is_empty() {
            return Ok(());
        }
        for region in &self.regions {
            if !region.info.readable || address < region.info.base {
                continue;
            }
            let offset = (address - region.info.base) as usize;
            let Some(end) = offset.checked_add(out.len()) else {
                continue;
            };
            if let Some(source) = region.bytes.get(offset..end) {
                out.copy_from_slice(source);
                return Ok(());
            }
        }
        Err(EngineError::new(
            ErrorCode::ReadFailed,
            format!("mock read of {} bytes at 0x{address:X} failed", out.len()),
        ))
    }

    fn is_readable(&self, address: u64, len: usize) -> bool {
        if len == 0 {
            return true;
        }
        for region in &self.regions {
            if !region.info.readable || address < region.info.base {
                continue;
            }
            let offset = (address - region.info.base) as usize;
            if offset
                .checked_add(len)
                .map_or(false, |end| end <= region.bytes.len())
            {
                return true;
            }
        }
        false
    }

    fn regions(&self) -> EngineResult<Vec<RegionInfo>> {
        Ok(self
            .regions
            .iter()
            .map(|region| region.info.clone())
            .collect())
    }
}

/// Asserts two `f32` values are equal within `eps`.
#[track_caller]
pub fn assert_close(left: f32, right: f32, eps: f32) {
    assert!(
        (left - right).abs() <= eps,
        "expected {left} ≈ {right} (eps {eps}, diff {})",
        (left - right).abs()
    );
}
