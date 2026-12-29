//! Tests for dynamic `entityList` chains: `countOffset` reads a little-endian
//! `u32` from the list base, clamps slots to it, caps at `maxSlots`, and
//! rejects 0 or oversized counts. Without `countOffset` the fixed
//! `layout.entityCount` slots are used unchanged.

use std::cell::Cell;

use aim_engine::{
    bind_preset, entity_slots, read_targets, sandbox_preset, AimRuntime, ChainRole, EngineResult,
    ErrorCode, MemoryReader, RegionInfo, ResolvedBindings, VirtualProcess, SANDBOX_ENTITY_LIST,
    SANDBOX_MODULE_BASE, SANDBOX_SCREEN,
};

/// Byte offset from `SANDBOX_ENTITY_LIST` to the planted `u32` slot count
/// (inside the sandbox heap, past the 24 entity structs and bone matrices).
const COUNT_OFFSET: i64 = 0x40000;
const COUNT_ADDRESS: u64 = SANDBOX_ENTITY_LIST + COUNT_OFFSET as u64;

/// A `VirtualProcess` reader whose 4 bytes at [`COUNT_ADDRESS`] are `count`.
struct CountReader<'a> {
    inner: &'a VirtualProcess,
    count: &'a Cell<u32>,
}

impl MemoryReader for CountReader<'_> {
    fn read(&self, address: u64, out: &mut [u8]) -> EngineResult<()> {
        if address == COUNT_ADDRESS && out.len() == 4 {
            out.copy_from_slice(&self.count.get().to_le_bytes());
            return Ok(());
        }
        self.inner.read(address, out)
    }

    fn is_readable(&self, address: u64, len: usize) -> bool {
        self.inner.is_readable(address, len)
    }

    fn regions(&self) -> EngineResult<Vec<RegionInfo>> {
        self.inner.regions()
    }
}

fn dynamic_preset(count_offset: Option<i64>, max_slots: Option<u32>) -> aim_engine::Preset {
    let mut preset = sandbox_preset();
    let chain = preset
        .chains
        .iter_mut()
        .find(|chain| chain.role == ChainRole::EntityList)
        .expect("sandbox preset has an entityList chain");
    chain.count_offset = count_offset;
    chain.max_slots = max_slots;
    preset
}

fn bind(
    process: &VirtualProcess,
    reader: &dyn MemoryReader,
    preset: &aim_engine::Preset,
) -> ResolvedBindings {
    bind_preset(
        reader,
        SANDBOX_MODULE_BASE,
        process.module_bytes(),
        preset,
    )
    .expect("binds")
}

fn read(
    reader: &dyn MemoryReader,
    bindings: &ResolvedBindings,
    preset: &aim_engine::Preset,
) -> EngineResult<aim_engine::TargetRead> {
    read_targets(
        reader,
        bindings,
        &preset.layout,
        &preset.bones,
        &preset.aim.bone,
        SANDBOX_SCREEN,
        preset.aim.fov_px,
    )
}

#[test]
fn fixed_list_keeps_layout_entity_count_and_ignores_count_memory() {
    let process = VirtualProcess::new();
    let count = Cell::new(5u32);
    let reader = CountReader {
        inner: &process,
        count: &count,
    };
    let preset = sandbox_preset();
    let bindings = bind(&process, &reader, &preset);
    assert_eq!(bindings.dynamic_entity_list, None);

    // The count memory exists and would clamp a dynamic list, but the fixed
    // list must still walk layout.entityCount (24) slots.
    let read = read(&reader, &bindings, &preset).expect("reads");
    assert_eq!(read.slots, 24);
    assert_eq!(read.targets.len(), 24);
    assert_eq!(
        read.targets
            .iter()
            .map(|target| target.index)
            .collect::<Vec<_>>(),
        (0..24).collect::<Vec<_>>()
    );
    assert_eq!(entity_slots(&reader, &bindings, &preset.layout).unwrap(), 24);

    // Seed preset JSON round-trips without any dynamic field.
    let text = serde_json::to_string(&preset).expect("serialize preset");
    assert!(!text.contains("countOffset"));
    assert!(!text.contains("maxSlots"));
}

