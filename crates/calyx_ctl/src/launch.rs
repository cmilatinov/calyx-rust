use std::path::{Path, PathBuf};
use std::process::{Child, Command as ProcessCommand, Stdio};
use std::time::{Duration, Instant};

use calyx_remote_protocol::{Command, DiscoveryInfo};

use crate::client::{discover, discovery_path, Client, CtlError};

/// Builds the editor (unless skipped), spawns it detached with remote control
/// enabled, and waits until the server answers a ping.
pub fn launch(
    project: &Path,
    port: u16,
    release: bool,
    skip_build: bool,
    timeout: Duration,
) -> Result<DiscoveryInfo, CtlError> {
    let repo_root = std::env::current_dir()
        .map_err(|error| CtlError::Transport(format!("cannot read current dir: {error}")))?;

    let child = match select_editor(project, &repo_root)? {
        EditorBinary::Workspace => {
            spawn_workspace_editor(project, &repo_root, port, release, skip_build)?
        }
        EditorBinary::Project(editor) => {
            spawn_project_editor(&editor, project, &repo_root, port, release, skip_build)?
        }
    };
    wait_until_ready(child, project, timeout)
}

/// Which editor `launch` builds and runs for a project.
#[derive(Debug, PartialEq)]
pub(crate) enum EditorBinary {
    /// `calyx_editor` from this workspace, for a project inside it or one
    /// without a Cargo manifest.
    Workspace,
    /// The project's own editor binary, for a project with its own workspace.
    Project(ProjectEditor),
}

/// A project's editor binary: a member of the project's workspace that
/// depends on `calyx_editor` and has one binary target.
#[derive(Debug, PartialEq)]
pub(crate) struct ProjectEditor {
    /// The project's workspace root, where the editor is built.
    pub workspace_root: PathBuf,
    /// The project's Cargo target directory.
    pub target_directory: PathBuf,
    /// The member package that holds the editor binary.
    pub package: String,
    /// The editor binary's target name.
    pub binary: String,
}

impl ProjectEditor {
    /// Where Cargo puts the editor executable for `profile_dir` (`debug` or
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
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).map_err(|error| {
        CtlError::Transport(format!("cargo metadata printed invalid JSON: {error}"))
    })?;
    editor_from_metadata(&metadata, repo_root).map_err(CtlError::Transport)
}

