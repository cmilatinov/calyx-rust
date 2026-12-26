use std::collections::HashMap;

use uuid::Uuid;

use super::*;

/// The folder of an options file, removed on drop.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("calyx-options-{}", Uuid::new_v4())))
    }

    /// The options that an editor which starts now gets.
    fn open(&self) -> OptionsFile {
        OptionsFile::open(Some(self.0.clone()))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn two_open_editors_keep_each_others_options() {
    let folder = Folder::new();
    let (mut first, mut second) = (folder.open(), folder.open());
    for editor in [&mut first, &mut second] {
        assert!(!editor.read::<bool>("muted", None));
        assert_eq!(editor.read::<String>("output", None), "");
    }
    first.store("muted", &true);
    first.store("output", &"");
    // This one still has the value from before, which it did not change.
    second.store("muted", &false);
    second.store("output", &"dist");

    let mut next = folder.open();
    assert!(next.read::<bool>("muted", None));
    assert_eq!(next.read::<String>("output", None), "dist");
}

#[test]
fn a_file_that_cannot_be_read_is_not_replaced() {
    let folder = Folder::new();
    std::fs::create_dir_all(&folder.0).unwrap();
    let path = folder.0.join(FILE_NAME);
    std::fs::write(&path, "{ \"muted\": tr").unwrap();
    let mut editor = folder.open();
    assert!(!editor.read::<bool>("muted", None));
    editor.store("muted", &true);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ \"muted\": tr");
}

#[test]
fn an_option_that_only_eframe_has_is_taken_over() {
    struct Storage(HashMap<String, String>);
    impl eframe::Storage for Storage {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }
        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.into(), value);
        }
        fn flush(&mut self) {}
    }
    let storage = Storage(HashMap::from([("muted".into(), "true".into())]));
    let folder = Folder::new();
    let mut editor = folder.open();
    assert!(editor.read::<bool>("muted", Some(&storage)));
    editor.store("muted", &false);
    assert!(!folder.open().read::<bool>("muted", Some(&storage)));
}
