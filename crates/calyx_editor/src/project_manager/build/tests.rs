use super::{
    assembly_artifact_path, assembly_build_target_dir_from_exe, assembly_target_dir,
    cargo_build_args, mark_built_for, predates, AssemblyBuildOutcome, AssemblyBuildQueue,
    AssemblyLoad,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[test]
fn an_assembly_built_before_the_editor_predates_it() {
    let dir = std::env::temp_dir().join(format!("calyx_assembly_predates_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let (assembly, editor) = (dir.join("project.dll"), dir.join("editor.exe"));
    let now = SystemTime::now();
    let touch = |path: &Path, time: SystemTime| {
        fs::write(path, b"").unwrap();
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(time)
            .unwrap();
    };

    touch(&assembly, now - Duration::from_secs(60));
    touch(&editor, now);
    assert!(predates(&assembly, &editor));

    touch(&assembly, now + Duration::from_secs(60));
    assert!(!predates(&assembly, &editor));
    assert!(!predates(&dir.join("missing.dll"), &editor));

    // A build that found the older assembly fresh marks it as built for
    // this editor, so the next startup loads it.
    touch(&assembly, now - Duration::from_secs(60));
    mark_built_for(&assembly, &editor);
    assert!(!predates(&assembly, &editor));
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn dev_profile_uses_default_cargo_build() {
    assert_eq!(
        cargo_build_args("dev", Path::new("target")),
        [
            "build",
            "--lib",
            "--target-dir",
            "target",
            "--config",
            "profile.dev.build-override.debug=true"
        ]
    );
    assert_eq!(assembly_target_dir("dev"), "debug");
}

#[test]
fn custom_profile_is_forwarded_to_cargo_and_target_dir() {
    assert_eq!(
        cargo_build_args("release-with-debug", Path::new("target")),
        [
            "build",
            "--lib",
            "--target-dir",
            "target",
            "--profile",
            "release-with-debug"
        ]
    );
    assert_eq!(
        assembly_target_dir("release-with-debug"),
        "release-with-debug"
    );
}

#[test]
fn assembly_paths_use_isolated_target_dir() {
    let target = PathBuf::from("custom-output");
    for executable in [
        "custom-output/debug/editor",
        "custom-output/debug/deps/editor-hash",
        "custom-output/debug/build/editor/hash/out/editor-hash",
        "custom-output/release-with-debug/editor",
        "custom-output/release-with-debug/build/editor/hash/out/editor-hash",
    ] {
        assert_eq!(
            assembly_build_target_dir_from_exe(Path::new(executable)),
            target,
            "incorrect target directory for {executable}"
        );
    }
    assert_eq!(
        assembly_artifact_path(&target, "dev", "sandbox"),
        target
            .join("debug")
            .join(calyx_engine::utils::lib_file_name("sandbox"))
    );
}

#[test]
fn a_hyphenated_project_assembly_has_an_underscored_file_name() {
    let project =
        calyx_project::Project::from_manifest("lobster-tank", "name = \"lobster-tank\"\n").unwrap();
    let target = PathBuf::from("custom-output");

    let path = assembly_artifact_path(&target, "dev", &project.assembly_lib_name());

    #[cfg(windows)]
    let expected = "lobster_tank.dll";
    #[cfg(unix)]
    let expected = "liblobster_tank.so";
    assert_eq!(path, target.join("debug").join(expected));
}

#[test]
fn completed_build_is_loaded_once_on_the_polling_thread() {
    let mut queue = AssemblyBuildQueue::new();
    assert_eq!(queue.next_load(false), None);

    let built = Path::new("built.dll").to_path_buf();
    let reporter = queue.reporter();
    std::thread::spawn(move || reporter.send(AssemblyBuildOutcome::Built(built)).unwrap())
        .join()
        .unwrap();

    assert_eq!(
        queue.next_load(true),
        Some(AssemblyLoad::Snapshot(Path::new("built.dll").to_path_buf()))
    );
    assert_eq!(queue.next_load(true), None);
}

#[test]
fn each_completed_build_is_loaded_once_in_order() {
    let mut queue = AssemblyBuildQueue::new();
    let reporter = queue.reporter();
    reporter
        .send(AssemblyBuildOutcome::Built(
            Path::new("first.dll").to_path_buf(),
        ))
        .unwrap();
    reporter
        .send(AssemblyBuildOutcome::Built(
            Path::new("second.dll").to_path_buf(),
        ))
        .unwrap();

    assert_eq!(
        queue.next_load(true),
        Some(AssemblyLoad::Snapshot(Path::new("first.dll").to_path_buf()))
    );
    assert_eq!(
        queue.next_load(true),
        Some(AssemblyLoad::Snapshot(
            Path::new("second.dll").to_path_buf()
        ))
    );
    assert_eq!(queue.next_load(true), None);
}

#[test]
fn failed_build_keeps_the_loaded_assembly() {
    let root = std::env::temp_dir().join(format!(
        "calyx-assembly-failed-build-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&root).unwrap();
    let existing = root.join(calyx_engine::utils::lib_file_name("sandbox"));
    fs::write(&existing, b"sandbox").unwrap();
    let mut queue = AssemblyBuildQueue::new();

    queue
        .reporter()
        .send(AssemblyBuildOutcome::Failed(existing.clone()))
        .unwrap();
    assert_eq!(queue.next_load(true), None);

    queue
        .reporter()
        .send(AssemblyBuildOutcome::Failed(existing.clone()))
        .unwrap();
    assert_eq!(
        queue.next_load(false),
        Some(AssemblyLoad::Source(existing.clone()))
    );

    queue
        .reporter()
        .send(AssemblyBuildOutcome::Failed(root.join("missing.dll")))
        .unwrap();
    assert_eq!(queue.next_load(false), None);

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn failed_build_never_falls_back_to_an_assembly_older_than_the_editor() {
    let root = std::env::temp_dir().join(format!(
        "calyx-assembly-failed-stale-build-{}",
        std::process::id()
    ));
    fs::create_dir_all(&root).unwrap();
    let stale = root.join(calyx_engine::utils::lib_file_name("sandbox"));
    fs::write(&stale, b"sandbox").unwrap();
    // Older than the running test binary, which stands in for the editor.
    fs::File::options()
        .write(true)
        .open(&stale)
        .unwrap()
        .set_modified(UNIX_EPOCH + Duration::from_secs(1))
        .unwrap();
    let mut queue = AssemblyBuildQueue::new();

    queue
        .reporter()
        .send(AssemblyBuildOutcome::Failed(stale))
        .unwrap();
    assert_eq!(queue.next_load(false), None);

    fs::remove_dir_all(root).unwrap();
}
