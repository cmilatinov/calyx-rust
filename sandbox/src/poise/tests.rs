use super::abilities::{kick, ComponentTankAbilities};
use super::logic::Stance;
use super::*;
use calyx_engine::component::ComponentID;
use calyx_engine::scene::Scene;
use calyx_engine::test_support::HeadlessSceneRunner;

/// A prototype tank: kinematic, with the prefab's colliders on children.
pub(super) fn tank(scene: &mut Scene, name: &str, position: Vec3) -> GameObject {
    let tank = scene.create(
        Some(ComponentID {
            name: name.into(),
            ..Default::default()
        }),
        None,
    );
    scene.set_world_transform(
        tank,
        Transform::from_xyz(position.x, position.y, position.z).matrix(),
    );
    scene.add_component(tank, crate::tank::ComponentTankController::default());
    scene.add_component(tank, ComponentKnockout::default());
    scene.add_component(
        tank,
        ComponentRigidBody {
            ty: RigidBodyType::KinematicPositionBased,
            can_sleep: false,
            ..Default::default()
        },
    );
    for (name, center, half_extents) in TANK_COLLIDERS {
        let collider = scene.create(
            Some(ComponentID {
                name: name.into(),
                ..Default::default()
            }),
            Some(tank),
        );
        scene.set_world_transform(
            collider,
            Transform::from_xyz(
                position.x + center.x,
                position.y + center.y,
                position.z + center.z,
            )
            .matrix(),
        );
        scene.add_component(collider, tank_collider(half_extents));
    }
    tank
}

/// What a rifle round does.
fn round_hit() -> Hit {
    Hit {
        damage: 6.0,
        knockback: 3.0,
        direction: Vec3::z(),
        ..Default::default()
    }
}

pub(super) fn body_type(scene: &Scene, tank: GameObject) -> RigidBodyType {
    scene
        .read_component::<ComponentRigidBody, _, _>(tank, |body| body.ty)
        .unwrap()
}

pub(super) fn meter(scene: &Scene, tank: GameObject) -> (f32, f32) {
    scene
        .read_component::<ComponentKnockout, _, _>(tank, |knockout| {
            (knockout.state.percent, knockout.knockback.magnitude())
        })
        .unwrap()
}

#[test]
fn tanks_without_prototype_components_keep_player_control_and_health() {
    let mut scene = calyx_engine::test_support::test_scene();
    let plain = scene.create(None, None);
    scene.add_component(plain, crate::tank::ComponentTankController::default());
    assert_eq!(tank_control(&scene, plain), TankControl::Player);
    // It fires its own cannon.
    assert!(!guns::fire(&mut scene, plain, true, None, 0.1));
}

#[test]
fn a_dummy_drives_its_loop_stays_put_or_fights() {
    let mut scene = calyx_engine::test_support::test_scene();
    let player = tank(&mut scene, "Player", vec3(0.0, 0.0, 14.0));
    let dummy = tank(&mut scene, "Dummy", Vec3::zeros());
    scene.add_component(
        dummy,
        ComponentDummyDriver {
            mode: DummyMode::DriveLoop,
            ..Default::default()
        },
    );
    assert_eq!(
        tank_control(&scene, dummy),
        TankControl::Dummy {
            throttle: 0.6,
            steer: 0.35
        }
    );
    scene.write_component::<ComponentDummyDriver, _>(dummy, |driver| {
        driver.mode = DummyMode::StayPut;
    });
    assert_eq!(
        tank_control(&scene, dummy),
        TankControl::Dummy {
            throttle: 0.0,
            steer: 0.0
        }
    );
    // The bot closes in on the player, and aims at it.
    scene.write_component::<ComponentDummyDriver, _>(dummy, |driver| {
        driver.mode = DummyMode::Bot;
    });
    let target = bot::pick_target(&scene, dummy).unwrap();
    assert_eq!(target, player);
    let target = GameObjectRef::new(scene.uuid(target));
    scene.write_component::<ComponentDummyDriver, _>(dummy, |driver| {
        driver.target = Some(target);
        driver.sight = 40.0;
    });
    let TankControl::Bot { throttle, aim, .. } = tank_control(&scene, dummy) else {
        panic!("a bot");
    };
    assert!(throttle > 0.5);
    let off = aim - scene.world_transform(player).position;
    assert!(off.magnitude() < 2.7, "{off:?}");
}

#[test]
fn rounds_add_to_the_meter_and_shove_and_a_launch_turns_the_body_dynamic() {
    let mut scene = calyx_engine::test_support::test_scene();
    let target = tank(&mut scene, "Target", vec3(0.0, 0.0, 5.0));
    scene.prepare();
    assert_eq!(
        body_type(&scene, target),
        RigidBodyType::KinematicPositionBased
    );

    strike(&mut scene, target, round_hit());
    let (percent, shove) = meter(&scene, target);
    assert_eq!(percent, 6.0);
    assert!(shove > 0.0, "a weak round only shoves");
    assert_eq!(tank_control(&scene, target), TankControl::Player);

    // A kick at a high meter launches.
    scene.write_component::<ComponentKnockout, _>(target, |knockout| {
        knockout.state.percent = 120.0;
    });
    let abilities = ComponentTankAbilities {
        boot_hitstop: 0.0,
        ..Default::default()
    };
    let reaction = strike(&mut scene, target, kick(&abilities, Vec3::z())).unwrap();
    assert!(matches!(reaction, Reaction::Launch(_)), "{reaction:?}");
    let stance = scene
        .read_component::<ComponentKnockout, _, _>(target, |knockout| knockout.state.stance)
        .unwrap();
    assert_eq!(stance, Stance::KnockedDown { elapsed: 0.0 });
    assert_eq!(body_type(&scene, target), RigidBodyType::Dynamic);
    assert!(matches!(
        tank_control(&scene, target),
        TankControl::Locked { .. }
    ));
    // The launch reaches the body on the next physics step.
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    runner.step();
    let velocity = body_velocity(runner.scene(), target);
    // 7 m/s at 0%, grown to about 23 by 136% of the meter.
    assert!(velocity.z > 20.0 && velocity.z < 26.0, "{velocity:?}");
    assert!(velocity.y > 0.0);
}

#[test]
fn a_kick_hits_far_harder_than_a_round_and_waits_for_its_hit_stop() {
    let mut scene = calyx_engine::test_support::test_scene();
    let shot = tank(&mut scene, "Shot", vec3(0.0, 0.0, 5.0));
    let kicked = tank(&mut scene, "Kicked", vec3(10.0, 0.0, 5.0));
    scene.prepare();
    let abilities = ComponentTankAbilities::default();
    for tank in [shot, kicked] {
        scene.write_component::<ComponentKnockout, _>(tank, |knockout| {
            knockout.state.percent = 60.0;
        });
    }

    let shoved = strike(&mut scene, shot, round_hit()).unwrap();
    assert!(matches!(shoved, Reaction::Shove(_)), "{shoved:?}");
    let reaction = strike(&mut scene, kicked, kick(&abilities, Vec3::z())).unwrap();
    let (shot_percent, _) = meter(&scene, shot);
    let (kicked_percent, _) = meter(&scene, kicked);
    assert!(kicked_percent - 60.0 > (shot_percent - 60.0) * 2.0);
    // At 60% a kick launches where a round only shoves, but only once the
    // hit-stop ends.
    assert!(matches!(reaction, Reaction::Launch(_)), "{reaction:?}");
    assert!(matches!(
        tank_control(&scene, kicked),
        TankControl::Locked { .. }
    ));
    assert_eq!(
        body_type(&scene, kicked),
        RigidBodyType::KinematicPositionBased,
        "frozen until the hit-stop ends"
    );
}

#[test]
fn a_blocking_tank_takes_nothing() {
    let mut scene = calyx_engine::test_support::test_scene();
    let blocking = tank(&mut scene, "Blocking", Vec3::zeros());
    scene.prepare();
    scene.write_component::<ComponentKnockout, _>(blocking, |knockout| {
        knockout.state.shield.up = true;
        knockout.state.percent = 150.0;
    });
    let abilities = ComponentTankAbilities::default();
    let reaction = strike(&mut scene, blocking, kick(&abilities, Vec3::z())).unwrap();
    assert_eq!(reaction, Reaction::Blocked);
    assert_eq!(meter(&scene, blocking), (150.0, 0.0));
    assert_eq!(
        body_type(&scene, blocking),
        RigidBodyType::KinematicPositionBased
    );
}

