//! Tests for `vision`: letterboxing, YOLOv8 decoding, NMS and argument
//! validation, with hand-built frames and tensors.

mod common;

use aim_engine::{decode_yolov8, letterbox_to_tensor, validate_frame, Detection, ErrorCode, Frame};
use common::assert_close;

fn bgra_frame(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Frame {
    let mut bgra = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            bgra.extend_from_slice(&pixel(x, y));
        }
    }
    Frame {
        width,
        height,
        bgra,
    }
}

fn close_detection(left: &Detection, right: &Detection) {
    assert_eq!(left.class_id, right.class_id);
    assert_eq!(left.label, right.label);
    assert_close(left.confidence, right.confidence, 1e-5);
    assert_close(left.x, right.x, 1e-3);
    assert_close(left.y, right.y, 1e-3);
    assert_close(left.w, right.w, 1e-3);
    assert_close(left.h, right.h, 1e-3);
}

// ---------------------------------------------------------------------------
// Frame validation and letterboxing
// ---------------------------------------------------------------------------

#[test]
fn letterbox_tensor_shape_and_values() {
    // 2x1 frame: left pixel red, right pixel blue.
    let frame = bgra_frame(2, 1, |x, _| {
        if x == 0 {
            [0, 0, 255, 255]
        } else {
            [255, 0, 0, 255]
        }
    });
    // Letterbox into 2x2: scale = min(2/2, 2/1) = 1, no horizontal padding,
    // pad_y = (2 - 1) / 2 = 0; the second row is black padding.
    let (tensor, scale, pad_x, pad_y) = letterbox_to_tensor(&frame, 2).expect("letterbox works");
    assert_eq!(tensor.len(), 3 * 2 * 2, "NCHW 1x3x2x2");
    assert_close(scale, 1.0, 1e-6);
    assert_eq!((pad_x, pad_y), (0, 0));
    // R plane: [1.0, 0.0] on row 0; row 1 is padding (0.0).
    assert_eq!(tensor[0], 1.0, "left pixel is red");
    assert_eq!(tensor[1], 0.0);
    assert_eq!(tensor[2], 0.0);
    assert_eq!(tensor[3], 0.0);
    // G plane: all zero.
    for value in &tensor[4..8] {
        assert_eq!(*value, 0.0);
    }
    // B plane: [0.0, 1.0] on row 0.
    assert_eq!(tensor[8], 0.0);
    assert_eq!(tensor[9], 1.0);
    assert_eq!(tensor[10], 0.0);
    assert_eq!(tensor[11], 0.0);

    // Letterbox a solid 4x4 frame into 8x8: scale 2, resized 8x8, no padding;
    // every pixel equals the BGRA colour as RGB in [0, 1].
    let solid = bgra_frame(4, 4, |_, _| [51, 102, 153, 255]);
    let (tensor, scale, pad_x, pad_y) = letterbox_to_tensor(&solid, 8).expect("letterbox works");
    assert_eq!(tensor.len(), 3 * 64);
    assert_close(scale, 2.0, 1e-6);
    assert_eq!((pad_x, pad_y), (0, 0));
    for index in 0..64 {
        assert_close(tensor[index], 153.0 / 255.0, 1e-5); // R
        assert_close(tensor[64 + index], 102.0 / 255.0, 1e-5); // G
        assert_close(tensor[128 + index], 51.0 / 255.0, 1e-5); // B
    }

    // 2x1 frame into 4x4: scale 2, resized 4x2, pad_y = 1. Padding rows are 0.
    let frame = bgra_frame(2, 1, |x, _| {
        if x == 0 {
            [0, 0, 255, 255]
        } else {
            [255, 0, 0, 255]
        }
    });
    let (tensor, scale, pad_x, pad_y) = letterbox_to_tensor(&frame, 4).expect("letterbox works");
    assert_eq!(tensor.len(), 3 * 16);
    assert_close(scale, 2.0, 1e-6);
    assert_eq!((pad_x, pad_y), (0, 1));
    let plane = 16usize;
    // Row 0 and row 3 are padding.
    for x in 0..4 {
        assert_eq!(tensor[x], 0.0);
        assert_eq!(tensor[plane + x], 0.0);
        assert_eq!(tensor[2 * plane + x], 0.0);
        assert_eq!(tensor[3 * 4 + x], 0.0);
        assert_eq!(tensor[plane + 3 * 4 + x], 0.0);
        assert_eq!(tensor[2 * plane + 3 * 4 + x], 0.0);
    }
    // Resized rows 1 and 2: first column red, last column blue, middle blended.
    for row in [1usize, 2] {
        assert_close(tensor[row * 4], 1.0, 1e-5);
        assert_close(tensor[2 * plane + row * 4 + 3], 1.0, 1e-5);
        let red = tensor[row * 4 + 1];
        let blue = tensor[2 * plane + row * 4 + 1];
        assert_close(red + blue, 1.0, 1e-5);
        assert!(
            red > 0.0 && blue > 0.0,
            "bilinear blend at the colour boundary"
        );
    }
}

