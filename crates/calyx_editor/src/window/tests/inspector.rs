//! The Inspector as a part of the window.

use std::path::PathBuf;

use calyx_engine::assets::animation_graph::{AnimationGraph, AnimationNode};
use calyx_engine::assets::material::{
    Material, MaterialTexture, ShaderVariable, ShaderVariableValue,
};
use calyx_engine::component::{
    Component, ComponentBloom, ComponentCamera, ComponentCameraPath,
    ComponentGlobalPostProcessVolume, ComponentID, ComponentTransform,
};
use calyx_engine::render::Shader;
use calyx_engine::ui::PaintCommand;
use calyx_engine::utils::TypeUuid;
use egui::{pos2, vec2, Event, Modifiers, PointerButton, Pos2};
use uuid::Uuid;

use super::{Test, PICKED};
use crate::commands;
use crate::panel::PanelId;
use crate::selection::{Selection, SelectionType};
use crate::ui::element_rect;

fn button(pos: Pos2, pressed: bool) -> Event {
    button_of(PointerButton::Primary, pos, pressed)
}

fn button_of(button: PointerButton, pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button,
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

    /// Adds a `T` to the selected `object`, as an edit that undo knows.
    fn add<T: Component + Default + TypeUuid>(&mut self, object: Uuid) {
        let scene = self.state.session.game.scenes.current_scene();
        let object = scene.find(object).unwrap();
        commands::add_component(&mut self.state.session, object, T::type_uuid()).unwrap();
        self.pass(vec![]);
        self.pass(vec![]);
    }

    /// Whether `object` has a `T`, and it is enabled.
    fn has<T: Component + TypeUuid>(&self, object: Uuid) -> Option<bool> {
        let scene = self.state.session.game.scenes.current_scene();
        let object = scene.find(object)?;
        scene.read_component::<T, _, _>(object, |_| ())?;
        Some(scene.is_component_enabled::<T>(object))
    }

    /// The names in the menu of the section `head`, which this opens.
    fn open_menu(&mut self, head: &str) -> Vec<String> {
        let at = element_rect(self.frame.as_ref().unwrap(), head).unwrap();
        let at = at.center();
        self.pass(vec![Event::PointerMoved(at)]);
        for pressed in [true, false] {
            self.pass(vec![button_of(PointerButton::Secondary, at, pressed)]);
        }
        self.pass(vec![]);
        let frame = self.frame.as_ref().unwrap();
        let texts = (0..).map_while(|item| {
            let place = element_rect(frame, &format!("{head}:menu:{item}"))?;
            // The menu is painted last, over the fields.
            frame
                .paint_commands
                .iter()
                .rev()
                .find_map(|command| match command {
                    PaintCommand::Text(text)
                        if place.contains(pos2(text.position.x, text.position.y)) =>
                    {
                        Some(text.text.to_string())
                    }
                    _ => None,
                })
        });
        texts.collect()
    }

    /// Picks `item` in the menu of the section `head`.
    fn pick_in_menu(&mut self, head: &str, item: &str) {
        let items = self.open_menu(head);
        let index = items.iter().position(|name| name == item);
        let index = index.unwrap_or_else(|| panic!("no {item} in {items:?}"));
        self.click(&format!("{head}:menu:{index}"));
        self.pass(vec![]);
    }

    /// The sections of `object` that are those of `types`, from the top down.
    fn order(&self, object: Uuid, types: &[Uuid]) -> Vec<Uuid> {
        let frame = self.frame.as_ref().unwrap();
        let top = |id: &Uuid| {
            let head = element_rect(frame, &format!("inspector/{object}/{id}"));
            head.unwrap().top()
        };
        let mut types = types.to_vec();
        types.sort_by(|a, b| top(a).total_cmp(&top(b)));
        types
    }

    /// Drags from `at` over `steps`, one frame each.
    fn drag(&mut self, at: Pos2, steps: &[(f32, f32)]) {
        self.pass(vec![Event::PointerMoved(at)]);
        self.pass(vec![button(at, true)]);
        let mut end = at;
        for (x, y) in steps {
            end = at + vec2(*x, *y);
            self.pass(vec![Event::PointerMoved(end)]);
        }
        self.pass(vec![button(end, false)]);
        self.pass(vec![]);
    }
}