#[test]
fn dynamic_count_clamps_slots_and_follows_memory_without_rebinding() {
    let process = VirtualProcess::new();
    let count = Cell::new(7u32);
    let reader = CountReader {
        inner: &process,
        count: &count,
    };
    let preset = dynamic_preset(Some(COUNT_OFFSET), Some(24));
    let bindings = bind(&process, &reader, &preset);
    let dynamic = bindings.dynamic_entity_list.expect("dynamic list bound");
    assert_eq!(dynamic.count_offset, COUNT_OFFSET);
    assert_eq!(dynamic.max_slots, 24);

    let read7 = read(&reader, &bindings, &preset).expect("reads");
    assert_eq!(read7.slots, 7);
    assert_eq!(read7.targets.len(), 7);
    assert_eq!(
        read7
            .targets
            .iter()
            .map(|target| target.index)
            .collect::<Vec<_>>(),
        (0..7).collect::<Vec<_>>()
    );
    assert_eq!(read7.read_errors, 0);

    // The count is re-read on every call: no rebind needed.
    count.set(3);
    let read3 = read(&reader, &bindings, &preset).expect("reads");
    assert_eq!(read3.slots, 3);
    assert_eq!(read3.targets.len(), 3);
    assert!(read3.targets.iter().all(|target| target.index < 3));
    assert_eq!(entity_slots(&reader, &bindings, &preset.layout).unwrap(), 3);

    // count == maxSlots is accepted (the cap is inclusive).
    count.set(24);
    let read24 = read(&reader, &bindings, &preset).expect("reads");
    assert_eq!(read24.slots, 24);
    assert_eq!(read24.targets.len(), 24);
}

#[test]
fn max_slots_can_exceed_layout_entity_count() {
    let process = VirtualProcess::new();
    let count = Cell::new(28u32);
    let reader = CountReader {
        inner: &process,
        count: &count,
    };
    // layout.entityCount stays 24; the dynamic cap of 30 allows reading past it.
    let preset = dynamic_preset(Some(COUNT_OFFSET), Some(30));
    let bindings = bind(&process, &reader, &preset);

    let read = read(&reader, &bindings, &preset).expect("reads");
    assert_eq!(read.slots, 28, "slots follow the count up to maxSlots");
    assert_eq!(read.targets.len(), 24);
    // Slots 24..28 have no planted bone pointer, so their bone reads fail.
    assert_eq!(read.read_errors, 4);
    assert!(read.targets.iter().all(|target| target.index < 24));
}

#[test]
fn max_slots_defaults_to_layout_entity_count_when_absent() {
    let process = VirtualProcess::new();
    let count = Cell::new(24u32);
    let reader = CountReader {
        inner: &process,
        count: &count,
    };
    let preset = dynamic_preset(Some(COUNT_OFFSET), None);
    let bindings = bind(&process, &reader, &preset);
    assert_eq!(
        bindings.dynamic_entity_list.expect("dynamic").max_slots,
        preset.layout.entity_count,
        "maxSlots defaults to layout.entityCount"
    );
    assert_eq!(
        read(&reader, &bindings, &preset).expect("reads").slots,
        24
    );

    count.set(25);
    let error = read(&reader, &bindings, &preset).expect_err("count above the default cap");
    assert_eq!(error.code, ErrorCode::InvalidRequest);
    assert!(
        error.message.contains("entity list count 25"),
        "message: {}",
        error.message
    );
    assert!(
        error.message.contains("exceeds maxSlots 24"),
        "message: {}",
        error.message
    );
}

#[test]
fn dynamic_count_rejects_zero_with_a_clear_message() {
    let process = VirtualProcess::new();
    let count = Cell::new(0u32);
    let reader = CountReader {
        inner: &process,
        count: &count,
    };
    let preset = dynamic_preset(Some(COUNT_OFFSET), Some(24));
    let bindings = bind(&process, &reader, &preset);

    let error = read(&reader, &bindings, &preset).expect_err("count 0 is rejected");
    assert_eq!(error.code, ErrorCode::InvalidRequest);
    assert!(
        error.message.contains("entity list count"),
        "message: {}",
        error.message
    );
    assert!(
        error.message.contains(&format!("0x{COUNT_ADDRESS:X}")),
        "message names the count address: {}",
        error.message
    );
    assert!(
        error
            .message
            .contains(&format!("0x{SANDBOX_ENTITY_LIST:X}")),
        "message names the list base: {}",
        error.message
    );
    assert!(
        error.message.contains("is 0; expected 1..=24"),
        "message: {}",
        error.message
    );
    assert_eq!(
        entity_slots(&reader, &bindings, &preset.layout)
            .expect_err("count 0")
            .message,
        error.message
    );

    // The aim loop rejects the same read instead of aiming at stale indices.
    let mut runtime = AimRuntime::new(preset.clone(), SANDBOX_SCREEN);
    let tick_error = runtime
        .tick(&reader, &bindings, process.time_ms())
        .expect_err("tick rejects count 0");
    assert_eq!(tick_error.message, error.message);
}

