use super::scene_paths_match;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn configured_scene_path_matches_the_open_scene_after_canonicalization() {
    let root = std::env::temp_dir().join(format!(
        "calyx-project-manager-path-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&root).unwrap();
    let scene = root.join("scene.cxscene");
    fs::write(&scene, "{}").unwrap();

    assert!(scene_paths_match(
        Some(&scene),
        &root.join(".").join("scene.cxscene")
    ));
    assert!(!scene_paths_match(
        Some(&scene),
        &root.join("other.cxscene")
    ));

    fs::remove_dir_all(root).unwrap();
}

/// Editor play runs the scene open in the editor, not the startup scene
/// a project's `project.toml` names for the standalone player.
#[test]
fn editor_play_runs_the_open_scene_rather_than_the_startup_scene() {
    use super::ProjectManager;
    use crate::scene_file::write_scene_file;
    use calyx_engine::component::ComponentID;
    use calyx_engine::context::GameContext;
    use calyx_engine::input::Input;
    use calyx_engine::test_support::{test_registries_with_assets, test_scene};

    let root = std::env::temp_dir().join(format!(
        "calyx-project-startup-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let levels = root.join("assets").join("levels");
    fs::create_dir_all(&levels).unwrap();
    let root = dunce::canonicalize(root).unwrap();
    fs::write(
        root.join("project.toml"),
        "name = \"startup-project\"
             creation_date = \"2026-01-01T00:00:00Z\"
             startup_scene = \"assets/levels/first.cxscene\"
             [runtime.window]
width = 800
height = 600
",
    )
    .unwrap();
    let mut startup = test_scene();
    startup.create(
        Some(ComponentID {
            name: "Configured startup object".into(),
            ..Default::default()
        }),
        None,
    );
    let startup_path = root.join("assets").join("levels").join("first.cxscene");
    write_scene_file(&startup_path, &startup).unwrap();
    let mut other = test_scene();
    other.create(
        Some(ComponentID {
            name: "Named scene object".into(),
            ..Default::default()
        }),
        None,
    );
    let other_path = root.join("assets").join("levels").join("other.cxscene");
    write_scene_file(&other_path, &other).unwrap();

    let mut game = GameContext::new(test_registries_with_assets(vec![root.join("assets")]));
    game.scenes.current_scene_mut().create(
        Some(ComponentID {
            name: "Authoring object".into(),
            ..Default::default()
        }),
        None,
    );
    let project = ProjectManager::new(
        game.registries.clone(),
        &root,
        crate::background::Background::new(),
    )
    .unwrap();
    assert_eq!(
        project.runtime_settings().window.non_zero_size(),
        Some((800, 600))
    );

    let started = project.start_simulation(&mut game.scenes, None).unwrap();
    game.scenes.start_simulation();

    assert_eq!(started, None);
    assert!(game.scenes.is_simulating());
    let names = |scene: &calyx_engine::scene::Scene| {
        scene
            .objects()
            .map(|object| scene.name(object))
            .collect::<Vec<_>>()
    };
    assert_eq!(names(game.scenes.simulation_scene()), ["Authoring object"]);
    assert_eq!(names(game.scenes.current_scene()), ["Authoring object"]);

    // The open scene runs a frame like any other simulation.
    let input_context = egui::Context::default();
    let input = Input::from_ctx(&input_context, None, &mut game.resources.input, false);
    let assets = game.registries.clone();
    game.scenes.prepare();
    game.scenes.update(&assets, &mut game.resources, &input);
    drop(assets);
    game.scenes.stop_simulation();
    assert!(!game.scenes.is_simulating());

    // A scene named for the run replaces the open scene.
    let started = project
        .start_simulation(&mut game.scenes, Some(other_path.clone()))
        .unwrap();
    assert_eq!(started.as_deref(), Some(other_path.as_path()));
    assert_eq!(
        names(game.scenes.simulation_scene()),
        ["Named scene object"]
    );
    game.scenes.stop_simulation();

    drop((project, game));
    fs::remove_dir_all(root).unwrap();
}

/// Reloads a real project assembly.
mod assembly_reload;
