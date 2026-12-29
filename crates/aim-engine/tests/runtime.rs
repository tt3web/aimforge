//! Tests for `runtime`: projection, target reads, target selection, smoothing,
//! dead zone, prediction and bind errors.

mod common;

use aim_engine::{
    bind_preset, inspect_preset, project_point, read_targets, sandbox_preset, AimRuntime,
    ChainRole, ErrorCode, Preset, ResolvedBindings, VirtualProcess, SANDBOX_ENTITY_LIST,
    SANDBOX_MODULE_BASE, SANDBOX_SCREEN,
};

fn bindings(process: &VirtualProcess) -> ResolvedBindings {
    let preset = sandbox_preset();
    let module = process.module_bytes().to_vec();
    bind_preset(process, SANDBOX_MODULE_BASE, &module, &preset).expect("binds")
}

#[test]
fn project_point_maps_world_to_screen_pixels() {
    let mut view = [0f32; 16];
    view[0] = 2.0;
    view[5] = 2.0;
    view[14] = 1.0; // clip.w = z
                    // Centre of the screen.
    let (sx, sy, w) = project_point(&view, [0.0, 0.0, 5.0], (1920, 1080)).expect("centre");
    assert!((sx - 960.0).abs() < 1e-3);
    assert!((sy - 540.0).abs() < 1e-3);
    assert!((w - 5.0).abs() < 1e-5);
    // Right / up: clip.x = 2 * 2.5 = 5, clip.y = 5, clip.w = 5 → ndc (1, 1).
    let (sx, sy, _) = project_point(&view, [2.5, 2.5, 5.0], (1920, 1080)).expect("corner");
    assert!((sx - 1920.0).abs() < 1e-2);
    assert!((sy - 0.0).abs() < 1e-2);
    // Behind the camera or behind the near plane.
    assert!(project_point(&view, [0.0, 0.0, -1.0], (1920, 1080)).is_none());
    assert!(project_point(&view, [0.0, 0.0, 0.0], (1920, 1080)).is_none());
    // An identity-style matrix with zero w row rejects everything.
    let zero = [0f32; 16];
    assert!(project_point(&zero, [0.0, 0.0, 1.0], (1920, 1080)).is_none());
    // Non-finite inputs are rejected.
    assert!(project_point(&view, [f32::NAN, 0.0, 5.0], (1920, 1080)).is_none());
    assert!(project_point(&view, [f32::INFINITY, 0.0, 5.0], (1920, 1080)).is_none());
}

#[test]
fn tick_selects_the_closest_eligible_target_and_clamps_the_move() {
    let process = VirtualProcess::new();
    let preset = sandbox_preset();
    let bindings = bindings(&process);
    let mut runtime = AimRuntime::new(preset.clone(), SANDBOX_SCREEN);

    let tick = runtime.tick(&process, &bindings, process.time_ms()).expect("tick");
    assert_eq!(tick.read_errors, 0);
    assert_eq!(tick.targets.len(), 24);
    let target = tick.target.clone().expect("a target is selected");
    assert_eq!(tick.target_index, Some(target.index));
    assert!(
        target.enemy && target.visible && target.in_fov,
        "selected target must be eligible"
    );
    assert!(target.distance_px <= preset.aim.fov_px);

    // The selected target is the closest eligible one.
    let closest = tick
        .targets
        .iter()
        .filter(|candidate| candidate.enemy && candidate.visible && candidate.in_fov)
        .min_by(|left, right| {
            left.distance_px
                .partial_cmp(&right.distance_px)
                .expect("finite distances")
        })
        .expect("eligible target exists");
    assert_eq!(closest.index, target.index);

    // First tick: no velocity yet, so move = clamp(target * (1 - smoothing), ±max_step).
    assert!(
        tick.move_dx.abs() <= preset.aim.max_step,
        "move_dx {} exceeds max_step",
        tick.move_dx
    );
    assert!(
        tick.move_dy.abs() <= preset.aim.max_step,
        "move_dy {} exceeds max_step",
        tick.move_dy
    );
    assert!(
        target.distance_px > preset.aim.deadzone_px,
        "the selected target is outside the 3 px dead zone"
    );
    assert!(tick.move_dx != 0.0 || tick.move_dy != 0.0);
    // The move points towards the target (same sign on each non-trivial axis).
    if target.x.abs() > 1.0 {
        assert!(
            tick.move_dx * target.x > 0.0,
            "move_dx {} should point towards x {}",
            tick.move_dx,
            target.x
        );
    }
    if target.y.abs() > 1.0 {
        assert!(
            tick.move_dy * target.y > 0.0,
            "move_dy {} should point towards y {}",
            tick.move_dy,
            target.y
        );
    }
    // Without prediction the move never overshoots the target.
    assert!(tick.move_dx.abs() <= target.x.abs() + 1e-4);
    assert!(tick.move_dy.abs() <= target.y.abs() + 1e-4);
}

