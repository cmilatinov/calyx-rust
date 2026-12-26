use std::collections::HashMap;

use eframe::{egui, Storage as _};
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

/// What eframe keeps for one editor: all of its file, as it was when the editor started.
#[derive(Clone, Default)]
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

/// An open editor whose window has a width.
struct Window {
    options: OptionsFile,
    place: WindowPlace,
    storage: Storage,
    width: f32,
}

impl Window {
    /// Opens an editor with eframe's `file`, in which the width stands for the window.
    fn open(folder: &Folder, file: &Storage) -> Self {
        let width = file
            .get_string("window")
            .and_then(|width| width.parse().ok());
        let mut window = Self {
            options: folder.open(),
            place: WindowPlace::new(Some(file)),
            storage: file.clone(),
            width: 1600.0,
        };
        window.resize(width.unwrap_or(1600.0));
        window
    }

    fn resize(&mut self, width: f32) {
        self.width = width;
        self.frame(false);
    }

    fn minimize(&mut self) {
        self.width = 0.0;
        self.frame(true);
    }

    fn frame(&mut self, minimized: bool) {
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(self.width, 900.0));
        let mut input = egui::RawInput::default();
        let window = input.viewports.entry(input.viewport_id).or_default();
        window.minimized = Some(minimized);
        window.inner_rect = (!minimized).then_some(rect);
        let _ = egui::Context::default().run(input, |ctx| self.place.follow(ctx));
    }

    /// Saves as eframe does: it writes the window's place, asks the app, and writes the file.
    fn save(&mut self, file: &mut Storage) {
        self.storage.set_string("window", self.width.to_string());
        self.place.store(&mut self.options, &mut self.storage);
        *file = self.storage.clone();
    }
}

#[test]
fn only_the_editor_whose_window_was_resized_changes_the_size() {
    let folder = Folder::new();
    let mut file = Storage::default();
    file.set_string("window", "1700".into());
    let mut resized = Window::open(&folder, &file);
    let mut other = Window::open(&folder, &file);
    resized.resize(1800.0);
    resized.save(&mut file);
    other.save(&mut file);
    assert_eq!(Window::open(&folder, &file).width, 1800.0);

    // The last one to be resized counts, not the last one to close.
    other.resize(1900.0);
    other.save(&mut file);
    resized.save(&mut file);
    assert_eq!(Window::open(&folder, &file).width, 1900.0);
}

#[test]
fn a_minimized_window_keeps_the_size_from_before() {
    let folder = Folder::new();
    let mut file = Storage::default();
    let mut window = Window::open(&folder, &file);
    window.minimize();
    window.save(&mut file);
    assert_eq!(Window::open(&folder, &file).width, 1600.0);

    let mut window = Window::open(&folder, &file);
    window.resize(1800.0);
    window.save(&mut file);
    window.minimize();
    window.save(&mut file);
    assert_eq!(Window::open(&folder, &file).width, 1800.0);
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
    let storage = Storage(HashMap::from([("muted".into(), "true".into())]));
    let folder = Folder::new();
    let mut editor = folder.open();
    assert!(editor.read::<bool>("muted", Some(&storage)));
    editor.store("muted", &false);
    assert!(!folder.open().read::<bool>("muted", Some(&storage)));
}
