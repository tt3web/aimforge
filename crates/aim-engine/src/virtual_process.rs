//! Built-in simulated target process (`range9.exe`).
//!
//! The sandbox is a self-contained, deterministic memory image used by the
//! simulator, the UI preview and the tests. It plants a real AOB signature set
//! in a fake module, real pointer slots and a heap with 24 entities carrying
//! health / team / spotted flags and bone matrices, and a view-projection
//! matrix that pans slowly around the Y axis. [`VirtualProcess`] implements
//! [`MemoryReader`], so the exact same resolver, scanner, pointer scanner and
//! aim runtime run against it as against a real process.
//!
//! Memory map (all little-endian):
//!
//! * module `0x7FF6_1000_0000`, size `0x80000` (`kind = "image"`):
//!   * `+0x1000` entity-list code `48 8B 05 <disp32> 48 85 C0 74 12`
//!   * `+0x1100` local-player code `48 8B 0D <disp32> 4C 8B C1 48 85 C9`
//!   * `+0x1200` view-matrix code `48 8D 15 <disp32> F3 0F 10 02`
//!   * `+0x5000` `u64` pointer to the entity list
//!   * `+0x5100` `u64` pointer to the local player
//!   * `+0x6000` 4x4 `f32` view-projection matrix (row-major)
//! * heap `0x0000_0200_0000_0000`, size `0x200000` (`kind = "private"`):
//!   * `+0x10000` local player: `i32` health 100, `i32` team 2 (the ally
//!     team, so `team != local_team` marks team 1 as enemies), `u8` spotted 1
//!   * `+0x20000` 24 entities, stride `0x1C0`:
//!     `i32` health @0, `i32` team @4, `u8` spotted @8, `u64` bone-matrix
//!     pointer @0x10
//!   * `+0x80000 + i * 0x300` bone matrix of entity `i`: 16 bones x 48 bytes
//!     (3x4 `f32` row-major, position at bytes +12 / +28 / +44), bone 0
//!     pelvis, 4 chest, 5 neck, 6 head. (0x300 = 16 x 48; the spec's
//!     "+i * 0x100" cannot hold a full 16-bone matrix.)
//!
//! Entity population (matching the front-end preview):
//!
//! * allies (team 2): 3, 8, 13, 18, 21
//! * dead (health 0): 5, 11, 17
//! * unspotted (spotted 0): 4, 9, 14, 19, 22, 23
//! * every other entity is an enemy (team 1), so 10 enemies are alive and
//!   spotted; six of them always stay inside the default 240 px FOV and all
//!   ten stay on screen (`|x| <= ~845 px`, `|y| <= ~390 px`).
//!
//! Time starts at `2.0 s` (2000 ms); [`VirtualProcess::step`] advances it and
//! rewrites the view matrix, the entity fields and every bone matrix.

use crate::chain::{is_canonical_user, MemoryReader};
use crate::error::{EngineError, EngineResult, ErrorCode};
use crate::memory::RegionInfo;
use crate::types::{
    AimConfig, BoneDef, ChainRole, ChainStep, HotkeyConfig, Layout, OutputConfig, PointerChain,
    Preset, Provider, SignatureDef, SignatureKind, SinkKind,
};

/// Process name of the sandbox target.
pub const SANDBOX_PROCESS: &str = "range9.exe";
/// Module name that holds the sandbox signatures.
pub const SANDBOX_MODULE_NAME: &str = "range9.exe";
/// Load base of the sandbox module.
pub const SANDBOX_MODULE_BASE: u64 = 0x7FF6_1000_0000;
/// Size of the sandbox module image in bytes (512 KiB).
pub const SANDBOX_MODULE_SIZE: u64 = 0x80000;
/// Base of the sandbox heap.
pub const SANDBOX_HEAP_BASE: u64 = 0x0000_0200_0000_0000;
/// Size of the sandbox heap in bytes (2 MiB).
pub const SANDBOX_HEAP_SIZE: u64 = 0x200000;
/// Virtual screen size of the sandbox, `(width, height)`.
pub const SANDBOX_SCREEN: (u32, u32) = (1920, 1080);

