use super::*;
use crate::game_state::ComponentGameState;
use crate::hud::{choose, MenuAction};
use calyx_engine::registries::Registries;
use calyx_engine::scene::GameObject;
use calyx_engine::test_support::{HeadlessSceneRunner, TestAssets};

const CLICK: &str = "6ce1eb59-124b-41d6-a643-74f4e0498b89";
const START: &str = "e9c1be07-b249-4450-919b-38370ed9a160";
const END: &str = "928ca6d3-02ab-44c4-9cd8-b90d3dd88163";
const MENU: &str = "78ad21e0-ded5-4f7b-bc0f-2bff73f781f1";
const MATCH: &str = "92fdb4b4-d4a7-42dc-bf08-7dff227e6ee5";

/// The game's assets with these sounds loaded, so each starts in the step
/// that asks for it.
fn game_assets() -> (TestAssets, Registries) {
    let copy = TestAssets::game();
    let assets = copy.registries();
    assets.reload_types(|types| crate::plugin_main(types));
    for id in [CLICK, START, END, MENU, MATCH] {
        let clip = assets.assets().load_by_id::<AudioClip>(id.parse().unwrap());
        assert!(clip.is_ok(), "{id}");
    }
    (copy, assets)
}

fn music(runner: &HeadlessSceneRunner) -> Option<String> {
    runner.resources().audio.music().map(|id| id.to_string())
}

/// The one-shots `steps` steps start.
fn heard(runner: &mut HeadlessSceneRunner, steps: usize) -> Vec<String> {
    let mut heard = Vec::new();
    for _ in 0..steps {
        runner.step();
        let started = runner.started_sounds().iter();
        // The arena's own loops are not what this is about.
        heard.extend(
            started
                .filter(|sound| !sound.looped)
                .map(|sound| sound.clip.to_string()),
        );
    }
    heard
}

/// Chooses `action` as its button does, and returns what is heard then.
fn chosen(runner: &mut HeadlessSceneRunner, action: MenuAction) -> Vec<String> {
    let mut resources = std::mem::take(runner.resources_mut());
    choose(runner.scene_mut(), &mut resources, action);
    *runner.resources_mut() = resources;
    heard(runner, 4)
}

fn request_end(runner: &mut HeadlessSceneRunner, state: GameObject) {
    let _ = runner
        .scene_mut()
        .write_component::<ComponentGameState, _>(state, |state| {
            state.finish_match_requested = true;
        });
}

#[test]
fn the_arena_plays_its_clicks_match_sounds_and_music() {
    let (copy, assets) = game_assets();
    let scene = assets
        .assets()
        .reload_by_path::<Scene>(&copy.sandbox_root().join("game/scenes/arena.cxscene"))
        .expect("the arena should load")
        .read()
        .clone();
    let (state, _) = scene.query::<ComponentGameState>().next().unwrap();
    let mut runner = HeadlessSceneRunner::from_scene(scene);

    assert!(heard(&mut runner, 2).is_empty());
    assert_eq!(music(&runner).as_deref(), Some(MENU));

    assert_eq!(chosen(&mut runner, MenuAction::Play), [CLICK]);
    assert_eq!(music(&runner).as_deref(), Some(MENU), "also in the lobby");
    assert_eq!(chosen(&mut runner, MenuAction::Ready), [CLICK, START]);
    assert_eq!(music(&runner).as_deref(), Some(MATCH));

    request_end(&mut runner, state);
    assert_eq!(heard(&mut runner, 4), [END]);
    assert_eq!(music(&runner).as_deref(), Some(MATCH), "under the results");

    assert_eq!(chosen(&mut runner, MenuAction::Rematch), [CLICK]);
    assert_eq!(music(&runner).as_deref(), Some(MENU));
    assert_eq!(chosen(&mut runner, MenuAction::Ready), [CLICK, START]);

    // Leaving a match is not its end.
    assert_eq!(chosen(&mut runner, MenuAction::MainMenu), [CLICK]);
    assert_eq!(music(&runner).as_deref(), Some(MENU));
    assert_eq!(chosen(&mut runner, MenuAction::Quit), [CLICK]);
}

/// A joining client is on its main menu until the host's first word of the
/// match.
#[test]
fn a_player_who_joins_a_match_under_way_hears_only_its_music() {
    let (_copy, assets) = game_assets();
    for (elapsed, sounds) in [(0.1, vec![START.to_string()]), (30.0, vec![])] {
        let mut scene = assets.scene();
        let object = scene.create(None, None);
        scene.add_component(object, ComponentGameState::default());
        let clip = |id: &str| AssetRef::from_id(id.parse().unwrap());
        scene.add_component(
            object,
            ComponentMatchSounds {
                click: clip(CLICK),
                match_start: clip(START),
                match_end: clip(END),
                menu_music: clip(MENU),
                match_music: clip(MATCH),
                ..Default::default()
            },
        );
        let mut runner = HeadlessSceneRunner::from_scene(scene);
        assert!(heard(&mut runner, 3).is_empty());
        assert_eq!(music(&runner).as_deref(), Some(MENU));
        let _ = runner
            .scene_mut()
            .write_component::<ComponentGameState, _>(object, |state| {
                state.transition_to(GamePhase::Playing);
                state.phase_elapsed = elapsed;
            });
        assert_eq!(heard(&mut runner, 3), sounds, "{elapsed} s into the match");
        assert_eq!(music(&runner).as_deref(), Some(MATCH));
    }
}
