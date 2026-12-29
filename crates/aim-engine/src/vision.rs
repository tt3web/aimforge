//! Computer-vision side of the engine: frame pre-processing (letterbox to an
//! NCHW RGB tensor), YOLOv8 output decoding with per-class NMS, and an
//! optional ONNX Runtime detector behind the `onnx` feature.

use serde::Serialize;

use crate::error::{EngineError, EngineResult, ErrorCode};

/// A BGRA frame, rows top-down, 4 bytes per pixel (`B`, `G`, `R`, `A`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    /// Frame width in pixels.
    pub width: u32,
    /// Frame height in pixels.
    pub height: u32,
    /// Pixel bytes: `width * height * 4`, top-down rows.
    pub bgra: Vec<u8>,
}

/// One detected bounding box in original frame pixels.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detection {
    /// Class id (`0` is the target class).
    pub class_id: u32,
    /// `"target"` for class 0, otherwise `"class_{id}"`.
    pub label: String,
    /// Confidence in `[0, 1]` (no sigmoid is applied; YOLOv8 outputs are
    /// already probabilities).
    pub confidence: f32,
    /// Left edge in original frame pixels.
    pub x: f32,
    /// Top edge in original frame pixels.
    pub y: f32,
    /// Width in original frame pixels.
    pub w: f32,
    /// Height in original frame pixels.
    pub h: f32,
}

/// Anything that can detect targets in a frame.
pub trait Detector: Send {
    /// Runs detection on one frame.
    fn detect(&mut self, frame: &Frame) -> EngineResult<Vec<Detection>>;
}

/// Validates that the frame buffer is exactly `width * height * 4` bytes and
/// that both dimensions are non-zero.
pub fn validate_frame(frame: &Frame) -> EngineResult<()> {
    if frame.width == 0 || frame.height == 0 {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            format!(
                "frame has zero width or height ({}x{})",
                frame.width, frame.height
            ),
        ));
    }
    let expected = (frame.width as u64)
        .checked_mul(frame.height as u64)
        .and_then(|pixels| pixels.checked_mul(4))
        .and_then(|bytes| usize::try_from(bytes).ok());
    match expected {
        Some(expected) if expected == frame.bgra.len() => Ok(()),
        Some(expected) => Err(EngineError::new(
            ErrorCode::InvalidRequest,
            format!(
                "frame buffer has {} bytes but {}x{} BGRA requires {expected} bytes",
                frame.bgra.len(),
                frame.width,
                frame.height
            ),
        )),
        None => Err(EngineError::new(
            ErrorCode::InvalidRequest,
            format!(
                "frame size {}x{} overflows the buffer size",
                frame.width, frame.height
            ),
        )),
    }
}

/// Letterboxes `frame` into a square `size x size` RGB tensor in NCHW layout
/// (`1 x 3 x size x size`), values in `[0, 1]`, scaled with bilinear sampling
/// and centred with black padding.
///
/// Returns `(tensor, scale, pad_x, pad_y)` where `scale` is the factor applied
/// to frame pixels, and `pad_x` / `pad_y` are the left / top padding in input
/// pixels, so a frame point `(px, py)` maps to input coordinates
/// `(px * scale + pad_x, py * scale + pad_y)`.
pub fn letterbox_to_tensor(frame: &Frame, size: u32) -> EngineResult<(Vec<f32>, f32, u32, u32)> {
    validate_frame(frame)?;
    if size == 0 {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            "letterbox size must be greater than zero",
        ));
    }
    let width = frame.width as usize;
    let height = frame.height as usize;
    let side = size as usize;
    let scale = (size as f32 / frame.width as f32).min(size as f32 / frame.height as f32);
    if !scale.is_finite() || scale <= 0.0 {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            format!(
                "cannot letterbox a {}x{} frame into {size}x{size}",
                frame.width, frame.height
            ),
        ));
    }
    let resized_w = ((frame.width as f32 * scale).round() as i64).clamp(1, size as i64) as usize;
    let resized_h = ((frame.height as f32 * scale).round() as i64).clamp(1, size as i64) as usize;
    let pad_x = (side - resized_w) / 2;
    let pad_y = (side - resized_h) / 2;
    let plane = side * side;
    let mut out = vec![0f32; 3 * plane];

    for y in 0..resized_h {
        // Half-pixel centre mapping, clamped to the last source row.
        let src_y = (((y as f32 + 0.5) * height as f32 / resized_h as f32) - 0.5)
            .clamp(0.0, (height - 1) as f32);
        let y0 = src_y.floor() as usize;
        let y1 = (y0 + 1).min(height - 1);
        let fy = src_y - y0 as f32;
        for x in 0..resized_w {
            let src_x = (((x as f32 + 0.5) * width as f32 / resized_w as f32) - 0.5)
                .clamp(0.0, (width - 1) as f32);
            let x0 = src_x.floor() as usize;
            let x1 = (x0 + 1).min(width - 1);
            let fx = src_x - x0 as f32;
            let mut red = 0f32;
            let mut green = 0f32;
            let mut blue = 0f32;
            let corners = [
                (x0, y0, (1.0 - fx) * (1.0 - fy)),
                (x1, y0, fx * (1.0 - fy)),
                (x0, y1, (1.0 - fx) * fy),
                (x1, y1, fx * fy),
            ];
            for (cx, cy, weight) in corners {
                let at = (cy * width + cx) * 4;
                blue += f32::from(frame.bgra[at]) * weight;
                green += f32::from(frame.bgra[at + 1]) * weight;
                red += f32::from(frame.bgra[at + 2]) * weight;
            }
            let dst_x = pad_x + x;
            let dst_y = pad_y + y;
            let at = dst_y * side + dst_x;
            out[at] = red / 255.0;
            out[plane + at] = green / 255.0;
            out[2 * plane + at] = blue / 255.0;
        }
    }
    Ok((out, scale, pad_x as u32, pad_y as u32))
}