/// Number of entities in the sandbox entity list.
pub const SANDBOX_ENTITY_COUNT: u32 = 24;
/// Byte stride between sandbox entities.
pub const SANDBOX_STRIDE: u32 = 0x1C0;
/// Absolute address of the sandbox entity list (heap + `0x20000`).
pub const SANDBOX_ENTITY_LIST: u64 = SANDBOX_HEAP_BASE + 0x20000;
/// Absolute address of the sandbox local player struct (heap + `0x10000`).
pub const SANDBOX_LOCAL_PLAYER: u64 = SANDBOX_HEAP_BASE + 0x10000;
/// Absolute address of the sandbox view matrix (module + `0x6000`).
pub const SANDBOX_VIEW_MATRIX: u64 = SANDBOX_MODULE_BASE + 0x6000;
/// Absolute address of the module slot that points at the entity list.
pub const SANDBOX_ENTITY_LIST_SLOT: u64 = SANDBOX_MODULE_BASE + 0x5000;
/// Absolute address of the module slot that points at the local player.
pub const SANDBOX_LOCAL_PLAYER_SLOT: u64 = SANDBOX_MODULE_BASE + 0x5100;

/// File offset of the fake PE header inside the sandbox module.
const PE_HEADER_OFFSET: usize = 0x80;
/// `.text` section of the sandbox module: executable code, 16 KiB.
const TEXT_RVA: usize = 0x1000;
const TEXT_SIZE: usize = 0x4000;
/// `.rdata` section of the sandbox module: pointer slots and the view matrix.
const RDATA_RVA: usize = 0x5000;
const RDATA_SIZE: usize = 0x3000;

/// Code offset of the entity-list signature inside the module.
const CODE_ENTITY_LIST: usize = 0x1000;
/// Code offset of the local-player signature inside the module.
const CODE_LOCAL_PLAYER: usize = 0x1100;
/// Code offset of the view-matrix signature inside the module.
const CODE_VIEW_MATRIX: usize = 0x1200;
/// Module offset of the entity-list pointer slot.
const SLOT_ENTITY_LIST: usize = 0x5000;
/// Module offset of the local-player pointer slot.
const SLOT_LOCAL_PLAYER: usize = 0x5100;
/// Module offset of the view matrix.
const VIEW_MATRIX_OFFSET: usize = 0x6000;

/// Heap offset of the local player struct.
const LOCAL_PLAYER_OFFSET: usize = 0x10000;
/// Heap offset of the entity list.
const ENTITY_LIST_OFFSET: usize = 0x20000;
/// Heap offset of the first entity's bone matrix.
const BONES_OFFSET: usize = 0x80000;
/// Byte stride between entity bone matrices in the heap: 16 bones x 48 bytes
/// = 0x300 bytes per entity (a 0x100 stride cannot hold 16 bones, and bone 6
/// alone ends at byte 0x150).
const BONE_MATRIX_STRIDE: usize = BONES_PER_ENTITY * BONE_SIZE;
/// Number of bones per bone matrix.
const BONES_PER_ENTITY: usize = 16;
/// Size in bytes of one bone (3x4 `f32` row-major).
const BONE_SIZE: usize = 48;
/// Byte offset of the entity bone-matrix pointer inside an entity.
const ENTITY_BONE_POINTER_OFFSET: usize = 0x10;

/// `f = 1 / tan(50° / 2)` (vertical FOV 50°).
const FOCAL: f32 = 2.144_506_9;
/// Screen aspect ratio (1920x1080).
const ASPECT: f32 = 16.0 / 9.0;
/// Horizontal position oscillation amplitude, in screen-width fractions.
const AMP_X: f32 = 0.06;
/// Vertical position oscillation amplitude, in screen-height fractions.
const AMP_Y: f32 = 0.045;
/// Depth oscillation amplitude, in world units.
const AMP_Z: f32 = 300.0;
/// Horizontal oscillation angular speed.
const OMEGA_X: f32 = 0.35;
/// Vertical oscillation angular speed.
const OMEGA_Y: f32 = 0.45;
/// Depth oscillation angular speed.
const OMEGA_Z: f32 = 0.17;
/// Camera yaw amplitude (`0.10 * sin(t * 0.25)`).
const YAW_AMPLITUDE: f32 = 0.10;
/// Camera yaw angular speed.
const YAW_SPEED: f32 = 0.25;
/// LCG seed used for the deterministic per-entity parameters.
const SEED: u32 = 0xA1F0_1234;

