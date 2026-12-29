//! Tests for the built-in sandbox (`VirtualProcess` + `sandbox_preset`) and
//! the inspect / bind / read pipeline running against it.

use aim_engine::{
    bind_preset, inspect_preset, read_targets, read_u64, sandbox_preset, ErrorCode, MemoryReader,
    ResolvedBindings, VirtualProcess, SANDBOX_ENTITY_LIST, SANDBOX_ENTITY_LIST_SLOT,
    SANDBOX_HEAP_BASE, SANDBOX_HEAP_SIZE, SANDBOX_LOCAL_PLAYER, SANDBOX_LOCAL_PLAYER_SLOT,
    SANDBOX_MODULE_BASE, SANDBOX_MODULE_SIZE, SANDBOX_SCREEN, SANDBOX_VIEW_MATRIX,
};

fn bound(process: &VirtualProcess) -> ResolvedBindings {
    let preset = sandbox_preset();
    let module = process.module_bytes().to_vec();
    bind_preset(process, SANDBOX_MODULE_BASE, &module, &preset).expect("sandbox preset binds")
}

#[test]
fn sandbox_memory_map_is_planted() {
    let process = VirtualProcess::new();
    assert_eq!(process.time_ms(), 2000.0);
    let module = process.module_bytes();
    assert_eq!(module.len(), SANDBOX_MODULE_SIZE as usize);
    assert_eq!(process.heap_bytes().len(), SANDBOX_HEAP_SIZE as usize);

    // Signatures are planted exactly once, at their documented offsets.
    let preset = sandbox_preset();
    for (index, offset) in [0x1000usize, 0x1100, 0x1200].into_iter().enumerate() {
        let hits = aim_engine::scan_signature_matches(module, &preset.sigset[index].pattern, 16)
            .expect("pattern valid");
        assert_eq!(
            hits,
            vec![offset],
            "signature {} must be unique",
            preset.sigset[index].id
        );
    }

    // Pointer slots and local player.
    assert_eq!(
        read_u64(&process, SANDBOX_ENTITY_LIST_SLOT).expect("slot readable"),
        SANDBOX_ENTITY_LIST
    );
    assert_eq!(
        read_u64(&process, SANDBOX_LOCAL_PLAYER_SLOT).expect("slot readable"),
        SANDBOX_LOCAL_PLAYER
    );
    assert_eq!(SANDBOX_ENTITY_LIST, SANDBOX_HEAP_BASE + 0x20000);
    assert_eq!(SANDBOX_LOCAL_PLAYER, SANDBOX_HEAP_BASE + 0x10000);
    assert_eq!(SANDBOX_VIEW_MATRIX, SANDBOX_MODULE_BASE + 0x6000);
    assert_eq!(
        aim_engine::read_i32(&process, SANDBOX_LOCAL_PLAYER).expect("health"),
        100
    );
    assert_eq!(
        aim_engine::read_i32(&process, SANDBOX_LOCAL_PLAYER + 4).expect("team"),
        2,
        "local player carries the ally team"
    );
    assert_eq!(
        aim_engine::read_bytes(&process, SANDBOX_LOCAL_PLAYER + 8, 1).expect("spotted"),
        vec![1]
    );

    // Unmapped reads fail with ReadFailed naming the address.
    let mut buffer = [0u8; 8];
    let error = process.read(0x1234, &mut buffer).expect_err("unmapped");
    assert_eq!(error.code, ErrorCode::ReadFailed);
    assert!(
        error.message.contains("0x1234"),
        "message: {}",
        error.message
    );
    assert!(!process.is_readable(SANDBOX_MODULE_BASE + SANDBOX_MODULE_SIZE, 8));
    assert!(!process.is_readable(SANDBOX_HEAP_BASE + SANDBOX_HEAP_SIZE - 4, 8));
    assert!(process.is_readable(SANDBOX_ENTITY_LIST, 8));

    let regions = process.regions().expect("regions");
    assert_eq!(regions.len(), 2);
    assert_eq!(regions[0].kind, "image");
    assert!(regions[0].readable && regions[0].writable);
    assert_eq!(regions[1].kind, "private");
    assert!(regions[1].readable && regions[1].writable && !regions[1].executable);
}

