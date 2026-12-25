//! A project outside this workspace runs the editor from a binary in its own
//! workspace. Cargo derives a path package's metadata hash from its path
//! relative to the workspace root when the package is inside that root, and
//! from its full path when it is outside, so `calyx_engine` built in this
//! workspace and `calyx_engine` built in the project's get different `-C
//! metadata` and different `TypeId`s whatever their features. This test builds
//! an editor binary in an external project's workspace, the way `calyx_ctl
//! launch` does, and the project's assembly the way the editor does, and
//! checks that both link the same engine artifact.

#[path = "support/workspace_tables.rs"]
mod workspace_tables;

use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The workspace's target directory, which holds this test binary. The
/// external builds share it, so they reuse every registry crate the workspace
/// already built and only build the path packages again.
fn target_dir() -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR"))
        .parent()
        .expect("the test scratch directory sits inside the target directory")
        .to_path_buf()
}

fn workspace_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the editor sits inside the workspace's crates folder")
}

fn forward_slashes(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}

/// Writes a project outside the workspace with its own workspace root, a
/// library depending on engine and an editor member package depending on the
/// editor, as `docs/design/project/project-assembly.md` describes. It keeps
/// this workspace's lockfile and patches so it resolves the same versions, and
/// its package profiles so it reuses the dependencies built here.
fn external_project(root: &Path) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("external_editor_project");
    fs::create_dir_all(dir.join("src")).expect("creates the project");
    fs::create_dir_all(dir.join("editor/src")).expect("creates the editor package");
    let engine = forward_slashes(&root.join("crates/calyx_engine"));
    let editor = forward_slashes(&root.join("crates/calyx_editor"));
    fs::write(
        dir.join("Cargo.toml"),
        format!(
            r#"[package]
name = "external_editor_project"
version = "0.1.0"
edition = "2021"

[workspace]
members = ["editor"]

[lib]
crate-type = ["cdylib"]

[dependencies]
calyx_engine = {{ path = "{engine}" }}

{}
{}"#,
            workspace_tables::patches(root),
            workspace_tables::dev_package_profiles(root)
        ),
    )
    .expect("writes the project manifest");
    fs::write(dir.join("src/lib.rs"), "").expect("writes the project library");
    fs::write(
        dir.join("editor/Cargo.toml"),
        format!(
            r#"[package]
name = "external_editor_project_editor"
version = "0.1.0"
edition = "2021"

[dependencies]
calyx_editor = {{ path = "{editor}" }}
"#
        ),
    )
    .expect("writes the editor manifest");
    fs::write(
        dir.join("editor/src/main.rs"),
        "fn main() -> std::process::ExitCode {\n    calyx_editor::run_from_args()\n}\n",
    )
    .expect("writes the editor binary");
    fs::copy(root.join("Cargo.lock"), dir.join("Cargo.lock")).expect("copies the lockfile");
    dir
}

/// Runs `cargo <args> --message-format=json` in `dir` and returns the file
/// names of the `calyx_engine` library artifacts it reports, which carry the
/// unit's metadata hash.
fn engine_artifacts(dir: &Path, args: &[String]) -> BTreeSet<String> {
    let output = Command::new(env!("CARGO"))
        .current_dir(dir)
        .args(args)
        .arg("--message-format=json")
        .output()
        .expect("cargo runs");
    assert!(
        output.status.success(),
        "cargo {} failed in {}: {}",
        args.join(" "),
        dir.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    let artifacts: BTreeSet<String> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|message| {
            message["reason"] == "compiler-artifact"
                && message["target"]["name"] == "calyx_engine"
                && message["profile"]["test"] == false
        })
        .flat_map(|message| {
            message["filenames"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter_map(|file| file.as_str().map(PathBuf::from))
        })
        .filter_map(|file| {
            file.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .collect();
    assert!(
        !artifacts.is_empty(),
        "cargo {} builds calyx_engine",
        args.join(" ")
    );
    artifacts
}

#[test]
fn a_project_built_editor_links_the_project_assemblys_engine() {
    let root = workspace_root();
    let project = external_project(root);
    let target = target_dir();

    // What `calyx_ctl launch` runs in the project's workspace
    // (`project_editor_build_args` in `crates/calyx_ctl/src/launch.rs`).
    let editor_build: Vec<String> = [
        "build",
        "-p",
        "external_editor_project_editor",
        "--bin",
        "external_editor_project_editor",
        "--config",
        "profile.dev.build-override.debug=true",
        "--target-dir",
    ]
    .into_iter()
    .map(String::from)
    .chain([target.display().to_string()])
    .collect();
    let editor = engine_artifacts(&project, &editor_build);

    // What that editor runs in the project to build its assembly.
    let assembly_build = calyx_editor::test_support::project_assembly_build_args("dev", &target);
    let assembly = engine_artifacts(&project, &assembly_build);

    assert_eq!(
        editor, assembly,
        "the project's editor and its assembly link different calyx_engine builds"
    );
}
