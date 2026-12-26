//! `calyx_ctl` ends without a panic when the reader of its output stops early,
//! as in `calyx_ctl objects | head -5`.

use std::process::{Command, Stdio};

const PROFILE: &str = r#"{
    "frames": 1, "gpu_frames": 0, "frame": { "avg_ms": 1.0 }, "cpu": { "avg_ms": 1.0 },
    "gpu_timing": {}, "threads": [], "gpu_passes": []
}"#;

fn compare(profile: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_calyx_ctl"));
    command.args(["profiler", "compare", profile, profile]);
    command
}

/// The writing end of a pipe whose reader is gone.
fn closed_pipe() -> Stdio {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    writer.into()
}

#[test]
fn a_closed_stdout_is_a_quiet_end() {
    let name = format!("calyx-ctl-closed-output-{}.json", std::process::id());
    let path = std::env::temp_dir().join(name);
    std::fs::write(&path, PROFILE).unwrap();
    let profile = path.to_str().unwrap();
    let read = compare(profile).output();
    let closed = compare(profile).stdout(closed_pipe()).output();
    std::fs::remove_file(&path).unwrap();

    let (read, closed) = (read.unwrap(), closed.unwrap());
    assert!(!read.stdout.is_empty(), "{read:?}");
    assert_eq!(String::from_utf8_lossy(&closed.stderr), "");
    assert_eq!(closed.status.code(), Some(0));
}

#[test]
fn a_closed_stderr_keeps_the_exit_code() {
    let status = compare("no-such-profile.json")
        .stderr(closed_pipe())
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(2));
}
