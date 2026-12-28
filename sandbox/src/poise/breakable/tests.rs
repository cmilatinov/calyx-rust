use super::super::domination::{nav_grid, ComponentDomination};
use super::super::gadgets::ComponentRaisedWall;
use super::super::tests::{game_scene, tank, wall};
use super::super::{body_velocity, guns, knock_down, reset_round};
use super::*;
use crate::drive_surface::ComponentDriveSurface;
use calyx_engine::assets::AssetAccess;
use calyx_engine::math::Transform;
use calyx_engine::test_support::{test_scene, HeadlessSceneRunner, TestAssets};
use guns::{ComponentTankGuns, Gun};

/// A crate 2 m wide that takes `strength` damage, round `center`.
fn prop(scene: &mut Scene, center: Vec3, strength: f32) -> GameObject {
    let solid = wall(scene, center, vec3(2.0, 2.0, 2.0));
    let look = scene.create(None, None);
    let look = GameObjectRef::new(scene.uuid(look));
    let prop = scene.create(None, None);
    scene.set_parent(solid, Some(prop)).unwrap();
    scene.add_component(
        prop,
        ComponentBreakable {
            strength,
            look,
            ..Default::default()
        },
    );
    prop
}

/// Whether `prop` is drawn, and whether it stops anything.
fn stands(scene: &Scene, prop: GameObject) -> (bool, bool) {
    let look = scene
        .read_component::<ComponentBreakable, _, _>(prop, |prop| prop.look)
        .and_then(|look| look.game_object(scene))
        .unwrap();
    let solid = solids(scene, prop)[0];
    (
        scene.is_visible_in_hierarchy(look),
        scene.is_component_enabled::<ComponentCollider>(solid),
    )
}

/// Fires one round of `gun` along z from `tank` and flies it to its end.
fn shoot(runner: &mut HeadlessSceneRunner, tank: GameObject, gun: Gun) {
    let scene = runner.scene_mut();
    let tuning = *ComponentTankGuns::default().tuning(gun);
    let from = scene.world_transform(tank).position + vec3(0.0, 1.0, 1.5);
    let round = guns::spawn_gun_round(scene, tank, gun, tuning, from, Vec3::z(), tuning.range);
    let round = scene.uuid(round);
    for _ in 0..120 {
        runner.step();
        if runner.scene().find(round).is_none() {
            return;
        }
    }
    panic!("the round flies on");
}

#[test]
fn a_prop_breaks_once_it_took_its_strength_and_a_reset_brings_it_back() {
    let mut scene = test_scene();
    let shooter = tank(&mut scene, "Shooter", Vec3::zeros());
    let crate_ = prop(&mut scene, vec3(0.0, 1.0, 8.0), 12.0);
    let behind = prop(&mut scene, vec3(0.0, 1.0, 14.0), 6.0);
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    runner.step();
    shoot(&mut runner, shooter, Gun::Rifle);
    assert_eq!(stands(runner.scene(), crate_), (true, true));
    shoot(&mut runner, shooter, Gun::Rifle);
    assert_eq!(stands(runner.scene(), crate_), (false, false));
    // The next round flies through where it stood.
    assert_eq!(stands(runner.scene(), behind), (true, true));
    shoot(&mut runner, shooter, Gun::Rifle);
    assert_eq!(stands(runner.scene(), behind), (false, false));
    reset_round(runner.scene_mut());
    runner.step();
    for prop in [crate_, behind] {
        assert_eq!(stands(runner.scene(), prop), (true, true));
    }
    // Whole again, it takes as much as before.
    shoot(&mut runner, shooter, Gun::Rifle);
    assert_eq!(stands(runner.scene(), crate_), (true, true));
}

#[test]
fn a_blast_breaks_what_is_near_and_spares_what_is_far() {
    let mut scene = test_scene();
    let near = prop(&mut scene, vec3(2.0, 1.0, 0.0), 12.0);
    let edge = prop(&mut scene, vec3(-6.5, 1.0, 0.0), 12.0);
    let far = prop(&mut scene, vec3(0.0, 1.0, 12.0), 1.0);
    scene.prepare();
    blast(&mut scene, vec3(0.0, 1.0, 0.0), 6.0, 20.0);
    assert!(!stands(&scene, near).0);
    // Half as strong at the edge.
    assert!(stands(&scene, edge).0);
    assert!(stands(&scene, far).0);
}

#[test]
fn a_thrown_tank_goes_through_what_breaks_and_bounces_off_what_does_not() {
    // One contact takes several frames, more of them at a high frame rate, and
    // still counts once.
    for (strength, through, rate) in [
        (12.0, true, 60),
        (12.0, true, 240),
        (40.0, false, 60),
        (40.0, false, 240),
    ] {
        let mut scene = test_scene();
        let thrown = tank(&mut scene, "Thrown", vec3(0.0, 0.5, 0.0));
        let crate_ = prop(&mut scene, vec3(5.0, 1.0, 0.0), strength);
        let mut runner = HeadlessSceneRunner::from_scene(scene);
        runner.set_step_seconds(1.0 / f64::from(rate));
        runner.step_many(rate as usize / 60);
        knock_down(runner.scene_mut(), thrown, vec3(20.0, 3.0, 0.0), 0.0);
        let mut fastest_after = f32::NEG_INFINITY;
        for _ in 0..rate / 2 {
            runner.step();
            if runner.scene().world_transform(thrown).position.x > 5.0 {
                fastest_after = fastest_after.max(body_velocity(runner.scene(), thrown).x);
            }
        }
        assert_eq!(stands(runner.scene(), crate_).0, !through, "{rate} fps");
        let speed = 20.0 * RAM_KEEPS;
        assert_eq!(
            fastest_after > speed * 0.9,
            through,
            "{fastest_after} at {rate} fps"
        );
        assert!(fastest_after < speed * 1.1, "{fastest_after}");
    }
}