/// Team id of the local player and of the ally entities.
pub const SANDBOX_ALLY_TEAM: u32 = 2;
/// Team id of the enemy entities.
pub const SANDBOX_ENEMY_TEAM: u32 = 1;
/// Indices of the ally entities (team 2); all other entities are enemies.
const ALLY_INDEXES: [u32; 5] = [3, 8, 13, 18, 21];
/// Indices of the dead entities (health 0).
const DEAD_INDEXES: [u32; 3] = [5, 11, 17];
/// Indices of the unspotted entities (`spotted = 0`).
const HIDDEN_INDEXES: [u32; 6] = [4, 9, 14, 19, 22, 23];

/// Desired screen position (x fraction of half-width, y fraction of half-height
/// with positive = up) and base depth of each entity. Chosen so ten visible
/// enemies stay on screen at all times with at least six inside the 240 px
/// FOV while the camera yaw pans ±0.10 rad.
const ENTITY_SPREAD: [(f32, f32); SANDBOX_ENTITY_COUNT as usize] = [
    (0.00, 0.10),
    (-0.14, 0.05),
    (0.15, 0.07),
    (0.30, 0.36),
    (-0.44, -0.40),
    (-0.26, 0.46),
    (-0.05, 0.22),
    (0.07, -0.14),
    (-0.34, 0.30),
    (-0.68, 0.14),
    (-0.12, -0.18),
    (0.36, 0.44),
    (0.48, 0.32),
    (0.60, 0.12),
    (0.06, 0.64),
    (-0.55, -0.28),
    (0.72, -0.42),
    (0.82, -0.28),
    (-0.60, -0.12),
    (0.44, -0.62),
    (-0.78, 0.50),
    (0.24, -0.40),
    (-0.22, 0.56),
    (0.62, 0.36),
];

/// Vertical offset in world units (cm) of each bone relative to the entity
/// origin: pelvis -20, chest +10, neck +25, head +40, feet -95 (bone 15, used
/// by the head-to-feet overlay box).
const BONE_OFFSETS: [f32; BONES_PER_ENTITY] = [
    -20.0, -12.0, -5.0, 2.0, 10.0, 25.0, 40.0, 36.0, 32.0, 28.0, 24.0, 20.0, 16.0, 12.0, 8.0, -95.0,
];

/// Deterministic per-entity parameters derived from the LCG.
#[derive(Clone, Copy, Debug)]
struct EntitySeed {
    fx0: f32,
    fy0: f32,
    z0: f32,
    phase: f32,
    health: i32,
    team: i32,
    spotted: bool,
}

/// Simulated target process implementing [`MemoryReader`].
#[derive(Clone)]
pub struct VirtualProcess {
    module: Vec<u8>,
    heap: Vec<u8>,
    time_ms: f64,
    seeds: Vec<EntitySeed>,
}

impl Default for VirtualProcess {
    fn default() -> Self {
        Self::new()
    }
}

impl VirtualProcess {
    /// Creates the sandbox at `t = 2.0 s` with the whole scene planted.
    pub fn new() -> Self {
        let mut process = Self {
            module: vec![0u8; SANDBOX_MODULE_SIZE as usize],
            heap: vec![0u8; SANDBOX_HEAP_SIZE as usize],
            time_ms: 2000.0,
            seeds: build_seeds(),
        };
        plant_pe_header(&mut process.module);
        plant_module(&mut process.module);
        plant_local_player(&mut process.heap);
        process.rewrite_scene();
        process
    }