#[test]
fn frame_validation_rejects_bad_buffers() {
    let frame = Frame {
        width: 2,
        height: 2,
        bgra: vec![0u8; 15],
    };
    let error = validate_frame(&frame).expect_err("short buffer");
    assert_eq!(error.code, ErrorCode::InvalidRequest);
    assert!(error.message.contains("15"), "message: {}", error.message);
    assert!(error.message.contains("16"), "message: {}", error.message);
    assert_eq!(
        letterbox_to_tensor(&frame, 8)
            .expect_err("short buffer")
            .code,
        ErrorCode::InvalidRequest
    );

    let zero = Frame {
        width: 0,
        height: 4,
        bgra: Vec::new(),
    };
    assert_eq!(
        validate_frame(&zero).expect_err("zero width").code,
        ErrorCode::InvalidRequest
    );
    let zero = Frame {
        width: 4,
        height: 0,
        bgra: Vec::new(),
    };
    assert_eq!(
        validate_frame(&zero).expect_err("zero height").code,
        ErrorCode::InvalidRequest
    );

    let good = bgra_frame(2, 2, |_, _| [1, 2, 3, 4]);
    validate_frame(&good).expect("valid frame");
    assert_eq!(
        letterbox_to_tensor(&good, 0).expect_err("zero size").code,
        ErrorCode::InvalidRequest
    );
}

// ---------------------------------------------------------------------------
// YOLOv8 decoding
// ---------------------------------------------------------------------------

const FRAME_W: u32 = 1920;
const FRAME_H: u32 = 1080;

/// Channels-first `[1, 5, 2]` tensor: two anchors of one class.
fn two_anchor_channels_first() -> Vec<f32> {
    // Channel-major: [cx0, cx1, cy0, cy1, w0, w1, h0, h1, s0, s1].
    vec![
        100.0, 104.0, // cx
        100.0, 102.0, // cy
        40.0, 40.0, // w
        60.0, 60.0, // h
        0.9, 0.8, // class 0 score
    ]
}

#[test]
fn decode_yolov8_maps_boxes_back_to_frame_pixels_and_applies_nms() {
    let output = two_anchor_channels_first();
    // scale 2.0, pad (10, 20): (100, 100, 40, 60) → centre (45, 40), size (20, 30).
    let detections = decode_yolov8(
        &output,
        &[1, 5, 2],
        640,
        2.0,
        10,
        20,
        FRAME_W,
        FRAME_H,
        0.5,
        0.45,
    )
    .expect("decode works");
    assert_eq!(
        detections.len(),
        1,
        "the overlapping lower-score anchor is suppressed by NMS"
    );
    let detection = &detections[0];
    assert_eq!(detection.class_id, 0);
    assert_eq!(detection.label, "target");
    assert_close(detection.confidence, 0.9, 1e-6);
    assert_close(detection.x, 35.0, 1e-3);
    assert_close(detection.y, 25.0, 1e-3);
    assert_close(detection.w, 20.0, 1e-3);
    assert_close(detection.h, 30.0, 1e-3);

    // A high IoU threshold keeps both overlapping anchors.
    let detections = decode_yolov8(
        &output,
        &[1, 5, 2],
        640,
        2.0,
        10,
        20,
        FRAME_W,
        FRAME_H,
        0.5,
        0.99,
    )
    .expect("decode works");
    assert_eq!(detections.len(), 2);
    assert!(
        detections[0].confidence >= detections[1].confidence,
        "sorted by confidence descending"
    );
    assert_close(detections[0].confidence, 0.9, 1e-6);
    assert_close(detections[1].confidence, 0.8, 1e-6);

    // A confidence threshold between the two scores keeps only the best one.
    let detections = decode_yolov8(
        &output,
        &[1, 5, 2],
        640,
        2.0,
        10,
        20,
        FRAME_W,
        FRAME_H,
        0.85,
        0.45,
    )
    .expect("decode works");
    assert_eq!(detections.len(), 1);
    assert_close(detections[0].confidence, 0.9, 1e-6);
    // Threshold above every score drops everything.
    assert!(decode_yolov8(
        &output,
        &[1, 5, 2],
        640,
        2.0,
        10,
        20,
        FRAME_W,
        FRAME_H,
        0.95,
        0.45
    )
    .expect("decode works")
    .is_empty());
}