#[test]
fn successive_ticks_predict_with_capped_velocity_and_never_exceed_max_step() {
    let mut process = VirtualProcess::new();
    let preset = sandbox_preset();
    let bindings = bindings(&process);
    let mut runtime = AimRuntime::new(preset.clone(), SANDBOX_SCREEN);

    let mut last_time = process.time_ms();
    let mut previous = runtime
        .tick(&process, &bindings, last_time).expect("tick")
        .target
        .expect("target");
    for _ in 0..120 {
        process.step(16.0);
        last_time = process.time_ms();
        let tick = runtime.tick(&process, &bindings, last_time).expect("tick");
        assert_eq!(tick.read_errors, 0);
        let target = tick.target.expect("target");
        assert!(
            tick.move_dx.abs() <= preset.aim.max_step + 1e-4,
            "move_dx {}",
            tick.move_dx
        );
        assert!(
            tick.move_dy.abs() <= preset.aim.max_step + 1e-4,
            "move_dy {}",
            tick.move_dy
        );
        assert!(tick.move_dx.is_finite() && tick.move_dy.is_finite());
        assert!(target.enemy && target.visible && target.in_fov);
        previous = target;
    }
    assert!(previous.distance_px <= preset.aim.fov_px);

    // A backwards clock (dt <= 0) must not produce a velocity spike.
    let tick = runtime
        .tick(&process, &bindings, last_time - 500.0)
        .expect("tick");
    assert!(tick.move_dx.abs() <= preset.aim.max_step + 1e-4);
    assert!(tick.move_dy.abs() <= preset.aim.max_step + 1e-4);

    // A huge time jump is clamped (dt <= 250 ms) and stays inside max_step.
    process.step(1000.0);
    let tick = runtime
        .tick(&process, &bindings, last_time + 10_000.0)
        .expect("tick");
    assert!(tick.move_dx.abs() <= preset.aim.max_step + 1e-4);
    assert!(tick.move_dy.abs() <= preset.aim.max_step + 1e-4);
}

