use super::*;
use crate::test_support::test_game_context;

#[test]
fn from_file_returns_error_for_path_without_extension() {
    let context = test_game_context().registries;
    let path = std::env::temp_dir().join(format!("prefab-{}", Uuid::new_v4()));

    let Err(err) = Prefab::from_file(&context, &path) else {
        panic!("path without extension should fail");
    };

    assert_eq!(err.asset_type, Some(Prefab::asset_name()));
    assert_eq!(err.path.as_deref(), Some(path.as_path()));
}

#[test]
fn from_file_returns_error_for_unregistered_path() {
    let context = test_game_context().registries;
    let path = std::env::temp_dir().join(format!("prefab-{}.fbx", Uuid::new_v4()));

    let Err(err) = Prefab::from_file(&context, &path) else {
        panic!("path without asset metadata should fail");
    };

    assert_eq!(err.asset_type, Some(Prefab::asset_name()));
    assert_eq!(err.path.as_deref(), Some(path.as_path()));
}
