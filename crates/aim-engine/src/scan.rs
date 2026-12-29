//! Memory value scanner: `first_scan` finds a value in readable regions,
//! `next_scan` filters the surviving candidates by comparing the new value
//! against the previous snapshot.
//!
//! Scans are cancellable (`cancel: &dyn Fn() -> bool`) and report progress
//! after every chunk ([`ScanProgress`]). `first_scan` returns the partial
//! result when cancelled; `next_scan` returns an empty result when cancelled.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::chain::MemoryReader;
use crate::error::{EngineError, EngineResult, ErrorCode};
use crate::memory::RegionInfo;

/// Size of one read chunk of `first_scan` (1 MiB).
const CHUNK_SIZE: usize = 1024 * 1024;

/// Value type of a memory scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScanValueType {
    /// Signed 32-bit integer.
    I32,
    /// Unsigned 32-bit integer.
    U32,
    /// Signed 64-bit integer.
    I64,
    /// 32-bit float.
    F32,
    /// 64-bit float.
    F64,
}

impl ScanValueType {
    /// Size in bytes of one value of this type.
    pub fn size(self) -> usize {
        match self {
            ScanValueType::I32 | ScanValueType::U32 | ScanValueType::F32 => 4,
            ScanValueType::I64 | ScanValueType::F64 => 8,
        }
    }

    /// Name used in error messages (`i32`, `f32`, ...).
    pub fn name(self) -> &'static str {
        match self {
            ScanValueType::I32 => "i32",
            ScanValueType::U32 => "u32",
            ScanValueType::I64 => "i64",
            ScanValueType::F32 => "f32",
            ScanValueType::F64 => "f64",
        }
    }

    /// Parses user text into the left-aligned little-endian byte pattern of
    /// the value (the unused tail of the 8-byte array stays zero).
    ///
    /// Integers accept decimal or `0x`/`0X` hex (with an optional sign for
    /// signed types); floats accept anything `f64::from_str` accepts, but
    /// `NaN` and infinities are rejected. Any failure is
    /// [`ErrorCode::InvalidRequest`] naming the type and the text.
    pub fn parse(self, text: &str) -> EngineResult<[u8; 8]> {
        let trimmed = text.trim();
        let mut out = [0u8; 8];
        match self {
            ScanValueType::I32 => {
                let value = parse_i64_like(trimmed, i32::MIN as i128, i32::MAX as i128)
                    .ok_or_else(|| {
                        invalid_value(
                            self,
                            text,
                            "expected a decimal or 0x-hex integer in the i32 range",
                        )
                    })?;
                out[..4].copy_from_slice(&(value as i32).to_le_bytes());
            }
            ScanValueType::U32 => {
                if trimmed.starts_with('-') {
                    return Err(invalid_value(self, text, "a u32 value cannot be negative"));
                }
                let unsigned = parse_unsigned_magnitude(trimmed).ok_or_else(|| {
                    invalid_value(
                        self,
                        text,
                        "expected a decimal or 0x-hex integer in the u32 range",
                    )
                })?;
                let value = u32::try_from(unsigned).map_err(|_| {
                    invalid_value(
                        self,
                        text,
                        "value does not fit in a 32-bit unsigned integer",
                    )
                })?;
                out[..4].copy_from_slice(&value.to_le_bytes());
            }
            ScanValueType::I64 => {
                let value = parse_i64_like(trimmed, i64::MIN as i128, i64::MAX as i128)
                    .ok_or_else(|| {
                        invalid_value(
                            self,
                            text,
                            "expected a decimal or 0x-hex integer in the i64 range",
                        )
                    })?;
                out.copy_from_slice(&(value as i64).to_le_bytes());
            }
            ScanValueType::F32 => {
                let value = parse_finite_f64(trimmed)
                    .ok_or_else(|| invalid_value(self, text, "expected a finite decimal number"))?;
                let narrowed = value as f32;
                if !narrowed.is_finite() {
                    return Err(invalid_value(
                        self,
                        text,
                        "value is not finite when stored as f32",
                    ));
                }
                out[..4].copy_from_slice(&narrowed.to_le_bytes());
            }
            ScanValueType::F64 => {
                let value = parse_finite_f64(trimmed)
                    .ok_or_else(|| invalid_value(self, text, "expected a finite decimal number"))?;
                out.copy_from_slice(&value.to_le_bytes());
            }
        }
        Ok(out)
    }

    /// Formats the left-aligned little-endian bytes as text.
    pub fn format(self, bytes: &[u8]) -> String {
        let raw = padded(bytes);
        match self {
            ScanValueType::I32 => i32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]).to_string(),
            ScanValueType::U32 => u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]).to_string(),
            ScanValueType::I64 => i64::from_le_bytes(raw).to_string(),
            ScanValueType::F32 => f32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]).to_string(),
            ScanValueType::F64 => f64::from_le_bytes(raw).to_string(),
        }
    }

    /// Numeric comparison of two value byte patterns: returns the ordering of
    /// `old` relative to `new` (`old.cmp(&new)`), so `Ordering::Less` means the
    /// value increased from `old` to `new`.
    ///
    /// Floats compare with `total_cmp`, so NaN never makes the comparison
    /// ambiguous or panicky (any change from or to NaN is reported as a
    /// change rather than as "unchanged").
    pub fn cmp_values(self, old: &[u8], new: &[u8]) -> Ordering {
        let a = padded(old);
        let b = padded(new);
        match self {
            ScanValueType::I32 => {
                let left = i32::from_le_bytes([a[0], a[1], a[2], a[3]]);
                let right = i32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                left.cmp(&right)
            }
            ScanValueType::U32 => {
                let left = u32::from_le_bytes([a[0], a[1], a[2], a[3]]);
                let right = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                left.cmp(&right)
            }
            ScanValueType::I64 => i64::from_le_bytes(a).cmp(&i64::from_le_bytes(b)),
            ScanValueType::F32 => {
                let left = f32::from_le_bytes([a[0], a[1], a[2], a[3]]);
                let right = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                left.total_cmp(&right)
            }
            ScanValueType::F64 => f64::from_le_bytes(a).total_cmp(&f64::from_le_bytes(b)),
        }
    }
}

