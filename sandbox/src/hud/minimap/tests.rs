use super::*;
use crate::arena::ComponentArena;
use calyx_engine::component::{ColliderShape, ComponentCollider};
use calyx_engine::math::Transform;
use nalgebra_glm::{vec3, Vec3};

#[test]
fn playable_contours_remove_shared_tile_seams_and_keep_obstacle_edges() {
    let floor = GroundRect::axis_aligned(vec2(0.0, 0.0), vec2(20.0, 20.0));
    let cover = [
        GroundRect::axis_aligned(vec2(-1.0, 0.0), vec2(2.0, 2.0)),
        GroundRect::axis_aligned(vec2(1.0, 0.0), vec2(2.0, 2.0)),
    ];
    let edges = playable_boundary(&floor.corners(), &cover);
    assert!(!edges
        .iter()
        .any(|(a, b)| a.x.abs() < 1e-4 && b.x.abs() < 1e-4));
    let length: f32 = edges.iter().map(|(a, b)| (b - a).norm()).sum();
    assert!(
        (length - 92.0).abs() < 1e-3,
        "floor80 + obstacle12, got{length}"
    );
    let wall = [GroundRect::axis_aligned(vec2(0.0, -9.0), vec2(20.0, 2.0))];
    let edges = playable_boundary(&floor.corners(), &wall);
    assert!(!edges.iter().any(|(a, b)| a.y < -9.9 && b.y < -9.9));
    assert!(edges
        .iter()
        .any(|(a, b)| (a.y + 8.0).abs() < 1e-4 && (b.y + 8.0).abs() < 1e-4));
}

#[test]
fn authored_cover_uses_current_collider_poses_instead_of_grid_cells() {
    let mut scene = calyx_engine::test_support::test_scene();
    let arena = scene.create(None, None);
    scene.set_transform(arena, &Transform::from_xyz(0.0, 0.0, 11.0).matrix());
    scene.add_component(
        arena,
        ComponentArena {
            generate_on_start: false,
            ..Default::default()
        },
    );
    let cover = scene.create(
        Some(calyx_engine::component::ComponentID {
            name: "Arena Cover Test".into(),
            ..Default::default()
        }),
        Some(arena),
    );
    scene.add_component(
        cover,
        ComponentCollider {
            shape: ColliderShape::Cuboid {
                half_extents: vec3(1.2, 0.6, 0.4),
            },
            ..Default::default()
        },
    );
    scene.set_transform(
        cover,
        &Transform::from_components(
            vec3(4.0, 0.6, 1.0),
            nalgebra::UnitQuaternion::from_euler_angles(0.0, std::f32::consts::FRAC_PI_2, 0.0),
            vec3(1.0, 1.0, 1.0),
        )
        .matrix(),
    );
    let player = scene.create(None, None);
    let state = minimap_state(&scene, player);
    assert_eq!(state.cover.len(), 1);
    assert_eq!(state.cover[0].center, vec2(4.0, 12.0));
    assert!((state.cover[0].half_axes[0].norm() - 1.2).abs() < 1e-4);
    assert!((state.cover[0].half_axes[1].norm() - 0.4).abs() < 1e-4);
    assert!(state.cover[0].half_axes[0].x.abs() < 1e-4);
    scene.set_transform(cover, &Transform::from_xyz(8.0, 0.6, 1.0).matrix());
    assert_eq!(
        minimap_state(&scene, player).cover[0].center,
        vec2(8.0, 12.0)
    );
}

