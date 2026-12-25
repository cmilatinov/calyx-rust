//! Runs the player from a package folder: this test binary copies itself
//! beside a package manifest and runs the copy as the game. The package lacks
//! its project or its assets, so the player stops with an error.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use calyx_engine::reflect::type_registry::TypeRegistry;
use calyx_engine::reflect::Reflect;
use calyx_engine::runtime::run_player;
use calyx_engine::utils::TypeUuid;
use calyx_project::package::{BuildKind, PackageManifest, ASSETS_FILE_NAME};

/// A type of the game's, which puts its crate in the log filter.
#[derive(Default, TypeUuid, Reflect)]
#[uuid = "0b0f3f1e-5f0c-4c5e-9d38-7a4f7b1d9c62"]
#[allow(dead_code)]
struct GameType {
    value: f32,
}

extern "C" fn plugin_main(_: &mut TypeRegistry) {}

/// The game: only does something in the copy
/// [`log_of_a_package`] runs.
#[test]
#[ignore = "run by the other tests, from a package folder"]
fn game() {
    // A project directory that exists, which a package ignores.
    let sandbox = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../sandbox");
    run_player(sandbox, plugin_main).unwrap_err();
    log::info!("a message from the game");
    panic!("the game broke");
}

#[test]
fn a_packages_log_holds_a_startup_error_and_a_panic() {
    let log = log_of_a_package("project.toml", |_| {});
    assert!(
        log.contains("packaged_player - a message from the game"),
        "{log}"
    );
    assert!(log.contains("the game broke"), "{log}");
}

#[test]
fn a_packages_log_names_an_assets_file_that_is_missing_or_damaged() {
    let project = |package: &Path| {
        fs::write(
            package.join("project.toml"),
            "startup_scene = \"assets/a.cxscene\"",
        )
        .unwrap()
    };
    log_of_a_package(ASSETS_FILE_NAME, project);
    let log = log_of_a_package(ASSETS_FILE_NAME, |package| {
        project(package);
        fs::write(package.join(ASSETS_FILE_NAME), "damaged").unwrap();
    });
    assert!(log.contains("too short to be a .cxassets file"), "{log}");
}

/// The log of a package `fill` leaves without a usable `missing` file, checked
/// to hold an error that names that file. It runs headless, since an error
/// stops a windowed player in a message box.
fn log_of_a_package(missing: &str, fill: impl FnOnce(&Path)) -> String {
    let package = std::env::temp_dir().join(format!(
        "calyx-packaged-player-{}-{missing}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&package);
    fs::create_dir_all(&package).unwrap();
    let executable = package.join(format!("game{}", std::env::consts::EXE_SUFFIX));
    fs::copy(std::env::current_exe().unwrap(), &executable).unwrap();
    PackageManifest {
        build: BuildKind::Debug,
    }
    .save(&package)
    .unwrap();
    fill(&package);

    let status = Command::new(&executable)
        .args(["--exact", "game", "--ignored"])
        .current_dir(std::env::temp_dir())
        .env("CALYX_HEADLESS", "1")
        .env("CALYX_REMOTE_PORT", "0")
        .env_remove("CALYX_ASSETS")
        .env_remove("CALYX_ENGINE_ASSETS")
        .env_remove("CALYX_LOG")
        .env_remove("RUST_LOG")
        .output()
        .unwrap()
        .status;

    assert!(!status.success());
    let logs: Vec<PathBuf> = fs::read_dir(package.join("logs"))
        .expect("the package has a logs folder")
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(logs.len(), 1, "{logs:?}");
    let log = fs::read_to_string(&logs[0]).unwrap();
    let missing = package.join(missing).display().to_string();
    assert!(
        log.contains("ERROR") && log.contains(&missing),
        "the startup error names the package's file: {log}"
    );
    fs::remove_dir_all(package).unwrap();
    log
}