#[test]
fn decode_yolov8_accepts_transposed_dims_and_multiple_classes() {
    // [1, 2, 5]: anchor-major rows.
    let transposed = vec![100.0, 100.0, 40.0, 60.0, 0.9, 104.0, 102.0, 40.0, 60.0, 0.8];
    let (_tensor, scale, pad_x, pad_y) =
        letterbox_to_tensor(&bgra_frame(640, 640, |_, _| [0, 0, 0, 255]), 640).expect("letterbox");
    assert_close(scale, 1.0, 1e-6);
    assert_eq!((pad_x, pad_y), (0, 0));
    let detections = decode_yolov8(
        &transposed,
        &[1, 2, 5],
        640,
        2.0,
        10,
        20,
        FRAME_W,
        FRAME_H,
        0.5,
        0.45,
    )
    .expect("decode works");
    assert_eq!(detections.len(), 1);
    close_detection(
        &detections[0],
        &Detection {
            class_id: 0,
            label: "target".into(),
            confidence: 0.9,
            x: 35.0,
            y: 25.0,
            w: 20.0,
            h: 30.0,
        },
    );

    // [1, 6, 2]: two classes. Anchor 0 is class 1 (0.9), anchor 1 is class 0 (0.95).
    // NMS is per class, so the two overlapping boxes do not suppress each other.
    let mut multi = vec![0f32; 12];
    // channels-first: channel c at c * 2 + anchor.
    for anchor in 0..2 {
        multi[0 * 2 + anchor] = if anchor == 0 { 100.0 } else { 104.0 };
        multi[1 * 2 + anchor] = 100.0;
        multi[2 * 2 + anchor] = 40.0;
        multi[3 * 2 + anchor] = 60.0;
    }
    multi[4 * 2 + 0] = 0.6; // class 0, anchor 0
    multi[5 * 2 + 0] = 0.9; // class 1, anchor 0 → best
    multi[4 * 2 + 1] = 0.95; // class 0, anchor 1 → best
    multi[5 * 2 + 1] = 0.1;
    let detections = decode_yolov8(
        &multi,
        &[1, 6, 2],
        640,
        2.0,
        10,
        20,
        FRAME_W,
        FRAME_H,
        0.5,
        0.45,
    )
    .expect("decode works");
    assert_eq!(
        detections.len(),
        2,
        "different classes never suppress each other"
    );
    assert_eq!(detections[0].class_id, 0);
    assert_eq!(detections[0].label, "target");
    assert_close(detections[0].confidence, 0.95, 1e-6);
    assert_eq!(detections[1].class_id, 1);
    assert_eq!(detections[1].label, "class_1");
    assert_close(detections[1].confidence, 0.9, 1e-6);

    // Same-class overlap with the higher score first → only one survives.
    let mut same_class = multi.clone();
    same_class[4 * 2 + 0] = 0.8; // class 0 anchor 0 = 0.8
    same_class[5 * 2 + 0] = 0.1;
    same_class[4 * 2 + 1] = 0.7; // class 0 anchor 1 = 0.7 (IoU ~0.77 > 0.45)
    same_class[5 * 2 + 1] = 0.1;
    let detections = decode_yolov8(
        &same_class,
        &[1, 6, 2],
        640,
        2.0,
        10,
        20,
        FRAME_W,
        FRAME_H,
        0.5,
        0.45,
    )
    .expect("decode works");
    assert_eq!(detections.len(), 1);
    assert_eq!(detections[0].class_id, 0);
    assert_close(detections[0].confidence, 0.8, 1e-6);
}

