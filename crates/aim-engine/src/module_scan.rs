//! PE header parsing and chunked module scanning.
//!
//! AOB signatures are resolved against the mapped image of a loaded module.
//! Large UE builds ship 80-100 MiB `.text` sections, so the image is never
//! copied whole: the PE header is read through the [`MemoryReader`]
//! (`DOS header -> NT headers -> section table`), only sections with
//! `IMAGE_SCN_MEM_EXECUTE` are scanned (plus `.rdata` when a signature is not
//! found in code), and every range is read in 8 MiB windows with a 256-byte
//! tail overlap. One buffer is reused for every window. The same chunker
//! drives [`crate::pointer_scan`].
//!
//! Ranges are clamped by the section's `VirtualSize` (falling back to
//! `SizeOfRawData` when it is zero), by the mapped module size and by
//! `SizeOfImage`, then intersected with the committed readable regions, so
//! uncommitted pages are skipped.

use crate::chain::MemoryReader;
use crate::error::{EngineError, EngineResult, ErrorCode};
use crate::pattern::AobPattern;

/// Size of one read window (8 MiB).
pub const SCAN_CHUNK_BYTES: usize = 8 * 1024 * 1024;
/// Bytes of the next window re-read at the end of every chunk so a match is
/// never split by a chunk boundary.
pub const SCAN_TAIL_OVERLAP: usize = 256;
/// Soft warning threshold for the total bytes scanned by one operation. The
/// scan is never refused; above this size it only warns.
pub const SCAN_SOFT_WARNING_BYTES: u64 = 512 * 1024 * 1024;
/// `IMAGE_SCN_MEM_EXECUTE` (`winnt.h`).
pub const IMAGE_SCN_MEM_EXECUTE: u32 = 0x2000_0000;

/// Sections a PE image can have at most (`winnt.h`).
const MAX_PE_SECTIONS: usize = 96;
const PE32_MAGIC: u16 = 0x10B;
const PE32_PLUS_MAGIC: u16 = 0x20B;
const DOS_HEADER_BYTES: usize = 0x40;
const NT_HEADERS_BYTES: usize = 24;
const OPTIONAL_HEADER_BYTES: usize = 0x40;
const SECTION_HEADER_BYTES: usize = 40;

/// One entry of the PE section table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeSection {
    /// Section name (`".text"`, `".rdata"`, ...), NUL padding stripped.
    pub name: String,
    /// Virtual address relative to the module base.
    pub rva: u64,
    /// `VirtualSize` (bytes the section occupies in memory).
    pub virtual_size: u64,
    /// `SizeOfRawData` (bytes on disk).
    pub raw_size: u64,
    /// `IMAGE_SECTION_HEADER.Characteristics`.
    pub characteristics: u32,
}

impl PeSection {
    /// `IMAGE_SCN_MEM_EXECUTE` is set.
    pub fn is_executable(&self) -> bool {
        self.characteristics & IMAGE_SCN_MEM_EXECUTE != 0
    }

    /// The section is `.rdata` (the read-only data fallback).
    pub fn is_rdata(&self) -> bool {
        self.name.eq_ignore_ascii_case(".rdata")
    }

    /// Bytes the section occupies in the mapped image: `VirtualSize`, or
    /// `SizeOfRawData` when the linker left `VirtualSize` at zero.
    pub fn mapped_size(&self) -> u64 {
        if self.virtual_size > 0 {
            self.virtual_size
        } else {
            self.raw_size
        }
    }
}

/// The parts of a PE header the scanner needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeHeaders {
    /// `SizeOfImage` from the optional header.
    pub image_size: u64,
    /// Sections in table order.
    pub sections: Vec<PeSection>,
}

