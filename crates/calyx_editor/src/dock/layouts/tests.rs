use uuid::Uuid;

use super::*;
use crate::dock::Side;

/// The folder of a layout file, removed on drop.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let name = format!("calyx-layouts-{}", Uuid::new_v4());
        Self(std::env::temp_dir().join(name))
    }

    /// What an editor that starts now gets.
    fn open(&self) -> Editor {
        let (file, layouts) = LayoutFile::open(Some(self.0.clone()));
        Editor { file, layouts }
    }

    fn saved(&self) -> Vec<String> {
        self.open().saved()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Editor {
    file: LayoutFile,
    layouts: Layouts,
}

impl Editor {
    fn store(&mut self) {
        self.file.store(&mut self.layouts);
    }

    fn save(&mut self, name: &str) {
        let first = self.layouts.save();
        self.layouts.rename(&first, name);
        self.store();
    }

    fn saved(&self) -> Vec<String> {
        self.layouts.saved().map(str::to_owned).collect()
    }
}

/// Layouts with one that the user saved after moving the console.
fn with_saved(name: &str) -> Layouts {
    let mut layouts = Layouts::default();
    layouts.move_panel(PanelId::Terminal, &Place::Edge(Side::Right));
    let first = layouts.save();
    layouts.rename(&first, name);
    layouts
}

#[test]
fn a_change_leaves_the_layout_and_choosing_it_takes_the_change_back() {
    let mut layouts = Layouts::default();
    assert_eq!(layouts.chosen(), Some("Default"));
    layouts.show(PanelId::Game);
    assert_eq!(layouts.chosen(), Some("Default"));
    layouts.close(PanelId::Game);
    assert_eq!(layouts.chosen(), None);
    layouts.choose("Default");
    assert_eq!(layouts, Layouts::default());
}

#[test]
fn a_saved_layout_can_be_chosen_renamed_and_deleted() {
    let mut layouts = with_saved("Lighting");
    let dock = layouts.dock().clone();
    assert_eq!(layouts.chosen(), Some("Lighting"));
    layouts.choose("Animation");
    assert_eq!(*layouts.dock(), Dock::animation());
    layouts.choose("Lighting");
    assert_eq!(*layouts.dock(), dock);

    layouts.rename("Lighting", " Night ");
    assert_eq!(layouts.chosen(), Some("Night"));
    layouts.delete("Night");
    assert_eq!((layouts.chosen(), layouts.saved().count()), (None, 0));
    assert_eq!(*layouts.dock(), dock);
}

#[test]
fn a_name_that_is_empty_or_taken_is_refused() {
    let mut layouts = with_saved("Lighting");
    assert!(layouts.is_taken("Lighting", " Default"));
    assert!(!layouts.is_taken("Lighting", "Lighting"));
    layouts.rename("Lighting", "Default");
    layouts.rename("Lighting", "  ");
    assert_eq!(layouts.saved().collect::<Vec<_>>(), ["Lighting"]);
}

#[test]
fn the_built_in_layouts_cannot_be_changed() {
    let mut layouts = Layouts::default();
    layouts.delete("Default");
    layouts.rename("Default", "Mine");
    assert_eq!(layouts, Layouts::default());
}

#[test]
fn an_editor_only_writes_layouts_that_changed() {
    let folder = std::env::temp_dir().join(format!("calyx-layouts-{}", Uuid::new_v4()));
    let open = || LayoutFile::open(Some(folder.clone()));
    let (mut idle, mut at_start) = open();
    assert_eq!(at_start, Layouts::default());

    let (mut file, _) = open();
    let mut layouts = with_saved("Lighting");
    layouts.show(PanelId::Animator);
    file.store(&mut layouts);
    idle.store(&mut at_start);
    assert_eq!(open().1, layouts);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_layout_that_cannot_be_read_does_not_take_the_others_with_it() {
    let layouts = with_saved("Lighting");
    let mut stored = layouts.to_stored();
    let unknown = r#"{"Tabs":{"panels":["Timeline"],"active":"Timeline"}}"#;
    let unknown: Value = serde_json::from_str(unknown).unwrap();
    stored.saved.insert(0, ("Old".into(), unknown.clone()));
    let read = Layouts::from_text(&serde_json::to_string(&stored).unwrap());
    assert_eq!(read, layouts);

    stored.dock = unknown;
    let read = Layouts::from_text(&serde_json::to_string(&stored).unwrap());
    assert_eq!(*read.dock(), Dock::default_layout());
    assert_eq!(read.saved().collect::<Vec<_>>(), ["Lighting"]);
    assert_eq!(Layouts::from_text("not a layout"), Layouts::default());
}

#[test]
fn a_layout_saved_in_one_editor_survives_the_changes_of_another() {
    let folder = Folder::new();
    let (mut a, mut b) = (folder.open(), folder.open());
    b.save("Lighting");
    a.layouts.show(PanelId::Game);
    a.store();
    assert_eq!(folder.saved(), ["Lighting"]);
    assert_eq!(folder.open().layouts.dock(), a.layouts.dock());
    assert_eq!(a.saved(), ["Lighting"]);

    b.save("Night");
    a.save("Day");
    assert_eq!(folder.saved(), ["Lighting", "Day", "Night"]);

    a.layouts.rename("Lighting", "Lamps");
    a.store();
    b.layouts.delete("Night");
    b.store();
    assert_eq!(folder.saved(), ["Lamps", "Day"]);
}

#[test]
fn a_deleted_layout_stays_deleted_and_takes_no_other_with_it() {
    let folder = Folder::new();
    let mut a = folder.open();
    a.save("Day");
    let mut b = folder.open();
    b.save("Night");
    a.layouts.delete("Day");
    a.store();
    assert_eq!(folder.saved(), ["Night"]);

    // The other editor still uses it, and keeps the panels where they are.
    a.layouts.choose("Night");
    let dock = a.layouts.dock().clone();
    a.store();
    b.layouts.delete("Night");
    b.store();
    a.layouts.show(PanelId::Game);
    a.store();
    assert!(folder.saved().is_empty());
    assert_eq!(a.layouts.chosen(), None);
    assert_eq!(a.layouts.dock().panels(), dock.panels());
}

#[test]
fn two_editors_can_save_under_the_same_name() {
    let folder = Folder::new();
    let (mut a, mut b) = (folder.open(), folder.open());
    b.save("Mine");
    a.layouts.close(PanelId::Profiler);
    a.save("Mine");
    assert_eq!(folder.saved(), ["Mine 2", "Mine"]);
    assert_eq!(a.layouts.chosen(), Some("Mine 2"));
    a.layouts.choose("Mine");
    assert_eq!(*a.layouts.dock(), Dock::default_layout());
}

#[test]
fn a_file_that_cannot_be_read_is_left_alone() {
    let folder = Folder::new();
    let mut a = folder.open();
    a.save("Day");
    let path = folder.0.join(FILE_NAME);
    let text = std::fs::read_to_string(&path).unwrap();
    let broken = &text[..text.len() - 1];
    std::fs::write(&path, broken).unwrap();
    a.layouts.close(PanelId::Game);
    a.store();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);

    std::fs::write(&path, text).unwrap();
    a.store();
    assert_eq!(folder.open().layouts, a.layouts);
    assert_eq!(folder.saved(), ["Day"]);
}