    /// Advances the simulated clock by `dt_ms` milliseconds (ignored when not
    /// finite or not positive) and rewrites the scene.
    pub fn step(&mut self, dt_ms: f64) {
        if dt_ms.is_finite() && dt_ms > 0.0 {
            self.time_ms += dt_ms;
        }
        self.rewrite_scene();
    }

    /// Current simulated time in milliseconds (starts at `2000.0`).
    pub fn time_ms(&self) -> f64 {
        self.time_ms
    }

    /// The sandbox module image (code, slots and the current view matrix).
    pub fn module_bytes(&self) -> &[u8] {
        &self.module
    }

    /// The sandbox heap image (local player, entities and bone matrices).
    pub fn heap_bytes(&self) -> &[u8] {
        &self.heap
    }

    /// Current yaw in radians (`0.10 * sin(t * 0.25)`).
    pub fn yaw_rad(&self) -> f32 {
        let t = (self.time_ms / 1000.0) as f32;
        YAW_AMPLITUDE * (t * YAW_SPEED).sin()
    }

    /// Rewrites view matrix, entity fields and bone matrices for the current
    /// time.
    fn rewrite_scene(&mut self) {
        let t = (self.time_ms / 1000.0) as f32;
        let yaw = YAW_AMPLITUDE * (t * YAW_SPEED).sin();
        let (sin_yaw, cos_yaw) = yaw.sin_cos();
        let focal_x = FOCAL / ASPECT;

        // View-projection matrix, row-major: the world rotated around Y by
        // `yaw`, then the FOV-50° projection. row0 = [f/aspect*cos, 0,
        // -f/aspect*sin, 0], row1 = [0, f, 0, 0], row2 = zeros,
        // row3 = [sin, 0, cos, 0].
        let view: [f32; 16] = [
            focal_x * cos_yaw,
            0.0,
            -focal_x * sin_yaw,
            0.0,
            0.0,
            FOCAL,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            sin_yaw,
            0.0,
            cos_yaw,
            0.0,
        ];
        for (index, value) in view.iter().enumerate() {
            write_f32(&mut self.module, VIEW_MATRIX_OFFSET + index * 4, *value);
        }

        for (index, seed) in self.seeds.iter().enumerate() {
            let fx = seed.fx0 + AMP_X * (t * OMEGA_X + seed.phase).sin();
            let fy = seed.fy0 + AMP_Y * (t * OMEGA_Y + seed.phase * 0.7).sin();
            let z = (seed.z0 + AMP_Z * (t * OMEGA_Z + seed.phase * 1.3).cos()).max(1.0);
            // World position that still projects to the desired screen offset
            // under the current yaw: clip.x/clip.w = fx, clip.y/clip.w = fy.
            // This keeps the target layout stable on screen while the camera
            // pans (entities compensate the pan by moving sideways).
            let rho = (fx * cos_yaw + focal_x * sin_yaw) / (focal_x * cos_yaw - fx * sin_yaw);
            let world_x = rho * z;
            let world_y = fy * (rho * sin_yaw + cos_yaw) / FOCAL * z;

            let bone_base = BONES_OFFSET + index * BONE_MATRIX_STRIDE;
            for (bone_index, vertical) in BONE_OFFSETS.iter().enumerate() {
                // 3x4 row-major transform: identity rotation with translation
                // at +12 (x), +28 (y), +44 (z).
                let bone: [f32; 12] = [
                    1.0,
                    0.0,
                    0.0,
                    world_x,
                    0.0,
                    1.0,
                    0.0,
                    world_y + *vertical,
                    0.0,
                    0.0,
                    1.0,
                    z,
                ];
                let at = bone_base + bone_index * BONE_SIZE;
                for (component, value) in bone.iter().enumerate() {
                    write_f32(&mut self.heap, at + component * 4, *value);
                }
            }

            let entity = ENTITY_LIST_OFFSET + index * SANDBOX_STRIDE as usize;
            write_i32(&mut self.heap, entity, seed.health);
            write_i32(&mut self.heap, entity + 4, seed.team);
            if let Some(slot) = self.heap.get_mut(entity + 8) {
                *slot = u8::from(seed.spotted);
            }
            if let Some(pad) = self.heap.get_mut(entity + 9..entity + 16) {
                pad.fill(0);
            }
            write_u64(
                &mut self.heap,
                entity + ENTITY_BONE_POINTER_OFFSET,
                SANDBOX_HEAP_BASE + bone_base as u64,
            );
        }
    }
}

