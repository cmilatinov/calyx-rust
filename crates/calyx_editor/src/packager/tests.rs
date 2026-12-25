use std::collections::BTreeMap;

use calyx_engine::assets::AssetFiles;
use calyx_engine::registries::Registries;
use calyx_engine::test_support::test_render_context;

use super::*;

/// A project, engine assets and a stand-in executable in a folder of their
/// own, removed on drop.
struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("calyx-packager-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let fixture = Self {
            root: dunce::canonicalize(root).unwrap(),
        };
        fixture.write("built/player-bin.exe", "player");
        fixture.write("engine-root/engine/shaders/mesh.wgsl", "shader");
        fixture.write("game/Cargo.toml", "[package]\nname = \"my-game\"\n");
        fixture.write("game/assets/lib.rs", "source");
        fixture.write("game/assets/scenes/main.cxscene", "scene");
        fixture.settings("startup_scene = \"assets/scenes/main.cxscene\"");
        fixture
    }

    fn path(&self, path: &str) -> PathBuf {
        self.root.join(path)
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.path(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// Writes an image of one `colour`.
    fn image(&self, path: &str, colour: [u8; 4]) {
        self.write(path, "");
        let image = image::RgbaImage::from_pixel(40, 40, image::Rgba(colour));
        image.save(self.path(path)).unwrap();
    }

    fn settings(&self, settings: &str) {
        let text = format!("name = \"my-game\"\n{settings}\n");
        self.write("game/project.toml", &text);
    }

    fn output(&self) -> PathBuf {
        self.path("out/package")
    }

    /// The stand-in executable, as a player without Steam support.
    fn player(&self) -> BuiltPlayer {
        BuiltPlayer {
            executable: self.path("built/player-bin.exe"),
            steam_dll: None,
        }
    }

    /// Packages into [`Self::output`] with the stand-in executable.
    fn package(&self, build: BuildKind) -> Result<Package, String> {
        self.package_building(build, |_, _| Ok(self.player()))
    }

    fn package_building(
        &self,
        build: BuildKind,
        build_player: impl FnOnce(&Project, &[u8]) -> Result<BuiltPlayer, String>,
    ) -> Result<Package, String> {
        package_with(
            &test_render_context(),
            &self.path("game"),
            Some(&self.output()),
            build,
            &self.path("engine-root"),
            build_player,
        )
    }

    /// Packages and expects a refusal before anything is built.
    fn refusal(&self) -> String {
        self.package_building(BuildKind::Release, |_, _| panic!("the player was built"))
            .unwrap_err()
    }

    /// The packed files of the project and the engine, by their paths from
    /// the project's root and the engine's asset root, with their contents.
    fn packed(&self) -> BTreeMap<String, String> {
        let files = AssetFiles::packaged(&self.output().join(ASSETS_FILE_NAME), None, None);
        let registries = Registries::new(test_render_context(), files.unwrap()).unwrap();
        let assets = registries.assets();
        let mut packed = BTreeMap::new();
        for (root, prefix) in assets.asset_paths().iter().zip(["assets/", ""]) {
            for path in assets.source().paths(root).unwrap() {
                let name = path.strip_prefix(root).unwrap().display().to_string();
                let contents = assets.source().read(&path).unwrap();
                let contents = String::from_utf8_lossy(&contents).into_owned();
                packed.insert(format!("{prefix}{}", name.replace('\\', "/")), contents);
            }
        }
        packed
    }

    fn packaged_project(&self) -> Project {
        Project::load(self.output()).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Every file under `folder`, by its path with forward slashes, with its
/// contents, text or not.
fn files(folder: &Path) -> BTreeMap<String, String> {
    fn visit(root: &Path, folder: &Path, files: &mut BTreeMap<String, String>) {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                visit(root, &path, files);
                continue;
            }
            let name = path.strip_prefix(root).unwrap().display().to_string();
            let contents = String::from_utf8_lossy(&fs::read(path).unwrap()).into_owned();
            files.insert(name.replace('\\', "/"), contents);
        }
    }
    let mut result = BTreeMap::new();
    visit(folder, folder, &mut result);
    result
}

fn entries(folder: &Path) -> Vec<String> {
    let names = fs::read_dir(folder).unwrap();
    names
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}

#[test]
fn a_package_holds_only_what_the_game_needs() {
    let fixture = Fixture::new();
    for stray in [
        ".git/config",
        ".gitignore",
        ".calyx/remote.json",
        "logs/editor.log",
        "target/release/other.exe",
        "src/game.rs",
        "assets/.git/config",
        "assets/tanks/tank.rs",
        "assets/board.pdn",
    ] {
        fixture.write(&format!("game/{stray}"), "private");
    }

    let output = fixture.package(BuildKind::Release).unwrap().folder;

    assert_eq!(output, fixture.output());
    let files = files(&output);
    let names: Vec<&str> = files.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        [
            "MyGame.exe",
            "assets.cxassets",
            "calyx-package.toml",
            "project.toml",
        ]
    );
    assert_eq!(files["MyGame.exe"], "player");
    let packed = fixture.packed();
    let packed: Vec<&str> = packed.keys().map(String::as_str).collect();
    assert_eq!(
        packed,
        ["assets/scenes/main.cxscene", "engine/shaders/mesh.wgsl"]
    );
    assert_eq!(entries(&fixture.path("out")), ["package"]);
}

