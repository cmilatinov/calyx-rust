use super::*;

#[test]
fn an_asset_with_another_license_in_any_file_is_left_out() {
    let folder = std::env::temp_dir().join(format!("calyx_gen license {}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (cloth, shape) = (folder.join("a.mhclo"), folder.join("a.obj"));
    std::fs::write(&cloth, "# license CC0\nname boots").unwrap();
    std::fs::write(&shape, "# license CC-0\nv 0 0 0").unwrap();
    assert!(is_free(&folder));
    for license in ["AGPL3", "CC_by", "CC BY 4.0", "CC-BY"] {
        std::fs::write(&shape, format!("# license {license}\nv 0 0 0")).unwrap();
        assert!(!is_free(&folder), "{license}");
    }
    std::fs::remove_dir_all(&folder).unwrap();
}
