//! Entity classification contract: dead rows vanish, allies never count as
//! enemies, ordering follows screen distance, and rows serialize camelCase.

use aim_engine::{classify, entity_source_for, ScreenBox, ScreenTarget};

fn target(
    id: u64,
    team: i32,
    health: i32,
    world_pos: [f32; 3],
    distance_px: f32,
    bbox: Option<ScreenBox>,
) -> ScreenTarget {
    ScreenTarget {
        index: id as u32,
        x: 0.0,
        y: 0.0,
        depth: 1.0,
        health,
        team,
        enemy: team != 1,
        visible: true,
        in_fov: true,
        distance_px,
        id,
        world_pos,
        bbox,
    }
}

#[test]
fn dead_entities_are_dropped() {
    let rows = classify(&[target(1, 2, 0, [10.0, 0.0, 0.0], 40.0, None)]);
    assert!(rows.is_empty());
}

#[test]
fn zero_position_entities_are_dropped() {
    let rows = classify(&[target(1, 2, 100, [0.0, 0.0, 0.0], 40.0, None)]);
    assert!(rows.is_empty());
}

#[test]
fn allies_and_enemies_are_marked_by_team() {
    let rows = classify(&[
        target(1, 1, 100, [10.0, 0.0, 0.0], 40.0, None),
        target(2, 2, 100, [20.0, 0.0, 0.0], 60.0, None),
    ]);
    assert_eq!(rows.len(), 2);
    assert!(rows[0].ally, "team 1 is the local team");
    assert!(!rows[1].ally);
}

#[test]
fn rows_are_sorted_by_distance() {
    let rows = classify(&[
        target(1, 2, 100, [10.0, 0.0, 0.0], 80.0, None),
        target(2, 2, 100, [20.0, 0.0, 0.0], 20.0, None),
        target(3, 2, 100, [30.0, 0.0, 0.0], 50.0, None),
    ]);
    let distances: Vec<f32> = rows.iter().map(|r| r.distance).collect();
    assert_eq!(distances, vec![20.0, 50.0, 80.0]);
}

#[test]
fn screen_box_passes_through() {
    let rows = classify(&[target(1, 2, 100, [10.0, 0.0, 0.0], 40.0, Some(ScreenBox { left: 1.0, top: 1.0, right: 1.0, bottom: 1.0 }))]);
    assert!(rows[0].screen_box.is_some());
}

#[test]
fn engine_selection_matches_family_names() {
    assert_eq!(entity_source_for("arena").engine(), "arena");
    assert_eq!(entity_source_for("Unreal").engine(), "unreal");
    assert_eq!(entity_source_for("il2cpp").engine(), "unity");
    assert_eq!(entity_source_for("source").engine(), "source2");
    assert_eq!(entity_source_for("  ").engine(), "generic");
    assert_eq!(entity_source_for("goldSrc").engine(), "generic");
}

#[test]
fn classified_rows_serialize_camel_case() {
    let rows = classify(&[target(7, 2, 100, [1.0, 2.0, 3.0], 40.0, None)]);
    let value = serde_json::to_value(&rows[0]).expect("serialize row");
    assert_eq!(value["id"], 7);
    assert_eq!(value["team"], 2);
    assert_eq!(value["health"], 100);
    assert_eq!(value["worldPos"], serde_json::json!([1.0, 2.0, 3.0]));
    assert_eq!(value["distance"], 40.0);
    assert_eq!(value["ally"], false);
    assert!(value.get("box").is_none(), "absent box is skipped");
}