#[test]
fn interior_walls_are_outlined_and_block_sight_while_the_perimeter_bounds_the_floor() {
    let mut scene = calyx_engine::test_support::test_scene();
    let arena = scene.create(None, None);
    scene.add_component(
        arena,
        ComponentArena {
            generate_on_start: false,
            ..Default::default()
        },
    );
    let named = |scene: &mut Scene, name: &str, parent| {
        scene.create(
            Some(calyx_engine::component::ComponentID {
                name: name.into(),
                ..Default::default()
            }),
            Some(parent),
        )
    };
    let solid = |scene: &mut Scene, object, position: Vec3, half_extents| {
        scene.set_transform(
            object,
            &Transform::from_xyz(position.x, 1.0, position.z).matrix(),
        );
        scene.add_component(
            object,
            ComponentCollider {
                shape: ColliderShape::Cuboid { half_extents },
                ..Default::default()
            },
        );
    };
    // A perimeter strip, as the arena's own child, and an interior wall
    // run under its wall.
    let perimeter = named(&mut scene, "Arena Wall North collision", arena);
    solid(
        &mut scene,
        perimeter,
        vec3(0.0, 0.0, 9.0),
        vec3(10.0, 1.0, 0.6),
    );
    let wall = named(&mut scene, "Arena Wall Middle", arena);
    let run = named(&mut scene, "Arena Wall Middle collision 0", wall);
    solid(&mut scene, run, vec3(2.0, 0.0, 0.0), vec3(0.6, 1.0, 3.0));
    let player = scene.create(None, None);

    let geometry = arena_geometry(&scene).unwrap();
    assert_eq!(geometry.sight_blockers.len(), 2, "both walls block sight");
    let state = minimap_state(&scene, player);
    assert_eq!(state.cover.len(), 1, "only the interior wall is cover");
    assert_eq!(state.cover[0].center, vec2(2.0, 0.0));
    // The map outlines the interior wall's four sides.
    let edges = playable_boundary(&state.edge, &state.cover);
    assert!(edges
        .iter()
        .any(|(a, b)| (a.x - 1.4).abs() < 1e-4 && (b.x - 1.4).abs() < 1e-4));
    assert!(edges
        .iter()
        .any(|(a, b)| (a.x - 2.6).abs() < 1e-4 && (b.x - 2.6).abs() < 1e-4));
}

#[test]
fn transformed_cover_and_floor_share_world_geometry() {
    let mut transform = Transform::from_xyz(10.0, 0.0, 3.0);
    transform.rotation =
        nalgebra::UnitQuaternion::from_euler_angles(0.0, std::f32::consts::FRAC_PI_2, 0.0);
    let cover = GroundRect::placed(&transform, vec3(0.0, 0.0, 0.0), vec2(4.0, 2.0));
    let (entry, _) = cover.span(vec2(5.0, 3.0), vec2(1.0, 0.0), 10.0).unwrap();
    assert!((entry - 4.0).abs() < 1e-3);
    let view = MinimapView::fitting(cover, vec2(1.0, 0.0));
    let rect = UiRect::from_min_size(UiPoint::ZERO, UiSize::new(100.0, 100.0));
    assert_eq!(view.map_point(cover.center, rect), UiPoint::new(50.0, 50.0));
}

#[test]
fn the_ground_is_filled_inside_an_edge_that_bends_inwards() {
    // An L, given either way round.
    let mut ring: Vec<_> = [(0, 0), (4, 0), (4, 2), (2, 2), (2, 4), (0, 4)]
        .map(|(x, y)| vec2(x as f32, y as f32))
        .to_vec();
    for _ in 0..2 {
        let covered: f32 = triangles(&ring)
            .chunks(3)
            .map(|t| {
                let [a, b, c] = [0, 1, 2].map(|i| ring[t[i] as usize]);
                assert!(within(&ring, (a + b + c) / 3.0));
                let (d, e) = (b - a, c - a);
                (d.x * e.y - d.y * e.x).abs() * 0.5
            })
            .sum();
        assert!((covered - 12.0).abs() < 1e-4);
        ring.reverse();
    }
    assert!(triangles(&[]).is_empty());
}

#[test]
fn contour_cache_reuses_geometry_and_invalidates_moved_cover() {
    let floor = GroundRect::axis_aligned(vec2(0.0, 0.0), vec2(20.0, 20.0)).corners();
    let mut cover = [GroundRect::axis_aligned(vec2(2.0, 0.0), vec2(2.0, 2.0))];
    let mut cache = BoundaryCache::default();
    let original = cache.edges(&floor, &cover).to_vec();
    let allocation = cache.edges.as_ptr();
    assert_eq!(cache.edges(&floor, &cover), original);
    assert_eq!(cache.edges.as_ptr(), allocation);
    cover[0].center.x = 4.0;
    assert_ne!(cache.edges(&floor, &cover), original);
    assert_eq!(cache.edges(&[], &[]).len(), 0);
}

#[test]
fn contour_cache_keeps_the_outline_while_cover_creeps_within_the_tolerance() {
    let floor = GroundRect::axis_aligned(vec2(0.0, 0.0), vec2(20.0, 20.0)).corners();
    let mut cover = [GroundRect::axis_aligned(vec2(2.0, 0.0), vec2(2.0, 2.0))];
    let mut cache = BoundaryCache::default();
    let original = cache.edges(&floor, &cover).to_vec();
    let allocation = cache.edges.as_ptr();
    // A prop scaled a hair every frame keeps the traced outline...
    for _ in 0..10 {
        cover[0].half_axes[0].x -= OUTLINE_TOLERANCE / 20.0;
        assert_eq!(cache.edges(&floor, &cover), original);
        assert_eq!(cache.edges.as_ptr(), allocation);
    }
    // ...until it has moved past the tolerance since it was traced.
    cover[0].half_axes[0].x -= OUTLINE_TOLERANCE;
    assert_eq!(
        cache.edges(&floor, &cover),
        playable_boundary(&floor, &cover)
    );
    assert_ne!(cache.edges(&floor, &cover), original);
}

