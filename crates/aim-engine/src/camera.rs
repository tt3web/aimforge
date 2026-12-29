//! World → screen projection with explicit FOV and aspect handling.
//!
//! A preset can provide either:
//!
//! * **view-projection** (legacy, `aim.fovYDeg` absent): the `viewMatrix`
//!   chain already points at a matrix that maps world space to clip space; the
//!   engine only divides by `w` and maps NDC to pixels;
//! * **view-only** (`aim.fovYDeg` present): the chain points at a view matrix
//!   (rows 0/1 are the right/up axes, row 3 is the forward axis so `w` is the
//!   depth) and the engine builds the perspective itself from the vertical FOV
//!   and the screen aspect ratio, rejecting points outside the frustum.
//!
//! In both modes a point behind the camera (`w <= 0.001`) or with non-finite
//! coordinates is rejected.

use crate::runtime::project_point;

/// Smallest / largest vertical FOV accepted from a preset, in degrees.
pub const MIN_FOV_Y_DEG: f32 = 1.0;
pub const MAX_FOV_Y_DEG: f32 = 179.0;

/// Clamps a preset FOV to `MIN_FOV_Y_DEG..=MAX_FOV_Y_DEG`.
///
/// A non-finite value falls back to 60 degrees so a corrupt preset projects
/// deterministically instead of producing NaN.
pub fn sanitize_fov_y(fov_y_deg: f32) -> f32 {
    if fov_y_deg.is_finite() {
        fov_y_deg.clamp(MIN_FOV_Y_DEG, MAX_FOV_Y_DEG)
    } else {
        60.0
    }
}

/// Builds the row-major view-projection matrix for a view-only matrix and a
/// vertical field of view. `aspect` is `screen_width / screen_height`.
///
/// The returned matrix multiplies the view rows 0 (`right`) and 1 (`up`) by
/// `f / aspect` and `f` (`f = 1 / tan(fov/2)`) and keeps row 3 (`forward`) as
/// the clip `w`, so [`project_point`] maps it to pixels directly.
pub fn compose_view_projection(view: &[f32; 16], fov_y_deg: f32, aspect: f32) -> [f32; 16] {
    let fov = sanitize_fov_y(fov_y_deg);
    let aspect = if aspect.is_finite() && aspect > 0.0 {
        aspect
    } else {
        16.0 / 9.0
    };
    let focal = 1.0 / (fov.to_radians() * 0.5).tan();
    let scale_x = focal / aspect;
    let mut out = [0.0f32; 16];
    for column in 0..4 {
        out[column] = view[column] * scale_x;
        out[4 + column] = view[4 + column] * focal;
        out[12 + column] = view[12 + column];
    }
    out
}

/// Screen aspect ratio of `screen` (`width / height`), 16:9 for a degenerate
/// viewport.
pub fn screen_aspect(screen: (u32, u32)) -> f32 {
    if screen.0 == 0 || screen.1 == 0 {
        16.0 / 9.0
    } else {
        screen.0 as f32 / screen.1 as f32
    }
}

/// Result of projecting one world point through the preset camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectedPoint {
    /// Absolute screen x in pixels (origin top-left, y down).
    pub x: f32,
    /// Absolute screen y in pixels.
    pub y: f32,
    /// Clip-space depth (`w`); positive values are in front of the camera.
    pub depth: f32,
}

impl ProjectedPoint {
    /// Screen offset from the viewport centre (x right, y down), in pixels.
    pub fn offset_from_center(&self, screen: (u32, u32)) -> (f32, f32) {
        (self.x - screen.0 as f32 * 0.5, self.y - screen.1 as f32 * 0.5)
    }
}

