//! Runs the player from a package folder: this test binary copies itself
//! beside a package manifest and runs the copy as the game. The package lacks
//! its project or its assets, so the player stops with an error.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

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

/// The game, when it crashes outside Rust code.
#[cfg(windows)]
#[test]
#[ignore = "run by the other tests, from a package folder"]
fn crashing_game() {
    let sandbox = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../sandbox");
    run_player(sandbox, plugin_main).unwrap_err();
    // SAFETY: none, it is there to crash.
    unsafe { std::ptr::null_mut::<u8>().write_volatile(1) };
}

#[cfg(windows)]
#[test]
fn a_packages_log_says_how_it_crashed_and_is_kept() {
    let log = log_of_a_package("crashing_game", "project.toml", |_| {});
    assert!(log.contains("The game crashed at game.exe+0x"), "{log}");
    assert!(log.contains("The crash's stack: game.exe+0x"), "{log}");
    let end = "The game did not close normally: code 0xC0000005, access violation";
    assert!(log.contains(end), "{log}");
}

#[test]
fn a_packages_log_holds_a_startup_error_and_a_panic() {
    let log = log_of_a_package("game", "project.toml", |_| {});
    assert!(
        log.contains("packaged_player - a message from the game"),
        "{log}"
    );
    assert!(log.contains("the game broke"), "{log}");
    assert!(
        log.contains("packaged_player::game"),
        "its backtrace: {log}"
    );
    if cfg!(windows) {
        assert!(log.contains("The panic's stack: game.exe+0x"), "{log}");
    }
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
    log_of_a_package("game", ASSETS_FILE_NAME, project);
    let log = log_of_a_package("game", ASSETS_FILE_NAME, |package| {
        project(package);
        fs::write(package.join(ASSETS_FILE_NAME), "damaged").unwrap();
    });
    assert!(log.contains("too short to be a .cxassets file"), "{log}");
}

/// The log of the test `game` in a package `fill` leaves without a usable `missing` file, checked
/// to hold an error that names that file. It runs headless, since an error
/// stops a windowed player in a message box.
fn log_of_a_package(game: &str, missing: &str, fill: impl FnOnce(&Path)) -> String {
    let package = std::env::temp_dir().join(format!(
        "calyx-packaged-player-{}-{game}-{missing}",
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
        .args(["--exact", game, "--ignored"])
        .current_dir(std::env::temp_dir())
        .env("CALYX_HEADLESS", "1")
        .env("CALYX_REMOTE_PORT", "0")
        .env("LOCALAPPDATA", package.join("data"))
        .env_remove("CALYX_ASSETS")
        .env_remove("CALYX_ENGINE_ASSETS")
        .env_remove("CALYX_LOG")
        .env_remove("RUST_LOG")
        .output()
        .unwrap()
        .status;

    assert!(!status.success());
    if cfg!(windows) {
        wait_for_copy(&package.join("data/game/crashes"));
    }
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
    // The process that kept the copy runs from there, and ends in a moment.
    let is_removed = || fs::remove_dir_all(&package).is_ok();
    assert!(eventually(is_removed), "{} is in use", package.display());
    log
}

/// Waits for the process that copies the log of a crash to `folder`.
fn wait_for_copy(folder: &Path) {
    let is_complete = || {
        let copy = fs::read_dir(folder).ok()?.next()?.ok()?;
        let text = fs::read_to_string(copy.path()).ok()?;
        text.contains("This log is also at").then_some(())
    };
    let is_kept = eventually(|| is_complete().is_some());
    assert!(is_kept, "no log was kept in {}", folder.display());
}

/// Whether `is_done` holds within ten seconds.
fn eventually(is_done: impl Fn() -> bool) -> bool {
    (0..200).any(|_| {
        std::thread::sleep(Duration::from_millis(50));
        is_done()
    })
}
