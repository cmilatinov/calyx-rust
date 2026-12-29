use super::*;
use flate2::write::GzEncoder;
use std::os::unix::fs::PermissionsExt;
use tar::{Builder, EntryType, Header};

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("calyx_gen tar {name} {}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn header(kind: EntryType, mode: u32, size: usize) -> Header {
    let mut header = Header::new_gnu();
    header.set_entry_type(kind);
    header.set_mode(mode);
    header.set_size(size as u64);
    header
}

/// A program, a library with a link to it, and a text.
fn release(path: &Path) {
    let gzip = GzEncoder::new(File::create(path).unwrap(), flate2::Compression::fast());
    let mut tar = Builder::new(gzip);
    for (name, mode, text) in [
        ("./painter", 0o755, "a program"),
        ("./lib.so.1", 0o755, "a library"),
        ("./doc/readme.txt", 0o644, "words"),
    ] {
        let mut header = header(EntryType::Regular, mode, text.len());
        tar.append_data(&mut header, name, text.as_bytes()).unwrap();
    }
    let mut link = header(EntryType::Symlink, 0o777, 0);
    tar.append_link(&mut link, "./lib.so", "lib.so.1").unwrap();
    tar.into_inner().unwrap().finish().unwrap();
}

#[test]
fn programs_and_links_are_unpacked() {
    let folder = folder("all");
    let path = folder.join("release.tar.gz");
    release(&path);
    let mut listed = files(&path, &|_| true).unwrap();
    listed.sort();
    let expected = [("doc/readme.txt", 5), ("lib.so.1", 9), ("painter", 9)];
    assert_eq!(listed, expected.map(|(name, size)| (name.into(), size)));

    let out = folder.join("out");
    // A second time replaces the first.
    for _ in 0..2 {
        unpack(&path, &out, &|_| true).unwrap();
    }
    let program = std::fs::metadata(out.join("painter")).unwrap();
    assert_eq!(program.permissions().mode() & 0o111, 0o111);
    assert_eq!(std::fs::read(out.join("lib.so")).unwrap(), b"a library");
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn only_what_is_wanted_is_unpacked() {
    let folder = folder("some");
    let path = folder.join("release.tar.gz");
    release(&path);
    let out = folder.join("out");
    unpack(&path, &out, &|name| name == "painter").unwrap();
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 1);
    assert!(unpack(&path, &out, &|name| name == "sculptor").is_err());
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_damaged_one_is_an_error() {
    let folder = folder("damaged");
    let path = folder.join("release.tar.gz");
    release(&path);
    let bytes = std::fs::read(&path).unwrap();
    std::fs::write(&path, &bytes[..bytes.len() / 2]).unwrap();
    let err = files(&path, &|_| true).unwrap_err();
    assert!(err.contains("release.tar.gz"), "{err}");
    std::fs::remove_dir_all(folder).unwrap();
}