#[test]
fn huge_deadzone_and_max_smoothing() {
    let process = VirtualProcess::new();
    let bindings = bindings(&process);

    // Dead zone larger than the screen: the target is still selected but the
    // move is exactly zero.
    let mut preset = sandbox_preset();
    preset.aim.deadzone_px = 5000.0;
    let mut runtime = AimRuntime::new(preset, SANDBOX_SCREEN);
    let tick = runtime.tick(&process, &bindings, process.time_ms()).expect("tick");
    assert!(
        tick.target.is_some(),
        "the target is still selected inside the dead zone"
    );
    assert!(tick.target_index.is_some());
    assert_eq!(tick.move_dx, 0.0);
    assert_eq!(tick.move_dy, 0.0);
    // Tracking still happens inside the dead zone: the next tick keeps the target.
    let tick = runtime
        .tick(&process, &bindings, process.time_ms() + 16.0)
        .expect("tick");
    assert_eq!(tick.move_dx, 0.0);
    assert_eq!(tick.move_dy, 0.0);

    // Smoothing 0.98: gain is 0.02, so the move is small and within max_step.
    let mut preset = sandbox_preset();
    preset.aim.smoothing = 0.98;
    let mut runtime = AimRuntime::new(preset.clone(), SANDBOX_SCREEN);
    let tick = runtime.tick(&process, &bindings, process.time_ms()).expect("tick");
    let target = tick.target.clone().expect("target");
    assert!(tick.move_dx.abs() <= preset.aim.max_step);
    assert!(tick.move_dy.abs() <= preset.aim.max_step);
    assert!(
        tick.move_dx.abs() <= target.x.abs() * 0.02 + 1e-4,
        "gain 0.02 on the first tick"
    );
    assert!(tick.move_dy.abs() <= target.y.abs() * 0.02 + 1e-4);

    // An out-of-range smoothing value is clamped, not trusted.
    preset.aim.smoothing = 5.0;
    preset.aim.max_step = 7.5;
    let mut runtime = AimRuntime::new(preset.clone(), SANDBOX_SCREEN);
    let tick = runtime.tick(&process, &bindings, process.time_ms()).expect("tick");
    assert!(tick.move_dx.abs() <= 7.5 + 1e-4);
    assert!(tick.move_dy.abs() <= 7.5 + 1e-4);
    assert!(tick.move_dx.abs() > 0.0 || tick.move_dy.abs() > 0.0);

    // Non-finite tuning values fall back safely instead of producing NaN moves.
    preset.aim.smoothing = f32::NAN;
    preset.aim.max_step = f32::NAN;
    preset.aim.predict_ms = f32::NAN;
    let mut runtime = AimRuntime::new(preset, SANDBOX_SCREEN);
    let tick = runtime.tick(&process, &bindings, f64::NAN).expect("tick");
    assert!(tick.move_dx.is_finite() && tick.move_dy.is_finite());
    assert!(tick.move_dx.abs() <= 0.0 && tick.move_dy.abs() <= 0.0);
}

#[test]
fn no_eligible_target_yields_zero_move_and_clears_tracking() {
    let process = VirtualProcess::new();
    let bindings = bindings(&process);
    let mut preset = sandbox_preset();
    preset.aim.fov_px = -1.0; // nothing can be inside a negative radius
    let mut runtime = AimRuntime::new(preset, SANDBOX_SCREEN);
    let tick = runtime.tick(&process, &bindings, process.time_ms()).expect("tick");
    assert_eq!(tick.read_errors, 0);
    assert_eq!(tick.targets.len(), 24);
    assert!(tick.targets.iter().all(|target| !target.in_fov));
    assert_eq!(tick.target_index, None);
    assert!(tick.target.is_none());
    assert_eq!(tick.move_dx, 0.0);
    assert_eq!(tick.move_dy, 0.0);

    // Switching to a preset with a usable FOV selects a target again.
    let mut runtime = AimRuntime::new(sandbox_preset(), SANDBOX_SCREEN);
    assert!(runtime
        .tick(&process, &bindings, process.time_ms()).expect("tick")
        .target
        .is_some());
    runtime.set_preset(sandbox_preset());
    runtime.reset();
    assert!(runtime
        .tick(&process, &bindings, process.time_ms()).expect("tick")
        .target
        .is_some());
    assert_eq!(runtime.screen(), SANDBOX_SCREEN);
    assert_eq!(runtime.preset().id, "preset_sandbox_default");
}