impl MemoryReader for VirtualProcess {
    fn read(&self, address: u64, out: &mut [u8]) -> EngineResult<()> {
        if out.is_empty() {
            return Ok(());
        }
        let Some(end) = address.checked_add(out.len() as u64) else {
            return Err(sandbox_read_error(address, out.len()));
        };
        if let Some((offset, len)) = locate(address, end, SANDBOX_MODULE_BASE, SANDBOX_MODULE_SIZE)
        {
            if let Some(source) = self.module.get(offset..offset + len) {
                out.copy_from_slice(source);
                return Ok(());
            }
        }
        if let Some((offset, len)) = locate(address, end, SANDBOX_HEAP_BASE, SANDBOX_HEAP_SIZE) {
            if let Some(source) = self.heap.get(offset..offset + len) {
                out.copy_from_slice(source);
                return Ok(());
            }
        }
        Err(sandbox_read_error(address, out.len()))
    }

    fn is_readable(&self, address: u64, len: usize) -> bool {
        if len == 0 {
            return true;
        }
        let Some(end) = address.checked_add(len as u64) else {
            return false;
        };
        locate(address, end, SANDBOX_MODULE_BASE, SANDBOX_MODULE_SIZE).is_some()
            || locate(address, end, SANDBOX_HEAP_BASE, SANDBOX_HEAP_SIZE).is_some()
    }

    fn regions(&self) -> EngineResult<Vec<RegionInfo>> {
        Ok(vec![
            RegionInfo {
                base: SANDBOX_MODULE_BASE,
                size: SANDBOX_MODULE_SIZE,
                readable: true,
                writable: true,
                executable: true,
                kind: "image".to_string(),
            },
            RegionInfo {
                base: SANDBOX_HEAP_BASE,
                size: SANDBOX_HEAP_SIZE,
                readable: true,
                writable: true,
                executable: false,
                kind: "private".to_string(),
            },
        ])
    }
}

/// Canonical check helper kept for callers that validate sandbox addresses.
pub fn sandbox_is_user_address(address: u64) -> bool {
    is_canonical_user(address)
}

fn sandbox_read_error(address: u64, len: usize) -> EngineError {
    EngineError::new(
        ErrorCode::ReadFailed,
        format!("read of {len} bytes at 0x{address:X} failed: address is not mapped in sandbox process '{SANDBOX_PROCESS}'"),
    )
}

/// If `[start, end)` lies inside `[base, base + size)`, returns `(offset, len)`.
fn locate(start: u64, end: u64, base: u64, size: u64) -> Option<(usize, usize)> {
    let region_end = base.checked_add(size)?;
    if start < base || end > region_end || end < start {
        return None;
    }
    let offset = (start - base) as usize;
    let len = (end - start) as usize;
    if (offset as u64) > size || (len as u64) > size - offset as u64 {
        return None;
    }
    Some((offset, len))
}

fn write_f32(buffer: &mut [u8], offset: usize, value: f32) {
    if let Some(slot) = buffer.get_mut(offset..offset + 4) {
        slot.copy_from_slice(&value.to_le_bytes());
    }
}

fn write_i32(buffer: &mut [u8], offset: usize, value: i32) {
    if let Some(slot) = buffer.get_mut(offset..offset + 4) {
        slot.copy_from_slice(&value.to_le_bytes());
    }
}

fn write_u16(buffer: &mut [u8], offset: usize, value: u16) {
    if let Some(slot) = buffer.get_mut(offset..offset + 2) {
        slot.copy_from_slice(&value.to_le_bytes());
    }
}

