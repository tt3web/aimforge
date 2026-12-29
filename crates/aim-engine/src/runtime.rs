//! Preset inspection, binding, target reading and the per-tick aim loop.
//!
//! * [`inspect_preset`] resolves every signature and pointer chain without
//!   ever failing, so the UI can show exactly what broke;
//! * [`bind_preset`] resolves the signatures and the three required chains
//!   (`entityList`, `localPlayer`, `viewMatrix`), failing fast on the first
//!   broken item;
//! * [`read_targets`] walks the entity list, reads the aim bone of every
//!   entity, projects it to the screen and classifies it;
//! * [`AimRuntime`] picks the closest eligible target, predicts its motion and
//!   produces a smoothed, clamped mouse delta per tick.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::camera::project_with_camera;
use crate::chain::{add_offset, resolve_chain, MemoryReader};
use crate::error::{EngineError, EngineResult, ErrorCode};
use crate::memory::{read_bytes, read_f32x16, read_i32, read_u32, read_u64};
use crate::module_scan::scan_warning;
use crate::signature::{
    resolution_from_result, resolve_signature_module, try_resolve_signature_in,
    try_resolve_signature_in_module, SignatureResolution,
};
use crate::types::{BoneDef, ChainRole, Layout, PointerChain, Preset};

/// Largest `maxSlots` accepted for a dynamic entity list (matches the
/// 1–4096 range enforced by the preset store).
pub const MAX_ENTITY_SLOTS: u32 = 4096;
/// Size in bytes of one bone entry read from a bone matrix.
const BONE_BYTES: usize = 48;
/// Byte offsets of the x / y / z components inside one bone entry.
const BONE_X_OFFSET: usize = 12;
const BONE_Y_OFFSET: usize = 28;
const BONE_Z_OFFSET: usize = 44;
/// Projected targets farther than this from the screen centre are dropped.
const MAX_SCREEN_OFFSET_PX: f32 = 4000.0;
/// Cap on the estimated target velocity used for prediction, in px/s.
const MAX_VELOCITY_PX_S: f32 = 4000.0;

/// Projects a world point through a row-major 4x4 view-projection matrix.
///
/// Returns `(sx, sy, w)` with `sx`/`sy` in absolute screen pixels (origin at
/// the top-left, y down) and `w` the clip-space depth. `None` when the point is
/// behind the camera (`w <= 0.001`) or any value is not finite.
pub fn project_point(view: &[f32; 16], p: [f32; 3], screen: (u32, u32)) -> Option<(f32, f32, f32)> {
    let (x, y, z) = (p[0], p[1], p[2]);
    let clip_x = view[0] * x + view[1] * y + view[2] * z + view[3];
    let clip_y = view[4] * x + view[5] * y + view[6] * z + view[7];
    let clip_w = view[12] * x + view[13] * y + view[14] * z + view[15];
    if !clip_x.is_finite() || !clip_y.is_finite() || !clip_w.is_finite() || clip_w <= 0.001 {
        return None;
    }
    let width = screen.0 as f32;
    let height = screen.1 as f32;
    let sx = (clip_x / clip_w * 0.5 + 0.5) * width;
    let sy = (1.0 - (clip_y / clip_w * 0.5 + 0.5)) * height;
    if !sx.is_finite() || !sy.is_finite() {
        return None;
    }
    Some((sx, sy, clip_w))
}

/// Axis-aligned head-to-feet box around one entity, in pixels relative to the
/// screen centre (positive x = right, positive y = down).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenBox {
    /// Left edge.
    pub left: f32,
    /// Top edge (projected head).
    pub top: f32,
    /// Right edge.
    pub right: f32,
    /// Bottom edge (projected feet).
    pub bottom: f32,
}

/// One entity projected to the screen for the current tick.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenTarget {
    /// Entity index in the entity list.
    pub index: u32,
    /// Screen x relative to the screen centre, in pixels (positive = right).
    pub x: f32,
    /// Screen y relative to the screen centre, in pixels (positive = down).
    pub y: f32,
    /// Clip-space w of the aim bone (depth).
    pub depth: f32,
    /// Health read from the entity.
    pub health: i32,
    /// Team read from the entity.
    pub team: i32,
    /// `team != local_team`.
    pub enemy: bool,
    /// `health > 0 && spotted != 0`.
    pub visible: bool,
    /// `distance_px <= fov_px`.
    pub in_fov: bool,
    /// Distance from the screen centre in pixels.
    pub distance_px: f32,
    /// Stable entity id: base address of the entity in game memory.
    pub id: u64,
    /// World position `[x, y, z]` of the aimed bone.
    pub world_pos: [f32; 3],
    /// Head-to-feet box when the preset defines a `feet` (or `foot`) bone and
    /// both bones project inside the frustum; omitted from JSON when absent.
    #[serde(rename = "box", default, skip_serializing_if = "Option::is_none")]
    pub bbox: Option<ScreenBox>,
}

/// Resolution result of one pointer chain during [`inspect_preset`].
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChainInspection {
    /// Chain id.
    pub id: String,
    /// Chain label.
    pub label: String,
    /// Chain role.
    pub role: ChainRole,
    /// Whether the chain resolved to a readable address.
    pub ok: bool,
    /// Final address when `ok`.
    pub address: Option<u64>,
    /// Address after each step (empty when the chain failed before a step).
    pub hops: Vec<u64>,
    /// Why the chain failed.
    pub error: Option<EngineError>,
}

