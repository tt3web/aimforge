//! Dev-tool backends: value scanner, pointer scan, signature tester, struct
//! inspector and memory peek. Everything here runs against a freshly opened
//! target (sandbox or real process) and is independent of the running engine
//! session.

use std::time::Instant;

use aim_engine::{
    bind_preset_module, entity_slots, find_pattern_hits, find_process, list_processes, local_team,
    parse_pe, pointer_scan, project_with_camera, read_bytes, read_f32x16, read_i32, read_u64,
    scan_warning, AobPattern, MemoryReader, PointerScanOptions, Preset, ProcessReader,
    ResolvedBindings, ScanCandidate, ScanCompare, ScanOptions, ScanValueType, SignatureKind,
    SANDBOX_MODULE_BASE, SANDBOX_MODULE_SIZE, SANDBOX_PROCESS,
};

use crate::engine::{hex, open_target, TargetReader};
use crate::model::*;

/// A live value-scan handle, kept between `value_scan_*` commands.
pub struct ScanSlot {
    pub reader: TargetReader,
    pub value_type: ScanValueType,
    pub candidates: Vec<ScanCandidate>,
    pub previous_count: usize,
    pub truncated: bool,
}

fn elapsed_ms(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1000.0
}

fn parse_hex_u64(text: &str) -> Result<u64, String> {
    let trimmed = text.trim();
    let digits = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    if digits.is_empty() {
        return Err("address is empty (expected hex such as 0x7FF610040000)".into());
    }
    u64::from_str_radix(digits, 16).map_err(|_| format!("'{trimmed}' is not a valid hex address"))
}

fn bytes_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn ascii_preview(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| if (0x20..=0x7E).contains(byte) { *byte as char } else { '.' })
        .collect()
}

/* ------------------------------------------------------------------ */
/*  Processes + modules                                                */
/* ------------------------------------------------------------------ */

pub fn process_options() -> Vec<ProcessOption> {
    let mut options = vec![ProcessOption {
        pid: 0,
        name: SANDBOX_PROCESS.to_string(),
        exe: String::new(),
        simulated: true,
        note: Some("Simulated range — no game required".into()),
    }];
    match list_processes() {
        Ok(entries) => {
            let mut real: Vec<ProcessOption> = entries
                .into_iter()
                .map(|entry| ProcessOption {
                    pid: entry.pid,
                    name: entry.name,
                    exe: entry.exe,
                    simulated: false,
                    note: None,
                })
                .collect();
            real.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.pid.cmp(&b.pid)));
            real.truncate(240);
            options.extend(real);
        }
        Err(error) => eprintln!("[aimforge] process list failed: {}", error.message),
    }
    options
}

pub fn module_options(pid: u32, process_name: &str) -> Result<Vec<ModuleOption>, String> {
    if process_name.eq_ignore_ascii_case(SANDBOX_PROCESS) {
        return Ok(vec![ModuleOption {
            name: SANDBOX_PROCESS.to_string(),
            path: "simulated://range9/range9.exe".into(),
            base_hex: hex(SANDBOX_MODULE_BASE),
            size: SANDBOX_MODULE_SIZE,
        }]);
    }
    let reader = if pid != 0 {
        ProcessReader::attach(pid).map_err(|error| error.message)?
    } else {
        let entry = find_process(process_name).map_err(|error| error.message)?;
        ProcessReader::attach(entry.pid).map_err(|error| error.message)?
    };
    let modules = reader.modules().map_err(|error| error.message)?;
    Ok(modules
        .into_iter()
        .take(96)
        .map(|module| ModuleOption {
            name: module.name,
            path: module.path,
            base_hex: hex(module.base),
            size: module.size,
        })
        .collect())
}

/* ------------------------------------------------------------------ */
/*  Signature tester                                                   */
/* ------------------------------------------------------------------ */

fn test_failure(error: String, started: Instant) -> SignatureTestResult {
    SignatureTestResult {
        ok: false,
        match_count: 0,
        shown: 0,
        matches: Vec::new(),
        confidence: 0.0,
        took_ms: elapsed_ms(started).max(0.1),
        resolved_hex: None,
        error: Some(error),
        warnings: Vec::new(),
    }
}