fn write_u32(buffer: &mut [u8], offset: usize, value: u32) {
    if let Some(slot) = buffer.get_mut(offset..offset + 4) {
        slot.copy_from_slice(&value.to_le_bytes());
    }
}

fn write_u64(buffer: &mut [u8], offset: usize, value: u64) {
    if let Some(slot) = buffer.get_mut(offset..offset + 8) {
        slot.copy_from_slice(&value.to_le_bytes());
    }
}

/// mulberry32-style deterministic generator, returning values in `[0, 1)`.
fn mulberry32(seed: u32) -> impl FnMut() -> f32 {
    let mut state = seed;
    move || {
        state = state.wrapping_add(0x6D2B_79F5);
        let mut t = state;
        t = (t ^ (t >> 15)).wrapping_mul(1 | t);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t));
        let out = t ^ (t >> 14);
        (out as f64 / 4_294_967_296.0) as f32
    }
}

fn index_in(list: &[u32], index: u32) -> bool {
    list.contains(&index)
}

fn build_seeds() -> Vec<EntitySeed> {
    let mut seeds = Vec::with_capacity(SANDBOX_ENTITY_COUNT as usize);
    for index in 0..SANDBOX_ENTITY_COUNT {
        let mut next = mulberry32(SEED.wrapping_add(index.wrapping_mul(7919)));
        let r1 = next();
        let _r2 = next();
        let r3 = next();
        let r4 = next();
        let (fx0, fy0) = ENTITY_SPREAD[index as usize];
        let alive = !index_in(&DEAD_INDEXES, index);
        let health = if alive {
            40 + (r1 * 60.0).floor() as i32
        } else {
            0
        };
        let team = if index_in(&ALLY_INDEXES, index) {
            SANDBOX_ALLY_TEAM as i32
        } else {
            SANDBOX_ENEMY_TEAM as i32
        };
        let spotted = !index_in(&HIDDEN_INDEXES, index);
        seeds.push(EntitySeed {
            fx0,
            fy0,
            z0: 1200.0 + r3 * 1800.0,
            phase: r4 * std::f32::consts::TAU,
            health,
            team,
            spotted,
        });
    }
    seeds
}

/// Plants a minimal PE32+ header so the sandbox module goes through the same
/// PE-section scanner as a real module: DOS header -> NT headers -> optional
/// header (`SizeOfImage`) -> section table with `.text`
/// (`IMAGE_SCN_MEM_EXECUTE`) and `.rdata` (initialized data, read-only).
fn plant_pe_header(module: &mut [u8]) {
    module[0..2].copy_from_slice(b"MZ");
    write_u32(module, 0x3C, PE_HEADER_OFFSET as u32);
    module[PE_HEADER_OFFSET..PE_HEADER_OFFSET + 4].copy_from_slice(b"PE\0\0");
    let file = PE_HEADER_OFFSET + 4;
    write_u16(module, file, 0x8664); // Machine: AMD64
    write_u16(module, file + 2, 2); // NumberOfSections
    write_u16(module, file + 16, 0xF0); // SizeOfOptionalHeader
    write_u16(module, file + 18, 0x0022); // Characteristics: executable | large address aware
    let optional = file + 20;
    write_u16(module, optional, 0x20B); // Magic: PE32+
    write_u32(module, optional + 32, 0x1000); // SectionAlignment
    write_u32(module, optional + 36, 0x200); // FileAlignment
    write_u32(module, optional + 56, SANDBOX_MODULE_SIZE as u32); // SizeOfImage
    write_u32(module, optional + 60, 0x400); // SizeOfHeaders
    let table = optional + 0xF0;
    plant_pe_section(
        module,
        table,
        b".text",
        TEXT_SIZE as u32,
        TEXT_RVA as u32,
        0x6000_0020, // CNT_CODE | MEM_EXECUTE | MEM_READ
    );
    plant_pe_section(
        module,
        table + 40,
        b".rdata",
        RDATA_SIZE as u32,
        RDATA_RVA as u32,
        0x4000_0040, // CNT_INITIALIZED_DATA | MEM_READ
    );
}

