//! Memory contract read by `aimforge-core` through `ReadProcessMemory`.
//!
//! Everything here is little-endian. Three 24-byte slots live in `.rdata`:
//!
//! ```text
//! +0   magic[8]   ASCII marker (the only copy of those bytes in the binary)
//! +8   pad[8]     zero
//! +16  ptr        &'static SyncCell<T> (absolute address, base-relocated)
//! ```
//!
//! * `AFELIST1` -> entity list buffer, 8192 bytes, stride 0x200:
//!   `+0 i32 health (100)`, `+4 i32 team (1 = enemy)`, `+8 u8 spotted (1)`,
//!   `+16 u64 absolute pointer to the entity's 16-bone matrix array`.
//! * `AFLOCAL1` -> local player, 64 bytes: `+0 i32 health (100)`,
//!   `+4 i32 team (2)`, `+8 u8 spotted (1)`.
//! * `AFVIEW01` -> view matrix, 64 bytes, 16 `f32` row-major. View only (no
//!   projection): row 0 = right, row 1 = up, row 3 = forward (depth), row 2
//!   zeros.
//!
//! Bone buffer: 16 entities x 16 bones x 48 bytes. Each bone is a 3x4
//! row-major `f32` matrix: identity with the translation at byte +12 (x),
//! +28 (y) and +44 (z). Bone 6 is the head (origin Y + 40), bone 15 the feet
//! (origin Y - 95).

use core::cell::UnsafeCell;

/// One entity slot in the list.
pub const ENTITY_STRIDE: usize = 0x200;
/// Entities exposed in the list: 8 in front of the camera + 2 behind it.
pub const ENTITY_COUNT: usize = 10;
/// Number of 0x200-byte slots that fit in the 8192-byte buffer.
pub const MAX_ENTITY_SLOTS: usize = ENTITY_BUFFER_BYTES / ENTITY_STRIDE;
/// Bytes of the entity list buffer addressed by `AFELIST1`.
pub const ENTITY_BUFFER_BYTES: usize = 8192;
/// Bytes of the local player struct addressed by `AFLOCAL1`.
pub const LOCAL_PLAYER_BYTES: usize = 64;

pub const ENTITY_OFF_HEALTH: usize = 0;
pub const ENTITY_OFF_TEAM: usize = 4;
pub const ENTITY_OFF_SPOTTED: usize = 8;
pub const ENTITY_OFF_BONES: usize = 16;

pub const ENTITY_HEALTH: i32 = 100;
pub const ENTITY_TEAM: i32 = 1;
pub const ENTITY_SPOTTED: u8 = 1;

pub const LOCAL_HEALTH: i32 = 100;
pub const LOCAL_TEAM: i32 = 2;
pub const LOCAL_SPOTTED: u8 = 1;
/// Camera yaw (f32, radians) inside the local player struct. Written by the
/// aim engine's angle sink and read back here every frame.
pub const LOCAL_OFF_YAW: usize = 16;
/// Camera pitch (f32, radians) inside the local player struct.
pub const LOCAL_OFF_PITCH: usize = 20;

/// Bones per entity.
pub const BONE_COUNT: usize = 16;
/// Bytes per bone matrix (3x4 `f32`, row-major).
pub const BONE_BYTES: usize = 48;
/// Byte offsets of the translation inside a bone matrix.
pub const BONE_TX_OFFSET: usize = 12;
pub const BONE_TY_OFFSET: usize = 28;
pub const BONE_TZ_OFFSET: usize = 44;
/// Head bone (origin Y + 40) and feet bone (origin Y - 95). Checked by the
/// layout tests; the renderer and the scene use the Y offsets below.
#[cfg(test)]
pub const HEAD_BONE: usize = 6;
#[cfg(test)]
pub const FEET_BONE: usize = 15;
pub const HEAD_OFFSET_Y: f32 = 40.0;
pub const FEET_OFFSET_Y: f32 = -95.0;
/// Every 0x200-byte slot gets a 16-bone array, even the unused ones.
pub const BONE_BUFFER_ENTITIES: usize = MAX_ENTITY_SLOTS;
pub const BONE_BUFFER_BYTES: usize = BONE_BUFFER_ENTITIES * BONE_COUNT * BONE_BYTES;
/// Bytes of the view matrix addressed by `AFVIEW01`.
#[cfg(test)]
pub const VIEW_MATRIX_BYTES: usize = 64;

