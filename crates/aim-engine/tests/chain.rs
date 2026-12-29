//! Tests for `chain`: pointer-chain walking over a mock [`MemoryReader`].

mod common;

use aim_engine::{
    add_offset, is_canonical_user, resolve_chain, ChainRole, ChainStep, ErrorCode, MemoryReader,
    PointerChain,
};
use common::MockReader;

const CODE_BASE: u64 = 0x10_0000;
const CODE_SIZE: u64 = 0x1000;
const HEAP_BASE: u64 = 0x20_0000;
const HEAP_SIZE: u64 = 0x1000;

fn reader() -> MockReader {
    let mut reader = MockReader::new();
    reader.add(CODE_BASE, CODE_SIZE, true, true, "image");
    reader.add(HEAP_BASE, HEAP_SIZE, true, true, "private");
    reader
}

fn chain(label: &str, base_offset: i64, steps: Vec<ChainStep>) -> PointerChain {
    PointerChain {
        id: "chain_test".to_string(),
        role: ChainRole::Custom,
        label: label.to_string(),
        signature_id: "sig_test".to_string(),
        base_offset,
        steps,
        count_offset: None,
        max_slots: None,
    }
}

fn deref(offset: i64) -> ChainStep {
    ChainStep {
        offset,
        deref: true,
    }
}

fn plain(offset: i64) -> ChainStep {
    ChainStep {
        offset,
        deref: false,
    }
}

#[test]
fn canonical_user_address_range() {
    assert!(!is_canonical_user(0));
    assert!(!is_canonical_user(0xFFFF));
    assert!(is_canonical_user(0x1_0000));
    assert!(is_canonical_user(0x0000_7FFF_FFFF_FFFF));
    assert!(!is_canonical_user(0x0000_8000_0000_0000));
    assert!(!is_canonical_user(u64::MAX));

    assert_eq!(add_offset(0x1_0000, -1), Some(0xFFFF));
    assert_eq!(add_offset(0x10, -0x20), None);
    assert_eq!(add_offset(u64::MAX, 1), None);
    assert_eq!(add_offset(0x100, 0x100), Some(0x200));
}

#[test]
fn chain_walks_pointer_table_and_records_hops() {
    let mut reader = reader();
    // code+0x10 → heap+0x20 (slot 1) → heap+0x100 (slot 2) → final heap+0xFC
    reader.write_u64(CODE_BASE + 0x10, HEAP_BASE + 0x20);
    reader.write_u64(HEAP_BASE + 0x20, HEAP_BASE + 0x100);

    let pointer_chain = chain("Entity list", 0x10, vec![deref(0), deref(-0x8), plain(0x4)]);
    let trace = resolve_chain(&reader, CODE_BASE, &pointer_chain).expect("chain resolves");
    assert_eq!(
        trace.hops,
        vec![HEAP_BASE + 0x20, HEAP_BASE + 0xF8, HEAP_BASE + 0xFC]
    );
    assert_eq!(trace.address, HEAP_BASE + 0xFC);
    // The final address is 8-byte readable.
    assert!(reader.is_readable(trace.address, 8));
}

#[test]
fn empty_steps_chain_uses_base_offset() {
    let reader = reader();
    // Negative base offset that stays inside the code region.
    let pointer_chain = chain("View matrix", -0x8, Vec::new());
    let trace =
        resolve_chain(&reader, CODE_BASE + 0x8, &pointer_chain).expect("empty chain resolves");
    assert_eq!(trace.address, CODE_BASE);
    assert!(trace.hops.is_empty());

    // Empty chain landing in unmapped memory → ChainUnreadable.
    let error = resolve_chain(
        &reader,
        CODE_BASE,
        &chain("View matrix", 0x9000, Vec::new()),
    )
    .expect_err("unmapped");
    assert_eq!(error.code, ErrorCode::ChainUnreadable);
    assert!(
        error.message.contains("chain 'View matrix'"),
        "message: {}",
        error.message
    );
    assert!(error.message.contains("0x"), "message: {}", error.message);
}

#[test]
fn invalid_base_offset_names_chain_label() {
    let reader = reader();
    let error = resolve_chain(&reader, 0x10, &chain("Entity list", -0x20, Vec::new()))
        .expect_err("negative base");
    assert_eq!(error.code, ErrorCode::ChainInvalidBase);
    assert!(
        error.message.contains("chain 'Entity list'"),
        "message: {}",
        error.message
    );

    let error = resolve_chain(&reader, 0x10, &chain("Entity list", i64::MAX, Vec::new()))
        .expect_err("overflowing base");
    assert_eq!(error.code, ErrorCode::ChainInvalidBase);
    assert!(
        error.message.contains("chain 'Entity list'"),
        "message: {}",
        error.message
    );

    // A non-canonical signature address is rejected even with a zero offset.
    let error = resolve_chain(
        &reader,
        0xFFFF_8000_0000_0000,
        &chain("Local player", 0, Vec::new()),
    )
    .expect_err("kernel base");
    assert_eq!(error.code, ErrorCode::ChainInvalidBase);
    assert!(
        error.message.contains("chain 'Local player'"),
        "message: {}",
        error.message
    );
}

