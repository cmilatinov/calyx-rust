use super::*;
use crate::combat::{record_kill, ComponentCombatStats, KillEvent};
use crate::combat_events::{CombatEvent, SharedObject};
use crate::combat_vfx::spawn_impact;
use crate::game_state::{ComponentGameState, GamePhase};
use crate::health::ComponentHealth;
use crate::projectile::{ComponentProjectile, ComponentProjectileTarget};
use crate::spawn::ComponentRespawnState;
use calyx_engine::component::ComponentAudioListener;
use calyx_engine::math::Transform;
use calyx_engine::registries::Registries;
use calyx_engine::test_support::{HeadlessSceneRunner, TestAssets};
use nalgebra::UnitQuaternion;
use nalgebra_glm::vec3;

pub(crate) const CANNON: &str = "6ede6b30-2af1-4229-bd77-dad59e99600a";
const RELOAD: &str = "05857c5c-b4f8-4040-b055-d653bc555e4f";
pub(crate) const TARGET_HIT: &str = "0076609a-4e52-4459-9053-3850ecf04ac4";
const COVER_HIT: &str = "ad0c2fbd-fcb5-4007-8aaf-3adc341e3063";
pub(crate) const DESTROYED: [&str; 3] = [
    "81c4ef90-2854-47e4-83a5-7a5944833b1d",
    "98a8b87a-0f7f-46c2-8e76-b116d09a8d69",
    "37de765b-6b1f-4942-9599-55fe35bc5de3",
];
const RAIL_CHARGE: &str = "379e08c1-360f-46fd-81b6-e4c23247ee7b";
const RAIL_SHOT: &str = "a35d8c57-a62e-41c4-ad20-47b206d5e864";
const IDLE: &str = "d290fd4f-b871-4e4f-b797-d8c7aa2a684f";
const MOVING: &str = "74d22294-7657-4abd-b6bd-a1eb56177ee9";

/// The game's assets with its sounds loaded, so each starts in the step that
/// asks for it.
fn game_assets() -> (TestAssets, Registries) {
    let copy = TestAssets::game();
    let assets = copy.registries();
    assets.reload_types(|types| crate::plugin_main(types));
    for id in [CANNON, RELOAD, TARGET_HIT, COVER_HIT, IDLE, MOVING]
        .into_iter()
        .chain([RAIL_CHARGE, RAIL_SHOT])
        .chain(DESTROYED)
    {
        let clip = assets.assets().load_by_id::<AudioClip>(id.parse().unwrap());
        assert!(clip.is_ok(), "{id}");
    }
    (copy, assets)
}

fn clip(id: &str) -> AssetRef<AudioClip> {
    AssetRef::from_id(id.parse().unwrap())
}

/// The component with the clips the arena gives it.
pub(crate) fn game_sounds() -> ComponentCombatSounds {
    ComponentCombatSounds {
        cannon_fire: clip(CANNON),
        reload: clip(RELOAD),
        target_hit: clip(TARGET_HIT),
        cover_hit: clip(COVER_HIT),
        destroyed: DESTROYED.map(clip).to_vec(),
        engine_idle: clip(IDLE),
        engine_moving: clip(MOVING),
        rail_charge: clip(RAIL_CHARGE),
        rail_shot: clip(RAIL_SHOT),
        ..Default::default()
    }
}

/// A scene with the game's sounds and nothing to hear.
fn scene_with_sounds(assets: &Registries) -> Scene {
    let mut scene = assets.scene();
    let sounds = scene.create(None, None);
    scene.add_component(sounds, game_sounds());
    scene
}

fn tank(scene: &mut Scene, x: f32, team: u32) -> GameObject {
    let tank = scene.create(None, None);
    scene.set_world_transform(tank, Transform::from_xyz(x, 0.0, 0.0).matrix());
    scene.add_component(tank, ComponentTankController::default());
    scene.add_component(tank, ComponentHealth::default());
    scene.add_component(
        tank,
        ComponentRespawnState {
            team,
            ..Default::default()
        },
    );
    scene.add_component(
        tank,
        ComponentCombatStats {
            team,
            ..Default::default()
        },
    );
    tank
}

