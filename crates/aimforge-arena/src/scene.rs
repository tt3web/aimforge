//! World model: target layout, 16-bone skeleton, camera look and the 60°
//! view-only projection shared by the memory contract and the GDI renderer.

use crate::memory as mem;

/// Vertical field of view, in degrees. Matches the engine's `aim.fovYDeg`.
pub const FOV_Y_DEG: f32 = 60.0;
/// Pitch limit in radians.
pub const PITCH_LIMIT: f32 = 1.2;
/// Mouse sensitivity in radians per pixel of cursor travel.
pub const SENSITIVITY: f32 = 0.0022;
/// Near limit for drawing (projection rejects depth <= 0.001 like the engine;
/// parts closer than this are simply not drawn).
pub const NEAR_DRAW: f32 = 8.0;
/// Ground plane height (feet level of the lowest target).
pub const GROUND_Y: f32 = -125.0;
/// Widest half-extent of a target's silhouette, in world units.
pub const BODY_HALF_WIDTH: f32 = 44.0;
/// Top of the head above the origin, in world units.
pub const HEAD_TOP_Y: f32 = 62.0;

/// `tan(FOV_Y / 2)` = tan(30°).
pub fn half_fov_tan() -> f32 {
    (FOV_Y_DEG * 0.5).to_radians().tan()
}

/// Focal length in screen pixels: `(H / 2) / tan(30°)`.
pub fn focal_px(height: f32) -> f32 {
    (height * 0.5) / half_fov_tan()
}

/// Projects a world point with the agreed view-only camera math:
/// `cx = r0·p`, `cy = r1·p`, `depth = r3·p` (rows 0, 1, 3 of the view matrix),
/// `focal = (H/2)/tan(30°)`, `sx = W/2 + (cx/depth)·focal`,
/// `sy = H/2 − (cy/depth)·focal`. `None` behind the camera or non-finite.
pub fn project(
    view: &[f32; 16],
    point: [f32; 3],
    width: f32,
    height: f32,
) -> Option<(f32, f32, f32)> {
    let (x, y, z) = (point[0], point[1], point[2]);
    let cx = view[0] * x + view[1] * y + view[2] * z + view[3];
    let cy = view[4] * x + view[5] * y + view[6] * z + view[7];
    let depth = view[12] * x + view[13] * y + view[14] * z + view[15];
    if !cx.is_finite() || !cy.is_finite() || !depth.is_finite() || depth <= 0.001 {
        return None;
    }
    let focal = focal_px(height);
    let sx = width * 0.5 + (cx / depth) * focal;
    let sy = height * 0.5 - (cy / depth) * focal;
    if !sx.is_finite() || !sy.is_finite() {
        return None;
    }
    Some((sx, sy, depth))
}

/// Applies one frame of relative mouse movement to the camera. The engine
/// aims by sending `SendInput` deltas equal to the target's screen offset
/// (`move_dx = +target.x`, `move_dy = +target.y`, y down), so both axes are
/// negative feedback loops:
///
/// * mouse right (`dx > 0`) raises yaw: `cx = x cos y − z sin y` falls, so a
///   target right of centre moves toward the centre;
/// * mouse down (`dy > 0`) lowers pitch: with this view matrix pitch > 0 looks
///   up, so looking down moves the world up and a target below centre comes
///   up to the centre.
pub fn apply_mouse_delta(yaw: &mut f32, pitch: &mut f32, dx_px: f32, dy_px: f32) {
    if dx_px.is_finite() {
        *yaw += dx_px * SENSITIVITY;
    }
    if dy_px.is_finite() {
        *pitch -= dy_px * SENSITIVITY;
    }
    if !yaw.is_finite() {
        *yaw = 0.0;
    }
    if !pitch.is_finite() {
        *pitch = 0.0;
    }
    *pitch = pitch.clamp(-PITCH_LIMIT, PITCH_LIMIT);
}

