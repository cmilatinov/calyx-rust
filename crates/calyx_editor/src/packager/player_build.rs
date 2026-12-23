//! Finding a project's player binary and building it so that it needs no DLL
//! of Rust's or of the C runtime.

use std::path::{Path, PathBuf};
use std::process::Command;

use calyx_project::Project;
use serde_json::Value;

/// The DLL that a player with Steam support needs beside it.
pub(super) const STEAM_DLL: &str = "steam_api64.dll";

/// The files a build of the player binary made.
pub(super) struct BuiltPlayer {
    pub executable: PathBuf,
    /// Where the build put [`STEAM_DLL`], when the player links it.
    pub steam_dll: Option<PathBuf>,
}

/// Builds the project's player binary and returns the built files, or what
/// to change in the project, or the compiler's errors.
pub(super) fn build_player(project: &Project) -> Result<BuiltPlayer, String> {
    let root = project.root_directory();
    let metadata = run_cargo(
        root,
        &["metadata", "--format-version", "1", "--no-deps"].map(String::from),
    )?;
    let metadata: Value = serde_json::from_slice(&metadata)
        .map_err(|error| format!("cargo metadata printed invalid JSON: {error}"))?;
    let binary = player_binary(&metadata, project)?;
    let target_directory = metadata["target_directory"]
        .as_str()
        .ok_or("cargo metadata has no target_directory")?;

    log::info!("Building the player binary {binary} of {}", root.display());
    let messages = run_cargo(root, &build_args(&binary, Path::new(target_directory)))?;
    let messages = parse_messages(&messages);
    let executable = built_executable(&messages, &binary)
        .ok_or_else(|| format!("cargo built {binary} without saying where its executable is"))?;
    Ok(BuiltPlayer {
        executable,
        steam_dll: built_steam_dll(&messages),
    })
}

/// The one binary target of the project's own package, from the output of
/// `cargo metadata --no-deps`.
fn player_binary(metadata: &Value, project: &Project) -> Result<String, String> {
    let manifest = project.root_directory().join("Cargo.toml");
    let canonical = dunce::canonicalize(&manifest).ok();
    let package = metadata["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|package| {
            let path = package["manifest_path"].as_str();
            path.is_some_and(|path| dunce::canonicalize(path).ok() == canonical)
        })
        .ok_or_else(|| format!("'{}' has no package.", manifest.display()))?;
    let binaries: Vec<&str> = package["targets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|target| {
            let kinds = target["kind"].as_array();
            kinds.is_some_and(|kinds| kinds.iter().any(|kind| kind == "bin"))
        })
        .filter_map(|target| target["name"].as_str())
        .collect();
    match binaries.as_slice() {
        [binary] => Ok((*binary).to_owned()),
        [] => Err(no_player_binary(&manifest, project)),
        _ => Err(format!(
            "'{}' has several binaries: {}. Packaging needs exactly one, the player. Move the \
             others to another package.",
            manifest.display(),
            binaries.join(", ")
        )),
    }
}

fn no_player_binary(manifest: &Path, project: &Project) -> String {
    format!(
        "'{}' has no binary for the game. Add this to it:\n\n\
         [[bin]]\n\
         name = \"{}-game\"\n\
         path = \"src/game.rs\"\n\n\
         [dependencies]\n\
         eframe = {{ version = \"0.31.1\", features = [\"wgpu\", \"persistence\"] }}\n\n\
         and create src/game.rs with:\n\n{}",
        manifest.display(),
        project.assembly_lib_name().replace('_', "-"),
        // The template has the line ends of the checkout it was built from.
        project.player_source().replace("\r\n", "\n")
    )
}

/// Arguments of the `cargo` command that builds `binary` for a package.
///
/// It has its own target directory because its flags differ from every other
/// build's, and so that it does not wait for the editor's assembly builds.
fn build_args(binary: &str, target_directory: &Path) -> Vec<String> {
    // Cargo joins these to the flags in the project's `.cargo/config.toml`
    // and puts them last, where they win over its `-Cprefer-dynamic`.
    const STATIC_LINKING: &str = "target.x86_64-pc-windows-msvc.rustflags=\
                                  ['-Cprefer-dynamic=no', '-Ctarget-feature=+crt-static']";
    let target_directory = target_directory.join("calyx-package");
    [
        "build",
        "--release",
        "--quiet",
        "--bin",
        binary,
        "--message-format=json-render-diagnostics",
        "--config",
        STATIC_LINKING,
        "--target-dir",
        &target_directory.display().to_string(),
    ]
    .map(String::from)
    .to_vec()
}

/// The JSON messages in what `cargo build` printed.
fn parse_messages(output: &[u8]) -> Vec<Value> {
    String::from_utf8_lossy(output)
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

/// The path of `binary`'s executable in cargo's messages.
fn built_executable(messages: &[Value], binary: &str) -> Option<PathBuf> {
    messages
        .iter()
        .filter(|message| {
            message["reason"] == "compiler-artifact" && message["target"]["name"] == binary
        })
        .find_map(|message| message["executable"].as_str().map(PathBuf::from))
}

/// The path of [`STEAM_DLL`] in the output folder of the build script that
/// links it, from cargo's messages. The build script of `steamworks-sys`
/// copies the DLL there.
fn built_steam_dll(messages: &[Value]) -> Option<PathBuf> {
    messages
        .iter()
        .filter(|message| message["reason"] == "build-script-executed")
        .filter(|message| {
            let libraries = message["linked_libs"].as_array();
            libraries
                .is_some_and(|libraries| libraries.iter().any(|lib| lib == "dylib=steam_api64"))
        })
        .find_map(|message| Some(Path::new(message["out_dir"].as_str()?).join(STEAM_DLL)))
}

/// Runs cargo in `root` and returns what it printed, or its error output.
fn run_cargo(root: &Path, args: &[String]) -> Result<Vec<u8>, String> {
    let output = Command::new("cargo")
        .current_dir(root)
        .args(args)
        // Either would replace the flags from the configuration, the ones
        // for static linking included.
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .output()
        .map_err(|error| format!("Failed to start cargo: {error}"))?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    let errors = String::from_utf8_lossy(&output.stderr);
    Err(format!("cargo {} failed:\n{}", args[0], errors.trim_end()))
}

#[cfg(test)]
mod tests;