#[test]
fn a_game_with_steam_support_has_steams_dll_beside_it() {
    let fixture = Fixture::new();
    fixture.settings("startup_scene = \"assets/scenes/main.cxscene\"\nsteam_app_id = 480");
    fixture.write("built/out/steam_api64.dll", "steam");
    let player = BuiltPlayer {
        steam_dll: Some(fixture.path("built/out/steam_api64.dll")),
        ..fixture.player()
    };

    let output = fixture
        .package_building(BuildKind::Release, |_, _| Ok(player))
        .unwrap()
        .folder;

    assert_eq!(files(&output)["steam_api64.dll"], "steam");
    assert_eq!(fixture.packaged_project().steam_app_id(), Some(480));
}

#[test]
fn release_and_debug_differ_only_in_the_manifest() {
    let fixture = Fixture::new();
    fixture.package(BuildKind::Release).unwrap();
    let mut release = files(&fixture.output());
    fixture.package(BuildKind::Debug).unwrap();
    let mut debug = files(&fixture.output());

    let manifest = "calyx-package.toml";
    assert_eq!(release.remove(manifest).unwrap(), "build = \"release\"\n");
    assert_eq!(debug.remove(manifest).unwrap(), "build = \"debug\"\n");
    assert_eq!(release, debug);
}

#[test]
fn the_default_output_is_in_dist_and_ignored_by_git() {
    let fixture = Fixture::new();
    let package = |build| {
        package_with(
            &test_render_context(),
            &fixture.path("game"),
            None,
            build,
            &fixture.path("engine-root"),
            |_, _| Ok(fixture.player()),
        )
        .unwrap()
        .folder
    };

    let dist = fixture.path("game/dist");
    assert_eq!(package(BuildKind::Release), dist.join("MyGame-release"));
    assert_eq!(package(BuildKind::Debug), dist.join("MyGame-debug"));
    let ignored = fs::read_to_string(dist.join(".gitignore")).unwrap();
    assert_eq!(ignored, "*\n");
}

#[test]
fn a_new_package_replaces_all_of_the_previous_one() {
    let fixture = Fixture::new();
    fixture.write("game/assets/old.png", "old");
    fixture.package(BuildKind::Release).unwrap();
    fixture.write("out/package/logs/player.log", "log");
    fs::remove_file(fixture.path("game/assets/old.png")).unwrap();

    fixture.package(BuildKind::Release).unwrap();

    let files = files(&fixture.output());
    let packed = fixture.packed();
    assert!(!packed.contains_key("assets/old.png"), "{packed:?}");
    assert!(!files.contains_key("logs/player.log"), "{files:?}");
    assert_eq!(entries(&fixture.path("out")), ["package"]);
}

#[test]
fn an_empty_output_folder_is_used() {
    let fixture = Fixture::new();
    fs::create_dir_all(fixture.output()).unwrap();

    fixture.package(BuildKind::Release).unwrap();

    assert!(fixture.output().join("MyGame.exe").is_file());
    assert_eq!(entries(&fixture.path("out")), ["package"]);
}

#[test]
fn a_failed_build_or_assembly_leaves_the_previous_package() {
    let fixture = Fixture::new();
    fixture.package(BuildKind::Release).unwrap();
    let before = files(&fixture.output());
    fixture.write("game/assets/scenes/main.cxscene", "edited");

    let build = fixture.package_building(BuildKind::Debug, |_, _| Err("error[E0425]".into()));
    let missing = |_: &Project, _: &[u8]| {
        Ok(BuiltPlayer {
            executable: fixture.path("built/missing.exe"),
            steam_dll: None,
        })
    };
    let assembly = fixture.package_building(BuildKind::Debug, missing);

    assert_eq!(build.unwrap_err(), "error[E0425]");
    let assembly = assembly.unwrap_err();
    assert!(assembly.contains("missing.exe"), "{assembly}");
    assert_eq!(files(&fixture.output()), before);
    assert_eq!(entries(&fixture.path("out")), ["package"]);
}

#[test]
fn a_folder_that_is_not_a_package_is_refused_and_kept() {
    let fixture = Fixture::new();
    fixture.write("out/package/notes.txt", "mine");
    let before = files(&fixture.path("out"));

    let refusal = fixture.refusal();

    assert!(refusal.contains("is not a package"), "{refusal}");
    assert_eq!(files(&fixture.path("out")), before);
}