/// Comparison mode of `next_scan`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScanCompare {
    /// Current value equals the needle.
    Exact,
    /// Current value differs from the previous scan's value.
    Changed,
    /// Current value equals the previous scan's value.
    Unchanged,
    /// Current value is greater than the previous scan's value.
    Increased,
    /// Current value is less than the previous scan's value.
    Decreased,
}

/// A surviving address with the bytes found by the previous and the current
/// scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanCandidate {
    /// Address of the value.
    pub address: u64,
    /// Value bytes recorded by the previous scan.
    pub previous: [u8; 8],
    /// Value bytes recorded by the current scan.
    pub current: [u8; 8],
}

/// Tuning of `first_scan`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanOptions {
    /// Type of the value.
    pub value_type: ScanValueType,
    /// Required byte alignment of the address (1, 2, 4 or 8).
    pub alignment: u32,
    /// Only scan writable regions.
    pub writable_only: bool,
    /// Stop once this many candidates were collected.
    pub max_results: usize,
    /// Skip regions bigger than this (they still count towards `total_bytes`).
    pub max_region_size: u64,
    /// Stop after this many bytes were scanned.
    pub max_bytes_scanned: u64,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            value_type: ScanValueType::I32,
            alignment: 4,
            writable_only: true,
            max_results: 200_000,
            max_region_size: 256 * 1024 * 1024,
            max_bytes_scanned: 512 * 1024 * 1024,
        }
    }
}

/// Progress snapshot passed to the `first_scan` callback after every chunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScanProgress {
    /// Bytes scanned so far.
    pub scanned_bytes: u64,
    /// Total bytes of the eligible regions.
    pub total_bytes: u64,
    /// Candidates found so far.
    pub candidates: usize,
}

