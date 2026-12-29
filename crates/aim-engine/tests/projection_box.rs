//! Projection with an explicit FOV/aspect camera and head-to-feet boxes read
//! from a view-only matrix and from the sandbox view-projection scene.

use aim_engine::{
    bind_preset_module, inspect_preset_module, read_targets_camera, sandbox_preset, AimRuntime,
    BoneDef, EngineError, EngineResult, ErrorCode, Layout, MemoryReader, Preset, RegionInfo,
    ResolvedBindings, ScreenBox, VirtualProcess, SANDBOX_MODULE_BASE, SANDBOX_MODULE_SIZE,
    SANDBOX_SCREEN,
};

fn layout() -> Layout {
    Layout {
        stride: 0x1C0,
        health: 0,
        team: 4,
        spotted: 8,
        bonematrix: 16,
        bone_stride: 48,
        entity_count: 1,
    }
}

const ENTITY_LIST: u64 = 0x0000_0100_0000_0000;
const LOCAL_PLAYER: u64 = 0x0000_0100_0000_1000;
const VIEW_MATRIX: u64 = 0x0000_0100_0000_2000;
const BONE_MATRIX: u64 = 0x0000_0100_0001_0000;

/// Tiny in-memory target process: one entity at world (0, 0, 300) with a head
/// bone at +40 and a feet bone at -95, and a view-only identity view matrix
/// (+Y up, +Z forward).
struct ViewOnlyProcess {
    entity_list: Vec<u8>,
    local: Vec<u8>,
    view: Vec<u8>,
    bones: Vec<u8>,
}

