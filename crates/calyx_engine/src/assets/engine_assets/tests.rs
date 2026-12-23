use super::*;
use uuid::Uuid;

fn temp_directory(prefix: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("{prefix}-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&path).expect("failed to create temp directory");
    path
}

#[test]
fn built_directory_holds_the_engine_shaders() {
    let directory = Path::new(BUILT_ASSETS_DIRECTORY);
    assert!(directory.join("engine/shaders/mesh/pbr.wgsl").is_file());
}

#[test]
fn built_directory_wins_over_the_working_directory() {
    let built = temp_directory("calyx-engine-assets-built");
    let working = temp_directory("calyx-engine-assets-cwd");
    assert_eq!(
        resolve_engine_assets_directory(None, None, &built, Some(&working)),
        built
    );
    std::fs::remove_dir_all(built).unwrap();
    std::fs::remove_dir_all(working).unwrap();
}

#[test]
fn override_wins_over_the_built_directory() {
    let built = temp_directory("calyx-engine-assets-built");
    let chosen = PathBuf::from("elsewhere/assets");
    assert_eq!(
        resolve_engine_assets_directory(None, Some(chosen.as_os_str()), &built, None),
        chosen
    );
    std::fs::remove_dir_all(built).unwrap();
}

#[test]
fn empty_override_is_ignored() {
    let built = temp_directory("calyx-engine-assets-built");
    assert_eq!(
        resolve_engine_assets_directory(None, Some(OsStr::new("")), &built, None),
        built
    );
    std::fs::remove_dir_all(built).unwrap();
}

#[test]
fn missing_built_directory_falls_back_to_the_working_directory() {
    let working = temp_directory("calyx-engine-assets-cwd");
    let missing = working.join("gone");
    assert_eq!(
        resolve_engine_assets_directory(None, None, &missing, Some(&working)),
        working.join("assets")
    );
    std::fs::remove_dir_all(working).unwrap();
}

#[test]
fn a_package_wins_over_everything_else() {
    let built = temp_directory("calyx-engine-assets-built");
    let package = PathBuf::from("game");
    assert_eq!(
        resolve_engine_assets_directory(
            Some(&package),
            Some(OsStr::new("elsewhere/assets")),
            &built,
            None
        ),
        package.join("engine-assets")
    );
    std::fs::remove_dir_all(built).unwrap();
}
