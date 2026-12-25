use nalgebra_glm::{vec3, Vec3};

use super::*;
use crate::test_shapes::*;
use crate::WalkBox;

fn length(path: &Path) -> f32 {
    path.points
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).norm())
        .sum()
}

/// Whether the way between the points stays the agent's radius away from a
/// block, less what the grid's cells may take from it.
fn keeps_away_from_block(path: &Path, center: Vec3, half_extents: Vec3) -> bool {
    path.points.windows(2).all(|pair| {
        (0..=100).all(|step| {
            let point = pair[0].lerp(&pair[1], step as f32 / 100.0);
            let outside = (point - center).abs() - half_extents;
            let away = vec3(outside.x.max(0.0), 0.0, outside.z.max(0.0));
            away.norm() > AGENT.radius * 0.5
        })
    })
}

#[test]
fn a_path_over_open_ground_is_straight() {
    let mesh = generate(&[ground()]);
    let (start, target) = (vec3(-8.0, 0.0, -7.0), vec3(8.0, 0.0, 6.0));
    let path = mesh.find_path(start, target).unwrap();
    assert_eq!(path.points.len(), 2, "{path:?}");
    assert!(!path.is_partial);
    assert!((path.points[0] - start).norm() < 0.3);
    assert!((path.points[1] - target).norm() < 0.3);
}

#[test]
fn a_path_goes_around_a_wall_and_turns_only_at_its_corners() {
    let (center, half_extents) = (vec3(0.0, 1.5, 0.0), vec3(0.5, 1.5, 6.0));
    let mesh = generate(&[ground(), block(center, half_extents)]);
    let path = mesh
        .find_path(vec3(-6.0, 0.0, 1.0), vec3(6.0, 0.0, 1.0))
        .unwrap();
    assert!(!path.is_partial);
    assert!(
        keeps_away_from_block(&path, center, half_extents),
        "{path:?}"
    );
    // It passes the end at Z = 6, which is nearer than the one at -6, with at
    // most two turns at each corner.
    let turns = &path.points[1..path.points.len() - 1];
    assert!((1..=4).contains(&turns.len()), "{path:?}");
    assert!(
        turns
            .iter()
            .all(|turn| turn.x.abs() < 1.5 && (6.0..7.5).contains(&turn.z)),
        "{path:?}"
    );
    assert!(length(&path) < 18.5, "{path:?}");
}

#[test]
fn a_path_turns_both_ways_between_two_walls() {
    let half_extents = vec3(0.5, 1.5, 7.0);
    let walls = [vec3(-3.0, 1.5, -3.0), vec3(3.0, 1.5, 3.0)];
    let mesh = generate(&[
        ground(),
        block(walls[0], half_extents),
        block(walls[1], half_extents),
    ]);
    let (start, target) = (vec3(-7.0, 0.0, -7.0), vec3(7.0, 0.0, 7.0));
    let there = mesh.find_path(start, target).unwrap();
    let back = mesh.find_path(target, start).unwrap();
    for path in [&there, &back] {
        assert!(!path.is_partial);
        for wall in walls {
            assert!(keeps_away_from_block(path, wall, half_extents), "{path:?}");
        }
    }
    assert!((length(&there) - length(&back)).abs() < 0.5);
}

#[test]
fn a_path_goes_up_a_ramp_onto_a_platform() {
    let mesh = generate(&[
        ground(),
        ramp(1.5),
        block(vec3(6.0, 0.75, 0.0), vec3(2.0, 0.75, 2.0)),
    ]);
    // The platform is too high to climb from the side next to the start.
    let path = mesh
        .find_path(vec3(6.0, 0.0, 6.0), vec3(6.0, 1.5, 0.0))
        .unwrap();
    assert!(!path.is_partial, "{path:?}");
    assert!((path.points.last().unwrap().y - 1.5).abs() < 0.3);
    assert!(
        path.points.iter().any(|point| point.x < 1.5),
        "it must go to the foot of the ramp: {path:?}"
    );
}

#[test]
fn a_path_uses_a_gap_only_when_the_agent_fits() {
    let with_gap = |gap: f32| {
        let half = (10.0 - gap * 0.5) * 0.5;
        let wall = |side: f32| {
            block(
                vec3(0.0, 1.5, side * (gap * 0.5 + half)),
                vec3(0.5, 1.5, half),
            )
        };
        generate(&[ground(), wall(-1.0), wall(1.0)])
            .find_path(vec3(-5.0, 0.0, 0.0), vec3(5.0, 0.0, 0.0))
            .unwrap()
    };
    let wide = with_gap(AGENT.radius * 2.0 + 0.8);
    assert!(!wide.is_partial, "{wide:?}");
    let narrow = with_gap(AGENT.radius * 2.0 - 0.1);
    assert!(narrow.is_partial, "{narrow:?}");
    assert!(narrow.points.last().unwrap().x < 0.0, "{narrow:?}");
}