/// Tests one pattern with the same path the engine uses in production: the
/// module PE header is parsed through the reader, executable sections are
/// scanned in 8 MiB chunks (with `.rdata` as a fallback when nothing matches
/// in code), and the preview comes from the chunk buffer.
pub fn signature_test(request: &SignatureTestRequest) -> SignatureTestResult {
    let started = Instant::now();
    let pattern = match AobPattern::parse(&request.pattern) {
        Ok(pattern) => pattern,
        Err(error) => return test_failure(error.message, started),
    };
    let (reader, module) = match open_target(&request.process, &request.module) {
        Ok(pair) => pair,
        Err(message) => return test_failure(message, started),
    };
    let memory = reader.memory();
    let headers = match parse_pe(memory, module.base, module.size) {
        Ok(headers) => headers,
        Err(error) => return test_failure(error.message, started),
    };
    let found = match find_pattern_hits(memory, module.base, module.size, &headers, &pattern, 64) {
        Ok(found) => found,
        Err(error) => return test_failure(error.message, started),
    };
    let matches: Vec<SignatureMatchView> = found
        .hits
        .iter()
        .take(8)
        .map(|hit| {
            let mut resolved: Option<u64> = None;
            let mut disp: Option<i32> = None;
            match request.kind {
                SignatureKind::Rip32 => {
                    if let Some(xref) = request.xref_offset {
                        let at = xref as usize;
                        if at + 4 <= hit.bytes.len() {
                            let raw = i32::from_le_bytes([
                                hit.bytes[at],
                                hit.bytes[at + 1],
                                hit.bytes[at + 2],
                                hit.bytes[at + 3],
                            ]);
                            disp = Some(raw);
                            let computed = module.base as i128
                                + hit.rva as i128
                                + xref as i128
                                + 4
                                + i128::from(raw)
                                + i128::from(request.addend);
                            if let Ok(value) = u64::try_from(computed) {
                                resolved = Some(value);
                            }
                        }
                    }
                }
                SignatureKind::Direct => {
                    let computed = module.base as i128 + hit.rva as i128 + i128::from(request.addend);
                    if let Ok(value) = u64::try_from(computed) {
                        resolved = Some(value);
                    }
                }
            }
            SignatureMatchView {
                match_address_hex: hex(module.base.saturating_add(hit.rva)),
                offset_hex: format!("0x{:06X}", hit.rva),
                resolved_hex: resolved.map(hex),
                disp,
                preview_hex: bytes_hex(&hit.preview),
            }
        })
        .collect();
    let match_count = found.hits.len() as i64;
    let confidence = match match_count {
        1 => 1.0,
        2..=3 => 0.7,
        _ if match_count > 0 => 0.35,
        _ => 0.0,
    };
    let resolved_hex = matches.first().and_then(|view| view.resolved_hex.clone());
    SignatureTestResult {
        ok: match_count > 0,
        match_count,
        shown: matches.len() as i64,
        matches,
        confidence,
        took_ms: elapsed_ms(started).max(0.3),
        resolved_hex,
        error: if match_count == 0 {
            Some(format!("No matches in module '{}'", module.name))
        } else {
            None
        },
        warnings: scan_warning(found.scanned_bytes).into_iter().collect(),
    }
}

/* ------------------------------------------------------------------ */
/*  Value scanner                                                      */
/* ------------------------------------------------------------------ */

