use std::path::{Path, PathBuf};
use std::process::{Child, Command as ProcessCommand, Stdio};
use std::time::{Duration, Instant};

use calyx_remote_protocol::{Command, DiscoveryInfo, RemoteHost};

use crate::client::{discover, Client, CtlError};

/// How `launch` builds and starts a host.
#[derive(Clone, Copy)]
pub struct LaunchOptions {
    /// Port the host binds; `0` picks a free one.
    pub port: u16,
    /// Build and run the release profile.
    pub release: bool,
    /// Run the binary as last built.
    pub skip_build: bool,
    /// Run the player without a window.
    pub headless: bool,
}

/// Builds `host` for the project (unless skipped), spawns it detached with
/// remote control enabled, and waits until the server answers a ping.
pub fn launch(
    host: RemoteHost,
    project: &Path,
    options: LaunchOptions,
    timeout: Duration,
) -> Result<DiscoveryInfo, CtlError> {
    if options.headless && host != RemoteHost::Player {
        return Err(CtlError::Transport(
            "only the player runs without a window; add --player to --headless".to_string(),
        ));
    }
    let repo_root = std::env::current_dir()
        .map_err(|error| CtlError::Transport(format!("cannot read current dir: {error}")))?;

    let binary = match host {
        RemoteHost::Player => {
            let metadata = project_metadata(project)?;
            player_from_metadata(&metadata, project).map_err(CtlError::Transport)?
        }
        RemoteHost::Editor => match select_editor(project, &repo_root)? {
            EditorBinary::Project(editor) => editor,
            EditorBinary::Workspace => {
                let child = spawn_workspace_editor(project, &repo_root, options)?;
                return wait_until_ready(host, child, project, timeout);
            }
        },
    };
    let child = spawn_project_binary(host, &binary, project, &repo_root, options)?;
    wait_until_ready(host, child, project, timeout)
}

/// Which editor `launch` builds and runs for a project.
#[derive(Debug, PartialEq)]
pub(crate) enum EditorBinary {
    /// `calyx_editor` from this workspace, for a project inside it or one
    /// without a Cargo manifest.
    Workspace,
    /// The project's own editor binary, for a project with its own workspace.
    Project(ProjectBinary),
}

/// A project's editor or player binary, which is built in the project's
/// workspace.
#[derive(Debug, PartialEq)]
pub(crate) struct ProjectBinary {
    /// The project's workspace root, where the binary is built.
    pub workspace_root: PathBuf,
    /// The project's Cargo target directory.
    pub target_directory: PathBuf,
    /// The member package that holds the binary.
    pub package: String,
    /// The binary's target name.
    pub binary: String,
}

impl ProjectBinary {
    /// Where Cargo puts the executable for `profile_dir` (`debug` or
    /// `release`).
    fn executable(&self, profile_dir: &str) -> PathBuf {
        self.target_directory.join(profile_dir).join(format!(
            "{}{}",
            self.binary,
            std::env::consts::EXE_SUFFIX
        ))
    }
}

/// Picks the editor to run for `project`: the project's own editor binary
/// when the project's Cargo workspace is not this one, so that the editor and
/// the project assembly link one engine build. Cargo hashes a path package
/// relative to the workspace root when the package is inside it and by full
/// path when it is outside, so an engine built in this workspace never
/// matches the engine a project with its own workspace builds.
fn select_editor(project: &Path, repo_root: &Path) -> Result<EditorBinary, CtlError> {
    if !project.join("Cargo.toml").is_file() {
        return Ok(EditorBinary::Workspace);
    }
    let metadata = project_metadata(project)?;
    editor_from_metadata(&metadata, repo_root).map_err(CtlError::Transport)
}

/// The `cargo metadata --no-deps` output of the project's workspace.
fn project_metadata(project: &Path) -> Result<serde_json::Value, CtlError> {
    let output = ProcessCommand::new("cargo")
        .current_dir(project)
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .stderr(Stdio::inherit())
        .output()
        .map_err(|error| CtlError::Transport(format!("cargo metadata failed to start: {error}")))?;
    if !output.status.success() {
        return Err(CtlError::Transport(format!(
            "cargo metadata failed in {} with {}",
            project.display(),
            output.status
        )));
    }
    serde_json::from_slice(&output.stdout).map_err(|error| {
        CtlError::Transport(format!("cargo metadata printed invalid JSON: {error}"))
    })
}

