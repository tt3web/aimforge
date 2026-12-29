//! Tests for `scan`: value parsing/formatting, `first_scan` and `next_scan`.

mod common;

use std::cell::Cell;
use std::cmp::Ordering;

use aim_engine::{
    first_scan, next_scan, ErrorCode, ScanCandidate, ScanCompare, ScanOptions, ScanProgress,
    ScanValueType, VirtualProcess, SANDBOX_HEAP_BASE, SANDBOX_LOCAL_PLAYER, SANDBOX_MODULE_BASE,
    SANDBOX_MODULE_SIZE,
};
use common::MockReader;

fn addresses(candidates: &[ScanCandidate]) -> Vec<u64> {
    candidates
        .iter()
        .map(|candidate| candidate.address)
        .collect()
}

fn no_cancel() -> &'static dyn Fn() -> bool {
    &|| false
}

// ---------------------------------------------------------------------------
// Value types
// ---------------------------------------------------------------------------

#[test]
fn scan_value_type_parse_format_and_sizes() {
    assert_eq!(ScanValueType::I32.size(), 4);
    assert_eq!(ScanValueType::U32.size(), 4);
    assert_eq!(ScanValueType::I64.size(), 8);
    assert_eq!(ScanValueType::F32.size(), 4);
    assert_eq!(ScanValueType::F64.size(), 8);

    let needle = ScanValueType::I32.parse("100").expect("parse 100");
    assert_eq!(
        needle,
        [100, 0, 0, 0, 0, 0, 0, 0],
        "left-aligned little-endian, tail zeroed"
    );
    assert_eq!(ScanValueType::I32.format(&needle), "100");

    let negative = ScanValueType::I32.parse("-5").expect("parse -5");
    assert_eq!(negative, [0xFB, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0]);
    assert_eq!(ScanValueType::I32.format(&negative), "-5");
    assert_eq!(
        ScanValueType::I32.format(&[0xFB, 0xFF, 0xFF, 0xFF]),
        "-5",
        "short slices are zero-padded"
    );

    let hex = ScanValueType::I32.parse("0x10").expect("parse hex");
    assert_eq!(hex[0], 16);
    assert_eq!(
        ScanValueType::I32
            .parse("-0x10")
            .expect("parse negative hex")[0],
        0xF0
    );
    assert_eq!(
        ScanValueType::I32.format(&ScanValueType::I32.parse("-0x10").expect("parse")),
        "-16"
    );
    assert_eq!(
        ScanValueType::I32.parse("  42  ").expect("trims"),
        ScanValueType::I32.parse("42").expect("parse")
    );

    let u32_max = ScanValueType::U32.parse("4294967295").expect("u32 max");
    assert_eq!(&u32_max[..4], &[0xFF, 0xFF, 0xFF, 0xFF]);
    assert_eq!(ScanValueType::U32.format(&u32_max), "4294967295");
    assert_eq!(
        ScanValueType::U32.parse("0xFFFFFFFF").expect("hex u32 max"),
        u32_max
    );

    let i64_min = ScanValueType::I64
        .parse("-9223372036854775808")
        .expect("i64 min");
    assert_eq!(ScanValueType::I64.format(&i64_min), "-9223372036854775808");
    let i64_min_hex = ScanValueType::I64
        .parse("0x1122334455667788")
        .expect("hex i64");
    assert_eq!(
        ScanValueType::I64.format(&i64_min_hex),
        "1234605616436508552"
    );

    let f32_bytes = ScanValueType::F32.parse("12.5").expect("f32");
    assert_eq!(&f32_bytes[..4], &12.5f32.to_le_bytes());
    assert_eq!(ScanValueType::F32.format(&f32_bytes), "12.5");
    let f64_bytes = ScanValueType::F64.parse("1e3").expect("f64");
    assert_eq!(ScanValueType::F64.format(&f64_bytes), "1000");
    assert_eq!(
        ScanValueType::F32.format(&ScanValueType::F32.parse("-0.75").expect("f32")),
        "-0.75"
    );

    // Invalid values → InvalidRequest naming the type and the text.
    let error = ScanValueType::I32
        .parse("abc")
        .expect_err("abc is not a number");
    assert_eq!(error.code, ErrorCode::InvalidRequest);
    assert!(error.message.contains("i32"), "message: {}", error.message);
    assert!(
        error.message.contains("'abc'"),
        "message: {}",
        error.message
    );
    assert_eq!(
        ScanValueType::I32.parse("").expect_err("empty").code,
        ErrorCode::InvalidRequest
    );
    assert_eq!(
        ScanValueType::I32
            .parse("2147483648")
            .expect_err("i32 overflow")
            .code,
        ErrorCode::InvalidRequest
    );
    assert_eq!(
        ScanValueType::I32
            .parse("0x80000000")
            .expect_err("i32 hex overflow")
            .code,
        ErrorCode::InvalidRequest
    );
    assert_eq!(
        ScanValueType::U32
            .parse("-1")
            .expect_err("negative u32")
            .code,
        ErrorCode::InvalidRequest
    );
    assert_eq!(
        ScanValueType::U32
            .parse("4294967296")
            .expect_err("u32 overflow")
            .code,
        ErrorCode::InvalidRequest
    );
    assert_eq!(
        ScanValueType::I64
            .parse("9223372036854775808")
            .expect_err("i64 overflow")
            .code,
        ErrorCode::InvalidRequest
    );
    assert_eq!(
        ScanValueType::F32.parse("NaN").expect_err("NaN").code,
        ErrorCode::InvalidRequest
    );
    assert_eq!(
        ScanValueType::F32.parse("inf").expect_err("inf").code,
        ErrorCode::InvalidRequest
    );
    assert_eq!(
        ScanValueType::F64
            .parse("-infinity")
            .expect_err("-infinity")
            .code,
        ErrorCode::InvalidRequest
    );
    assert_eq!(
        ScanValueType::F32
            .parse("1e40")
            .expect_err("overflows f32")
            .code,
        ErrorCode::InvalidRequest,
        "1e40 is finite as f64 but infinite as f32"
    );
    assert_eq!(
        ScanValueType::F64
            .parse("1e400")
            .expect_err("overflows f64")
            .code,
        ErrorCode::InvalidRequest
    );
}