/// Interior-mutable cell whose bytes are read from another process. All Rust
/// access happens on the arena's single main thread, always through
/// [`UnsafeCell::get`]; the `Sync` marker lets the cells and the slots that
/// point at them live in `static` items.
#[repr(transparent)]
pub struct SyncCell<T>(UnsafeCell<T>);

// SAFETY: the arena is single-threaded. The only readers are other processes
// (ReadProcessMemory), which is outside Rust's aliasing model and cannot
// produce a data race in this process.
unsafe impl<T> Sync for SyncCell<T> {}

impl<T> SyncCell<T> {
    pub const fn new(value: T) -> Self {
        Self(UnsafeCell::new(value))
    }

    /// Raw pointer to the cell contents; the only accessor for the value.
    pub fn as_ptr(&self) -> *mut T {
        self.0.get()
    }
}

/// 24-byte AOB anchor: the magic is unique in `.rdata`, the pointer sits at
/// +16 and is relocated to an absolute address by the loader.
#[repr(C)]
pub struct Slot<T: 'static> {
    pub magic: [u8; 8],
    pub pad: [u8; 8],
    pub ptr: &'static SyncCell<T>,
}

static ENTITY_CELL: SyncCell<[u8; ENTITY_BUFFER_BYTES]> = SyncCell::new([0u8; ENTITY_BUFFER_BYTES]);
static LOCAL_CELL: SyncCell<[u8; LOCAL_PLAYER_BYTES]> = SyncCell::new([0u8; LOCAL_PLAYER_BYTES]);
static BONE_CELL: SyncCell<[u8; BONE_BUFFER_BYTES]> = SyncCell::new([0u8; BONE_BUFFER_BYTES]);
static VIEW_CELL: SyncCell<[f32; 16]> = SyncCell::new([0.0f32; 16]);

#[used]
#[no_mangle]
#[link_section = ".rdata"]
pub static ARENA_ENTITY_LIST_SLOT: Slot<[u8; ENTITY_BUFFER_BYTES]> = Slot {
    magic: *b"AFELIST1",
    pad: [0u8; 8],
    ptr: &ENTITY_CELL,
};

#[used]
#[no_mangle]
#[link_section = ".rdata"]
pub static ARENA_LOCAL_PLAYER_SLOT: Slot<[u8; LOCAL_PLAYER_BYTES]> = Slot {
    magic: *b"AFLOCAL1",
    pad: [0u8; 8],
    ptr: &LOCAL_CELL,
};

#[used]
#[no_mangle]
#[link_section = ".rdata"]
pub static ARENA_VIEW_MATRIX_SLOT: Slot<[f32; 16]> = Slot {
    magic: *b"AFVIEW01",
    pad: [0u8; 8],
    ptr: &VIEW_CELL,
};

/* ------------------------------------------------------------------ */
/*  Addresses                                                          */
/* ------------------------------------------------------------------ */

#[cfg(test)]
pub fn entity_buffer_address() -> usize {
    ENTITY_CELL.as_ptr() as usize
}

#[cfg(test)]
pub fn local_player_address() -> usize {
    LOCAL_CELL.as_ptr() as usize
}

pub fn bone_buffer_address() -> usize {
    BONE_CELL.as_ptr() as usize
}

#[cfg(test)]
pub fn view_matrix_address() -> usize {
    VIEW_CELL.as_ptr() as usize
}

/// Absolute address of entity `index`'s 16-bone matrix array.
pub fn bone_matrix_address(index: usize) -> u64 {
    (bone_buffer_address() + index * BONE_COUNT * BONE_BYTES) as u64
}

/* ------------------------------------------------------------------ */
/*  Scoped access to the cells                                         */
/* ------------------------------------------------------------------ */

/// Runs `f` with the entity list buffer. `f` must not call back into another
/// accessor for the same cell.
pub fn with_entity_buffer<R>(f: impl FnOnce(&mut [u8; ENTITY_BUFFER_BYTES]) -> R) -> R {
    // SAFETY: single-threaded arena; the pointer is valid for 'static and no
    // other Rust reference to the cell exists while `f` runs.
    let buffer = unsafe { &mut *ENTITY_CELL.as_ptr() };
    f(buffer)
}