#[test]
fn the_bots_way_opens_where_a_prop_broke_and_closes_when_it_is_back() {
    let mut scene = test_scene();
    let shooter = tank(&mut scene, "Shooter", vec3(0.0, 0.0, -8.0));
    let floor = wall(&mut scene, vec3(0.0, -0.5, 0.0), vec3(40.0, 1.0, 40.0));
    scene.add_component(floor, ComponentDriveSurface::default());
    let game = scene.create(None, None);
    scene.add_component(game, ComponentDomination::default());
    let crate_ = prop(&mut scene, vec3(0.0, 1.0, 0.0), 6.0);
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    runner.step_many(2);
    let open = |runner: &HeadlessSceneRunner| {
        let grid = nav_grid(runner.scene()).unwrap();
        [Vec3::zeros(), vec3(6.0, 0.0, 0.0)].map(|at| grid.is_open(at))
    };
    assert_eq!(open(&runner), [false, true]);
    // A raised wall is gone again soon, so the grid takes no notice of it.
    let raised = wall(runner.scene_mut(), vec3(0.0, 1.0, 2.5), vec3(4.0, 2.0, 0.6));
    runner.scene_mut().add_component(
        raised,
        ComponentRaisedWall {
            life: 100.0,
            age: 1.0,
        },
    );
    shoot(&mut runner, shooter, Gun::Rifle);
    assert!(!stands(runner.scene(), crate_).1);
    runner.step_many(10);
    assert_eq!(open(&runner), [true, true]);
    let grid = nav_grid(runner.scene()).unwrap();
    assert!(grid.is_open(vec3(0.0, 0.0, 2.5)));
    reset_round(runner.scene_mut());
    runner.step_many(10);
    assert_eq!(open(&runner), [false, true]);
}

#[test]
fn every_breakable_prop_of_the_map_falls_apart_into_pieces_that_go_away() {
    let assets = TestAssets::models();
    let mut scene = game_scene(&assets);
    scene.prepare();
    let props: Vec<_> = scene.objects_with::<ComponentBreakable>().collect();
    assert!(props.len() > 60, "{}", props.len());
    // One of each kind.
    let mut kinds = std::collections::HashMap::new();
    for prop in props {
        let pieces = scene
            .read_component::<ComponentBreakable, _, _>(prop, |prop| prop.pieces.id())
            .unwrap();
        kinds.entry(pieces).or_insert(prop);
    }
    for prop in kinds.into_values() {
        let name = scene.name(prop);
        assert_eq!(stands(&scene, prop), (true, true), "{name}");
        let [least, most] = bounds(&scene, prop).unwrap();
        let blow = Blow {
            damage: 1000.0,
            point: (least + most) * 0.5,
            direction: Vec3::z(),
        };
        assert!(damage(&mut scene, prop, blow));
        assert!(!damage(&mut scene, prop, blow), "{name} breaks once");
        assert_eq!(stands(&scene, prop), (false, false), "{name}");
        let pieces = scene
            .objects_with::<ComponentBrokenPieces>()
            .next()
            .unwrap_or_else(|| panic!("{name} has no pieces"));
        let moving = moving_pieces(&scene, pieces);
        assert!(moving.len() >= 5, "{name}: {}", moving.len());
        // They start where the prop stood.
        for piece in moving {
            let at = scene.world_transform(piece).position;
            let near = at.sup(&least).inf(&most) - at;
            assert!(near.magnitude() < 1.0, "{name}: {at:?}");
            let groups = scene
                .read_component::<ComponentCollider, _, _>(piece, |piece| piece.groups)
                .unwrap();
            assert_eq!(groups, crate::collision::PIECES, "{name}");
        }
        scene.delete(pieces);
        scene.prepare();
    }
}

#[test]
fn pieces_sink_and_go_and_the_oldest_make_room() {
    let mut scene = test_scene();
    let heap = |scene: &mut Scene, age: f32| {
        let pieces = scene.create(None, None);
        scene.add_component(pieces, ComponentBrokenPieces { age });
        for _ in 0..MOST_PIECES / 2 {
            let piece = scene.create(None, Some(pieces));
            scene.add_component(piece, ComponentRigidBody::default());
        }
        let stays = scene.create(None, Some(pieces));
        scene.set_world_transform(stays, Transform::from_xyz(0.0, 0.0, 0.0).matrix());
        pieces
    };
    let ages = [3.0, 1.0, 2.0];
    let heaps = ages.map(|age| heap(&mut scene, age));
    make_room(&mut scene);
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    let seconds = |seconds: f32| (seconds * 60.0) as usize;
    runner.step_many(seconds(PIECES_SINK + 0.2));
    let left = |runner: &HeadlessSceneRunner| {
        heaps.map(|heap| moving_pieces(runner.scene(), heap).len() * 2 / MOST_PIECES)
    };
    assert_eq!(left(&runner), [0, 1, 1]);
    runner.step_many(seconds(PIECES_LIE));
    assert_eq!(left(&runner), [0, 0, 0]);
    // What stays lies there still.
    assert_eq!(runner.scene().children(heaps[0]).count(), 1);
}