#[test]
fn scan_value_type_compare_orders_by_type() {
    let cmp = |value_type: ScanValueType, left: &str, right: &str| -> Ordering {
        let a = value_type.parse(left).expect("parse left");
        let b = value_type.parse(right).expect("parse right");
        value_type.cmp_values(&a, &b)
    };
    assert_eq!(cmp(ScanValueType::I32, "10", "20"), Ordering::Less);
    assert_eq!(cmp(ScanValueType::I32, "-5", "-10"), Ordering::Greater);
    assert_eq!(cmp(ScanValueType::I32, "7", "7"), Ordering::Equal);
    assert_eq!(cmp(ScanValueType::U32, "10", "4294967295"), Ordering::Less);
    assert_eq!(cmp(ScanValueType::I32, "-1", "1"), Ordering::Less);
    // Unsigned comparison: 0xFFFFFFFF is the largest u32, not -1.
    let unsigned = ScanValueType::U32.parse("4294967295").expect("u32 max");
    let zero = ScanValueType::U32.parse("0").expect("zero");
    assert_eq!(
        ScanValueType::U32.cmp_values(&unsigned, &zero),
        Ordering::Greater
    );
    assert_eq!(
        cmp(
            ScanValueType::I64,
            "-9223372036854775808",
            "9223372036854775807"
        ),
        Ordering::Less
    );
    assert_eq!(cmp(ScanValueType::F32, "1.0", "0.5"), Ordering::Greater);
    assert_eq!(cmp(ScanValueType::F32, "0.25", "0.25"), Ordering::Equal);
    assert_eq!(cmp(ScanValueType::F64, "-2.5", "-2.25"), Ordering::Less);
    assert_eq!(cmp(ScanValueType::F64, "1e300", "1e299"), Ordering::Greater);

    // NaN never compares equal to a real value, so it registers as a change.
    let mut nan_bytes = [0u8; 8];
    nan_bytes[..4].copy_from_slice(&f32::NAN.to_le_bytes());
    let one = ScanValueType::F32.parse("1.0").expect("parse");
    assert_ne!(
        ScanValueType::F32.cmp_values(&nan_bytes, &one),
        Ordering::Equal
    );
}

