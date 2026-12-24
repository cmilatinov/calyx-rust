use std::fs;
use std::path::{Path, PathBuf};

use uuid::Uuid;

use super::{
    lib_target_name, PinnedComponent, Project, RuntimeSettings, VolumeSettings, WindowSettings,
};

#[test]
fn project_generate_and_load() {
    // Generate project
    let name = "TestProject".to_string();
    let folder = "temp".to_string();
    let project = Project::generate(name.clone(), Some(folder.clone()));

    // Validate project creation
    assert_eq!(project.name, name);
    let expected_path = Path::new("temp").join("TestProject");
    assert_eq!(project.root_directory, expected_path.clone());

    // Check assets folder was created
    let assets_path = expected_path.join("assets");
    assert!(Path::new(&assets_path).is_dir());

    // Check the .toml file
    let toml_path = expected_path.join("project.toml");
    let toml_content = fs::read_to_string(toml_path).expect("Unable to load toml content");
    assert!(toml_content.contains(&format!("name = \"{name}\"")));
    assert!(toml_content.contains("[runtime.window]"));

    // Check the player binary only calls the engine's player
    let game = fs::read_to_string(expected_path.join("src/game.rs")).unwrap();
    assert!(
        game.contains("run_player(env!(\"CARGO_MANIFEST_DIR\"), TestProject::plugin_main)"),
        "{game}"
    );
    assert!(project.is_valid());

    // Load the project
    let loaded_project = Project::load(expected_path.clone()).unwrap();

    // Validate loaded project
    assert_eq!(loaded_project.name, name);
    assert_eq!(loaded_project.root_directory, expected_path);
    assert_eq!(loaded_project.startup_scene_path(), None);
    assert_eq!(loaded_project.window().non_zero_size(), Some((1280, 720)));

    // Clean up
    fs::remove_dir_all(Path::new("temp")).unwrap();
}

