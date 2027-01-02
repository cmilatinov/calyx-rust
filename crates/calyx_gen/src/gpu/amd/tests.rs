use super::*;

fn write(path: PathBuf, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A folder like the one of Linux, with a small GPU, a large one and a screen.
fn pc(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("calyx_gen amd {name} {}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (card, address, total, used) in [
        ("card0", "0000:12:00.0", 512 * MIB, 16 * MIB),
        ("card1", "0000:03:00.0", 16304 * MIB, 1649 * MIB),
    ] {
        let device = root.join("devices").join(address);
        write(device.join("mem_info_vram_total"), &format!("{total}\n"));
        write(device.join("mem_info_vram_used"), &format!("{used}\n"));
        std::fs::create_dir_all(root.join("drm").join(card)).unwrap();
        std::os::unix::fs::symlink(device, root.join("drm").join(card).join("device")).unwrap();
    }
    std::fs::create_dir_all(root.join("drm/card1-DP-1")).unwrap();
    root
}

#[test]
fn the_gpu_with_the_most_memory_is_used() {
    let root = pc("memory");
    let gpu = AmdGpu::with_most_memory(&root.join("drm")).unwrap();
    assert_eq!(gpu.free_mib(), Ok(16304 - 1649));
    assert_eq!(gpu.total_mib(), Ok(16304));
    assert!(gpu.has_at_least(None) && gpu.has_at_least(Some(8192)));
    assert!(!gpu.has_at_least(Some(24564)), "the NVIDIA one is larger");
    assert!(AmdGpu::with_most_memory(&root.join("devices")).is_none());
    assert!(AmdGpu::with_most_memory(&root.join("nothing")).is_none());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn programs_with_much_memory_on_this_gpu_are_named() {
    let root = pc("programs");
    let uses = |address: &str, client: u32, vram: &str| {
        format!("pos:\t0\ndrm-pdev:\t{address}\ndrm-client-id:\t{client}\n{vram}\n")
    };
    let (large, small) = ("0000:03:00.0", "0000:12:00.0");
    for (pid, name, files) in [
        (
            "10",
            "game",
            vec![
                uses(large, 1, "drm-resident-vram:\t2 MiB"),
                uses(large, 2, "drm-resident-vram:\t900 MiB"),
            ],
        ),
        (
            "11",
            "Browser",
            vec![uses(large, 3, "drm-memory-vram:\t204800 KiB")],
        ),
        // One connection that is open twice is 40 MiB, and not 80.
        (
            "12",
            "panel",
            vec![uses(large, 4, "drm-resident-vram:\t40 MiB"); 2],
        ),
        (
            "13",
            "elsewhere",
            vec![uses(small, 5, "drm-resident-vram:\t400 MiB")],
        ),
        ("14", "shell", vec!["pos:\t0\n".to_string()]),
    ] {
        let process = root.join("proc").join(pid);
        write(process.join("comm"), &format!("{name}\n"));
        for (number, text) in files.iter().enumerate() {
            write(process.join("fdinfo").join(number.to_string()), text);
        }
    }
    let mut gpu = AmdGpu::with_most_memory(&root.join("drm")).unwrap();
    gpu.processes = root.join("proc");
    assert_eq!(gpu.programs().unwrap(), ["Browser", "game"]);
    std::fs::remove_dir_all(root).unwrap();
}