#[test]
fn files_added_to_the_output_during_the_build_are_kept() {
    let fixture = Fixture::new();
    let refusal = fixture.package_building(BuildKind::Release, |_, _| {
        fixture.write("out/package/notes.txt", "mine");
        Ok(fixture.player())
    });

    assert!(refusal.unwrap_err().contains("is not a package"));
    assert_eq!(entries(&fixture.path("out")), ["package"]);
    assert_eq!(entries(&fixture.output()), ["notes.txt"]);
}

#[test]
fn an_output_folder_in_the_assets_is_refused() {
    let fixture = Fixture::new();
    let refusal = package_with(
        &test_render_context(),
        &fixture.path("game"),
        Some(&fixture.path("game/assets/new/package")),
        BuildKind::Release,
        &fixture.path("engine-root"),
        |_, _| panic!("the player was built"),
    );

    let refusal = refusal.unwrap_err();
    assert!(refusal.contains("inside the project's assets"), "{refusal}");
    assert!(!fixture.path("game/assets/new").exists());
}

#[test]
fn a_project_may_have_an_engine_folder_of_its_own() {
    let fixture = Fixture::new();
    fixture.write("game/assets/tanks/engine/idle.png", "idle");
    fixture.write("game/assets/engine/piston.png", "piston");

    fixture.package(BuildKind::Release).unwrap();

    let packed = fixture.packed();
    assert_eq!(packed["assets/tanks/engine/idle.png"], "idle");
    assert_eq!(packed["assets/engine/piston.png"], "piston");
    assert_eq!(packed["engine/shaders/mesh.wgsl"], "shader");
}

#[test]
fn a_startup_scene_the_package_would_not_hold_is_refused() {
    let fixture = Fixture::new();
    fixture.write("elsewhere/main.cxscene", "scene");
    fixture.write("game/assets/scenes/main.json", "scene");
    let elsewhere = fixture.path("elsewhere/main.cxscene");

    fixture.settings("");
    let unset = fixture.refusal();
    fixture.settings("startup_scene = \"assets/missing.cxscene\"");
    let missing = fixture.refusal();
    fixture.settings(&format!("startup_scene = '{}'", elsewhere.display()));
    let outside = fixture.refusal();
    fixture.settings("startup_scene = \"assets/scenes/main.json\"");
    let other = fixture.refusal();

    assert!(unset.contains("no startup scene"), "{unset}");
    assert!(missing.contains("does not exist"), "{missing}");
    assert!(
        outside.contains("not a scene in the project's assets"),
        "{outside}"
    );
    assert!(
        other.contains("not a scene in the project's assets"),
        "{other}"
    );
}

#[test]
fn an_absolute_path_into_the_assets_becomes_relative() {
    let fixture = Fixture::new();
    fixture.image("game/assets/ui/icon.png", [255; 4]);
    fixture.settings(&format!(
        "startup_scene = '{}'\n[runtime.window]\nicon = '{}'",
        fixture.path("game/assets/scenes/main.cxscene").display(),
        fixture.path("game/assets/ui/icon.png").display()
    ));

    fixture.package(BuildKind::Release).unwrap();

    let text = fs::read_to_string(fixture.output().join("project.toml")).unwrap();
    assert!(
        text.contains("startup_scene = \"assets/scenes/main.cxscene\""),
        "{text}"
    );
    assert!(text.contains("icon = \"assets/ui/icon.png\""), "{text}");
}

#[test]
fn an_icon_that_is_no_packed_texture_is_copied_into_the_package() {
    let fixture = Fixture::new();
    fixture.image("pictures/logo.png", [255; 4]);
    fixture.image("game/branding/logo.png", [255; 4]);
    fixture.image("game/assets/logo.PNG", [255; 4]);
    let absolute = fixture.path("pictures/logo.png").display().to_string();
    for icon in [
        absolute.as_str(),
        "branding/logo.png",
        "../pictures/logo.png",
    ] {
        fixture.settings(&format!(
            "startup_scene = \"assets/scenes/main.cxscene\"\n[runtime.window]\nicon = '{icon}'"
        ));

        fixture.package(BuildKind::Release).unwrap();

        let packaged = fixture.packaged_project();
        assert_eq!(
            packaged.window().icon.as_deref(),
            Some(Path::new("icon.png"))
        );
        assert_eq!(
            fs::read(fixture.output().join("icon.png")).unwrap(),
            fs::read(fixture.path("pictures/logo.png")).unwrap()
        );
    }

    // The registry knows textures by their exact extension.
    fixture.settings(
        "startup_scene = \"assets/scenes/main.cxscene\"\n[runtime.window]\n\
         icon = \"assets/logo.PNG\"",
    );
    fixture.package(BuildKind::Release).unwrap();
    assert!(fixture.output().join("icon.PNG").is_file());
}

