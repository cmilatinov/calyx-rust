//! What a packaged game leaves behind when it crashes. Panics reach the log by
//! themselves, but a process that crashes outside Rust code, or that is
//! killed, cannot write its own end. So a second process of the same
//! executable waits for the game, writes to the log how it ended, and keeps a
//! copy of the log where the next package does not delete it.
//!
//! This only works on Windows. Elsewhere it does nothing.

use std::path::Path;

/// Waits for the game when this process was started for that, and returns
/// whether it was.
pub(super) fn watch_if_asked() -> bool {
    #[cfg(windows)]
    return windows_process::watch_if_asked();
    #[cfg(not(windows))]
    false
}

/// Has the end of this process written to `log`, its log file.
pub(super) fn start(log: &Path) {
    #[cfg(windows)]
    windows_process::start(log);
    #[cfg(not(windows))]
    let _ = log;
}

#[cfg(windows)]
mod windows_process {
    use std::ffi::OsString;
    use std::fs;
    use std::io::{self, Write};
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::OnceLock;

    use windows_sys::Win32::Foundation::{CloseHandle, DuplicateHandle, HANDLE};
    use windows_sys::Win32::System::Diagnostics::Debug::{
        RtlCaptureStackBackTrace, SetUnhandledExceptionFilter, EXCEPTION_POINTERS,
    };
    use windows_sys::Win32::System::LibraryLoader::{
        GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
        GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetExitCodeProcess, WaitForSingleObject, CREATE_NO_WINDOW, INFINITE,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    };

    use crate::logging::LogEntry;

    /// Set for the process that waits: the game's log, and a handle of the game
    /// that it inherits.
    const WATCHED_LOG: &str = "CALYX_WATCHED_LOG";
    const WATCHED_PROCESS: &str = "CALYX_WATCHED_PROCESS";

    /// Has Windows go on with an exception as if nothing had looked at it.
    const EXCEPTION_CONTINUE_SEARCH: i32 = 0;

    static LOG: OnceLock<PathBuf> = OnceLock::new();

    pub(super) fn start(log: &Path) {
        // The process that waits runs in another directory.
        let log = std::path::absolute(log).unwrap_or_else(|_| log.to_owned());
        // With a handle and not the process ID, a game that ends at once is not missed.
        let game = inheritable_handle();
        let watcher = std::env::current_exe().and_then(|executable| {
            Command::new(executable)
                .args(std::env::args_os().skip(1))
                .env(WATCHED_LOG, &log)
                .env(WATCHED_PROCESS, game.to_string())
                // Windows does not replace a folder that a process works in.
                .current_dir(std::env::temp_dir())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
        });
        // SAFETY: this handle is open and not used again. The process that waits has its own.
        unsafe { CloseHandle(game) };
        if let Err(error) = watcher {
            log::warn!("The log will not say when the game crashes: {error}");
        }
        if LOG.set(log).is_ok() {
            // SAFETY: the filter is a function, so it outlives the process.
            unsafe { SetUnhandledExceptionFilter(Some(log_exception)) };
            log_stack_of_panics();
        }
    }

    /// A handle of this process that a process it starts inherits.
    fn inheritable_handle() -> HANDLE {
        let access = PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;
        let mut handle = 0;
        // SAFETY: `handle` outlives the call that writes it. It stays zero when
        // that fails.
        unsafe {
            let this = GetCurrentProcess();
            DuplicateHandle(this, this, this, &mut handle, access, 1, 0);
        }
        handle
    }