/// Full inspection of a preset against a module image and a memory reader.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetInspection {
    /// True only when every signature and every chain resolved.
    pub ok: bool,
    /// One entry per signature, in preset order.
    pub signatures: Vec<SignatureResolution>,
    /// One entry per chain, in preset order.
    pub chains: Vec<ChainInspection>,
    /// Human message (`EngineError::message`) of the first failure, if any.
    pub first_fault: Option<String>,
    /// Total bytes of module sections scanned for the signatures (the image
    /// length per signature for the slice-based inspection).
    pub scanned_bytes: u64,
    /// Non-fatal warnings (a scan range above the 512 MiB soft limit).
    pub warnings: Vec<String>,
}

/// Dynamic entity list descriptor taken from an `entityList` chain that sets
/// `count_offset`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicEntityList {
    /// Signed byte offset from [`ResolvedBindings::entity_list`] to the
    /// little-endian `u32` slot count.
    pub count_offset: i64,
    /// Hard cap: the count must be in `1..=max_slots` and only this many slots
    /// are ever iterated.
    pub max_slots: u32,
}

/// Addresses of the three runtime chains plus the signature resolutions.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedBindings {
    /// Address of the entity array base.
    pub entity_list: u64,
    /// Address of the local player struct.
    pub local_player: u64,
    /// Address of the 4x4 view-projection matrix.
    pub view_matrix: u64,
    /// Resolutions of all signatures of the preset.
    pub signatures: Vec<SignatureResolution>,
    /// Dynamic slot count location when the `entityList` chain sets
    /// `count_offset`; `None` keeps the fixed `layout.entity_count` slots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamic_entity_list: Option<DynamicEntityList>,
}

/// Inspects every signature and chain of `preset` against `module_bytes` and
/// `reader`. Never fails: each failure is recorded on the entry, and
/// `first_fault` carries the human message of the first broken item
/// (signatures first, then chains).
pub fn inspect_preset(
    reader: &dyn MemoryReader,
    module_base: u64,
    module_bytes: &[u8],
    preset: &Preset,
) -> PresetInspection {
    let mut signatures: Vec<SignatureResolution> = Vec::with_capacity(preset.sigset.len());
    for def in &preset.sigset {
        let result = try_resolve_signature_in(&preset.module, module_base, module_bytes, def);
        signatures.push(resolution_from_result(def, &result));
    }
    let scanned_bytes = (module_bytes.len() as u64).saturating_mul(preset.sigset.len() as u64);
    finish_inspection(reader, signatures, scanned_bytes, preset)
}

/// Inspects every signature and chain of `preset` against the loaded module of
/// `reader`: the PE header is parsed through the reader and only executable
/// sections are scanned (plus `.rdata` when a signature is not found in code)
/// in 8 MiB chunks; see [`crate::module_scan`]. Never fails: each failure is
/// recorded on the entry, and `first_fault` carries the human message of the
/// first broken item (signatures first, then chains).
pub fn inspect_preset_module(
    reader: &dyn MemoryReader,
    module_base: u64,
    module_size: u64,
    preset: &Preset,
) -> PresetInspection {
    let mut signatures: Vec<SignatureResolution> = Vec::with_capacity(preset.sigset.len());
    let mut scanned_bytes = 0u64;
    for def in &preset.sigset {
        let (result, scanned) =
            resolve_signature_module(Some(&preset.module), reader, module_base, module_size, def);
        scanned_bytes = scanned_bytes.saturating_add(scanned);
        signatures.push(resolution_from_result(def, &result));
    }
    finish_inspection(reader, signatures, scanned_bytes, preset)
}

/// Inspects the chains of `preset` against already resolved `signatures` and
/// builds the report.
fn finish_inspection(
    reader: &dyn MemoryReader,
    signatures: Vec<SignatureResolution>,
    scanned_bytes: u64,
    preset: &Preset,
) -> PresetInspection {
    let mut address_by_id: HashMap<&str, Option<u64>> = HashMap::with_capacity(signatures.len());
    let mut error_by_id: HashMap<&str, EngineError> = HashMap::new();
    for resolution in &signatures {
        let resolved = if resolution.ok {
            resolution.address
        } else {
            None
        };
        address_by_id.insert(resolution.id.as_str(), resolved);
        if let Some(error) = &resolution.error {
            error_by_id.insert(resolution.id.as_str(), error.clone());
        }
    }

    let mut chains: Vec<ChainInspection> = Vec::with_capacity(preset.chains.len());
    for chain in &preset.chains {
        let mut inspection = ChainInspection {
            id: chain.id.clone(),
            label: chain.label.clone(),
            role: chain.role,
            ok: false,
            address: None,
            hops: Vec::new(),
            error: None,
        };
        match address_by_id.get(chain.signature_id.as_str()) {
            None => {
                inspection.error = Some(EngineError::new(
                    ErrorCode::SignatureNotFound,
                    format!(
                        "chain '{}' references signature '{}' which is not in the preset",
                        chain.label, chain.signature_id
                    ),
                ));
            }
            Some(None) => {
                let error = error_by_id
                    .get(chain.signature_id.as_str())
                    .cloned()
                    .unwrap_or_else(|| {
                        EngineError::new(
                            ErrorCode::SignatureNotFound,
                            format!(
                                "chain '{}' depends on signature '{}' which did not resolve",
                                chain.label, chain.signature_id
                            ),
                        )
                    });
                inspection.error = Some(error);
            }
            Some(Some(signature_address)) => match resolve_chain(reader, *signature_address, chain)
            {
                Ok(trace) => {
                    inspection.ok = true;
                    inspection.address = Some(trace.address);
                    inspection.hops = trace.hops;
                }
                Err(error) => inspection.error = Some(error),
            },
        }
        chains.push(inspection);
    }

    let first_fault = signatures
        .iter()
        .filter(|resolution| !resolution.ok)
        .find_map(|resolution| resolution.error.as_ref().map(|error| error.message.clone()))
        .or_else(|| {
            chains
                .iter()
                .filter(|chain| !chain.ok)
                .find_map(|chain| chain.error.as_ref().map(|error| error.message.clone()))
        });
    let ok =
        signatures.iter().all(|resolution| resolution.ok) && chains.iter().all(|chain| chain.ok);
    let warnings = scan_warning(scanned_bytes).into_iter().collect();
    PresetInspection {
        ok,
        signatures,
        chains,
        first_fault,
        scanned_bytes,
        warnings,
    }
}

