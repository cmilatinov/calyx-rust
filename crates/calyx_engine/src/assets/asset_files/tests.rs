use super::*;
use crate::assets::archive::ArchiveWriter;

/// A project folder in `root` with a scene, an icon beside its assets, and a
/// `.cxassets` file holding another version of the scene.
struct Game {
    root: PathBuf,
}

impl Game {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("calyx-asset-files-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("assets/scenes")).unwrap();
        std::fs::create_dir_all(root.join("engine")).unwrap();
        std::fs::write(root.join("assets/scenes/main.cxscene"), "folder").unwrap();
        std::fs::write(root.join("icon.png"), "icon").unwrap();
        let mut writer = ArchiveWriter::new().unwrap();
        let name = "scenes/main.cxscene".to_owned();
        writer
            .add(
                ArchiveRoot::Project,
                name,
                None,
                Vec::new(),
                &[b"packed".to_vec()],
            )
            .unwrap();
        writer.finish(&root.join(ASSETS_FILE_NAME)).unwrap();
        let root = dunce::canonicalize(root).unwrap();
        Self { root }
    }

    /// What `files` hold for the file the project names as `path`.
    fn read(&self, files: &AssetFiles, path: impl AsRef<Path>) -> String {
        let project = Project::from_manifest(&self.root, "").unwrap();
        let path = files.project_file(&project, path.as_ref());
        String::from_utf8(files.source().read(&path).unwrap()).unwrap()
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

const SCENE: &str = "assets/scenes/main.cxscene";

#[test]
fn a_projects_file_is_found_wherever_its_assets_are() {
    let game = Game::new();
    let assets = game.root.join("assets");
    let archive = game.root.join(ASSETS_FILE_NAME);

    let folders = AssetFiles::folders(&assets, &game.root.join("engine")).unwrap();
    let packed = AssetFiles::packaged(&archive, None, None).unwrap();
    let replaced = AssetFiles::packaged(&archive, Some(&assets), None).unwrap();

    for (files, content) in [
        (&folders, "folder"),
        (&packed, "packed"),
        (&replaced, "folder"),
    ] {
        assert_eq!(game.read(files, SCENE), content);
        assert_eq!(game.read(files, game.root.join(SCENE)), content);
        assert_eq!(game.read(files, "icon.png"), "icon");
    }
}

#[test]
fn a_package_whose_files_cannot_be_opened_says_which() {
    let game = Game::new();
    let archive = game.root.join(ASSETS_FILE_NAME);
    let missing = game.root.join("missing");

    let error = |files: Result<AssetFiles, BoxedError>| files.err().unwrap().to_string();
    let project = error(AssetFiles::packaged(&archive, Some(&missing), None));
    let engine = error(AssetFiles::packaged(&archive, None, Some(&missing)));
    std::fs::write(&archive, "damaged").unwrap();
    let damaged = error(AssetFiles::of_package(&game.root));
    std::fs::remove_file(&archive).unwrap();
    let absent = error(AssetFiles::of_package(&game.root));

    assert!(project.contains("CALYX_ASSETS names") && project.contains("missing"));
    assert!(engine.contains("CALYX_ENGINE_ASSETS names") && engine.contains("missing"));
    for error in [damaged, absent] {
        assert!(error.contains(ASSETS_FILE_NAME), "{error}");
    }
}

#[test]
fn an_unset_or_empty_variable_names_no_folder() {
    // No other test reads this variable.
    const NAME: &str = "CALYX_TEST_FOLDER_FROM_ENV";
    assert_eq!(folder_from_env(NAME), None);
    std::env::set_var(NAME, "");
    assert_eq!(folder_from_env(NAME), None);
    std::env::set_var(NAME, "some/folder");
    assert_eq!(folder_from_env(NAME), Some(PathBuf::from("some/folder")));
}

#[test]
fn a_project_and_engine_in_one_folder_share_one_root() {
    let game = Game::new();
    let (assets, engine) = (game.root.join("assets"), game.root.join("engine"));

    let shared = AssetFiles::folders(&assets, &assets.join(".")).unwrap();
    let separate = AssetFiles::folders(&assets, &engine).unwrap();
    let missing = AssetFiles::folders(&assets, &engine.join("gone"));

    assert_eq!(shared.roots, std::slice::from_ref(&assets));
    assert_eq!(separate.roots, [assets, engine]);
    let missing = missing.err().unwrap().to_string();
    assert!(missing.contains("engine assets not found at"), "{missing}");
}
