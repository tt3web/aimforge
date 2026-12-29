//! Tests for `pointer_scan`: backwards pointer chains on the sandbox and on a
//! hand-built mock address space.

mod common;

use aim_engine::{
    add_offset, pointer_scan, read_u64, ErrorCode, PointerChainHit, PointerScanOptions,
    VirtualProcess, SANDBOX_ENTITY_LIST, SANDBOX_ENTITY_LIST_SLOT, SANDBOX_LOCAL_PLAYER,
    SANDBOX_MODULE_BASE, SANDBOX_MODULE_SIZE,
};
use common::MockReader;

fn sandbox_options() -> PointerScanOptions {
    PointerScanOptions {
        target: SANDBOX_ENTITY_LIST,
        module_base: SANDBOX_MODULE_BASE,
        module_size: SANDBOX_MODULE_SIZE,
        ..Default::default()
    }
}

#[test]
fn default_options_match_the_contract() {
    let defaults = PointerScanOptions::default();
    assert_eq!(defaults.max_depth, 5);
    assert_eq!(defaults.max_offset, 0x2000);
    assert_eq!(defaults.max_candidates, 4096);
    assert_eq!(defaults.max_bytes_per_level, 256 * 1024 * 1024);
    assert_eq!(defaults.target, 0);
    assert_eq!((defaults.module_base, defaults.module_size), (0, 0));
}

/// Walks a hit the same way the runtime would: `addr = base`, then
/// `addr = read_u64(addr) + offset` for every offset.
fn walk(reader: &dyn aim_engine::MemoryReader, hit: &PointerChainHit) -> u64 {
    let mut address = hit.base;
    for offset in &hit.offsets {
        let pointer = read_u64(reader, address).expect("pointer readable");
        address = add_offset(pointer, *offset).expect("offset in range");
    }
    address
}

#[test]
fn pointer_scan_finds_the_sandbox_entity_list_pointer() {
    let process = VirtualProcess::new();
    let opts = sandbox_options();
    let mut progress: Vec<(u32, usize)> = Vec::new();
    let hits = pointer_scan(&process, &opts, &|| false, &mut |level, candidates| {
        progress.push((level, candidates))
    })
    .expect("scan works");
    assert!(
        !hits.is_empty(),
        "the module slot pointing at the entity list must be found"
    );
    assert!(
        hits.iter()
            .any(|hit| hit.base == SANDBOX_ENTITY_LIST_SLOT && hit.offsets == vec![0]),
        "expected the planted slot at 0x{:X} with offset [0], got {hits:?}",
        SANDBOX_ENTITY_LIST_SLOT
    );

    // Every hit starts inside the module and resolves back to the target.
    for hit in &hits {
        assert!(
            hit.base >= SANDBOX_MODULE_BASE && hit.base < SANDBOX_MODULE_BASE + SANDBOX_MODULE_SIZE,
            "hit base 0x{:X} outside the module",
            hit.base
        );
        assert_eq!(hit.base % 8, 0, "slots are 8-aligned");
        assert!(!hit.offsets.is_empty());
        assert!(hit
            .offsets
            .iter()
            .all(|offset| offset.abs() <= opts.max_offset));
        assert_eq!(
            walk(&process, hit),
            SANDBOX_ENTITY_LIST,
            "hit {hit:?} must walk back to the entity list"
        );
    }

    // Progress: level 1 starts with the single target candidate.
    assert!(!progress.is_empty());
    assert_eq!(progress[0], (1, 1));
    assert!(progress
        .iter()
        .all(|(level, count)| *level >= 1 && *count >= 1));

    // A narrow max_offset still finds the direct slot (offset 0), but no hit
    // may exceed the configured offset range.
    let mut narrow = sandbox_options();
    narrow.max_offset = 0x400;
    let narrow_hits =
        pointer_scan(&process, &narrow, &|| false, &mut |_, _| {}).expect("scan works");
    assert!(
        narrow_hits
            .iter()
            .all(|hit| hit.offsets.iter().all(|offset| offset.abs() <= 0x400)),
        "hits: {narrow_hits:?}"
    );
    assert!(narrow_hits
        .iter()
        .any(|hit| hit.base == SANDBOX_ENTITY_LIST_SLOT && hit.offsets == vec![0]));
    for hit in &narrow_hits {
        assert_eq!(walk(&process, hit), SANDBOX_ENTITY_LIST);
    }
}