// ---------------------------------------------------------------------------
// first_scan / next_scan on a mock address space
// ---------------------------------------------------------------------------

fn mock_with_regions() -> MockReader {
    let mut reader = MockReader::new();
    // Writable private region.
    reader.add(0x1000_0000, 0x1000, true, true, "private");
    // Readable image region (not writable).
    reader.add(0x2000_0000, 0x1000, true, false, "image");
    // Unreadable region (never scanned).
    reader.add(0x3000_0000, 0x1000, false, false, "private");
    reader
}

#[test]
fn first_scan_finds_aligned_matches_in_eligible_regions() {
    let mut reader = mock_with_regions();
    reader.write_i32(0x1000_0100, 1337);
    reader.write_i32(0x1000_0104, 1337);
    reader.write_i32(0x1000_0202, 1337); // 2-aligned only (unaligned for alignment 4)
    reader.write_i32(0x2000_0010, 1337); // non-writable region
    reader.write_i32(0x3000_0010, 1337); // unreadable region

    let needle = ScanValueType::I32.parse("1337").expect("parse");
    let opts = ScanOptions {
        alignment: 4,
        ..Default::default()
    };
    let mut progress: Vec<ScanProgress> = Vec::new();
    let found = first_scan(
        &reader,
        &needle,
        ScanValueType::I32,
        &opts,
        no_cancel(),
        &mut |snapshot| progress.push(snapshot),
    )
    .expect("scan");
    assert_eq!(addresses(&found), vec![0x1000_0100, 0x1000_0104]);
    for candidate in &found {
        assert_eq!(candidate.previous, needle);
        assert_eq!(candidate.current, needle);
    }
    assert!(!progress.is_empty(), "progress must be reported");
    assert_eq!(
        progress[0].total_bytes, 0x1000,
        "only readable+writable regions count"
    );
    assert_eq!(progress[0].candidates, 0);
    assert_eq!(progress.last().expect("progress").scanned_bytes, 0x1000);
    assert_eq!(progress.last().expect("progress").candidates, 2);

    // alignment 1 also finds the unaligned value.
    let opts = ScanOptions {
        alignment: 1,
        ..Default::default()
    };
    let found = first_scan(
        &reader,
        &needle,
        ScanValueType::I32,
        &opts,
        no_cancel(),
        &mut |_| {},
    )
    .expect("scan");
    assert_eq!(
        addresses(&found),
        vec![0x1000_0100, 0x1000_0104, 0x1000_0202]
    );

    // writable_only=false also scans the readable image region.
    let opts = ScanOptions {
        alignment: 4,
        writable_only: false,
        ..Default::default()
    };
    let mut last = ScanProgress {
        scanned_bytes: 0,
        total_bytes: 0,
        candidates: 0,
    };
    let found = first_scan(
        &reader,
        &needle,
        ScanValueType::I32,
        &opts,
        no_cancel(),
        &mut |snapshot| last = snapshot,
    )
    .expect("scan");
    assert_eq!(
        addresses(&found),
        vec![0x1000_0100, 0x1000_0104, 0x2000_0010]
    );
    assert_eq!(last.total_bytes, 0x2000);
    assert_eq!(last.scanned_bytes, 0x2000);

    // Invalid alignment → InvalidRequest.
    let opts = ScanOptions {
        alignment: 3,
        ..Default::default()
    };
    let error = first_scan(
        &reader,
        &needle,
        ScanValueType::I32,
        &opts,
        no_cancel(),
        &mut |_| {},
    )
    .expect_err("bad alignment");
    assert_eq!(error.code, ErrorCode::InvalidRequest);
    assert!(
        error.message.contains("alignment 3"),
        "message: {}",
        error.message
    );

    // max_results 0 yields nothing.
    let opts = ScanOptions {
        alignment: 4,
        max_results: 0,
        ..Default::default()
    };
    let found = first_scan(
        &reader,
        &needle,
        ScanValueType::I32,
        &opts,
        no_cancel(),
        &mut |_| {},
    )
    .expect("scan");
    assert!(found.is_empty());
}