#[test]
fn decode_yolov8_clamps_boxes_drops_invalid_anchors_and_sorts_output() {
    // Frame 100x100, scale 1, no padding.
    // anchor 0: box centre (10, 10) size 40x40 → clamps to x 0..30, y 0..30.
    // anchor 1: box centre (80, 80) size 20x20 → x 70..90, y 70..90 (class 2).
    // anchor 2: box centre (50, 50) size 0 → dropped (empty box).
    // anchor 3: cx = NaN → dropped.
    // anchor 4: score below threshold → dropped.
    // anchor 5: box centre (50, 50) size 10x10, class 1, higher score than anchor 0.
    let classes = 3usize;
    let channels = 4 + classes; // 7
    let anchors = 8usize; // more anchors than channels → the layout is unambiguous
    let mut output = vec![0f32; channels * anchors];
    let mut set = |anchor: usize, channel: usize, value: f32| {
        output[channel * anchors + anchor] = value;
    };
    // Anchors 6 and 7 stay all-zero and are dropped by the confidence threshold.
    let rows: [(f32, f32, f32, f32, [f32; 3]); 6] = [
        (10.0, 10.0, 40.0, 40.0, [0.6, 0.0, 0.0]),
        (80.0, 80.0, 20.0, 20.0, [0.0, 0.0, 0.7]),
        (50.0, 50.0, 0.0, 10.0, [0.9, 0.0, 0.0]),
        (f32::NAN, 50.0, 10.0, 10.0, [0.9, 0.0, 0.0]),
        (50.0, 50.0, 10.0, 10.0, [0.2, 0.0, 0.0]),
        (50.0, 50.0, 10.0, 10.0, [0.0, 0.8, 0.0]),
    ];
    for (anchor, (cx, cy, w, h, scores)) in rows.iter().enumerate() {
        set(anchor, 0, *cx);
        set(anchor, 1, *cy);
        set(anchor, 2, *w);
        set(anchor, 3, *h);
        for (class_offset, score) in scores.iter().enumerate() {
            set(anchor, 4 + class_offset, *score);
        }
    }
    let detections = decode_yolov8(
        &output,
        &[1, channels, anchors],
        640,
        1.0,
        0,
        0,
        100,
        100,
        0.5,
        0.45,
    )
    .expect("decode works");
    assert_eq!(
        detections.len(),
        3,
        "only the valid anchors survive: {detections:?}"
    );
    // Sorted by confidence descending: 0.8 (class 1), 0.7 (class 2), 0.6 (class 0).
    assert_eq!(
        detections.iter().map(|d| d.class_id).collect::<Vec<_>>(),
        vec![1, 2, 0]
    );
    assert_eq!(detections[0].label, "class_1");
    assert_close(detections[0].x, 45.0, 1e-3);
    assert_close(detections[0].y, 45.0, 1e-3);
    assert_close(detections[0].w, 10.0, 1e-3);
    assert_close(detections[0].h, 10.0, 1e-3);
    assert_eq!(detections[1].label, "class_2");
    assert_close(detections[1].x, 70.0, 1e-3);
    assert_close(detections[1].y, 70.0, 1e-3);
    assert_close(detections[1].w, 20.0, 1e-3);
    assert_close(detections[1].h, 20.0, 1e-3);
    // The clamped box keeps only the visible part.
    assert_eq!(detections[2].label, "target");
    assert_close(detections[2].x, 0.0, 1e-3);
    assert_close(detections[2].y, 0.0, 1e-3);
    assert_close(detections[2].w, 30.0, 1e-3);
    assert_close(detections[2].h, 30.0, 1e-3);
}