pub fn scan_open(request: &ScanStartRequest, handle_id: &str) -> Result<(ScanSession, ScanSlot), String> {
    let started = Instant::now();
    let needle = request.value_type.parse(&request.value).map_err(|error| error.message)?;
    let reader = TargetReader::open(&request.process)?;
    let options = ScanOptions {
        value_type: request.value_type,
        alignment: request.alignment,
        writable_only: request.writable_only,
        max_results: request.max_results.max(1),
        ..ScanOptions::default()
    };
    let cancel = || false;
    let memory = reader.memory();
    let regions_before = memory.regions().map_err(|error| error.message)?;
    let scanned_regions = regions_before
        .iter()
        .filter(|region| region.readable && region.size > 0 && (!options.writable_only || region.writable))
        .count() as i64;
    let candidates = aim_engine::first_scan(memory, &needle, request.value_type, &options, &cancel, &mut |_| {})
        .map_err(|error| error.message)?;
    let total_bytes: u64 = regions_before
        .iter()
        .filter(|region| region.readable && region.size > 0 && (!options.writable_only || region.writable))
        .fold(0u64, |acc, region| acc.saturating_add(region.size));
    let count = candidates.len() as i64;
    let truncated = count >= options.max_results as i64;
    let session = ScanSession {
        handle_id: handle_id.to_string(),
        count,
        truncated,
        took_ms: elapsed_ms(started).max(0.1),
        scanned_bytes: total_bytes,
        total_bytes,
        scanned_regions,
        previous_count: count,
    };
    let slot = ScanSlot {
        reader,
        value_type: request.value_type,
        candidates,
        previous_count: count as usize,
        truncated,
    };
    Ok((session, slot))
}

pub fn scan_refine(slot: &mut ScanSlot, request: &ScanNextRequest, started: Instant) -> Result<ScanSession, String> {
    // The needle is only meaningful for `exact`; the other comparisons use the
    // recorded bytes. An empty field with `exact` is a caller error.
    let needle = match &request.value {
        Some(text) if !text.trim().is_empty() => Some(slot.value_type.parse(text).map_err(|error| error.message)?),
        _ if request.compare == ScanCompare::Exact => {
            return Err("An exact scan needs a value".into());
        }
        _ => None,
    };
    let previous = slot.candidates.len();
    let cancel = || false;
    let memory = slot.reader.memory();
    let candidates =
        aim_engine::next_scan(memory, std::mem::take(&mut slot.candidates), slot.value_type, request.compare, needle.as_ref(), &cancel);
    let count = candidates.len();
    let value_bytes = slot.value_type.size() as u64;
    slot.candidates = candidates;
    slot.previous_count = previous;
    Ok(ScanSession {
        handle_id: request.handle_id.clone(),
        count: count as i64,
        truncated: slot.truncated,
        took_ms: elapsed_ms(started).max(0.1),
        scanned_bytes: count as u64 * value_bytes,
        total_bytes: count as u64 * value_bytes,
        scanned_regions: 0,
        previous_count: previous as i64,
    })
}

pub fn scan_rows(slot: &ScanSlot, offset: usize, limit: usize) -> Vec<ScanRow> {
    slot.candidates
        .iter()
        .skip(offset)
        .take(limit.min(2000))
        .map(|candidate| ScanRow {
            address_hex: hex(candidate.address),
            previous: slot.value_type.format(&candidate.previous),
            current: slot.value_type.format(&candidate.current),
        })
        .collect()
}

/* ------------------------------------------------------------------ */
/*  Pointer scan                                                       */
/* ------------------------------------------------------------------ */

pub fn pointer_scan_run(request: &PointerScanRequest) -> PointerScanResult {
    let started = Instant::now();
    let fail = |error: String| PointerScanResult {
        ok: false,
        hits: Vec::new(),
        levels: request.max_depth,
        took_ms: elapsed_ms(started).max(0.1),
        error: Some(error),
    };
    let target = match parse_hex_u64(&request.target_hex) {
        Ok(target) => target,
        Err(message) => return fail(message),
    };
    let (reader, module) = match open_target(&request.process, &request.module) {
        Ok(pair) => pair,
        Err(message) => return fail(message),
    };
    let options = PointerScanOptions {
        target,
        module_base: module.base,
        module_size: module.size,
        max_depth: request.max_depth.clamp(1, 7),
        max_offset: i64::from(request.max_offset),
        ..PointerScanOptions::default()
    };
    let cancel = || false;
    match pointer_scan(reader.memory(), &options, &cancel, &mut |_, _| {}) {
        Ok(hits) => {
            let views: Vec<PointerHitView> = hits
                .iter()
                .take(64)
                .map(|hit| {
                    let base_offset = hit.base.saturating_sub(module.base);
                    let mut expression = format!("[{} + 0x{base_offset:X}]", module.name);
                    for offset in &hit.offsets {
                        if *offset >= 0 {
                            expression.push_str(&format!(" → +0x{:X}", *offset));
                        } else {
                            expression.push_str(&format!(" → −0x{:X}", offset.unsigned_abs()));
                        }
                    }
                    PointerHitView {
                        base_hex: hex(hit.base),
                        offsets: hit.offsets.clone(),
                        expression,
                    }
                })
                .collect();
            PointerScanResult {
                ok: !views.is_empty(),
                levels: options.max_depth,
                took_ms: elapsed_ms(started).max(0.1),
                error: if views.is_empty() {
                    Some(format!("No static pointer chain found up to depth {}", options.max_depth))
                } else {
                    None
                },
                hits: views,
            }
        }
        Err(error) => fail(error.message),
    }
}

