use super::*;
use std::time::Instant;

fn lock_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("calyx_gen_{name}_{}.lock", std::process::id()))
}

/// Not a test of its own: the program the next test starts.
#[test]
#[ignore = "runs until the test that starts it stops it"]
fn a_running_gpu_program() {
    std::thread::sleep(Duration::from_secs(60));
}

#[test]
fn the_lock_lasts_until_the_program_sharing_it_ends() {
    let path = lock_path("shared");
    let lock = GpuLock(try_lock(&path).unwrap().expect("nobody has the lock"));
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "gpu::tests::a_running_gpu_program", "--ignored"])
        .stdout(Stdio::null());
    lock.share_with(&mut command).unwrap();
    let mut child = command.spawn().unwrap();
    drop(command);
    drop(lock);
    let busy = try_lock(&path).unwrap().is_none();
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(busy, "the lock ended before the program did");

    // Windows may close a dead program's files a moment later.
    let deadline = Instant::now() + Duration::from_secs(10);
    while try_lock(&path).unwrap().is_none() {
        assert!(Instant::now() < deadline, "the lock outlived the program");
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = std::fs::remove_file(path);
}

#[test]
fn programs_are_named_once_without_their_folders() {
    let paths = "[Insufficient Permissions]\r\n\
                 C:\\Program Files\\BraveSoftware\\brave.exe\r\n\
                 C:\\Program Files\\BraveSoftware\\brave.exe\r\n\
                 C:\\Users\\a b\\Discord.exe\r\n\
                 /usr/bin/blender\r\n";
    assert_eq!(
        program_names(paths),
        ["blender", "brave.exe", "Discord.exe"]
    );
}