#[test]
fn targets_move_between_ticks_after_step() {
    let mut process = VirtualProcess::new();
    let bindings = bindings(&process);
    let mut runtime = AimRuntime::new(sandbox_preset(), SANDBOX_SCREEN);
    let first = runtime.tick(&process, &bindings, process.time_ms()).expect("tick");
    process.step(500.0);
    let second = runtime.tick(&process, &bindings, process.time_ms()).expect("tick");
    let mut moved = 0usize;
    for (before, after) in first.targets.iter().zip(second.targets.iter()) {
        assert_eq!(before.index, after.index);
        if (before.x - after.x).abs() > 0.01 || (before.y - after.y).abs() > 0.01 {
            moved += 1;
        }
    }
    assert!(
        moved >= 20,
        "expected the targets to move after step(500), moved {moved}"
    );
}

// ---------------------------------------------------------------------------
// bind_preset / inspect_preset error paths
// ---------------------------------------------------------------------------

#[test]
fn bind_preset_requires_all_three_roles() {
    let process = VirtualProcess::new();
    let module = process.module_bytes().to_vec();
    for (role, role_name) in [
        (ChainRole::EntityList, "entityList"),
        (ChainRole::LocalPlayer, "localPlayer"),
        (ChainRole::ViewMatrix, "viewMatrix"),
    ] {
        let mut preset = sandbox_preset();
        preset.chains.retain(|chain| chain.role != role);
        let error =
            bind_preset(&process, SANDBOX_MODULE_BASE, &module, &preset).expect_err("missing role");
        assert_eq!(error.code, ErrorCode::InvalidRequest);
        assert!(
            error
                .message
                .contains(&format!("no chain with role '{role_name}'")),
            "message: {}",
            error.message
        );
        assert_eq!(error.context, None);
    }
}

#[test]
fn bind_preset_rejects_unknown_signature_and_broken_chain() {
    let process = VirtualProcess::new();
    let module = process.module_bytes().to_vec();

    // Chain pointing at a signature that is not in the preset.
    let mut preset = sandbox_preset();
    preset.chains[0].signature_id = "sig_missing".to_string();
    let error = bind_preset(&process, SANDBOX_MODULE_BASE, &module, &preset)
        .expect_err("unknown signature");
    assert_eq!(error.code, ErrorCode::InvalidRequest);
    assert!(
        error.message.contains("chain 'Entity list'"),
        "message: {}",
        error.message
    );
    assert!(
        error.message.contains("'sig_missing'"),
        "message: {}",
        error.message
    );

    // Chain whose base leaves user space → ChainInvalidBase naming the chain.
    let mut preset = sandbox_preset();
    preset.chains[0].base_offset = i64::MAX;
    let error = bind_preset(&process, SANDBOX_MODULE_BASE, &module, &preset).expect_err("bad base");
    assert_eq!(error.code, ErrorCode::ChainInvalidBase);
    assert!(
        error.message.contains("chain 'Entity list'"),
        "message: {}",
        error.message
    );

    // Chain step that points at unreadable memory → ChainInvalidPointer with the step number.
    let mut preset = sandbox_preset();
    preset.chains[0].steps = vec![
        aim_engine::ChainStep {
            offset: 0x1000_0000,
            deref: true,
        },
        aim_engine::ChainStep {
            offset: 0,
            deref: true,
        },
    ];
    let error =
        bind_preset(&process, SANDBOX_MODULE_BASE, &module, &preset).expect_err("bad pointer step");
    assert_eq!(error.code, ErrorCode::ChainInvalidPointer);
    assert!(
        error.message.contains("chain 'Entity list' step 2"),
        "message: {}",
        error.message
    );
    assert!(
        error.message.contains("is not readable"),
        "message: {}",
        error.message
    );

    // A Custom-role chain is ignored by bind_preset.
    let mut preset = sandbox_preset();
    preset.chains.push(aim_engine::PointerChain {
        id: "chain_custom".to_string(),
        role: ChainRole::Custom,
        label: "Custom".to_string(),
        signature_id: "sig_does_not_exist".to_string(),
        base_offset: 0,
        steps: Vec::new(),
        count_offset: None,
        max_slots: None,
    });
    let bindings = bind_preset(&process, SANDBOX_MODULE_BASE, &module, &preset)
        .expect("custom chains are ignored by bind");
    assert_eq!(bindings.entity_list, SANDBOX_ENTITY_LIST);
}