/// Resolves the signatures and the three required chains of `preset`.
///
/// Fails fast: the first signature that does not resolve returns its error;
/// a missing `entityList` / `localPlayer` / `viewMatrix` chain returns
/// `InvalidRequest` naming the role; a chain referencing an unknown signature
/// returns `InvalidRequest` naming the chain and the signature; a broken chain
/// returns its `resolve_chain` error.
pub fn bind_preset(
    reader: &dyn MemoryReader,
    module_base: u64,
    module_bytes: &[u8],
    preset: &Preset,
) -> EngineResult<ResolvedBindings> {
    let mut resolved: HashMap<&str, u64> = HashMap::with_capacity(preset.sigset.len());
    let mut signatures: Vec<SignatureResolution> = Vec::with_capacity(preset.sigset.len());
    for def in &preset.sigset {
        let result = try_resolve_signature_in(&preset.module, module_base, module_bytes, def)?;
        signatures.push(resolution_from_result(def, &Ok(result.clone())));
        resolved.insert(def.id.as_str(), result.resolved);
    }
    bind_chains(reader, resolved, signatures, preset)
}

/// Resolves the signatures and the three required chains of `preset` against
/// the loaded module of `reader` (PE sections scanned in 8 MiB chunks; see
/// [`crate::module_scan`]). Fails fast on the first signature or chain that
/// does not resolve; see [`bind_preset`].
pub fn bind_preset_module(
    reader: &dyn MemoryReader,
    module_base: u64,
    module_size: u64,
    preset: &Preset,
) -> EngineResult<ResolvedBindings> {
    let mut resolved: HashMap<&str, u64> = HashMap::with_capacity(preset.sigset.len());
    let mut signatures: Vec<SignatureResolution> = Vec::with_capacity(preset.sigset.len());
    for def in &preset.sigset {
        let result = try_resolve_signature_in_module(
            &preset.module,
            reader,
            module_base,
            module_size,
            def,
        )?;
        signatures.push(resolution_from_result(def, &Ok(result.clone())));
        resolved.insert(def.id.as_str(), result.resolved);
    }
    bind_chains(reader, resolved, signatures, preset)
}

/// Resolves the three required chains of `preset` from already resolved
/// signatures and returns the bindings.
fn bind_chains(
    reader: &dyn MemoryReader,
    resolved: HashMap<&str, u64>,
    signatures: Vec<SignatureResolution>,
    preset: &Preset,
) -> EngineResult<ResolvedBindings> {
    let mut entity_list: Option<u64> = None;
    let mut local_player: Option<u64> = None;
    let mut view_matrix: Option<u64> = None;
    let mut dynamic_entity_list: Option<DynamicEntityList> = None;
    for role in [
        ChainRole::EntityList,
        ChainRole::LocalPlayer,
        ChainRole::ViewMatrix,
    ] {
        let Some(chain) = preset.chains.iter().find(|chain| chain.role == role) else {
            return Err(EngineError::new(
                ErrorCode::InvalidRequest,
                format!(
                    "preset '{}' has no chain with role '{}'",
                    preset.id,
                    role.as_str()
                ),
            ));
        };
        let Some(signature_address) = resolved.get(chain.signature_id.as_str()).copied() else {
            return Err(EngineError::new(
                ErrorCode::InvalidRequest,
                format!(
                    "chain '{}' references unknown signature '{}'",
                    chain.label, chain.signature_id
                ),
            ));
        };
        let trace = resolve_chain(reader, signature_address, chain)?;
        match role {
            ChainRole::EntityList => {
                dynamic_entity_list = dynamic_entity_list_for(chain, &preset.layout)?;
                entity_list = Some(trace.address);
            }
            ChainRole::LocalPlayer => {
                reject_dynamic_fields(chain)?;
                local_player = Some(trace.address);
            }
            ChainRole::ViewMatrix => {
                reject_dynamic_fields(chain)?;
                view_matrix = Some(trace.address);
            }
            ChainRole::Custom => {}
        }
    }

    let (Some(entity_list), Some(local_player), Some(view_matrix)) =
        (entity_list, local_player, view_matrix)
    else {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            format!(
                "preset '{}' did not resolve all required chain roles",
                preset.id
            ),
        ));
    };
    Ok(ResolvedBindings {
        entity_list,
        local_player,
        view_matrix,
        signatures,
        dynamic_entity_list,
    })
}

