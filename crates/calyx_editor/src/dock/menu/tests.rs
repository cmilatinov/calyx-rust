use calyx_engine::ui::{
    standalone_ui_context, ElementId, UiInput, UiKey, UiKeyboardEvent, UiPoint, UiRect, UiRuntime,
    UiSize,
};

use super::*;
use crate::dock::layouts::LayoutFile;
use crate::ui::theme::theme;

/// The menu on its own, open.
struct Harness {
    runtime: UiRuntime,
    menu: LayoutMenu,
    layouts: Layouts,
}

impl Harness {
    fn open() -> Self {
        let mut harness = Self {
            runtime: UiRuntime::default(),
            menu: LayoutMenu::default(),
            layouts: Layouts::default(),
        };
        harness.click(BUTTON.to_owned());
        assert!(harness.menu.open);
        harness
    }

    fn frame(&mut self, mut input: UiInput) -> UiFrame {
        input.focus_request = self.menu.take_focus_request();
        let theme = theme();
        let size = UiSize::new(1000.0, 800.0);
        let view = UiRect::from_min_size(UiPoint::new(0.0, 0.0), size);
        let ui = standalone_ui_context().with_theme(&theme, size);
        let root = container().child(self.menu.button(&theme, &self.layouts));
        let frame = self.runtime.frame(&root, &ui, view, input, &theme);
        self.menu.act(&frame, &mut self.layouts);
        frame
    }

    fn click(&mut self, id: String) {
        let frame = self.frame(UiInput::default());
        let node = frame.layout.find(&ElementId::new(id.clone()));
        let at = node.unwrap_or_else(|| panic!("no {id}")).rect.center();
        for down in [false, true, false] {
            self.frame(UiInput {
                pointer_position: Some(at),
                pointer_down: down,
                ..Default::default()
            });
        }
        // What the click opened is there, and has the focus, in the next frame.
        self.frame(UiInput::default());
    }

    fn keys(&mut self, keyboard: Vec<UiKeyboardEvent>) {
        self.frame(UiInput {
            keyboard,
            ..Default::default()
        });
    }
}

#[test]
fn choosing_a_layout_arranges_the_panels_and_closes_the_menu() {
    let mut harness = Harness::open();
    harness.click(choose_id("Animation"));
    assert_eq!(harness.layouts.chosen(), Some("Animation"));
    assert!(!harness.menu.open);
}

#[test]
fn a_layout_is_saved_and_named_in_one_go() {
    let mut harness = Harness::open();
    harness.click(SAVE.to_owned());
    harness.keys(vec![
        UiKeyboardEvent::Text("Lighting".into()),
        UiKeyboardEvent::Key(UiKey::Enter),
    ]);
    assert_eq!(harness.layouts.saved().collect::<Vec<_>>(), ["Lighting"]);
    assert_eq!(harness.layouts.chosen(), Some("Lighting"));

    harness.click(rename_id("Lighting"));
    harness.keys(vec![
        UiKeyboardEvent::Text(" at night".into()),
        UiKeyboardEvent::Key(UiKey::Enter),
    ]);
    assert_eq!(harness.layouts.saved().count(), 1);
    assert!(harness.layouts.chosen().unwrap().contains("at night"));

    let name = harness.layouts.chosen().unwrap().to_owned();
    harness.click(delete_id(&name));
    assert_eq!(harness.layouts.saved().count(), 0);
    assert!(harness.menu.open);
}

#[test]
fn panels_close_and_open_and_the_last_one_stays() {
    let mut harness = Harness::open();
    harness.click(panel_id(PanelId::Profiler));
    assert!(!harness.layouts.dock().contains(PanelId::Profiler));
    harness.click(panel_id(PanelId::Profiler));
    assert!(harness.layouts.dock().contains(PanelId::Profiler));
    for panel in PanelId::ALL {
        harness.click(panel_id(panel));
    }
    assert_eq!(harness.layouts.dock().panels().len(), 1);
}

#[test]
fn a_press_elsewhere_keeps_the_typed_name_and_escape_does_not() {
    let mut harness = Harness::open();
    harness.click(SAVE.to_owned());
    let typed = |text: &str| {
        vec![
            UiKeyboardEvent::SelectAll,
            UiKeyboardEvent::Text(text.into()),
        ]
    };
    harness.keys(typed("Lighting"));
    harness.click(panel_id(PanelId::Profiler));
    assert_eq!(harness.layouts.saved().collect::<Vec<_>>(), ["Lighting"]);

    harness.click(rename_id("Lighting"));
    harness.keys(typed("Night"));
    harness.keys(vec![UiKeyboardEvent::Key(UiKey::Escape)]);
    harness.keys(vec![]);
    assert_eq!(harness.layouts.saved().collect::<Vec<_>>(), ["Lighting"]);
}

/// The other editor's layout has the name that this one's gets until the user types one.
#[test]
fn a_typed_name_stays_with_its_layout_when_another_editor_took_the_first_one() {
    let folder = std::env::temp_dir().join(format!("calyx-layouts-{}", uuid::Uuid::new_v4()));
    let open = || LayoutFile::open(Some(folder.clone()));
    let (mut file, layouts) = open();
    let mut harness = Harness::open();
    harness.layouts = layouts;
    let (mut other_file, mut other) = open();
    other.choose("Animation");
    let name = other.save();
    other_file.store(&mut other);

    harness.click(SAVE.to_owned());
    assert_eq!(harness.layouts.chosen(), Some(name.as_str()));
    harness.keys(vec![UiKeyboardEvent::Text("Da".into())]);
    let renamed = file.store(&mut harness.layouts);
    harness.menu.follow(&renamed);
    harness.keys(vec![
        UiKeyboardEvent::Text("y".into()),
        UiKeyboardEvent::Key(UiKey::Enter),
    ]);
    file.store(&mut harness.layouts);

    for mut layouts in [harness.layouts, open().1] {
        assert_eq!(layouts.chosen(), Some("Day"));
        assert_eq!(layouts.saved().collect::<Vec<_>>(), ["Day", name.as_str()]);
        layouts.choose("Day");
        assert_eq!(layouts.dock(), Layouts::default().dock());
        layouts.choose(&name);
        assert_eq!(layouts.dock(), other.dock());
    }
    std::fs::remove_dir_all(folder).unwrap();
}
