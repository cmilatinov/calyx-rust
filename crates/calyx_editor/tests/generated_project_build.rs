//! A project from `Project::generate` builds its assembly and its player
//! binary, against this workspace's engine in place of the repository's.

#[path = "support/workspace_tables.rs"]
mod workspace_tables;

use std::fs;
use std::path::Path;
use std::process::Command;

use calyx_project::Project;

#[test]
fn a_generated_project_builds() {
    let scratch = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let target = scratch
        .parent()
        .expect("the test scratch directory sits inside the target directory");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let project = Project::generate(
        "generated-project".to_string(),
        Some(scratch.display().to_string()),
    );
    let directory = project.root_directory();

    let manifest = fs::read_to_string(directory.join("Cargo.toml")).unwrap();
    let repository = r#"git = "https://github.com/cmilatinov/calyx-rust", branch = "main""#;
    assert!(manifest.contains(repository), "{manifest}");
    let engine = root.join("crates/calyx_engine").display().to_string();
    let manifest = manifest.replace(repository, &format!("path = '{engine}'"));
    // By line, since the template has the line ends of the checkout.
    for patch in workspace_tables::patches(&root).lines() {
        assert!(
            manifest.lines().any(|line| line == patch),
            "cargo.template needs this line of the workspace's manifest: {patch}"
        );
    }
    // The same package profiles let the project reuse the dependencies built here.
    let profiles = workspace_tables::dev_package_profiles(&root);
    let manifest = format!("{manifest}\n{profiles}");
    fs::write(directory.join("Cargo.toml"), manifest).unwrap();
    fs::copy(root.join("Cargo.lock"), directory.join("Cargo.lock")).unwrap();

    // The external builds share the workspace's target directory, so they
    // reuse the registry crates it already built.
    let output = Command::new(env!("CARGO"))
        .current_dir(directory)
        .args(["build", "--target-dir"])
        .arg(target)
        .output()
        .expect("cargo runs");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