/// Rejects `countOffset` / `maxSlots` on a chain that is not the `entityList`.
fn reject_dynamic_fields(chain: &PointerChain) -> EngineResult<()> {
    if chain.count_offset.is_some() || chain.max_slots.is_some() {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            format!(
                "chain '{}' ({}) sets countOffset/maxSlots; only the entityList chain supports a dynamic count",
                chain.label,
                chain.role.as_str()
            ),
        ));
    }
    Ok(())
}

/// Builds the dynamic entity-list descriptor of an `entityList` chain and
/// validates `maxSlots` (default: `layout.entity_count`).
fn dynamic_entity_list_for(
    chain: &PointerChain,
    layout: &Layout,
) -> EngineResult<Option<DynamicEntityList>> {
    let Some(count_offset) = chain.count_offset else {
        if chain.max_slots.is_some() {
            return Err(EngineError::new(
                ErrorCode::InvalidRequest,
                format!(
                    "chain '{}' sets maxSlots without countOffset; maxSlots only applies to a dynamic entityList",
                    chain.label
                ),
            ));
        }
        return Ok(None);
    };
    let max_slots = chain.max_slots.unwrap_or(layout.entity_count);
    if max_slots == 0 || max_slots > MAX_ENTITY_SLOTS {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            format!(
                "chain '{}': maxSlots {max_slots} is out of range 1..={MAX_ENTITY_SLOTS}",
                chain.label
            ),
        ));
    }
    Ok(Some(DynamicEntityList {
        count_offset,
        max_slots,
    }))
}

/// Formats a signed byte offset as `+0x1A` / `-0x8` for messages.
fn signed_hex(offset: i64) -> String {
    if offset < 0 {
        format!("-0x{:X}", offset.unsigned_abs())
    } else {
        format!("+0x{:X}", offset as u64)
    }
}

/// Resolves the number of entity slots for the current read.
///
/// * Fixed list (the `entityList` chain has no `countOffset`): returns
///   `layout.entity_count`, exactly the pre-dynamic behaviour.
/// * Dynamic list: reads the little-endian `u32` at
///   `entity_list + count_offset` and rejects the read when the count cannot
///   be read, is `0`, or exceeds `maxSlots`.
pub fn entity_slots(
    reader: &dyn MemoryReader,
    bindings: &ResolvedBindings,
    layout: &Layout,
) -> EngineResult<u32> {
    let Some(dynamic) = bindings.dynamic_entity_list else {
        return Ok(layout.entity_count);
    };
    let Some(address) = add_offset(bindings.entity_list, dynamic.count_offset) else {
        return Err(EngineError::new(
            ErrorCode::ReadFailed,
            format!(
                "entity list count address (list base 0x{:X} {}) is outside the address space",
                bindings.entity_list,
                signed_hex(dynamic.count_offset)
            ),
        ));
    };
    let count = read_u32(reader, address).map_err(|error| {
        EngineError::new(
            ErrorCode::ReadFailed,
            format!(
                "entity list count read at 0x{address:X} (list base 0x{:X} {}) failed: {}",
                bindings.entity_list,
                signed_hex(dynamic.count_offset),
                error.message
            ),
        )
    })?;
    if count == 0 {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            format!(
                "entity list count at 0x{address:X} (list base 0x{:X} {}) is 0; expected 1..={}",
                bindings.entity_list,
                signed_hex(dynamic.count_offset),
                dynamic.max_slots
            ),
        ));
    }
    if count > dynamic.max_slots {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            format!(
                "entity list count {count} at 0x{address:X} (list base 0x{:X} {}) exceeds maxSlots {}",
                bindings.entity_list,
                signed_hex(dynamic.count_offset),
                dynamic.max_slots
            ),
        ));
    }
    Ok(count)
}

/// Reads the local team from the local player struct (`local_player + layout.team`).
///
/// Returns 0 when the address cannot be formed or read.
pub fn local_team(reader: &dyn MemoryReader, bindings: &ResolvedBindings, layout: &Layout) -> i32 {
    let Some(address) = add_offset(bindings.local_player, i64::from(layout.team)) else {
        return 0;
    };
    read_i32(reader, address).unwrap_or(0)
}

/// Output of one [`read_targets`] call.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetRead {
    /// Projected targets, in entity order.
    pub targets: Vec<ScreenTarget>,
    /// Number of memory reads that failed while reading the entity fields,
    /// bone pointers and bone bytes (a failed view-matrix read counts one).
    pub read_errors: u32,
    /// Entity slots iterated: `layout.entity_count` for a fixed list, the
    /// validated `u32` count for a dynamic list.
    pub slots: u32,
}