#[test]
fn dynamic_count_rejects_values_above_max_slots() {
    let process = VirtualProcess::new();
    let count = Cell::new(25u32);
    let reader = CountReader {
        inner: &process,
        count: &count,
    };
    let preset = dynamic_preset(Some(COUNT_OFFSET), Some(24));
    let bindings = bind(&process, &reader, &preset);

    let error = read(&reader, &bindings, &preset).expect_err("count above cap is rejected");
    assert_eq!(error.code, ErrorCode::InvalidRequest);
    assert!(
        error.message.contains("entity list count 25"),
        "message: {}",
        error.message
    );
    assert!(
        error.message.contains("exceeds maxSlots 24"),
        "message: {}",
        error.message
    );
    assert!(
        error.message.contains(&format!("0x{COUNT_ADDRESS:X}")),
        "message: {}",
        error.message
    );

    // A huge count (u32::MAX) is rejected the same way, never clamped silently.
    count.set(u32::MAX);
    let error = read(&reader, &bindings, &preset).expect_err("u32::MAX is rejected");
    assert!(error.message.contains("exceeds maxSlots 24"), "{}", error.message);
}

#[test]
fn dynamic_tick_follows_the_live_count() {
    let process = VirtualProcess::new();
    let count = Cell::new(6u32);
    let reader = CountReader {
        inner: &process,
        count: &count,
    };
    let preset = dynamic_preset(Some(COUNT_OFFSET), Some(24));
    let bindings = bind(&process, &reader, &preset);
    let mut runtime = AimRuntime::new(preset.clone(), SANDBOX_SCREEN);

    let tick = runtime
        .tick(&reader, &bindings, process.time_ms())
        .expect("tick");
    assert_eq!(tick.slots, 6);
    assert_eq!(tick.targets.len(), 6);
    assert!(tick.targets.iter().all(|target| target.index < 6));
    if let Some(target) = tick.target.as_ref() {
        assert!(target.index < 6, "selected target must be inside the count");
    }

    count.set(2);
    let tick = runtime
        .tick(&reader, &bindings, process.time_ms() + 16.0)
        .expect("tick");
    assert_eq!(tick.slots, 2);
    assert_eq!(tick.targets.len(), 2);
    assert!(tick.targets.iter().all(|target| target.index < 2));
}

#[test]
fn unreadable_count_address_is_rejected() {
    let process = VirtualProcess::new();
    let count = Cell::new(4u32);
    let reader = CountReader {
        inner: &process,
        count: &count,
    };
    // The count address falls past the end of the sandbox heap.
    let preset = dynamic_preset(Some(0x200000), Some(24));
    let bindings = bind(&process, &reader, &preset);
    let error = read(&reader, &bindings, &preset).expect_err("unreadable count is rejected");
    assert_eq!(error.code, ErrorCode::ReadFailed);
    assert!(
        error.message.contains("entity list count read at"),
        "message: {}",
        error.message
    );
    assert!(
        error.message.contains("failed"),
        "message: {}",
        error.message
    );
}

#[test]
fn invalid_dynamic_configuration_is_rejected_at_bind() {
    let process = VirtualProcess::new();
    let module = process.module_bytes();
    let count = Cell::new(4u32);
    let reader = CountReader {
        inner: &process,
        count: &count,
    };

    // maxSlots 0.
    let preset = dynamic_preset(Some(COUNT_OFFSET), Some(0));
    let error = bind_preset(&reader, SANDBOX_MODULE_BASE, module, &preset).expect_err("maxSlots 0");
    assert_eq!(error.code, ErrorCode::InvalidRequest);
    assert!(error.message.contains("maxSlots 0 is out of range 1..=4096"), "{}", error.message);

    // maxSlots above the engine hard cap.
    let preset = dynamic_preset(Some(COUNT_OFFSET), Some(5000));
    let error =
        bind_preset(&reader, SANDBOX_MODULE_BASE, module, &preset).expect_err("maxSlots 5000");
    assert!(error.message.contains("maxSlots 5000 is out of range 1..=4096"), "{}", error.message);

    // maxSlots without countOffset.
    let preset = dynamic_preset(None, Some(16));
    let error =
        bind_preset(&reader, SANDBOX_MODULE_BASE, module, &preset).expect_err("maxSlots only");
    assert!(
        error.message.contains("sets maxSlots without countOffset"),
        "{}",
        error.message
    );

    // Dynamic fields on a chain that is not entityList.
    let mut preset = sandbox_preset();
    let local = preset
        .chains
        .iter_mut()
        .find(|chain| chain.role == ChainRole::LocalPlayer)
        .expect("localPlayer chain");
    local.count_offset = Some(8);
    let error = bind_preset(&reader, SANDBOX_MODULE_BASE, module, &preset)
        .expect_err("dynamic localPlayer");
    assert!(
        error.message.contains("only the entityList chain supports a dynamic count"),
        "{}",
        error.message
    );
}
