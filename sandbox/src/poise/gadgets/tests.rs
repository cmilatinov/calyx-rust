use super::super::tests::{body_type, enlist, meter, tank};
use super::*;
use calyx_engine::test_support::HeadlessSceneRunner;

const GADGETS: fn() -> ComponentTankGadgets = ComponentTankGadgets::default;

/// A player at the middle and enemies at `spots`, a step into the scene.
fn stage(spots: &[Vec3]) -> (HeadlessSceneRunner, GameObject, Vec<GameObject>) {
    let mut scene = calyx_engine::test_support::test_scene();
    let player = tank(&mut scene, "Player", Vec3::zeros());
    scene.add_component(player, GADGETS());
    let enemies: Vec<_> = spots
        .iter()
        .map(|&spot| {
            let enemy = tank(&mut scene, "Enemy", spot);
            enlist(&mut scene, enemy, 1);
            scene.add_component(
                enemy,
                super::super::ComponentDummyDriver {
                    mode: super::super::DummyMode::StayPut,
                    ..Default::default()
                },
            );
            enemy
        })
        .collect();
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    runner.step();
    (runner, player, enemies)
}

fn at(runner: &HeadlessSceneRunner, tank: GameObject) -> Vec3 {
    runner.scene().world_transform(tank).position
}

#[test]
fn a_swap_trades_places_and_the_fall_with_it() {
    let (mut runner, player, enemies) = stage(&[vec3(0.0, 0.0, 10.0), vec3(20.0, 0.0, 0.0)]);
    let enemy = enemies[0];
    // The player falls, and swaps on the way with the one ahead of it.
    knock_down(runner.scene_mut(), player, vec3(0.0, -3.0, 0.0), 0.0);
    runner.step_many(3);
    let aim = vec3(0.0, 0.0, 10.0);
    let mut gadgets = GADGETS();
    let hold = |runner: &mut HeadlessSceneRunner, gadgets: &mut _, held| {
        advance_swap(runner.scene_mut(), player, gadgets, held, 1.0 / 60.0);
    };
    hold(&mut runner, &mut gadgets, true);
    let marked = SwapAim::Aiming(Some(runner.scene().uuid(enemy)));
    assert_eq!(gadgets.swap, marked);
    assert_eq!(gadgets.wait(Gadget::Swap), 0.0, "aiming costs nothing");
    let mut steps = 0;
    while body_type(runner.scene(), enemy) != RigidBodyType::Dynamic && steps < 60 {
        hold(&mut runner, &mut gadgets, false);
        runner.step();
        steps += 1;
    }
    assert!((34..39).contains(&steps), "after the delay: {steps} steps");
    assert_eq!(gadgets.wait(Gadget::Swap), gadgets.swap_cooldown);
    let (player_at, enemy_at) = (at(&runner, player), at(&runner, enemy));
    assert!((player_at - aim).magnitude() < 0.5, "{player_at:?}");
    assert!(is_upright(runner.scene(), player));
    assert!(is_tumbling(runner.scene(), enemy));
    assert!(enemy_at.y < -1.0 && enemy_at.z < 3.0, "{enemy_at:?}");
    runner.step_many(20);
    let fell = at(&runner, enemy);
    assert!(fell.y < enemy_at.y - 1.0, "it falls on: {fell:?}");
    assert!((at(&runner, player) - aim).magnitude() < 0.5, "and stays");
}

#[test]
fn an_invulnerable_tank_is_not_swapped() {
    let (mut runner, player, enemies) = stage(&[vec3(0.0, 0.0, 10.0)]);
    runner
        .scene_mut()
        .write_component::<ComponentKnockout, _>(enemies[0], |k| k.state.invulnerable = 1.0);
    assert!(!swap(runner.scene_mut(), player, enemies[0]));
    let mut gadgets = GADGETS();
    for held in [true, false] {
        advance_swap(runner.scene_mut(), player, &mut gadgets, held, 0.02);
    }
    assert_eq!(gadgets.swap, SwapAim::Idle, "nobody to swap with");
    assert_eq!(gadgets.wait(Gadget::Swap), 0.0);
    assert_eq!(at(&runner, player), Vec3::zeros());
}