#[test]
fn the_sandbox_binds_every_prototype_ability() {
    let text = include_str!("../../assets/input.cxinput");
    let map: calyx_engine::input::ActionMap = serde_json::from_str(text).unwrap();
    let saved = serde_json::to_value(&map).unwrap();
    for action in [
        abilities::BOOST_ACTION,
        abilities::LEAVE_ACTION,
        abilities::RESET_ACTION,
        abilities::RESPAWN_ACTION,
    ]
    .into_iter()
    .chain(guns::GUN_ACTIONS)
    .chain(loadout::SLOT_ACTIONS)
    .chain(loadout::CHANGE_ACTIONS)
    {
        assert!(
            saved["actions"].get(action).is_some(),
            "{action} is unbound"
        );
    }
}

/// A fixed box collider of `size` centred at `center`, like a wall.
pub(super) fn wall(scene: &mut Scene, center: Vec3, size: Vec3) -> GameObject {
    let wall = scene.create(None, None);
    scene.set_world_transform(
        wall,
        Transform::from_xyz(center.x, center.y, center.z).matrix(),
    );
    scene.add_component(
        wall,
        ComponentRigidBody {
            ty: RigidBodyType::Fixed,
            ..Default::default()
        },
    );
    scene.add_component(
        wall,
        ComponentCollider {
            shape: ColliderShape::Cuboid {
                half_extents: size * 0.5,
            },
            ..Default::default()
        },
    );
    wall
}

#[test]
fn a_tank_recovering_inside_a_wall_is_moved_clear_towards_the_arena() {
    let mut scene = calyx_engine::test_support::test_scene();
    // A wall 1.2 m thick along x, its faces at z = -15.4 and -16.6.
    wall(&mut scene, vec3(10.0, 0.8, -16.0), vec3(8.0, 1.6, 1.2));
    scene.prepare();
    let lying = Transform::from_components(
        vec3(10.0, 0.0, -16.0),
        UnitQuaternion::from_euler_angles(0.0, 1.3, 0.0),
        vec3(1.0, 1.0, 1.0),
    );
    assert!(!hull_free(&scene, lying.position, lying.rotation));
    let (position, rotation) = recovery_pose(&scene, &lying, 0.0, Vec3::zeros());
    assert!(hull_free(&scene, position, rotation), "{position:?}");
    assert!(position.z > -15.4, "out on the arena's side: {position:?}");
    assert!(
        (position - lying.position).magnitude() < 4.0,
        "{position:?}"
    );
}

#[test]
fn a_tank_recovering_in_the_open_stays_where_it_is() {
    let mut scene = calyx_engine::test_support::test_scene();
    wall(&mut scene, vec3(10.0, 0.8, -16.0), vec3(8.0, 1.6, 1.2));
    scene.prepare();
    let lying = Transform::from_components(
        vec3(10.0, 0.0, -10.0),
        UnitQuaternion::from_euler_angles(0.0, 0.4, 0.0),
        vec3(1.0, 1.0, 1.0),
    );
    let (position, _) = recovery_pose(&scene, &lying, 0.0, Vec3::zeros());
    assert_eq!(position, lying.position);
}

#[test]
fn a_reset_puts_every_tank_back_at_its_spawn_and_clears_the_round() {
    let mut scene = calyx_engine::test_support::test_scene();
    let tank = tank(&mut scene, "Tank", vec3(0.0, 0.0, -10.0));
    scene.add_component(tank, ComponentTankAbilities::default());
    scene.prepare();
    let spawn = scene.world_transform(tank);
    scene.write_component::<ComponentKnockout, _>(tank, |knockout| {
        knockout.home = Some(spawn);
        knockout.state.percent = 140.0;
        knockout.state.knockouts = 3;
        knockout.hitstop = 0.05;
    });
    scene.write_component::<ComponentTankAbilities, _>(tank, |abilities| {
        abilities.boot_cooldown_remaining = 1.0;
        abilities.boot_damage = 30.0;
    });
    knock_down(&mut scene, tank, vec3(0.0, 5.0, 10.0), 3.0);
    scene.set_world_transform(tank, Transform::from_xyz(8.0, 2.0, 4.0).matrix());
    let mine = scene.create(None, None);
    scene.add_component(mine, abilities::ComponentBumperMine::default());
    let well = scene.create(None, None);
    scene.add_component(well, well::ComponentGravityWell::default());

    reset_round(&mut scene);
    scene.flush_deletes();

    let (percent, knockouts, stance, hitstop) = scene
        .read_component::<ComponentKnockout, _, _>(tank, |knockout| {
            (
                knockout.state.percent,
                knockout.state.knockouts,
                knockout.state.stance,
                knockout.hitstop,
            )
        })
        .unwrap();
    assert_eq!(
        (percent, knockouts, stance, hitstop),
        (0.0, 0, Stance::Upright, 0.0)
    );
    assert_eq!(scene.world_transform(tank).position, spawn.position);
    assert_eq!(
        body_type(&scene, tank),
        RigidBodyType::KinematicPositionBased
    );
    let (cooldown, damage) = scene
        .read_component::<ComponentTankAbilities, _, _>(tank, |abilities| {
            (abilities.boot_cooldown_remaining, abilities.boot_damage)
        })
        .unwrap();
    assert_eq!(cooldown, 0.0);
    assert_eq!(damage, 30.0, "the tuning stays");
    assert!(scene
        .objects_with::<abilities::ComponentBumperMine>()
        .next()
        .is_none());
    assert!(scene
        .objects_with::<well::ComponentGravityWell>()
        .next()
        .is_none());
}

#[test]
fn a_respawn_puts_one_tank_back_at_once_and_counts_no_knockout() {
    let mut scene = calyx_engine::test_support::test_scene();
    let player = tank(&mut scene, "Player", Vec3::zeros());
    let other = tank(&mut scene, "Other", vec3(5.0, 0.0, 0.0));
    scene.prepare();
    let start = Transform::from_xyz(3.0, 0.0, 4.0);
    for (tank, knocked_out) in [(player, true), (other, false)] {
        scene.write_component::<ComponentKnockout, _>(tank, |knockout| {
            knockout.home = Some(start);
            knockout.state.percent = 80.0;
            if knocked_out {
                knockout.state.knock_out();
            }
        });
    }
    respawn_now(&mut scene, player);
    let read = |tank| {
        scene
            .read_component::<ComponentKnockout, _, _>(tank, |knockout| knockout.state)
            .unwrap()
    };
    let state = read(player);
    assert!(state.is_upright() && state.is_invulnerable());
    assert_eq!((state.percent, state.knockouts), (0.0, 1));
    assert_eq!(scene.world_transform(player).position, start.position);
    assert_eq!(read(other).percent, 80.0);
}

#[test]
fn teammates_fly_through_each_other_and_enemies_do_not() {
    for (team, through) in [(1, true), (2, false)] {
        let mut scene = calyx_engine::test_support::test_scene();
        let flying = tank(&mut scene, "Flying", Vec3::zeros());
        let other = tank(&mut scene, "Other", vec3(0.0, 0.0, 6.0));
        enlist(&mut scene, flying, 1);
        enlist(&mut scene, other, team);
        let mut runner = HeadlessSceneRunner::from_scene(scene);
        runner.step();
        for (tank, speed) in [(flying, 12.0), (other, -12.0)] {
            knock_down(runner.scene_mut(), tank, vec3(0.0, 6.0, speed), 0.0);
        }
        runner.step_many(30);
        let z = |tank| runner.scene().world_transform(tank).position.z;
        assert_eq!(z(flying) > z(other), through, "team {team}");
    }
}

#[test]
fn a_reset_does_nothing_without_prototype_tanks() {
    let mut scene = calyx_engine::test_support::test_scene();
    let round = scene.create(None, None);
    scene.add_component(round, crate::projectile::ComponentProjectile::default());
    reset_round(&mut scene);
    scene.flush_deletes();
    assert!(scene
        .objects_with::<crate::projectile::ComponentProjectile>()
        .next()
        .is_some());
}

/// Gives `tank` to `team`.
pub(super) fn enlist(scene: &mut Scene, tank: GameObject, team: u32) {
    scene.write_component::<ComponentKnockout, _>(tank, |knockout| knockout.team = team);
}

#[test]
fn a_rocket_spares_teammates_and_throws_enemies_and_its_own_shooter() {
    let mut scene = calyx_engine::test_support::test_scene();
    let shooter = tank(&mut scene, "Shooter", vec3(0.0, 0.0, -2.0));
    let mate = tank(&mut scene, "Mate", vec3(2.0, 0.0, 0.0));
    let enemy = tank(&mut scene, "Enemy", vec3(0.0, 0.0, 2.0));
    for (tank, team) in [(shooter, 1), (mate, 1), (enemy, 2)] {
        enlist(&mut scene, tank, team);
    }
    scene.prepare();
    let tuning = guns::ComponentTankGuns::default().rocket_launcher;
    let attack = tally::Attack::new(
        &scene,
        shooter,
        tally::Cause::Gun(guns::Gun::RocketLauncher),
    );
    guns::explode(&mut scene, attack, shooter, Vec3::y(), &tuning);
    assert_eq!(meter(&scene, mate), (0.0, 0.0));
    assert!(meter(&scene, enemy).0 > 10.0);
    assert_eq!(meter(&scene, shooter).0, tuning.self_damage);
    // The rocket jump: the shooter leaves the ground.
    assert_eq!(body_type(&scene, shooter), RigidBodyType::Dynamic);
    assert_eq!(
        body_type(&scene, mate),
        RigidBodyType::KinematicPositionBased
    );
}

