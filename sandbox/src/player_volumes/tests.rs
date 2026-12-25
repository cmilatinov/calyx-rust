use super::*;

/// A path for a volumes file whose folder does not exist yet, removed on drop.
pub(crate) struct TestFile(PathBuf);

impl TestFile {
    pub(crate) fn new(name: &str) -> Self {
        let folder = format!("calyx-{name}-{}", std::process::id());
        Self(std::env::temp_dir().join(folder).join("volumes.toml"))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
    }
}

#[test]
fn saved_volumes_load_again() {
    let file = TestFile::new("volumes-saved");
    let volumes = Volumes {
        master: 0.55,
        music: 0.0,
        effects: 1.0,
        ui: 0.35,
    };
    save(file.path(), volumes);
    assert_eq!(load(file.path()), Some(volumes));
}

#[test]
fn a_missing_or_damaged_file_has_no_volumes() {
    let file = TestFile::new("volumes-damaged");
    assert_eq!(load(file.path()), None);
    std::fs::create_dir_all(file.path().parent().unwrap()).unwrap();
    for damaged in ["", "master = 50\nmus", "master = 50", "master = \"loud\""] {
        std::fs::write(file.path(), damaged).unwrap();
        assert_eq!(load(file.path()), None, "{damaged}");
    }
}