#[test]
fn a_bounce_pad_throws_friend_and_foe_the_way_it_points() {
    let (mut runner, player, enemies) = stage(&[vec3(5.0, 0.0, 0.0)]);
    let gadgets = GADGETS();
    // Put down on the enemy, pointing at +x.
    assert!(put_pad(
        runner.scene_mut(),
        player,
        &gadgets,
        vec3(5.0, 0.0, 0.0)
    ));
    runner.step_many(4);
    let velocity = body_velocity(runner.scene(), enemies[0]);
    assert!(velocity.x > 11.0 && velocity.y > 6.0, "{velocity:?}");
    assert_eq!(meter(runner.scene(), enemies[0]).0, 0.0, "it does not hurt");
    // Its owner drives onto it, once the enemy is out of the way.
    runner.step_many(20);
    place(
        runner.scene_mut(),
        player,
        vec3(5.0, 0.0, 0.0),
        UnitQuaternion::identity(),
    );
    runner.step_many(4);
    let velocity = body_velocity(runner.scene(), player);
    assert!(velocity.x > 11.0 && velocity.y > 6.0, "{velocity:?}");
    // One pad each.
    let mut gadgets = GADGETS();
    stand(
        runner.scene_mut(),
        player,
        Vec3::zeros(),
        UnitQuaternion::identity(),
    );
    assert!(use_gadget(
        runner.scene_mut(),
        player,
        &mut gadgets,
        Gadget::Pad
    ));
    runner.step();
    let pads = runner.scene().objects_with::<ComponentBouncePad>().count();
    assert_eq!(pads, 1);
}

/// How hard a slam from `hop` metres per second launches an enemy, and
/// whether the player ends up standing.
fn slam_with(hop: f32) -> (f32, bool) {
    let (mut runner, player, enemies) = stage(&[vec3(3.0, 0.0, 0.0)]);
    let mut gadgets = ComponentTankGadgets {
        slam_hop: hop,
        ..GADGETS()
    };
    assert!(use_gadget(
        runner.scene_mut(),
        player,
        &mut gadgets,
        Gadget::Slam
    ));
    runner
        .scene_mut()
        .write_component::<ComponentTankGadgets, _>(player, |g| *g = gadgets);
    let mut most: f32 = 0.0;
    for _ in 0..120 {
        runner.step();
        most = most.max(body_velocity(runner.scene(), enemies[0]).x);
    }
    (most, is_upright(runner.scene(), player))
}

#[test]
fn a_ground_slam_launches_harder_the_longer_it_was_in_the_air() {
    let (low, stands) = slam_with(6.0);
    assert!(low > 6.0, "{low}");
    assert!(stands);
    let (high, stands) = slam_with(14.0);
    assert!(high > low * 1.15, "{high} after {low}");
    assert!(stands);
}

#[test]
fn a_raised_wall_blocks_for_ten_seconds() {
    let (mut runner, player, _) = stage(&[vec3(0.0, 0.0, 20.0)]);
    let gadgets = GADGETS();
    let aim = vec3(0.0, 0.0, 6.0);
    raise_wall(runner.scene_mut(), player, &gadgets, aim).expect("there is room");
    runner.step_many(2);
    let clear = |runner: &HeadlessSceneRunner| {
        let (from, to) = (vec3(0.0, 1.0, 2.0), vec3(0.0, 1.0, 12.0));
        super::super::line_clear(runner.scene(), from, to)
            && first_obstacle_time(runner.scene(), from, to, 0.2).is_none()
    };
    assert!(!clear(&runner));
    runner.step_many(60 * 9 + 30);
    assert!(!clear(&runner), "still there after nine and a half seconds");
    runner.step_many(60);
    assert!(clear(&runner), "gone after ten");
}

#[test]
fn a_wall_never_rises_through_a_tank() {
    let (mut runner, player, enemies) = stage(&[vec3(0.0, 0.0, 6.0)]);
    let aim = at(&runner, enemies[0]);
    let wall = raise_wall(runner.scene_mut(), player, &GADGETS(), aim).expect("there is room");
    let gap = (runner.scene().world_transform(wall).position.z - 6.0).abs();
    assert!(gap > 1.5, "{gap}");
}

