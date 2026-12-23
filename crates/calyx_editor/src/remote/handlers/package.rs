//! Packaging the project's game.

use std::path::PathBuf;
use std::sync::mpsc;

use calyx_project::package::BuildKind;
use calyx_remote_protocol::{ErrorKind, PackageBuild};

use super::CommandResult;
use crate::packager::{package_project, ALREADY_PACKAGING};
use crate::remote::runtime::{PendingOp, RemoteRuntime, ResponseSlot};
use crate::task_id::TaskId;
use crate::EditorApp;

impl EditorApp {
    /// Packages the project on the background executor and answers once it is
    /// done. Refused while another package is being made.
    pub(super) fn remote_package(
        &self,
        runtime: &mut RemoteRuntime,
        slot: &ResponseSlot,
        output: Option<PathBuf>,
        build: PackageBuild,
    ) -> CommandResult {
        let build = match build {
            PackageBuild::Release => BuildKind::Release,
            PackageBuild::Debug => BuildKind::Debug,
        };
        if self
            .state
            .session
            .background
            .read()
            .is_running(TaskId::Package)
        {
            return Err((ErrorKind::BadRequest, ALREADY_PACKAGING.into()));
        }
        let project_directory = self.state.session.project_path.clone();
        let (sender, result) = mpsc::channel();
        let mut background = self.state.session.background.write();
        background.execute(TaskId::Package, move || {
            let packaged = package_project(&project_directory, output.as_deref(), build);
            match &packaged {
                Ok(path) => log::info!("Packaged the game into {}", path.display()),
                Err(error) => log::error!("Packaging failed: {error}"),
            }
            // The receiver is gone when the client disconnected.
            let _ = sender.send(packaged);
        });
        runtime.pending.push(PendingOp::Package {
            slot: *slot,
            result,
        });
        Ok(None)
    }
}