#[test]
fn a_round_hits_an_enemy_and_passes_a_teammate_and_a_dodging_tank() {
    let mut scene = calyx_engine::test_support::test_scene();
    let shooter = tank(&mut scene, "Shooter", Vec3::zeros());
    let mate = tank(&mut scene, "Mate", vec3(0.0, 0.0, 5.0));
    let dodger = tank(&mut scene, "Dodger", vec3(0.0, 0.0, 10.0));
    let enemy = tank(&mut scene, "Enemy", vec3(0.0, 0.0, 15.0));
    for (tank, team) in [(shooter, 1), (mate, 1), (dodger, 2), (enemy, 2)] {
        enlist(&mut scene, tank, team);
    }
    scene.add_component(
        dodger,
        ComponentTankAbilities {
            dodge_elapsed: Some(0.2),
            ..Default::default()
        },
    );
    scene.prepare();
    let round = guns::spawn_gun_round(
        &mut scene,
        shooter,
        Gun::Rifle,
        guns::GunTuning::default(),
        vec3(0.0, 1.0, 1.0),
        Vec3::z(),
        30.0,
    );
    for _ in 0..40 {
        guns::advance_round(&mut scene, round, 1.0 / 60.0);
        scene.flush_deletes();
    }
    assert_eq!(meter(&scene, mate).0, 0.0);
    assert_eq!(meter(&scene, dodger).0, 0.0);
    assert_eq!(meter(&scene, enemy).0, 6.0);
}

#[test]
fn a_dodge_moves_the_way_the_keys_drive() {
    let east = UnitQuaternion::from_euler_angles(0.0, std::f32::consts::FRAC_PI_2, 0.0);
    let close = |a: Vec3, b: Vec3| (a - b).magnitude() < 1e-5;
    // The keys point on the screen, whichever way the hull faces. Without
    // them it dodges forward.
    let dodge = abilities::dodge_direction;
    assert!(close(dodge(east, Vec3::z()), Vec3::z()));
    assert!(close(dodge(east, -Vec3::x()), -Vec3::x()));
    assert!(close(dodge(east, Vec3::zeros()), Vec3::x()));
}

#[test]
fn a_hooked_tank_pressed_into_a_wall_can_swing_off_it() {
    let mut scene = calyx_engine::test_support::test_scene();
    let hooked = tank(&mut scene, "Hooked", Vec3::zeros());
    let half_width = crate::hull::TANK_COLLIDER_HALF_EXTENTS.x;
    // The wall's face is 5 cm inside the hull's right side.
    wall(
        &mut scene,
        vec3(half_width + 0.45, 1.0, 0.0),
        vec3(1.0, 4.0, 20.0),
    );
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    runner.step();
    let from = runner.scene().world_transform(hooked);
    let sweep = |movement| abilities::sweep_hooked(runner.scene(), &from, movement);
    let (moved, contact) = sweep(vec3(0.5, 0.0, 0.0));
    assert!(moved.magnitude() < 1e-3);
    assert!(contact.is_some_and(|normal| normal.x < -0.9));
    assert_eq!(sweep(vec3(-0.5, 0.0, 0.1)), (vec3(-0.5, 0.0, 0.1), None));
}

#[test]
fn a_slam_counts_once_while_the_tank_keeps_touching_the_wall() {
    let mut scene = calyx_engine::test_support::test_scene();
    let hooked = tank(&mut scene, "Hooked", Vec3::zeros());
    scene.prepare();
    slam(&mut scene, hooked, 4.0, Vec3::zeros());
    assert_eq!(meter(&scene, hooked).0, 0.0, "too slow to hurt");
    scene.write_component::<ComponentKnockout, _>(hooked, |knockout| knockout.wall_contact = 0.0);
    slam(&mut scene, hooked, 20.0, Vec3::zeros());
    slam(&mut scene, hooked, 20.0, Vec3::zeros());
    assert_eq!(meter(&scene, hooked).0, 16.0);
}

#[test]
fn a_tank_off_the_ground_does_not_right_itself_and_is_knocked_out() {
    let mut scene = calyx_engine::test_support::test_scene();
    let floor = wall(&mut scene, vec3(0.0, -0.5, 0.0), vec3(10.0, 1.0, 10.0));
    scene.add_component(floor, crate::drive_surface::ComponentDriveSurface {});
    let falling = tank(&mut scene, "Falling", vec3(0.0, 0.0, 0.0));
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    runner.step();
    knock_down(runner.scene_mut(), falling, vec3(20.0, 5.0, 0.0), 2.0);
    let mut stances = Vec::new();
    for _ in 0..180 {
        runner.step();
        stances.push(
            runner
                .scene()
                .read_component::<ComponentKnockout, _, _>(falling, |k| k.state.stance)
                .unwrap(),
        );
    }
    assert!(!stances.iter().any(|s| matches!(s, Stance::Righting { .. })));
    assert!(matches!(stances.last(), Some(Stance::KnockedOut { .. })));
}

/// The prototype's scene, from a copy of the sandbox's assets.
pub(super) fn game_scene(copy: &calyx_engine::test_support::TestAssets) -> Scene {
    let registries = copy.registries();
    registries.reload_types(|types| crate::plugin_main(types));
    let path = copy.sandbox_root().join("game/scenes/knockout.cxscene");
    let scene = registries.assets().reload_by_path::<Scene>(&path);
    scene.expect("the scene loads").read().clone()
}

/// The prototype's HUD keeps every word and icon inside the view and apart
/// from the other corners' at a wide and a narrow size, in a match and after.
#[test]
fn the_hud_fits_the_view_in_a_match_and_after_it() {
    use calyx_engine::ui::{PaintCommand, UiInput, UiPoint, UiRect, UiSize};
    let copy = calyx_engine::test_support::TestAssets::game();
    let mut scene = game_scene(&copy);
    let mut ended = false;
    for expected in [
        &["A", "B", "C", "D", "5:00", "Dash", "Hook", "Boot", "Block"][..],
        &["Defeat", "KOs", "Damage", "You", "Play again", "Leave"][..],
    ] {
        for (width, height) in [(1920.0, 1080.0), (1024.0, 768.0)] {
            let view = UiRect::from_min_size(UiPoint::ZERO, UiSize::new(width, height));
            let frame = calyx_engine::scene::SceneHud::default()
                .frame(&scene, view, UiInput::default())
                .expect("the scene draws a HUD");
            let words: Vec<_> = frame
                .paint_commands
                .iter()
                .filter_map(|command| match command {
                    PaintCommand::Text(text) => Some(text),
                    _ => None,
                })
                .collect();
            for word in expected {
                let found = words.iter().find(|text| text.text == *word);
                let at = found.unwrap_or_else(|| panic!("no {word}")).position;
                assert!(
                    (0.0..=width).contains(&at.x) && (0.0..=height).contains(&at.y),
                    "{word} at {at:?} in {width}x{height}"
                );
            }
        }
        if !ended {
            let game = scene
                .objects_with::<domination::ComponentDomination>()
                .next()
                .unwrap();
            scene.write_component::<domination::ComponentDomination, _>(game, |game| {
                game.score.winner = Some(domination::TEAMS[1]);
            });
            ended = true;
        }
    }
}

