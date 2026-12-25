//! The Inspector as a part of the window.

use calyx_engine::component::ComponentTransform;
use calyx_engine::utils::TypeUuid;
use egui::{vec2, Event, Modifiers, PointerButton, Pos2};
use uuid::Uuid;

use super::Test;
use crate::selection::{Selection, SelectionType};
use crate::ui::element_rect;

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

impl Test {
    /// Adds an object to the scene and selects it.
    fn select_added(&mut self) -> Uuid {
        self.edit();
        let scene = self.state.session.game.scenes.current_scene();
        let added = scene
            .objects()
            .find(|object| scene.name(*object) == "Added");
        let added = scene.uuid(added.unwrap());
        self.select(SelectionType::GameObject, added);
        added
    }

    fn select(&mut self, kind: SelectionType, id: Uuid) {
        self.state.session.selection = Selection::from_id(kind, id);
        self.pass(vec![]);
        self.pass(vec![]);
    }

    fn x(&self, object: Uuid) -> f32 {
        let scene = self.state.session.game.scenes.current_scene();
        let object = scene.find(object).unwrap();
        let read = |it: &ComponentTransform| it.transform.position.x;
        scene
            .read_component::<ComponentTransform, _, _>(object, read)
            .unwrap()
    }
}

#[test]
fn a_drag_of_a_number_is_one_undo_step() {
    let mut test = Test::new();
    let object = test.select_added();
    let id = format!(
        "inspector/{object}/{}/Position-x",
        ComponentTransform::type_uuid()
    );
    let at = element_rect(test.frame.as_ref().unwrap(), &id).unwrap();
    let at = at.center();
    test.pass(vec![Event::PointerMoved(at)]);
    test.pass(vec![button(at, true)]);
    for x in [10.0, 20.0, 30.0] {
        test.pass(vec![Event::PointerMoved(at + vec2(x, 0.0))]);
    }
    test.pass(vec![button(at + vec2(30.0, 0.0), false)]);
    test.pass(vec![]);
    let dragged = test.x(object);
    assert!(dragged > 0.0);

    test.state.session.undo_scene_edit();
    assert_eq!(test.x(object), 0.0);
    test.state.session.redo_scene_edit();
    assert_eq!(test.x(object), dragged);
    test.state.session.undo_scene_edit();
    test.state.session.undo_scene_edit();
    let scene = test.state.session.game.scenes.current_scene();
    assert!(
        scene.find(object).is_none(),
        "the step before added the object"
    );
}

/// Egui draws the inspector of an asset in a place that the screen leaves to it.
#[test]
fn an_asset_leaves_the_inspector_to_egui() {
    let mut test = Test::new();
    test.select_added();
    assert!(!test.shows("inspector/egui"));
    let prefab = test.asset(&test.root.file("crate.cxprefab"));
    test.select(SelectionType::Asset, prefab);
    assert!(test.shows("inspector/egui"));
}