impl ViewOnlyProcess {
    fn new(entity_world_x: f32, entity_world_z: f32) -> Self {
        let mut entity_list = vec![0u8; 0x1C0];
        entity_list[0..4].copy_from_slice(&100i32.to_le_bytes());
        entity_list[4..8].copy_from_slice(&1i32.to_le_bytes());
        entity_list[8] = 1;
        entity_list[16..24].copy_from_slice(&BONE_MATRIX.to_le_bytes());
        let mut local = vec![0u8; 64];
        local[0..4].copy_from_slice(&100i32.to_le_bytes());
        local[4..8].copy_from_slice(&2i32.to_le_bytes());
        local[8] = 1;
        // View-only: row0 = right (+X), row1 = up (+Y), row3 = forward (+Z).
        let mut view = vec![0u8; 64];
        let rows: [f32; 16] = [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0,
        ];
        for (i, value) in rows.iter().enumerate() {
            view[i * 4..i * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let mut bones = vec![0u8; 16 * 48];
        let write_bone = |bones: &mut [u8], index: usize, y: f32| {
            let at = index * 48;
            for component in 0..12 {
                let value = match component {
                    0 | 5 | 10 => 1.0f32,
                    3 => entity_world_x,
                    7 => y,
                    11 => entity_world_z,
                    _ => 0.0,
                };
                bones[at + component * 4..at + component * 4 + 4]
                    .copy_from_slice(&value.to_le_bytes());
            }
        };
        write_bone(&mut bones, 6, 40.0); // head
        write_bone(&mut bones, 15, -95.0); // feet
        Self {
            entity_list,
            local,
            view,
            bones,
        }
    }
}

impl MemoryReader for ViewOnlyProcess {
    fn read(&self, address: u64, out: &mut [u8]) -> EngineResult<()> {
        let mut region = |base: u64, bytes: &[u8]| -> Option<()> {
            let end = address.checked_add(out.len() as u64)?;
            let region_end = base.checked_add(bytes.len() as u64)?;
            if address < base || end > region_end {
                return None;
            }
            let at = (address - base) as usize;
            out.copy_from_slice(&bytes[at..at + out.len()]);
            Some(())
        };
        if region(ENTITY_LIST, &self.entity_list).is_some()
            || region(LOCAL_PLAYER, &self.local).is_some()
            || region(VIEW_MATRIX, &self.view).is_some()
            || region(BONE_MATRIX, &self.bones).is_some()
        {
            return Ok(());
        }
        Err(EngineError::new(
            ErrorCode::ReadFailed,
            format!("view-only test memory has nothing at 0x{address:X}"),
        ))
    }

    fn is_readable(&self, address: u64, len: usize) -> bool {
        let mut scratch = vec![0u8; len];
        self.read(address, &mut scratch).is_ok()
    }

    fn regions(&self) -> EngineResult<Vec<RegionInfo>> {
        Ok(vec![RegionInfo {
            base: ENTITY_LIST,
            size: 0x0000_0000_0010_0000,
            readable: true,
            writable: true,
            executable: false,
            kind: "private".into(),
        }])
    }
}

fn bindings() -> ResolvedBindings {
    ResolvedBindings {
        entity_list: ENTITY_LIST,
        local_player: LOCAL_PLAYER,
        view_matrix: VIEW_MATRIX,
        signatures: Vec::new(),
        dynamic_entity_list: None,
    }
}

fn bones() -> Vec<BoneDef> {
    vec![
        BoneDef {
            name: "head".into(),
            index: 6,
        },
        BoneDef {
            name: "feet".into(),
            index: 15,
        },
    ]
}

#[test]
fn view_only_camera_projects_with_fov_and_aspect_and_builds_the_box() {
    let process = ViewOnlyProcess::new(0.0, 300.0);
    let read = read_targets_camera(
        &process,
        &bindings(),
        &layout(),
        &bones(),
        "head",
        (1920, 1080),
        960.0,
        Some(60.0),
    )
    .expect("read");
    assert_eq!(read.read_errors, 0);
    assert_eq!(read.targets.len(), 1, "entity projects inside the 60° frustum");
    let target = &read.targets[0];
    let focal_px = (1.0 / (30.0f32.to_radians()).tan()) * (1080.0 / 2.0);
    let expected_head_y = -(40.0 / 300.0) * focal_px;
    assert!((target.y - expected_head_y).abs() < 1e-2, "y {} vs {}", target.y, expected_head_y);
    let bbox = target.bbox.expect("head-to-feet box");
    // Head is the top (-124.7 px); feet at -95 cm → +296.2 px below centre.
    let expected_feet_y = (95.0 / 300.0) * focal_px;
    assert!((bbox.top - target.y).abs() < 1e-3);
    assert!((bbox.bottom - expected_feet_y).abs() < 1e-2);
    let height = bbox.bottom - bbox.top;
    assert!(((bbox.right - bbox.left) - height * 0.45).abs() < 1e-3);
    assert!((((bbox.left + bbox.right) * 0.5)).abs() < 1e-3, "box centred on x=0");
    assert_eq!(target.depth, 300.0);
    assert!(target.enemy && target.visible);
}

#[test]
fn view_only_camera_skips_targets_outside_the_aspect_frustum() {
    // x = 700 at depth 300: |ndc_x| = (700/300) * f / aspect ≈ 2.27 → out.
    let process = ViewOnlyProcess::new(700.0, 300.0);
    let read = read_targets_camera(
        &process,
        &bindings(),
        &layout(),
        &bones(),
        "head",
        (1920, 1080),
        4000.0,
        Some(60.0),
    )
    .expect("read");
    assert!(read.targets.is_empty(), "outside the horizontal FOV must be dropped");
}

#[test]
fn feet_failure_does_not_count_as_read_error_and_omits_the_box() {
    let process = ViewOnlyProcess::new(0.0, 300.0);
    let no_feet = vec![BoneDef {
        name: "head".into(),
        index: 6,
    }];
    let read = read_targets_camera(
        &process,
        &bindings(),
        &layout(),
        &no_feet,
        "head",
        (1920, 1080),
        960.0,
        Some(60.0),
    )
    .expect("read");
    assert_eq!(read.read_errors, 0);
    assert_eq!(read.targets.len(), 1);
    assert!(read.targets[0].bbox.is_none());
}

#[test]
fn sandbox_targets_carry_head_to_feet_boxes_on_the_legacy_path() {
    let process = VirtualProcess::new();
    let preset = sandbox_preset();
    let bound = bind_sandbox(&process, &preset);
    let mut runtime = AimRuntime::new(preset.clone(), SANDBOX_SCREEN);
    let tick = runtime.tick(&process, &bound, process.time_ms()).expect("tick");
    assert_eq!(tick.targets.len(), 24);
    let mut with_box = 0;
    for target in &tick.targets {
        let Some(bbox) = target.bbox else {
            continue;
        };
        with_box += 1;
        assert!(bbox.top <= bbox.bottom);
        assert!(bbox.right > bbox.left);
        // The aim bone (head) is the box top by construction.
        assert!((bbox.top - target.y).abs() < 1e-3);
        // Feet sit below the head.
        assert!(bbox.bottom > target.y + 4.0, "entity {} box {}", target.index, bbox.bottom);
    }
    assert_eq!(with_box, 24, "the sandbox preset defines a feet bone for every entity");

    // Serialized JSON uses "box" (camelCase box fields) and omits it when None.
    let json = serde_json::to_value(&tick.targets[0]).expect("json");
    let box_json = &json["box"];
    assert!(box_json["left"].is_number() && box_json["bottom"].is_number());
    let legacy = aim_engine::ScreenTarget {
        bbox: None,
        ..tick.targets[0].clone()
    };
    let legacy_json = serde_json::to_value(&legacy).expect("json");
    assert!(legacy_json.get("box").is_none());
}

fn bind_sandbox(process: &VirtualProcess, preset: &Preset) -> ResolvedBindings {
    let inspection = inspect_preset_module(
        process,
        SANDBOX_MODULE_BASE,
        SANDBOX_MODULE_SIZE,
        preset,
    );
    assert!(inspection.ok, "sandbox preset inspects cleanly: {:?}", inspection.first_fault);
    bind_preset_module(process, SANDBOX_MODULE_BASE, SANDBOX_MODULE_SIZE, preset).expect("bind")
}

// `ScreenBox` is part of the public API used by the engine overlay; keep it
// referenced here so the test fails to compile if the re-export disappears.
#[allow(dead_code)]
fn box_type_is_public(b: ScreenBox) -> ScreenBox {
    b
}