/// A hit's number and a tether show where a tank is, so neither is drawn for
/// one the player's team does not see.
#[test]
fn a_hidden_tank_has_no_hit_number_and_no_tether() {
    use calyx_engine::ui::{PaintCommand, UiInput, UiPoint, UiRect, UiSize};
    let copy = calyx_engine::test_support::TestAssets::game();
    let mut scene = game_scene(&copy);
    let player = crate::vision::local_player(&scene).expect("a player");
    let enemies = enemies_of(&scene, player);
    let at = scene.world_transform(player).position;
    for (enemy, x) in [(enemies[0], 3.0), (enemies[1], -3.0)] {
        place(
            &mut scene,
            enemy,
            at + vec3(x, 0.0, 0.0),
            Default::default(),
        );
    }
    let attack = tally::Attack::new(
        &scene,
        player,
        tally::Cause::Ability(loadout::Ability::Boot),
    );
    tally::record_hit(
        &mut scene,
        enemies[0],
        attack,
        37.0,
        logic::Reaction::Shove(3.0),
    );
    let ends = [enemies[0], enemies[1]].map(|enemy| GameObjectRef::new(scene.uuid(enemy)));
    let mut drawn = |tied: bool, hidden: bool| {
        let _ = scene.write_component::<ComponentID, _>(enemies[0], |id| id.visible = !hidden);
        let tether = scene.create(None, None);
        if tied {
            scene.add_component(
                tether,
                gadgets::ComponentTether {
                    a: ends[0],
                    b: ends[1],
                    ..Default::default()
                },
            );
        }
        let view = UiRect::from_min_size(UiPoint::ZERO, UiSize::new(1920.0, 1080.0));
        let frame = calyx_engine::scene::SceneHud::default()
            .frame(&scene, view, UiInput::default())
            .expect("the scene draws a HUD");
        scene.delete(tether);
        let number = frame.paint_commands.iter().any(|command| match command {
            // Whole, since the frame rate beside it can have a 37 in it too.
            PaintCommand::Text(text) => text.text == "37",
            _ => false,
        });
        (number, frame.paint_commands.len())
    };
    let (number, untied) = drawn(false, false);
    assert!(number, "a hit in sight shows its number");
    let shown = drawn(true, false).1 - untied;
    let (number, untied) = drawn(false, true);
    assert!(!number, "a hit on a hidden tank does not");
    // What is left is the sign over the tied tank in sight. With both in sight
    // there are two of them, and the line.
    let sign = drawn(true, true).1 - untied;
    assert!(shown > 2 * sign, "{shown} drawn for both, {sign} for one");
}

#[test]
fn bots_play_a_match_to_a_winner_and_a_reset_starts_another() {
    let copy = calyx_engine::test_support::TestAssets::game();
    let mut scene = game_scene(&copy);
    let game = scene
        .objects_with::<domination::ComponentDomination>()
        .next()
        .unwrap();
    scene.write_component::<domination::ComponentDomination, _>(game, |game| {
        // Enough for the teams to meet on the way.
        game.target_score = 30.0;
    });
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    let mut steps = 0;
    while domination::winner(runner.scene()).is_none() && steps < 60 * 90 {
        runner.step();
        steps += 1;
    }
    let score = |scene: &Scene| {
        scene
            .read_component::<domination::ComponentDomination, _, _>(game, |game| game.score)
            .unwrap()
    };
    let end = score(runner.scene());
    assert!(end.winner.is_some(), "{end:?} after {steps} steps");
    assert!(
        runner
            .scene()
            .objects_with::<ComponentKnockout>()
            .any(|tank| meter(runner.scene(), tank).0 > 0.0),
        "nobody fought"
    );
    reset_round(runner.scene_mut());
    runner.step();
    let start = score(runner.scene());
    assert!(start.winner.is_none() && start.points.iter().sum::<f32>() < 0.1);
}

#[test]
fn the_arena_match_joins_every_island_and_water_kills_from_anywhere() {
    let copy = calyx_engine::test_support::TestAssets::game();
    let mut scene = game_scene(&copy);
    let drivers: Vec<_> = scene.objects_with::<ComponentDummyDriver>().collect();
    for driver in drivers {
        scene.write_component::<ComponentDummyDriver, _>(driver, |driver| {
            driver.mode = DummyMode::StayPut;
        });
    }
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    runner.step_many(3);
    let scene = runner.scene();
    let grid = domination::nav_grid(scene).expect("the arena has ground");
    let tanks: Vec<_> = scene.objects_with::<ComponentKnockout>().collect();
    assert_eq!(tanks.len(), 6);
    let zones: Vec<_> = domination::zones(scene)
        .into_iter()
        .map(|(_, at)| at)
        .collect();
    assert_eq!(zones.len(), 4);
    let pickups = scene
        .objects_with::<pickups::ComponentPickup>()
        .map(|pickup| scene.world_transform(pickup).position);
    let places: Vec<_> = zones.iter().copied().chain(pickups).collect();
    for &tank in &tanks {
        let start = scene.world_transform(tank).position;
        assert!(start.y.abs() < 0.05, "it stands: {start:?}");
        for &place in &places {
            assert!(grid.is_open(place), "{place:?} is blocked");
            let path = grid.path(start, place);
            assert!(path.is_some(), "no way from {start:?} to {place:?}");
        }
    }
    // The powerups are about as far to drive for one team as for the other.
    let spots: Vec<_> = scene
        .query::<pickups::ComponentPickup>()
        .filter(|(_, pickup)| pickup.gives == pickups::Gives::Powerup)
        .map(|(spot, pickup)| {
            assert!(pickup.random_powerup);
            assert_eq!(pickup.respawn_time, 20.0);
            scene.world_transform(spot).position
        })
        .collect();
    assert_eq!(spots.len(), 2);
    for &spot in &spots {
        let nearest = |team: u32| {
            let way = |&tank: &GameObject| {
                let start = scene.world_transform(tank).position;
                let path = grid.path(start, spot).unwrap();
                let mut from = start;
                path.iter().fold(0.0, |length, &to| {
                    let step = (to - from).xz().magnitude();
                    from = to;
                    length + step
                })
            };
            tanks
                .iter()
                .filter(|&&tank| team_of(scene, tank) == Some(team))
                .map(way)
                .fold(f32::INFINITY, f32::min)
        };
        let (west, east) = (nearest(1), nearest(2));
        assert!(
            (west - east).abs() < 0.1 * west.min(east),
            "{west} m and {east} m to {spot:?}"
        );
    }
    // Most of each zone can be stood on.
    for &zone in &zones {
        let open = (0..64)
            .filter(|i| {
                let angle = *i as f32 * std::f32::consts::TAU / 16.0;
                let radius = 1.0 + (i / 16) as f32 * 1.2;
                grid.is_open(zone + vec3(angle.cos(), 0.0, angle.sin()) * radius)
            })
            .count();
        assert!(open > 50, "{open} of 64 spots in the zone at {zone:?}");
    }
    // Thrown on to land hard, a tank stays on it; into the river or off
    // the coast, it is out as it touches the water.
    let thrown = tanks[0];
    for (at, velocity, dies) in [
        (zones[0] + vec3(0.0, 6.0, 0.0), vec3(3.0, -20.0, 0.0), false),
        (zones[1] + vec3(0.0, 6.0, 0.0), vec3(0.0, -20.0, 3.0), false),
        (zones[1] + vec3(32.3, 3.0, 28.2), vec3(0.0, 0.0, 0.0), true),
        (zones[1] + vec3(95.0, 3.0, 0.0), vec3(0.0, 0.0, 0.0), true),
    ] {
        reset_round(runner.scene_mut());
        runner.step();
        place(runner.scene_mut(), thrown, at, Default::default());
        knock_down(runner.scene_mut(), thrown, velocity, 3.0);
        runner.step_many(80);
        let (out, height) = (
            runner
                .scene()
                .read_component::<ComponentKnockout, _, _>(thrown, |k| k.state.is_knocked_out())
                .unwrap(),
            runner.scene().world_transform(thrown).position.y,
        );
        assert_eq!(out, dies, "thrown at {at:?}: at height {height}");
    }
}

#[test]
fn a_bot_rests_between_abilities() {
    let mut scene = calyx_engine::test_support::test_scene();
    let bot = tank(&mut scene, "Bot", Vec3::zeros());
    let other = tank(&mut scene, "Other", vec3(0.0, 0.0, 5.0));
    enlist(&mut scene, bot, 1);
    enlist(&mut scene, other, 2);
    scene.add_component(bot, ComponentTankAbilities::default());
    scene.add_component(bot, ComponentDummyDriver::default());
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    let (mut kicks, mut before) = (0, 0.0);
    for _ in 0..60 * 20 {
        // Always in reach of the boot.
        place(runner.scene_mut(), bot, Vec3::zeros(), Default::default());
        place(
            runner.scene_mut(),
            other,
            vec3(0.0, 0.0, 5.0),
            Default::default(),
        );
        runner.step();
        let cooldown = runner
            .scene()
            .read_component::<ComponentTankAbilities, _, _>(bot, |a| a.boot_cooldown_remaining)
            .unwrap();
        kicks += u32::from(cooldown > before);
        before = cooldown;
    }
    // Its boot alone would be ready thirteen times.
    assert!((1..=4).contains(&kicks), "{kicks} kicks in 20 s");
}