/// Parses the module's PE header through `reader`:
/// DOS header (`e_lfanew`) -> NT signature + COFF file header -> optional
/// header (`SizeOfImage`) -> section table.
///
/// Fails with [`ErrorCode::PeHeaderInvalid`] when the image does not start
/// with `MZ`/`PE\0\0`, the optional header magic is neither PE32 nor PE32+,
/// the section count is zero or above 96, or the section table does not fit in
/// `mapped_size`.
pub fn parse_pe(
    reader: &dyn MemoryReader,
    module_base: u64,
    mapped_size: u64,
) -> EngineResult<PeHeaders> {
    let invalid = |detail: String| {
        EngineError::new(
            ErrorCode::PeHeaderInvalid,
            format!("module at 0x{module_base:X}: {detail}"),
        )
    };

    if mapped_size < DOS_HEADER_BYTES as u64 {
        return Err(invalid(format!(
            "mapped size {mapped_size} is smaller than a DOS header"
        )));
    }
    let mut dos = [0u8; DOS_HEADER_BYTES];
    reader.read(module_base, &mut dos)?;
    if &dos[0..2] != b"MZ" {
        return Err(invalid("missing MZ signature".into()));
    }
    let e_lfanew = u64::from(u32::from_le_bytes([
        dos[0x3C], dos[0x3D], dos[0x3E], dos[0x3F],
    ]));
    if e_lfanew < 4
        || e_lfanew
            .checked_add(NT_HEADERS_BYTES as u64)
            .map_or(true, |end| end > mapped_size)
    {
        return Err(invalid(format!(
            "e_lfanew 0x{e_lfanew:X} points outside the mapped image ({mapped_size} bytes)"
        )));
    }
    let nt_at = module_base
        .checked_add(e_lfanew)
        .ok_or_else(|| invalid(format!("e_lfanew 0x{e_lfanew:X} overflows the address space")))?;

    let mut nt = [0u8; NT_HEADERS_BYTES];
    reader.read(nt_at, &mut nt)?;
    if &nt[0..4] != b"PE\0\0" {
        return Err(invalid("missing PE signature".into()));
    }
    let section_count = usize::from(u16::from_le_bytes([nt[6], nt[7]]));
    let optional_size = u64::from(u16::from_le_bytes([nt[20], nt[21]]));
    if section_count == 0 || section_count > MAX_PE_SECTIONS {
        return Err(invalid(format!(
            "section count {section_count} is outside the supported 1..={MAX_PE_SECTIONS}"
        )));
    }
    if optional_size < OPTIONAL_HEADER_BYTES as u64 {
        return Err(invalid(format!(
            "optional header is {optional_size} bytes, too small to hold SizeOfImage"
        )));
    }
    let optional_at = e_lfanew + NT_HEADERS_BYTES as u64;
    let table_at = optional_at + optional_size;
    let table_end = table_at.saturating_add((section_count * SECTION_HEADER_BYTES) as u64);
    if table_end > mapped_size {
        return Err(invalid(format!(
            "section table at file offset 0x{table_at:X} does not fit in the mapped image ({mapped_size} bytes)"
        )));
    }

    let mut optional = [0u8; OPTIONAL_HEADER_BYTES];
    let optional_address = module_base
        .checked_add(optional_at)
        .ok_or_else(|| invalid(format!("optional header offset 0x{optional_at:X} overflows the address space")))?;
    reader.read(optional_address, &mut optional)?;
    let magic = u16::from_le_bytes([optional[0], optional[1]]);
    if magic != PE32_MAGIC && magic != PE32_PLUS_MAGIC {
        return Err(invalid(format!(
            "unknown optional header magic 0x{magic:X} (expected 0x10B or 0x20B)"
        )));
    }
    let image_size = u64::from(u32::from_le_bytes([
        optional[56], optional[57], optional[58], optional[59],
    ]));
    if image_size == 0 {
        return Err(invalid("SizeOfImage is zero".into()));
    }

    let mut table = vec![0u8; section_count * SECTION_HEADER_BYTES];
    let table_address = module_base
        .checked_add(table_at)
        .ok_or_else(|| invalid(format!("section table offset 0x{table_at:X} overflows the address space")))?;
    reader.read(table_address, &mut table)?;
    let mut sections = Vec::with_capacity(section_count);
    for entry in table.chunks_exact(SECTION_HEADER_BYTES) {
        let name_end = entry[..8].iter().position(|byte| *byte == 0).unwrap_or(8);
        sections.push(PeSection {
            name: String::from_utf8_lossy(&entry[..name_end]).into_owned(),
            virtual_size: u64::from(u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]])),
            rva: u64::from(u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]])),
            raw_size: u64::from(u32::from_le_bytes([entry[16], entry[17], entry[18], entry[19]])),
            characteristics: u32::from_le_bytes([entry[36], entry[37], entry[38], entry[39]]),
        });
    }
    Ok(PeHeaders {
        image_size,
        sections,
    })
}

