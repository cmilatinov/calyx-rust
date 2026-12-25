use super::*;

#[cfg(windows)]
#[test]
fn launch_stops_its_standard_handles_from_being_inherited() {
    // Make them inheritable first, as a pipe from the caller may be.
    for handle in win32::std_handles() {
        // SAFETY: `handle` is one of this process's standard handles.
        unsafe {
            win32::SetHandleInformation(
                handle,
                win32::HANDLE_FLAG_INHERIT,
                win32::HANDLE_FLAG_INHERIT,
            )
        };
    }
    stop_std_handle_inheritance();
    let mut checked = 0;
    for handle in win32::std_handles() {
        let mut flags = 0;
        // SAFETY: `handle` is valid and `flags` is a live u32.
        if unsafe { win32::GetHandleInformation(handle, &mut flags) } != 0 {
            assert_eq!(flags & win32::HANDLE_FLAG_INHERIT, 0);
            checked += 1;
        }
    }
    assert!(checked > 0, "the test process has standard handles");
}

/// `cargo metadata --no-deps` output of a workspace rooted at `root` whose
/// members are `packages`.
fn metadata(root: &Path, packages: serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "workspace_root": root,
        "target_directory": root.join("target"),
        "packages": packages,
    })
}

fn project_package() -> serde_json::Value {
    serde_json::json!({
        "name": "catan",
        "dependencies": [{ "name": "calyx_engine", "kind": null }],
        "targets": [
            { "name": "catan", "kind": ["cdylib", "rlib"] },
            { "name": "catan-game", "kind": ["bin"] },
        ],
    })
}

fn editor_package(binaries: &[&str]) -> serde_json::Value {
    let targets: Vec<_> = binaries
        .iter()
        .map(|name| serde_json::json!({ "name": name, "kind": ["bin"] }))
        .collect();
    serde_json::json!({
        "name": "catan-editor",
        "dependencies": [{ "name": "calyx_editor", "kind": null }],
        "targets": targets,
    })
}

fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("calyx_ctl_launch_{name}_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("creates the scratch directory");
    dir
}

#[test]
fn a_project_in_this_workspace_runs_the_workspace_editor() {
    let root = scratch_dir("inside");
    let selected = editor_from_metadata(&metadata(&root, serde_json::json!([])), &root);
    assert_eq!(selected, Ok(EditorBinary::Workspace));
}

#[test]
fn a_project_with_its_own_workspace_runs_its_editor_package() {
    let repo = scratch_dir("repo");
    let project = scratch_dir("project");
    let selected = editor_from_metadata(
        &metadata(
            &project,
            serde_json::json!([project_package(), editor_package(&["catan-editor"])]),
        ),
        &repo,
    );
    assert_eq!(
        selected,
        Ok(EditorBinary::Project(ProjectBinary {
            workspace_root: project.clone(),
            target_directory: project.join("target"),
            package: "catan-editor".to_string(),
            binary: "catan-editor".to_string(),
        }))
    );
}

#[test]
fn a_project_with_its_own_workspace_and_no_editor_package_is_refused() {
    let repo = scratch_dir("repo_no_editor");
    let project = scratch_dir("project_no_editor");
    let error = editor_from_metadata(
        &metadata(&project, serde_json::json!([project_package()])),
        &repo,
    )
    .expect_err("there is no editor to run");
    assert!(error.contains("calyx_editor::run_from_args()"), "{error}");
}

#[test]
fn an_editor_package_with_several_binaries_is_refused() {
    let repo = scratch_dir("repo_two_bins");
    let project = scratch_dir("project_two_bins");
    let error = editor_from_metadata(
        &metadata(&project, serde_json::json!([editor_package(&["a", "b"])])),
        &repo,
    )
    .expect_err("the binary to run is ambiguous");
    assert!(error.contains("a, b"), "{error}");
}

#[test]
fn a_dev_dependency_on_the_editor_does_not_make_an_editor_package() {
    let repo = scratch_dir("repo_dev_dep");
    let project = scratch_dir("project_dev_dep");
    let mut package = project_package();
    package["dependencies"] = serde_json::json!([{ "name": "calyx_editor", "kind": "dev" }]);
    let selected = editor_from_metadata(&metadata(&project, serde_json::json!([package])), &repo);
    assert!(selected.is_err(), "{selected:?}");
}

#[test]
fn the_dev_editor_build_keeps_build_script_debug_info_like_the_assembly_build() {
    let editor = ProjectBinary {
        workspace_root: PathBuf::from("project"),
        target_directory: PathBuf::from("project/target"),
        package: "catan-editor".to_string(),
        binary: "catan-editor".to_string(),
    };
    assert_eq!(
        project_build_args(&editor, false),
        [
            "build",
            "-p",
            "catan-editor",
            "--bin",
            "catan-editor",
            "--config",
            "profile.dev.build-override.debug=true",
        ]
    );
    assert_eq!(
        project_build_args(&editor, true),
        [
            "build",
            "-p",
            "catan-editor",
            "--bin",
            "catan-editor",
            "--release"
        ]
    );
}

#[test]
fn steams_library_is_searched_for_where_its_build_script_put_it() {
    let profile = std::env::temp_dir().join(format!("calyx-ctl-steam-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&profile);
    assert_eq!(steam_library_dirs(&profile), Vec::<PathBuf>::new());
    let out = profile.join("build/steamworks-sys-1/out");
    for folder in [
        out.clone(),
        // Cargo keeps the compiled build script in a folder of its own.
        profile.join("build/steamworks-sys-2"),
        profile.join("build/other-1/out"),
    ] {
        std::fs::create_dir_all(folder).unwrap();
    }

    assert_eq!(steam_library_dirs(&profile), [out]);
    std::fs::remove_dir_all(profile).unwrap();
}

/// A project directory with a manifest, and the metadata of its package with
/// the binaries `binaries` beside another package that has one too.
fn project_with_binaries(name: &str, binaries: &[&str]) -> (PathBuf, serde_json::Value) {
    let project = scratch_dir(name);
    let manifest = project.join("Cargo.toml");
    std::fs::write(&manifest, "").expect("writes the manifest");
    let mut package = editor_package(binaries);
    package["name"] = "catan".into();
    package["manifest_path"] = manifest.display().to_string().into();
    let mut other = editor_package(&["other"]);
    other["manifest_path"] = project
        .join("other/Cargo.toml")
        .display()
        .to_string()
        .into();
    let metadata = metadata(&project, serde_json::json!([other, package]));
    (project, metadata)
}

#[test]
fn the_player_is_the_only_binary_of_the_projects_own_package() {
    let (project, metadata) = project_with_binaries("player", &["catan-game"]);
    assert_eq!(
        player_from_metadata(&metadata, &project),
        Ok(ProjectBinary {
            workspace_root: project.clone(),
            target_directory: project.join("target"),
            package: "catan".to_string(),
            binary: "catan-game".to_string(),
        })
    );
}

#[test]
fn a_project_without_exactly_one_binary_has_no_player_to_launch() {
    let (project, metadata) = project_with_binaries("player_none", &[]);
    let error = player_from_metadata(&metadata, &project).unwrap_err();
    assert!(error.contains("no binary"), "{error}");

    let (project, metadata) = project_with_binaries("player_two", &["a", "b"]);
    let error = player_from_metadata(&metadata, &project).unwrap_err();
    assert!(error.contains("several binaries (a, b)"), "{error}");
}
