//! Running a generator that is a web server, only for as long as one job.

use std::fs::File;
use std::io::Write;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use crate::gpu::GpuLock;

/// A server this process started, reachable only from this PC. Dropping it
/// stops it, and it also ends with this process.
pub struct Server {
    name: &'static str,
    child: Child,
    port: u16,
    log: PathBuf,
}

impl Server {
    /// Starts `command` with `--host` and `--port` added, which every server
    /// used here understands, and waits until it answers. What it prints goes
    /// to the file `log`. It holds `lock` too.
    pub fn start(
        name: &'static str,
        mut command: Command,
        log: &Path,
        lock: &GpuLock,
    ) -> Result<Self, String> {
        let failed = |err: std::io::Error| format!("cannot run {name}: {err}");
        end_with_this_process(&mut command).map_err(failed)?;
        lock.share_with(&mut command)?;
        let port = free_port().map_err(failed)?;
        let output = File::create(log).map_err(failed)?;
        let child = command
            .args(["--host", "127.0.0.1", "--port", &port.to_string()])
            .stdout(output.try_clone().map_err(failed)?)
            .stderr(output)
            .spawn()
            .map_err(failed)?;
        let mut server = Self {
            name,
            child,
            port,
            log: log.to_path_buf(),
        };
        // It listens once its models are loaded.
        while TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err() {
            if server.child.try_wait().map_err(failed)?.is_some() {
                return Err(server.explain("did not start"));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        Ok(server)
    }

    /// Asks for `path`, sending `body` as JSON when there is one, and returns
    /// the answer.
    pub fn request(&mut self, path: &str, body: Option<&str>) -> Result<Vec<u8>, String> {
        let failed = |err: std::io::Error| format!("cannot run curl: {err}");
        let mut curl = Command::new("curl");
        curl.args(["--silent", "--show-error", "--fail-with-body"])
            .args(["--noproxy", "*"])
            .arg(format!("http://127.0.0.1:{}{path}", self.port))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if body.is_some() {
            curl.args(["--header", "Content-Type: application/json"])
                .args(["--data-binary", "@-"]);
        }
        let mut curl = curl.spawn().map_err(failed)?;
        let mut input = curl.stdin.take().expect("the input is piped");
        input
            .write_all(body.unwrap_or_default().as_bytes())
            .map_err(failed)?;
        drop(input);
        let answer = curl.wait_with_output().map_err(failed)?;
        if !answer.status.success() {
            let text = [answer.stderr, answer.stdout].concat();
            let text = String::from_utf8_lossy(&text);
            return Err(self.explain(&format!("failed at {path}: {}", text.trim())));
        }
        Ok(answer.stdout)
    }

    /// An error with the last lines the server printed.
    pub fn explain(&mut self, problem: &str) -> String {
        // A program that crashed may take a moment to be gone.
        std::thread::sleep(Duration::from_millis(500));
        let ended = match self.child.try_wait() {
            Ok(Some(status)) => format!(" (it ended with {status})"),
            _ => String::new(),
        };
        let log = std::fs::read(&self.log).unwrap_or_default();
        let log = String::from_utf8_lossy(&log);
        let mut lines: Vec<&str> = log.lines().collect();
        // A server may repeat one message for every step of its work.
        lines.dedup();
        format!(
            "{} {problem}{ended}\n{}",
            self.name,
            lines[lines.len().saturating_sub(20)..].join("\n")
        )
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn free_port() -> std::io::Result<u16> {
    Ok(TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
        .local_addr()?
        .port())
}

/// Makes Windows end every program this process starts when this process ends,
/// also when it is killed, so that no server is left holding the GPU. Cargo
/// does the same with a job object that holds its own process.
#[cfg(windows)]
fn end_with_this_process(_: &mut Command) -> std::io::Result<()> {
    use std::io::Error;
    use std::sync::OnceLock;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    fn hold_in_job() -> std::io::Result<()> {
        // SAFETY: both pointers may be null, for no security and no name.
        let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if job == 0 {
            return Err(Error::last_os_error());
        }
        // SAFETY: the struct has only numbers, for which zero is valid.
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: `job` is open, and the pointer and size are those of
        // `limits`, whose type this information class takes.
        let set = unsafe {
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&limits).cast(),
                size_of_val(&limits) as u32,
            )
        };
        // The job is never closed here, because that would end this process.
        // Windows closes it when this process ends.
        // SAFETY: `job` is open, and the other handle always is.
        if set == 0 || unsafe { AssignProcessToJobObject(job, GetCurrentProcess()) } == 0 {
            return Err(Error::last_os_error());
        }
        Ok(())
    }

    static HELD: OnceLock<Result<(), Option<i32>>> = OnceLock::new();
    let held = HELD.get_or_init(|| hold_in_job().map_err(|err| err.raw_os_error()));
    held.map_err(|code| code.map_or(Error::other("no job object"), Error::from_raw_os_error))
}

/// Makes Linux kill the program `command` starts when the thread that starts it
/// ends, also when this process is killed, so that no server is left holding the
/// GPU.
#[cfg(target_os = "linux")]
fn end_with_this_process(command: &mut Command) -> std::io::Result<()> {
    use std::io::Error;
    use std::os::unix::process::{parent_id, CommandExt};

    let starter = std::process::id();
    // SAFETY: between fork and exec only async-signal-safe calls are allowed.
    // `prctl` and `getppid` are plain system calls, and an error from a number
    // allocates nothing.
    unsafe {
        command.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                return Err(Error::last_os_error());
            }
            // This process may have ended before the call.
            if parent_id() != starter {
                return Err(Error::from_raw_os_error(libc::ESRCH));
            }
            Ok(())
        });
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn end_with_this_process(_: &mut Command) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests;
