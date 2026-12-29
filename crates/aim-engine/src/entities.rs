//! Entity classification layer: per-engine `EntitySource` implementations on
//! top of the camera target reader.

use serde::Serialize;

use crate::chain::MemoryReader;
use crate::runtime::{read_targets_camera, ResolvedBindings, ScreenBox, ScreenTarget};
use crate::types::{BoneDef, Layout};
use crate::EngineResult;

/// One classified entity row pushed to the UI at 30 Hz.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassifiedEntity {
    /// Stable entity id (base address of the entity in game memory).
    pub id: u64,
    /// Team id.
    pub team: i32,
    /// Health; dead entities are already dropped by `classify`.
    pub health: i32,
    /// World position `[x, y, z]` of the aimed bone.
    pub world_pos: [f32; 3],
    /// Head-to-feet overlay box relative to the screen centre.
    pub screen_box: Option<ScreenBox>,
    /// Distance from the screen centre in pixels.
    pub distance: f32,
    /// `true` when the entity is on the local player's team.
    pub ally: bool,
}

/// Context every `EntitySource` reads against.
pub struct EntitySourceCtx<'a> {
    /// Process memory reader of the attached game.
    pub reader: &'a dyn MemoryReader,
    /// Resolved pointer chains and entity list.
    pub bindings: &'a ResolvedBindings,
    /// Entity layout (field offsets and stride).
    pub layout: &'a Layout,
    /// Bone definitions of the preset.
    pub bones: &'a [BoneDef],
    /// Aim bone name.
    pub bone: &'a str,
    /// Screen size in pixels.
    pub screen: (u32, u32),
    /// Aim FOV radius in pixels.
    pub fov_px: f32,
    /// Optional vertical FOV for the view-only camera projection.
    pub fov_y_deg: Option<f32>,
}

/// Reads entities from one game-engine family and classifies them.
pub trait EntitySource {
    /// Engine family name (matches `EntitySource::for_engine`).
    fn engine(&self) -> &'static str;

    /// Read and classify; the default implementation projects the camera
    /// target list, which every engine family currently shares.
    fn read(&self, ctx: &EntitySourceCtx<'_>) -> EngineResult<Vec<ClassifiedEntity>> {
        let read = read_targets_camera(
            ctx.reader,
            ctx.bindings,
            ctx.layout,
            ctx.bones,
            ctx.bone,
            ctx.screen,
            ctx.fov_px,
            ctx.fov_y_deg,
        )?;
        Ok(classify(&read.targets))
    }
}

/// Pure classification: drop dead and zero-position rows, mark allies and
/// sort by screen distance. No I/O, fully unit-testable.
pub fn classify(targets: &[ScreenTarget]) -> Vec<ClassifiedEntity> {
    let mut rows: Vec<ClassifiedEntity> = targets
        .iter()
        .filter(|t| t.health > 0)
        .filter(|t| t.world_pos != [0.0, 0.0, 0.0])
        .map(|t| ClassifiedEntity {
            id: t.id,
            team: t.team,
            health: t.health,
            world_pos: t.world_pos,
            screen_box: t.bbox,
            distance: t.distance_px,
            ally: !t.enemy,
        })
        .collect();
    rows.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    rows
}

/// Arena sandbox entities (`aimforge-arena` + `VirtualProcess`).
#[derive(Clone, Debug, Default)]
pub struct ArenaSource;

impl EntitySource for ArenaSource {
    fn engine(&self) -> &'static str {
        "arena"
    }
}

/// Unreal Engine games.
#[derive(Clone, Debug, Default)]
pub struct UnrealSource;

impl EntitySource for UnrealSource {
    fn engine(&self) -> &'static str {
        "unreal"
    }
}

/// Unity games (native or IL2CPP).
#[derive(Clone, Debug, Default)]
pub struct UnitySource;

impl EntitySource for UnitySource {
    fn engine(&self) -> &'static str {
        "unity"
    }
}

/// Source 2 games.
#[derive(Clone, Debug, Default)]
pub struct Source2Source;

impl EntitySource for Source2Source {
    fn engine(&self) -> &'static str {
        "source2"
    }
}

/// Fallback for unknown engine families.
#[derive(Clone, Debug, Default)]
pub struct GenericSource;

impl EntitySource for GenericSource {
    fn engine(&self) -> &'static str {
        "generic"
    }
}

/// Pick the source for an engine family name (trimmed, case-insensitive).
pub fn entity_source_for(name: &str) -> Box<dyn EntitySource> {
        match name.trim().to_lowercase().as_str() {
            "arena" => Box::new(ArenaSource),
            "unreal" => Box::new(UnrealSource),
            "unity" | "il2cpp" => Box::new(UnitySource),
            "source2" | "source" => Box::new(Source2Source),
            _ => Box::new(GenericSource),
        }
}