/// First scan: finds every aligned occurrence of `needle[..value_type.size()]`
/// in the eligible regions.
///
/// * `alignment` must be 1, 2, 4 or 8 (else `InvalidRequest`);
/// * regions are filtered to readable (and writable when
///   `opts.writable_only`); regions larger than `opts.max_region_size` are
///   skipped but still counted in `total_bytes`;
/// * memory is read in 1 MiB chunks with an overlap of `size - 1` bytes so
///   matches crossing a chunk boundary are found;
/// * a failed chunk read is skipped (not fatal);
/// * scanning stops at `max_results`, `max_bytes_scanned`, or when `cancel()`
///   returns `true` (the candidates found so far are returned).
///
/// `on_progress` is called once with the initial state and then after every
/// chunk.
pub fn first_scan(
    reader: &dyn MemoryReader,
    needle: &[u8; 8],
    value_type: ScanValueType,
    opts: &ScanOptions,
    cancel: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(ScanProgress),
) -> EngineResult<Vec<ScanCandidate>> {
    if !matches!(opts.alignment, 1 | 2 | 4 | 8) {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            format!(
                "invalid scan alignment {} (expected 1, 2, 4 or 8)",
                opts.alignment
            ),
        ));
    }
    let width = value_type.size();
    let needle_bytes = &needle[..width];
    let regions = reader.regions()?;
    let eligible: Vec<&RegionInfo> = regions
        .iter()
        .filter(|region| {
            region.readable && region.size > 0 && (!opts.writable_only || region.writable)
        })
        .collect();
    let total_bytes = eligible
        .iter()
        .fold(0u64, |acc, region| acc.saturating_add(region.size));
    let mut progress = ScanProgress {
        scanned_bytes: 0,
        total_bytes,
        candidates: 0,
    };
    on_progress(progress);
    let mut candidates: Vec<ScanCandidate> = Vec::new();
    if opts.max_results == 0 || opts.max_bytes_scanned == 0 {
        return Ok(candidates);
    }

    'regions: for region in eligible {
        if cancel() {
            break;
        }
        if region.size > opts.max_region_size {
            continue;
        }
        let Some(region_end) = region.base.checked_add(region.size) else {
            continue;
        };
        let mut chunk_start = region.base;
        let mut buffer: Vec<u8> = Vec::new();
        while chunk_start < region_end {
            if cancel() {
                break 'regions;
            }
            if progress.scanned_bytes >= opts.max_bytes_scanned {
                break 'regions;
            }
            let remaining = region_end - chunk_start;
            let budget =
                (opts.max_bytes_scanned - progress.scanned_bytes).min(usize::MAX as u64) as usize;
            let window = (remaining.min(CHUNK_SIZE as u64) as usize).min(budget);
            if window == 0 {
                break 'regions;
            }
            // One extra `width - 1` bytes so a value crossing the window end is
            // still fully readable; clamped at the end of the region.
            let read_len = ((window as u64) + (width as u64 - 1)).min(remaining) as usize;
            buffer.clear();
            buffer.resize(read_len, 0);
            if reader.read(chunk_start, &mut buffer).is_ok() {
                let mut offset = 0usize;
                while offset < window && offset + width <= read_len {
                    let address = chunk_start + offset as u64;
                    if address % u64::from(opts.alignment) == 0
                        && buffer[offset..offset + width] == *needle_bytes
                    {
                        candidates.push(ScanCandidate {
                            address,
                            previous: *needle,
                            current: *needle,
                        });
                        if candidates.len() >= opts.max_results {
                            progress.scanned_bytes =
                                progress.scanned_bytes.saturating_add(offset as u64);
                            progress.candidates = candidates.len();
                            on_progress(progress);
                            return Ok(candidates);
                        }
                    }
                    offset += 1;
                }
            }
            progress.scanned_bytes = progress.scanned_bytes.saturating_add(window as u64);
            progress.candidates = candidates.len();
            on_progress(progress);
            chunk_start = match chunk_start.checked_add(window as u64) {
                Some(next) => next,
                None => break 'regions,
            };
        }
    }
    Ok(candidates)
}

