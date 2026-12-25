//! The sandbox assembly, for the tests that load it as the editor does.

use calyx_engine::plugin::PluginMain;
use libloading::Library;
use std::mem::ManuallyDrop;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

/// The target directory this test binary was built into, which is the one
/// the editor builds the assembly into.
fn target_dir() -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR"))
        .parent()
        .expect("the test scratch directory sits inside the target directory")
        .to_path_buf()
}

/// Builds the sandbox assembly with the editor's own cargo arguments and the
/// test build's engine features, once per test run, and returns the path of
/// its library.
fn sandbox_assembly() -> &'static Path {
    static ASSEMBLY: OnceLock<PathBuf> = OnceLock::new();
    // This test binary links engine with the `test-support` feature its
    // dev-dependency enables, so the assembly needs the same engine build.
    ASSEMBLY.get_or_init(|| build_assembly("sandbox", &["--features", "calyx_engine/test-support"]))
}

/// Builds the assembly of the workspace's project `name` with the editor's own
/// cargo arguments followed by `extra`, and returns the path of its library.
pub fn build_assembly(name: &str, extra: &[&str]) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the editor sits inside the workspace's crates folder");
    let target = target_dir();
    let args = calyx_editor::test_support::project_assembly_build_args("dev", &target);
    let output = Command::new(env!("CARGO"))
        .current_dir(root.join(name))
        .args(&args)
        .args(extra)
        .output()
        .expect("cargo runs");
    assert!(
        output.status.success(),
        "building the {name} assembly failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let library = target
        .join("debug")
        .join(libloading::library_filename(name));
    assert!(library.exists(), "{} was built", library.display());
    library
}

/// Loads the sandbox assembly, which stays loaded as in the editor, and returns
/// its `plugin_main`.
pub fn sandbox_plugin_main() -> PluginMain {
    load_plugin_main(sandbox_assembly())
}

/// As [`sandbox_plugin_main`], for the project assembly at `path`.
pub fn load_plugin_main(path: &Path) -> PluginMain {
    // SAFETY: the library is a project assembly, whose `plugin_main` has the
    // `PluginMain` signature.
    unsafe {
        let library = Library::new(path).expect("the assembly loads");
        *ManuallyDrop::new(library)
            .get::<PluginMain>(b"plugin_main\0")
            .expect("the assembly exports plugin_main")
    }
}
