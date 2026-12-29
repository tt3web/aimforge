//! # aim-engine
//!
//! Game-agnostic aim engine core for the AIMFORGE desktop app. The crate is
//! pure Rust (plus raw Win32 FFI on Windows) and has no UI dependencies:
//!
//! | module | purpose |
//! |---|---|
//! | [`error`] | [`EngineError`] / [`ErrorCode`] / [`EngineResult`] |
//! | [`types`] | serialisable [`Preset`] data model (`camelCase` JSON) |
//! | [`pattern`] | AOB pattern parsing and scanning |
//! | [`module_scan`] | PE header parsing, section ranges and the chunked scanner (8 MiB windows, 256-byte tail overlap) |
//! | [`signature`] | direct / rip32 signature resolution into absolute addresses |
//! | [`chain`] | pointer-chain walking over any [`MemoryReader`] |
//! | [`memory`] | process attach, module list, region queries, typed reads |
//! | [`process`] | process list and lookup |
//! | [`scan`] | memory value scanner (`first_scan` / `next_scan`) |
//! | [`pointer_scan`] | backwards pointer-chain scanner |
//! | [`input`] | output sinks: virtual, SendInput, UDP, serial |
//! | [`vision`] | letterbox, YOLOv8 decoding + NMS, optional ONNX detector |
//! | [`virtual_process`] | deterministic simulated target (`range9.exe`) + sandbox preset |
//! | [`runtime`] | preset inspection/binding, target reading, per-tick aim loop |
//!
//! ## Typical use (simulator)
//!
//! ```no_run
//! use aim_engine::prelude::*;
//!
//! let mut process = VirtualProcess::new();
//! let preset = sandbox_preset();
//! let module = process.module_bytes().to_vec();
//! let inspection = inspect_preset(&process, SANDBOX_MODULE_BASE, &module, &preset);
//! assert!(inspection.ok);
//! let bindings = bind_preset(&process, SANDBOX_MODULE_BASE, &module, &preset).expect("bind");
//! let mut runtime = AimRuntime::new(preset, SANDBOX_SCREEN);
//! process.step(16.0);
//! let tick = runtime.tick(&process, &bindings, process.time_ms()).expect("tick");
//! println!("target {:?} move ({}, {})", tick.target_index, tick.move_dx, tick.move_dy);
//! ```

#![forbid(unsafe_op_in_unsafe_fn)]

pub mod angle;
pub mod camera;
pub mod chain;
pub mod entities;
pub mod error;
pub mod fieldmap;
pub mod input;
pub mod memory;
pub mod module_scan;
pub mod pattern;
pub mod pointer_scan;
pub mod process;
pub mod runtime;
pub mod scan;
pub mod signature;
pub mod types;
pub mod virtual_process;
pub mod vision;

#[cfg(windows)]
mod winapi;

pub use camera::{
    compose_view_projection, project_with_camera, sanitize_fov_y, screen_aspect, ProjectedPoint,
    MAX_FOV_Y_DEG, MIN_FOV_Y_DEG,
};
pub use angle::{angle_step, apply_angle_step, focal_px, AnglePatch, MemoryWriter, MAX_PITCH_RAD};
pub use entities::{classify, entity_source_for, ClassifiedEntity, EntitySource, EntitySourceCtx};
pub use chain::{add_offset, is_canonical_user, resolve_chain, ChainTrace, MemoryReader};
pub use error::{EngineError, EngineResult, ErrorCode};
pub use fieldmap::{
    build_preset, classify_engine, detect_engine, dumper_tool_name, preset_id_for, sha256,
    sha256_file, sha256_hex, validate_target, validate_vtable, CacheState, ChainCheck, DumpCache,
    EngineDetection, EngineFacts, FieldValidation, FileSection, Manifest, ManifestEntry, PeFile,
    PresetInputs, DumperSpec, SigSpec, StepSpec,
};
pub use input::{
    create_sink, AngleSink, HidSink, InputSink, SendInputMode, SendInputSink, SerialSink, UdpSink,
    VirtualSink,
};
pub use memory::{
    read_bytes, read_f32, read_f32x16, read_i32, read_u32, read_u64, ModuleInfo, ProcessReader,
    RegionInfo,
};
pub use module_scan::{
    find_pattern_hits, find_pattern_in_ranges, module_scan_ranges, parse_pe, scan_warning,
    search_module_pattern, ChunkedScanner, PatternHit, PatternHits, PatternSearch, PeHeaders,
    PeSection, ScanFilter, ScanRange, IMAGE_SCN_MEM_EXECUTE, SCAN_CHUNK_BYTES,
    SCAN_SOFT_WARNING_BYTES, SCAN_TAIL_OVERLAP,
};
pub use pattern::AobPattern;
pub use pointer_scan::{pointer_scan, PointerChainHit, PointerScanOptions};
pub use process::{find_process, list_processes, ProcessEntry};
pub use runtime::{
    bind_preset, bind_preset_module, clamp_tick_delta, entity_slots, inspect_preset,
    inspect_preset_module, local_team, project_point, read_targets, read_targets_camera,
    AimController, AimDecision, AimRuntime, ChainInspection, DynamicEntityList, PresetInspection,
    ResolvedBindings, ScreenBox, ScreenTarget, TargetRead, TickOutput, MAX_ENTITY_SLOTS,
};
pub use scan::{
    first_scan, next_scan, ScanCandidate, ScanCompare, ScanOptions, ScanProgress, ScanValueType,
};
pub use signature::{
    scan_signature_matches, try_resolve_signature, try_resolve_signature_in,
    try_resolve_signature_in_module, ResolvedSignature, SignatureResolution,
    MAX_SIGNATURE_MATCHES,
};
pub use types::{
    AimConfig, AimTuning, AngleConfig, BoneDef, ChainRole, ChainStep, HotkeyConfig, Layout,
    OutputConfig, PointerChain, Preset, Provider, SignatureDef, SignatureKind, SinkKind,
};
pub use virtual_process::{
    sandbox_preset, VirtualProcess, SANDBOX_ALLY_TEAM, SANDBOX_ENEMY_TEAM, SANDBOX_ENTITY_COUNT,
    SANDBOX_ENTITY_LIST, SANDBOX_ENTITY_LIST_SLOT, SANDBOX_HEAP_BASE, SANDBOX_HEAP_SIZE,
    SANDBOX_LOCAL_PLAYER, SANDBOX_LOCAL_PLAYER_SLOT, SANDBOX_MODULE_BASE, SANDBOX_MODULE_NAME,
    SANDBOX_MODULE_SIZE, SANDBOX_PROCESS, SANDBOX_SCREEN, SANDBOX_STRIDE, SANDBOX_VIEW_MATRIX,
};
pub use vision::{decode_yolov8, letterbox_to_tensor, validate_frame, Detection, Detector, Frame};

#[cfg(feature = "onnx")]
pub use vision::OnnxDetector;

/// Convenience imports for consumers of the crate.
pub mod prelude {
    pub use crate::{
        bind_preset, inspect_preset, read_targets, sandbox_preset, AimRuntime, EngineError,
        EngineResult, ErrorCode, MemoryReader, Preset, ProcessReader, ScreenTarget, TickOutput,
        VirtualProcess, SANDBOX_MODULE_BASE, SANDBOX_SCREEN,
    };
}