/// A fresh directory holding `manifest` as its `project.toml`.
fn project_dir(test: &str, manifest: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("calyx-project-{test}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("project.toml"), manifest).unwrap();
    dir
}

const MANIFEST: &str = "name = \"Pins\"\n\
    creation_date = \"2026-01-01T00:00:00Z\"\n\
    startup_scene = \"assets/scene.cxscene\"\n";

#[test]
fn manifest_without_inspector_section_has_no_pinned_list() {
    let dir = project_dir("no-pins", MANIFEST);

    let project = Project::load(dir.clone()).unwrap();

    assert_eq!(project.inspector().pinned, None);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn pinned_list_round_trips_and_keeps_the_startup_scene() {
    let dir = project_dir("round-trip", MANIFEST);
    let transform = Uuid::from_u128(2);
    let mut project = Project::load(dir.clone()).unwrap();

    project.inspector_mut().pinned = Some(vec![PinnedComponent {
        uuid: transform,
        name: "Transform".into(),
    }]);
    project.save().unwrap();

    let manifest = fs::read_to_string(dir.join("project.toml")).unwrap();
    assert!(manifest.contains("[[inspector.pinned]]"), "{manifest}");
    let loaded = Project::load(dir.clone()).unwrap();
    assert_eq!(
        loaded.inspector().pinned,
        Some(vec![PinnedComponent {
            uuid: transform,
            name: "Transform".into(),
        }])
    );
    assert_eq!(
        loaded.startup_scene_path(),
        Some(dir.join("assets/scene.cxscene"))
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn empty_pinned_list_is_kept() {
    let dir = project_dir("empty-pins", MANIFEST);
    let mut project = Project::load(dir.clone()).unwrap();

    project.inspector_mut().pinned = Some(Vec::new());
    project.save().unwrap();

    let loaded = Project::load(dir.clone()).unwrap();
    assert_eq!(loaded.inspector().pinned, Some(Vec::new()));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn loads_startup_scene_and_window_from_project_file() {
    let dir = project_dir(
        "runtime-settings",
        "name = \"Configured project\"\ncreation_date = \"2026-01-01T00:00:00Z\"\nstartup_scene = \"assets/startup.cxscene\"\n[runtime.window]\nwidth = 1024\nheight = 768\n",
    );

    let project = Project::load(&dir).unwrap();

    assert_eq!(project.root_directory(), &dir);
    assert_eq!(project.assets_directory(), dir.join("assets"));
    assert_eq!(
        project.startup_scene_path(),
        Some(dir.join("assets/startup.cxscene"))
    );
    assert_eq!(
        project.runtime(),
        &RuntimeSettings {
            window: WindowSettings {
                title: None,
                width: 1024,
                height: 768,
                icon: None,
            },
            volume: VolumeSettings::default(),
        }
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn missing_runtime_sections_use_defaults() {
    let project = Project::from_manifest("root", "name = \"Bare project\"\n").unwrap();

    assert_eq!(project.startup_scene_path(), None);
    assert_eq!(project.steam_app_id(), None);
    assert_eq!(project.window(), &WindowSettings::default());
    assert_eq!(project.window().non_zero_size(), Some((1280, 720)));
}

#[test]
fn project_file_with_only_runtime_settings_loads() {
    let project = Project::from_manifest("root", "[runtime.window]\nwidth = 800\n").unwrap();

    assert_eq!(project.window().width, 800);
}

#[test]
fn absolute_startup_scene_is_kept() {
    let scene = std::env::temp_dir().join("absolute.cxscene");
    let manifest = format!("startup_scene = {:?}\n", scene.display().to_string());

    let project = Project::from_manifest("root", &manifest).unwrap();

    assert_eq!(project.startup_scene_path(), Some(scene));
}

#[test]
fn missing_project_file_is_an_error() {
    let root = std::env::temp_dir().join("calyx-project-missing");

    let error = Project::load(&root).unwrap_err();

    assert!(error.to_string().contains("project.toml"), "{error}");
}

#[test]
fn zero_window_dimension_has_no_size() {
    let window = WindowSettings {
        title: None,
        width: 0,
        height: 720,
        icon: None,
    };

    assert_eq!(window.non_zero_size(), None);
}

#[test]
fn zero_window_dimension_opens_at_default_size() {
    let window = WindowSettings {
        title: None,
        width: 1024,
        height: 0,
        icon: None,
    };

    assert_eq!(window.size_or_default(), (1280, 720));
}

#[test]
fn inspector_save_keeps_settings_changed_on_disk() {
    let dir = project_dir("inspector-save", MANIFEST);
    let mut project = Project::load(&dir).unwrap();
    fs::write(
        dir.join("project.toml"),
        format!("{MANIFEST}[runtime.window]\nwidth = 640\n"),
    )
    .unwrap();

    project.inspector_mut().pinned = Some(Vec::new());
    project.save_inspector().unwrap();

    let loaded = Project::load(&dir).unwrap();
    assert_eq!(loaded.inspector().pinned, Some(Vec::new()));
    assert_eq!(loaded.window().width, 640);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn assembly_of_a_hyphenated_package_has_underscores() {
    let cargo = "[package]\nname = \"lobster-tank\"\nversion = \"0.1.0\"\n";

    assert_eq!(lib_target_name(Some(cargo), "lobster-tank"), "lobster_tank");
}

#[test]
fn assembly_is_named_after_the_lib_target() {
    let cargo = "[package]\nname = \"lobster-tank\"\n[lib]\nname = \"tank_game\"\n";

    assert_eq!(lib_target_name(Some(cargo), "lobster-tank"), "tank_game");
}

#[test]
fn assembly_without_a_cargo_manifest_is_named_after_the_project() {
    assert_eq!(lib_target_name(None, "lobster-tank"), "lobster_tank");
    assert_eq!(lib_target_name(Some("not toml ["), "sandbox"), "sandbox");
}

#[test]
fn assembly_lib_name_reads_the_project_cargo_manifest() {
    let dir = project_dir("lib-name", "name = \"lobster-tank\"\n");
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"lobster-tank\"\n[lib]\npath = \"src/lib.rs\"\n",
    )
    .unwrap();

    let project = Project::load(&dir).unwrap();

    assert_eq!(project.assembly_lib_name(), "lobster_tank");
    fs::remove_dir_all(dir).unwrap();
}

fn titled(title: &str) -> Project {
    let mut project = Project::from_manifest("root", "name = \"my-project\"\n").unwrap();
    project.window_mut().title = Some(title.into());
    project
}

#[test]
fn unset_title_and_executable_name_come_from_the_project_name() {
    let project = Project::from_manifest("root", "name = \"lobster-tank\"\n").unwrap();

    assert_eq!(project.title(), "lobster-tank");
    assert_eq!(project.executable_name(), "LobsterTank");
}

#[test]
fn blank_title_is_unset() {
    assert_eq!(titled("  ").title(), "my-project");
}

#[test]
fn unset_executable_name_is_the_title_in_pascal_case() {
    for (title, expected) in [
        ("My Game", "MyGame"),
        ("tank WARS 2", "TankWARS2"),
        ("Space: Above/Below?", "SpaceAboveBelow"),
        ("\u{e9}toile noire", "\u{c9}toileNoire"),
        ("Wait...", "Wait"),
        ("???", "Game"),
    ] {
        assert_eq!(titled(title).executable_name(), expected, "{title}");
    }
}

#[test]
fn settings_round_trip_and_keep_the_other_settings_in_the_file() {
    let dir = project_dir("settings-save", MANIFEST);
    let mut project = Project::load(&dir).unwrap();
    let mut edited = project.clone();
    fs::write(
        dir.join("project.toml"),
        format!("{MANIFEST}steam_app_id = 480\n[inspector]\npinned = []\n"),
    )
    .unwrap();

    *edited.window_mut() = WindowSettings {
        title: Some(" My Game ".into()),
        width: 640,
        height: 360,
        icon: Some("assets/icon.png".into()),
    };
    *edited.executable_name_mut() = Some("Custom".into());
    *edited.startup_scene_mut() = Some("assets/other.cxscene".into());
    *edited.extra_assets_mut() = [" cards/ ", "", "models/die"].map(String::from).into();
    *edited.leave_out_unused_assets_mut() = true;
    *edited.max_sky_width_mut() = Some(4096);
    let volume = VolumeSettings {
        music: 40,
        ui: 0,
        ..Default::default()
    };
    *edited.volume_mut() = volume;
    project.save_settings(&edited).unwrap();

    let loaded = Project::load(&dir).unwrap();
    for project in [&project, &loaded] {
        assert_eq!(project.title(), "My Game");
        assert_eq!(project.executable_name(), "Custom");
        assert_eq!(
            project.startup_scene_path(),
            Some(dir.join("assets/other.cxscene"))
        );
        assert_eq!(project.window().non_zero_size(), Some((640, 360)));
        assert_eq!(project.window().icon, Some("assets/icon.png".into()));
        assert_eq!(project.extra_assets(), ["cards/", "models/die"]);
        assert!(project.leave_out_unused_assets());
        assert_eq!(project.max_sky_width(), Some(4096));
        assert_eq!(project.runtime().volume, volume);
    }
    assert_eq!(loaded.name(), "Pins");
    assert_eq!(loaded.creation_date(), "2026-01-01T00:00:00Z");
    assert_eq!(loaded.steam_app_id(), Some(480));
    assert_eq!(loaded.inspector().pinned, Some(Vec::new()));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn executable_name_is_saved_without_extension_or_forbidden_characters() {
    let dir = project_dir("executable-name", MANIFEST);
    let mut project = Project::load(&dir).unwrap();
    for (typed, stored) in [
        ("MyGame.exe", Some("MyGame")),
        ("My Game.EXE ", Some("My Game")),
        ("My:Ga/me.", Some("MyGame")),
        ("v1.2", Some("v1.2")),
        (".exe", None),
        (" ", None),
    ] {
        let mut edited = project.clone();
        *edited.executable_name_mut() = Some(typed.into());
        project.save_settings(&edited).unwrap();

        let loaded = Project::load(&dir).unwrap();
        assert_eq!(loaded.executable_name.as_deref(), stored, "{typed}");
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn skies_have_no_maximum_width_until_one_is_set() {
    let dir = project_dir("max-sky-width", MANIFEST);
    let mut project = Project::load(&dir).unwrap();
    assert_eq!(project.max_sky_width(), None);

    project.save_settings(&project.clone()).unwrap();
    let manifest = fs::read_to_string(dir.join("project.toml")).unwrap();
    assert!(!manifest.contains("max_sky_width"), "{manifest}");

    *project.max_sky_width_mut() = Some(0);
    assert_eq!(project.max_sky_width(), None);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn unset_title_and_executable_name_are_left_out_of_the_file() {
    let dir = project_dir("unset-settings", MANIFEST);
    let mut project = Project::load(&dir).unwrap();
    let mut edited = project.clone();
    edited.window_mut().title = Some(" ".into());

    project.save_settings(&edited).unwrap();

    let manifest = fs::read_to_string(dir.join("project.toml")).unwrap();
    assert!(!manifest.contains("title"), "{manifest}");
    assert!(!manifest.contains("executable_name"), "{manifest}");
    assert!(!manifest.contains("_assets"), "{manifest}");
    fs::remove_dir_all(dir).unwrap();
}