#[test]
fn first_scan_on_virtual_process_finds_the_local_player_health() {
    let mut process = VirtualProcess::new();
    process.step(1200.0);
    let needle = ScanValueType::I32.parse("100").expect("parse");
    let opts = ScanOptions {
        alignment: 4,
        ..Default::default()
    };
    let found = first_scan(
        &process,
        &needle,
        ScanValueType::I32,
        &opts,
        no_cancel(),
        &mut |_| {},
    )
    .expect("scan");
    assert!(
        found
            .iter()
            .any(|candidate| candidate.address == SANDBOX_LOCAL_PLAYER),
        "local player health 100 must be found"
    );
    for candidate in &found {
        assert_eq!(candidate.address % 4, 0, "every candidate is 4-aligned");
        let in_module = candidate.address >= SANDBOX_MODULE_BASE
            && candidate.address < SANDBOX_MODULE_BASE + SANDBOX_MODULE_SIZE;
        let in_heap = candidate.address >= SANDBOX_HEAP_BASE
            && candidate.address < SANDBOX_HEAP_BASE + 0x20_0000;
        assert!(
            in_module || in_heap,
            "candidate 0x{:X} outside the sandbox",
            candidate.address
        );
    }
}

#[test]
fn first_scan_stops_at_max_results_max_region_size_and_max_bytes() {
    // 10 matches spaced 8 bytes apart → max_results 3 keeps the first 3.
    let mut reader = MockReader::new();
    reader.add(0x1000_0000, 0x1000, true, true, "private");
    for index in 0..10u64 {
        reader.write_i32(0x1000_0000 + index * 8, 5);
    }
    let needle = ScanValueType::I32.parse("5").expect("parse");
    let opts = ScanOptions {
        alignment: 4,
        max_results: 3,
        ..Default::default()
    };
    let found = first_scan(
        &reader,
        &needle,
        ScanValueType::I32,
        &opts,
        no_cancel(),
        &mut |_| {},
    )
    .expect("scan");
    assert_eq!(
        addresses(&found),
        vec![0x1000_0000, 0x1000_0008, 0x1000_0010]
    );

    // A region bigger than max_region_size is skipped but still counted in total_bytes.
    let mut reader = MockReader::new();
    reader.add(0x1000_0000, 0x1000, true, true, "private");
    reader.add(0x2000_0000, 0x20_0000, true, true, "private");
    reader.write_i32(0x1000_0010, 9);
    reader.write_i32(0x2000_0010, 9);
    let needle = ScanValueType::I32.parse("9").expect("parse");
    let opts = ScanOptions {
        alignment: 4,
        max_region_size: 0x10_0000,
        ..Default::default()
    };
    let mut last = ScanProgress {
        scanned_bytes: 0,
        total_bytes: 0,
        candidates: 0,
    };
    let found = first_scan(
        &reader,
        &needle,
        ScanValueType::I32,
        &opts,
        no_cancel(),
        &mut |snapshot| last = snapshot,
    )
    .expect("scan");
    assert_eq!(
        addresses(&found),
        vec![0x1000_0010],
        "the oversized region is skipped"
    );
    assert_eq!(
        last.total_bytes,
        0x1000 + 0x20_0000,
        "skipped regions still count towards total_bytes"
    );
    assert_eq!(last.scanned_bytes, 0x1000);

    // max_bytes_scanned cuts the scan at the byte budget: the value at +0x900 is never reached.
    let mut reader = MockReader::new();
    reader.add(0x1000_0000, 0x1000, true, true, "private");
    reader.write_i32(0x1000_0010, 11);
    reader.write_i32(0x1000_0900, 11);
    let needle = ScanValueType::I32.parse("11").expect("parse");
    let opts = ScanOptions {
        alignment: 4,
        max_bytes_scanned: 0x800,
        ..Default::default()
    };
    let found = first_scan(
        &reader,
        &needle,
        ScanValueType::I32,
        &opts,
        no_cancel(),
        &mut |_| {},
    )
    .expect("scan");
    assert_eq!(addresses(&found), vec![0x1000_0010]);
}

