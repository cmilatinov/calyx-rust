//! Finding a project's player binary and building it for Windows so that it
//! needs no DLL of Rust's or of the C runtime.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use calyx_project::Project;
use serde_json::Value;
use sha1::{Digest, Sha1};

use super::failed;

/// The DLL that a player with Steam support needs beside it.
pub(super) const STEAM_DLL: &str = "steam_api64.dll";

/// The platform every package is for.
const TARGET: &str = "x86_64-pc-windows-msvc";

/// The files a build of the player binary made.
pub(super) struct BuiltPlayer {
    pub executable: PathBuf,
    /// Where the build put [`STEAM_DLL`], when the player links it.
    pub steam_dll: Option<PathBuf>,
}

/// Builds the project's player binary with the resource file `icon` in it and
/// returns the built files, or what to change in the project, or the
/// compiler's errors.
pub(super) fn build_player(project: &Project, icon: &[u8]) -> Result<BuiltPlayer, String> {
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
    // Its own target directory because its flags differ from every other
    // build's, and so that it does not wait for the editor's assembly builds.
    let target_directory = Path::new(target_directory).join("calyx-package");
    let icon = write_icon(&target_directory, icon)?;

    log::info!("Building the player binary {binary} of {}", root.display());
    let args = build_args(&binary, &target_directory, &icon, !cfg!(windows));
    let messages = run_cargo(root, &args)
        .map_err(explain_second_icon)
        .map_err(explain_missing_tools)?;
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

/// Writes the resource file `icon` under a name made from its contents. Cargo
/// does not look into files named in linker arguments, but it links again when
/// the arguments change.
fn write_icon(target_directory: &Path, icon: &[u8]) -> Result<PathBuf, String> {
    fs::create_dir_all(target_directory)
        .map_err(|error| failed("create", target_directory, error))?;
    let path = target_directory.join(format!("icon-{:x}.res", Sha1::digest(icon)));
    fs::write(&path, icon).map_err(|error| failed("write", &path, error))?;
    Ok(path)
}

/// Puts what to change in front of a linker error about two icons.
fn explain_second_icon(error: String) -> String {
    if !error.contains("duplicate resource") {
        return error;
    }
    format!(
        "The project embeds an icon in its executable, probably in its build.rs. Remove that: \
         packaging embeds the project's window icon.\n\n{error}"
    )
}

/// Puts what to install in front of an error about a tool that building for
/// Windows on another platform needs.
fn explain_missing_tools(error: String) -> String {
    let missing = ["no such command: `xwin`", "target may not be installed"];
    if !missing.iter().any(|message| error.contains(message)) {
        return error;
    }
    format!(
        "Building for Windows on this computer needs clang, lld, and:\n\n\
         cargo install cargo-xwin\n\
         rustup target add {TARGET}\n\n{error}"
    )
}

/// Arguments of the `cargo` command that builds `binary` for a package. Those
/// after the last `--` go to the binary's own compilation only, so another
/// `icon` does not rebuild its dependencies.
///
/// With `is_cross` it builds on another platform than Windows, through
/// `cargo xwin`, which brings Microsoft's libraries and joins its flags to the
/// ones here.
fn build_args(binary: &str, target_directory: &Path, icon: &Path, is_cross: bool) -> Vec<String> {
    let subcommand: &[&str] = match is_cross {
        true => &["xwin", "rustc", "--target", TARGET],
        false => &["rustc"],
    };
    // Cargo joins these to the flags in the project's `.cargo/config.toml`
    // and puts them last, where they win over its `-Cprefer-dynamic`.
    let static_linking = format!(
        "target.{TARGET}.rustflags=['-Cprefer-dynamic=no', '-Ctarget-feature=+crt-static']"
    );
    let build = [
        "--release",
        "--quiet",
        "--bin",
        binary,
        "--message-format=json-render-diagnostics",
        "--config",
        &static_linking,
        "--target-dir",
        &target_directory.display().to_string(),
        "--",
        &format!("-Clink-arg={}", icon.display()),
    ];
    let args = subcommand.iter().chain(&build);
    args.map(|arg| arg.to_string()).collect()
}

/// The JSON messages in what `cargo rustc` printed.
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