/// The one-shots the last step started, and where.
fn heard(runner: &HeadlessSceneRunner) -> Vec<(String, Option<Vec3>)> {
    runner
        .started_sounds()
        .iter()
        .filter(|sound| !sound.looped)
        .map(|sound| (sound.clip.to_string(), sound.position))
        .collect()
}

fn at(id: &str, x: f32) -> (String, Option<Vec3>) {
    (id.to_string(), Some(vec3(x, 0.0, 0.0)))
}

/// The volumes of `tank`'s idle and moving loops.
fn engine(scene: &Scene, tank: GameObject) -> [f32; 2] {
    [IDLE, MOVING].map(|id| {
        scene
            .descendants_with::<ComponentAudioSource>(tank)
            .find_map(|source| {
                scene
                    .read_component::<ComponentAudioSource, _, _>(source, |source| {
                        (source.clip == clip(id) && source.looped).then_some(source.volume)
                    })
                    .flatten()
            })
            .expect("a tank has both engine sounds")
    })
}

fn set_speed(runner: &mut HeadlessSceneRunner, tank: GameObject, speed: f32) {
    let _ = runner
        .scene_mut()
        .write_component::<ComponentTankController, _>(tank, |tank| tank.speed = speed);
}

/// Kills `victim` for `killer`, and returns the sound of it.
fn kill(
    runner: &mut HeadlessSceneRunner,
    killer: Option<GameObject>,
    victim: GameObject,
) -> Vec<(String, Option<Vec3>)> {
    let event = KillEvent::new(runner.scene(), killer, victim);
    record_kill(runner.scene_mut(), &event);
    runner.step();
    heard(runner)
}

#[test]
fn a_clients_shots_and_hits_are_heard_where_they_happen() {
    let (_copy, assets) = game_assets();
    let mut runner = HeadlessSceneRunner::from_scene(scene_with_sounds(&assets));
    let fired = CombatEvent::Fired {
        round: 1,
        shooter: None::<SharedObject>,
        input: 0,
        position: vec3(5.0, 0.0, 0.0),
        rotation: UnitQuaternion::identity(),
        direction: vec3(0.0, 0.0, 1.0),
        speed: 0.0,
        lifetime: 1.0,
        radius: 0.1,
    };
    fired.play(runner.scene_mut(), &[]);
    runner.step();
    assert_eq!(heard(&runner), [at(CANNON, 5.0)]);

    for (target, x, sound) in [(true, 7.0, TARGET_HIT), (false, 9.0, COVER_HIT)] {
        let impact = CombatEvent::Impact {
            round: 1,
            position: vec3(x, 0.0, 0.0),
            target,
        };
        impact.play(runner.scene_mut(), &[]);
        runner.step();
        assert_eq!(heard(&runner), [at(sound, x)]);
    }
    runner.step();
    assert_eq!(heard(&runner), [], "each is heard once");
}

#[test]
fn a_scene_without_combat_sounds_is_silent() {
    let (_copy, assets) = game_assets();
    let mut runner = HeadlessSceneRunner::from_scene(assets.scene());
    spawn_impact(runner.scene_mut(), vec3(0.0, 0.0, 0.0), true);
    runner.step();
    assert_eq!(heard(&runner), []);
}