/// Decodes a YOLOv8 detection tensor into boxes in original frame pixels.
///
/// `dims` must be `[1, C, N]` (channels first, the standard export) or
/// `[1, N, C]` (transposed), with `C = 4 + num_classes >= 5`; the layout is
/// inferred from the dimensions (a channel count smaller than the anchor
/// count wins when both dims are at least 5). Rows are `cx, cy, w, h` in
/// letterboxed input pixels followed by the per-class probabilities.
///
/// For every anchor the best class is chosen (equal scores keep the lowest
/// class id); anchors below `conf_threshold` or with non-finite values are
/// dropped. Boxes are mapped back with `cx' = (cx - pad_x) / scale` (same for
/// `cy`) and `w' = w / scale`, clamped to the frame; empty boxes after clamping
/// are dropped. Per-class NMS suppresses boxes with IoU `> iou_threshold`,
/// keeping the highest confidence first. The result is sorted by confidence
/// descending, then class id ascending.
///
/// `input_size` is validated (`> 0`) and documents the tensor side length.
pub fn decode_yolov8(
    output: &[f32],
    dims: &[usize],
    input_size: u32,
    scale: f32,
    pad_x: u32,
    pad_y: u32,
    frame_w: u32,
    frame_h: u32,
    conf_threshold: f32,
    iou_threshold: f32,
) -> EngineResult<Vec<Detection>> {
    if dims.len() != 3 || dims[0] != 1 {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            format!("invalid YOLOv8 output dims {dims:?}: expected [1, C, N] or [1, N, C]"),
        ));
    }
    let first_dim = dims[1];
    let second_dim = dims[2];
    let total = first_dim.checked_mul(second_dim).ok_or_else(|| {
        EngineError::new(
            ErrorCode::InvalidRequest,
            format!("invalid YOLOv8 output dims {dims:?}: dimension product overflows"),
        )
    })?;
    if first_dim == 0 || second_dim == 0 {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            format!("invalid YOLOv8 output dims {dims:?}: dimensions must be non-zero"),
        ));
    }
    // Invalid dims are reported before a length mismatch so a malformed shape
    // gets the structural message.
    let dims_ok = first_dim >= 5 || second_dim >= 5;
    if !dims_ok {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            format!("invalid YOLOv8 output dims {dims:?}: one dimension must be at least 5 (4 box values + classes)"),
        ));
    }
    if output.len() != total {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            format!(
                "YOLOv8 output has {} values but dims {dims:?} require {total}",
                output.len()
            ),
        ));
    }
    // `C = 4 + num_classes` must be at least 5. When both dims qualify, the
    // smaller one is the channel count (for real models classes are far fewer
    // than anchors: [1, 84, 8400] is channels-first, [1, 8400, 84] is
    // transposed).
    let (channels, anchors, channels_first) = if first_dim >= 5 && second_dim >= 5 {
        if first_dim <= second_dim {
            (first_dim, second_dim, true)
        } else {
            (second_dim, first_dim, false)
        }
    } else if first_dim >= 5 {
        (first_dim, second_dim, true)
    } else if second_dim >= 5 {
        (second_dim, first_dim, false)
    } else {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            format!("invalid YOLOv8 output dims {dims:?}: one dimension must be at least 5 (4 box values + classes)"),
        ));
    };
    if input_size == 0 {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            "YOLOv8 input size must be greater than zero",
        ));
    }
    if !scale.is_finite() || scale <= 0.0 {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            format!("invalid YOLOv8 letterbox scale {scale}: expected a positive finite number"),
        ));
    }
    if frame_w == 0 || frame_h == 0 {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            format!("invalid frame size {frame_w}x{frame_h} for YOLOv8 decoding"),
        ));
    }
    if !conf_threshold.is_finite() || !iou_threshold.is_finite() {
        return Err(EngineError::new(
            ErrorCode::InvalidRequest,
            "YOLOv8 thresholds must be finite numbers",
        ));
    }

    let value_at = |anchor: usize, channel: usize| -> f32 {
        if channels_first {
            output[channel * anchors + anchor]
        } else {
            output[anchor * channels + channel]
        }
    };
    let frame_w_f = frame_w as f32;
    let frame_h_f = frame_h as f32;
    let pad_x_f = pad_x as f32;
    let pad_y_f = pad_y as f32;

    let mut candidates: Vec<Detection> = Vec::new();
    for anchor in 0..anchors {
        let cx = value_at(anchor, 0);
        let cy = value_at(anchor, 1);
        let box_w = value_at(anchor, 2);
        let box_h = value_at(anchor, 3);
        if !cx.is_finite() || !cy.is_finite() || !box_w.is_finite() || !box_h.is_finite() {
            continue;
        }
        if box_w <= 0.0 || box_h <= 0.0 {
            continue;
        }
        let mut best_class: u32 = 0;
        let mut best_score = f32::NEG_INFINITY;
        for class_offset in 0..(channels - 4) {
            let score = value_at(anchor, 4 + class_offset);
            if !score.is_finite() {
                continue;
            }
            if score > best_score {
                best_score = score;
                best_class = class_offset as u32;
            }
        }
        if !best_score.is_finite() || best_score < conf_threshold {
            continue;
        }
        let centre_x = (cx - pad_x_f) / scale;
        let centre_y = (cy - pad_y_f) / scale;
        let width = box_w / scale;
        let height = box_h / scale;
        let x1 = (centre_x - width * 0.5).clamp(0.0, frame_w_f);
        let y1 = (centre_y - height * 0.5).clamp(0.0, frame_h_f);
        let x2 = (centre_x + width * 0.5).clamp(0.0, frame_w_f);
        let y2 = (centre_y + height * 0.5).clamp(0.0, frame_h_f);
        if !x1.is_finite()
            || !y1.is_finite()
            || !x2.is_finite()
            || !y2.is_finite()
            || x2 <= x1
            || y2 <= y1
        {
            continue;
        }
        let label = if best_class == 0 {
            "target".to_string()
        } else {
            format!("class_{best_class}")
        };
        candidates.push(Detection {
            class_id: best_class,
            label,
            confidence: best_score,
            x: x1,
            y: y1,
            w: x2 - x1,
            h: y2 - y1,
        });
    }

    // Stable sort: confidence descending, then class ascending (then the
    // original anchor order, which `sort_by` preserves for equal keys).
    candidates.sort_by(|left, right| {
        right
            .confidence
            .partial_cmp(&left.confidence)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| left.class_id.cmp(&right.class_id))
    });

    let mut kept: Vec<Detection> = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        let suppressed = kept.iter().any(|other| {
            other.class_id == candidate.class_id
                && intersection_over_union(other, &candidate) > iou_threshold
        });
        if !suppressed {
            kept.push(candidate);
        }
    }
    kept.sort_by(|left, right| {
        right
            .confidence
            .partial_cmp(&left.confidence)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| left.class_id.cmp(&right.class_id))
    });
    Ok(kept)
}

