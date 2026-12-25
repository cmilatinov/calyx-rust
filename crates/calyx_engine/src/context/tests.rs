use super::{GameContext, HostCommand, UpdatedScene};
use crate::assets::AssetRef;
use crate::audio::{AudioHold, Sound};
use crate::input::Input;
use crate::test_support::TestAssets;

/// Runs one frame of the current scene, as the player does, and returns the
/// host commands it issued.
fn player_frame(game: &mut GameContext) -> Vec<HostCommand> {
    let context = egui::Context::default();
    let input = Input::from_ctx(&context, None, &mut game.resources.input, false);
    game.update_scene(UpdatedScene::Current, &input)
}

#[test]
fn a_host_command_comes_back_from_the_update_once() {
    let assets = TestAssets::engine();
    let mut game = GameContext::new(assets.registries());
    assert!(player_frame(&mut game).is_empty());
    game.resources.host_commands.push(HostCommand::Quit);
    assert_eq!(player_frame(&mut game), [HostCommand::Quit]);
    assert!(player_frame(&mut game).is_empty(), "returned twice");
}

#[test]
fn every_host_command_of_a_frame_comes_back_in_order() {
    let assets = TestAssets::engine();
    let mut game = GameContext::new(assets.registries());
    for _ in 0..3 {
        game.resources.host_commands.push(HostCommand::Quit);
    }
    assert_eq!(player_frame(&mut game), [HostCommand::Quit; 3]);
    // A paused simulation updates no scene, and still hands back what was
    // issued.
    game.resources.host_commands.push(HostCommand::Quit);
    let context = egui::Context::default();
    let input = Input::from_ctx(&context, None, &mut game.resources.input, false);
    assert_eq!(
        game.update_scene(UpdatedScene::Simulation, &input),
        [HostCommand::Quit]
    );
}

#[test]
fn sounds_follow_the_simulation_and_the_players_scene() {
    let assets = TestAssets::engine().copied();
    let clip = assets.engine_root().join("tone.wav");
    std::fs::write(
        clip,
        include_bytes!("../assets/audio_clip/fixtures/mono.wav"),
    )
    .unwrap();
    let mut game = GameContext::new(assets.registries());
    let clip = game.registries.assets().asset_id("tone").unwrap();
    let sound = || Sound::new(&AssetRef::from_id(clip)).looped();
    let editor = UpdatedScene::Editor {
        preview_particles: false,
    };
    let frame = |game: &mut GameContext, target, hold| {
        game.resources.time.advance_by(0.05);
        game.update_audio(target, hold);
        game.audio.loudness() > 0.0
    };

    // Without Play, nothing sounds.
    let id = game.resources.audio.play(sound());
    assert!(!frame(&mut game, editor, AudioHold::Nothing));
    assert!(!game.resources.audio.is_playing(id));

    game.scenes.start_simulation();
    let id = game.resources.audio.play(sound());
    assert!(frame(&mut game, editor, AudioHold::Nothing));
    game.scenes.pause_simulation();
    frame(&mut game, editor, AudioHold::Nothing);
    assert!(!frame(&mut game, editor, AudioHold::Nothing));
    assert!(game.resources.audio.is_playing(id));
    game.scenes.start_simulation();
    assert!(frame(&mut game, editor, AudioHold::Nothing));
    game.scenes.stop_simulation();
    frame(&mut game, editor, AudioHold::Nothing);
    assert!(!frame(&mut game, editor, AudioHold::Nothing));
    assert!(!game.resources.audio.is_playing(id));

    let id = game.resources.audio.play(sound());
    assert!(frame(&mut game, UpdatedScene::Current, AudioHold::Nothing));
    frame(&mut game, UpdatedScene::Current, AudioHold::Everything);
    assert!(!frame(
        &mut game,
        UpdatedScene::Current,
        AudioHold::Everything
    ));
    assert!(game.resources.audio.is_playing(id));
    game.scenes.load_empty_scene();
    frame(&mut game, UpdatedScene::Current, AudioHold::Nothing);
    assert!(!game.resources.audio.is_playing(id));
}
