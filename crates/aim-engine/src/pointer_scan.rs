//! Backwards pointer scan.
//!
//! Starting from `target`, every level scans readable memory for 8-byte
//! pointer values that can reach the current candidate addresses:
//! a qword `v` stored at `slot` reaches candidate `C` when
//! `v <= C` and `C - v <= max_offset`; the chain then starts with
//! `offset = C - v`. If `slot` lies inside the module image the chain is a
//! hit (`base = slot`, `offsets = [offset, ...rest of the chain]`), otherwise
//! `(slot, chain)` becomes a candidate of the next level (up to `max_depth`).

use std::collections::HashSet;

use serde::Serialize;

use crate::chain::MemoryReader;
use crate::error::{EngineError, EngineResult, ErrorCode};
use crate::memory::RegionInfo;
use crate::module_scan::{ChunkedScanner, ScanRange};

/// Highest supported `max_depth`; deeper requests are rejected.
pub const MAX_POINTER_SCAN_DEPTH: u32 = 7;

/// A pointer chain found by [`pointer_scan`].
///
/// Walking: `addr = base`; for each `offset` in `offsets`, `addr = read_u64(addr) + offset`;
/// the final `addr` equals the scan target.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PointerChainHit {
    /// Module address holding the first pointer.
    pub base: u64,
    /// Offsets to add after each dereference, starting at `base`.
    pub offsets: Vec<i64>,
}

/// Tuning of [`pointer_scan`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PointerScanOptions {
    /// Address the chains must resolve to.
    pub target: u64,
    /// Base of the module image (hit addresses must fall inside it).
    pub module_base: u64,
    /// Size of the module image in bytes.
    pub module_size: u64,
    /// Maximum chain length (1..=7).
    pub max_depth: u32,
    /// Largest allowed `candidate - value` difference.
    pub max_offset: i64,
    /// Cap on the number of candidates carried to the next level.
    pub max_candidates: usize,
    /// Cap on the bytes scanned per level.
    pub max_bytes_per_level: u64,
}

impl Default for PointerScanOptions {
    fn default() -> Self {
        Self {
            target: 0,
            module_base: 0,
            module_size: 0,
            max_depth: 5,
            max_offset: 0x2000,
            max_candidates: 4096,
            max_bytes_per_level: 256 * 1024 * 1024,
        }
    }
}

