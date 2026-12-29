//! Angle-write output (`SinkKind::Angle`): converts the per-tick pixel delta of
//! the aim controller into camera yaw/pitch radians and patches the target's
//! local player struct. No `SendInput` is involved on this path.
//!
//! Sign convention matches [`crate::camera`]: yaw grows to the right, positive
//! pitch looks up. A pixel offset `dx` to the right of the crosshair is fixed
//! by `yaw += dx / focal`; an offset `dy` below the crosshair by
//! `pitch -= dy / focal`.

use crate::chain::MemoryReader;
use crate::error::{EngineError, EngineResult, ErrorCode};
use crate::memory::{read_f32, ProcessReader};
use crate::types::AngleConfig;

/// Largest pitch magnitude ever written (85 degrees, radians).
pub const MAX_PITCH_RAD: f32 = 1.483_529_9;
/// Smallest focal length accepted from the FOV computation.
const MIN_FOCAL_PX: f32 = 1.0;

/// Anything that can write another address space (the angle sink).
pub trait MemoryWriter {
    /// Writes `bytes` at `address`; fails loud when the handle is read-only.
    fn write_memory(&self, address: u64, bytes: &[u8]) -> EngineResult<()>;
}

impl MemoryWriter for ProcessReader {
    fn write_memory(&self, address: u64, bytes: &[u8]) -> EngineResult<()> {
        self.write(address, bytes)
    }
}

/// Focal length in pixels for a vertical FOV and screen height:
/// `(height / 2) / tan(fovY / 2)`. Returns `None` for a non-finite or
/// out-of-range FOV.
pub fn focal_px(screen_height: u32, fov_y_deg: f32) -> Option<f32> {
    if screen_height < 2 || !fov_y_deg.is_finite() || fov_y_deg <= 1.0 || fov_y_deg >= 179.0 {
        return None;
    }
    let focal = (screen_height as f32 * 0.5) / (fov_y_deg.to_radians() * 0.5).tan();
    (focal.is_finite() && focal >= MIN_FOCAL_PX).then_some(focal)
}

/// New yaw/pitch after a pixel delta. `focal_px` comes from [`focal_px`].
/// Non-finite inputs are coerced to zero and pitch is clamped to
/// ±[`MAX_PITCH_RAD`].
pub fn angle_step(yaw: f32, pitch: f32, dx_px: f32, dy_px: f32, focal_px: f32) -> (f32, f32) {
    let dx = if dx_px.is_finite() { dx_px } else { 0.0 };
    let dy = if dy_px.is_finite() { dy_px } else { 0.0 };
    let base_yaw = if yaw.is_finite() { yaw } else { 0.0 };
    let base_pitch = if pitch.is_finite() { pitch } else { 0.0 };
    let focal = if focal_px.is_finite() && focal_px >= MIN_FOCAL_PX {
        focal_px
    } else {
        MIN_FOCAL_PX
    };
    let next_yaw = base_yaw + dx / focal;
    let next_pitch = (base_pitch - dy / focal).clamp(-MAX_PITCH_RAD, MAX_PITCH_RAD);
    (next_yaw, next_pitch)
}

/// Result of one angle patch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnglePatch {
    /// Yaw written, radians.
    pub yaw: f32,
    /// Pitch written, radians.
    pub pitch: f32,
    /// Address of the yaw field.
    pub yaw_address: u64,
    /// Address of the pitch field.
    pub pitch_address: u64,
}

/// Reads `yaw`/`pitch` from the local player, applies the pixel step and
/// writes both floats back. Fails loud naming the address on any bad read or
/// write; a failed write is never retried with `SendInput` behind the caller's
/// back.
pub fn apply_angle_step(
    reader: &dyn MemoryReader,
    writer: &dyn MemoryWriter,
    local_player: u64,
    angle: &AngleConfig,
    step_dx: f32,
    step_dy: f32,
    focal_px: f32,
) -> EngineResult<AnglePatch> {
    let yaw_address = add_signed(local_player, angle.yaw_offset).ok_or_else(|| {
        EngineError::new(
            ErrorCode::InvalidRequest,
            format!(
                "angle yaw offset {} overflows the local player address 0x{local_player:X}",
                angle.yaw_offset
            ),
        )
    })?;
    let pitch_address = add_signed(local_player, angle.pitch_offset).ok_or_else(|| {
        EngineError::new(
            ErrorCode::InvalidRequest,
            format!(
                "angle pitch offset {} overflows the local player address 0x{local_player:X}",
                angle.pitch_offset
            ),
        )
    })?;
    let yaw = read_f32(reader, yaw_address).map_err(|error| {
        EngineError::new(
            ErrorCode::ReadFailed,
            format!("angle yaw read at 0x{yaw_address:X} failed: {}", error.message),
        )
    })?;
    let pitch = read_f32(reader, pitch_address).map_err(|error| {
        EngineError::new(
            ErrorCode::ReadFailed,
            format!("angle pitch read at 0x{pitch_address:X} failed: {}", error.message),
        )
    })?;
    let (next_yaw, next_pitch) = angle_step(yaw, pitch, step_dx, step_dy, focal_px);
    writer
        .write_memory(yaw_address, &next_yaw.to_le_bytes())
        .map_err(|error| {
            EngineError::new(
                ErrorCode::SinkWriteFailed,
                format!("angle yaw write at 0x{yaw_address:X} failed: {}", error.message),
            )
        })?;
    writer
        .write_memory(pitch_address, &next_pitch.to_le_bytes())
        .map_err(|error| {
            EngineError::new(
                ErrorCode::SinkWriteFailed,
                format!("angle pitch write at 0x{pitch_address:X} failed: {}", error.message),
            )
        })?;
    Ok(AnglePatch {
        yaw: next_yaw,
        pitch: next_pitch,
        yaw_address,
        pitch_address,
    })
}

fn add_signed(base: u64, offset: i32) -> Option<u64> {
    let value = base as i128 + offset as i128;
    if value < 0 || value > u64::MAX as i128 {
        None
    } else {
        Some(value as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focal_from_fov_and_height() {
        let focal = focal_px(1080, 60.0).expect("focal");
        assert!((focal - 540.0 / (30.0f32.to_radians()).tan()).abs() < 0.01);
        assert!(focal_px(1080, 0.0).is_none());
        assert!(focal_px(1080, 180.0).is_none());
        assert!(focal_px(0, 60.0).is_none());
    }

    #[test]
    fn step_turns_towards_the_target_and_clamps_pitch() {
        // Target 100 px to the right: positive yaw delta, no pitch change.
        let (yaw, pitch) = angle_step(0.2, -0.1, 100.0, 0.0, 500.0);
        assert!((yaw - 0.4).abs() < 1e-6);
        assert!((pitch + 0.1).abs() < 1e-6);
        // Target below the crosshair (positive screen y): pitch decreases.
        let (_, pitch) = angle_step(0.0, 0.0, 0.0, 50.0, 500.0);
        assert!((pitch + 0.1).abs() < 1e-6);
        // Repeated upward steps never pass the clamp.
        let mut up = 0.0f32;
        for _ in 0..200 {
            let (_, next) = angle_step(0.0, up, 0.0, -100.0, 500.0);
            up = next;
        }
        assert!((up - MAX_PITCH_RAD).abs() < 1e-6);
        // Non-finite input is neutral, not NaN propagation.
        let (yaw, pitch) = angle_step(f32::NAN, 0.0, f32::NAN, f32::NAN, 500.0);
        assert_eq!((yaw, pitch), (0.0, 0.0));
    }
}