#[test]
fn first_scan_finds_values_across_chunk_boundaries_and_handles_cancel() {
    // 2 MiB region → two chunks; the value starts 4 bytes before the 1 MiB boundary.
    let mut reader = MockReader::new();
    reader.add(0x1000_0000, 0x20_0000, true, true, "private");
    let address = 0x1000_0000 + 0x10_0000 - 4;
    reader.write_i64(address, 0x1122_3344_5566_7788);
    let needle = ScanValueType::I64
        .parse("0x1122334455667788")
        .expect("parse");
    let opts = ScanOptions {
        alignment: 4,
        ..Default::default()
    };
    let found = first_scan(
        &reader,
        &needle,
        ScanValueType::I64,
        &opts,
        no_cancel(),
        &mut |_| {},
    )
    .expect("scan");
    assert!(
        found.iter().any(|candidate| candidate.address == address),
        "value crossing the chunk boundary must be found"
    );
    assert_eq!(found.len(), 1);

    // Cancel after the first progress callback returns a partial result: one
    // matching region is scanned, the following two are not.
    let mut reader = MockReader::new();
    for index in 0..3u64 {
        let base = 0x1000_0000 + index * 0x10_0000;
        reader.add(base, 0x10_0000, true, true, "private");
        reader.write_i32(base + 0x100, 7);
    }
    let needle = ScanValueType::I32.parse("7").expect("parse");
    let opts = ScanOptions {
        alignment: 4,
        ..Default::default()
    };
    let calls = Cell::new(0usize);
    let found = first_scan(
        &reader,
        &needle,
        ScanValueType::I32,
        &opts,
        &|| calls.get() >= 2,
        &mut |_| calls.set(calls.get() + 1),
    )
    .expect("cancelled scan is not an error");
    assert_eq!(
        addresses(&found),
        vec![0x1000_0100],
        "only the first region was scanned before cancel"
    );
    assert!(calls.get() >= 2);
}