/// Writes one 40-byte `IMAGE_SECTION_HEADER` (name, sizes, RVA, characteristics).
fn plant_pe_section(
    module: &mut [u8],
    at: usize,
    name: &[u8],
    virtual_size: u32,
    rva: u32,
    characteristics: u32,
) {
    let len = name.len().min(8);
    module[at..at + len].copy_from_slice(&name[..len]);
    write_u32(module, at + 8, virtual_size); // VirtualSize
    write_u32(module, at + 12, rva); // VirtualAddress
    write_u32(module, at + 16, virtual_size); // SizeOfRawData
    write_u32(module, at + 36, characteristics); // Characteristics
}

/// Plants the three AOB signatures and the two module pointer slots.
fn plant_module(module: &mut [u8]) {
    // Entity list: `48 8B 05 <disp32> 48 85 C0 74 12`, disp targets slot 0x5000.
    let entity_disp = (SLOT_ENTITY_LIST as i64) - (CODE_ENTITY_LIST as i64 + 7);
    let entity_code: [u8; 12] = [0x48, 0x8B, 0x05, 0, 0, 0, 0, 0x48, 0x85, 0xC0, 0x74, 0x12];
    if let Some(slot) = module.get_mut(CODE_ENTITY_LIST..CODE_ENTITY_LIST + 12) {
        slot.copy_from_slice(&entity_code);
        slot[3..7].copy_from_slice(&(entity_disp as i32).to_le_bytes());
    }
    // Local player: `48 8B 0D <disp32> 4C 8B C1 48 85 C9`, disp targets 0x5100.
    let local_disp = (SLOT_LOCAL_PLAYER as i64) - (CODE_LOCAL_PLAYER as i64 + 7);
    let local_code: [u8; 13] = [
        0x48, 0x8B, 0x0D, 0, 0, 0, 0, 0x4C, 0x8B, 0xC1, 0x48, 0x85, 0xC9,
    ];
    if let Some(slot) = module.get_mut(CODE_LOCAL_PLAYER..CODE_LOCAL_PLAYER + 13) {
        slot.copy_from_slice(&local_code);
        slot[3..7].copy_from_slice(&(local_disp as i32).to_le_bytes());
    }
    // View matrix: `48 8D 15 <disp32> F3 0F 10 02`, disp targets 0x6000.
    let view_disp = (VIEW_MATRIX_OFFSET as i64) - (CODE_VIEW_MATRIX as i64 + 7);
    let view_code: [u8; 11] = [0x48, 0x8D, 0x15, 0, 0, 0, 0, 0xF3, 0x0F, 0x10, 0x02];
    if let Some(slot) = module.get_mut(CODE_VIEW_MATRIX..CODE_VIEW_MATRIX + 11) {
        slot.copy_from_slice(&view_code);
        slot[3..7].copy_from_slice(&(view_disp as i32).to_le_bytes());
    }
    write_u64(module, SLOT_ENTITY_LIST, SANDBOX_ENTITY_LIST);
    write_u64(module, SLOT_LOCAL_PLAYER, SANDBOX_LOCAL_PLAYER);
}

/// Plants the local player struct: health 100, team 2 (the ally team), spotted 1.
///
/// The runtime classifies `enemy = team != local_team`; storing the ally team
/// (`2`) here makes team `1` entities enemies and team `2` entities allies,
/// which is exactly the population documented above (and the front-end
/// preview). A local team of `0` would mark the team-2 allies as enemies
/// because `2 != 0`.
fn plant_local_player(heap: &mut [u8]) {
    write_i32(heap, LOCAL_PLAYER_OFFSET, 100);
    write_i32(heap, LOCAL_PLAYER_OFFSET + 4, SANDBOX_ALLY_TEAM as i32);
    if let Some(slot) = heap.get_mut(LOCAL_PLAYER_OFFSET + 8) {
        *slot = 1;
    }
}