#[test]
fn inspect_preset_reports_three_signatures_and_three_chains() {
    let process = VirtualProcess::new();
    let preset = sandbox_preset();
    let module = process.module_bytes().to_vec();
    let inspection = inspect_preset(&process, SANDBOX_MODULE_BASE, &module, &preset);
    assert!(inspection.ok, "first fault: {:?}", inspection.first_fault);
    assert_eq!(inspection.first_fault, None);
    assert_eq!(inspection.signatures.len(), 3);
    assert_eq!(inspection.chains.len(), 3);

    for resolution in &inspection.signatures {
        assert!(
            resolution.ok,
            "{} failed: {:?}",
            resolution.id, resolution.error
        );
        assert_eq!(resolution.match_count, 1);
        assert!(resolution.match_address.is_some());
        assert!(resolution.address.is_some());
        assert!(resolution.error.is_none());
    }
    assert_eq!(
        inspection.signatures[0].address,
        Some(SANDBOX_ENTITY_LIST_SLOT)
    );
    assert_eq!(
        inspection.signatures[1].address,
        Some(SANDBOX_LOCAL_PLAYER_SLOT)
    );
    assert_eq!(inspection.signatures[2].address, Some(SANDBOX_VIEW_MATRIX));
    assert!(
        inspection.signatures[0].disp.is_some(),
        "rip32 reports its disp"
    );
    assert!(inspection.signatures[1].disp.is_some());

    let chains = &inspection.chains;
    assert_eq!(chains[0].role, aim_engine::ChainRole::EntityList);
    assert_eq!(chains[0].address, Some(SANDBOX_ENTITY_LIST));
    assert_eq!(chains[0].hops, vec![SANDBOX_ENTITY_LIST]);
    assert_eq!(chains[1].role, aim_engine::ChainRole::LocalPlayer);
    assert_eq!(chains[1].address, Some(SANDBOX_LOCAL_PLAYER));
    assert_eq!(chains[1].hops, vec![SANDBOX_LOCAL_PLAYER]);
    assert_eq!(chains[2].role, aim_engine::ChainRole::ViewMatrix);
    assert_eq!(chains[2].address, Some(SANDBOX_VIEW_MATRIX));
    assert!(chains[2].hops.is_empty());
    for chain in chains {
        assert!(chain.ok, "{} failed: {:?}", chain.label, chain.error);
        assert!(chain.error.is_none());
    }
}

#[test]
fn bind_preset_resolves_the_three_roles() {
    let process = VirtualProcess::new();
    let bindings = bound(&process);
    assert_eq!(bindings.entity_list, SANDBOX_ENTITY_LIST);
    assert_eq!(bindings.local_player, SANDBOX_LOCAL_PLAYER);
    assert_eq!(bindings.view_matrix, SANDBOX_VIEW_MATRIX);
    assert_eq!(bindings.signatures.len(), 3);
    assert!(bindings.signatures.iter().all(|resolution| resolution.ok));
}

#[test]
fn corrupting_one_signature_byte_fails_naming_that_signature() {
    let process = VirtualProcess::new();
    let preset = sandbox_preset();
    let mut module = process.module_bytes().to_vec();
    // Flip the first byte of the entity-list code.
    module[0x1000] ^= 0xFF;

    let error = bind_preset(&process, SANDBOX_MODULE_BASE, &module, &preset)
        .expect_err("corrupted signature must fail");
    assert_eq!(error.code, ErrorCode::SignatureNotFound);
    assert_eq!(
        error.message,
        "signature 'Entity list' (sig_entity_list) not found in module 'range9.exe'"
    );
    assert_eq!(error.context.as_deref(), Some("range9.exe"));

    // inspect_preset never errors; it records the failure and the first fault.
    let inspection = inspect_preset(&process, SANDBOX_MODULE_BASE, &module, &preset);
    assert!(!inspection.ok);
    assert!(!inspection.signatures[0].ok);
    assert!(inspection.signatures[0].address.is_none());
    assert!(inspection.signatures[0].error.is_some());
    assert!(inspection.signatures[1].ok && inspection.signatures[2].ok);
    assert_eq!(
        inspection.first_fault.as_deref(),
        Some("signature 'Entity list' (sig_entity_list) not found in module 'range9.exe'")
    );
    // The entity-list chain cannot resolve without its signature; the other
    // two chains still do.
    assert!(!inspection.chains[0].ok);
    assert!(inspection.chains[0].error.is_some());
    assert!(inspection.chains[1].ok && inspection.chains[2].ok);

    // Corrupting only the view matrix signature leaves the other two working.
    let mut module = process.module_bytes().to_vec();
    module[0x1200] = 0x00;
    let inspection = inspect_preset(&process, SANDBOX_MODULE_BASE, &module, &preset);
    assert!(!inspection.ok);
    assert!(inspection.signatures[0].ok && inspection.signatures[1].ok);
    assert!(!inspection.signatures[2].ok);
    assert!(!inspection.chains[2].ok);
    assert!(inspection.chains[0].ok && inspection.chains[1].ok);
    let error = bind_preset(&process, SANDBOX_MODULE_BASE, &module, &preset)
        .expect_err("view matrix missing");
    assert_eq!(error.code, ErrorCode::SignatureNotFound);
    assert!(
        error.message.contains("View matrix"),
        "message: {}",
        error.message
    );
    assert!(
        error.message.contains("sig_view_matrix"),
        "message: {}",
        error.message
    );
}