#[test]
fn decode_yolov8_rejects_bad_arguments() {
    let output = two_anchor_channels_first();
    let cases: Vec<(Vec<usize>, ErrorCode, &str)> = vec![
        (vec![1, 5], ErrorCode::InvalidRequest, "dims"),
        (vec![2, 5, 2], ErrorCode::InvalidRequest, "dims"),
        (vec![5, 2], ErrorCode::InvalidRequest, "dims"),
        (vec![1, 4, 2], ErrorCode::InvalidRequest, "at least 5"),
        (vec![1, 5, 0], ErrorCode::InvalidRequest, "non-zero"),
    ];
    for (dims, code, needle) in cases {
        let error = decode_yolov8(&output, &dims, 640, 2.0, 0, 0, FRAME_W, FRAME_H, 0.5, 0.45)
            .expect_err("bad dims");
        assert_eq!(error.code, code, "dims {dims:?}");
        assert!(
            error.message.contains(needle),
            "dims {dims:?} message: {}",
            error.message
        );
    }
    // Wrong data length for the dims.
    let error = decode_yolov8(
        &output[..8],
        &[1, 5, 2],
        640,
        2.0,
        0,
        0,
        FRAME_W,
        FRAME_H,
        0.5,
        0.45,
    )
    .expect_err("short output");
    assert_eq!(error.code, ErrorCode::InvalidRequest);
    assert!(error.message.contains("dims"), "message: {}", error.message);

    // Bad scale / input size / frame / thresholds.
    assert_eq!(
        decode_yolov8(
            &output,
            &[1, 5, 2],
            640,
            0.0,
            0,
            0,
            FRAME_W,
            FRAME_H,
            0.5,
            0.45
        )
        .expect_err("scale 0")
        .code,
        ErrorCode::InvalidRequest
    );
    assert_eq!(
        decode_yolov8(
            &output,
            &[1, 5, 2],
            640,
            f32::NAN,
            0,
            0,
            FRAME_W,
            FRAME_H,
            0.5,
            0.45
        )
        .expect_err("NaN scale")
        .code,
        ErrorCode::InvalidRequest
    );
    assert_eq!(
        decode_yolov8(
            &output,
            &[1, 5, 2],
            0,
            2.0,
            0,
            0,
            FRAME_W,
            FRAME_H,
            0.5,
            0.45
        )
        .expect_err("input size 0")
        .code,
        ErrorCode::InvalidRequest
    );
    assert_eq!(
        decode_yolov8(&output, &[1, 5, 2], 640, 2.0, 0, 0, 0, FRAME_H, 0.5, 0.45)
            .expect_err("frame width 0")
            .code,
        ErrorCode::InvalidRequest
    );
    assert_eq!(
        decode_yolov8(&output, &[1, 5, 2], 640, 2.0, 0, 0, FRAME_W, 0, 0.5, 0.45)
            .expect_err("frame height 0")
            .code,
        ErrorCode::InvalidRequest
    );
    assert_eq!(
        decode_yolov8(
            &output,
            &[1, 5, 2],
            640,
            2.0,
            0,
            0,
            FRAME_W,
            FRAME_H,
            f32::NAN,
            0.45
        )
        .expect_err("NaN conf")
        .code,
        ErrorCode::InvalidRequest
    );
    assert_eq!(
        decode_yolov8(
            &output,
            &[1, 5, 2],
            640,
            2.0,
            0,
            0,
            FRAME_W,
            FRAME_H,
            0.5,
            f32::INFINITY
        )
        .expect_err("inf iou")
        .code,
        ErrorCode::InvalidRequest
    );

    // A model with many channels (YOLOv8 80 classes) still decodes; the
    // smaller dimension is chosen as the channel count.
    let channels = 84usize; // 4 box values + 80 classes
    let anchors = 100usize; // more anchors than channels, as in real YOLOv8 outputs
    let mut big = vec![0f32; channels * anchors];
    // anchor 3, class 7: box (100, 50, 20, 30), score 0.75.
    big[0 * anchors + 3] = 100.0;
    big[1 * anchors + 3] = 50.0;
    big[2 * anchors + 3] = 20.0;
    big[3 * anchors + 3] = 30.0;
    big[(4 + 7) * anchors + 3] = 0.75;
    let detections = decode_yolov8(
        &big,
        &[1, channels, anchors],
        640,
        1.0,
        0,
        0,
        400,
        300,
        0.5,
        0.45,
    )
    .expect("decode works");
    assert_eq!(detections.len(), 1);
    assert_eq!(detections[0].class_id, 7);
    assert_eq!(detections[0].label, "class_7");
    assert_close(detections[0].x, 90.0, 1e-3);
    assert_close(detections[0].y, 35.0, 1e-3);
    assert_close(detections[0].w, 20.0, 1e-3);
    assert_close(detections[0].h, 30.0, 1e-3);
}