/// Filters candidates of a previous scan.
///
/// Each candidate is re-read (`value_type.size()` bytes; unreadable
/// candidates are dropped) and kept according to `compare`:
///
/// * `Exact` – current bytes equal `needle` (all candidates are dropped when
///   `needle` is `None`);
/// * `Changed` / `Unchanged` / `Increased` / `Decreased` – compare the previous
///   value with the current one via [`ScanValueType::cmp_values`] (which
///   returns the ordering of the old value relative to the new one):
///   `Changed` = not equal, `Unchanged` = equal, `Increased` = `previous <
///   current`, `Decreased` = `previous > current`.
///
/// When kept, `previous` becomes the old `current` and `current` the newly read
/// bytes. If `cancel()` returns `true`, an empty result is returned.
pub fn next_scan(
    reader: &dyn MemoryReader,
    candidates: Vec<ScanCandidate>,
    value_type: ScanValueType,
    compare: ScanCompare,
    needle: Option<&[u8; 8]>,
    cancel: &dyn Fn() -> bool,
) -> Vec<ScanCandidate> {
    if candidates.is_empty() {
        return Vec::new();
    }
    let width = value_type.size();
    let needle_bytes = needle.map(|value| &value[..width]);
    if compare == ScanCompare::Exact && needle_bytes.is_none() {
        return Vec::new();
    }
    let mut kept: Vec<ScanCandidate> = Vec::with_capacity(candidates.len());
    let mut buffer = [0u8; 8];
    for candidate in candidates {
        if cancel() {
            return Vec::new();
        }
        if reader
            .read(candidate.address, &mut buffer[..width])
            .is_err()
        {
            continue;
        }
        let mut current = [0u8; 8];
        current[..width].copy_from_slice(&buffer[..width]);
        let ordering = value_type.cmp_values(&candidate.current, &current);
        let keep = match compare {
            ScanCompare::Exact => needle_bytes.map_or(false, |needle| &current[..width] == needle),
            ScanCompare::Changed => ordering != Ordering::Equal,
            ScanCompare::Unchanged => ordering == Ordering::Equal,
            // `cmp_values(previous, current)`: Less means current > previous.
            ScanCompare::Increased => ordering == Ordering::Less,
            ScanCompare::Decreased => ordering == Ordering::Greater,
        };
        if keep {
            kept.push(ScanCandidate {
                address: candidate.address,
                previous: candidate.current,
                current,
            });
        }
    }
    kept
}

fn padded(bytes: &[u8]) -> [u8; 8] {
    let mut raw = [0u8; 8];
    let count = bytes.len().min(8);
    raw[..count].copy_from_slice(&bytes[..count]);
    raw
}

fn invalid_value(value_type: ScanValueType, text: &str, reason: &str) -> EngineError {
    EngineError::new(
        ErrorCode::InvalidRequest,
        format!("invalid {} value '{text}': {reason}", value_type.name()),
    )
}

/// Parses the unsigned magnitude of an integer literal (decimal or 0x hex).
fn parse_unsigned_magnitude(text: &str) -> Option<u128> {
    if text.is_empty() {
        return None;
    }
    if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        if hex.is_empty() || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        u128::from_str_radix(hex, 16).ok()
    } else {
        if !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        text.parse::<u128>().ok()
    }
}

/// Parses a signed integer literal into `[min, max]`.
fn parse_i64_like(text: &str, min: i128, max: i128) -> Option<i128> {
    if text.is_empty() {
        return None;
    }
    let (negative, rest) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let magnitude = parse_unsigned_magnitude(rest)?;
    let signed = if negative {
        -(magnitude as i128)
    } else {
        magnitude as i128
    };
    if signed < min || signed > max {
        return None;
    }
    Some(signed)
}

/// Parses a finite `f64`; rejects NaN and infinities.
fn parse_finite_f64(text: &str) -> Option<f64> {
    let value = text.parse::<f64>().ok()?;
    if value.is_finite() {
        Some(value)
    } else {
        None
    }
}
