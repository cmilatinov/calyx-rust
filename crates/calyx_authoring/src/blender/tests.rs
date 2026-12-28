use super::*;

#[test]
fn tail_cuts_at_a_character_boundary() {
    let text = format!("{}{}", "é".repeat(2001), "end");
    let cut = tail(&text);
    assert!(cut.len() <= 4000);
    assert!(cut.ends_with("end"));
}

#[test]
fn the_newest_installed_blender_is_found() {
    let dir = std::env::temp_dir().join(format!("calyx_authoring_blender_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(newest_in(&dir), None);
    for version in ["Blender 4.0", "Blender 5.3", "Blender 10.1"] {
        std::fs::create_dir_all(dir.join(version)).unwrap();
        std::fs::write(dir.join(version).join("blender.exe"), "").unwrap();
    }
    // An uninstalled version can leave its folder behind.
    std::fs::create_dir_all(dir.join("Blender 11.0")).unwrap();
    let expected = dir.join("Blender 10.1").join("blender.exe");
    assert_eq!(newest_in(&dir), Some(expected));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_newest_unpacked_blender_is_found() {
    let dir = std::env::temp_dir().join(format!("calyx_authoring_unpacked_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for version in ["5.3.1", "5.3.10", "4.5.12"] {
        let folder = dir.join(format!("blender-{version}-linux-x64"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("blender"), "").unwrap();
    }
    let expected = dir.join("blender-5.3.10-linux-x64").join("blender");
    assert_eq!(newest_in(&dir), Some(expected));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(not(windows))]
#[test]
fn blender_is_found_in_the_tools_folder_that_is_named() {
    let tools = std::env::temp_dir().join(format!("calyx_authoring_tools_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tools);
    let folder = tools.join("tools/blender/blender-5.3.1-linux-x64");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("blender"), "").unwrap();
    assert_eq!(find(None, &tools), Ok(folder.join("blender")));
    std::fs::remove_dir_all(&tools).unwrap();
}

#[test]
fn a_missing_blender_is_an_error() {
    let work = std::env::temp_dir().join("calyx_authoring_missing_blender");
    let script = Script {
        file_name: "script.py",
        source: "",
        done: "done ",
    };
    let err = run(Path::new("no-such-blender"), &work, &script, "{}", 1).unwrap_err();
    assert!(err.starts_with("cannot run Blender"), "{err}");
}