/// Scans backwards from `opts.target` for pointer chains rooted in the module
/// (`[module_base, module_base + module_size)`).
///
/// * `max_depth > 7` → `InvalidRequest`; `max_depth == 0` → no hits;
/// * readable regions are scanned writable-first, in 8-aligned qwords;
/// * regions larger than the remaining `max_bytes_per_level` budget are
///   skipped; the scan of a level stops at `cancel()` or when the budget is
///   spent;
/// * candidates are kept sorted by address and looked up with binary search;
/// * identical `(base, offsets)` hits are deduplicated; the result is sorted
///   by `base` then `offsets`.
///
/// `on_progress(level, candidates)` is called once at the start of every level
/// (1-based level, number of candidates entering the level).
pub fn pointer_scan(
    reader: &dyn MemoryReader,
    opts: &PointerScanOptions,
    cancel: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(u32, usize),
) -> EngineResult<Vec<PointerChainHit>> {
    if opts.max_depth > MAX_POINTER_SCAN_DEPTH {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            format!(
                "pointer scan max_depth {} exceeds the supported limit of {MAX_POINTER_SCAN_DEPTH}",
                opts.max_depth
            ),
        ));
    }
    if opts.target == 0 {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            "pointer scan target address must not be zero",
        ));
    }
    if opts.max_offset < 0 {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            format!(
                "pointer scan max_offset {} must not be negative",
                opts.max_offset
            ),
        ));
    }
    if opts.max_depth == 0 || opts.max_candidates == 0 || opts.max_bytes_per_level == 0 {
        return Ok(Vec::new());
    }

    let max_offset = opts.max_offset as u64;
    let module_end = opts.module_base.checked_add(opts.module_size);
    let inside_module = |slot: u64| -> bool {
        opts.module_size > 0
            && slot >= opts.module_base
            && module_end.map_or(false, |end| slot < end)
    };

    let regions = reader.regions()?;
    let mut ordered: Vec<&RegionInfo> = regions
        .iter()
        .filter(|region| region.readable && region.size > 0 && region.writable)
        .collect();
    ordered.extend(
        regions
            .iter()
            .filter(|region| region.readable && region.size > 0 && !region.writable),
    );

    let mut hits: Vec<PointerChainHit> = Vec::new();
    let mut hit_keys: HashSet<(u64, Vec<i64>)> = HashSet::new();
    // Level 0 candidate: the target itself, reached with an empty offset chain.
    let mut candidates: Vec<(u64, Vec<i64>)> = vec![(opts.target, Vec::new())];
    // Same chunker as the signature scan: 8 MiB windows with a 256-byte tail
    // overlap and one reused buffer (the tail keeps a qword whole when it
    // crosses a window boundary).
    let mut scanner = ChunkedScanner::new(reader);

    for level in 1..=opts.max_depth {
        if candidates.is_empty() || cancel() {
            break;
        }
        on_progress(level, candidates.len());
        candidates.sort_by(|left, right| left.0.cmp(&right.0));
        let mut next: Vec<(u64, Vec<i64>)> = Vec::new();
        let mut seen_next: HashSet<(u64, Vec<i64>)> = HashSet::new();
        let mut budget = opts.max_bytes_per_level;

        for region in &ordered {
            if cancel() {
                break;
            }
            if region.size > budget {
                // Region bigger than the remaining per-level budget: skip it.
                continue;
            }
            let range = ScanRange {
                section: region.kind.clone(),
                address: region.base,
                len: region.size,
            };
            let keep_going = scanner.scan_range(&range, cancel, &mut |buffer, window_len, chunk_start| {
                // First offset whose absolute address is 8-aligned.
                let mut offset = ((8 - (chunk_start % 8)) % 8) as usize;
                while offset < window_len {
                    // The 256-byte tail guarantees `offset + 8 <= buffer.len()`
                    // for every offset in the window unless the region ends
                    // within the last 7 bytes; check anyway.
                    if offset + 8 <= buffer.len() {
                        let slot = chunk_start + offset as u64;
                        let value = u64::from_le_bytes([
                            buffer[offset],
                            buffer[offset + 1],
                            buffer[offset + 2],
                            buffer[offset + 3],
                            buffer[offset + 4],
                            buffer[offset + 5],
                            buffer[offset + 6],
                            buffer[offset + 7],
                        ]);
                        let high = value.saturating_add(max_offset);
                        let first = candidates.partition_point(|(address, _)| *address < value);
                        for (address, chain) in &candidates[first..] {
                            if *address > high {
                                break;
                            }
                            let delta = *address - value;
                            if delta > max_offset {
                                break;
                            }
                            let step_offset = delta as i64;
                            let mut new_chain = Vec::with_capacity(chain.len() + 1);
                            new_chain.push(step_offset);
                            new_chain.extend_from_slice(chain);
                            if inside_module(slot) {
                                if hit_keys.insert((slot, new_chain.clone())) {
                                    hits.push(PointerChainHit {
                                        base: slot,
                                        offsets: new_chain,
                                    });
                                }
                            } else if next.len() < opts.max_candidates
                                && seen_next.insert((slot, new_chain.clone()))
                            {
                                next.push((slot, new_chain));
                            }
                        }
                    }
                    offset += 8;
                }
                true
            });
            if !keep_going {
                break;
            }
            budget -= region.size;
        }
        candidates = next;
    }

    hits.sort_by(|left, right| {
        left.base
            .cmp(&right.base)
            .then_with(|| left.offsets.cmp(&right.offsets))
    });
    Ok(hits)
}