/// Reads and projects the aim bone of every entity.
///
/// The slot count comes from [`entity_slots`]: `layout.entity_count` for a
/// fixed list, or the validated `u32` count of a dynamic list. When the count
/// cannot be read, is `0`, or exceeds `maxSlots`, the read is rejected with
/// that error and no targets are returned. A failure to read the view matrix
/// returns an empty `TargetRead` with one read error; a failure to read the
/// local team counts zero (team 0 is used). Entities whose fields, bone
/// pointer or bone bytes cannot be read are skipped and counted; entities
/// that do not project or project farther than 4000 px from the centre are
/// skipped silently.
///
/// Classification: `enemy = team != local_team`,
/// `visible = health > 0 && spotted != 0`, `in_fov = distance_px <= fov_px`.
pub fn read_targets(
    reader: &dyn MemoryReader,
    bindings: &ResolvedBindings,
    layout: &Layout,
    bones: &[BoneDef],
    bone_name: &str,
    screen: (u32, u32),
    fov_px: f32,
) -> EngineResult<TargetRead> {
    read_targets_camera(reader, bindings, layout, bones, bone_name, screen, fov_px, None)
}

/// Same as [`read_targets`], but with an optional vertical FOV for the
/// view-only camera projection (see [`crate::camera::project_with_camera`]).
///
/// When `fov_y_deg` is `Some`, the `viewMatrix` memory is treated as a
/// view-only matrix and points outside the FOV/aspect frustum are skipped.
/// When it is `None`, the memory already holds a view-projection matrix and
/// the behaviour is exactly [`read_targets`].
///
/// The optional head-to-feet box needs a bone named `feet` (or `foot`) in
/// `bones`; without it, `box` stays absent and no extra bone is read.
#[allow(clippy::too_many_arguments)]
pub fn read_targets_camera(
    reader: &dyn MemoryReader,
    bindings: &ResolvedBindings,
    layout: &Layout,
    bones: &[BoneDef],
    bone_name: &str,
    screen: (u32, u32),
    fov_px: f32,
    fov_y_deg: Option<f32>,
) -> EngineResult<TargetRead> {
    let slots = entity_slots(reader, bindings, layout)?;
    let mut errors: u32 = 0;
    let team_local = local_team(reader, bindings, layout);
    let view = match read_f32x16(reader, bindings.view_matrix) {
        Ok(view) => view,
        Err(_) => {
            return Ok(TargetRead {
                targets: Vec::new(),
                read_errors: 1,
                slots,
            })
        }
    };
    let bone_index = resolve_bone_index(bones, bone_name);
    let feet_index = resolve_feet_bone_index(bones);
    let half_width = screen.0 as f32 * 0.5;
    let half_height = screen.1 as f32 * 0.5;
    let mut targets: Vec<ScreenTarget> = Vec::with_capacity(slots.min(MAX_ENTITY_SLOTS) as usize);

    for index in 0..slots {
        let Some(entity) = entity_base(bindings.entity_list, index, layout.stride) else {
            errors = errors.saturating_add(1);
            continue;
        };
        let (
            Some(health_address),
            Some(team_address),
            Some(spotted_address),
            Some(bone_pointer_address),
        ) = (
            add_offset(entity, i64::from(layout.health)),
            add_offset(entity, i64::from(layout.team)),
            add_offset(entity, i64::from(layout.spotted)),
            add_offset(entity, i64::from(layout.bonematrix)),
        )
        else {
            errors = errors.saturating_add(1);
            continue;
        };
        let health = match read_i32(reader, health_address) {
            Ok(value) => value,
            Err(_) => {
                errors = errors.saturating_add(1);
                continue;
            }
        };
        let team = match read_i32(reader, team_address) {
            Ok(value) => value,
            Err(_) => {
                errors = errors.saturating_add(1);
                continue;
            }
        };
        let spotted = match read_bytes(reader, spotted_address, 1) {
            Ok(bytes) if !bytes.is_empty() => bytes[0],
            _ => {
                errors = errors.saturating_add(1);
                continue;
            }
        };
        let bone_pointer = match read_u64(reader, bone_pointer_address) {
            Ok(value) => value,
            Err(_) => {
                errors = errors.saturating_add(1);
                continue;
            }
        };
        let Some(bone_offset) = u64::from(bone_index).checked_mul(u64::from(layout.bone_stride))
        else {
            errors = errors.saturating_add(1);
            continue;
        };
        let Some(bone_address) = bone_pointer.checked_add(bone_offset) else {
            errors = errors.saturating_add(1);
            continue;
        };
        let bone = match read_bytes(reader, bone_address, BONE_BYTES) {
            Ok(bytes) if bytes.len() >= BONE_BYTES => bytes,
            _ => {
                errors = errors.saturating_add(1);
                continue;
            }
        };
        let position = [
            f32::from_le_bytes([
                bone[BONE_X_OFFSET],
                bone[BONE_X_OFFSET + 1],
                bone[BONE_X_OFFSET + 2],
                bone[BONE_X_OFFSET + 3],
            ]),
            f32::from_le_bytes([
                bone[BONE_Y_OFFSET],
                bone[BONE_Y_OFFSET + 1],
                bone[BONE_Y_OFFSET + 2],
                bone[BONE_Y_OFFSET + 3],
            ]),
            f32::from_le_bytes([
                bone[BONE_Z_OFFSET],
                bone[BONE_Z_OFFSET + 1],
                bone[BONE_Z_OFFSET + 2],
                bone[BONE_Z_OFFSET + 3],
            ]),
        ];
        let Some(head) = project_with_camera(&view, position, screen, fov_y_deg) else {
            continue;
        };
        let x = head.x - half_width;
        let y = head.y - half_height;
        if !x.is_finite()
            || !y.is_finite()
            || x.abs() > MAX_SCREEN_OFFSET_PX
            || y.abs() > MAX_SCREEN_OFFSET_PX
        {
            continue;
        }
        let distance_px = x.hypot(y);
        // Optional head-to-feet box: only when the preset names a feet bone.
        // A failed feet read never counts as a target read error — the target
        // itself is still valid for aiming, it just has no box.
        let bbox = feet_index.and_then(|feet_index| {
            let feet_position =
                read_bone_position(reader, bone_pointer, feet_index, layout.bone_stride)?;
            let feet = project_with_camera(&view, feet_position, screen, fov_y_deg)?;
            let feet_x = feet.x - half_width;
            let feet_y = feet.y - half_height;
            if !feet_x.is_finite() || !feet_y.is_finite() {
                return None;
            }
            head_to_feet_box(x, y, feet_x, feet_y)
        });
        targets.push(ScreenTarget {
            index,
            x,
            y,
            depth: head.depth,
            health,
            team,
            enemy: team != team_local,
            visible: health > 0 && spotted != 0,
            in_fov: distance_px <= fov_px,
            distance_px,
            id: entity,
            world_pos: position,
            bbox,
        });
    }
    Ok(TargetRead {
        targets,
        read_errors: errors,
        slots,
    })
}