/// One target. `x`, `y`, `z` are the origin of the target's bone space:
/// head bone at `y + 40`, feet bone at `y - 95`. Targets 0..8 are in front of
/// the start camera (inside the 60° frustum with margin); targets 8 and 9
/// stand behind it and are neither drawn nor projected until the camera turns.
#[derive(Clone, Copy, Debug)]
pub struct EnemyDef {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub amp: f32,
    pub period_s: f32,
    pub phase: f32,
}

impl EnemyDef {
    pub fn x_at(&self, t: f32) -> f32 {
        self.x + self.amp * (std::f32::consts::TAU * t / self.period_s + self.phase).sin()
    }

    pub fn origin_at(&self, t: f32) -> [f32; 3] {
        [self.x_at(t), self.y, self.z]
    }
}

/// 8 targets in front of the camera (z 560..1380, |x| <= 360 at all times,
/// origin y -30..25) followed by 2 targets behind it (z < 0).
pub const ENEMIES: [EnemyDef; mem::ENTITY_COUNT] = [
    EnemyDef { x: -300.0, y: -10.0, z: 620.0, amp: 35.0, period_s: 4.2, phase: 0.0 },
    EnemyDef { x: -165.0, y: 15.0, z: 800.0, amp: 45.0, period_s: 5.0, phase: 1.1 },
    EnemyDef { x: -30.0, y: -25.0, z: 560.0, amp: 30.0, period_s: 3.6, phase: 2.3 },
    EnemyDef { x: 90.0, y: 20.0, z: 920.0, amp: 50.0, period_s: 5.6, phase: 0.7 },
    EnemyDef { x: 225.0, y: -15.0, z: 700.0, amp: 40.0, period_s: 4.6, phase: 3.0 },
    EnemyDef { x: 300.0, y: 5.0, z: 1250.0, amp: 55.0, period_s: 6.0, phase: 4.2 },
    EnemyDef { x: -250.0, y: 25.0, z: 1380.0, amp: 50.0, period_s: 5.2, phase: 5.0 },
    EnemyDef { x: 15.0, y: -30.0, z: 1080.0, amp: 45.0, period_s: 4.0, phase: 1.9 },
    EnemyDef { x: 170.0, y: 0.0, z: -680.0, amp: 40.0, period_s: 4.5, phase: 0.4 },
    EnemyDef { x: -130.0, y: 10.0, z: -1050.0, amp: 50.0, period_s: 5.5, phase: 2.6 },
];

/// Number of targets placed in front of the start camera (the rest are behind).
#[cfg(test)]
pub const FRONT_TARGETS: usize = 8;

/// Bone translations relative to the target origin, index = bone index.
/// Bone 6 is the head (origin Y + 40) and bone 15 the feet (origin Y - 95).
pub const BONE_OFFSETS: [[f32; 3]; mem::BONE_COUNT] = [
    [0.0, -5.0, 0.0],     // 0  pelvis
    [0.0, 5.0, 0.0],      // 1  spine
    [0.0, 18.0, 0.0],     // 2  chest
    [0.0, 31.0, 0.0],     // 3  neck
    [-26.0, 27.0, 0.0],   // 4  left shoulder
    [26.0, 27.0, 0.0],    // 5  right shoulder
    [0.0, 40.0, 0.0],     // 6  head
    [-31.0, 8.0, 0.0],    // 7  left elbow
    [31.0, 8.0, 0.0],     // 8  right elbow
    [-36.0, -12.0, 0.0],  // 9  left hand
    [36.0, -12.0, 0.0],   // 10 right hand
    [-12.0, -8.0, 0.0],   // 11 left hip
    [12.0, -8.0, 0.0],    // 12 right hip
    [-12.0, -52.0, 0.0],  // 13 left knee
    [12.0, -52.0, 0.0],   // 14 right knee
    [0.0, -95.0, 0.0],    // 15 feet
];