/// Projects `point` for a preset camera.
///
/// * `fov_y_deg = None` — `view` is a view-projection matrix; the result is
///   identical to [`project_point`] (only behind-camera / non-finite points
///   are rejected).
/// * `fov_y_deg = Some(deg)` — `view` is a view-only matrix; the perspective
///   projection is built from `deg` and the screen aspect, and points outside
///   the NDC frustum (`|ndc_x| > 1` or `|ndc_y| > 1`) are rejected as well.
pub fn project_with_camera(
    view: &[f32; 16],
    point: [f32; 3],
    screen: (u32, u32),
    fov_y_deg: Option<f32>,
) -> Option<ProjectedPoint> {
    let Some(fov_y_deg) = fov_y_deg else {
        let (x, y, depth) = project_point(view, point, screen)?;
        return Some(ProjectedPoint { x, y, depth });
    };
    let aspect = screen_aspect(screen);
    let combined = compose_view_projection(view, fov_y_deg, aspect);
    let (x, y, depth) = project_point(&combined, point, screen)?;
    // Back to NDC to apply the frustum test (the projection above is exact so
    // this is a cheap round trip that keeps one pixel mapping in one place).
    let width = screen.0 as f32;
    let height = screen.1 as f32;
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let ndc_x = 2.0 * x / width - 1.0;
    let ndc_y = 1.0 - 2.0 * y / height;
    if !ndc_x.is_finite() || !ndc_y.is_finite() || ndc_x.abs() > 1.000_1 || ndc_y.abs() > 1.000_1 {
        return None;
    }
    Some(ProjectedPoint { x, y, depth })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// View matrix looking down +Z (identity view): right = +X, up = +Y,
    /// forward = +Z.
    fn identity_view() -> [f32; 16] {
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0,
        ]
    }

    #[test]
    fn compose_uses_vertical_fov_and_screen_aspect() {
        let screen = (1920, 1080);
        let view = identity_view();
        let combined = compose_view_projection(&view, 60.0, screen_aspect(screen));
        let focal = 1.0 / (30.0f32.to_radians()).tan();
        assert!((combined[0] - focal / (16.0 / 9.0)).abs() < 1e-4);
        assert!((combined[5] - focal).abs() < 1e-4);
        assert_eq!(combined[14], 1.0);
        // Centre stays at the centre.
        let p = project_with_camera(&view, [0.0, 0.0, 10.0], screen, Some(60.0)).expect("centre");
        assert!((p.x - 960.0).abs() < 1e-3);
        assert!((p.y - 540.0).abs() < 1e-3);
        assert!((p.depth - 10.0).abs() < 1e-5);
    }

    #[test]
    fn fov_path_scales_by_focal_and_maps_y_down() {
        let screen = (1920, 1080);
        let view = identity_view();
        let focal = 1.0 / (30.0f32.to_radians()).tan();
        // Focal length in pixels: f * (height / 2), square pixels.
        let focal_px = focal * (1080.0 / 2.0);
        // Point right and above the axis at depth 10.
        let p = project_with_camera(&view, [1.0, 1.0, 10.0], screen, Some(60.0)).expect("inside");
        let expected_x = 960.0 + (1.0 / 10.0) * focal_px;
        let expected_y = 540.0 - (1.0 / 10.0) * focal_px;
        assert!((p.x - expected_x).abs() < 1e-2, "x {} vs {}", p.x, expected_x);
        assert!((p.y - expected_y).abs() < 1e-2, "y {} vs {}", p.y, expected_y);
        assert!((p.depth - 10.0).abs() < 1e-5);
    }

    #[test]
    fn fov_path_rejects_behind_camera_and_outside_frustum() {
        let screen = (1920, 1080);
        let view = identity_view();
        assert!(project_with_camera(&view, [0.0, 0.0, 0.0], screen, Some(60.0)).is_none());
        assert!(project_with_camera(&view, [0.0, 0.0, -5.0], screen, Some(60.0)).is_none());
        // Half vertical FOV is 30 degrees: tan(30) * 10 = 5.77.
        assert!(project_with_camera(&view, [0.0, 5.0, 10.0], screen, Some(60.0)).is_some());
        assert!(project_with_camera(&view, [0.0, 6.5, 10.0], screen, Some(60.0)).is_none());
        // Horizontal half extent at depth 10 = tan(30) * aspect * 10 = 10.26.
        assert!(project_with_camera(&view, [10.0, 0.0, 10.0], screen, Some(60.0)).is_some());
        assert!(project_with_camera(&view, [11.0, 0.0, 10.0], screen, Some(60.0)).is_none());
        assert!(project_with_camera(&view, [f32::NAN, 0.0, 10.0], screen, Some(60.0)).is_none());
    }

    #[test]
    fn aspect_changes_horizontal_span_not_vertical() {
        let view = identity_view();
        let point = [3.0, 0.0, 10.0];
        let wide = project_with_camera(&view, point, (2560, 1080), Some(60.0)).expect("wide");
        let narrow = project_with_camera(&view, point, (1920, 1080), Some(60.0));
        // 21:9 contains 3 units at depth 10; 16:9 clips at 10.26 => 3 is inside
        // both, but the NDC x differs (a wider aspect puts it closer to centre
        // in NDC; in pixels the focal is the same because it is driven by the
        // height).
        let focal = 1.0 / (30.0f32.to_radians()).tan();
        let focal_px = focal * (1080.0 / 2.0);
        assert!((wide.x - (2560.0 / 2.0 + (3.0 / 10.0) * focal_px)).abs() < 1e-2);
        let narrow = narrow.expect("16:9 still inside");
        assert!((narrow.x - (1920.0 / 2.0 + (3.0 / 10.0) * focal_px)).abs() < 1e-2);
        // Point outside the wider horizontal limit only for 16:9.
        let far = [12.0, 0.0, 10.0];
        assert!(project_with_camera(&view, far, (2560, 1080), Some(60.0)).is_some());
        assert!(project_with_camera(&view, far, (1920, 1080), Some(60.0)).is_none());
    }

    #[test]
    fn legacy_view_projection_path_keeps_project_point_behaviour() {
        let view = identity_view();
        let screen = (1920, 1080);
        let (x, y, depth) = project_point(&view, [2.5, 2.5, 5.0], screen).expect("legacy");
        let p = project_with_camera(&view, [2.5, 2.5, 5.0], screen, None).expect("legacy path");
        assert_eq!((p.x, p.y, p.depth), (x, y, depth));
        // Legacy path does not clip the frustum (a game may project targets
        // slightly off screen; the 4000 px cap in read_targets handles them).
        assert!(project_with_camera(&view, [50.0, 0.0, 5.0], screen, None).is_some());
    }

    #[test]
    fn sanitize_fov_clamps_and_recovers_non_finite() {
        assert_eq!(sanitize_fov_y(60.0), 60.0);
        assert_eq!(sanitize_fov_y(0.0), MIN_FOV_Y_DEG);
        assert_eq!(sanitize_fov_y(500.0), MAX_FOV_Y_DEG);
        assert_eq!(sanitize_fov_y(f32::NAN), 60.0);
    }
}