/// Which PE sections a scan visits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanFilter {
    /// Sections with `IMAGE_SCN_MEM_EXECUTE` only.
    Executable,
    /// `.rdata` only (the fallback for signatures that live in read-only data).
    Rdata,
}

/// A contiguous window of a module (or of process memory) to scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanRange {
    /// Section name the range belongs to (diagnostics).
    pub section: String,
    /// Absolute address of the first byte.
    pub address: u64,
    /// Number of bytes.
    pub len: u64,
}

impl ScanRange {
    /// Absolute end address (exclusive).
    pub fn end(&self) -> u64 {
        self.address.saturating_add(self.len)
    }
}

/// Builds the scan windows of a module for `filter`.
///
/// Every section range is clamped by its `mapped_size()` (`VirtualSize`, or
/// `SizeOfRawData` when zero), by `mapped_size` and by `SizeOfImage`, then
/// intersected with the readable committed regions reported by
/// `reader.regions()` (uncommitted and guard pages are skipped). Adjacent
/// pieces are merged and the result is sorted by address.
pub fn module_scan_ranges(
    reader: &dyn MemoryReader,
    module_base: u64,
    mapped_size: u64,
    headers: &PeHeaders,
    filter: ScanFilter,
) -> EngineResult<Vec<ScanRange>> {
    let image_limit = mapped_size.min(headers.image_size);
    let regions = reader.regions()?;
    let mut ranges: Vec<ScanRange> = Vec::new();
    let mut sections: Vec<&PeSection> = headers
        .sections
        .iter()
        .filter(|section| match filter {
            ScanFilter::Executable => section.is_executable(),
            ScanFilter::Rdata => section.is_rdata(),
        })
        .collect();
    sections.sort_by_key(|section| section.rva);

    for section in sections {
        let size = section.mapped_size();
        if size == 0 {
            continue;
        }
        let Some(rva_end) = section
            .rva
            .checked_add(size)
            .map(|end| end.min(image_limit))
        else {
            continue;
        };
        if rva_end <= section.rva {
            continue;
        }
        let (Some(abs_start), Some(abs_end)) = (
            module_base.checked_add(section.rva),
            module_base.checked_add(rva_end),
        ) else {
            continue;
        };
        for region in &regions {
            if !region.readable || region.size == 0 {
                continue;
            }
            let Some(region_end) = region.base.checked_add(region.size) else {
                continue;
            };
            let start = abs_start.max(region.base);
            let end = abs_end.min(region_end);
            if end <= start {
                continue;
            }
            if let Some(last) = ranges.last_mut() {
                if last.section == section.name && last.end() == start {
                    last.len += end - start;
                    continue;
                }
            }
            ranges.push(ScanRange {
                section: section.name.clone(),
                address: start,
                len: end - start,
            });
        }
    }
    ranges.sort_by_key(|range| range.address);
    Ok(ranges)
}

/// Reusable chunked reader over a [`MemoryReader`].
///
/// Reads a range in [`SCAN_CHUNK_BYTES`] windows, each followed by up to
/// [`SCAN_TAIL_OVERLAP`] bytes of the next window (256 by default; grown only
/// when a pattern is longer than the overlap), reusing one buffer for every
/// chunk. The visitor only sees the new bytes (`0..window_len`); a match that
/// starts in the tail overlap is left for the next window, so nothing is
/// reported twice.
pub struct ChunkedScanner<'a> {
    reader: &'a dyn MemoryReader,
    buffer: Vec<u8>,
    overlap_bytes: usize,
    scanned_bytes: u64,
}

impl<'a> ChunkedScanner<'a> {
    /// Creates a scanner with the 256-byte tail overlap.
    pub fn new(reader: &'a dyn MemoryReader) -> Self {
        Self {
            reader,
            buffer: Vec::new(),
            overlap_bytes: SCAN_TAIL_OVERLAP,
            scanned_bytes: 0,
        }
    }

    /// Bytes covered by the windows visited so far (tail overlaps excluded).
    pub fn scanned_bytes(&self) -> u64 {
        self.scanned_bytes
    }

    /// Capacity of the shared read buffer (grows at most to the largest
    /// window + tail and is then reused).
    pub fn buffer_capacity(&self) -> usize {
        self.buffer.capacity()
    }