    /// The backtrace that is logged with a panic has names only beside the
    /// executable's `.pdb` file, which a package does not have. With the places
    /// they can be looked up later.
    fn log_stack_of_panics() {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            previous(info);
            log::error!("The panic's stack: {}", stack());
        }));
    }

    /// The places that called this, the last one first.
    fn stack() -> String {
        let mut frames = [std::ptr::null_mut(); 62];
        // SAFETY: the buffer outlives the call and has as many places as it says.
        let count =
            unsafe { RtlCaptureStackBackTrace(1, 62, frames.as_mut_ptr(), std::ptr::null_mut()) };
        let places = frames[..count as usize].iter();
        let places: Vec<_> = places.map(|frame| place(*frame as usize)).collect();
        places.join(" ")
    }

    pub(super) fn watch_if_asked() -> bool {
        let Some(log) = std::env::var_os(WATCHED_LOG) else {
            return false;
        };
        let game = std::env::var(WATCHED_PROCESS).ok();
        let code = game.and_then(|handle| exit_code(handle.parse().ok()?));
        if let Some(code) = code.filter(|code| *code != 0) {
            // Nobody is left to tell when this fails.
            let _ = save(Path::new(&log), code);
        }
        true
    }

    /// Waits until the process `game` ends, and closes the handle.
    fn exit_code(game: HANDLE) -> Option<u32> {
        // SAFETY: the handle is closed once, and the calls fail when it is none.
        // `code` outlives the call that writes it.
        unsafe {
            WaitForSingleObject(game, INFINITE);
            let mut code = 0;
            let is_known = GetExitCodeProcess(game, &mut code) != 0;
            CloseHandle(game);
            is_known.then_some(code)
        }
    }

    /// Writes to `log` that the game ended with `code`, and copies it.
    fn save(log: &Path, code: u32) -> io::Result<()> {
        let end = format!("The game did not close normally: {}", describe(code));
        append(log, &end)?;
        let (Some(folder), Some(name)) = (crash_folder(), log.file_name()) else {
            return Ok(());
        };
        fs::create_dir_all(&folder)?;
        let copy = folder.join(name);
        append(log, &format!("This log is also at {}", copy.display()))?;
        fs::copy(log, copy)?;
        Ok(())
    }

    /// Where the logs of this game's crashes are kept.
    fn crash_folder() -> Option<PathBuf> {
        let data = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
        let executable = std::env::current_exe().ok()?;
        Some(data.join(executable.file_stem()?).join("crashes"))
    }

    fn append(log: &Path, message: &str) -> io::Result<()> {
        let line = LogEntry::error(module_path!(), message).line();
        let mut file = fs::OpenOptions::new().append(true).open(log)?;
        file.write_all(format!("{line}\n").as_bytes())
    }

    /// An exit code of a process or the code of an exception, and its meaning.
    fn describe(code: u32) -> String {
        let meaning = match code {
            1 => "it stopped with an error, or something else ended it",
            101 => "panic",
            0xC000_0005 => "access violation",
            0xC000_001D => "illegal instruction",
            0xC000_0094 => "division by zero",
            0xC000_00FD => "stack overflow",
            0xC000_0374 => "damaged heap",
            0xC000_0409 => "abort",
            0xFFFF_FFFF => "something else ended it",
            _ => "unknown",
        };
        format!("code {code:#X}, {meaning}")
    }

    /// Logs where a crash outside Rust code happened.
    unsafe extern "system" fn log_exception(exception: *const EXCEPTION_POINTERS) -> i32 {
        // SAFETY: Windows passes a record that is valid during the call.
        let record = unsafe { &*(*exception).ExceptionRecord };
        let address = record.ExceptionAddress as usize;
        if let Some(log) = LOG.get() {
            let place = place(address);
            let code = describe(record.ExceptionCode as u32);
            // The crashed thread may hold the logger's lock, so this writes
            // to the file itself.
            let _ = append(log, &format!("The game crashed at {place}: {code}"));
            let _ = append(log, &format!("The crash's stack: {}", stack()));
        }
        EXCEPTION_CONTINUE_SEARCH
    }

    /// The module that `address` is in and how far into it, or only the address.
    fn place(address: usize) -> String {
        module_at(address).unwrap_or_else(|| format!("{address:#X}"))
    }

    fn module_at(address: usize) -> Option<String> {
        let mut module = 0;
        let mut path = [0u16; 1024];
        let flags =
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
        // SAFETY: with these flags the first call takes an address in place
        // of a name. What the calls write to outlives them.
        let length = unsafe {
            if GetModuleHandleExW(flags, address as *const u16, &mut module) == 0 {
                return None;
            }
            GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32)
        };
        let path = PathBuf::from(OsString::from_wide(&path[..length as usize]));
        let name = path.file_name()?.to_string_lossy();
        Some(format!("{name}+{:#X}", address - module as usize))
    }
}
