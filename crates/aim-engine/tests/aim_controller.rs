//! Stage-order tests for `AimController`: dead zone → FOV → pick → smooth →
//! clamp. Sending is verified at the engine worker level; here the decision
//! output is checked directly.

use aim_engine::{clamp_tick_delta, AimController, AimDecision, ScreenTarget};
use aim_engine::types::AimConfig;

fn aim(smoothing: f32, deadzone: f32, fov: f32, max_step: f32, predict_ms: f32) -> AimConfig {
    AimConfig {
        smoothing,
        deadzone_px: deadzone,
        fov_px: fov,
        max_step,
        predict_ms,
        bone: "head".into(),
        fov_y_deg: None,
    }
}

fn target(index: u32, x: f32, y: f32, enemy: bool, visible: bool) -> ScreenTarget {
    let distance = x.hypot(y);
    ScreenTarget {
        index,
        x,
        y,
        depth: 100.0,
        health: if visible { 100 } else { 0 },
        team: if enemy { 1 } else { 2 },
        enemy,
        visible,
        in_fov: distance <= 240.0,
        distance_px: distance,
        id: index as u64,
        world_pos: [x, y, 0.0],
        bbox: None,
    }
}

#[test]
fn fov_filter_runs_before_pick() {
    let mut controller = AimController::new(&aim(0.0, 0.0, 100.0, 1_000.0, 0.0));
    let targets = vec![
        target(0, 200.0, 0.0, true, true), // outside the 100 px FOV
        target(1, 50.0, 0.0, true, true),  // nearest inside
        target(2, -80.0, 0.0, true, true),
    ];
    let decision = controller.decide(&targets, 0.0);
    assert_eq!(decision.target, Some(1), "outside-FOV target must be ignored");
    assert!(decision.move_dx > 0.0);

    // Nothing inside the FOV: no pick, no movement.
    let empty = vec![target(0, 200.0, 0.0, true, true)];
    let decision = controller.decide(&empty, 16.0);
    assert_eq!(decision, AimDecision::default());
}

#[test]
fn pick_requires_enemy_and_visible_and_prefers_nearest() {
    let mut controller = AimController::new(&aim(0.0, 0.0, 240.0, 1_000.0, 0.0));
    let targets = vec![
        target(0, 10.0, 0.0, false, true),  // ally
        target(1, 12.0, 0.0, true, false),  // enemy but not visible
        target(2, 60.0, 0.0, true, true),
        target(3, -40.0, 0.0, true, true),  // nearest eligible
        target(4, 80.0, 0.0, true, true),
    ];
    let decision = controller.decide(&targets, 0.0);
    assert_eq!(decision.target, Some(3));
    assert!(decision.move_dx < 0.0, "move must point at the picked target");
    assert_eq!(decision.move_dy, 0.0);
    // Ties keep the lowest index.
    let tie = vec![
        target(0, 30.0, 0.0, true, true),
        target(1, -30.0, 0.0, true, true),
    ];
    let decision = controller.decide(&tie, 16.0);
    assert_eq!(decision.target, Some(0));
}

#[test]
fn dead_zone_is_gated_before_smooth_and_keeps_the_pick() {
    let mut controller = AimController::new(&aim(0.0, 5.0, 240.0, 1_000.0, 0.0));
    let inside = vec![target(7, 3.0, 2.0, true, true)]; // distance 3.6 <= 5
    let first = controller.decide(&inside, 0.0);
    assert_eq!(first.target, Some(0), "selection is kept inside the dead zone");
    assert_eq!(first.move_dx, 0.0);
    assert_eq!(first.move_dy, 0.0);
    // Tracking still happens: a second tick also returns zero.
    let second = controller.decide(&inside, 16.0);
    assert_eq!(second.target, Some(0));
    assert_eq!(second.move_dx, 0.0);
    assert_eq!(second.move_dy, 0.0);

    // At the exact edge the dead zone wins (<=), one pixel further it moves.
    let edge = vec![target(7, 5.0, 0.0, true, true)];
    assert_eq!(controller.decide(&edge, 32.0).move_dx, 0.0);
    let outside = vec![target(7, 6.0, 0.0, true, true)];
    assert_eq!(controller.decide(&outside, 48.0).move_dx, 6.0);
}