/// Intersection over union of two boxes (all in the same coordinate space).
fn intersection_over_union(left: &Detection, right: &Detection) -> f32 {
    let ix1 = left.x.max(right.x);
    let iy1 = left.y.max(right.y);
    let ix2 = (left.x + left.w).min(right.x + right.w);
    let iy2 = (left.y + left.h).min(right.y + right.h);
    let iw = (ix2 - ix1).max(0.0);
    let ih = (iy2 - iy1).max(0.0);
    let intersection = iw * ih;
    let union = left.w * left.h + right.w * right.h - intersection;
    if union <= 0.0 {
        0.0
    } else {
        intersection / union
    }
}

// ---------------------------------------------------------------------------
// ONNX detector (feature `onnx`)
// ---------------------------------------------------------------------------

#[cfg(feature = "onnx")]
/// YOLOv8 detector backed by ONNX Runtime (`ort` 2.0.0-rc.13).
///
/// The model is expected to take a single `f32` input `[1, 3, S, S]` (NCHW,
/// RGB, 0..1, produced by [`letterbox_to_tensor`]) and to return a single
/// `f32` output shaped `[1, C, N]` or `[1, N, C]` that
/// [`decode_yolov8`] understands.
pub struct OnnxDetector {
    session: ort::session::Session,
    input_size: u32,
    conf_threshold: f32,
    iou_threshold: f32,
}