#[test]
fn an_unreachable_target_gives_a_path_to_the_nearest_reachable_point() {
    // An island beyond a gap in the ground.
    let mesh = generate(&[
        block(vec3(-5.0, -0.5, 0.0), vec3(4.0, 0.5, 8.0)),
        block(vec3(6.0, -0.5, 0.0), vec3(4.0, 0.5, 8.0)),
    ]);
    let path = mesh
        .find_path(vec3(-7.0, 0.0, -5.0), vec3(6.0, 0.0, 3.0))
        .unwrap();
    assert!(path.is_partial);
    let end = path.points.last().unwrap();
    assert!((-2.0..-1.0).contains(&end.x), "{end}");
    assert!((end.z - 3.0).abs() < 0.3, "{end}");
}

#[test]
fn a_target_away_from_the_mesh_is_partial_and_one_at_a_wall_is_not() {
    let mesh = generate(&[ground(), block(vec3(0.0, 1.5, 0.0), vec3(0.5, 1.5, 6.0))]);
    let start = vec3(-6.0, 0.0, 0.0);
    let is_partial = |target| mesh.find_path(start, target).unwrap().is_partial;
    assert!(is_partial(vec3(-15.0, 0.0, 0.0)));
    assert!(is_partial(vec3(-6.0, 6.0, 0.0)));
    assert!(!is_partial(vec3(-0.55, 0.0, 0.0)));
}

#[test]
fn a_target_on_a_ledge_too_high_to_climb_is_partial() {
    // The top is too narrow to be on the mesh.
    let mesh = generate(&[ground(), block(vec3(0.0, 0.75, 0.0), vec3(0.3, 0.75, 0.3))]);
    let path = mesh
        .find_path(vec3(-6.0, 0.0, 0.0), vec3(0.0, 1.5, 0.0))
        .unwrap();
    assert!(path.is_partial, "{path:?}");
}

#[test]
fn a_target_on_a_smooth_mound_is_reached() {
    let mesh = generate(&[mound()]);
    for x in -13..=13 {
        for z in -13..=13 {
            let (x, z) = (x as f32 * 0.3, z as f32 * 0.3);
            let target = vec3(x, mound_height(x, z), z);
            let path = mesh.find_path(vec3(-8.0, 0.0, -8.0), target).unwrap();
            assert!(!path.is_partial, "{target}: {path:?}");
        }
    }
}

#[test]
fn targets_on_wide_rolling_hills_are_reached() {
    let height = |x: f32, z: f32| (x * 0.35).sin() * 1.2 + (z * 0.27).cos() * 1.2;
    let walk_box = WalkBox {
        min: vec3(-50.0, -5.0, -50.0),
        max: vec3(50.0, 8.0, 50.0),
    };
    let mesh = NavMesh::generate(&[uneven(50.0, height)], &walk_box, &AGENT).unwrap();
    let on_ground = |x: i32, z: i32| {
        let (x, z) = (x as f32 * 4.7, z as f32 * 4.7);
        vec3(x, height(x, z), z)
    };
    for x in -10..=10 {
        for z in -10..=10 {
            let target = on_ground(x, z);
            let path = mesh.find_path(on_ground(0, 0), target).unwrap();
            assert!(!path.is_partial, "{target}: {path:?}");
        }
    }
}

#[test]
fn a_path_to_where_it_starts_is_one_point() {
    let mesh = generate(&[ground()]);
    let point = vec3(1.0, 0.0, 1.0);
    let path = mesh.find_path(point, point).unwrap();
    assert_eq!(path.points.len(), 1);
    assert!(!path.is_partial);
}

#[test]
fn an_empty_mesh_has_no_paths() {
    let path = generate(&[]).find_path(Vec3::zeros(), vec3(1.0, 0.0, 0.0));
    assert_eq!(path, None);
}

#[test]
fn the_same_search_gives_the_same_path() {
    let shapes: Vec<_> = (0..5)
        .flat_map(|x| (0..5).map(move |z| (x, z)))
        .map(|(x, z)| {
            block(
                vec3(x as f32 * 3.5 - 7.0, 1.0, z as f32 * 3.5 - 7.0),
                vec3(0.6, 1.0, 0.6),
            )
        })
        .chain([ground()])
        .collect();
    let (start, target) = (vec3(-9.0, 0.0, -9.0), vec3(9.0, 0.0, 9.0));
    let path = generate(&shapes).find_path(start, target);
    assert_eq!(path, generate(&shapes).find_path(start, target));
    let path = path.unwrap();
    assert!(!path.is_partial);
    // The straight line is 25.5 long.
    assert!(length(&path) < 27.5, "{path:?}");
}