#[test]
fn a_perfect_dodge_sends_the_round_back_and_reloads() {
    let mut scene = calyx_engine::test_support::test_scene();
    let shooter = tank(&mut scene, "Shooter", Vec3::zeros());
    // It has already dashed three metres out of the way.
    let dodger = tank(&mut scene, "Dodger", vec3(3.0, 0.0, 10.0));
    enlist(&mut scene, shooter, 1);
    enlist(&mut scene, dodger, 2);
    let mut guns = ComponentTankGuns::default();
    while guns.load(Gun::Rifle).reload <= 0.0 {
        guns.pull(true, 0.01);
        guns.tick(guns.rifle.interval);
    }
    scene.add_component(dodger, guns);
    scene.add_component(
        dodger,
        ComponentTankAbilities {
            dodge_elapsed: Some(0.1),
            dodge_from: vec3(0.0, 0.9, 10.0),
            ..Default::default()
        },
    );
    scene.prepare();
    let round = guns::spawn_gun_round(
        &mut scene,
        shooter,
        Gun::Rifle,
        guns::GunTuning::default(),
        vec3(0.0, 1.0, 1.0),
        Vec3::z(),
        30.0,
    );
    for _ in 0..40 {
        guns::advance_round(&mut scene, round, 1.0 / 60.0);
        scene.flush_deletes();
    }
    assert_eq!(meter(&scene, dodger).0, 0.0);
    assert_eq!(meter(&scene, shooter).0, 6.0, "hit by its own round");
    let ammo = scene
        .read_component::<ComponentTankGuns, _, _>(dodger, |guns| guns.load(Gun::Rifle).ammo)
        .unwrap();
    assert_eq!(ammo, 8);
}

#[test]
fn a_perfect_dodge_slows_the_game_for_the_player_only_and_speeds_back_up() {
    let mut scene = calyx_engine::test_support::test_scene();
    let player = tank(&mut scene, "Player", Vec3::zeros());
    let bot = tank(&mut scene, "Bot", vec3(0.0, 0.0, 30.0));
    for tank in [player, bot] {
        scene.add_component(tank, ComponentTankAbilities::default());
    }
    scene.add_component(bot, ComponentDummyDriver::default());
    let speed = |scene: &Scene, tank| {
        scene
            .read_component::<ComponentTankAbilities, _, _>(tank, |a| a.game_speed())
            .unwrap()
    };
    assert_eq!(speed(&scene, player), 1.0);
    perfect_dodge(&mut scene, bot, Vec3::zeros());
    perfect_dodge(&mut scene, player, Vec3::zeros());
    assert_eq!(speed(&scene, bot), 1.0);
    assert_eq!(speed(&scene, player), 0.25);
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    runner.step_many(60);
    assert_eq!(speed(runner.scene(), player), 1.0);
}

#[test]
fn a_tumbling_tank_splats_on_a_wall_once_and_bounces_off() {
    let mut scene = calyx_engine::test_support::test_scene();
    wall(&mut scene, vec3(6.0, 2.0, 0.0), vec3(1.0, 8.0, 10.0));
    let thrown = tank(&mut scene, "Thrown", vec3(0.0, 1.0, 0.0));
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    runner.step();
    knock_down(runner.scene_mut(), thrown, vec3(20.0, 3.0, 0.0), 0.0);
    runner.step_many(25);
    let percent = meter(runner.scene(), thrown).0;
    assert!((percent - 16.0).abs() < 1.0, "20 m/s into it: {percent}");
    let velocity = body_velocity(runner.scene(), thrown);
    assert!(velocity.x < -6.0, "bounced: {velocity:?}");
}

#[test]
fn a_gun_is_picked_up_by_driving_over_it_and_comes_back_later() {
    let mut scene = calyx_engine::test_support::test_scene();
    let taker = tank(&mut scene, "Taker", vec3(1.0, 0.0, 0.0));
    scene.add_component(taker, ComponentTankGuns::default());
    let stand = scene.create(None, None);
    scene.add_component(
        stand,
        pickups::ComponentPickup {
            respawn_time: 1.0,
            ..Default::default()
        },
    );
    let wait = |scene: &Scene| {
        scene
            .read_component::<pickups::ComponentPickup, _, _>(stand, |pickup| pickup.wait)
            .unwrap()
    };
    let shots = |scene: &Scene| {
        scene
            .read_component::<ComponentTankGuns, _, _>(taker, |guns| guns.load(Gun::RailGun).total)
            .unwrap()
    };
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    runner.step_many(2);
    assert_eq!(shots(runner.scene()), Some(4));
    assert!(wait(runner.scene()) > 0.5, "taken");
    // It comes back, and a tank with all its shots leaves it there.
    runner.step_many(70);
    assert_eq!(wait(runner.scene()), 0.0);
    let _ = runner
        .scene_mut()
        .write_component::<ComponentTankGuns, _>(taker, |guns| guns.grant(Gun::RailGun, 1));
    runner.step();
    assert_eq!(shots(runner.scene()), Some(4));
    // The reset puts the gun back on its stand and out of the tank.
    reset_round(runner.scene_mut());
    assert_eq!(wait(runner.scene()), 0.0);
    assert_eq!(shots(runner.scene()), Some(0));
}

#[test]
fn turbo_speeds_a_tank_up_until_it_runs_out_is_knocked_out_or_reset() {
    let mut scene = calyx_engine::test_support::test_scene();
    let taker = tank(&mut scene, "Taker", vec3(1.0, 0.0, 0.0));
    scene.add_component(taker, powerups::ComponentTankPowerups::default());
    let mut quick = drive::ComponentQuickDrive::default();
    quick.speed = 9.0;
    scene.add_component(taker, quick);
    let stand = scene.create(None, None);
    scene.add_component(
        stand,
        pickups::ComponentPickup {
            gives: pickups::Gives::Powerup,
            powerup: powerups::Powerup::Turbo,
            respawn_time: 30.0,
            ..Default::default()
        },
    );
    let left = |scene: &Scene| {
        scene
            .read_component::<powerups::ComponentTankPowerups, _, _>(taker, |p| {
                p.left(powerups::Powerup::Turbo)
            })
            .unwrap()
    };
    let grant = |scene: &mut Scene| {
        powerups::grant(scene, taker, powerups::Powerup::Turbo);
    };
    let mut controller = crate::tank::ComponentTankController::default();
    let mut top_speed = |scene: &mut Scene| {
        drive::stop(scene, taker);
        for _ in 0..30 {
            drive::drive(scene, taker, Vec3::z(), 1.0 / 60.0, &mut controller).unwrap();
        }
        drive::velocity(scene, taker).magnitude()
    };
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    runner.step_many(2);
    assert!(left(runner.scene()) > 7.5, "taken");
    // A bot's 9 m/s grow by the same share as the player's 11.
    let fast = top_speed(runner.scene_mut());
    assert!((fast - 9.0 * 15.0 / 11.0).abs() < 1e-3, "{fast}");
    runner.step_many(8 * 60);
    assert_eq!(left(runner.scene()), 0.0);
    assert!((top_speed(runner.scene_mut()) - 9.0).abs() < 1e-3);

    // A knockout ends it, and so does the reset, which brings the pickup back.
    grant(runner.scene_mut());
    let mut knockout = runner
        .scene()
        .read_component::<ComponentKnockout, _, _>(taker, Clone::clone)
        .unwrap();
    knock_out(runner.scene_mut(), taker, &mut knockout);
    assert_eq!(left(runner.scene()), 0.0);
    grant(runner.scene_mut());
    reset_round(runner.scene_mut());
    assert_eq!(left(runner.scene()), 0.0);
    let wait = runner
        .scene()
        .read_component::<pickups::ComponentPickup, _, _>(stand, |pickup| pickup.wait);
    assert_eq!(wait, Some(0.0));
}