#[test]
fn a_tethered_tank_goes_with_the_one_that_is_launched() {
    let (mut runner, player, enemies) = stage(&[vec3(0.0, 0.0, 8.0), vec3(3.0, 0.0, 8.0)]);
    let aim = vec3(0.0, 0.0, 8.0);
    tie(runner.scene_mut(), player, &GADGETS(), aim).expect("two in reach");
    knock_down(runner.scene_mut(), enemies[0], vec3(-20.0, 6.0, 0.0), 2.0);
    runner.step_many(45);
    assert!(
        at(&runner, enemies[1]).x < 0.0,
        "{:?}",
        at(&runner, enemies[1])
    );
}

#[test]
fn a_tether_needs_two_enemies() {
    let (mut runner, player, _) = stage(&[vec3(0.0, 0.0, 8.0)]);
    let mut gadgets = GADGETS();
    assert!(!use_gadget(
        runner.scene_mut(),
        player,
        &mut gadgets,
        Gadget::Tether
    ));
}

/// Throws a sticky bomb at the first enemy and waits until it sticks.
fn stuck(spots: &[Vec3]) -> (HeadlessSceneRunner, GameObject, Vec<GameObject>) {
    let (mut runner, player, enemies) = stage(spots);
    shoot(runner.scene_mut(), player, spots[0], 24.0, 20.0, 3.0);
    runner.step_many(40);
    let carrier = carrier(&runner);
    assert_eq!(carrier, Some(enemies[0]));
    (runner, player, enemies)
}

fn carrier(runner: &HeadlessSceneRunner) -> Option<GameObject> {
    let scene = runner.scene();
    let bomb = scene.objects_with::<ComponentStickyBomb>().next()?;
    scene
        .read_component::<ComponentStickyBomb, _, _>(bomb, |bomb| bomb.carrier)??
        .game_object(scene)
}

#[test]
fn a_sticky_bomb_blows_after_its_fuse() {
    let (mut runner, player, enemies) = stuck(&[vec3(0.0, 0.0, 8.0)]);
    assert_eq!(meter(runner.scene(), enemies[0]).0, 0.0, "not yet");
    runner.step_many(180);
    assert_eq!(meter(runner.scene(), enemies[0]).0, 22.0);
    assert_eq!(meter(runner.scene(), player).0, 0.0);
    assert_eq!(carrier(&runner), None);
}

#[test]
fn a_sticky_bomb_goes_to_whoever_its_carrier_touches() {
    let (mut runner, player, enemies) = stuck(&[vec3(0.0, 0.0, 8.0)]);
    place(
        runner.scene_mut(),
        enemies[0],
        vec3(0.0, 0.0, 2.6),
        UnitQuaternion::identity(),
    );
    runner.step_many(30);
    assert_eq!(carrier(&runner), Some(player));
    place(
        runner.scene_mut(),
        enemies[0],
        vec3(0.0, 0.0, 12.0),
        UnitQuaternion::identity(),
    );
    runner.step_many(150);
    assert_eq!(meter(runner.scene(), player).0, 22.0);
    assert_eq!(meter(runner.scene(), enemies[0]).0, 0.0);
}

#[test]
fn a_reset_clears_what_the_gadgets_left() {
    let (mut runner, player, _) = stage(&[vec3(0.0, 0.0, 8.0), vec3(3.0, 0.0, 8.0)]);
    let mut gadgets = GADGETS();
    for gadget in [Gadget::Pad, Gadget::Wall, Gadget::Tether, Gadget::Sticky] {
        assert!(
            use_gadget(runner.scene_mut(), player, &mut gadgets, gadget),
            "{gadget:?}"
        );
    }
    runner
        .scene_mut()
        .write_component::<ComponentTankGadgets, _>(player, |g| g.waits = [5.0; 6]);
    super::super::reset_round(runner.scene_mut());
    runner.scene_mut().flush_deletes();
    let scene = runner.scene();
    assert_eq!(scene.objects_with::<ComponentGadgetShot>().count(), 0);
    assert_eq!(scene.objects_with::<ComponentBouncePad>().count(), 0);
    assert_eq!(scene.objects_with::<ComponentRaisedWall>().count(), 0);
    assert_eq!(scene.objects_with::<ComponentTether>().count(), 0);
    let waits = scene
        .read_component::<ComponentTankGadgets, _, _>(player, |g| g.waits)
        .unwrap();
    assert_eq!(waits, [0.0; 6]);
}
