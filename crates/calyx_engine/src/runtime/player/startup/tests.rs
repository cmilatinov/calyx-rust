use super::*;
use crate::test_support::{test_registries, test_scene};

extern "C" fn no_plugin(_: &mut crate::reflect::type_registry::TypeRegistry) {}

#[test]
fn a_game_starts_with_the_projects_volumes() {
    let directory = std::env::temp_dir().join(format!("calyx-volumes-{}", uuid::Uuid::new_v4()));
    let assets = directory.join("assets");
    std::fs::create_dir_all(&assets).unwrap();
    let manifest = "startup_scene = \"assets/main.cxscene\"\n[runtime.volume]\nmusic = 40\n";
    let project = Project::from_manifest(&directory, manifest).unwrap();
    let files = AssetFiles::folders(&assets, &assets).unwrap();
    let source = GameSource::new(&project, files, no_plugin).unwrap();

    let registries = test_registries();
    let scene = registries.assets().create("main".into(), test_scene());
    let loaded = LoadedGame {
        scene: scene.unwrap(),
        registries,
        volumes: source.volumes,
    };
    let game = loaded.start(Steam::default());
    let volumes = game.resources.audio.volumes;
    assert_eq!((volumes.music, volumes.effects), (0.4, 1.0));
    std::fs::remove_dir_all(directory).unwrap();
}