#[test]
fn each_kill_of_a_streak_sounds_a_step_higher_up_to_the_third() {
    let (_copy, assets) = game_assets();
    let mut scene = scene_with_sounds(&assets);
    let (a, b) = (tank(&mut scene, 0.0, 0), tank(&mut scene, 6.0, 1));
    let mate = tank(&mut scene, 3.0, 0);
    let mut runner = HeadlessSceneRunner::from_scene(scene);

    for step in [0, 1, 2, 2] {
        assert_eq!(
            kill(&mut runner, Some(a), b),
            [at(DESTROYED[step], 6.0)],
            "step {step}"
        );
    }
    // The other tank has its own streak, and ends this one.
    assert_eq!(kill(&mut runner, Some(b), a), [at(DESTROYED[0], 0.0)]);
    assert_eq!(kill(&mut runner, Some(a), b), [at(DESTROYED[0], 6.0)]);
    // One's own side and hazards count for no streak.
    assert_eq!(kill(&mut runner, Some(a), mate), [at(DESTROYED[0], 3.0)]);
    assert_eq!(kill(&mut runner, None, mate), [at(DESTROYED[0], 3.0)]);
    assert_eq!(kill(&mut runner, Some(a), b), [at(DESTROYED[1], 6.0)]);
}

#[test]
fn a_streak_ends_with_its_match() {
    let (_copy, assets) = game_assets();
    let mut scene = scene_with_sounds(&assets);
    let (a, b) = (tank(&mut scene, 0.0, 0), tank(&mut scene, 6.0, 1));
    let state = scene.create(None, None);
    let phase = |phase: GamePhase| ComponentGameState {
        phase: phase.as_u32(),
        ..Default::default()
    };
    scene.add_component(state, phase(GamePhase::Playing));
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    kill(&mut runner, Some(a), b);
    assert_eq!(kill(&mut runner, Some(a), b), [at(DESTROYED[1], 6.0)]);

    for next in [GamePhase::GameOver, GamePhase::Playing] {
        let _ = runner
            .scene_mut()
            .write_component::<ComponentGameState, _>(state, |state| *state = phase(next));
        runner.step();
    }
    assert_eq!(kill(&mut runner, Some(a), b), [at(DESTROYED[0], 6.0)]);
}

#[test]
fn the_engine_goes_from_idle_to_moving_with_the_tanks_speed() {
    let (_copy, assets) = game_assets();
    let mut scene = scene_with_sounds(&assets);
    let tank = tank(&mut scene, 0.0, 0);
    // The scene's own tanks stand still without a match.
    scene.add_component(
        tank,
        crate::session::ComponentRemoteTank {
            player: 1,
            ..Default::default()
        },
    );
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    runner.step();
    let mut loops: Vec<_> = runner
        .started_sounds()
        .iter()
        .filter(|sound| sound.looped)
        .map(|sound| sound.clip.to_string())
        .collect();
    loops.sort();
    assert_eq!(loops, [MOVING, IDLE], "both start together");

    let top = ComponentTankController::default().move_speed;
    let mut mixes = Vec::new();
    for share in [0.0, 0.25, 0.5, 0.75, 1.0] {
        set_speed(&mut runner, tank, top * share);
        runner.step();
        mixes.push(engine(runner.scene(), tank));
        assert_eq!(runner.started_sounds().len(), 0, "neither starts over");
    }
    assert!(mixes[0][0] > 0.4 && mixes[0][1] < 1e-3, "{mixes:?}");
    assert!(mixes[4][0] < 1e-3 && mixes[4][1] > 0.4, "{mixes:?}");
    for pair in mixes.windows(2) {
        assert!(
            pair[1][0] < pair[0][0] && pair[1][1] > pair[0][1],
            "{mixes:?}"
        );
    }
    set_speed(&mut runner, tank, -top * 0.5);
    runner.step();
    assert_eq!(engine(runner.scene(), tank), mixes[2], "also in reverse");
}

#[test]
fn a_destroyed_tanks_engine_is_silent() {
    let (_copy, assets) = game_assets();
    let mut scene = scene_with_sounds(&assets);
    let tank = tank(&mut scene, 0.0, 0);
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    runner.step();
    assert!(engine(runner.scene(), tank)[0] > 0.0);

    let set_alive = |runner: &mut HeadlessSceneRunner, alive| {
        let _ = runner
            .scene_mut()
            .write_component::<ComponentRespawnState, _>(tank, |state| {
                state.alive = alive;
                state.respawn_remaining = 100.0;
            });
        runner.step();
    };
    set_alive(&mut runner, false);
    assert_eq!(engine(runner.scene(), tank), [0.0, 0.0]);
    set_alive(&mut runner, true);
    assert!(engine(runner.scene(), tank)[0] > 0.0);
}

