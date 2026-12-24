//! What the tests that write a project outside the workspace share.

use std::fs;
use std::path::Path;

/// The `[profile.dev.package.*]` tables of this workspace's manifest, at
/// `root`. Profiles belong to a workspace, so a project outside this one needs
/// the same tables for its builds to reuse the dependencies already built here.
pub fn dev_package_profiles(root: &Path) -> String {
    let manifest = fs::read_to_string(root.join("Cargo.toml")).expect("reads the manifest");
    let mut in_profile = false;
    let mut profiles = String::new();
    for line in manifest.lines() {
        if line.starts_with('[') {
            in_profile = line.starts_with("[profile.dev.package.");
        }
        if in_profile {
            profiles.push_str(line);
            profiles.push('\n');
        }
    }
    profiles
}
