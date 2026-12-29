//! Serialisable data model of a preset (the JSON the Tauri front-end edits).
//!
//! Every struct uses `#[serde(rename_all = "camelCase")]`; enums use the
//! renaming noted on each type, matching the TypeScript contract.

use serde::{Deserialize, Serialize};

/// Who locates the targets: computer vision, memory, or both.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    /// Computer vision only.
    Cv,
    /// Memory reading only.
    Mem,
    /// Both providers combined.
    Hybrid,
}

/// How a signature's address is computed from its match.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[serde(rename_all = "camelCase")]
pub enum SignatureKind {
    /// `module_base + match_offset + addend`, must stay inside the module.
    Direct,
    /// `module_base + match_offset + xref_offset + 4 + disp32 + addend`.
    Rip32,
}

/// One AOB signature of a preset.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SignatureDef {
    /// Stable id, referenced by [`PointerChain::signature_id`].
    pub id: String,
    /// Human label shown in the UI and in error messages.
    pub label: String,
    /// AOB pattern, whitespace separated tokens (`48 8B 05 ?? ?? ?? ??`).
    pub pattern: String,
    /// How to turn the match into an address.
    pub kind: SignatureKind,
    /// Byte offset of the disp32 inside the pattern (required for `Rip32`).
    #[serde(default)]
    pub xref_offset: Option<u32>,
    /// Signed constant added to the computed address.
    #[serde(default)]
    pub addend: i64,
}

/// What a pointer chain is used for.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[serde(rename_all = "camelCase")]
pub enum ChainRole {
    /// Address of the entity array base.
    EntityList,
    /// Address of the local player struct.
    LocalPlayer,
    /// Address of the 4x4 view-projection matrix.
    ViewMatrix,
    /// Anything else; never resolved by `bind_preset`.
    Custom,
}

impl ChainRole {
    /// The camelCase role string used in messages and serialized JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            ChainRole::EntityList => "entityList",
            ChainRole::LocalPlayer => "localPlayer",
            ChainRole::ViewMatrix => "viewMatrix",
            ChainRole::Custom => "custom",
        }
    }
}

/// One hop of a pointer chain.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ChainStep {
    /// Signed byte offset applied after the optional dereference.
    pub offset: i64,
    /// Whether the current address is dereferenced (8-byte pointer read)
    /// before adding `offset`.
    pub deref: bool,
}

/// A pointer chain rooted at a signature's resolved address.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PointerChain {
    /// Stable id.
    pub id: String,
    /// Role used by the runtime to find the chain it needs.
    pub role: ChainRole,
    /// Human label used in error messages.
    pub label: String,
    /// Id of the [`SignatureDef`] that seeds this chain.
    pub signature_id: String,
    /// Signed offset added to the signature address before the first step.
    pub base_offset: i64,
    /// Steps applied in order; may be empty (the base is then the result).
    pub steps: Vec<ChainStep>,
    /// Dynamic entity list only (`entityList` role): signed byte offset from
    /// the resolved list base to a little-endian `u32` slot count. Absent
    /// keeps the fixed `layout.entity_count` slots and is omitted from JSON,
    /// so presets that never set it serialize byte-for-byte as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count_offset: Option<i64>,
    /// Dynamic entity list only: hard cap for the count read at
    /// `count_offset` and for the slots iterated (the count must be in
    /// `1..=max_slots`, otherwise the read is rejected). Defaults to
    /// `layout.entity_count` when absent. Rejected when `count_offset` is absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_slots: Option<u32>,
}

/// Entity and bone layout inside the target process.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Layout {
    /// Byte stride between entities (`entityList + i * stride`).
    pub stride: u32,
    /// Byte offset of the `i32` health field inside an entity.
    pub health: i32,
    /// Byte offset of the `i32` team field inside an entity.
    pub team: i32,
    /// Byte offset of the `u8` spotted flag inside an entity.
    pub spotted: i32,
    /// Byte offset of the `u64` bone-matrix pointer inside an entity.
    pub bonematrix: i32,
    /// Byte stride between bones inside a bone matrix.
    #[serde(default = "default_bone_stride")]
    pub bone_stride: u32,
    /// Number of entities in the entity list.
    #[serde(default = "default_entity_count")]
    pub entity_count: u32,
}

/// Default bone stride in bytes (16 bones x 48 bytes in the sandbox).
pub fn default_bone_stride() -> u32 {
    48
}

/// Default entity count when a preset omits it.
pub fn default_entity_count() -> u32 {
    32
}

/// A named bone index inside a bone matrix.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BoneDef {
    /// Bone name (`pelvis`, `chest`, `neck`, `head`, ...).
    pub name: String,
    /// Bone index inside the bone matrix.
    pub index: u32,
}