/// The arena as a player has it: the sounds, the listener, the controls and
/// the fog.
#[test]
fn the_arena_plays_the_players_shots_reload_and_hidden_enemies() {
    let (_copy, assets) = game_assets();
    let mut scene = crate::match_scene::match_scene(&assets);
    let (state, _) = scene.query::<ComponentGameState>().next().unwrap();
    let player = scene.objects_with::<ComponentTankHud>().next().unwrap();
    assert!(scene.has::<ComponentAudioListener>(player));

    // An enemy tank, in the open and then behind the arena's border.
    let enemy = tank(&mut scene, 0.0, 7);
    let near = scene.world_transform(player).position + vec3(0.0, 0.0, -4.0);
    let place = |scene: &mut Scene, at: Vec3| {
        scene.set_world_transform(enemy, Transform::from_xyz(at.x, at.y, at.z).matrix());
    };
    place(&mut scene, near);
    scene.add_component(
        enemy,
        crate::session::ComponentRemoteTank {
            player: 9,
            ..Default::default()
        },
    );
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    runner.step_many(3);
    assert_eq!(
        engine(runner.scene(), player),
        [0.0, 0.0],
        "nothing drives on the main menu"
    );
    let _ = runner
        .scene_mut()
        .write_component::<ComponentGameState, _>(state, |state| {
            state.transition_to(GamePhase::Playing);
        });
    runner.step_many(60);
    assert!(engine(runner.scene(), player)[0] > 0.0);
    assert!(engine(runner.scene(), enemy)[0] > 0.0, "an enemy in sight");
    place(runner.scene_mut(), near + vec3(500.0, 0.0, 0.0));
    runner.step_many(60);
    assert_eq!(
        engine(runner.scene(), enemy),
        [0.0, 0.0],
        "one out of sight"
    );

    // Its shots are heard all the same.
    let muzzle = near + vec3(500.0, 1.0, 0.0);
    let shooter = runner.scene().uuid(enemy);
    crate::projectile::spawn_round(
        runner.scene_mut(),
        muzzle,
        UnitQuaternion::identity(),
        ComponentProjectile {
            direction: vec3(1.0, 0.0, 0.0),
            speed: 1.0,
            lifetime_remaining: 0.05,
            shooter: calyx_engine::scene::GameObjectRef::new(shooter),
            ..Default::default()
        },
    );
    runner.step();
    assert_eq!(heard(&runner), [(CANNON.to_string(), Some(muzzle))]);
    runner.step_many(10);

    // The last round of six starts the reload, once.
    runner.press_key(egui::Key::Space);
    let (mut shots, mut reloads) = (0, 0);
    let mut shots_before_reload = 0;
    for _ in 0..220 {
        runner.step();
        for (sound, _) in heard(&runner) {
            if sound == CANNON {
                shots += 1;
            } else if sound == RELOAD {
                reloads += 1;
                shots_before_reload = shots;
            }
        }
    }
    assert_eq!(
        (shots_before_reload, reloads, shots > 6),
        (6, 1, true),
        "the reload is heard as it begins"
    );
}