/// True when the target is in front of the camera, within the drawable
/// near limit and its silhouette intersects the viewport. The two targets
/// behind the camera fail the depth test, which is the frustum check.
pub fn entity_drawable(view: &[f32; 16], origin: [f32; 3], width: f32, height: f32) -> bool {
    let extreme = [
        (0.0, mem::FEET_OFFSET_Y),
        (0.0, mem::HEAD_OFFSET_Y),
        (0.0, HEAD_TOP_Y),
        (-BODY_HALF_WIDTH, -12.0),
        (BODY_HALF_WIDTH, -12.0),
    ];
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for (dx, dy) in extreme {
        let point = [origin[0] + dx, origin[1] + dy, origin[2]];
        match project(view, point, width, height) {
            Some((sx, sy, depth)) if depth > NEAR_DRAW => {
                if sx.abs() > 20_000.0 || sy.abs() > 20_000.0 {
                    return false;
                }
                min_x = min_x.min(sx);
                max_x = max_x.max(sx);
                min_y = min_y.min(sy);
                max_y = max_y.max(sy);
            }
            _ => return false,
        }
    }
    max_x >= 0.0 && min_x <= width && max_y >= 0.0 && min_y <= height
}

/// Camera + targets snapshot. [`World::advance`] is pure (no shared state);
/// [`World::write_memory`] publishes it into the cells `aimforge-core` reads.
pub struct World {
    pub elapsed: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub view: [f32; 16],
    pub positions: [[f32; 3]; mem::ENTITY_COUNT],
    /// Targets currently drawn (in front, inside the viewport).
    pub visible: usize,
}

impl World {
    pub fn new() -> Self {
        Self {
            elapsed: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            view: mem::build_view(0.0, 0.0),
            positions: [[0.0; 3]; mem::ENTITY_COUNT],
            visible: 0,
        }
    }

    /// Advances the scene to time `t` (seconds) with camera `(yaw, pitch)`.
    pub fn advance(&mut self, t: f32, yaw: f32, pitch: f32, width: u32, height: u32) {
        self.elapsed = t;
        self.yaw = yaw;
        self.pitch = pitch;
        self.view = mem::build_view(yaw, pitch);
        let mut visible = 0;
        for (index, def) in ENEMIES.iter().enumerate() {
            let origin = def.origin_at(t);
            self.positions[index] = origin;
            if entity_drawable(&self.view, origin, width as f32, height as f32) {
                visible += 1;
            }
        }
        self.visible = visible;
    }

