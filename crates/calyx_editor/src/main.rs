use std::process::ExitCode;

/// Opens the editor on the project directory given as the only argument.
fn main() -> ExitCode {
    calyx_editor::run_from_args()
}