#[test]
fn heavy_hits_throws_enemies_harder_but_not_the_tank_itself() {
    use powerups::Powerup;
    use tally::{Attack, Cause};
    let mut scene = calyx_engine::test_support::test_scene();
    let shooter = tank(&mut scene, "Shooter", Vec3::zeros());
    scene.add_component(shooter, powerups::ComponentTankPowerups::default());
    let attack = Attack::new(&scene, shooter, Cause::Gun(Gun::Rifle));
    let deal = |scene: &mut Scene, own: bool, hit: Hit| {
        let target = if own {
            shooter
        } else {
            tank(scene, "Target", vec3(0.0, 0.0, 5.0))
        };
        let attack = Some(attack);
        let _ = strike(scene, target, Hit { attack, ..hit });
        meter(scene, target)
    };
    let own_plain = deal(&mut scene, true, round_hit());
    reset_tank(&mut scene, shooter);
    let plain = deal(&mut scene, false, round_hit());

    powerups::grant(&mut scene, shooter, Powerup::HeavyHits);
    let heavy = deal(&mut scene, false, round_hit());
    assert!(
        (heavy.1 - plain.1 * 1.5).abs() < 1e-3,
        "{heavy:?} {plain:?}"
    );
    assert_eq!(heavy.0, plain.0, "the same damage");
    assert_eq!(deal(&mut scene, true, round_hit()), own_plain);
    // Nor are teammates thrown harder, as by a sticky bomb passed to one.
    let mate = tank(&mut scene, "Mate", vec3(0.0, 0.0, 9.0));
    for tank in [shooter, mate] {
        let _ = scene.write_component::<ComponentKnockout, _>(tank, |knockout| knockout.team = 1);
    }
    let bomb = Hit {
        attack: Some(attack),
        ..round_hit()
    };
    let _ = strike(&mut scene, mate, bomb);
    assert_eq!(meter(&scene, mate), plain);
    // A thrown tank that runs into another flew faster for it already.
    let passed_on = Hit {
        passed_on: true,
        ..round_hit()
    };
    assert_eq!(deal(&mut scene, false, passed_on), plain);
    // The cap on knockback stays.
    let hard = Hit {
        knockback: 1000.0,
        launches: true,
        ..round_hit()
    };
    let target = tank(&mut scene, "Target", vec3(0.0, 0.0, 5.0));
    let cap = scene
        .read_component::<ComponentKnockout, _, _>(target, |knockout| knockout.knockback_cap)
        .unwrap();
    let hard = Hit {
        attack: Some(attack),
        ..hard
    };
    assert_eq!(
        strike(&mut scene, target, hard),
        Some(Reaction::Launch(cap))
    );

    // It runs out.
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    runner.step_many(8 * 60 + 2);
    assert_eq!(deal(runner.scene_mut(), false, round_hit()), plain);
}

#[test]
fn rapid_fire_halves_every_wait_but_the_rail_guns_charge() {
    use powerups::Powerup;
    const DT: f32 = 1.0 / 60.0;
    let mut scene = calyx_engine::test_support::test_scene();
    let shooter = tank(&mut scene, "Shooter", Vec3::zeros());
    scene.add_component(shooter, powerups::ComponentTankPowerups::default());
    scene.add_component(shooter, ComponentTankGuns::default());
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    runner.step();
    // Frames from the first shot until each of the next `count`, the trigger
    // held all along.
    let mut frames = |gun: Gun, count: usize, rapid: bool| {
        let scene = runner.scene_mut();
        powerups::clear(scene, shooter);
        let _ = scene.write_component::<ComponentTankGuns, _>(shooter, |guns| {
            guns.reset();
            guns.grant(gun, 90);
        });
        let (mut shots, mut frame) = (Vec::new(), 0);
        while shots.len() <= count {
            if rapid {
                // For longer than it lasts.
                powerups::grant(runner.scene_mut(), shooter, Powerup::RapidFire);
            }
            // The tank's own controller charges the gun on.
            runner.step();
            let fired = runner
                .scene_mut()
                .write_component::<ComponentTankGuns, _>(shooter, |guns| {
                    guns.pull(true, 0.0);
                    guns.state.shots as usize
                })
                .unwrap();
            if fired > shots.len() {
                shots.push(frame);
            }
            frame += 1;
            assert!(frame < 2000, "{gun:?} stopped firing");
        }
        (shots[count] - shots[0]) as f32
    };
    // The waits between shots alone, then with reloads.
    for (gun, count) in [
        (Gun::Rifle, 7),
        (Gun::Rifle, 16),
        (Gun::MachineGun, 40),
        (Gun::MachineGun, 90 - 1),
        (Gun::RocketLauncher, 4),
    ] {
        let (plain, rapid) = (frames(gun, count, false), frames(gun, count, true));
        let share = rapid / plain;
        assert!((share - 0.5).abs() < 0.03, "{gun:?} {count}: {share}");
    }
    let charge = ComponentTankGuns::default().rail_gun.charge / DT;
    let wait = |frames: f32| frames / 4.0 - charge;
    let plain = wait(frames(Gun::RailGun, 4, false));
    let rapid = wait(frames(Gun::RailGun, 4, true));
    assert!((rapid / plain - 0.5).abs() < 0.03, "{rapid} {plain}");
}

#[test]
fn repair_lowers_the_meter_and_is_left_alone_at_zero() {
    let mut scene = calyx_engine::test_support::test_scene();
    let taker = tank(&mut scene, "Taker", vec3(1.0, 0.0, 0.0));
    scene.add_component(taker, powerups::ComponentTankPowerups::default());
    let stand = scene.create(None, None);
    scene.add_component(
        stand,
        pickups::ComponentPickup {
            gives: pickups::Gives::Powerup,
            powerup: powerups::Powerup::Repair,
            respawn_time: 0.1,
            ..Default::default()
        },
    );
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    let mut after = |percent: f32| {
        runner.step_many(20);
        let _ = runner
            .scene_mut()
            .write_component::<ComponentKnockout, _>(taker, |knockout| {
                knockout.state.percent = percent;
            });
        runner.step();
        let wait = runner
            .scene()
            .read_component::<pickups::ComponentPickup, _, _>(stand, |pickup| pickup.wait);
        (meter(runner.scene(), taker).0, wait > Some(0.0))
    };
    assert_eq!(after(0.0), (0.0, false), "left there");
    assert_eq!(after(80.0), (30.0, true));
    assert_eq!(after(20.0), (0.0, true), "never below 0%");
}

#[test]
fn two_powerups_work_at_the_same_time() {
    use powerups::Powerup;
    let mut scene = calyx_engine::test_support::test_scene();
    let taker = tank(&mut scene, "Taker", Vec3::zeros());
    scene.add_component(taker, powerups::ComponentTankPowerups::default());
    powerups::grant(&mut scene, taker, Powerup::HeavyHits);
    powerups::grant(&mut scene, taker, Powerup::RapidFire);
    let shares = |scene: &Scene| {
        (
            powerups::knockback_share(scene, taker),
            powerups::fire_rate(scene, taker),
            powerups::speed_share(scene, taker),
        )
    };
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    runner.step();
    assert_eq!(shares(runner.scene()), (1.5, 2.0, 1.0));
    // Rapid fire ends first.
    runner.step_many(7 * 60);
    assert_eq!(shares(runner.scene()), (1.5, 1.0, 1.0));
    // The reset ends the rest.
    reset_round(runner.scene_mut());
    assert_eq!(shares(runner.scene()), (1.0, 1.0, 1.0));
}

#[test]
fn a_powerup_spot_draws_another_after_each_and_shows_only_its_model() {
    use powerups::Powerup;
    let mut scene = calyx_engine::test_support::test_scene();
    let taker = tank(&mut scene, "Taker", vec3(20.0, 0.0, 0.0));
    scene.add_component(taker, powerups::ComponentTankPowerups::default());
    let spot = scene.create(None, None);
    scene.add_component(
        spot,
        pickups::ComponentPickup {
            gives: pickups::Gives::Powerup,
            random_powerup: true,
            respawn_time: 20.0,
            ..Default::default()
        },
    );
    let models = Powerup::ALL.map(|powerup| {
        let model = scene.create(None, Some(spot));
        scene.add_component(model, pickups::ComponentPowerupModel { powerup });
        model
    });
    let read = |scene: &Scene| {
        let (powerup, wait) = scene
            .read_component::<pickups::ComponentPickup, _, _>(spot, |p| (p.powerup, p.wait))
            .unwrap();
        let shown: Vec<_> = Powerup::ALL
            .into_iter()
            .zip(models)
            .filter(|&(_, model)| scene.is_visible(model))
            .map(|(powerup, _)| powerup)
            .collect();
        (powerup, wait, shown)
    };
    let place = |scene: &mut Scene, x: f32| {
        scene.set_world_transform(taker, Transform::from_xyz(x, 0.0, 0.0).matrix());
        // With a use for Repair too.
        let _ = scene.write_component::<ComponentKnockout, _>(taker, |knockout| {
            knockout.state.percent = 40.0;
        });
    };
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    let mut drawn = Vec::new();
    for _ in 0..12 {
        runner.step();
        let (there, wait, shown) = read(runner.scene());
        assert_eq!((wait, shown), (0.0, vec![there]));
        drawn.push(there);
        // It stays until it is taken, and then the next is known at once.
        runner.step_many(30);
        assert_eq!(read(runner.scene()).0, there);
        place(runner.scene_mut(), 0.0);
        runner.step();
        place(runner.scene_mut(), 20.0);
        let (next, wait, shown) = read(runner.scene());
        assert_eq!((wait, shown.len()), (20.0, 0));
        runner.step_many(19 * 60);
        let (still, wait, shown) = read(runner.scene());
        assert!(wait > 0.5 && shown.is_empty(), "{wait} {shown:?}");
        assert_eq!(still, next);
        runner.step_many(61);
        assert_eq!(read(runner.scene()), (next, 0.0, vec![next]));
    }
    for powerup in Powerup::ALL {
        assert!(drawn.contains(&powerup), "{powerup:?} in {drawn:?}");
    }
    // A reset puts one there at once, drawn anew.
    place(runner.scene_mut(), 0.0);
    runner.step();
    place(runner.scene_mut(), 20.0);
    reset_round(runner.scene_mut());
    place(runner.scene_mut(), 20.0);
    runner.step();
    let (there, wait, shown) = read(runner.scene());
    assert_eq!((wait, shown), (0.0, vec![there]));
}