#[test]
fn inspect_preset_reports_missing_signature_dependency_without_failing() {
    let process = VirtualProcess::new();
    let mut preset = sandbox_preset();
    preset.chains[0].signature_id = "sig_missing".to_string();
    let module = process.module_bytes().to_vec();
    let inspection = inspect_preset(&process, SANDBOX_MODULE_BASE, &module, &preset);
    assert!(!inspection.ok);
    assert!(inspection.signatures.iter().all(|resolution| resolution.ok));
    assert!(!inspection.chains[0].ok);
    let error = inspection.chains[0]
        .error
        .clone()
        .expect("chain error recorded");
    assert_eq!(error.code, ErrorCode::SignatureNotFound);
    assert!(
        error.message.contains("chain 'Entity list'"),
        "message: {}",
        error.message
    );
    assert!(
        error.message.contains("sig_missing"),
        "message: {}",
        error.message
    );
    assert!(inspection.chains[1].ok && inspection.chains[2].ok);
    assert_eq!(
        inspection.first_fault.as_deref(),
        Some(error.message.as_str())
    );
}

#[test]
fn preset_driven_behaviour_follows_preset_tuning() {
    let mut process = VirtualProcess::new();
    process.step(100.0);
    let preset = sandbox_preset();
    let bindings = bindings(&process);

    // Narrow FOV: fewer eligible targets than the default 240 px.
    let default_targets = read_targets(
        &process,
        &bindings,
        &preset.layout,
        &preset.bones,
        &preset.aim.bone,
        SANDBOX_SCREEN,
        preset.aim.fov_px,
    )
    .expect("reads")
    .targets;
    let narrow_targets = read_targets(
        &process,
        &bindings,
        &preset.layout,
        &preset.bones,
        &preset.aim.bone,
        SANDBOX_SCREEN,
        100.0,
    )
    .expect("reads")
    .targets;
    let count_eligible = |targets: &[aim_engine::ScreenTarget]| {
        targets
            .iter()
            .filter(|target| target.enemy && target.visible && target.in_fov)
            .count()
    };
    assert!(count_eligible(&narrow_targets) <= count_eligible(&default_targets));
    for (wide, narrow) in default_targets.iter().zip(narrow_targets.iter()) {
        assert_eq!(narrow.in_fov, narrow.distance_px <= 100.0);
        assert_eq!(wide.in_fov, wide.distance_px <= 240.0);
    }

    // The preset's aim bone ("head") is the one read by AimRuntime.
    let mut runtime = AimRuntime::new(preset.clone(), SANDBOX_SCREEN);
    let tick = runtime.tick(&process, &bindings, process.time_ms()).expect("tick");
    let target = tick.target.expect("target");
    let head_targets = read_targets(
        &process,
        &bindings,
        &preset.layout,
        &preset.bones,
        "head",
        SANDBOX_SCREEN,
        preset.aim.fov_px,
    )
    .expect("reads")
    .targets;
    let same = head_targets
        .iter()
        .find(|candidate| candidate.index == target.index)
        .expect("entity present");
    assert!((same.x - target.x).abs() < 1e-6 && (same.y - target.y).abs() < 1e-6);

    // A preset with a broken aim bone string falls back to the head bone too.
    let mut fallback_preset: Preset = sandbox_preset();
    fallback_preset.aim.bone = "unknown".to_string();
    let mut runtime = AimRuntime::new(fallback_preset, SANDBOX_SCREEN);
    let fallback_tick = runtime.tick(&process, &bindings, process.time_ms()).expect("tick");
    assert_eq!(fallback_tick.target_index, tick.target_index);
    let fallback_target = fallback_tick.target.expect("target");
    assert!(
        (fallback_target.x - target.x).abs() < 1e-6 && (fallback_target.y - target.y).abs() < 1e-6
    );
}