#[test]
fn the_reload_stops_with_the_tank_and_goes_on_after_the_respawn() {
    let (_copy, assets) = game_assets();
    let mut scene = scene_with_sounds(&assets);
    let tank = tank(&mut scene, 0.0, 0);
    scene.add_component(tank, ComponentTankHud::default());
    let duration = ComponentTankController::default().reload_duration;
    let _ = scene.write_component::<ComponentTankController, _>(tank, |controller| {
        controller.ammo = 0;
        controller.reload_remaining = duration;
    });
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    let set_alive = |runner: &mut HeadlessSceneRunner, alive| {
        let _ = runner
            .scene_mut()
            .write_component::<ComponentRespawnState, _>(tank, |state| {
                state.alive = alive;
                state.respawn_remaining = 100.0;
            });
    };
    // Steps until the reload sound starts, and returns it with its pitch.
    let reload = |runner: &mut HeadlessSceneRunner| {
        for _ in 0..3 {
            runner.step();
            let mut started = runner.started_sounds().iter();
            if let Some(sound) = started.find(|sound| sound.clip.to_string() == RELOAD) {
                return (sound.id, sound.pitch);
            }
        }
        panic!("the reload is not heard");
    };

    let (first, pitch) = reload(&mut runner);
    assert!((pitch - 1.0).abs() < 0.05, "{pitch}");
    runner.step_many(30);
    assert!(runner.resources().audio.is_playing(first));
    set_alive(&mut runner, false);
    runner.step_many(2);
    assert!(!runner.resources().audio.is_playing(first));

    set_alive(&mut runner, true);
    let (_, pitch) = reload(&mut runner);
    assert!(pitch > 1.4 && pitch < 1.8, "{pitch}");

    // Too little of it is left for another.
    runner.step_many(20);
    set_alive(&mut runner, false);
    runner.step_many(2);
    set_alive(&mut runner, true);
    for _ in 0..30 {
        runner.step();
        assert_eq!(heard(&runner), []);
    }
}

#[test]
fn a_restart_during_a_reload_ends_its_sound() {
    let (_copy, assets) = game_assets();
    let mut scene = scene_with_sounds(&assets);
    let tank = tank(&mut scene, 0.0, 0);
    scene.add_component(tank, ComponentTankHud::default());
    let _ = scene.write_component::<ComponentTankController, _>(tank, |controller| {
        controller.ammo = 0;
        controller.reload_remaining = controller.reload_duration;
    });
    let state = scene.create(None, None);
    scene.add_component(
        state,
        ComponentGameState {
            phase: GamePhase::Playing.as_u32(),
            ..Default::default()
        },
    );
    scene.add_component(state, crate::restart::ComponentMatchRestart::default());
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    runner.step_many(10);
    let (_, sounds) = runner
        .scene()
        .query::<ComponentCombatSounds>()
        .next()
        .unwrap();
    let reload = sounds.reload_sound.expect("the reload is heard");
    assert!(runner.resources().audio.is_playing(reload));

    runner.press_key(egui::Key::R);
    runner.step_many(2);
    assert!(!runner.resources().audio.is_playing(reload));
}

#[test]
fn a_destroyed_sentry_or_practice_target_is_heard_too() {
    let (_copy, assets) = game_assets();
    let mut scene = scene_with_sounds(&assets);
    let shooter = tank(&mut scene, 0.0, 0);
    let target = scene.create(None, None);
    scene.set_world_transform(target, Transform::from_xyz(8.0, 0.0, 0.0).matrix());
    scene.add_component(target, ComponentProjectileTarget::default());
    scene.add_component(
        target,
        ComponentHealth {
            destroy_on_death: true,
            ..Default::default()
        },
    );
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    let mut network = std::mem::take(&mut runner.resources_mut().network);
    crate::projectile::apply_projectile_damage(
        runner.scene_mut(),
        &mut network,
        target,
        1000.0,
        Some(shooter),
    );
    runner.step();
    assert_eq!(heard(&runner), [at(DESTROYED[0], 8.0)]);
}

#[test]
fn a_charge_sound_waits_and_slows_with_its_charge() {
    let sound = ChargeSound {
        id: AudioManager::default().play(Sound::new(&clip(RAIL_CHARGE))),
        charged: 0.1,
        pitch: 1.0,
    };
    assert_eq!(sound.pitch_at(0.12, 1.0), 1.0);
    assert_eq!(sound.pitch_at(0.104, 0.25), 0.25, "in slow motion");
    assert_eq!(sound.pitch_at(0.1, 1.0), 0.0, "behind a block");
}