    /// Widens the tail overlap so a pattern of `width` bytes is always whole
    /// inside the buffer (`width - 1` bytes are needed; never below 256).
    fn require_overlap(&mut self, width: usize) {
        let needed = width.saturating_sub(1);
        if needed > self.overlap_bytes {
            self.overlap_bytes = needed;
        }
    }

    /// Visits `range` in chunks.
    ///
    /// `visit(buffer, window_len, window_address)` receives the buffer holding
    /// `window_len` new bytes plus the tail, and the absolute address of
    /// `buffer[0]`. Returning `false` stops the scan. A failed read is skipped
    /// (not fatal). Returns `false` when `cancel()` fired or the visitor asked
    /// to stop.
    pub fn scan_range(
        &mut self,
        range: &ScanRange,
        cancel: &dyn Fn() -> bool,
        visit: &mut dyn FnMut(&[u8], usize, u64) -> bool,
    ) -> bool {
        let reader = self.reader;
        let overlap = self.overlap_bytes as u64;
        let mut offset = 0u64;
        while offset < range.len {
            if cancel() {
                return false;
            }
            let remaining = range.len - offset;
            let window = remaining.min(SCAN_CHUNK_BYTES as u64) as usize;
            let read_len = (window as u64).saturating_add(overlap).min(remaining) as usize;
            if self.buffer.len() < read_len {
                self.buffer.resize(read_len, 0);
            }
            let address = range.address.saturating_add(offset);
            if reader.read(address, &mut self.buffer[..read_len]).is_ok()
                && !visit(&self.buffer[..read_len], window, address)
            {
                return false;
            }
            self.scanned_bytes = self.scanned_bytes.saturating_add(window as u64);
            offset += window as u64;
        }
        true
    }
}

/// Result of searching one pattern in a module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatternSearch {
    /// Number of matches (capped at the requested limit).
    pub match_count: usize,
    /// Module RVA of the first match in scan order.
    pub first_rva: Option<u64>,
    /// Section the first match was found in.
    pub section: Option<String>,
    /// Pattern bytes at the first match (pattern length), for disp32 decoding.
    pub first_bytes: Vec<u8>,
    /// Bytes covered by the scanned windows: executable sections, plus
    /// `.rdata` when the fallback ran.
    pub scanned_bytes: u64,
}

/// Finds matches of `pattern` in `ranges` in ascending address order.
///
/// Only matches starting in the new bytes of a window are reported (never the
/// tail overlap), so every hit is reported exactly once. `visit` receives the
/// section label, the module RVA, the read buffer and the match offset inside
/// it (the pattern occupies `offset..offset + pattern.len()`; bytes before and
/// after it are available for previews). Stops after `limit` matches (`0`
/// means unlimited) or when `cancel()` fires; returns the number of visited
/// matches.
pub fn find_pattern_in_ranges(
    scanner: &mut ChunkedScanner,
    module_base: u64,
    ranges: &[ScanRange],
    pattern: &AobPattern,
    limit: usize,
    cancel: &dyn Fn() -> bool,
    visit: &mut dyn FnMut(&str, u64, &[u8], usize),
) -> usize {
    let width = pattern.len();
    if width == 0 {
        return 0;
    }
    scanner.require_overlap(width);
    let mut found = 0usize;
    for range in ranges {
        if limit > 0 && found >= limit {
            break;
        }
        let mut hit_limit = false;
        let keep_going = scanner.scan_range(range, cancel, &mut |buffer, window_len, address| {
            pattern.visit_matches_in_window(buffer, window_len, &mut |offset| {
                let rva = address
                    .saturating_add(offset as u64)
                    .saturating_sub(module_base);
                visit(&range.section, rva, buffer, offset);
                found += 1;
                if limit > 0 && found >= limit {
                    hit_limit = true;
                    return false;
                }
                true
            });
            !hit_limit
        });
        if !keep_going {
            break;
        }
    }
    found
}

