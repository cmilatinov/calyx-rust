//! Remote control: the localhost TCP server that lets external tools
//! (notably `calyx_ctl` and AI coding agents) drive a running host, and the
//! state it keeps between frames.
//!
//! The host drains [`RemoteServer`] on its main thread, runs each command it
//! supports and answers through its [`RemoteRuntime`], which also schedules
//! injected input and holds the replies that wait on later frames. Enabled
//! only when the `CALYX_REMOTE_PORT` environment variable is set. See
//! `docs/process/agent-loop.md` for the full protocol and usage guide.

mod capture;
mod input;
mod runtime;
mod scene;
mod server;

pub use capture::{no_camera_error, requested_capture_size, save_png, HudCapture};
pub use runtime::{
    respond, set_profiler_capture, CommandError, CommandResult, PendingOp, RemoteRuntime,
    ResponseSlot,
};
pub use scene::{
    component_type_name, get_component, get_object, list_objects, resolve_component_type,
    resolve_object, transform_data,
};
pub use server::{
    parse_error_response, remote_config_from_env, ClientId, Incoming, RemoteConfig, RemoteServer,
    REMOTE_PORT_ENV,
};