#[test]
fn null_and_unreadable_pointers_name_chain_and_step() {
    let mut reader = reader();
    reader.write_u64(CODE_BASE + 0x10, 0); // null pointer at step 1
    let error = resolve_chain(
        &reader,
        CODE_BASE,
        &chain("Entity list", 0x10, vec![deref(0)]),
    )
    .expect_err("null pointer");
    assert_eq!(error.code, ErrorCode::ChainInvalidPointer);
    assert!(
        error.message.contains("chain 'Entity list' step 1"),
        "message: {}",
        error.message
    );
    assert!(error.message.contains("0x0"), "message: {}", error.message);
    assert!(
        error.message.contains("is not a user-mode address"),
        "message: {}",
        error.message
    );

    // Step 1 is fine, but its offset lands on an unmapped address → the
    // dereference at step 2 is not readable.
    reader.write_u64(CODE_BASE + 0x10, HEAP_BASE + 0x20);
    let unmapped = 0x40_0000u64;
    let land_on_unmapped = (unmapped - (HEAP_BASE + 0x20)) as i64;
    let error = resolve_chain(
        &reader,
        CODE_BASE,
        &chain("Entity list", 0x10, vec![deref(land_on_unmapped), deref(0)]),
    )
    .expect_err("unreadable pointer");
    assert_eq!(error.code, ErrorCode::ChainInvalidPointer);
    assert!(
        error.message.contains("chain 'Entity list' step 2"),
        "message: {}",
        error.message
    );
    assert!(
        error.message.contains("pointer 0x400000 is not readable"),
        "message: {}",
        error.message
    );

    // The very first pointer itself is unreadable (the slot address is unmapped).
    let error = resolve_chain(
        &reader,
        CODE_BASE,
        &chain("Entity list", 0x20_0000, vec![deref(0)]),
    )
    .expect_err("base unreadable");
    assert_eq!(error.code, ErrorCode::ChainInvalidPointer);
    assert!(
        error.message.contains("chain 'Entity list' step 1"),
        "message: {}",
        error.message
    );
    assert!(
        error.message.contains("is not readable"),
        "message: {}",
        error.message
    );
}

#[test]
fn step_offset_overflow_is_invalid_pointer() {
    let mut reader = reader();
    // Pointer is canonical but adding the offset leaves user space.
    reader.write_u64(CODE_BASE + 0x10, 0x0000_7FFF_FFFF_FFF0);
    let error = resolve_chain(&reader, CODE_BASE, &chain("Deep", 0x10, vec![deref(0x100)]))
        .expect_err("leaves user space");
    assert_eq!(error.code, ErrorCode::ChainInvalidPointer);
    assert!(
        error.message.contains("chain 'Deep' step 1"),
        "message: {}",
        error.message
    );
    assert!(
        error.message.contains("is not a user-mode address"),
        "message: {}",
        error.message
    );

    // Plain (non-deref) step that leaves user space.
    let error = resolve_chain(
        &reader,
        0x0000_7FFF_FFFF_F000,
        &chain("Plain", 0, vec![plain(0x1000)]),
    )
    .expect_err("leaves user space");
    assert_eq!(error.code, ErrorCode::ChainInvalidPointer);
    assert!(
        error.message.contains("chain 'Plain' step 1"),
        "message: {}",
        error.message
    );
    assert!(
        error.message.contains("is not a user-mode address"),
        "message: {}",
        error.message
    );
}

#[test]
fn unreadable_final_address_is_chain_unreadable() {
    let mut reader = reader();
    reader.write_u64(CODE_BASE + 0x10, HEAP_BASE + 0x20);
    // Final add lands on the last 4 bytes of the heap region: readable for 4
    // bytes but not for the 8-byte readability check.
    let pointer_chain = chain(
        "Entity list",
        0x10,
        vec![deref(0x20), plain(HEAP_SIZE as i64 - 0x24)],
    );
    let error = resolve_chain(&reader, CODE_BASE, &pointer_chain).expect_err("final unreadable");
    assert_eq!(error.code, ErrorCode::ChainUnreadable);
    assert!(
        error
            .message
            .contains("chain 'Entity list' resolved to unreadable address"),
        "message: {}",
        error.message
    );
    assert!(error.message.contains("0x"), "message: {}", error.message);
}