/* ------------------------------------------------------------------ */
/*  Struct inspector                                                  */
/* ------------------------------------------------------------------ */

const BONE_BYTES: usize = 48;
const BONE_X: usize = 12;
const BONE_Y: usize = 28;
const BONE_Z: usize = 44;
const RAW_PREVIEW_BYTES: usize = 64;

fn f32_at(bytes: &[u8], offset: usize) -> Option<f32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(f32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn bone_index_for(preset: &Preset) -> u32 {
    preset
        .bones
        .iter()
        .find(|bone| bone.name == preset.aim.bone)
        .or_else(|| preset.bones.iter().find(|bone| bone.name.eq_ignore_ascii_case("head")))
        .or_else(|| preset.bones.first())
        .map_or(0, |bone| bone.index)
}

fn inspect_failure(error: String, started: Instant) -> StructInspectResult {
    StructInspectResult {
        ok: false,
        entities: Vec::new(),
        local_team: None,
        entity_list_hex: None,
        view_matrix_hex: None,
        took_ms: elapsed_ms(started).max(0.1),
        error: Some(error),
        from_engine: true,
    }
}

pub fn struct_inspect(preset: &Preset, screen: (u32, u32)) -> StructInspectResult {
    let started = Instant::now();
    let (reader, module) = match open_target(&preset.process, &preset.module) {
        Ok(pair) => pair,
        Err(message) => return inspect_failure(message, started),
    };
    let memory = reader.memory();
    let bindings: ResolvedBindings = match bind_preset_module(memory, module.base, module.size, preset) {
        Ok(bindings) => bindings,
        Err(error) => return inspect_failure(error.message, started),
    };
    let view = match read_f32x16(memory, bindings.view_matrix) {
        Ok(view) => view,
        Err(error) => return inspect_failure(error.message, started),
    };
    let team_local = local_team(memory, &bindings, &preset.layout);
    let half_w = screen.0 as f32 * 0.5;
    let half_h = screen.1 as f32 * 0.5;
    let bone = bone_index_for(preset);
    let layout = &preset.layout;
    let slots = match entity_slots(memory, &bindings, layout) {
        Ok(slots) => slots,
        Err(error) => return inspect_failure(error.message, started),
    };

    let mut entities: Vec<EntityView> = Vec::with_capacity(slots as usize);
    for index in 0..slots {
        let address = bindings
            .entity_list
            .checked_add(u64::from(index) * u64::from(layout.stride))
            .unwrap_or(0);
        let address_hex = hex(address);
        let Ok(health) = read_i32(memory, address.wrapping_add(layout.health as i64 as u64)) else {
            entities.push(missing_entity(index, address_hex));
            continue;
        };
        let Ok(team) = read_i32(memory, address.wrapping_add(layout.team as i64 as u64)) else {
            entities.push(missing_entity(index, address_hex));
            continue;
        };
        let spotted = read_bytes(memory, address.wrapping_add(layout.spotted as i64 as u64), 1)
            .map(|bytes| bytes.first().copied().unwrap_or(0) != 0)
            .unwrap_or(false);
        let bone_pointer = read_u64(memory, address.wrapping_add(layout.bonematrix as i64 as u64)).unwrap_or(0);
        let bone_address = bone_pointer.wrapping_add(u64::from(bone) * u64::from(layout.bone_stride));
        let bone_bytes = read_bytes(memory, bone_address, BONE_BYTES).ok();
        let world = bone_bytes.as_ref().and_then(|bytes| {
            Some([f32_at(bytes, BONE_X)?, f32_at(bytes, BONE_Y)?, f32_at(bytes, BONE_Z)?])
        });
        let (mut screen_x, mut screen_y, mut distance_px, mut depth) = (None, None, None, 0.0f32);
        if let Some(position) = world {
            if let Some(projected) =
                project_with_camera(&view, position, screen, preset.aim.fov_y_deg)
            {
                let (sx, sy, projected_depth) = (projected.x, projected.y, projected.depth);
                let dx = sx - half_w;
                let dy = sy - half_h;
                let distance = dx.hypot(dy);
                if dx.is_finite() && dy.is_finite() && distance.is_finite() {
                    screen_x = Some(sx);
                    screen_y = Some(sy);
                    distance_px = Some(distance);
                    depth = projected_depth;
                }
            }
        }
        let _ = depth;
        let enemy = team != team_local;
        let visible = health > 0 && spotted;
        let in_fov = distance_px.map_or(false, |distance| distance <= preset.aim.fov_px);
        let raw_hex = read_bytes(memory, address, RAW_PREVIEW_BYTES)
            .map(|bytes| bytes_hex(&bytes))
            .unwrap_or_default();
        entities.push(EntityView {
            index,
            address_hex,
            health,
            team,
            spotted,
            enemy,
            visible,
            bone_pointer_hex: hex(bone_pointer),
            world,
            screen_x,
            screen_y,
            distance_px,
            in_fov,
            target: false,
            raw_hex,
        });
    }

    let chosen: Option<u32> = entities
        .iter()
        .filter(|entity| entity.enemy && entity.visible && entity.in_fov)
        .filter_map(|entity| entity.distance_px.map(|distance| (entity.index, distance)))
        .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(index, _)| index);
    for entity in &mut entities {
        entity.target = Some(entity.index) == chosen;
    }

    StructInspectResult {
        ok: true,
        entities,
        local_team: Some(team_local),
        entity_list_hex: Some(hex(bindings.entity_list)),
        view_matrix_hex: Some(hex(bindings.view_matrix)),
        took_ms: elapsed_ms(started).max(0.1),
        error: None,
        from_engine: true,
    }
}

