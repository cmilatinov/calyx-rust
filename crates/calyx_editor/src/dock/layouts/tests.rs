use uuid::Uuid;

use super::*;
use crate::dock::Side;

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
    let (mut idle, at_start) = open();
    assert_eq!(at_start, Layouts::default());

    let (mut file, _) = open();
    let mut layouts = with_saved("Lighting");
    layouts.show(PanelId::Animator);
    file.store(&layouts);
    idle.store(&at_start);
    assert_eq!(open().1, layouts);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_layout_that_cannot_be_read_does_not_take_the_others_with_it() {
    let layouts = with_saved("Lighting");
    let text = layouts.to_text();
    let mut stored: Stored = serde_json::from_str(&text).unwrap();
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
