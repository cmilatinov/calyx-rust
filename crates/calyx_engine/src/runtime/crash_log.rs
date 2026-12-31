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

    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Diagnostics::Debug::{
        SetUnhandledExceptionFilter, EXCEPTION_POINTERS,
    };
    use windows_sys::Win32::System::LibraryLoader::{
        GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
        GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    };
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, WaitForSingleObject, CREATE_NO_WINDOW, INFINITE,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    };

    use crate::logging::LogEntry;

    /// Set for the process that waits: the game's log, and its process ID.
    const WATCHED_LOG: &str = "CALYX_WATCHED_LOG";
    const WATCHED_PROCESS: &str = "CALYX_WATCHED_PROCESS";

    /// Has Windows go on with an exception as if nothing had looked at it.
    const EXCEPTION_CONTINUE_SEARCH: i32 = 0;

    static LOG: OnceLock<PathBuf> = OnceLock::new();

    pub(super) fn start(log: &Path) {
        // The process that waits runs in another directory.
        let log = std::path::absolute(log).unwrap_or_else(|_| log.to_owned());
        let watcher = std::env::current_exe().and_then(|executable| {
            Command::new(executable)
                .args(std::env::args_os().skip(1))
                .env(WATCHED_LOG, &log)
                .env(WATCHED_PROCESS, std::process::id().to_string())
                // Windows does not replace a folder that a process works in.
                .current_dir(std::env::temp_dir())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
        });
        if let Err(error) = watcher {
            log::warn!("The log will not say when the game crashes: {error}");
        }
        if LOG.set(log).is_ok() {
            // SAFETY: the filter is a function, so it outlives the process.
            unsafe { SetUnhandledExceptionFilter(Some(log_exception)) };
        }
    }

    pub(super) fn watch_if_asked() -> bool {
        let Some(log) = std::env::var_os(WATCHED_LOG) else {
            return false;
        };
        let process = std::env::var(WATCHED_PROCESS).ok();
        let code = process.and_then(|id| exit_code(id.parse().ok()?));
        if let Some(code) = code.filter(|code| *code != 0) {
            // Nobody is left to tell when this fails.
            let _ = save(Path::new(&log), code);
        }
        true
    }

    /// Waits until the process `id` ends.
    fn exit_code(id: u32) -> Option<u32> {
        // SAFETY: the handle is checked and closed once, and `code` outlives
        // the call that writes it.
        unsafe {
            let access = PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;
            let process = OpenProcess(access, 0, id);
            if process == 0 {
                return None;
            }
            WaitForSingleObject(process, INFINITE);
            let mut code = 0;
            let is_known = GetExitCodeProcess(process, &mut code) != 0;
            CloseHandle(process);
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
            let place = module_at(address).unwrap_or_else(|| format!("{address:#X}"));
            let code = describe(record.ExceptionCode as u32);
            // The crashed thread may hold the logger's lock, so this writes
            // to the file itself.
            let _ = append(log, &format!("The game crashed at {place}: {code}"));
        }
        EXCEPTION_CONTINUE_SEARCH
    }

    /// The module that `address` is in, and how far into it.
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
