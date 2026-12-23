use super::*;

fn temp_directory(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("calyx-package-{test}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn manifest_round_trips_both_build_kinds() {
    let dir = temp_directory("round-trip");
    for (build, text) in [
        (BuildKind::Release, "build = \"release\"\n"),
        (BuildKind::Debug, "build = \"debug\"\n"),
    ] {
        let manifest = PackageManifest { build };
        manifest.save(&dir).unwrap();
        assert_eq!(
            fs::read_to_string(dir.join(PACKAGE_FILE_NAME)).unwrap(),
            text
        );
        assert_eq!(PackageManifest::load(&dir).unwrap(), manifest);
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_missing_or_unreadable_manifest_is_an_error_naming_the_file() {
    let dir = temp_directory("invalid");
    let missing = PackageManifest::load(&dir).unwrap_err().to_string();
    fs::write(dir.join(PACKAGE_FILE_NAME), "build = \"fast\"\n").unwrap();
    let invalid = PackageManifest::load(&dir).unwrap_err().to_string();

    assert!(missing.contains(PACKAGE_FILE_NAME), "{missing}");
    assert!(invalid.contains(PACKAGE_FILE_NAME), "{invalid}");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_executable_without_a_manifest_beside_it_is_not_packaged() {
    assert_eq!(running_package(), None);
}