fn head<T: TypeUuid>(object: Uuid) -> String {
    format!("inspector/{object}/{}", T::type_uuid())
}

#[test]
fn a_picked_component_is_added_in_one_undo_step() {
    let mut test = Test::new();
    let object = test.select_added();
    let count = |test: &Test| {
        let scene = test.state.session.game.scenes.current_scene();
        scene.component_types(scene.find(object).unwrap()).len()
    };
    let before = count(&test);
    let components = test.state.session.game.registries.components();
    let types: Vec<_> = components.components().map(|(id, _)| *id).collect();
    test.click(&format!("inspector/{object}/add"));
    test.pass(vec![]);
    let option = |id: &Uuid| format!("inspector/{object}/add:list-option-{id}");
    let frame = test.frame.as_ref().unwrap();
    let offered = types
        .iter()
        .filter_map(|id| Some((id, element_rect(frame, &option(id))?.top())))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    let (offered, _) = offered.expect("the list has a component");
    test.click(&option(offered));
    test.pass(vec![]);
    assert_eq!(count(&test), before + 1);
    assert!(test.shows(&format!("inspector/{object}/{offered}")));
    test.state.session.undo_scene_edit();
    assert_eq!(count(&test), before);
}

#[test]
fn a_component_is_removed_from_its_menu_in_one_undo_step() {
    let mut test = Test::new();
    let object = test.select_added();
    test.add::<ComponentCamera>(object);
    let head = head::<ComponentCamera>(object);
    test.pick_in_menu(&head, "Remove");
    assert_eq!(test.has::<ComponentCamera>(object), None);
    assert!(!test.shows(&head));
    test.state.session.undo_scene_edit();
    assert_eq!(test.has::<ComponentCamera>(object), Some(true));
}

#[test]
fn the_switch_of_a_component_disables_and_enables_it() {
    let mut test = Test::new();
    let object = test.select_added();
    test.add::<ComponentBloom>(object);
    let switch = format!("{}:enabled", head::<ComponentBloom>(object));
    test.click(&switch);
    assert_eq!(test.has::<ComponentBloom>(object), Some(false));
    test.click(&switch);
    assert_eq!(test.has::<ComponentBloom>(object), Some(true));
    test.state.session.undo_scene_edit();
    assert_eq!(test.has::<ComponentBloom>(object), Some(false));
}

#[test]
fn a_component_is_pinned_moved_and_unpinned() {
    let mut test = Test::new();
    let object = test.select_added();
    test.add::<ComponentBloom>(object);
    test.add::<ComponentCamera>(object);
    let [id, transform, bloom, camera] = [
        ComponentID::type_uuid(),
        ComponentTransform::type_uuid(),
        ComponentBloom::type_uuid(),
        ComponentCamera::type_uuid(),
    ];
    let types = [id, transform, bloom, camera];
    let head = head::<ComponentCamera>(object);
    assert_eq!(test.order(object, &types), types);
    test.pick_in_menu(&head, "Pin to top");
    assert_eq!(test.order(object, &types), [id, transform, camera, bloom]);
    test.pick_in_menu(&head, "Move up");
    assert_eq!(test.order(object, &types), [id, camera, transform, bloom]);
    test.pick_in_menu(&head, "Move down");
    assert_eq!(test.order(object, &types), [id, transform, camera, bloom]);
    test.pick_in_menu(&head, "Unpin");
    assert_eq!(test.order(object, &types), types);
}

#[test]
fn a_section_closes_and_opens() {
    let mut test = Test::new();
    let object = test.select_added();
    let head = head::<ComponentTransform>(object);
    let field = format!("{head}/Position-x");
    assert!(test.shows(&field));
    test.click(&head);
    test.pass(vec![]);
    assert!(!test.shows(&field));
    test.click(&head);
    test.pass(vec![]);
    assert!(test.shows(&field));
}