fn missing_entity(index: u32, address_hex: String) -> EntityView {
    EntityView {
        index,
        address_hex,
        health: 0,
        team: 0,
        spotted: false,
        enemy: false,
        visible: false,
        bone_pointer_hex: "0x0".into(),
        world: None,
        screen_x: None,
        screen_y: None,
        distance_px: None,
        in_fov: false,
        target: false,
        raw_hex: String::new(),
    }
}

/* ------------------------------------------------------------------ */
/*  Memory peek                                                        */
/* ------------------------------------------------------------------ */

pub fn memory_peek(process: &str, address_hex: &str, length: usize) -> MemoryPeekResult {
    let fail = |error: String| MemoryPeekResult {
        ok: false,
        address_hex: address_hex.trim().to_string(),
        bytes_hex: String::new(),
        ascii: String::new(),
        region: None,
        error: Some(error),
    };
    let address = match parse_hex_u64(address_hex) {
        Ok(address) => address,
        Err(message) => return fail(message),
    };
    let reader = match TargetReader::open(process) {
        Ok(reader) => reader,
        Err(message) => return fail(message),
    };
    let length = length.clamp(1, 256);
    let memory = reader.memory();
    let region = match &reader {
        TargetReader::Sandbox(sandbox) => sandbox
            .regions()
            .ok()
            .and_then(|regions| {
                regions
                    .into_iter()
                    .find(|region| address >= region.base && address < region.base.saturating_add(region.size))
            })
            .map(|region| RegionView {
                base_hex: hex(region.base),
                size: region.size,
                readable: region.readable,
                writable: region.writable,
                executable: region.executable,
                kind: region.kind.clone(),
            }),
        TargetReader::Real(process_reader) => process_reader.query(address).ok().map(|region| RegionView {
            base_hex: hex(region.base),
            size: region.size,
            readable: region.readable,
            writable: region.writable,
            executable: region.executable,
            kind: region.kind.clone(),
        }),
    };
    match read_bytes(memory, address, length) {
        Ok(bytes) => MemoryPeekResult {
            ok: true,
            address_hex: hex(address),
            ascii: ascii_preview(&bytes),
            bytes_hex: bytes_hex(&bytes),
            region,
            error: None,
        },
        Err(error) => MemoryPeekResult {
            ok: false,
            address_hex: hex(address),
            bytes_hex: String::new(),
            ascii: String::new(),
            region,
            error: Some(error.message),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_parsing_rejects_garbage() {
        assert_eq!(parse_hex_u64("0x7FF610040000"), Ok(0x7FF6_1004_0000));
        assert_eq!(parse_hex_u64("7FF610040000"), Ok(0x7FF6_1004_0000));
        assert!(parse_hex_u64("").is_err());
        assert!(parse_hex_u64("xyz").is_err());
    }

    #[test]
    fn signature_tester_finds_the_sandbox_patterns() {
        let preset = aim_engine::sandbox_preset();
        let request = SignatureTestRequest {
            process: preset.process.clone(),
            module: preset.module.clone(),
            pattern: preset.sigset[0].pattern.clone(),
            kind: preset.sigset[0].kind,
            xref_offset: preset.sigset[0].xref_offset,
            addend: preset.sigset[0].addend,
        };
        let result = signature_test(&request);
        assert!(result.ok, "expected a match: {:?}", result.error);
        assert_eq!(result.match_count, 1);
        assert!(result.resolved_hex.is_some());
        let broken = SignatureTestRequest {
            pattern: "DE AD BE EF ?? 11 22 33 44 55 66 77 88 99 AA BB CC DD EE FF 00 01".into(),
            ..request
        };
        assert!(!signature_test(&broken).ok);
        let invalid = SignatureTestRequest {
            pattern: "zz zz".into(),
            ..broken
        };
        assert!(!signature_test(&invalid).ok);
    }

    #[test]
    fn struct_inspector_reads_the_sandbox_entities() {
        let preset = aim_engine::sandbox_preset();
        let result = struct_inspect(&preset, (1920, 1080));
        assert!(result.ok, "inspect failed: {:?}", result.error);
        assert_eq!(result.entities.len(), preset.layout.entity_count as usize);
        assert!(result.entities.iter().any(|entity| entity.target));
        assert!(result.local_team.is_some());
        assert!(result.entities.iter().any(|entity| entity.world.is_some()));
    }

    #[test]
    fn memory_peek_reads_the_sandbox_slot() {
        let peek = memory_peek(SANDBOX_PROCESS, "0x7FF610005000", 8);
        assert!(peek.ok, "peek failed: {:?}", peek.error);
        assert_eq!(peek.bytes_hex.split(' ').count(), 8);
        assert!(peek.region.is_some());
    }

    #[test]
    fn scan_finds_a_known_sandbox_value() {
        let request = ScanStartRequest {
            process: SANDBOX_PROCESS.into(),
            value_type: ScanValueType::I32,
            value: "100".into(),
            alignment: 4,
            writable_only: true,
            max_results: 20_000,
        };
        let (session, mut slot) = scan_open(&request, "scan_test").expect("scan");
        assert!(session.total_bytes > 0);
        let previous = slot.candidates.len();
        let refine = ScanNextRequest {
            handle_id: "scan_test".into(),
            compare: ScanCompare::Unchanged,
            value: None,
        };
        let next = scan_refine(&mut slot, &refine, Instant::now()).expect("refine");
        assert!(next.count as usize <= previous);
    }
}
