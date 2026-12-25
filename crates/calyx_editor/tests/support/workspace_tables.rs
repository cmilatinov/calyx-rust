//! What the tests that write a project outside the workspace share.

use std::fs;
use std::path::Path;

/// The `[profile.dev.package.*]` tables of this workspace's manifest, at
/// `root`. Profiles belong to a workspace, so a project outside this one needs
/// the same tables for its builds to reuse the dependencies already built here.
pub fn dev_package_profiles(root: &Path) -> String {
    tables(root, "[profile.dev.package.")
}

/// The `[patch.crates-io]` table of this workspace's manifest, at `root`. It
/// belongs to a workspace too.
pub fn patches(root: &Path) -> String {
    tables(root, "[patch.crates-io]")
}

/// The tables whose header starts with `header`, without comments.
fn tables(root: &Path, header: &str) -> String {
    let manifest = fs::read_to_string(root.join("Cargo.toml")).expect("reads the manifest");
    let mut in_table = false;
    let mut tables = String::new();
    for line in manifest.lines().filter(|line| !line.starts_with('#')) {
        if line.starts_with('[') {
            in_table = line.starts_with(header);
        }
        if in_table {
            tables.push_str(line);
            tables.push('\n');
        }
    }
    tables
}