#[test]
fn a_transform_is_reset_from_its_menu_in_one_undo_step() {
    let mut test = Test::new();
    let object = test.select_added();
    let head = head::<ComponentTransform>(object);
    let at = element_rect(test.frame.as_ref().unwrap(), &format!("{head}/Position-x"));
    test.drag(at.unwrap().center(), &[(10.0, 0.0), (30.0, 0.0)]);
    let dragged = test.x(object);
    assert!(dragged > 0.0);
    test.pick_in_menu(&head, "Reset");
    assert_eq!(test.x(object), 0.0);
    test.state.session.undo_scene_edit();
    assert_eq!(test.x(object), dragged);
}

#[test]
fn create_profile_moves_the_effects_of_a_volume_into_the_chosen_file() {
    let mut test = Test::new();
    let object = test.select_added();
    test.add::<ComponentGlobalPostProcessVolume>(object);
    test.add::<ComponentBloom>(object);
    let file = test.root.file("look.cxpostfx");
    PICKED.set(Some(file.clone()));
    // Closed, so that the button is in view.
    test.click(&head::<ComponentTransform>(object));
    test.click("inspector/create-profile");
    assert!(file.exists());
    assert_eq!(test.has::<ComponentBloom>(object), None);
    test.state.session.undo_scene_edit();
    assert_eq!(test.has::<ComponentBloom>(object), Some(true));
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
    test.drag(at.center(), &[(10.0, 0.0), (20.0, 0.0), (30.0, 0.0)]);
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

#[test]
fn an_asset_shows_its_fields_or_only_its_name() {
    let mut test = Test::new();
    let graph = test.asset(&test.root.file("walk.cxanim"));
    test.select(SelectionType::Asset, graph);
    assert!(test.shows(&format!("inspector/{graph}/Start Node")));
    let prefab = test.asset(&test.root.file("crate.cxprefab"));
    test.select(SelectionType::Asset, prefab);
    assert!(!test.shows(&format!("inspector/{graph}/Start Node")));
    assert!(test.reads("crate"));
}

#[test]
fn a_texture_is_set_to_repeat_or_clamp() {
    let mut test = Test::new();
    let file = test.root.file("tile.png");
    image::RgbaImage::new(2, 2).save(&file).unwrap();
    let registries = test.state.session.game.registries.clone();
    let id = registries.assets().register_file(&file).unwrap();
    let saved = || std::fs::read_to_string(file.with_extension("meta")).unwrap();
    test.select(SelectionType::Asset, id);
    assert!(test.reads("Wrap") && test.reads("Clamp"));
    let wrap = format!("inspector/{id}/wrap");
    for (option, name, repeats) in [(1, "Repeat", true), (0, "Clamp", false)] {
        test.click(&wrap);
        test.click(&format!("{wrap}:list-option-{option}"));
        test.pass(vec![]);
        assert!(test.reads(name));
        assert_eq!(saved().contains(r#""repeat": true"#), repeats);
    }
}

#[test]
fn an_edited_asset_is_saved_from_its_menu() {
    let mut test = Test::new();
    let file = test.root.file("walk.cxanim");
    let graph = test.asset(&file);
    let saved = || std::fs::read_to_string(&file).unwrap();
    test.select(SelectionType::Asset, graph);
    test.click(&format!("inspector/{graph}/parameters:add"));
    assert!(!saved().contains("Untitled Parameter"));
    test.click("inspector/more");
    test.click("inspector/save");
    assert!(saved().contains("Untitled Parameter"));
}

#[test]
fn a_selected_state_of_an_animation_graph_shows_its_fields() {
    let mut test = Test::new();
    let id = test.asset(&test.root.file("walk.cxanim"));
    let node = AnimationNode {
        id: Uuid::new_v4(),
        name: "Idle".into(),
        motion: Default::default(),
        position: Default::default(),
    };
    let node_id = node.id;
    let assets = test.state.session.game.registries.assets();
    let graph = assets.load_by_id::<AnimationGraph>(id).unwrap();
    graph.write().add_node(node);
    test.select(SelectionType::AnimationNode(id), node_id);
    assert!(test.shows(&format!("inspector/{node_id}/Name")));
}

/// The editor with an edit of a material that is not written yet, its file and the text of
/// the file.
fn edited_material() -> (Test, PathBuf, String) {
    let mut test = Test::new();
    let file = test.root.file("paint.cxmat");
    let registries = test.state.session.game.registries.clone();
    let assets = registries.assets();
    let shader = assets.load::<Shader>("engine/shaders/mesh/pbr").unwrap();
    let mut material = Material::from_shader(&registries, shader);
    let texture = |it: &&mut ShaderVariable| matches!(&it.value, ShaderVariableValue::Texture2D(it) if matches!(it, MaterialTexture::Color(_)));
    let texture = material.variables.iter_mut().find(texture).unwrap();
    let (group, binding) = (texture.group, texture.binding);
    let offset = texture.offset.unwrap_or_default();
    let material = serde_json::to_string_pretty(&material).unwrap();
    std::fs::write(&file, material).unwrap();
    let id = assets.register_file(&file).unwrap();
    let before = std::fs::read_to_string(&file).unwrap();

    test.select(SelectionType::Asset, id);
    let source = format!("inspector/{id}/{group}.{binding}.{offset}/source");
    test.click(&source);
    test.click(&format!("{source}:list-option-1"));
    test.pass(vec![]);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    (test, file, before)
}

/// A material is written without Save: when the user selects something else, if not
/// before.
#[test]
fn an_edited_material_saves_itself_also_while_the_inspector_is_closed() {
    for closed in [false, true] {
        let (mut test, file, before) = edited_material();
        if closed {
            test.state.view.layouts.close(PanelId::Inspector);
            test.pass(vec![]);
            assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
        }
        let other = test.asset(&test.root.file("walk.cxanim"));
        test.select(SelectionType::Asset, other);
        assert_ne!(std::fs::read_to_string(&file).unwrap(), before);
    }
}

#[test]
fn an_edited_material_is_saved_when_the_editor_closes() {
    let (mut test, file, before) = edited_material();
    test.window.save_edits(&test.state);
    assert_ne!(std::fs::read_to_string(&file).unwrap(), before);
}

#[test]
fn an_object_of_the_tree_dropped_on_a_reference_sets_it() {
    let mut test = Test::new();
    let [camera, other, last] = ["Camera", "Other", "Last"].map(|name| {
        let session = &mut test.state.session;
        let object = commands::create_object(session, Some(name.into()), None);
        session.game.scenes.current_scene().uuid(object)
    });
    test.select(SelectionType::GameObject, camera);
    test.add::<ComponentCameraPath>(camera);
    let field = format!("{}/path", head::<ComponentCameraPath>(camera));
    let target = |test: &Test| {
        let scene = test.state.session.game.scenes.current_scene();
        let camera = scene.find(camera).unwrap();
        let read = |it: &ComponentCameraPath| it.path.id();
        scene.read_component(camera, read).unwrap()
    };
    let drag = |test: &mut Test, object: Uuid| {
        let frame = test.frame.as_ref().unwrap();
        let place = |id: &str| element_rect(frame, id).unwrap().center();
        let from = place(&format!("objects/row/{object}"));
        let way = place(&field) - from;
        test.drag(from, &[(6.0, 0.0), (way.x / 2.0, way.y), (way.x, way.y)]);
    };

    drag(&mut test, other);
    assert_eq!(target(&test), other);
    test.state.session.undo_scene_edit();
    assert_eq!(target(&test), Uuid::nil());

    // A selected row takes all selected with it, of which a field takes the main one.
    let selected = [camera, last, other];
    test.state.session.selection =
        Selection::from_iter(SelectionType::GameObject, selected.into_iter());
    test.pass(vec![]);
    drag(&mut test, other);
    assert_eq!(target(&test), camera);
    assert!(test
        .state
        .session
        .selection
        .contains(SelectionType::GameObject, last));
}