#[test]
fn a_missing_icon_is_refused() {
    let fixture = Fixture::new();
    fixture.settings(
        "startup_scene = \"assets/scenes/main.cxscene\"\n[runtime.window]\nicon = \"no.png\"",
    );

    let refusal = fixture.refusal();

    assert!(refusal.contains("no.png' does not exist"), "{refusal}");
}

#[test]
fn an_icon_that_is_not_an_image_is_refused() {
    let fixture = Fixture::new();
    fixture.write("game/logo.png", "not an image");
    fixture.settings(
        "startup_scene = \"assets/scenes/main.cxscene\"\n[runtime.window]\nicon = \"logo.png\"",
    );

    let refusal = fixture.refusal();

    assert!(refusal.contains("logo.png"), "{refusal}");
    assert!(!fixture.path("out").exists());
}

#[test]
fn the_player_is_built_with_the_projects_icon() {
    let fixture = Fixture::new();
    let colour = [10, 20, 30, 255];
    fixture.image("game/assets/logo.png", colour);
    fixture.settings(
        "startup_scene = \"assets/scenes/main.cxscene\"\n[runtime.window]\n\
         icon = \"assets/logo.png\"",
    );

    let package = fixture.package_building(BuildKind::Release, |_, icon| {
        let images = icon::tests::images(icon);
        assert_eq!(images.len(), 6);
        for (size, image) in images {
            assert!(image.pixels().all(|pixel| pixel.0 == colour), "{size}");
        }
        Ok(fixture.player())
    });

    package.unwrap();
}

#[test]
fn unused_assets_are_left_out_as_the_project_sets() {
    let fixture = Fixture::new();
    fixture.write("engine-root/engine/meshes/bunny.obj", "bunny");
    fixture.write("engine-root/engine/meshes/dragon.obj", "dragon");
    fixture.write("game/assets/cards/ore.obj", "ore");
    fixture.write("game/assets/props/barrel.obj", "barrel");
    fixture.image("game/assets/logo.png", [255; 4]);
    let settings = |top: &str| {
        let scene = "startup_scene = \"assets/scenes/main.cxscene\"";
        let icon = "[runtime.window]\nicon = \"assets/logo.png\"";
        fixture.settings(&format!("{scene}\n{top}\n{icon}"));
        fixture
            .package(BuildKind::Release)
            .map(|package| package.left_out)
    };

    let unused_engine = ["engine/meshes/bunny", "engine/meshes/dragon"];
    assert_eq!(settings("").unwrap(), unused_engine);

    let listed = "extra_assets = [\"engine/meshes/bunny\", \"cards/\"]";
    assert_eq!(settings(listed).unwrap(), ["engine/meshes/dragon"]);
    let left_out = settings(&format!("{listed}\nleave_out_unused_assets = true"));
    assert_eq!(left_out.unwrap(), ["engine/meshes/dragon", "props/barrel"]);
    let packed = fixture.packed();
    let packed: Vec<&str> = packed.keys().map(String::as_str).collect();
    assert_eq!(
        packed,
        [
            "assets/cards/ore.obj",
            "assets/logo.png",
            "assets/scenes/main.cxscene",
            "engine/meshes/bunny.obj",
            "engine/shaders/mesh.wgsl",
        ]
    );

    let error = settings("extra_assets = [\"cards/wool\"]").unwrap_err();
    assert!(error.contains("`cards/wool`"), "{error}");
}

#[test]
fn the_projects_maximum_sky_size_applies_to_the_package() {
    let fixture = Fixture::new();
    let sky = "game/assets/sky.hdr";
    fixture.write(sky, "");
    let image = image::Rgb32FImage::from_fn(64, 32, |x, y| image::Rgb([x as f32, y as f32, 1.0]));
    image.save(fixture.path(sky)).unwrap();
    let source = fs::read(fixture.path(sky)).unwrap();

    let startup_scene = "startup_scene = \"assets/scenes/main.cxscene\"";
    for (settings, pixels) in [("", 64 * 32), ("max_sky_width = 16\n", 16 * 8)] {
        fixture.settings(&format!("{settings}{startup_scene}"));
        fixture.package(BuildKind::Release).unwrap();

        let path = fixture.output().join(ASSETS_FILE_NAME);
        let files = AssetFiles::packaged(&path, None, None).unwrap();
        let registries = Registries::new(test_render_context(), files).unwrap();
        let assets = registries.assets();
        let packed = assets.source().read(&assets.root_path().join("sky.hdr"));
        // Four bytes per pixel after a header of 20.
        assert_eq!(packed.unwrap().len(), 20 + 4 * pixels, "{settings}");
        assert!(fs::read(fixture.path(sky)).unwrap() == source);
    }
}