#[test]
fn read_targets_after_step_classifies_entities() {
    let mut process = VirtualProcess::new();
    let preset = sandbox_preset();
    let bindings = bound(&process);
    process.step(350.0);
    let read = read_targets(
        &process,
        &bindings,
        &preset.layout,
        &preset.bones,
        "head",
        SANDBOX_SCREEN,
        preset.aim.fov_px,
    )
    .expect("reads");
    let (targets, errors) = (read.targets, read.read_errors);
    assert_eq!(errors, 0);
    assert_eq!(targets.len(), 24);
    assert_eq!(
        targets
            .iter()
            .map(|target| target.index)
            .collect::<Vec<_>>(),
        (0..24).collect::<Vec<_>>()
    );

    // Population: allies 3, 8, 13, 18, 21; dead 5, 11, 17; unspotted 4, 9, 14, 19, 22, 23.
    assert_eq!(targets[0].team, 1);
    assert_eq!(targets[3].team, 2);
    assert_eq!(targets[5].health, 0);
    assert_eq!(targets[11].health, 0);
    assert_eq!(targets[17].health, 0);
    for index in [4usize, 9, 14, 19, 22, 23] {
        assert!(
            targets[index].health > 0,
            "entity {index} is alive but unspotted"
        );
        assert!(!targets[index].visible, "entity {index} must be unspotted");
    }

    let visible_enemies: Vec<_> = targets
        .iter()
        .filter(|target| target.enemy && target.visible)
        .collect();
    assert_eq!(
        visible_enemies.len(),
        10,
        "10 enemies are alive and spotted"
    );
    let in_fov: Vec<_> = targets
        .iter()
        .filter(|target| target.enemy && target.visible && target.in_fov)
        .collect();
    assert!(
        in_fov.len() >= 4,
        "expected at least 4 visible enemies in the FOV, got {}",
        in_fov.len()
    );

    // Enemy / ally / dead / unspotted distinctions are all present.
    assert!(targets.iter().any(|target| target.enemy && target.visible));
    assert!(
        targets
            .iter()
            .any(|target| !target.enemy && target.visible && target.team == 2),
        "an ally is on screen"
    );
    assert!(targets
        .iter()
        .any(|target| target.health == 0 && !target.visible));
    assert!(
        targets
            .iter()
            .any(|target| target.health > 0 && !target.visible && target.enemy),
        "an unspotted enemy is on screen"
    );

    // Every target is on screen, in front of the camera and classified consistently.
    for target in &targets {
        assert!(
            target.x.abs() <= 900.0,
            "entity {} x={} outside [-900, 900]",
            target.index,
            target.x
        );
        assert!(
            target.y.abs() <= 540.0,
            "entity {} y={} outside [-540, 540]",
            target.index,
            target.y
        );
        assert!(target.depth > 0.0);
        assert!(target.depth.is_finite());
        let expected_distance = target.x.hypot(target.y);
        assert!((target.distance_px - expected_distance).abs() < 1e-3);
        assert_eq!(target.in_fov, target.distance_px <= preset.aim.fov_px);
        assert_eq!(
            target.enemy,
            target.team != 2,
            "team 1 is the enemy team, team 2 the ally team"
        );
        assert_eq!(
            target.visible,
            target.health > 0 && ![4usize, 9, 14, 19, 22, 23].contains(&(target.index as usize))
        );
    }

    // Bone choices: the head bone sits higher on screen than the pelvis bone
    // of the same entity (smaller y = higher).
    let head_read = read_targets(
        &process,
        &bindings,
        &preset.layout,
        &preset.bones,
        "head",
        SANDBOX_SCREEN,
        preset.aim.fov_px,
    )
    .expect("reads");
    let pelvis_read = read_targets(
        &process,
        &bindings,
        &preset.layout,
        &preset.bones,
        "pelvis",
        SANDBOX_SCREEN,
        preset.aim.fov_px,
    )
    .expect("reads");
    let (head_targets, head_errors) = (head_read.targets, head_read.read_errors);
    let (pelvis_targets, pelvis_errors) = (pelvis_read.targets, pelvis_read.read_errors);
    assert_eq!((head_errors, pelvis_errors), (0, 0));
    for (head, pelvis) in head_targets.iter().zip(pelvis_targets.iter()) {
        assert!(
            head.y < pelvis.y,
            "head (y={}) must be above pelvis (y={}) for entity {}",
            head.y,
            pelvis.y,
            head.index
        );
        assert!((head.x - pelvis.x).abs() < 1.0);
    }
    // Unknown bone names fall back to the head bone.
    let fallback = read_targets(
        &process,
        &bindings,
        &preset.layout,
        &preset.bones,
        "no-such-bone",
        SANDBOX_SCREEN,
        preset.aim.fov_px,
    )
    .expect("reads")
    .targets;
    for (fallback, head) in fallback.iter().zip(head_targets.iter()) {
        assert!((fallback.x - head.x).abs() < 1e-6 && (fallback.y - head.y).abs() < 1e-6);
    }
}