#[cfg(feature = "onnx")]
impl OnnxDetector {
    /// Loads an ONNX model from `path`.
    ///
    /// * missing file → [`ErrorCode::ModelMissing`] naming the path;
    /// * `input_size == 0` → [`ErrorCode::InvalidRequest`];
    /// * session creation / model load failures → [`ErrorCode::ModelError`].
    pub fn from_path(
        path: &std::path::Path,
        input_size: u32,
        conf_threshold: f32,
        iou_threshold: f32,
    ) -> EngineResult<Self> {
        if !path.is_file() {
            return Err(EngineError::new(
                ErrorCode::ModelMissing,
                format!("ONNX model file '{}' was not found", path.display()),
            ));
        }
        if input_size == 0 {
            return Err(EngineError::new(
                ErrorCode::InvalidRequest,
                "ONNX detector input_size must be greater than zero",
            ));
        }
        if !conf_threshold.is_finite() || !iou_threshold.is_finite() {
            return Err(EngineError::new(
                ErrorCode::InvalidRequest,
                "ONNX detector thresholds must be finite numbers",
            ));
        }
        let session = ort::session::Session::builder()
            .map_err(|error| {
                EngineError::new(
                    ErrorCode::ModelError,
                    format!(
                        "failed to create an ONNX Runtime session builder for '{}': {error}",
                        path.display()
                    ),
                )
            })?
            .commit_from_file(path)
            .map_err(|error| {
                EngineError::new(
                    ErrorCode::ModelError,
                    format!("failed to load ONNX model '{}': {error}", path.display()),
                )
            })?;
        Ok(Self {
            session,
            input_size,
            conf_threshold,
            iou_threshold,
        })
    }

    /// The square input side length of the model.
    pub fn input_size(&self) -> u32 {
        self.input_size
    }
}

#[cfg(feature = "onnx")]
impl Detector for OnnxDetector {
    fn detect(&mut self, frame: &Frame) -> EngineResult<Vec<Detection>> {
        let (tensor_data, scale, pad_x, pad_y) = letterbox_to_tensor(frame, self.input_size)?;
        let side = self.input_size as usize;
        let tensor = ort::value::Tensor::from_array(([1usize, 3, side, side], tensor_data))
            .map_err(|error| {
                EngineError::new(
                    ErrorCode::InferenceFailed,
                    format!("failed to build the ONNX input tensor: {error}"),
                )
            })?;
        let outputs = self.session.run(ort::inputs![tensor]).map_err(|error| {
            EngineError::new(
                ErrorCode::InferenceFailed,
                format!("ONNX inference failed: {error}"),
            )
        })?;
        let Some(output) = outputs.values().next() else {
            return Err(EngineError::new(
                ErrorCode::InferenceFailed,
                "ONNX model returned no outputs",
            ));
        };
        let (shape, data) = output.try_extract_tensor::<f32>().map_err(|error| {
            EngineError::new(
                ErrorCode::InferenceFailed,
                format!("ONNX output is not an f32 tensor: {error}"),
            )
        })?;
        let mut dims: Vec<usize> = Vec::with_capacity(shape.len());
        for dim in shape.iter() {
            if *dim < 0 {
                return Err(EngineError::new(
                    ErrorCode::InferenceFailed,
                    format!("ONNX output has a symbolic dimension ({dim}); a static [1, C, N] output is required"),
                ));
            }
            dims.push(*dim as usize);
        }
        decode_yolov8(
            data,
            &dims,
            self.input_size,
            scale,
            pad_x,
            pad_y,
            frame.width,
            frame.height,
            self.conf_threshold,
            self.iou_threshold,
        )
    }
}
