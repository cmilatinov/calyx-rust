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
    runner.press_key(egui::Key::R);
    runner.step();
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
    for _ in 0..2 {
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