/// Picks the bone index for `bone_name`: exact name, then `head`
/// (case-insensitive), then the first bone, then 0.
fn resolve_bone_index(bones: &[BoneDef], bone_name: &str) -> u32 {
    if let Some(bone) = bones.iter().find(|bone| bone.name == bone_name) {
        return bone.index;
    }
    if let Some(bone) = bones
        .iter()
        .find(|bone| bone.name.eq_ignore_ascii_case("head"))
    {
        return bone.index;
    }
    bones.first().map_or(0, |bone| bone.index)
}

/// Index of the `feet` (or `foot`) bone used to close the overlay box.
fn resolve_feet_bone_index(bones: &[BoneDef]) -> Option<u32> {
    bones
        .iter()
        .find(|bone| {
            bone.name.eq_ignore_ascii_case("feet")
                || bone.name.eq_ignore_ascii_case("foot")
                || bone.name.eq_ignore_ascii_case("feet_l")
        })
        .map(|bone| bone.index)
}

/// Reads one bone position (x at +12, y at +28, z at +44 of the 48-byte
/// entry). Returns `None` on any read failure or non-finite component.
fn read_bone_position(
    reader: &dyn MemoryReader,
    bone_pointer: u64,
    bone_index: u32,
    bone_stride: u32,
) -> Option<[f32; 3]> {
    let offset = u64::from(bone_index).checked_mul(u64::from(bone_stride))?;
    let address = bone_pointer.checked_add(offset)?;
    let bone = read_bytes(reader, address, BONE_BYTES).ok()?;
    if bone.len() < BONE_BYTES {
        return None;
    }
    let component = |at: usize| {
        f32::from_le_bytes([bone[at], bone[at + 1], bone[at + 2], bone[at + 3]])
    };
    let position = [
        component(BONE_X_OFFSET),
        component(BONE_Y_OFFSET),
        component(BONE_Z_OFFSET),
    ];
    if position.iter().all(|value| value.is_finite()) {
        Some(position)
    } else {
        None
    }
}

/// Builds the head-to-feet box from the projected head and feet offsets
/// (relative to the screen centre). Zero when the feet are not meaningfully
/// below the head.
fn head_to_feet_box(head_x: f32, head_y: f32, feet_x: f32, feet_y: f32) -> Option<ScreenBox> {
    let height = feet_y - head_y;
    if !height.is_finite() || height <= 4.0 {
        return None;
    }
    let width = (height * 0.45).clamp(8.0, 600.0);
    let center_x = (head_x + feet_x) * 0.5;
    let left = center_x - width * 0.5;
    let right = center_x + width * 0.5;
    if !left.is_finite() || !right.is_finite() {
        return None;
    }
    Some(ScreenBox {
        left,
        top: head_y,
        right,
        bottom: feet_y,
    })
}

fn entity_base(entity_list: u64, index: u32, stride: u32) -> Option<u64> {
    let offset = u64::from(index).checked_mul(u64::from(stride))?;
    entity_list.checked_add(offset)
}

/// Final per-tick clamp applied by the engine worker right before handing a
/// delta to the input sink. The controller already clamps, but the worker is
/// the last gate: a sink must never receive more than `max_step` pixels on
/// either axis in one tick, no matter where the delta came from. Non-finite
/// values and a non-finite/negative `max_step` produce zero.
pub fn clamp_tick_delta(dx: f32, dy: f32, max_step: f32) -> (f32, f32) {
    if !dx.is_finite() || !dy.is_finite() || !max_step.is_finite() || max_step <= 0.0 {
        return (0.0, 0.0);
    }
    (dx.clamp(-max_step, max_step), dy.clamp(-max_step, max_step))
}

/// Output of one [`AimRuntime::tick`].
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TickOutput {
    /// All projected targets of this tick.
    pub targets: Vec<ScreenTarget>,
    /// Index of the selected target, if any.
    pub target_index: Option<u32>,
    /// The selected target, if any.
    pub target: Option<ScreenTarget>,
    /// Mouse delta x for this tick (pixels, already smoothed and clamped).
    pub move_dx: f32,
    /// Mouse delta y for this tick (pixels, already smoothed and clamped).
    pub move_dy: f32,
    /// Number of memory reads that failed while reading the target list.
    pub read_errors: u32,
    /// Entity slots iterated this tick (`layout.entity_count` for a fixed
    /// list, the validated dynamic count otherwise).
    pub slots: u32,
}

