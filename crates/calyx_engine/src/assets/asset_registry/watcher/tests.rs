use super::*;

fn temp_asset_root(prefix: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("{prefix}-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&path).expect("failed to create temp asset root");
    path
}

#[test]
fn relative_asset_path_rejects_path_outside_root() {
    let root = temp_asset_root("calyx-relative-path-root");
    let other = temp_asset_root("calyx-relative-path-other");

    assert!(AssetRegistry::relative_asset_path(&root, &other.join("asset.obj")).is_err());
    assert_eq!(
        AssetRegistry::relative_asset_path(&root, &root.join("dir").join("asset.obj"))
            .expect("path inside root resolves")
            .as_str(),
        "dir/asset"
    );
    std::fs::remove_dir_all(root).expect("failed to remove temp asset root");
    std::fs::remove_dir_all(other).expect("failed to remove other temp dir");
}