#[test]
fn targets_change_after_step_and_invariants_hold_over_time() {
    let mut process = VirtualProcess::new();
    let preset = sandbox_preset();
    let bindings = bound(&process);

    let sample = |process: &VirtualProcess| -> Vec<(f32, f32, f32)> {
        let (targets, errors) = {
            let read = read_targets(
                process,
                &bindings,
                &preset.layout,
                &preset.bones,
                &preset.aim.bone,
                SANDBOX_SCREEN,
                preset.aim.fov_px,
            )
            .expect("reads");
            (read.targets, read.read_errors)
        };
        assert_eq!(errors, 0);
        targets
            .iter()
            .map(|target| (target.x, target.y, target.depth))
            .collect()
    };

    let before = sample(&process);
    process.step(500.0);
    let after = sample(&process);
    let moved = before
        .iter()
        .zip(after.iter())
        .filter(|((bx, by, bd), (ax, ay, ad))| {
            (ax - bx).abs() > 0.01 || (ay - by).abs() > 0.01 || (ad - bd).abs() > 0.01
        })
        .count();
    assert!(
        moved >= 20,
        "expected most targets to move after step(500), moved {moved}"
    );

    // Sweep 500 s of simulated time in 250 ms steps: the sandbox design keeps
    // 10 visible enemies on screen, at least 4 of them inside the 240 px FOV.
    for _ in 0..2000 {
        process.step(250.0);
        let (targets, errors) = {
            let read = read_targets(
                &process,
                &bindings,
                &preset.layout,
                &preset.bones,
                &preset.aim.bone,
                SANDBOX_SCREEN,
                preset.aim.fov_px,
            )
            .expect("reads");
            (read.targets, read.read_errors)
        };
        let time = process.time_ms();
        assert_eq!(errors, 0, "t={time}");
        assert_eq!(targets.len(), 24, "t={time}");
        let visible_enemies = targets
            .iter()
            .filter(|target| target.enemy && target.visible)
            .count();
        assert!(
            (6..=10).contains(&visible_enemies),
            "t={time}: {visible_enemies} visible enemies"
        );
        let in_fov = targets
            .iter()
            .filter(|target| target.enemy && target.visible && target.in_fov)
            .count();
        assert!(
            in_fov >= 4,
            "t={time}: only {in_fov} visible enemies in the FOV"
        );
        for target in &targets {
            assert!(
                target.x.abs() <= 900.0,
                "t={time}: entity {} at x={}",
                target.index,
                target.x
            );
            assert!(
                target.y.abs() <= 540.0,
                "t={time}: entity {} at y={}",
                target.index,
                target.y
            );
            assert!(
                target.depth > 0.0 && target.depth.is_finite(),
                "t={time}: entity {} depth={}",
                target.index,
                target.depth
            );
        }
    }
}

#[test]
fn sandbox_module_survives_step_and_view_matrix_rotates() {
    let mut process = VirtualProcess::new();
    let view_start =
        aim_engine::read_f32x16(&process, SANDBOX_VIEW_MATRIX).expect("view matrix readable");
    // Projection row 1 keeps f = 1/tan(25 deg) and row 3 encodes the yaw.
    assert!((view_start[5] - 2.144_506_9).abs() < 1e-4);
    let yaw_start = process.yaw_rad();
    assert!((view_start[12] - yaw_start.sin()).abs() < 1e-5);
    assert!((view_start[14] - yaw_start.cos()).abs() < 1e-5);

    process.step(4000.0);
    let view_later =
        aim_engine::read_f32x16(&process, SANDBOX_VIEW_MATRIX).expect("view matrix readable");
    assert!((view_later[12] - process.yaw_rad().sin()).abs() < 1e-5);
    assert!(
        (view_later[12] - view_start[12]).abs() > 1e-3,
        "the yaw must move over time"
    );

    // The signature code is untouched by stepping.
    let preset = sandbox_preset();
    for (index, offset) in [0x1000usize, 0x1100, 0x1200].into_iter().enumerate() {
        let hits = aim_engine::scan_signature_matches(
            process.module_bytes(),
            &preset.sigset[index].pattern,
            16,
        )
        .expect("pattern valid");
        assert_eq!(hits, vec![offset]);
    }
}