/// The default sandbox preset (`Range 9 · Default`), wired to
/// [`VirtualProcess`] through the `Mem` provider and the `Virtual` sink.
pub fn sandbox_preset() -> Preset {
    Preset {
        schema_version: 1,
        id: "preset_sandbox_default".to_string(),
        game_id: "range9".to_string(),
        name: "Range 9 · Default".to_string(),
        game: "Range 9".to_string(),
        build: "1.0.0-sim".to_string(),
        provider: Provider::Mem,
        process: SANDBOX_PROCESS.to_string(),
        module: SANDBOX_MODULE_NAME.to_string(),
        sigset: vec![
            SignatureDef {
                id: "sig_entity_list".to_string(),
                label: "Entity list".to_string(),
                pattern: "48 8B 05 ?? ?? ?? ?? 48 85 C0 74 12".to_string(),
                kind: SignatureKind::Rip32,
                xref_offset: Some(3),
                addend: 0,
            },
            SignatureDef {
                id: "sig_local_player".to_string(),
                label: "Local player".to_string(),
                pattern: "48 8B 0D ?? ?? ?? ?? 4C 8B C1 48 85 C9".to_string(),
                kind: SignatureKind::Rip32,
                xref_offset: Some(3),
                addend: 0,
            },
            SignatureDef {
                id: "sig_view_matrix".to_string(),
                label: "View matrix".to_string(),
                pattern: "48 8D 15 ?? ?? ?? ?? F3 0F 10 02".to_string(),
                kind: SignatureKind::Rip32,
                xref_offset: Some(3),
                addend: 0,
            },
        ],
        chains: vec![
            PointerChain {
                id: "chain_entity_list".to_string(),
                role: ChainRole::EntityList,
                label: "Entity list".to_string(),
                signature_id: "sig_entity_list".to_string(),
                base_offset: 0,
                steps: vec![ChainStep {
                    offset: 0,
                    deref: true,
                }],
                count_offset: None,
                max_slots: None,
            },
            PointerChain {
                id: "chain_local_player".to_string(),
                role: ChainRole::LocalPlayer,
                label: "Local player".to_string(),
                signature_id: "sig_local_player".to_string(),
                base_offset: 0,
                steps: vec![ChainStep {
                    offset: 0,
                    deref: true,
                }],
                count_offset: None,
                max_slots: None,
            },
            PointerChain {
                id: "chain_view_matrix".to_string(),
                role: ChainRole::ViewMatrix,
                label: "View matrix".to_string(),
                signature_id: "sig_view_matrix".to_string(),
                base_offset: 0,
                steps: Vec::new(),
                count_offset: None,
                max_slots: None,
            },
        ],
        layout: Layout {
            stride: SANDBOX_STRIDE,
            health: 0,
            team: 4,
            spotted: 8,
            bonematrix: 16,
            bone_stride: 48,
            entity_count: SANDBOX_ENTITY_COUNT,
        },
        bones: vec![
            BoneDef {
                name: "pelvis".to_string(),
                index: 0,
            },
            BoneDef {
                name: "chest".to_string(),
                index: 4,
            },
            BoneDef {
                name: "neck".to_string(),
                index: 5,
            },
            BoneDef {
                name: "head".to_string(),
                index: 6,
            },
            BoneDef {
                name: "feet".to_string(),
                index: 15,
            },
        ],
        aim: AimConfig {
            smoothing: 0.35,
            deadzone_px: 3.0,
            fov_px: 240.0,
            max_step: 28.0,
            predict_ms: 40.0,
            bone: "head".to_string(),
            fov_y_deg: None,
        },
        output: OutputConfig {
            sink: SinkKind::Virtual,
            port: String::new(),
            hz: 60,
        },
        angle: None,
        hotkeys: HotkeyConfig {
            toggle: "F6".to_string(),
            panic: "F8".to_string(),
            cycle_bone: "F7".to_string(),
        },
        created_at: "2026-01-01T00:00:00Z".to_string(),
        updated_at: "2026-01-01T00:00:00Z".to_string(),
    }
}
