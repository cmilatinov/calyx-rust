use calyx_engine::test_support::TestAssets;
use calyx_engine::ui::UiKey;
use uuid::Uuid;

use super::{owner, PanelInspector, COPY_ID, VISIBLE};
use crate::actions::EditorAction;
use crate::commands;
use crate::selection::{Selection, SelectionType};
use crate::ui::test_screen::{empty_project, texts, TestScreen};
use crate::EditorAppState;

/// The inspector with an object "Crate" selected.
struct Fixture {
    screen: TestScreen,
    panel: PanelInspector,
    state: Box<EditorAppState>,
    object: Uuid,
    _project: TestAssets,
}

impl Fixture {
    fn new() -> Self {
        let (project, mut state) = empty_project();
        let object = commands::create_object(&mut state.session, Some("Crate".into()), None);
        let object = state.session.game.scenes.simulation_scene().uuid(object);
        state.session.selection = Selection::from_id(SelectionType::GameObject, object);
        Self {
            screen: TestScreen::new(320.0, 600.0),
            panel: PanelInspector::default(),
            state,
            object,
            _project: project,
        }
    }

    fn name(&self) -> String {
        let scene = self.state.session.game.scenes.simulation_scene();
        scene.name(scene.find(self.object).unwrap())
    }

    fn is_visible(&self) -> bool {
        let scene = self.state.session.game.scenes.simulation_scene();
        scene.is_visible(scene.find(self.object).unwrap())
    }

    fn click(&mut self, id: &str) {
        self.screen.click(&mut self.panel, &mut self.state, id);
    }

    fn undo(&mut self) {
        self.state.session.undo_scene_edit();
    }
}

#[test]
fn the_name_in_the_head_renames_the_object_in_one_undo_step() {
    let mut it = Fixture::new();
    let field = format!("{}/object-name", owner(it.object));
    it.screen
        .type_into(&mut it.panel, &mut it.state, &field, " 2");
    assert_eq!(it.name(), "Crate 2");
    it.screen.key(&mut it.panel, &mut it.state, UiKey::Enter);
    it.undo();
    assert_eq!(it.name(), "Crate");
}

#[test]
fn the_box_in_the_head_hides_and_shows_the_object() {
    let mut it = Fixture::new();
    it.click(VISIBLE);
    assert!(!it.is_visible());
    it.click(VISIBLE);
    assert!(it.is_visible());
    it.undo();
    assert!(!it.is_visible());
}

#[test]
fn the_id_is_copied_and_not_shown() {
    let mut it = Fixture::new();
    it.click(COPY_ID);
    let copied = EditorAction::CopyText(it.object.to_string());
    assert_eq!(it.state.requested_actions, [copied]);

    let frame = it.screen.show(&mut it.panel, &mut it.state);
    let shown = texts(&frame);
    let id = it.object.to_string();
    assert!(!shown.iter().any(|text| *text == id), "{shown:?}");
    assert!(!shown.contains(&"Game Object"), "{shown:?}");
    assert!(shown.contains(&"Transform"), "{shown:?}");
}