/// Picks the editor from the `cargo metadata --no-deps` output of a
/// project's workspace; see [`select_editor`].
pub(crate) fn editor_from_metadata(
    metadata: &serde_json::Value,
    repo_root: &Path,
) -> Result<EditorBinary, String> {
    let workspace_root = metadata_path(metadata, "workspace_root")?;
    if same_path(&workspace_root, repo_root) {
        return Ok(EditorBinary::Workspace);
    }
    let target_directory = metadata_path(metadata, "target_directory")?;

    let mut editors = Vec::new();
    for package in metadata["packages"].as_array().into_iter().flatten() {
        let depends_on_editor = package["dependencies"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|dependency| dependency["name"] == "calyx_editor" && dependency["kind"].is_null());
        if !depends_on_editor {
            continue;
        }
        let binaries = binary_targets(package);
        let package_name = package["name"].as_str().unwrap_or_default();
        match binaries.as_slice() {
            [binary] => editors.push(ProjectBinary {
                workspace_root: workspace_root.clone(),
                target_directory: target_directory.clone(),
                package: package_name.to_string(),
                binary: binary.to_string(),
            }),
            [] => {}
            _ => {
                return Err(format!(
                    "package {package_name} depends on calyx_editor and has several \
                     binaries ({}); its editor package needs exactly one",
                    binaries.join(", ")
                ))
            }
        }
    }
    match editors.len() {
        1 => Ok(EditorBinary::Project(editors.remove(0))),
        0 => Err(format!(
            "the project's workspace at {} has no editor package. A project outside the \
             calyx-rust workspace runs the editor from its own workspace: add a member \
             package that depends on calyx_editor and has one binary whose main is \
             `calyx_editor::run_from_args()` (see docs/design/project/project-assembly.md)",
            workspace_root.display()
        )),
        _ => Err(format!(
            "the project's workspace has several editor packages ({}); keep one",
            editors
                .iter()
                .map(|editor| editor.package.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// Finds the project's player in the `cargo metadata --no-deps` output of its
/// workspace: the one binary of the project's own package, which is also what
/// the editor packages.
pub(crate) fn player_from_metadata(
    metadata: &serde_json::Value,
    project: &Path,
) -> Result<ProjectBinary, String> {
    let manifest = project.join("Cargo.toml");
    let package = metadata["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|package| {
            let path = package["manifest_path"].as_str();
            path.is_some_and(|path| same_path(Path::new(path), &manifest))
        })
        .ok_or_else(|| format!("{} has no package", manifest.display()))?;
    let binaries = binary_targets(package);
    let [binary] = binaries.as_slice() else {
        let found = match binaries.as_slice() {
            [] => "no binary".to_string(),
            _ => format!("several binaries ({})", binaries.join(", ")),
        };
        return Err(format!(
            "{} has {found}; the player must be its only one (see \"Adding a player to a \
             project\" in docs/design/project/standalone-player.md)",
            manifest.display()
        ));
    };
    Ok(ProjectBinary {
        workspace_root: metadata_path(metadata, "workspace_root")?,
        target_directory: metadata_path(metadata, "target_directory")?,
        package: package["name"].as_str().unwrap_or_default().to_string(),
        binary: binary.to_string(),
    })
}

/// The path that `cargo metadata` gives for `key`.
fn metadata_path(metadata: &serde_json::Value, key: &str) -> Result<PathBuf, String> {
    metadata[key]
        .as_str()
        .map(PathBuf::from)
        .ok_or_else(|| format!("cargo metadata has no {key}"))
}

/// The names of the binary targets of a package in `cargo metadata` output.
fn binary_targets(package: &serde_json::Value) -> Vec<&str> {
    package["targets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|target| {
            target["kind"]
                .as_array()
                .is_some_and(|kinds| kinds.iter().any(|kind| kind == "bin"))
        })
        .filter_map(|target| target["name"].as_str())
        .collect()
}

/// Whether `a` and `b` name the same file or directory, comparing canonical
/// paths when both exist.
fn same_path(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Builds (unless skipped) and spawns this workspace's editor through
/// `cargo run -p calyx_editor`.
fn spawn_workspace_editor(
    project: &Path,
    repo_root: &Path,
    options: LaunchOptions,
) -> Result<Child, CtlError> {
    let LaunchOptions {
        release,
        skip_build,
        ..
    } = options;
    if !skip_build {
        let mut build = ProcessCommand::new("cargo");
        build.args(["build", "-p", "calyx_editor"]);
        if release {
            build.arg("--release");
        }
        eprintln!("Building editor (cargo build -p calyx_editor)...");
        let status = build.status().map_err(|error| {
            CtlError::Transport(format!("cargo build failed to start: {error}"))
        })?;
        if !status.success() {
            return Err(CtlError::Transport(format!(
                "cargo build -p calyx_editor failed with {status}"
            )));
        }
    }

    prepare_spawn(RemoteHost::Editor, project);
    let mut run = ProcessCommand::new("cargo");
    run.args(["run", "-p", "calyx_editor"]);
    if release {
        run.arg("--release");
    }
    run.arg("--").arg(project);
    run.current_dir(repo_root);
    let child = spawn_detached(run, options)?;
    eprintln!(
        "Spawned editor (cargo pid {}), waiting for remote server...",
        child.id()
    );
    Ok(child)
}

/// Builds (unless skipped) and spawns a project's own `host` binary.
///
/// Cargo builds it in the project's workspace, as the editor builds the
/// project assembly there, so that an editor and its assembly link one engine
/// build. The binary finds the engine's assets wherever it runs, but it runs in
/// `repo_root`, as the workspace editor does, so that its logs and relative
/// scene paths do not depend on the project. It is therefore started directly
/// rather than through `cargo run`, which would run it in the project.
fn spawn_project_binary(
    host: RemoteHost,
    binary: &ProjectBinary,
    project: &Path,
    repo_root: &Path,
    options: LaunchOptions,
) -> Result<Child, CtlError> {
    let LaunchOptions {
        release,
        skip_build,
        ..
    } = options;
    if !skip_build {
        let mut build = ProcessCommand::new("cargo");
        build
            .current_dir(&binary.workspace_root)
            .args(project_build_args(binary, release));
        eprintln!(
            "Building the project's {host} (cargo build -p {}) in {}...",
            binary.package,
            binary.workspace_root.display()
        );
        let status = build.status().map_err(|error| {
            CtlError::Transport(format!("cargo build failed to start: {error}"))
        })?;
        if !status.success() {
            return Err(CtlError::Transport(format!(
                "cargo build -p {} failed with {status}",
                binary.package
            )));
        }
    }
    let profile_dir = if release { "release" } else { "debug" };
    let executable = binary.executable(profile_dir);
    if !executable.is_file() {
        return Err(CtlError::Transport(format!(
            "the project's {host} was not built at {}",
            executable.display()
        )));
    }

    prepare_spawn(host, project);
    let mut run = ProcessCommand::new(&executable);
    run.arg(project).current_dir(repo_root);
    // `cargo run` would put the toolchain's `std` and the build's dynamic
    // libraries on the library search path; the binary links them
    // dynamically.
    let mut library_dirs = vec![
        executable
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default(),
        binary.target_directory.join(profile_dir).join("deps"),
    ];
    library_dirs.extend(steam_library_dirs(
        &binary.target_directory.join(profile_dir),
    ));
    library_dirs.extend(toolchain_library_dir(&binary.workspace_root));
    let variable = dynamic_library_path_variable();
    if let Some(paths) = std::env::var_os(variable) {
        library_dirs.extend(std::env::split_paths(&paths));
    }
    if let Ok(paths) = std::env::join_paths(library_dirs) {
        run.env(variable, paths);
    }
    let child = spawn_detached(run, options)?;
    eprintln!(
        "Spawned the project's {host} {} (pid {}), waiting for remote server...",
        executable.display(),
        child.id()
    );
    Ok(child)
}

/// Arguments of the `cargo` command that builds a project's editor or player
/// binary.
///
/// In the dev profile they force full debug info on build scripts and proc
/// macros, as the editor's assembly build does
/// (`calyx_editor::project_manager::cargo_build_args`), so the editor and the
/// assembly compile engine's proc macros alike, and the player reuses that build.
pub(crate) fn project_build_args(binary: &ProjectBinary, release: bool) -> Vec<String> {
    let mut args: Vec<String> = ["build", "-p", &binary.package, "--bin", &binary.binary]
        .into_iter()
        .map(String::from)
        .collect();
    if release {
        args.push("--release".to_string());
    } else {
        args.push("--config".to_string());
        args.push("profile.dev.build-override.debug=true".to_string());
    }
    args
}

/// Where the builds in `profile_directory` put Steam's library, which the
/// project assembly of a game with Steam support links. The build script of
/// `steamworks-sys` copies it into its output folder.
fn steam_library_dirs(profile_directory: &Path) -> Vec<PathBuf> {
    let Ok(builds) = std::fs::read_dir(profile_directory.join("build")) else {
        return Vec::new();
    };
    builds
        .flatten()
        .filter(|build| {
            let name = build.file_name();
            name.to_string_lossy().starts_with("steamworks-sys-")
        })
        .map(|build| build.path().join("out"))
        .filter(|out| out.is_dir())
        .collect()
}

/// The toolchain's target library directory, where `std`'s dynamic library
/// is, for the toolchain that builds in `dir`.
fn toolchain_library_dir(dir: &Path) -> Option<PathBuf> {
    let output = ProcessCommand::new("rustc")
        .current_dir(dir)
        .args(["--print", "target-libdir"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let dir = String::from_utf8(output.stdout).ok()?;
    Some(PathBuf::from(dir.trim()))
}

/// The environment variable the platform searches for dynamic libraries.
fn dynamic_library_path_variable() -> &'static str {
    if cfg!(windows) {
        "PATH"
    } else if cfg!(target_os = "macos") {
        "DYLD_FALLBACK_LIBRARY_PATH"
    } else {
        "LD_LIBRARY_PATH"
    }
}

/// Clears what a previous `host` left behind and keeps a new one from
/// holding this process's standard handles.
fn prepare_spawn(host: RemoteHost, project: &Path) {
    // A stale discovery file from a dead process must not satisfy the readiness
    // poll.
    let _ = std::fs::remove_file(host.discovery_path(project));
    // The host outlives this process; it must not keep our caller's pipes
    // open, or a caller reading our output to its end would never finish.
    stop_std_handle_inheritance();
}

/// Spawns `run` with the environment of `options` and no standard streams.
fn spawn_detached(mut run: ProcessCommand, options: LaunchOptions) -> Result<Child, CtlError> {
    set_environment(&mut run, options);
    run.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    run.spawn().map_err(|error| {
        CtlError::Transport(format!("failed to spawn {:?}: {error}", run.get_program()))
    })
}

/// Turns on remote control in `run`, and headless as `options` ask, whatever
/// this process's own environment says.
pub(crate) fn set_environment(run: &mut ProcessCommand, options: LaunchOptions) {
    run.env("CALYX_REMOTE_PORT", options.port.to_string());
    if options.headless {
        run.env("CALYX_HEADLESS", "1");
    } else {
        run.env_remove("CALYX_HEADLESS");
    }
}

/// Waits until `host`, running as `child`, answers a ping, killing it on
/// timeout.
fn wait_until_ready(
    host: RemoteHost,
    mut child: Child,
    project: &Path,
    timeout: Duration,
) -> Result<DiscoveryInfo, CtlError> {
    let deadline = Instant::now() + timeout;
    loop {
        if Instant::now() > deadline {
            // It is useless to us now and would otherwise linger holding the
            // cargo target-dir lock.
            kill_process_tree(&mut child);
            return Err(CtlError::Timeout(format!(
                "the {host} did not become ready within {timeout:?}; check logs/ for errors"
            )));
        }
        std::thread::sleep(Duration::from_millis(250));

        // A bad project path (or a link failure) exits before the server is
        // reachable; without this the loop would wait out the full timeout
        // with the child's stderr already discarded.
        match child.try_wait() {
            Ok(Some(status)) => {
                return Err(CtlError::Transport(format!(
                    "the {host} exited with {status} before becoming ready; check logs/ for errors"
                )));
            }
            Ok(None) => {}
            Err(error) => {
                return Err(CtlError::Transport(format!(
                    "cannot poll the {host} process: {error}"
                )));
            }
        }

        let Ok(info) = discover(host, project) else {
            continue;
        };
        let Ok(mut client) = Client::connect(info.port, Duration::from_secs(1)) else {
            continue;
        };
        if client.call(Command::Ping, Duration::from_secs(2)).is_ok() {
            return Ok(info);
        }
    }
}

/// Stops this process's stdin, stdout and stderr from being inherited by
/// processes it spawns from now on. Windows hands every inheritable handle to
/// a child, whatever its own stdio is set to, and the editor `launch` spawns
/// runs on after we exit: holding our stdout, it would keep a pipe our caller
/// reads from open, and the caller would wait for its end as long as the
/// editor runs. A child given `Stdio::inherit` still gets its own copy.
fn stop_std_handle_inheritance() {
    #[cfg(windows)]
    for handle in win32::std_handles() {
        // SAFETY: `handle` is one of this process's standard handles.
        unsafe { win32::SetHandleInformation(handle, win32::HANDLE_FLAG_INHERIT, 0) };
    }
}

#[cfg(windows)]
mod win32 {
    pub type Handle = *mut core::ffi::c_void;

    pub const HANDLE_FLAG_INHERIT: u32 = 0x1;
    const STD_INPUT_HANDLE: u32 = -10i32 as u32;
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(std_handle: u32) -> Handle;
        pub fn SetHandleInformation(handle: Handle, mask: u32, flags: u32) -> i32;
        #[cfg(test)]
        pub fn GetHandleInformation(handle: Handle, flags: *mut u32) -> i32;
    }

    /// This process's standard handles that are set.
    pub fn std_handles() -> impl Iterator<Item = Handle> {
        [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE]
            .into_iter()
            // SAFETY: `GetStdHandle` only reads the process's handle table.
            .map(|which| unsafe { GetStdHandle(which) })
            .filter(|&handle| !handle.is_null() && handle as isize != -1)
    }
}

/// Kills `cargo run` together with the editor it spawned. Killing only the
/// cargo process would leave the editor running on Windows, which does not
/// take children down with their parent.
fn kill_process_tree(child: &mut Child) {
    #[cfg(windows)]
    {
        let _ = ProcessCommand::new("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests;