/// The tracking state of the previous tick (for velocity prediction).
#[derive(Clone, Copy, Debug)]
struct TrackedTarget {
    index: u32,
    x: f32,
    y: f32,
    at_ms: f64,
}

/// Result of one [`AimController::decide`] call: the picked position in the
/// `targets` slice and the delta already smoothed and clamped. Sending it is
/// the caller's job (the engine worker), which closes the pipeline
/// dead zone → FOV → pick → smooth → clamp → send.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AimDecision {
    /// Position in the input slice of the picked target, if any.
    pub target: Option<usize>,
    /// Smoothed, clamped delta x in pixels.
    pub move_dx: f32,
    /// Smoothed, clamped delta y in pixels.
    pub move_dy: f32,
}

/// Stage-ordered aim controller.
///
/// The decision pipeline is fixed:
///
/// 1. **dead zone** — its radius is sanitized first and gates the smooth
///    stage, so a target inside it can be selected but never produces a move;
/// 2. **FOV** — only targets with `distance_px <= fov_px` survive;
/// 3. **pick** — among `enemy && visible && in_fov`, the smallest
///    `distance_px` wins (ties keep the lowest index);
/// 4. **smooth** — velocity prediction from the previous tick of the same
///    target index (dt clamped to 1..250 ms, speed capped at 4000 px/s),
///    scaled by `gain = max(1 - smoothing.clamp(0, 0.98), 0.02)`;
/// 5. **clamp** — each axis is clamped to `±max_step`; non-finite values
///    become zero;
/// 6. **send** — performed by the caller with the returned delta.
///
/// A target inside the dead zone is still reported as picked (selection is not
/// dropped just because the crosshair is already on it); its delta is zero and
/// the next tick keeps tracking it for prediction.
pub struct AimController {
    smoothing: f32,
    deadzone_px: f32,
    fov_px: f32,
    max_step: f32,
    predict_ms: f32,
    previous: Option<TrackedTarget>,
}

impl AimController {
    /// Creates a controller from the preset aim tuning.
    pub fn new(aim: &crate::types::AimConfig) -> Self {
        let mut controller = Self {
            smoothing: 0.0,
            deadzone_px: 0.0,
            fov_px: 0.0,
            max_step: 0.0,
            predict_ms: 0.0,
            previous: None,
        };
        controller.configure(aim);
        controller
    }

    /// Applies new tuning values (sanitized: non-finite falls back, smoothing
    /// clamped to 0..0.98) and clears the prediction tracking.
    pub fn configure(&mut self, aim: &crate::types::AimConfig) {
        self.smoothing = if aim.smoothing.is_finite() {
            aim.smoothing.clamp(0.0, 0.98)
        } else {
            0.0
        };
        self.deadzone_px = if aim.deadzone_px.is_finite() {
            aim.deadzone_px.max(0.0)
        } else {
            0.0
        };
        self.fov_px = if aim.fov_px.is_finite() && aim.fov_px > 0.0 {
            aim.fov_px
        } else {
            0.0
        };
        self.max_step = if aim.max_step.is_finite() {
            aim.max_step.max(0.0)
        } else {
            0.0
        };
        self.predict_ms = if aim.predict_ms.is_finite() {
            aim.predict_ms.max(0.0)
        } else {
            0.0
        };
        self.previous = None;
    }

    /// Clears the previous-target tracking used for prediction.
    pub fn reset(&mut self) {
        self.previous = None;
    }

    /// Configured maximum movement per axis per tick, in pixels.
    pub fn max_step(&self) -> f32 {
        self.max_step
    }