#[test]
fn live_cover_moves_and_visibility_changes_follow_generated_children() {
    let mut scene = calyx_engine::test_support::test_scene();
    let player = scene.create(None, None);
    scene.add_component(player, ComponentTankController::default());
    let arena = scene.create(None, None);
    scene.add_component(arena, ComponentArena::default());
    let cover = scene.create(None, Some(arena));
    scene.add_component(cover, ComponentCollider::default());
    scene.set_transform(
        cover,
        &Transform::from_components(vec3(3.0, 1.0, 0.0), Default::default(), vec3(2.0, 2.0, 2.0))
            .matrix(),
    );
    assert!(!minimap_state(&scene, player).vision.visible(vec2(6.0, 0.0)));
    scene.set_transform(
        cover,
        &Transform::from_components(vec3(3.0, 1.0, 5.0), Default::default(), vec3(2.0, 2.0, 2.0))
            .matrix(),
    );
    assert!(minimap_state(&scene, player).vision.visible(vec2(6.0, 0.0)));
}

#[test]
fn a_tank_blocker_leaves_the_minimap_seeing_across_it() {
    let mut scene = calyx_engine::test_support::test_scene();
    let player = scene.create(None, None);
    scene.add_component(player, ComponentTankController::default());
    let arena = scene.create(None, None);
    scene.add_component(arena, ComponentArena::default());
    let cover = scene.create(None, Some(arena));
    scene.add_component(cover, ComponentCollider::default());
    scene.set_transform(
        cover,
        &Transform::from_components(vec3(3.0, 1.0, 0.0), Default::default(), vec3(2.0, 2.0, 2.0))
            .matrix(),
    );
    assert!(!minimap_state(&scene, player).vision.visible(vec2(6.0, 0.0)));

    let _ = scene.write_component::<ComponentCollider, _>(cover, |collider| {
        collider.groups = crate::collision::TANK_BLOCKER;
    });
    let state = minimap_state(&scene, player);
    assert!(state.vision.visible(vec2(6.0, 0.0)));
    assert_eq!(state.cover.len(), 1, "the map still outlines the blocker");
}

#[test]
fn the_map_marks_only_units_and_paints_the_player_last() {
    let mut scene = calyx_engine::test_support::test_scene();
    let player = scene.create(None, None);
    scene.add_component(player, ComponentTankController::default());
    // Props that are not units get no blip, however many there are.
    for _ in 0..20 {
        let prop = scene.create(None, None);
        scene.add_component(prop, ComponentCollider::default());
    }
    let enemy = scene.create(None, None);
    scene.add_component(enemy, ComponentTankController::default());
    let target = scene.create(None, None);
    scene.add_component(target, ComponentProjectileTarget::default());

    let blips = minimap_state(&scene, player).blips;
    let mut ids = blips.iter().map(|blip| blip.id).collect::<Vec<_>>();
    assert_eq!(ids.len(), 3);
    assert_eq!(blips.last().map(|blip| blip.kind), Some(BlipKind::Player));
    ids.sort();
    let mut expected = vec![scene.uuid(player), scene.uuid(enemy), scene.uuid(target)];
    expected.sort();
    assert_eq!(ids, expected);
}

#[test]
fn sight_rays_are_cast_again_only_when_the_sight_changes() {
    use crate::vision::fog_of_war::FogOfWarViewer;
    let viewer = FogOfWarViewer {
        position: vec2(0.0, 0.0),
        fade_start: 10.0,
        fade_end: 12.0,
        fade_curve: 0.0,
        weight: 1.0,
    };
    let mut sight = FogOfWarSight {
        viewers: vec![viewer],
        blockers: vec![GroundRect {
            center: vec2(4.0, 0.0),
            half_axes: [vec2(1.0, 0.0), vec2(0.0, 1.0)],
        }],
        border: Default::default(),
    };
    let mut cache = BoundaryCache::default();
    let first = cache.sight_rays(&sight, 64).to_vec();
    assert_eq!(first, sight_rays(&sight, 64));
    let kept = cache.sight_rays(&sight, 64).as_ptr();
    assert_eq!(
        cache.sight_rays(&sight, 64).as_ptr(),
        kept,
        "an unchanged sight is not cast again"
    );

    sight.viewers[0].position = vec2(0.0, 3.0);
    let moved = cache.sight_rays(&sight, 64).to_vec();
    assert_eq!(moved, sight_rays(&sight, 64));
    assert_ne!(moved, first);
    assert_eq!(cache.sight_rays(&sight, 32).len(), 1);
    assert_eq!(cache.sight_rays(&sight, 32)[0].len(), 32);
}

