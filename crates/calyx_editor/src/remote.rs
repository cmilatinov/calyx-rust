//! The editor's side of remote control: the commands that drive the editor,
//! answered through `calyx_engine::remote`, which holds the server, the input
//! scheduling and the replies any host shares.
//!
//! Enabled only when the `CALYX_REMOTE_PORT` environment variable is set; the
//! editor behaves identically otherwise. See `docs/process/agent-loop.md` for the
//! full protocol and usage guide.

mod handlers;
mod runtime;

#[cfg(test)]
pub(crate) use runtime::tests::{test_remote, CAPTURE};
pub use runtime::EditorRemote;