    /// Publishes the view matrix, bones and entity list for this frame.
    pub fn write_memory(&self) {
        mem::with_view(|view| *view = self.view);
        mem::with_bones(|bones| {
            for (entity, origin) in self.positions.iter().enumerate() {
                for (bone, offset) in BONE_OFFSETS.iter().enumerate() {
                    mem::write_bone(
                        bones,
                        entity,
                        bone,
                        origin[0] + offset[0],
                        origin[1] + offset[1],
                        origin[2] + offset[2],
                    );
                }
            }
        });
        mem::with_entity_buffer(|list| {
            for entity in 0..mem::ENTITY_COUNT {
                let base = entity * mem::ENTITY_STRIDE;
                mem::write_i32(list, base + mem::ENTITY_OFF_HEALTH, mem::ENTITY_HEALTH);
                mem::write_i32(list, base + mem::ENTITY_OFF_TEAM, mem::ENTITY_TEAM);
                list[base + mem::ENTITY_OFF_SPOTTED] = mem::ENTITY_SPOTTED;
                mem::write_u64(list, base + mem::ENTITY_OFF_BONES, mem::bone_matrix_address(entity));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focal_uses_vertical_fov_60() {
        let focal = focal_px(1080.0);
        let expected = 540.0 / (30.0f32.to_radians()).tan();
        assert!((focal - expected).abs() < 1e-3, "{focal} vs {expected}");
        assert!((focal - 935.307_43).abs() < 1e-2);
    }

    #[test]
    fn projection_matches_the_engine_camera_math() {
        let view = mem::build_view(0.0, 0.0);
        let (sx, sy, depth) = project(&view, [100.0, 50.0, 500.0], 1920.0, 1080.0).expect("front");
        let focal = focal_px(1080.0);
        assert!((sx - (960.0 + 0.2 * focal)).abs() < 1e-2);
        assert!((sy - (540.0 - 0.1 * focal)).abs() < 1e-2);
        assert_eq!(depth, 500.0);
        // Behind the camera: rejected, like aim-engine's project_point.
        assert!(project(&view, [0.0, 0.0, 0.0], 1920.0, 1080.0).is_none());
        assert!(project(&view, [0.0, 0.0, -10.0], 1920.0, 1080.0).is_none());
        // Turning right (yaw > 0) moves a target on +Z to the left of centre.
        let turned = mem::build_view(0.3, 0.0);
        let (sx, sy, _) = project(&turned, [0.0, 0.0, 500.0], 1920.0, 1080.0).expect("turned");
        assert!(sx < 960.0, "turning right moves +Z left: {sx}");
        assert!((sy - 540.0).abs() < 1e-2);
        // Yaw 90°: the camera looks down +X, so a point on +X is centred and
        // a point still on +Z is exactly to the side (rejected: depth 0).
        let side = mem::build_view(std::f32::consts::FRAC_PI_2, 0.0);
        let (sx, sy, depth) = project(&side, [500.0, 0.0, 0.0], 1920.0, 1080.0).expect("ahead on +X");
        assert!((depth - 500.0).abs() < 1e-3);
        assert!((sx - 960.0).abs() < 1e-2 && (sy - 540.0).abs() < 1e-2);
        assert!(project(&side, [0.0, 0.0, 500.0], 1920.0, 1080.0).is_none());
    }

    #[test]
    fn bones_6_and_15_are_head_and_feet() {
        assert_eq!(BONE_OFFSETS[mem::HEAD_BONE], [0.0, mem::HEAD_OFFSET_Y, 0.0]);
        assert_eq!(BONE_OFFSETS[mem::FEET_BONE], [0.0, mem::FEET_OFFSET_Y, 0.0]);
        assert_eq!(BONE_OFFSETS.len(), 16);
        for (index, offset) in BONE_OFFSETS.iter().enumerate() {
            assert!(offset[0].abs() <= 60.0, "bone {index} x");
            assert!(offset[1] <= 60.0 && offset[1] >= -95.0, "bone {index} y");
            assert_eq!(offset[2], 0.0);
        }
    }

    #[test]
    fn layout_respects_the_requested_ranges() {
        assert_eq!(ENEMIES.len(), 10);
        for (index, def) in ENEMIES.iter().enumerate() {
            assert!(def.amp >= 30.0 && def.amp <= 60.0, "enemy {index} amplitude");
            assert!(def.period_s >= 3.0 && def.period_s <= 6.0, "enemy {index} period");
            let front = index < FRONT_TARGETS;
            if front {
                assert!(def.z >= 500.0 && def.z <= 1400.0, "enemy {index} z {}", def.z);
                assert!(def.y >= -30.0 && def.y <= 30.0, "enemy {index} y {}", def.y);
                // Whole trajectory stays inside x -360..360.
                let reach = def.x.abs() + def.amp;
                assert!(reach <= 360.0, "enemy {index} reaches x {reach}");
            } else {
                assert!(def.z < 0.0, "behind enemy {index} must have negative z");
            }
        }
    }

    #[test]
    fn front_targets_stay_in_the_frustum_with_margin_at_all_times() {
        let limit_v = 0.85 * half_fov_tan();
        for (width, height) in [(1920u32, 1080u32), (1280, 720), (1024, 768)] {
            let limit_h = 0.85 * half_fov_tan() * (width as f32 / height as f32);
            let mut t = 0.0f32;
            while t <= 30.0 {
                let view = mem::build_view(0.0, 0.0);
                for (index, def) in ENEMIES.iter().take(FRONT_TARGETS).enumerate() {
                    let origin = def.origin_at(t);
                    for dy in [mem::HEAD_OFFSET_Y, mem::FEET_OFFSET_Y, HEAD_TOP_Y] {
                        let p = [origin[0], origin[1] + dy, origin[2]];
                        let cx = view[0] * p[0] + view[1] * p[1] + view[2] * p[2];
                        let cy = view[4] * p[0] + view[5] * p[1] + view[6] * p[2];
                        let depth = view[12] * p[0] + view[13] * p[1] + view[14] * p[2];
                        assert!(depth > 0.0, "enemy {index} t {t} behind camera");
                        assert!(
                            (cx / depth).abs() <= limit_h,
                            "enemy {index} t {t} x {:.3} > {limit_h:.3} at {width}x{height}",
                            cx / depth
                        );
                        assert!(
                            (cy / depth).abs() <= limit_v,
                            "enemy {index} t {t} y {:.3} > {limit_v:.3}",
                            cy / depth
                        );
                        let projected = project(&view, p, width as f32, height as f32);
                        assert!(projected.is_some());
                        let (sx, sy, _) = projected.unwrap();
                        assert!(sx > 0.0 && sx < width as f32, "enemy {index} on screen x {sx}");
                        assert!(sy > 0.0 && sy < height as f32, "enemy {index} on screen y {sy}");
                    }
                    assert!(entity_drawable(&view, origin, width as f32, height as f32));
                }
                t += 0.05;
            }
        }
    }

    #[test]
    fn two_targets_behind_the_camera_are_not_drawn_at_start() {
        let mut world = World::new();
        world.advance(0.0, 0.0, 0.0, 1920, 1080);
        assert_eq!(world.visible, 8, "8 of the 10 targets are in front at start");
        for index in 0..FRONT_TARGETS {
            assert!(
                entity_drawable(&world.view, world.positions[index], 1920.0, 1080.0),
                "front target {index} must be drawable"
            );
        }
        for index in FRONT_TARGETS..mem::ENTITY_COUNT {
            let origin = world.positions[index];
            assert!(origin[2] < 0.0, "behind target {index} has z {}", origin[2]);
            let head = [origin[0], origin[1] + mem::HEAD_OFFSET_Y, origin[2]];
            assert!(project(&world.view, head, 1920.0, 1080.0).is_none());
            assert!(!entity_drawable(&world.view, origin, 1920.0, 1080.0));
        }
        // Turning the camera 180° swaps the roles: the two behind are now in
        // view and every front target is behind the camera.
        world.advance(0.0, std::f32::consts::PI, 0.0, 1920, 1080);
        assert_eq!(world.visible, 2, "only the two behind targets face the turned camera");
    }

    #[test]
    fn mouse_look_is_negative_feedback_for_the_engine_aim_loop() {
        // The engine sends move_dx = +target.x and move_dy = +target.y (screen
        // pixels, y down) each tick. Simulate that loop at gain 0.5 with the
        // arena's mouse-look and check the target converges to the centre.
        let mut yaw = 0.0f32;
        let mut pitch = 0.0f32;
        let target = [210.0f32, 95.0, 820.0];
        let (width, height) = (1920.0f32, 1080.0f32);
        let mut last = (f32::INFINITY, f32::INFINITY);
        for step in 0..60 {
            let view = mem::build_view(yaw, pitch);
            let (sx, sy, _) = project(&view, target, width, height).expect("target stays in front");
            let dx = sx - width * 0.5;
            let dy = sy - height * 0.5;
            last = (dx, dy);
            if dx.abs() < 1.0 && dy.abs() < 1.0 {
                break;
            }
            assert!(step < 59, "aim loop did not converge: offset {dx:.2},{dy:.2}");
            apply_mouse_delta(&mut yaw, &mut pitch, dx * 0.5, dy * 0.5);
        }
        assert!(last.0.abs() < 1.0 && last.1.abs() < 1.0, "offset {last:?}");
        // Mouse right raises yaw; mouse down lowers pitch.
        let mut y = 0.0;
        let mut p = 0.0;
        apply_mouse_delta(&mut y, &mut p, 100.0, 50.0);
        assert!((y - 0.22).abs() < 1e-5);
        assert!((p + 0.11).abs() < 1e-5);
        // Pitch is clamped to ±1.2 rad.
        let mut y = 0.0;
        let mut p = 0.0;
        apply_mouse_delta(&mut y, &mut p, 0.0, -100_000.0);
        assert_eq!(p, PITCH_LIMIT);
        let mut y = 0.0;
        let mut p = 0.0;
        apply_mouse_delta(&mut y, &mut p, 0.0, 100_000.0);
        assert_eq!(p, -PITCH_LIMIT);
        // Non-finite deltas are ignored.
        let mut y = 0.1;
        let mut p = 0.2;
        apply_mouse_delta(&mut y, &mut p, f32::NAN, f32::INFINITY);
        assert_eq!((y, p), (0.1, 0.2));
    }

    #[test]
    fn writing_memory_publishes_the_scene() {
        let _guard = mem::TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut world = World::new();
        world.advance(1.25, 0.4, -0.2, 1920, 1080);
        world.write_memory();
        assert_eq!(mem::view_snapshot(), world.view);
        let list = {
            let mut copy = [0u8; mem::ENTITY_BUFFER_BYTES];
            mem::with_entity_buffer(|buffer| copy.copy_from_slice(buffer));
            copy
        };
        let bones = {
            let mut copy = vec![0u8; mem::BONE_BUFFER_BYTES];
            mem::with_bones(|buffer| copy.copy_from_slice(buffer));
            copy
        };
        for entity in 0..mem::ENTITY_COUNT {
            let base = entity * mem::ENTITY_STRIDE;
            assert_eq!(mem::read_i32(&list, base), 100);
            assert_eq!(mem::read_i32(&list, base + 4), 1);
            assert_eq!(list[base + 8], 1);
            let expected_ptr = mem::bone_buffer_address() + entity * mem::BONE_COUNT * mem::BONE_BYTES;
            assert_eq!(mem::read_u64(&list, base + 16), expected_ptr as u64);
            let origin = world.positions[entity];
            let bone_array = &bones[entity * mem::BONE_COUNT * mem::BONE_BYTES
                ..(entity + 1) * mem::BONE_COUNT * mem::BONE_BYTES];
            // Head bone (index 6): identity with the origin Y + 40 translation.
            let head = mem::HEAD_BONE * mem::BONE_BYTES;
            assert_eq!(mem::read_f32(bone_array, head + 0), 1.0);
            assert_eq!(mem::read_f32(bone_array, head + 20), 1.0);
            assert_eq!(mem::read_f32(bone_array, head + 40), 1.0);
            assert_eq!(mem::read_f32(bone_array, head + 12), origin[0]);
            assert_eq!(mem::read_f32(bone_array, head + 28), origin[1] + 40.0);
            assert_eq!(mem::read_f32(bone_array, head + 44), origin[2]);
            // Feet bone (index 15): origin Y - 95.
            let feet = mem::FEET_BONE * mem::BONE_BYTES;
            assert_eq!(mem::read_f32(bone_array, feet + 12), origin[0]);
            assert_eq!(mem::read_f32(bone_array, feet + 28), origin[1] - 95.0);
            assert_eq!(mem::read_f32(bone_array, feet + 44), origin[2]);
            // Every bone matrix is a rigid translation (identity rotation).
            for bone in 0..mem::BONE_COUNT {
                let at = bone * mem::BONE_BYTES;
                assert_eq!(mem::read_f32(bone_array, at + 0), 1.0);
                assert_eq!(mem::read_f32(bone_array, at + 4), 0.0);
                assert_eq!(mem::read_f32(bone_array, at + 8), 0.0);
                assert_eq!(mem::read_f32(bone_array, at + 16), 0.0);
                assert_eq!(mem::read_f32(bone_array, at + 20), 1.0);
                assert_eq!(mem::read_f32(bone_array, at + 24), 0.0);
                assert_eq!(mem::read_f32(bone_array, at + 32), 0.0);
                assert_eq!(mem::read_f32(bone_array, at + 36), 0.0);
                assert_eq!(mem::read_f32(bone_array, at + 40), 1.0);
            }
        }
        // Unused slots stay zero.
        let used = mem::ENTITY_COUNT * mem::ENTITY_STRIDE;
        assert!(list[used..].iter().all(|&b| b == 0));
        // Bones of unused entities stay zero.
        let used_bones = mem::ENTITY_COUNT * mem::BONE_COUNT * mem::BONE_BYTES;
        assert!(bones[used_bones..].iter().all(|&b| b == 0));
    }
}