#[test]
fn a_bot_goes_for_a_powerup_it_has_a_use_for() {
    use powerups::Powerup;
    let mut scene = calyx_engine::test_support::test_scene();
    let bot = tank(&mut scene, "Bot", Vec3::zeros());
    scene.add_component(bot, powerups::ComponentTankPowerups::default());
    let spot = scene.create(None, None);
    let at = vec3(6.0, 0.0, 0.0);
    scene.set_world_transform(spot, Transform::from_xyz(at.x, at.y, at.z).matrix());
    scene.add_component(
        spot,
        pickups::ComponentPickup {
            gives: pickups::Gives::Powerup,
            ..Default::default()
        },
    );
    let mut wants = |powerup: Powerup, percent: f32, reach: f32, wait: f32| {
        let _ = scene.write_component::<pickups::ComponentPickup, _>(spot, |pickup| {
            pickup.powerup = powerup;
            pickup.wait = wait;
        });
        let _ = scene.write_component::<ComponentKnockout, _>(bot, |knockout| {
            knockout.state.percent = percent;
        });
        bot::pickup_near(&scene, bot, Vec3::zeros(), reach) == Some(at)
    };
    for powerup in [Powerup::Turbo, Powerup::HeavyHits, Powerup::RapidFire] {
        assert!(wants(powerup, 0.0, 10.0, 0.0), "{powerup:?}");
    }
    assert!(!wants(Powerup::Turbo, 0.0, 5.0, 0.0), "too far");
    assert!(!wants(Powerup::Turbo, 0.0, 10.0, 3.0), "not there yet");
    assert!(wants(Powerup::Repair, 30.0, 10.0, 0.0));
    assert!(!wants(Powerup::Repair, 0.0, 10.0, 0.0), "no use for it");
}

#[test]
fn a_tanks_powerups_show_over_it_but_not_their_time() {
    use powerups::Powerup;
    let mut scene = calyx_engine::test_support::test_scene();
    let taker = tank(&mut scene, "Taker", Vec3::zeros());
    scene.add_component(taker, powerups::ComponentTankPowerups::default());
    let shown = |scene: &Scene| {
        hud::statuses_of_another(scene, taker)
            .into_iter()
            .map(|status| (status.icon, status.left))
            .collect::<Vec<_>>()
    };
    powerups::grant(&mut scene, taker, Powerup::HeavyHits);
    powerups::grant(&mut scene, taker, Powerup::RapidFire);
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    runner.step_many(60);
    assert_eq!(shown(runner.scene()), [("heavy", 1.0), ("rapid", 1.0)]);
    // Rapid fire ends first.
    runner.step_many(6 * 60);
    assert_eq!(shown(runner.scene()), [("heavy", 1.0)]);
    powerups::clear(runner.scene_mut(), taker);
    assert!(shown(runner.scene()).is_empty());
}

#[test]
fn quick_driving_goes_any_way_at_once_and_stops_at_walls() {
    let mut scene = calyx_engine::test_support::test_scene();
    let quick = tank(&mut scene, "Quick", Vec3::zeros());
    scene.add_component(quick, drive::ComponentQuickDrive::default());
    wall(&mut scene, vec3(4.0, 1.0, 0.0), vec3(1.0, 2.0, 20.0));
    scene.prepare();
    let mut controller = crate::tank::ComponentTankController::default();
    let mut go = |scene: &mut Scene, way: Vec3, frames: u32| {
        for _ in 0..frames {
            drive::drive(scene, quick, way, 1.0 / 60.0, &mut controller).unwrap();
        }
        scene.world_transform(quick)
    };
    // Sideways and back, with no turn to wait for.
    let left = go(&mut scene, -Vec3::x(), 15).position;
    assert!(left.x < -1.5 && left.z.abs() < 1e-3, "{left:?}");
    // Into the wall: it stops there, and slides along it.
    let end = go(&mut scene, vec3(1.0, 0.0, 1.0).normalize(), 60);
    assert!((1.5..3.0).contains(&end.position.x), "{:?}", end.position);
    assert!(end.position.z > 5.0, "{:?}", end.position);
}

#[test]
fn two_dodges_can_be_spent_at_once_and_come_back_one_by_one() {
    let mut abilities = ComponentTankAbilities::default();
    let cooldown = abilities.dodge_cooldown;
    let mut left = |remaining: f32| {
        abilities.dodge_cooldown_remaining = remaining;
        (abilities.dodges_left(2), abilities.dodges_left(1))
    };
    assert_eq!(left(0.0), (2, 1));
    assert_eq!(left(cooldown), (1, 0));
    assert_eq!(left(cooldown * 2.0), (0, 0));
    assert_eq!(left(cooldown * 0.5), (1, 0));
    let mut back = |remaining: f32| {
        abilities.dodge_cooldown_remaining = remaining;
        abilities.dodges_back(2)
    };
    assert_eq!(back(0.0), 2.0);
    assert_eq!(back(cooldown * 0.5), 1.5);
    assert!((back(cooldown * 1.75) - 0.25).abs() < 1e-3);
}

/// A player on team 1 at the origin with the knockout HUD, and a bot on team 2
/// at `at` in a 4 x 4 m patch of brush.
fn enemy_in_brush(at: Vec3) -> (Scene, GameObject, GameObject) {
    let mut scene = calyx_engine::test_support::test_scene();
    let player = tank(&mut scene, "Player", Vec3::zeros());
    scene.add_component(player, hud::ComponentPoiseHud::default());
    let enemy = tank(&mut scene, "Enemy", at);
    scene.add_component(
        enemy,
        ComponentDummyDriver {
            mode: DummyMode::StayPut,
            ..Default::default()
        },
    );
    for (tank, team) in [(player, 1), (enemy, 2)] {
        scene.write_component::<ComponentKnockout, _>(tank, |knockout| knockout.team = team);
    }
    let patch = scene.create(None, None);
    scene.set_world_transform(patch, Transform::from_xyz(at.x, 0.0, at.z).matrix());
    scene.add_component(patch, crate::brush::ComponentBrush::default());
    let volume = scene.create(None, Some(patch));
    scene.set_transform(volume, &Transform::from_xyz(0.0, 0.75, 0.0).matrix());
    scene.add_component(
        volume,
        ComponentCollider {
            shape: ColliderShape::Cuboid {
                half_extents: vec3(2.0, 0.75, 2.0),
            },
            groups: crate::collision::BRUSH,
            ..Default::default()
        },
    );
    (scene, player, enemy)
}

#[test]
fn brush_hides_a_knockout_tank_until_it_fires_or_an_enemy_drives_in() {
    let (mut scene, player, enemy) = enemy_in_brush(vec3(0.0, 0.0, 8.0));
    crate::vision::update_fog(&mut scene, player, 0.1);
    assert!(!scene.is_visible(enemy), "brush hides it");
    assert!(scene.is_visible(player));

    crate::brush::reveal_shooter(&mut scene, enemy);
    crate::vision::update_fog(&mut scene, player, 0.1);
    assert!(scene.is_visible(enemy), "its shot gives it away");

    let (mut scene, player, enemy) = enemy_in_brush(vec3(0.0, 0.0, 8.0));
    place(
        &mut scene,
        player,
        vec3(1.0, 0.0, 7.0),
        UnitQuaternion::identity(),
    );
    crate::vision::update_fog(&mut scene, player, 0.1);
    assert!(scene.is_visible(enemy), "they share the patch");
}

#[test]
fn fog_hides_a_knockout_tank_out_of_range_and_its_mine() {
    let (mut scene, player, enemy) = enemy_in_brush(vec3(0.0, 0.0, 40.0));
    let mine = |scene: &mut Scene, owner: GameObject| {
        let mine = scene.create(None, None);
        scene.set_world_transform(mine, Transform::from_xyz(0.0, 0.0, 38.0).matrix());
        let owner = GameObjectRef::new(scene.uuid(owner));
        scene.add_component(
            mine,
            abilities::ComponentBumperMine {
                owner,
                ..Default::default()
            },
        );
        mine
    };
    let (own, other) = (mine(&mut scene, player), mine(&mut scene, enemy));
    crate::vision::update_fog(&mut scene, player, 0.1);
    assert!(!scene.is_visible(enemy));
    assert!(scene.is_visible(own), "its own mine stays in sight");
    assert!(!scene.is_visible(other));

    place(
        &mut scene,
        player,
        vec3(0.0, 0.0, 30.0),
        UnitQuaternion::identity(),
    );
    crate::vision::update_fog(&mut scene, player, 0.1);
    assert!(scene.is_visible(other), "in range");
    assert!(!scene.is_visible(enemy), "still in brush");
}