    /// Runs the decision pipeline for one tick (dead zone → FOV → pick →
    /// smooth → clamp). The caller sends the returned delta.
    pub fn decide(&mut self, targets: &[ScreenTarget], now_ms: f64) -> AimDecision {
        // Stage 1 — dead zone radius first: it is the gate applied in the
        // smooth stage and never lets a later stage emit inside it.
        let deadzone = self.deadzone_px;
        // Stage 2 — FOV filter against the sanitized radius.
        let fov = self.fov_px;
        // Stage 3 — pick the closest eligible target inside the FOV.
        let mut chosen: Option<usize> = None;
        for (position, target) in targets.iter().enumerate() {
            let eligible = target.enemy && target.visible && target.distance_px <= fov;
            if !eligible {
                continue;
            }
            let better = match chosen {
                None => true,
                Some(current) => target.distance_px < targets[current].distance_px,
            };
            if better {
                chosen = Some(position);
            }
        }
        let Some(chosen) = chosen else {
            self.previous = None;
            return AimDecision::default();
        };
        let target = &targets[chosen];
        let dx = target.x;
        let dy = target.y;

        // Stage 4 — smooth: dead zone gate, prediction, gain.
        let gain = (1.0 - self.smoothing).max(0.02);
        let predict_seconds = self.predict_ms / 1000.0;
        let mut move_dx = 0.0f32;
        let mut move_dy = 0.0f32;
        if dx.hypot(dy) > deadzone {
            let (mut velocity_x, mut velocity_y) = (0.0f32, 0.0f32);
            if let Some(previous) = self.previous {
                if previous.index == target.index
                    && now_ms.is_finite()
                    && previous.at_ms.is_finite()
                {
                    let dt_ms = now_ms - previous.at_ms;
                    if dt_ms > 0.0 {
                        let dt_seconds = (dt_ms.clamp(1.0, 250.0) / 1000.0) as f32;
                        velocity_x = (dx - previous.x) / dt_seconds;
                        velocity_y = (dy - previous.y) / dt_seconds;
                        let speed = velocity_x.hypot(velocity_y);
                        if speed > MAX_VELOCITY_PX_S && speed.is_finite() {
                            let scale = MAX_VELOCITY_PX_S / speed;
                            velocity_x *= scale;
                            velocity_y *= scale;
                        }
                    }
                }
            }
            let predicted_x = dx + velocity_x * predict_seconds;
            let predicted_y = dy + velocity_y * predict_seconds;
            // Stage 5 — clamp each axis to ±max_step.
            move_dx = (predicted_x * gain).clamp(-self.max_step, self.max_step);
            move_dy = (predicted_y * gain).clamp(-self.max_step, self.max_step);
            if !move_dx.is_finite() {
                move_dx = 0.0;
            }
            if !move_dy.is_finite() {
                move_dy = 0.0;
            }
        }
        self.previous = Some(TrackedTarget {
            index: target.index,
            x: dx,
            y: dy,
            at_ms: now_ms,
        });
        AimDecision {
            target: Some(chosen),
            move_dx,
            move_dy,
        }
    }
}

/// Stateful aim loop: holds the preset and the controller, reads targets and
/// turns each [`AimRuntime::tick`] into a smoothed, clamped mouse delta.
pub struct AimRuntime {
    preset: Preset,
    screen: (u32, u32),
    controller: AimController,
}

impl AimRuntime {
    /// Creates a runtime for `preset` on a screen of `screen` pixels.
    pub fn new(preset: Preset, screen: (u32, u32)) -> Self {
        let controller = AimController::new(&preset.aim);
        Self {
            preset,
            screen,
            controller,
        }
    }

    /// Replaces the preset (and resets tracking state).
    pub fn set_preset(&mut self, preset: Preset) {
        self.controller.configure(&preset.aim);
        self.preset = preset;
        self.controller.reset();
    }

    /// Clears the previous-target tracking used for prediction.
    pub fn reset(&mut self) {
        self.controller.reset();
    }

    /// The preset currently driving the runtime.
    pub fn preset(&self) -> &Preset {
        &self.preset
    }

    /// Screen size the runtime projects against.
    pub fn screen(&self) -> (u32, u32) {
        self.screen
    }

    /// Runs one tick.
    ///
    /// * reads the targets with [`read_targets_camera`] using the preset's
    ///   projection mode (`aim.fovYDeg` present = view-only camera, absent =
    ///   view-projection matrix) and the optional head-to-feet boxes;
    /// * hands the targets to the [`AimController`] (dead zone → FOV → pick →
    ///   smooth → clamp) and maps the picked position back to the entity
    ///   index;
    /// * returns zero movement when no eligible target exists;
    /// * returns the [`read_targets_camera`] rejection (unreadable / zero /
    ///   oversized dynamic entity list count) unchanged; the caller decides
    ///   whether to stop.
    pub fn tick(
        &mut self,
        reader: &dyn MemoryReader,
        bindings: &ResolvedBindings,
        now_ms: f64,
    ) -> EngineResult<TickOutput> {
        let aim_bone = self.preset.aim.bone.clone();
        let fov_px = self.preset.aim.fov_px;
        let fov_y_deg = self.preset.aim.fov_y_deg;
        let read = read_targets_camera(
            reader,
            bindings,
            &self.preset.layout,
            &self.preset.bones,
            &aim_bone,
            self.screen,
            fov_px,
            fov_y_deg,
        )?;
        let slots = read.slots;
        let targets = read.targets;
        let read_errors = read.read_errors;

        let decision = self.controller.decide(&targets, now_ms);
        let target = decision.target.and_then(|position| targets.get(position).cloned());
        Ok(TickOutput {
            target_index: target.as_ref().map(|target| target.index),
            target,
            targets,
            move_dx: decision.move_dx,
            move_dy: decision.move_dy,
            read_errors,
            slots,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_point_rejects_behind_camera_and_non_finite() {
        let view = [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0,
        ];
        assert!(project_point(&view, [0.0, 0.0, 0.0], (1920, 1080)).is_none());
        assert!(project_point(&view, [0.0, 0.0, -1.0], (1920, 1080)).is_none());
        assert!(project_point(&view, [f32::NAN, 0.0, 5.0], (1920, 1080)).is_none());
        let (sx, sy, w) =
            project_point(&view, [0.0, 0.0, 5.0], (1920, 1080)).expect("centre projects");
        assert!((sx - 960.0).abs() < 1e-3);
        assert!((sy - 540.0).abs() < 1e-3);
        assert!((w - 5.0).abs() < 1e-5);
        let (sx, sy, _) =
            project_point(&view, [2.5, 5.0, 5.0], (1920, 1080)).expect("offset projects");
        assert!((sx - 1440.0).abs() < 1e-2);
        assert!((sy - 0.0).abs() < 1e-2);
    }
}