/// The arena's map: one line along the inside of the border wall and none
/// along its outside, the creek's banks along both branches, open where the
/// branches meet and where a bridge crosses, and each bridge where it stands.
#[test]
fn the_arena_map_draws_one_edge_and_the_creek_open_at_its_fork_and_bridges() {
    let copy = calyx_engine::test_support::TestAssets::game();
    let assets = copy.registries();
    assets.reload_types(|types| crate::plugin_main(types));
    let scene = assets
        .assets()
        .reload_by_path::<Scene>(&copy.sandbox_root().join("game/scenes/arena.cxscene"))
        .expect("the arena should load")
        .read()
        .clone();
    let arena = arena_geometry(&scene).expect("the arena has geometry");
    let distance_to_ring = |ring: &[Vec2], p: Vec2| {
        (0..ring.len())
            .map(|i| {
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                let t = ((p - a).dot(&(b - a)) / (b - a).norm_squared()).clamp(0.0, 1.0);
                (a + (b - a) * t - p).norm()
            })
            .fold(f32::INFINITY, f32::min)
    };

    let edges = playable_boundary(&arena.edge, &arena.cover);
    for &(a, b) in &edges {
        let mid = (a + b) * 0.5;
        assert!(
            distance_to_ring(&arena.border.outer, mid) > 0.5,
            "the map outlines the border's outer side at {mid:?}"
        );
    }
    // Nearly all of the inner face is drawn: only cover against it hides any.
    let length = |lines: &[(Vec2, Vec2)]| lines.iter().map(|(a, b)| (b - a).norm()).sum::<f32>();
    let ring: Vec<_> = (0..arena.edge.len())
        .map(|i| (arena.edge[i], arena.edge[(i + 1) % arena.edge.len()]))
        .collect();
    let drawn: Vec<_> = edges
        .iter()
        .copied()
        .filter(|&(a, b)| {
            distance_to_ring(&arena.edge, a) < 1e-3 && distance_to_ring(&arena.edge, b) < 1e-3
        })
        .collect();
    assert!(
        length(&drawn) > 0.95 * length(&ring) && length(&drawn) < 1.001 * length(&ring),
        "{} m drawn of the edge's {} m",
        length(&drawn),
        length(&ring)
    );

    assert_eq!(arena.bridges.len(), 3);
    let models: Vec<_> = scene
        .objects()
        .filter(|&object| scene.name(object).starts_with("Arena Prop Bridge "))
        .map(|object| scene.world_transform(object))
        .collect();
    assert_eq!(arena.water.len(), 2, "the creek and its south branch");
    let banks = creek_banks(&arena.edge, &arena.water, &arena.bridges);
    for deck in &arena.bridges {
        let [across, along] = deck.half_axes;
        assert!((across.norm() - 2.05).abs() < 1e-3 && (along.norm() - 4.5).abs() < 1e-3);
        assert!(
            models.iter().any(|model| {
                (ground(model.position) - deck.center).norm() < 1e-3
                    && ground(model.forward()).dot(&along).abs() > 4.499
            }),
            "no bridge stands at {:?}",
            deck.center
        );
        // Both banks run up to the deck on both its sides, and stop there.
        for side in [1.0, -1.0] {
            let near = banks
                .iter()
                .filter(|&&(a, b)| {
                    let offset = (a + b) * 0.5 - deck.center;
                    let out = offset.dot(&across) * side / across.norm();
                    (across.norm()..across.norm() + 2.0).contains(&out)
                        && offset.dot(&along).abs() < along.norm_squared()
                })
                .map(|&(a, b)| ((a + b) * 0.5 - deck.center).dot(&along) > 0.0)
                .collect::<Vec<_>>();
            assert!(near.contains(&true) && near.contains(&false));
        }
    }
    for &(a, b) in &banks {
        let mid = (a + b) * 0.5;
        assert!(!arena.bridges.iter().any(|deck| deck.contains(mid)));
        assert!(within(&arena.edge, mid));
        for path in &arena.water {
            for section in path.sections().unwrap() {
                assert!(
                    (mid - section.center).norm() > section.half_width - 0.6,
                    "a bank crosses the water at {mid:?}"
                );
            }
        }
    }
}
