//! The player's console on Windows. A player binary uses the `windows`
//! subsystem, so Windows gives it no console, and the player gets one here
//! when it should have one. A packaged game shows an error that stops it in a
//! message box instead.

use calyx_project::package::BuildKind;

/// Opens the console a player shows its log in. `package` is the kind of
/// package it runs from, `None` outside one.
///
/// - A release package gets none.
/// - A debug package gets its own.
/// - A player outside a package uses the terminal it was started from, or its
///   own console when there is no terminal.
///
/// Elsewhere than on Windows, and for a binary of the `console` subsystem,
/// this changes nothing.
pub(super) fn open(package: Option<BuildKind>) {
    #[cfg(windows)]
    windows_console::open(package);
    #[cfg(not(windows))]
    let _ = package;
}

/// Shows the player `error`, which stopped the game, in a message box, and
/// waits until it is closed. Elsewhere than on Windows this does nothing.
pub(super) fn show_error(error: &str) {
    #[cfg(windows)]
    windows_console::show_error(error);
    #[cfg(not(windows))]
    let _ = error;
}

#[cfg(windows)]
mod windows_console {
    use calyx_project::package::BuildKind;
    use windows_sys::Win32::System::Console::{
        AllocConsole, AttachConsole, GetStdHandle, SetConsoleMode, ATTACH_PARENT_PROCESS,
        ENABLE_PROCESSED_OUTPUT, ENABLE_VIRTUAL_TERMINAL_PROCESSING, ENABLE_WRAP_AT_EOL_OUTPUT,
        STD_OUTPUT_HANDLE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

    pub(super) fn open(package: Option<BuildKind>) {
        if package == Some(BuildKind::Release) {
            return;
        }
        // SAFETY: no call takes a pointer. Each fails without an effect when
        // the process already has a console, or its output is not one.
        unsafe {
            if package.is_none() && AttachConsole(ATTACH_PARENT_PROCESS) != 0 {
                return;
            }
            if AllocConsole() != 0 {
                // A new console prints the log's color codes as text until
                // it is told to read them.
                SetConsoleMode(
                    GetStdHandle(STD_OUTPUT_HANDLE),
                    ENABLE_PROCESSED_OUTPUT
                        | ENABLE_WRAP_AT_EOL_OUTPUT
                        | ENABLE_VIRTUAL_TERMINAL_PROCESSING,
                );
            }
        }
    }

    pub(super) fn show_error(error: &str) {
        let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
        let (text, title) = (wide(error), wide("The game could not run"));
        // SAFETY: both strings end in a zero and outlive the call.
        unsafe {
            MessageBoxW(0, text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR);
        }
    }
}