/// Picks the editor from the `cargo metadata --no-deps` output of a
/// project's workspace; see [`select_editor`].
pub(crate) fn editor_from_metadata(
    metadata: &serde_json::Value,
    repo_root: &Path,
) -> Result<EditorBinary, String> {
    let path = |key: &str| {
        metadata[key]
            .as_str()
            .map(PathBuf::from)
            .ok_or_else(|| format!("cargo metadata has no {key}"))
    };
    let workspace_root = path("workspace_root")?;
    if same_path(&workspace_root, repo_root) {
        return Ok(EditorBinary::Workspace);
    }
    let target_directory = path("target_directory")?;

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
        let binaries: Vec<&str> = package["targets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|target| {
                target["kind"]
                    .as_array()
                    .is_some_and(|kinds| kinds.iter().any(|kind| kind == "bin"))
            })
            .filter_map(|target| target["name"].as_str())
            .collect();
        let package_name = package["name"].as_str().unwrap_or_default();
        match binaries.as_slice() {
            [binary] => editors.push(ProjectEditor {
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

/// Whether `a` and `b` name the same directory, comparing canonical paths
/// when both exist.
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
    port: u16,
    release: bool,
    skip_build: bool,
) -> Result<Child, CtlError> {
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

    prepare_spawn(project);
    let mut run = ProcessCommand::new("cargo");
    run.args(["run", "-p", "calyx_editor"]);
    if release {
        run.arg("--release");
    }
    run.arg("--").arg(project);
    run.current_dir(repo_root);
    let child = spawn_detached(run, port)?;
    eprintln!(
        "Spawned editor (cargo pid {}), waiting for remote server...",
        child.id()
    );
    Ok(child)
}

/// Builds (unless skipped) and spawns a project's own editor binary.
///
/// Cargo builds it in the project's workspace, as the editor builds the
/// project assembly there, so that both link one engine build. The editor
/// finds the engine's assets wherever it runs, but it runs in `repo_root`, as
/// the workspace editor does, so that its logs and relative scene paths do not
/// depend on the project. It is therefore started directly rather than
/// through `cargo run`, which would run it in the project.
fn spawn_project_editor(
    editor: &ProjectEditor,
    project: &Path,
    repo_root: &Path,
    port: u16,
    release: bool,
    skip_build: bool,
) -> Result<Child, CtlError> {
    if !skip_build {
        let mut build = ProcessCommand::new("cargo");
        build
            .current_dir(&editor.workspace_root)
            .args(project_editor_build_args(editor, release));
        eprintln!(
            "Building the project's editor (cargo build -p {}) in {}...",
            editor.package,
            editor.workspace_root.display()
        );
        let status = build.status().map_err(|error| {
            CtlError::Transport(format!("cargo build failed to start: {error}"))
        })?;
        if !status.success() {
            return Err(CtlError::Transport(format!(
                "cargo build -p {} failed with {status}",
                editor.package
            )));
        }
    }
    let profile_dir = if release { "release" } else { "debug" };
    let executable = editor.executable(profile_dir);
    if !executable.is_file() {
        return Err(CtlError::Transport(format!(
            "the project's editor was not built at {}",
            executable.display()
        )));
    }

    prepare_spawn(project);
    let mut run = ProcessCommand::new(&executable);
    run.arg(project).current_dir(repo_root);
    // `cargo run` would put the toolchain's `std` and the build's dynamic
    // libraries on the library search path; the editor links them
    // dynamically.
    let mut library_dirs = vec![
        executable
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default(),
        editor.target_directory.join(profile_dir).join("deps"),
    ];
    library_dirs.extend(steam_library_dirs(
        &editor.target_directory.join(profile_dir),
    ));
    library_dirs.extend(toolchain_library_dir(&editor.workspace_root));
    let variable = dynamic_library_path_variable();
    if let Some(paths) = std::env::var_os(variable) {
        library_dirs.extend(std::env::split_paths(&paths));
    }
    if let Ok(paths) = std::env::join_paths(library_dirs) {
        run.env(variable, paths);
    }
    let child = spawn_detached(run, port)?;
    eprintln!(
        "Spawned the project's editor {} (pid {}), waiting for remote server...",
        executable.display(),
        child.id()
    );
    Ok(child)
}

/// Arguments of the `cargo` command that builds a project's editor binary.
///
/// In the dev profile they force full debug info on build scripts and proc
/// macros, as the editor's assembly build does
/// (`calyx_editor::project_manager::cargo_build_args`), so the editor and the
/// assembly compile engine's proc macros alike.
pub(crate) fn project_editor_build_args(editor: &ProjectEditor, release: bool) -> Vec<String> {
    let mut args: Vec<String> = ["build", "-p", &editor.package, "--bin", &editor.binary]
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

/// Clears what a previous editor left behind and keeps a new one from
/// holding this process's standard handles.
fn prepare_spawn(project: &Path) {
    // A stale discovery file from a dead editor must not satisfy the readiness
    // poll.
    let _ = std::fs::remove_file(discovery_path(project));
    // The editor outlives this process; it must not keep our caller's pipes
    // open, or a caller reading our output to its end would never finish.
    stop_std_handle_inheritance();
}

/// Spawns `run` with remote control on `port` and no standard streams.
fn spawn_detached(mut run: ProcessCommand, port: u16) -> Result<Child, CtlError> {
    run.env("CALYX_REMOTE_PORT", port.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    run.spawn()
        .map_err(|error| CtlError::Transport(format!("failed to spawn editor: {error}")))
}

/// Waits until the editor `child` answers a ping, killing it on timeout.
fn wait_until_ready(
    mut child: Child,
    project: &Path,
    timeout: Duration,
) -> Result<DiscoveryInfo, CtlError> {
    let deadline = Instant::now() + timeout;
    loop {
        if Instant::now() > deadline {
            // The editor is useless to us now and would otherwise linger
            // holding the cargo target-dir lock.
            kill_process_tree(&mut child);
            return Err(CtlError::Timeout(format!(
                "editor did not become ready within {timeout:?}; check logs/ for errors"
            )));
        }
        std::thread::sleep(Duration::from_millis(250));

        // A bad project path (or a link failure) exits before the server is
        // reachable; without this the loop would wait out the full timeout
        // with the child's stderr already discarded.
        match child.try_wait() {
            Ok(Some(status)) => {
                return Err(CtlError::Transport(format!(
                    "editor exited with {status} before becoming ready; check logs/ for errors"
                )));
            }
            Ok(None) => {}
            Err(error) => {
                return Err(CtlError::Transport(format!(
                    "cannot poll editor process: {error}"
                )));
            }
        }

        let Ok(info) = discover(project) else {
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