#[test]
fn next_scan_applies_every_compare_mode_and_promotes_current_to_previous() {
    let mut reader = MockReader::new();
    reader.add(0x1000_0000, 0x1000, true, true, "private");
    let base = 0x1000_0000u64;
    for index in 0..4u64 {
        reader.write_i32(base + index * 4, 50);
    }
    let needle = ScanValueType::I32.parse("50").expect("parse");
    let opts = ScanOptions {
        alignment: 4,
        ..Default::default()
    };
    let first = first_scan(
        &reader,
        &needle,
        ScanValueType::I32,
        &opts,
        no_cancel(),
        &mut |_| {},
    )
    .expect("first scan");
    assert_eq!(addresses(&first), vec![base, base + 4, base + 8, base + 12]);

    // New values: 60, 60, 40, 50 (unchanged).
    reader.write_i32(base, 60);
    reader.write_i32(base + 4, 60);
    reader.write_i32(base + 8, 40);

    let changed = next_scan(
        &reader,
        first.clone(),
        ScanValueType::I32,
        ScanCompare::Changed,
        None,
        no_cancel(),
    );
    assert_eq!(addresses(&changed), vec![base, base + 4, base + 8]);
    for candidate in &changed {
        assert_eq!(
            &candidate.previous[..4],
            &50i32.to_le_bytes(),
            "previous is the old current"
        );
        let expected = if candidate.address == base + 8 {
            40i32
        } else {
            60i32
        };
        assert_eq!(
            &candidate.current[..4],
            &expected.to_le_bytes(),
            "current is the freshly read value"
        );
        assert_eq!(&candidate.current[4..], &[0, 0, 0, 0], "tail stays zero");
    }

    let unchanged = next_scan(
        &reader,
        first.clone(),
        ScanValueType::I32,
        ScanCompare::Unchanged,
        None,
        no_cancel(),
    );
    assert_eq!(addresses(&unchanged), vec![base + 12]);

    let increased = next_scan(
        &reader,
        first.clone(),
        ScanValueType::I32,
        ScanCompare::Increased,
        None,
        no_cancel(),
    );
    assert_eq!(addresses(&increased), vec![base, base + 4]);

    let decreased = next_scan(
        &reader,
        first.clone(),
        ScanValueType::I32,
        ScanCompare::Decreased,
        None,
        no_cancel(),
    );
    assert_eq!(addresses(&decreased), vec![base + 8]);

    let sixty = ScanValueType::I32.parse("60").expect("parse");
    let exact = next_scan(
        &reader,
        first.clone(),
        ScanValueType::I32,
        ScanCompare::Exact,
        Some(&sixty),
        no_cancel(),
    );
    assert_eq!(addresses(&exact), vec![base, base + 4]);
    assert_eq!(&exact[0].current[..4], &60i32.to_le_bytes());
    assert!(
        next_scan(
            &reader,
            first.clone(),
            ScanValueType::I32,
            ScanCompare::Exact,
            None,
            no_cancel()
        )
        .is_empty(),
        "Exact without a needle keeps nothing"
    );

    // Second round on the Changed result: `previous` is now the value from
    // that scan (60 / 60 / 40).
    reader.write_i32(base + 4, 55);
    reader.write_i32(base + 8, 41);
    let unchanged_again = next_scan(
        &reader,
        changed.clone(),
        ScanValueType::I32,
        ScanCompare::Unchanged,
        None,
        no_cancel(),
    );
    assert_eq!(
        addresses(&unchanged_again),
        vec![base],
        "only the 60 → 60 address stays unchanged"
    );
    let decreased_again = next_scan(
        &reader,
        changed.clone(),
        ScanValueType::I32,
        ScanCompare::Decreased,
        None,
        no_cancel(),
    );
    assert_eq!(
        addresses(&decreased_again),
        vec![base + 4],
        "60→55 is a decrease (40→41 is an increase, 60→60 unchanged)"
    );
    let increased_again = next_scan(
        &reader,
        changed.clone(),
        ScanValueType::I32,
        ScanCompare::Increased,
        None,
        no_cancel(),
    );
    assert_eq!(
        addresses(&increased_again),
        vec![base + 8],
        "40→41 is an increase"
    );

    // Unreadable candidates are dropped silently.
    let mut candidates = first.clone();
    candidates.push(ScanCandidate {
        address: 0x9000_0000,
        previous: needle,
        current: needle,
    });
    let kept = next_scan(
        &reader,
        candidates,
        ScanValueType::I32,
        ScanCompare::Changed,
        None,
        no_cancel(),
    );
    assert!(kept
        .iter()
        .all(|candidate| candidate.address != 0x9000_0000));
    assert_eq!(kept.len(), 3);

    // Cancelling next_scan returns an empty result.
    let cancelled = next_scan(
        &reader,
        first.clone(),
        ScanValueType::I32,
        ScanCompare::Changed,
        None,
        &|| true,
    );
    assert!(cancelled.is_empty());
    assert!(next_scan(
        &reader,
        Vec::new(),
        ScanValueType::I32,
        ScanCompare::Changed,
        None,
        no_cancel()
    )
    .is_empty());
}

#[test]
fn next_scan_handles_floats_through_their_bytes() {
    let mut reader = MockReader::new();
    reader.add(0x1000_0000, 0x1000, true, true, "private");
    let base = 0x1000_0000u64;
    reader.write_f32(base, 1.5);
    reader.write_f32(base + 4, 1.5);
    let needle = ScanValueType::F32.parse("1.5").expect("parse");
    let opts = ScanOptions {
        alignment: 4,
        ..Default::default()
    };
    let first = first_scan(
        &reader,
        &needle,
        ScanValueType::F32,
        &opts,
        no_cancel(),
        &mut |_| {},
    )
    .expect("scan");
    assert_eq!(addresses(&first), vec![base, base + 4]);

    reader.write_f32(base, 1.75);
    reader.write_f32(base + 4, 1.25);
    let increased = next_scan(
        &reader,
        first.clone(),
        ScanValueType::F32,
        ScanCompare::Increased,
        None,
        no_cancel(),
    );
    assert_eq!(addresses(&increased), vec![base]);
    let decreased = next_scan(
        &reader,
        first.clone(),
        ScanValueType::F32,
        ScanCompare::Decreased,
        None,
        no_cancel(),
    );
    assert_eq!(addresses(&decreased), vec![base + 4]);
    let exact_needle = ScanValueType::F32.parse("1.25").expect("parse");
    let exact = next_scan(
        &reader,
        first,
        ScanValueType::F32,
        ScanCompare::Exact,
        Some(&exact_needle),
        no_cancel(),
    );
    assert_eq!(addresses(&exact), vec![base + 4]);
}