pub fn with_local_player<R>(f: impl FnOnce(&mut [u8; LOCAL_PLAYER_BYTES]) -> R) -> R {
    // SAFETY: see `with_entity_buffer`.
    let buffer = unsafe { &mut *LOCAL_CELL.as_ptr() };
    f(buffer)
}

pub fn with_bones<R>(f: impl FnOnce(&mut [u8; BONE_BUFFER_BYTES]) -> R) -> R {
    // SAFETY: see `with_entity_buffer`.
    let buffer = unsafe { &mut *BONE_CELL.as_ptr() };
    f(buffer)
}

pub fn with_view<R>(f: impl FnOnce(&mut [f32; 16]) -> R) -> R {
    // SAFETY: see `with_entity_buffer`.
    let view = unsafe { &mut *VIEW_CELL.as_ptr() };
    f(view)
}

/// Copy of the current view matrix (tests).
#[cfg(test)]
pub fn view_snapshot() -> [f32; 16] {
    with_view(|view| *view)
}

/* ------------------------------------------------------------------ */
/*  Little-endian writers                                              */
/* ------------------------------------------------------------------ */

pub fn write_i32(buffer: &mut [u8], at: usize, value: i32) {
    buffer[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

pub fn write_u64(buffer: &mut [u8], at: usize, value: u64) {
    buffer[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

pub fn write_f32(buffer: &mut [u8], at: usize, value: f32) {
    buffer[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
pub fn read_i32(buffer: &[u8], at: usize) -> i32 {
    i32::from_le_bytes([buffer[at], buffer[at + 1], buffer[at + 2], buffer[at + 3]])
}

#[cfg(test)]
pub fn read_u64(buffer: &[u8], at: usize) -> u64 {
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&buffer[at..at + 8]);
    u64::from_le_bytes(bytes)
}

#[cfg(test)]
pub fn read_f32(buffer: &[u8], at: usize) -> f32 {
    f32::from_le_bytes([buffer[at], buffer[at + 1], buffer[at + 2], buffer[at + 3]])
}

/// Byte offset of bone `bone` of entity `entity` inside the bone buffer.
pub fn bone_offset(entity: usize, bone: usize) -> usize {
    (entity * BONE_COUNT + bone) * BONE_BYTES
}

/// Writes the bone matrix of bone `bone` for entity `entity`: a 3x4 row-major
/// identity (1.0 at components 0, 5, 10) with the translation `(x, y, z)` in
/// the last column at byte +12, +28 and +44. The other components are zero.
pub fn write_bone(bones: &mut [u8], entity: usize, bone: usize, x: f32, y: f32, z: f32) {
    let base = bone_offset(entity, bone);
    let slot = &mut bones[base..base + BONE_BYTES];
    slot.fill(0);
    write_f32(slot, 0, 1.0);
    write_f32(slot, 20, 1.0);
    write_f32(slot, 40, 1.0);
    write_f32(slot, BONE_TX_OFFSET, x);
    write_f32(slot, BONE_TY_OFFSET, y);
    write_f32(slot, BONE_TZ_OFFSET, z);
}

/// Constant fields of the local player struct.
pub fn init_local_player() {
    with_local_player(|local| {
        local.fill(0);
        write_i32(local, 0, LOCAL_HEALTH);
        write_i32(local, 4, LOCAL_TEAM);
        local[8] = LOCAL_SPOTTED;
        write_f32(local, LOCAL_OFF_YAW, 0.0);
        write_f32(local, LOCAL_OFF_PITCH, 0.0);
    });
}

/// Current camera yaw published in the local player struct.
pub fn local_yaw() -> f32 {
    with_local_player(|local| {
        f32::from_le_bytes([
            local[LOCAL_OFF_YAW],
            local[LOCAL_OFF_YAW + 1],
            local[LOCAL_OFF_YAW + 2],
            local[LOCAL_OFF_YAW + 3],
        ])
    })
}

/// Current camera pitch published in the local player struct.
pub fn local_pitch() -> f32 {
    with_local_player(|local| {
        f32::from_le_bytes([
            local[LOCAL_OFF_PITCH],
            local[LOCAL_OFF_PITCH + 1],
            local[LOCAL_OFF_PITCH + 2],
            local[LOCAL_OFF_PITCH + 3],
        ])
    })
}

/// Publishes the camera angles so the aim engine sees (and can patch) them.
pub fn write_local_angles(yaw: f32, pitch: f32) {
    with_local_player(|local| {
        write_f32(local, LOCAL_OFF_YAW, yaw);
        write_f32(local, LOCAL_OFF_PITCH, pitch);
    });
}

/// Self-describing field map embedded in `.rdata` for the `aimforge-dump` tool:
/// the dumper scans this image for `AFMAP001` ... `AFMAPEND` and emits the
/// enclosed JSON as a manifest-format dump (with the module hash added). The
/// aimforge app itself never reads this blob - it resolves fields by name from
/// the manifest (or from the dumper's cache).
#[used]
#[no_mangle]
#[link_section = ".rdata"]
pub static ARENA_FIELD_MAP: [u8; 899] = *b"AFMAP001{\"schema_version\":1,\"game\":\"AIMFORGE Arena\",\"build\":\"0.1.0\",\"engine\":\"arena\",\"process\":\"aimforge-arena.exe\",\"module\":\"aimforge-arena.exe\",\"fov_y_deg\":60,\"fields\":{\"Entity\":{\"health\":0,\"team\":4,\"spotted\":8,\"bones\":16},\"EntityList\":{\"stride\":512,\"count\":10},\"BoneMatrix\":{\"stride\":48},\"Bones\":{\"head\":6,\"feet\":15},\"LocalPlayer\":{\"health\":0,\"team\":4,\"spotted\":8,\"yaw\":16,\"pitch\":20}},\"sigs\":{\"entityList\":{\"pattern\":\"41 46 45 4C 49 53 54 31\",\"kind\":\"direct\",\"base_offset\":16,\"steps\":[{\"deref\":true,\"offset\":0}]},\"localPlayer\":{\"pattern\":\"41 46 4C 4F 43 41 4C 31\",\"kind\":\"direct\",\"base_offset\":16,\"steps\":[{\"deref\":true,\"offset\":0}]},\"viewMatrix\":{\"pattern\":\"41 46 56 49 45 57 30 31\",\"kind\":\"direct\",\"base_offset\":16,\"steps\":[{\"deref\":true,\"offset\":0}]}},\"aim\":{\"smoothing\":0.35,\"deadzone_px\":3,\"fov_px\":300,\"max_step\":40,\"predict_ms\":30,\"bone\":\"head\"},\"output\":{\"sink\":\"angle\",\"hz\":60}}AFMAPEND";

/* ------------------------------------------------------------------ */
/*  View matrix                                                        */
/* ------------------------------------------------------------------ */

/// Builds the view-only matrix for camera yaw (around Y) and pitch (around
/// X), row-major:
///
/// ```text
/// r0 = [ cos y,        0, -sin y,        0]   cx    = x cos y - z sin y
/// r1 = [-sin p sin y,  cos p, -sin p cos y, 0]   cy  = y cos p - cz sin p
/// r2 = [0,             0,      0,        0]
/// r3 = [ cos p sin y,  sin p,  cos p cos y, 0]   cz' = y sin p + cz cos p (depth)
/// ```
///
/// `cz = x sin y + z cos y`. With pitch > 0 the camera looks up (+Y); the
/// engine's view-only projection then maps `(cx, cy, depth)` to pixels with
/// `focal = (H/2) / tan(30°)`.
pub fn build_view(yaw: f32, pitch: f32) -> [f32; 16] {
    let (sin_yaw, cos_yaw) = yaw.sin_cos();
    let (sin_pitch, cos_pitch) = pitch.sin_cos();
    [
        cos_yaw,
        0.0,
        -sin_yaw,
        0.0,
        -sin_pitch * sin_yaw,
        cos_pitch,
        -sin_pitch * cos_yaw,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        cos_pitch * sin_yaw,
        sin_pitch,
        cos_pitch * cos_yaw,
        0.0,
    ]
}

/// Serialises tests that touch the shared cells (tests run in parallel).
#[cfg(test)]
pub(crate) static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    fn lock() -> std::sync::MutexGuard<'static, ()> {
        TEST_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[test]
    fn slot_layout_is_24_bytes_with_pointer_at_16() {
        assert_eq!(std::mem::size_of::<Slot<[u8; ENTITY_BUFFER_BYTES]>>(), 24);
        assert_eq!(std::mem::align_of::<Slot<[u8; ENTITY_BUFFER_BYTES]>>(), 8);
        assert_eq!(std::mem::offset_of!(Slot<[u8; ENTITY_BUFFER_BYTES]>, magic), 0);
        assert_eq!(std::mem::offset_of!(Slot<[u8; ENTITY_BUFFER_BYTES]>, pad), 8);
        assert_eq!(std::mem::offset_of!(Slot<[u8; ENTITY_BUFFER_BYTES]>, ptr), 16);
        assert_eq!(std::mem::size_of::<Slot<[u8; LOCAL_PLAYER_BYTES]>>(), 24);
        assert_eq!(std::mem::size_of::<Slot<[f32; 16]>>(), 24);
    }

    #[test]
    fn slot_magics_and_pointers_match_the_cells() {
        assert_eq!(&ARENA_ENTITY_LIST_SLOT.magic, b"AFELIST1");
        assert_eq!(&ARENA_LOCAL_PLAYER_SLOT.magic, b"AFLOCAL1");
        assert_eq!(&ARENA_VIEW_MATRIX_SLOT.magic, b"AFVIEW01");
        assert_eq!(ARENA_ENTITY_LIST_SLOT.pad, [0u8; 8]);
        assert_eq!(ARENA_LOCAL_PLAYER_SLOT.pad, [0u8; 8]);
        assert_eq!(ARENA_VIEW_MATRIX_SLOT.pad, [0u8; 8]);
        let entity_ptr = ARENA_ENTITY_LIST_SLOT.ptr as *const SyncCell<[u8; ENTITY_BUFFER_BYTES]>;
        let local_ptr = ARENA_LOCAL_PLAYER_SLOT.ptr as *const SyncCell<[u8; LOCAL_PLAYER_BYTES]>;
        let view_ptr = ARENA_VIEW_MATRIX_SLOT.ptr as *const SyncCell<[f32; 16]>;
        assert_eq!(entity_ptr as usize, entity_buffer_address());
        assert_eq!(local_ptr as usize, local_player_address());
        assert_eq!(view_ptr as usize, view_matrix_address());
    }

    #[test]
    fn slot_magic_bytes_are_the_first_field() {
        // Reinterpret the slot as bytes: magic at 0, zeros at 8..16, the
        // pointer bytes at 16..24.
        let bytes = unsafe {
            std::slice::from_raw_parts(
                &ARENA_ENTITY_LIST_SLOT as *const _ as *const u8,
                std::mem::size_of::<Slot<[u8; ENTITY_BUFFER_BYTES]>>(),
            )
        };
        assert_eq!(&bytes[0..8], b"AFELIST1");
        assert_eq!(&bytes[8..16], &[0u8; 8]);
        let ptr = u64::from_le_bytes([
            bytes[16], bytes[17], bytes[18], bytes[19], bytes[20], bytes[21], bytes[22], bytes[23],
        ]);
        assert_eq!(ptr as usize, entity_buffer_address());
    }

    #[test]
    fn constants_match_the_agreed_contract() {
        assert_eq!(ENTITY_STRIDE, 0x200);
        assert_eq!(ENTITY_BUFFER_BYTES, 8192);
        assert_eq!(MAX_ENTITY_SLOTS, 16);
        assert!(ENTITY_COUNT <= MAX_ENTITY_SLOTS);
        assert_eq!(ENTITY_BUFFER_BYTES % ENTITY_STRIDE, 0);
        assert_eq!(ENTITY_OFF_HEALTH, 0);
        assert_eq!(ENTITY_OFF_TEAM, 4);
        assert_eq!(ENTITY_OFF_SPOTTED, 8);
        assert_eq!(ENTITY_OFF_BONES, 16);
        assert_eq!(ENTITY_HEALTH, 100);
        assert_eq!(ENTITY_TEAM, 1);
        assert_eq!(ENTITY_SPOTTED, 1);
        assert_eq!(LOCAL_PLAYER_BYTES, 64);
        assert_eq!(LOCAL_HEALTH, 100);
        assert_eq!(LOCAL_TEAM, 2);
        assert_eq!(LOCAL_SPOTTED, 1);
        assert_eq!(BONE_COUNT, 16);
        assert_eq!(BONE_BYTES, 48);
        assert_eq!(BONE_TX_OFFSET, 12);
        assert_eq!(BONE_TY_OFFSET, 28);
        assert_eq!(BONE_TZ_OFFSET, 44);
        assert_eq!(HEAD_BONE, 6);
        assert_eq!(FEET_BONE, 15);
        assert_eq!(HEAD_OFFSET_Y, 40.0);
        assert_eq!(FEET_OFFSET_Y, -95.0);
        assert_eq!(BONE_BUFFER_BYTES, 16 * 16 * 48);
        assert_eq!(VIEW_MATRIX_BYTES, 64);
    }

    #[test]
    fn local_player_layout() {
        let _guard = lock();
        init_local_player();
        let local = LOCAL_CELL.as_ptr();
        // SAFETY: test-only read of the single-threaded cell after writing it.
        let bytes = unsafe { &*local };
        assert_eq!(read_i32(bytes, 0), 100);
        assert_eq!(read_i32(bytes, 4), 2);
        assert_eq!(bytes[8], 1);
        assert!(bytes[9..].iter().all(|&b| b == 0));
    }

    #[test]
    fn local_angles_round_trip_and_keep_the_fields_apart() {
        let _guard = lock();
        init_local_player();
        assert_eq!(local_yaw(), 0.0);
        assert_eq!(local_pitch(), 0.0);
        write_local_angles(0.75, -0.25);
        assert_eq!(local_yaw(), 0.75);
        assert_eq!(local_pitch(), -0.25);
        // The health/team/spotted fields are untouched by an angle patch.
        with_local_player(|local| {
            assert_eq!(read_i32(local, 0), LOCAL_HEALTH);
            assert_eq!(read_i32(local, 4), LOCAL_TEAM);
            assert_eq!(local[8], LOCAL_SPOTTED);
        });
        write_local_angles(0.0, 0.0);
    }

    #[test]
    fn field_map_descriptor_frame_is_complete() {
        let bytes = &ARENA_FIELD_MAP;
        let start = b"AFMAP001";
        assert_eq!(&bytes[..start.len()], start);
        assert_eq!(&bytes[bytes.len() - 8..], b"AFMAPEND");
        let json = std::str::from_utf8(&bytes[8..bytes.len() - 8]).expect("descriptor json is utf8");
        assert!(json.starts_with('{') && json.ends_with('}'));
        for needle in ["\"health\":0", "\"yaw\":16", "\"pitch\":20", "\"entityList\""] {
            assert!(json.contains(needle), "descriptor missing {needle}");
        }
    }

    #[test]
    fn bone_matrix_is_identity_with_translation_at_12_28_44() {
        // Local scratch buffer: `write_bone` works on any byte slice and this
        // keeps the test independent from the shared cells.
        let mut bones = vec![0xAAu8; 3 * BONE_BYTES];
        write_bone(&mut bones, 0, 1, 12.5, 40.0, -700.0);
        let base = BONE_BYTES;
        assert_eq!(base + BONE_TX_OFFSET, 60);
        let expected = [1.0f32, 0.0, 0.0, 12.5, 0.0, 1.0, 0.0, 40.0, 0.0, 0.0, 1.0, -700.0];
        for (index, value) in expected.iter().enumerate() {
            assert_eq!(read_f32(&bones, base + index * 4), *value, "component {index}");
        }
        assert_eq!(read_f32(&bones, base + BONE_TX_OFFSET), 12.5);
        assert_eq!(read_f32(&bones, base + BONE_TY_OFFSET), 40.0);
        assert_eq!(read_f32(&bones, base + BONE_TZ_OFFSET), -700.0);
        // The neighbouring bones are untouched by this write.
        assert_eq!(&bones[..16], &[0xAA; 16]);
        assert_eq!(&bones[base + BONE_BYTES..base + BONE_BYTES + 16], &[0xAA; 16]);
        // Entity-relative addressing: entity 3, bone 6 lands at 3*16+6.
        let mut big = vec![0u8; 4 * BONE_COUNT * BONE_BYTES];
        write_bone(&mut big, 3, HEAD_BONE, 1.0, 2.0, 3.0);
        let at = (3 * BONE_COUNT + HEAD_BONE) * BONE_BYTES;
        assert_eq!(read_f32(&big, at + BONE_TX_OFFSET), 1.0);
        assert_eq!(read_f32(&big, at + BONE_TY_OFFSET), 2.0);
        assert_eq!(read_f32(&big, at + BONE_TZ_OFFSET), 3.0);
    }

    #[test]
    fn entity_list_writes_land_at_the_agreed_offsets() {
        let _guard = lock();
        with_entity_buffer(|list| {
            list.fill(0);
            let base = 5 * ENTITY_STRIDE;
            write_i32(list, base + ENTITY_OFF_HEALTH, ENTITY_HEALTH);
            write_i32(list, base + ENTITY_OFF_TEAM, ENTITY_TEAM);
            list[base + ENTITY_OFF_SPOTTED] = ENTITY_SPOTTED;
            write_u64(list, base + ENTITY_OFF_BONES, bone_matrix_address(5));
            assert_eq!(read_i32(list, base), 100);
            assert_eq!(read_i32(list, base + 4), 1);
            assert_eq!(list[base + 8], 1);
            assert_eq!(
                read_u64(list, base + 16),
                (bone_buffer_address() + 5 * BONE_COUNT * BONE_BYTES) as u64
            );
            // Fields 9..16 and 24..512 stay zero.
            assert!(list[base + 9..base + 16].iter().all(|&b| b == 0));
            assert!(list[base + 24..base + ENTITY_STRIDE].iter().all(|&b| b == 0));
        });
    }

    #[test]
    fn view_matrix_rows_follow_the_agreed_formulas() {
        let cases = [
            (0.0f32, 0.0f32),
            (0.35, 0.0),
            (0.0, 0.2),
            (-0.8, -0.4),
            (1.3, 0.9),
            (2.7, -1.2),
        ];
        let points = [
            [0.0f32, 0.0, 600.0],
            [120.0, 45.0, 800.0],
            [-300.0, -90.0, 1200.0],
            [200.0, 10.0, -700.0],
        ];
        for (yaw, pitch) in cases {
            let view = build_view(yaw, pitch);
            let (sin_yaw, cos_yaw) = yaw.sin_cos();
            let (sin_pitch, cos_pitch) = pitch.sin_cos();
            // Row shape from the contract.
            assert!((view[0] - cos_yaw).abs() < 1e-6);
            assert_eq!(view[1], 0.0);
            assert!((view[2] + sin_yaw).abs() < 1e-6);
            assert_eq!(view[3], 0.0);
            assert_eq!(view[8..12], [0.0, 0.0, 0.0, 0.0]);
            for p in points {
                let cx = view[0] * p[0] + view[1] * p[1] + view[2] * p[2] + view[3];
                let cy = view[4] * p[0] + view[5] * p[1] + view[6] * p[2] + view[7];
                let depth = view[12] * p[0] + view[13] * p[1] + view[14] * p[2] + view[15];
                let cz = p[0] * sin_yaw + p[2] * cos_yaw;
                let expected_cx = p[0] * cos_yaw - p[2] * sin_yaw;
                let expected_cy = p[1] * cos_pitch - cz * sin_pitch;
                let expected_depth = p[1] * sin_pitch + cz * cos_pitch;
                assert!((cx - expected_cx).abs() < 1e-3, "cx yaw {yaw} p {p:?}");
                assert!((cy - expected_cy).abs() < 1e-3, "cy pitch {pitch} p {p:?}");
                assert!((depth - expected_depth).abs() < 1e-3, "depth {yaw}/{pitch} p {p:?}");
            }
        }
    }

    #[test]
    fn identity_view_looks_down_plus_z_with_y_up() {
        let view = build_view(0.0, 0.0);
        assert_eq!(
            view,
            [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]
        );
        // Positive pitch looks up: a point straight ahead moves below centre.
        let up = build_view(0.0, 0.3);
        let head_y = up[4] * 0.0 + up[5] * 40.0 + up[6] * 300.0;
        let depth = up[12] * 0.0 + up[13] * 40.0 + up[14] * 300.0;
        assert!(head_y / depth < 0.0, "looking up must put +40 world below the axis");
    }
}