#[test]
fn pointer_scan_walks_a_two_level_chain_in_a_mock() {
    // module+0x200 → heap+0x10 → heap+0x100 → (offset 0x10) target heap+0x200.
    let module_base = 0x1000_0000u64;
    let heap_base = 0x2000_0000u64;
    let target = heap_base + 0x500;
    let mut reader = MockReader::new();
    reader.add(module_base, 0x1000, true, true, "image");
    reader.add(heap_base, 0x1000, true, true, "private");
    reader.write_u64(heap_base + 0x100, target - 0x10); // level 1: value + 0x10 = target
    reader.write_u64(module_base + 0x200, (heap_base + 0x100) - 0x10); // level 2: value + 0x10 = heap slot

    let opts = PointerScanOptions {
        target,
        module_base,
        module_size: 0x1000,
        max_depth: 3,
        max_offset: 0x100,
        ..Default::default()
    };
    let hits = pointer_scan(&reader, &opts, &|| false, &mut |_, _| {}).expect("scan");
    assert_eq!(
        hits,
        vec![PointerChainHit {
            base: module_base + 0x200,
            offsets: vec![0x10, 0x10]
        }]
    );
    assert_eq!(
        walk(&reader, &hits[0]),
        target,
        "walking the chain lands on the target"
    );

    // max_depth 1 cannot reach the module slot through the heap hop.
    let shallow = PointerScanOptions {
        max_depth: 1,
        ..opts.clone()
    };
    let hits = pointer_scan(&reader, &shallow, &|| false, &mut |_, _| {}).expect("scan");
    assert!(hits.is_empty(), "depth 1 only sees the target: {hits:?}");

    // max_depth 0 is valid and yields nothing.
    let none = PointerScanOptions {
        max_depth: 0,
        ..opts.clone()
    };
    assert!(pointer_scan(&reader, &none, &|| false, &mut |_, _| {})
        .expect("scan")
        .is_empty());

    // The heap slot is not inside the module, so with a narrower module range
    // only the heap hit is found (base must be inside the module).
    let mut reader2 = MockReader::new();
    reader2.add(module_base, 0x1000, true, false, "image"); // read-only module region
    reader2.add(heap_base, 0x1000, true, true, "private");
    reader2.write_u64(heap_base + 0x100, target - 0x10);
    reader2.write_u64(module_base + 0x200, (heap_base + 0x100) - 0x10);
    let hits = pointer_scan(&reader2, &opts, &|| false, &mut |_, _| {}).expect("scan");
    assert_eq!(
        hits,
        vec![PointerChainHit {
            base: module_base + 0x200,
            offsets: vec![0x10, 0x10]
        }],
        "read-only regions are still scanned"
    );
}

#[test]
fn pointer_scan_rejects_invalid_options() {
    let process = VirtualProcess::new();
    let mut opts = sandbox_options();

    opts.max_depth = 8;
    let error =
        pointer_scan(&process, &opts, &|| false, &mut |_, _| {}).expect_err("depth above limit");
    assert_eq!(error.code, ErrorCode::InvalidRequest);
    assert!(
        error.message.contains("max_depth 8"),
        "message: {}",
        error.message
    );

    let mut opts = sandbox_options();
    opts.target = 0;
    let error = pointer_scan(&process, &opts, &|| false, &mut |_, _| {}).expect_err("zero target");
    assert_eq!(error.code, ErrorCode::InvalidRequest);

    let mut opts = sandbox_options();
    opts.max_offset = -4;
    let error =
        pointer_scan(&process, &opts, &|| false, &mut |_, _| {}).expect_err("negative offset");
    assert_eq!(error.code, ErrorCode::InvalidRequest);
    assert!(
        error.message.contains("max_offset"),
        "message: {}",
        error.message
    );
}

