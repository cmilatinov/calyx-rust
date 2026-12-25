use super::*;
use crate::combat::ComponentCombatStats;
use crate::hud::ComponentTankHud;
use crate::match_rules::match_rules;
use crate::tank::ComponentTankController;
use calyx_engine::scene::GameObject;
use calyx_engine::test_support::{HeadlessSceneRunner, TestAssets};

/// Names, places and health of what can be destroyed.
fn targets(scene: &Scene) -> Vec<(String, [i32; 3], i32, usize)> {
    let mut targets: Vec<_> = scene
        .query::<ComponentHealth>()
        .filter(|(_, health)| health.destroy_on_death)
        .map(|(object, health)| {
            let at = scene.world_transform(object).position;
            (
                scene.name(object),
                [at.x, at.y, at.z].map(|v| (v * 100.0).round() as i32),
                health.current_health as i32,
                scene.descendants(object).count(),
            )
        })
        .collect();
    targets.sort();
    targets
}

fn press_restart(runner: &mut HeadlessSceneRunner) {
    let before = crate::hud::MenuScreen::in_scene(runner.scene());
    runner.press_key(egui::Key::R);
    runner.step();
    let shown = crate::hud::MenuScreen::in_scene(runner.scene());
    assert!(shown.is_none() || shown == before, "{shown:?} flashes up");
    runner.release_key(egui::Key::R);
    runner.step_many(4);
}

#[test]
fn the_arenas_match_restarts_with_everything_it_began_with() {
    let copy = TestAssets::game();
    let assets = copy.registries();
    assets.reload_types(|types| crate::plugin_main(types));
    let scene = assets
        .assets()
        .reload_by_path::<Scene>(&copy.sandbox_root().join("game/scenes/arena.cxscene"))
        .expect("the arena should load")
        .read()
        .clone();
    let (state, _) = scene.query::<ComponentGameState>().next().unwrap();
    let tank = scene.objects_with::<ComponentTankHud>().next().unwrap();
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    runner.step_many(2);
    let phase = |runner: &HeadlessSceneRunner| crate::game_state::game_phase(runner.scene());

    press_restart(&mut runner);
    assert_eq!(phase(&runner), Some(GamePhase::MainMenu), "no match yet");

    let _ = runner
        .scene_mut()
        .write_component::<ComponentGameState, _>(state, |state| {
            state.transition_to(GamePhase::Playing);
        });
    let before = targets(runner.scene());
    assert_eq!(before.len(), 3);
    // Twice, since the second time replaces copies.
    for round in 0..2 {
        runner.step_many(90);
        let scene = runner.scene_mut();
        let all: Vec<GameObject> = scene
            .query::<ComponentHealth>()
            .filter(|(_, health)| health.destroy_on_death)
            .map(|(object, _)| object)
            .collect();
        scene.delete(all[0]);
        scene.delete(all[1]);
        let _ = scene.write_component::<ComponentHealth, _>(all[2], |health| {
            health.current_health = 10.0;
        });
        let _ = scene.write_component::<ComponentCombatStats, _>(tank, |stats| stats.kills = 2);
        let _ = scene.write_component::<ComponentTankController, _>(tank, |tank| tank.ammo = 1);
        // The second time from the results of the match.
        if round == 1 {
            let _ = scene.write_component::<ComponentGameState, _>(state, |state| {
                state.finish_match_requested = true;
            });
        }
        runner.step_many(2);
        assert_eq!(targets(runner.scene()).len(), 1);

        press_restart(&mut runner);
        let scene = runner.scene();
        assert_eq!(phase(&runner), Some(GamePhase::Playing));
        assert_eq!(targets(scene), before);
        assert!(match_rules(scene).unwrap().elapsed() < 0.2);
        let kills = scene.read_component::<ComponentCombatStats, _, _>(tank, |s| s.kills);
        let ammo = scene.read_component::<ComponentTankController, _, _>(tank, |t| t.ammo);
        assert_eq!((kills, ammo), (Some(0), Some(6)));
    }
}

#[test]
fn a_player_in_a_session_cannot_restart_the_match() {
    let assets = TestAssets::game();
    let registries = assets.registries();
    registries.reload_types(|types| crate::plugin_main(types));
    let mut scene = registries.scene();
    let state = scene.create(None, None);
    scene.add_component(
        state,
        ComponentGameState {
            phase: GamePhase::Playing.as_u32(),
            ..Default::default()
        },
    );
    scene.add_component(state, ComponentMatchRestart::default());
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    let elapsed = |runner: &HeadlessSceneRunner| {
        let (_, state) = runner.scene().query::<ComponentGameState>().next().unwrap();
        state.phase_elapsed
    };
    runner.step_many(30);
    press_restart(&mut runner);
    assert!(elapsed(&runner) < 0.2, "alone it restarts");

    let network = &mut runner.resources_mut().network;
    network.host("127.0.0.1:0".parse().unwrap()).unwrap();
    runner.step_many(30);
    press_restart(&mut runner);
    assert!(elapsed(&runner) > 0.5);
}