#[test]
fn brush_hides_what_its_tank_does_and_a_beam_shows_that_crosses_sight() {
    let (mut scene, player, enemy) = enemy_in_brush(vec3(0.0, 0.0, 8.0));
    // Beside the patch, in the open.
    let at = vec3(3.0, 0.3, 8.0);
    let dust = crate::combat_vfx::spawn_impact(&mut scene, at, false);
    let other = crate::combat_vfx::spawn_impact(&mut scene, at, false);
    give_away(&mut scene, enemy, &[dust]);
    crate::vision::update_fog(&mut scene, player, 0.1);
    assert!(!scene.is_visible(dust), "the hidden tank's dust");
    assert!(scene.is_visible(other), "dust of nobody's");
    crate::brush::reveal_shooter(&mut scene, enemy);
    crate::vision::update_fog(&mut scene, player, 0.1);
    assert!(scene.is_visible(dust));

    let sight = crate::vision::tank_vision(&scene, player);
    let (from, to) = (
        nalgebra_glm::vec2(-30.0, 0.0),
        nalgebra_glm::vec2(30.0, 0.0),
    );
    assert!(!sight.visible(from) && !sight.visible(to));
    assert!(sight.sees_any(from, to), "it goes through the player");
    let aside = nalgebra_glm::vec2(0.0, 40.0);
    assert!(!sight.sees_any(from + aside, to + aside));
}

#[test]
fn a_bot_neither_picks_nor_fires_at_a_tank_in_brush() {
    let (mut scene, player, hidden) = enemy_in_brush(vec3(0.0, 0.0, 8.0));
    // The hunter is on the player's team, in the open, facing the brush.
    let hunter = tank(&mut scene, "Hunter", vec3(3.0, 0.0, 0.0));
    scene.write_component::<ComponentKnockout, _>(hunter, |knockout| knockout.team = 1);
    scene.add_component(
        hunter,
        ComponentDummyDriver {
            mode: DummyMode::Bot,
            ..Default::default()
        },
    );
    crate::vision::update_fog(&mut scene, player, 0.1);
    assert_eq!(bot::pick_target(&scene, hunter), None);
    crate::brush::reveal_shooter(&mut scene, hidden);
    assert_eq!(bot::pick_target(&scene, hunter), Some(hidden));
}

#[test]
fn the_knockout_arena_has_fog_brush_and_cover_that_blocks_sight() {
    use crate::collision::{BRUSH, SIGHT_GROUP};
    let copy = calyx_engine::test_support::TestAssets::game();
    let scene = game_scene(&copy);
    assert_eq!(
        scene
            .objects_with::<crate::vision::fog_of_war::ComponentFogOfWar>()
            .count(),
        1
    );
    let mut volumes = 0;
    let (mut blocking, mut low) = (0, 0);
    for (object, collider) in scene.query::<ComponentCollider>() {
        volumes += usize::from(collider.groups == BRUSH);
        let name = scene.name(object);
        if !name.starts_with("Arena Cover") {
            continue;
        }
        let ColliderShape::Cuboid { half_extents } = collider.shape else {
            panic!("{name} is no box");
        };
        let top = scene.world_transform(object).position.y + half_extents.y;
        let blocks = collider.groups.memberships & SIGHT_GROUP != 0;
        let tall = top >= 1.5 && !name.contains("water_tower");
        assert_eq!(blocks, tall, "{name} is {top} m high");
        *(if blocks { &mut blocking } else { &mut low }) += 1;
    }
    assert!(volumes > 0 && blocking > 0 && low > 0);
}

#[test]
fn taking_a_powerup_is_heard_once_in_the_knockout_match() {
    use crate::combat_sounds::ComponentCombatSounds;
    use calyx_engine::assets::AssetAccess;
    let copy = calyx_engine::test_support::TestAssets::game();
    let game = game_scene(&copy);
    let registries = copy.registries();
    let (_, sounds) = game.query::<ComponentCombatSounds>().next().unwrap();
    let taken = sounds.powerup_taken.id();
    assert!(sounds.powerup_taken.get_ref(&registries).is_some());

    let mut scene = registries.scene();
    let speaker = scene.create(None, None);
    scene.add_component(speaker, sounds.clone());
    let taker = tank(&mut scene, "Taker", Vec3::zeros());
    scene.add_component(taker, powerups::ComponentTankPowerups::default());
    let spot = scene.create(None, None);
    let mut pickup = pickups::ComponentPickup::default();
    pickup.gives = pickups::Gives::Powerup;
    scene.add_component(spot, pickup);
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    let mut heard = 0;
    for _ in 0..60 {
        runner.step();
        let started = runner.started_sounds().iter();
        heard += started.filter(|sound| sound.clip == taken).count();
    }
    assert_eq!(heard, 1);
}

/// The knockout match's rail gun is heard as it charges and as it shoots, and its other
/// guns, which have no sounds yet, are silent.
#[test]
fn the_rail_gun_is_heard_from_its_trigger_to_its_shot() {
    use crate::combat_sounds::ComponentCombatSounds;
    use calyx_engine::assets::AssetAccess;
    use calyx_engine::component::ComponentAudioListener;
    use calyx_engine::utils::Uuid;
    let copy = calyx_engine::test_support::TestAssets::game();
    let game = game_scene(&copy);
    let registries = copy.registries();
    let (_, sounds) = game.query::<ComponentCombatSounds>().next().unwrap();
    let player = crate::vision::local_player(&game).expect("a player");
    assert!(
        game.has::<ComponentAudioListener>(player),
        "heard from the tank"
    );
    let settings = game
        .read_component::<guns::ComponentTankGuns, _, _>(player, |guns| *guns)
        .unwrap();
    const NONE: [Uuid; 0] = [];
    let clips = [sounds.rail_charge.id(), sounds.rail_shot.id()];
    let charge = settings.rail_gun.charge;
    let clip = sounds.rail_charge.get_ref(&registries).unwrap();
    let length = clip.read().duration().as_secs_f32();
    assert!((length - charge).abs() < 0.01, "{length} s for {charge} s");
    assert!(sounds.rail_shot.get_ref(&registries).is_some());

    let mut scene = registries.scene();
    let speaker = scene.create(None, None);
    scene.add_component(speaker, sounds.clone());
    let shooter = tank(&mut scene, "Shooter", Vec3::zeros());
    let barrel = scene.create(
        Some(ComponentID {
            name: "Barrel".into(),
            ..Default::default()
        }),
        Some(shooter),
    );
    let barrel = GameObjectRef::new(scene.uuid(barrel));
    scene.write_component::<crate::tank::ComponentTankController, _>(shooter, |controller| {
        controller.barrel = barrel;
    });
    let mut guns = settings;
    guns.reset();
    scene.add_component(shooter, guns);
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    runner.step();

    let grant = |runner: &mut HeadlessSceneRunner| {
        runner
            .scene_mut()
            .write_component::<guns::ComponentTankGuns, _>(shooter, |guns| {
                guns.reset();
                guns.grant(guns::Gun::RailGun, 4);
            });
    };
    let shoot = |runner: &mut HeadlessSceneRunner, dt: f32| {
        guns::fire(runner.scene_mut(), shooter, true, None, dt);
        runner.step();
        let started = runner.started_sounds().iter();
        started.map(|sound| sound.clip).collect::<Vec<Uuid>>()
    };
    grant(&mut runner);
    assert_eq!(shoot(&mut runner, 0.0), clips[..1]);
    assert_eq!(shoot(&mut runner, charge * 0.5), NONE, "it starts once");
    assert_eq!(shoot(&mut runner, charge * 0.6), clips[1..]);

    // Putting the gun away ends the charge without a shot, and the next one is heard again.
    grant(&mut runner);
    assert_eq!(shoot(&mut runner, 0.0), clips[..1]);
    runner
        .scene_mut()
        .write_component::<guns::ComponentTankGuns, _>(shooter, |guns| {
            guns.choose(guns::Gun::Rifle);
        });
    assert_eq!(shoot(&mut runner, 0.1), NONE, "the rifle has no sound yet");
    grant(&mut runner);
    assert_eq!(shoot(&mut runner, 0.0), clips[..1]);
}