#[test]
fn smooth_applies_gain_then_clamp_caps_each_axis() {
    let mut controller = AimController::new(&aim(0.5, 0.0, 240.0, 10.0, 0.0));
    let far = vec![target(1, 40.0, -30.0, true, true)];
    let decision = controller.decide(&far, 0.0);
    // gain = 1 - 0.5 = 0.5 → (20, -15), clamped to ±10 per axis.
    assert_eq!((decision.move_dx, decision.move_dy), (10.0, -10.0));

    // Smoothing is clamped to 0.98 → gain floor 0.02; non-finite → 0.
    let mut slow = AimController::new(&aim(0.98, 0.0, 240.0, 1_000.0, 0.0));
    let decision = slow.decide(&[target(1, 100.0, 0.0, true, true)], 0.0);
    assert!((decision.move_dx - 2.0).abs() < 1e-4);
    let mut weird = AimController::new(&aim(5.0, 0.0, 240.0, 7.5, 0.0));
    let decision = weird.decide(&[target(1, 100.0, 100.0, true, true)], 0.0);
    // smoothing 5.0 clamps to 0.98 (gain 0.02), max_step 7.5 clamps.
    assert_eq!((decision.move_dx, decision.move_dy), (2.0, 2.0));
    let broken = AimConfig {
        smoothing: f32::NAN,
        deadzone_px: f32::NAN,
        fov_px: f32::NAN,
        max_step: f32::NAN,
        predict_ms: f32::NAN,
        bone: "head".into(),
        fov_y_deg: None,
    };
    let mut nan = AimController::new(&broken);
    let decision = nan.decide(&[target(1, 100.0, 100.0, true, true)], f64::NAN);
    assert_eq!((decision.move_dx, decision.move_dy), (0.0, 0.0));
    assert_eq!(decision.target, None, "non-finite FOV disables selection");
}

#[test]
fn prediction_uses_previous_tick_and_caps_velocity() {
    let mut controller = AimController::new(&aim(0.0, 0.0, 240.0, 1_000.0, 50.0));
    let first = vec![target(3, 20.0, 0.0, true, true)];
    let dst = controller.decide(&first, 0.0);
    assert_eq!((dst.move_dx, dst.move_dy), (20.0, 0.0), "no velocity on the first tick");
    // Target moved +10 px in 16 ms → 625 px/s; predict 50 ms → +31.25 px lead.
    let second = vec![target(3, 30.0, 0.0, true, true)];
    let dst = controller.decide(&second, 16.0);
    assert!((dst.move_dx - (30.0 + 625.0 * 0.05)).abs() < 1e-2, "got {}", dst.move_dx);

    // A different target index restarts velocity tracking.
    let other = vec![target(4, 30.0, 0.0, true, true)];
    let dst = controller.decide(&other, 32.0);
    assert_eq!((dst.target, dst.move_dx), (Some(0), 30.0));

    // Huge jumps: dt is clamped to 250 ms and speed to 4000 px/s.
    // 1400 px in 0.25 s would be 5600 px/s → capped to 4000 px/s, 100 ms
    // look-ahead → 1400 + 400 = 1800 px.
    let mut capped = AimController::new(&aim(0.0, 0.0, 4000.0, 5000.0, 100.0));
    capped.decide(&[target(1, 0.0, 0.0, true, true)], 0.0);
    let far = vec![target(1, 1400.0, 0.0, true, true)];
    let dst = capped.decide(&far, 10_000.0);
    assert_eq!(dst.move_dx, 1400.0 + 400.0);
}

#[test]
fn worker_clamp_tick_delta_is_the_last_gate() {
    assert_eq!(clamp_tick_delta(50.0, -80.0, 10.0), (10.0, -10.0));
    assert_eq!(clamp_tick_delta(-3.0, 2.0, 10.0), (-3.0, 2.0));
    assert_eq!(clamp_tick_delta(f32::NAN, 2.0, 10.0), (0.0, 0.0));
    assert_eq!(clamp_tick_delta(2.0, 2.0, f32::INFINITY), (0.0, 0.0));
    assert_eq!(clamp_tick_delta(2.0, 2.0, 0.0), (0.0, 0.0));
}