/// Searches `pattern` in the executable sections of the module and, only when
/// nothing matches there, in `.rdata`.
///
/// Matches are reported in ascending RVA order; at most `limit` matches are
/// counted (`0` means unlimited).
pub fn search_module_pattern(
    reader: &dyn MemoryReader,
    module_base: u64,
    module_size: u64,
    headers: &PeHeaders,
    pattern: &AobPattern,
    limit: usize,
    cancel: &dyn Fn() -> bool,
) -> EngineResult<PatternSearch> {
    let mut scanner = ChunkedScanner::new(reader);
    let mut search = PatternSearch {
        match_count: 0,
        first_rva: None,
        section: None,
        first_bytes: Vec::new(),
        scanned_bytes: 0,
    };
    for filter in [ScanFilter::Executable, ScanFilter::Rdata] {
        let ranges = module_scan_ranges(reader, module_base, module_size, headers, filter)?;
        if ranges.is_empty() {
            continue;
        }
        let remaining = if limit == 0 {
            0
        } else {
            limit.saturating_sub(search.match_count)
        };
        let mut visit = |section: &str, rva: u64, buffer: &[u8], offset: usize| {
            if search.first_rva.is_none() {
                search.first_rva = Some(rva);
                search.section = Some(section.to_string());
                search.first_bytes = buffer[offset..offset + pattern.len()].to_vec();
            }
        };
        let found = find_pattern_in_ranges(
            &mut scanner,
            module_base,
            &ranges,
            pattern,
            remaining,
            cancel,
            &mut visit,
        );
        search.match_count += found;
        if found > 0 {
            break;
        }
    }
    search.scanned_bytes = scanner.scanned_bytes();
    Ok(search)
}

/// One match found by [`find_pattern_hits`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatternHit {
    /// Module RVA of the match.
    pub rva: u64,
    /// Section the match was found in.
    pub section: String,
    /// Matched bytes (pattern length).
    pub bytes: Vec<u8>,
    /// Bytes around the match inside the same chunk: up to 8 before and 8
    /// after the pattern (clamped at the chunk and section edges).
    pub preview: Vec<u8>,
    /// How many bytes of `preview` precede `rva`.
    pub preview_back: usize,
}

/// Result of [`find_pattern_hits`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatternHits {
    /// Matches in scan order (executable sections first; `.rdata` only when
    /// nothing matched in code).
    pub hits: Vec<PatternHit>,
    /// Bytes covered by the scanned windows.
    pub scanned_bytes: u64,
}

/// Finds up to `limit` matches of `pattern` in the module with a small preview
/// window for the signature tester. Uses the same executable-section search
/// and `.rdata` fallback as [`search_module_pattern`]; `0` means unlimited.
pub fn find_pattern_hits(
    reader: &dyn MemoryReader,
    module_base: u64,
    module_size: u64,
    headers: &PeHeaders,
    pattern: &AobPattern,
    limit: usize,
) -> EngineResult<PatternHits> {
    let mut scanner = ChunkedScanner::new(reader);
    let width = pattern.len();
    let mut hits: Vec<PatternHit> = Vec::new();
    let cancel = || false;
    if width > 0 {
        for filter in [ScanFilter::Executable, ScanFilter::Rdata] {
            let ranges = module_scan_ranges(reader, module_base, module_size, headers, filter)?;
            if ranges.is_empty() {
                continue;
            }
            let remaining = if limit == 0 {
                0
            } else {
                limit.saturating_sub(hits.len())
            };
            let mut visit = |section: &str, rva: u64, buffer: &[u8], offset: usize| {
                let back = offset.min(8);
                let end = (offset + width + 8).min(buffer.len());
                hits.push(PatternHit {
                    rva,
                    section: section.to_string(),
                    bytes: buffer[offset..offset + width].to_vec(),
                    preview: buffer[offset - back..end].to_vec(),
                    preview_back: back,
                });
            };
            find_pattern_in_ranges(
                &mut scanner,
                module_base,
                &ranges,
                pattern,
                remaining,
                &cancel,
                &mut visit,
            );
            if !hits.is_empty() {
                break;
            }
        }
    }
    Ok(PatternHits {
        hits,
        scanned_bytes: scanner.scanned_bytes(),
    })
}

/// Soft warning for a scan whose total scanned range is above
/// [`SCAN_SOFT_WARNING_BYTES`]. Scanning is never refused; this only reports
/// that the operation is large.
pub fn scan_warning(scanned_bytes: u64) -> Option<String> {
    if scanned_bytes <= SCAN_SOFT_WARNING_BYTES {
        return None;
    }
    Some(format!(
        "scanned {:.0} MiB ({} bytes), above the {} MiB soft limit; the scan is slow but still runs",
        scanned_bytes as f64 / (1024.0 * 1024.0),
        scanned_bytes,
        SCAN_SOFT_WARNING_BYTES / (1024 * 1024)
    ))
}