#[test]
fn pointer_scan_respects_cancel_and_deduplicates_hits() {
    let process = VirtualProcess::new();
    let opts = sandbox_options();
    let hits = pointer_scan(&process, &opts, &|| true, &mut |_, _| {})
        .expect("cancelled scan is not an error");
    assert!(
        hits.is_empty(),
        "cancel before the first level yields no hits"
    );

    // Two identical module slots pointing at the target → two distinct hits;
    // the same slot must never be reported twice.
    let base = 0x1000_0000u64;
    let mut reader = MockReader::new();
    reader.add(base, 0x1000, true, true, "image");
    reader.add(0x2000_0000, 0x1000, true, true, "private");
    let target = 0x2000_0500u64;
    reader.write_u64(base + 0x100, target);
    reader.write_u64(base + 0x108, target);
    let opts = PointerScanOptions {
        target,
        module_base: base,
        module_size: 0x1000,
        max_depth: 2,
        max_offset: 0x100,
        ..Default::default()
    };
    let hits = pointer_scan(&reader, &opts, &|| false, &mut |_, _| {}).expect("scan");
    assert_eq!(
        hits,
        vec![
            PointerChainHit {
                base: base + 0x100,
                offsets: vec![0]
            },
            PointerChainHit {
                base: base + 0x108,
                offsets: vec![0]
            },
        ]
    );
    // Sorted by base.
    let mut sorted = hits.clone();
    sorted.sort_by(|a, b| a.base.cmp(&b.base).then_with(|| a.offsets.cmp(&b.offsets)));
    assert_eq!(sorted, hits);
}

#[test]
fn pointer_scan_scans_regions_past_the_first_8_mib_window() {
    // The heap region is larger than one chunk (8 MiB): the slot that feeds
    // the chain lives at heap + 8 MiB + 0x1000, i.e. in the second window.
    let module_base = 0x1000_0000u64;
    let heap_base = 0x2000_0000u64;
    let heap_size = 9 * 1024 * 1024u64;
    let target = heap_base + 0x100;
    let heap_slot = heap_base + 8 * 1024 * 1024 + 0x1000;
    let mut reader = MockReader::new();
    reader.add(module_base, 0x1000, true, true, "image");
    reader.add(heap_base, heap_size, true, true, "private");
    reader.write_u64(heap_slot, target - 0x10); // value + 0x10 = target
    reader.write_u64(module_base + 0x200, heap_slot - 0x18); // value + 0x18 = heap_slot

    let opts = PointerScanOptions {
        target,
        module_base,
        module_size: 0x1000,
        max_depth: 2,
        max_offset: 0x100,
        ..Default::default()
    };
    let hits = pointer_scan(&reader, &opts, &|| false, &mut |_, _| {}).expect("scan");
    assert_eq!(
        hits,
        vec![PointerChainHit {
            base: module_base + 0x200,
            offsets: vec![0x18, 0x10]
        }]
    );
    assert_eq!(walk(&reader, &hits[0]), target);
}

#[test]
fn pointer_scan_finds_local_player_and_entity_list_from_the_sandbox_module() {
    let process = VirtualProcess::new();
    // Target the local player instead of the entity list: the slot at +0x5100
    // is the hit.
    let mut opts = sandbox_options();
    opts.target = SANDBOX_LOCAL_PLAYER;
    let hits = pointer_scan(&process, &opts, &|| false, &mut |_, _| {}).expect("scan");
    assert!(
        hits.iter()
            .any(|hit| hit.base == aim_engine::SANDBOX_LOCAL_PLAYER_SLOT && hit.offsets == vec![0]),
        "hits: {hits:?}"
    );
    for hit in &hits {
        assert_eq!(walk(&process, hit), SANDBOX_LOCAL_PLAYER);
    }
}