/// Aim smoothing and field-of-view parameters.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AimConfig {
    /// Smoothing factor in `[0, 0.98]`; higher = slower approach.
    pub smoothing: f32,
    /// Dead zone radius in pixels around the crosshair.
    pub deadzone_px: f32,
    /// Field-of-view radius in pixels around the crosshair.
    pub fov_px: f32,
    /// Maximum movement per axis per tick, in pixels.
    pub max_step: f32,
    /// Velocity prediction look-ahead in milliseconds.
    pub predict_ms: f32,
    /// Name of the bone to aim at.
    pub bone: String,
    /// Vertical field of view of the game, in degrees. When set, the
    /// `viewMatrix` chain is treated as a **view-only** matrix and the
    /// projection is built here from this FOV and the screen aspect ratio
    /// (frustum clipping included). Absent keeps the legacy contract where
    /// the chain already points at a view-projection matrix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fov_y_deg: Option<f32>,
}

/// User aim tuning applied over any field map (the four sliders in the
/// Ajustes block). These are tuning values, never memory offsets.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AimTuning {
    /// Smoothing factor in `[0, 0.98]`.
    pub smoothing: f32,
    /// Field-of-view radius in pixels around the crosshair.
    pub fov_px: f32,
    /// Maximum movement per axis per tick, in pixels.
    pub max_step: f32,
    /// Velocity prediction look-ahead in milliseconds.
    pub predict_ms: f32,
}

impl Default for AimTuning {
    fn default() -> Self {
        Self {
            smoothing: 0.35,
            fov_px: 300.0,
            max_step: 40.0,
            predict_ms: 30.0,
        }
    }
}

/// Kind of output sink used to emit mouse deltas.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[serde(rename_all = "lowercase")]
pub enum SinkKind {
    /// `SendInput` relative mouse movement (default).
    SendInput,
    /// `SendInput` absolute mouse movement: the engine tracks the cursor and
    /// re-emits the new position normalized to the primary monitor.
    #[serde(rename = "sendinputAbsolute")]
    SendInputAbsolute,
    /// HID report output. Stub in this build: the session fails early with a
    /// named error instead of silently dropping input.
    Hid,
    /// Serial port packet output.
    Serial,
    /// UDP datagram output.
    Udp,
    /// In-memory sink used by the simulator and tests.
    Virtual,
    /// Writes the camera yaw/pitch straight into target memory (no `SendInput`).
    /// The worker computes the new angles from the pixel delta and patches them
    /// at the local-player angle offsets declared in [`AngleConfig`].
    Angle,
}

/// Output sink configuration.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OutputConfig {
    /// Which sink implementation to use.
    pub sink: SinkKind,
    /// Port or address configured for the sink (empty for `Virtual`).
    pub port: String,
    /// Target output rate in Hz.
    pub hz: u32,
}

/// Camera-angle output for [`SinkKind::Angle`]: offsets of the `f32` yaw and
/// pitch inside the local player struct resolved by the `localPlayer` chain.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AngleConfig {
    /// Byte offset of the camera yaw (`f32`, radians) from the local player base.
    pub yaw_offset: i32,
    /// Byte offset of the camera pitch (`f32`, radians) from the local player base.
    pub pitch_offset: i32,
}

/// Hotkey names (display only; the Tauri layer registers them).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyConfig {
    /// Toggle the aim loop on/off.
    pub toggle: String,
    /// Panic key: stop everything immediately.
    pub panic: String,
    /// Cycle the aim bone.
    pub cycle_bone: String,
}

/// A complete game preset, as stored and edited by the front-end.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    /// Schema version of the preset document.
    pub schema_version: u32,
    /// Stable preset id.
    pub id: String,
    /// Id of the game this preset belongs to.
    pub game_id: String,
    /// Display name.
    pub name: String,
    /// Display name of the game.
    pub game: String,
    /// Game build the preset was made for.
    pub build: String,
    /// Provider used for this preset.
    pub provider: Provider,
    /// Process name (e.g. `range9.exe`).
    pub process: String,
    /// Module name the signatures are scanned in (e.g. `range9.exe`).
    pub module: String,
    /// AOB signatures.
    pub sigset: Vec<SignatureDef>,
    /// Pointer chains built on the signatures.
    pub chains: Vec<PointerChain>,
    /// Entity and bone layout.
    pub layout: Layout,
    /// Named bone indices.
    pub bones: Vec<BoneDef>,
    /// Aim tuning.
    pub aim: AimConfig,
    /// Output sink configuration.
    pub output: OutputConfig,
    /// Angle-write offsets; present exactly when `output.sink` is `angle`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<AngleConfig>,
    /// Hotkey bindings.
    pub hotkeys: HotkeyConfig,
    /// ISO-8601 creation timestamp.
    pub created_at: String,
    /// ISO-8601 last-update timestamp.
    pub updated_at: String,
}
