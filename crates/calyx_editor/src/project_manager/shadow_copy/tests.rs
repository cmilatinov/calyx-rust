use super::{
    copy_runtime_dependencies, is_rust_runtime_library, remove_stale_shadow_copies,
    shadow_copy_folder_name, ShadowCopyFolder, FOREIGN_SHADOW_COPY_GRACE_MS,
};
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn runtime_dependencies_are_copied_next_to_shadow_assembly() {
    let suffix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("calyx-assembly-copy-{suffix}"));
    let source_dir = root.join("source");
    let target_dir = root.join("target");
    fs::create_dir_all(&source_dir).unwrap();
    fs::create_dir_all(&target_dir).unwrap();

    let source = source_dir.join(calyx_engine::utils::lib_file_name("sandbox"));
    let dependency = source_dir.join(calyx_engine::utils::lib_file_name("calyx_engine"));
    fs::write(&source, b"sandbox").unwrap();
    fs::write(&dependency, b"calyx_engine").unwrap();

    copy_runtime_dependencies(&source, &target_dir).unwrap();

    assert!(target_dir
        .join(calyx_engine::utils::lib_file_name("calyx_engine"))
        .exists());
    assert!(!target_dir
        .join(calyx_engine::utils::lib_file_name("sandbox"))
        .exists());

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn rust_runtime_library_detection_matches_std_only() {
    #[cfg(windows)]
    assert!(is_rust_runtime_library(Path::new(
        "std-00eb2f7586512494.dll"
    )));
    #[cfg(unix)]
    assert!(is_rust_runtime_library(Path::new(
        "libstd-00eb2f7586512494.so"
    )));
    #[cfg(windows)]
    assert!(!is_rust_runtime_library(Path::new(
        "rustc_driver-1815a83be396bd1c.dll"
    )));
    #[cfg(unix)]
    assert!(!is_rust_runtime_library(Path::new(
        "librustc_driver-1815a83be396bd1c.so"
    )));
}

#[test]
fn stale_shadow_copies_are_removed_and_the_current_one_is_kept() {
    let root = std::env::temp_dir().join(format!(
        "calyx-shadow-cleanup-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let now: u128 = 10_000_000_000;
    let ancient = now - FOREIGN_SHADOW_COPY_GRACE_MS - 1;
    let folder = |project: &str, process_id: u32, timestamp: u128| {
        root.join(shadow_copy_folder_name(project, process_id, timestamp))
    };
    let own_older = folder("sandbox", 7, now - 1_000);
    let own_other_project = folder("other_game", 7, now - 500);
    let current = folder("sandbox", 7, now);
    let own_pending = folder("sandbox", 7, now + 1_000);
    let foreign_recent = folder("sandbox", 8, now - 1_000);
    let foreign_ancient = folder("sandbox", 8, ancient);
    let legacy_recent = root.join(format!("sandbox_{}", now - 1_000));
    let legacy_ancient = root.join(format!("sandbox_{ancient}"));
    let unrelated = root.join("notes");
    for dir in [
        &own_older,
        &own_other_project,
        &current,
        &own_pending,
        &foreign_recent,
        &foreign_ancient,
        &legacy_recent,
        &legacy_ancient,
        &unrelated,
    ] {
        fs::create_dir_all(dir).unwrap();
        fs::write(
            dir.join(calyx_engine::utils::lib_file_name("sandbox")),
            b"lib",
        )
        .unwrap();
    }

    remove_stale_shadow_copies(&current, 7);

    assert!(!own_older.exists());
    assert!(!own_other_project.exists());
    assert!(current
        .join(calyx_engine::utils::lib_file_name("sandbox"))
        .exists());
    assert!(own_pending.exists(), "a newer, not yet loaded copy is kept");
    assert!(
        foreign_recent.exists(),
        "another editor's recent copy may still be queued there"
    );
    assert!(legacy_recent.exists());
    assert!(!foreign_ancient.exists());
    assert!(!legacy_ancient.exists());
    assert!(
        unrelated.exists(),
        "folders that are not shadow copies are kept"
    );

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn shadow_copy_folder_name_round_trips() {
    assert_eq!(
        ShadowCopyFolder::parse(Path::new(&shadow_copy_folder_name(
            "my_game",
            42,
            1_700_000_000_000
        ))),
        Some(ShadowCopyFolder {
            process_id: Some(42),
            timestamp: 1_700_000_000_000
        })
    );
    assert_eq!(
        ShadowCopyFolder::parse(Path::new("my_game_1700000000000")),
        Some(ShadowCopyFolder {
            process_id: None,
            timestamp: 1_700_000_000_000
        })
    );
    assert_eq!(ShadowCopyFolder::parse(Path::new("my_game")), None);
    assert_eq!(ShadowCopyFolder::parse(Path::new("notes")), None);
    assert_eq!(ShadowCopyFolder::parse(Path::new("_123")), None);
}
