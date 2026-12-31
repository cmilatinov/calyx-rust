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
fn a_job_that_never_fits_the_gpu_fails_instead_of_waiting() {
    struct Small;
    impl GpuProbe for Small {
        fn free_mib(&self) -> Result<u64, String> {
            Ok(8000)
        }
        fn total_mib(&self) -> Result<u64, String> {
            Ok(8192)
        }
        fn programs(&self) -> Result<Vec<String>, String> {
            panic!("it waits");
        }
    }
    let gpu = Gpu {
        probe: Box::new(Small),
        lock_file: lock_path("small"),
        poll: Duration::from_millis(1),
    };
    let mut out = Vec::new();
    let err = gpu.reserve(8800, &mut out).err().unwrap();
    assert!(
        err.contains("8800 MiB") && err.contains("8192 MiB"),
        "{err}"
    );
    assert!(out.is_empty() && !gpu.lock_file.exists());
    assert!(gpu.reserve(8000, &mut out).is_ok());
    let _ = std::fs::remove_file(&gpu.lock_file);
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
