use std::cell::{Cell, RefCell};

use calyx_engine::component::{
    Component, ComponentBone, ComponentCamera, ComponentFoliage, ComponentOutline,
    ComponentParticleSystem, ComponentPointLight, ComponentRigidBody, ComponentSpotLight,
    ComponentTonemap, ComponentTransform, OutlineStyle, ParticleEmission, TonemappingPreset,
};
use calyx_engine::math::{Curve, ScalarValue};
use calyx_engine::reflect::type_registry::TypeRegistry;
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::ui::{UiKey, UiPoint, UiSize};
use calyx_engine::utils::TypeUuid;
use nalgebra_glm::Vec2;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{edit_list, ComponentInspector, ComponentResponse};
use crate::reflect_ui::edit_tracker::{ComponentKey, InspectorEditTracker};
use crate::reflect_ui::inspector_ui::{ElementEdit, InspectorUi};
use crate::reflect_ui::pinned_components::{PinEdit, PinState};
use crate::reflect_ui::slot::Slot;
use crate::reflect_ui::test_harness::{any_changed, assert_drag, combined, InspectorHarness};
use crate::reflect_ui::type_inspector::{InspectorContext, InspectorResponse};
use crate::scene_history::{InspectorValueEdit, SceneHistory, SceneHistoryRestore};

const RIGHT: (f32, f32) = (40.0, 0.0);

#[derive(Default, Debug, PartialEq, TypeUuid, Reflect, Serialize, Deserialize)]
#[uuid = "0d6f3b2a-9c4e-4a71-b58d-3e2f7a1c9d64"]
struct ListHolder {
    values: Vec<f32>,
}

#[derive(Default, TypeUuid, Reflect)]
#[uuid = "4b0c8e1d-2f7a-4c39-9e65-a1d3b7f02c58"]
struct GroupedHolder {
    first: bool,
    #[reflect_attr(group = "Physics")]
    mass: bool,
    middle: bool,
    #[reflect_attr(group = "Render")]
    color: bool,
    #[reflect_attr(group = "Physics")]
    drag: bool,
    last: bool,
}

#[derive(Default, TypeUuid, Reflect)]
#[uuid = "9e2d5c47-0a6b-4f18-b3c2-6d84e1f7a093"]
struct NestedGroups {
    inner: GroupedHolder,
}

/// Shows the fields of `value` one by one.
fn fields<'a, T: Reflect + TypeUuid>(
    h: &mut InspectorHarness,
    value: &'a mut T,
) -> impl FnMut(&mut InspectorUi, &InspectorContext) + 'a {
    h.type_info = T::type_uuid();
    let registry = h.inspector_registry();
    move |ui, ctx| {
        let mut value = Slot::Edited(value.as_reflect_mut());
        ComponentInspector::new(&registry).show_fields(ui, ctx, &mut value);
    }
}

/// Shows `value` as a section. `respond` gets what the user did to it.
fn section<'a, T: Reflect + TypeUuid>(
    h: &mut InspectorHarness,
    value: &'a mut T,
    pin: Option<PinState>,
    enabled: impl Fn() -> Option<bool> + 'a,
    mut respond: impl FnMut(ComponentResponse) + 'a,
) -> impl FnMut(&mut InspectorUi, &InspectorContext) + 'a {
    h.type_info = T::type_uuid();
    let registry = h.inspector_registry();
    move |ui, ctx| {
        let mut value = Slot::Edited(value.as_reflect_mut());
        let inspector = ComponentInspector::new(&registry);
        let response = inspector.show(ui, ctx, &mut value, pin, enabled());
        ui.report(response.edit);
        if ui.frame().is_some() {
            respond(response);
        }
    }
}

/// The id of the section of a `T`.
fn head<T: TypeUuid>() -> String {
    format!("/{}", T::type_uuid())
}

/// The edits `responses` make to a value, each committed through the edit tracker as the
/// inspector panel does.
struct Tracked {
    tracker: InspectorEditTracker,
    key: ComponentKey,
    history: SceneHistory,
    steps: usize,
}

impl Tracked {
    fn new<T: Serialize + TypeUuid>(value: &T) -> Self {
        let key = ComponentKey {
            game_object: Uuid::nil(),
            component: T::type_uuid(),
        };
        let mut tracker = InspectorEditTracker::default();
        tracker.set_baseline(key, serde_json::to_value(value).ok());
        Self {
            tracker,
            key,
            history: SceneHistory::default(),
            steps: 0,
        }
    }

    fn report<T: Serialize>(&mut self, value: &T, response: InspectorResponse) {
        if !self.tracker.report(self.key, response) {
            return;
        }
        let current = serde_json::to_value(value).ok();
        if let Some(commit) = self.tracker.commit(self.key, current) {
            self.steps += 1;
            assert!(self.history.push_inspector_value(InspectorValueEdit {
                label: "Edit".into(),
                game_object: commit.key.game_object,
                component: commit.key.component,
                changes: commit.changes,
            }));
        }
    }
}

fn restore<T: Serialize + for<'a> Deserialize<'a>>(
    value: &mut T,
    restore: Option<SceneHistoryRestore>,
) {
    let Some(SceneHistoryRestore::InspectorValue { values, .. }) = restore else {
        panic!("expected an inspector value restore");
    };
    let mut serialized = serde_json::to_value(&*value).unwrap();
    for (path, value) in values {
        assert!(crate::set_json_value(&mut serialized, &path, value));
    }
    *value = serde_json::from_value(serialized).unwrap();
}

/// Shows `holder` with every edit going through `tracked`.
fn tracked_fields<'a, T: Reflect + TypeUuid + Serialize>(
    h: &mut InspectorHarness,
    holder: &'a RefCell<T>,
    tracked: &'a RefCell<Tracked>,
) -> impl FnMut(&mut InspectorUi, &InspectorContext) + 'a {
    h.type_info = T::type_uuid();
    let registry = h.inspector_registry();
    move |ui, ctx| {
        let mut holder = holder.borrow_mut();
        let mut value = Slot::Edited(holder.as_reflect_mut());
        ComponentInspector::new(&registry).show_fields(ui, ctx, &mut value);
        let response = ui.take_response();
        ui.report(response);
        tracked.borrow_mut().report(&*holder, response);
    }
}

/// Types `text` into the number field `id`.
fn type_number(
    h: &mut InspectorHarness,
    id: &str,
    text: &str,
    show: &mut dyn FnMut(&mut InspectorUi, &InspectorContext),
) {
    h.click(id, show);
    h.type_text(text, show);
    h.press_key(UiKey::Enter, show);
}

#[test]
fn each_part_of_a_vector_follows_the_attributes_of_its_field() {
    let mut h = InspectorHarness::new();
    let mut foliage = ComponentFoliage {
        scale_range: Vec2::new(1.0, -2.0),
        ..Default::default()
    };
    let mut show = fields(&mut h, &mut foliage);
    h.idle(3, &mut show);
    // The value out of range stays while the other part changes.
    h.drag("/scale_range-x", RIGHT, &mut show);
    h.click("/scale_range-y", &mut show);
    h.blur(&mut show);
    drop(show);
    let x = foliage.scale_range.x;
    assert!(x > 1.0 && x < 1.5, "a step of 0.01 gave {x}");
    assert_eq!(foliage.scale_range.y, -2.0);

    let mut show = fields(&mut h, &mut foliage);
    h.drag("/scale_range-x", (-400.0, 0.0), &mut show);
    type_number(&mut h, "/scale_range-y", "-5", &mut show);
    drop(show);
    assert_eq!(foliage.scale_range, Vec2::new(0.001, 0.001));
}

#[test]
fn a_number_shows_the_unit_that_its_field_names() {
    let mut light = ComponentSpotLight {
        outer_angle: 30.0,
        ..Default::default()
    };
    let mut h = InspectorHarness::new();
    let mut show = fields(&mut h, &mut light);
    h.idle(3, &mut show);
    assert!(h.texts().contains(&"30°".to_string()), "{:?}", h.texts());
}

#[test]
fn the_values_of_a_curve_and_a_gravity_scale_follow_their_fields() {
    let mut h = InspectorHarness::new();
    let mut emission = ParticleEmission {
        rate: ScalarValue::Curve(Curve::linear(1.0, 0.5)),
        ..Default::default()
    };
    let mut show = fields(&mut h, &mut emission);
    h.idle(3, &mut show);
    let graph = h.rect("/rate:graph");
    // The last key, at half the height, goes far below 0.
    let key = UiPoint::new(graph.max.x - 4.0, graph.center().y);
    let steps = [(0.0, 20.0), (0.0, 200.0)];
    h.drag_through(key, &steps, &mut show);
    drop(show);
    let ScalarValue::Curve(curve) = &emission.rate else {
        panic!("the rate should be a curve");
    };
    assert_eq!(curve.keys[1].value, 0.0);

    let mut body = ComponentRigidBody::default();
    let mut show = section(&mut h, &mut body, None, || None, |_| {});
    h.idle(3, &mut show);
    let id = format!("{}/Gravity Scale", head::<ComponentRigidBody>());
    type_number(&mut h, &id, "-1", &mut show);
    drop(show);
    assert_eq!(body.gravity_scale, 0.0);
}

#[test]
fn list_edits_round_trip_through_inspector_history() {
    let mut h = InspectorHarness::new();
    let holder = RefCell::new(ListHolder {
        values: vec![1.0, 2.0],
    });
    let tracked = RefCell::new(Tracked::new(&*holder.borrow()));
    let mut show = tracked_fields(&mut h, &holder, &tracked);
    let values = || holder.borrow().values.clone();

    h.idle(3, &mut show);
    h.click("/values:add", &mut show);
    assert_eq!(values(), [1.0, 2.0, 0.0]);
    assert_drag(&h.drag("/values/2", RIGHT, &mut show));
    let edited = values()[2];
    assert_ne!(edited, 0.0);
    h.click("/values/0:remove", &mut show);
    assert_eq!(values(), [2.0, edited]);
    assert_eq!(tracked.borrow().steps, 3);

    let undo = || {
        restore(
            &mut *holder.borrow_mut(),
            tracked.borrow_mut().history.undo(),
        )
    };
    undo();
    assert_eq!(values(), [1.0, 2.0, edited]);
    undo();
    assert_eq!(values(), [1.0, 2.0, 0.0]);
    undo();
    assert_eq!(values(), [1.0, 2.0]);
    assert!(!tracked.borrow().history.can_undo());
    for _ in 0..3 {
        restore(
            &mut *holder.borrow_mut(),
            tracked.borrow_mut().history.redo(),
        );
    }
    assert_eq!(values(), [2.0, edited]);
}

/// The user drags an element by its name. The move shifts every element between its
/// ends, all in one step.
#[test]
fn dragging_an_element_by_its_name_moves_it_in_one_undo_step() {
    let mut h = InspectorHarness::new();
    let holder = RefCell::new(ListHolder {
        values: vec![1.0, 2.0, 3.0],
    });
    let tracked = RefCell::new(Tracked::new(&*holder.borrow()));
    let mut show = tracked_fields(&mut h, &holder, &tracked);

    h.idle(3, &mut show);
    let mut drag = |from: usize, to: usize, share: f32| {
        let start = h.center(&format!("/values/{from}:name"));
        let end = h.rect(&format!("/values/{to}:element"));
        let end = end.min.y + end.height() * share - start.y;
        h.drag_through(
            start,
            &[(0.0, end / 2.0), (0.0, end), (0.0, end)],
            &mut show,
        );
    };
    drag(0, 2, 0.9);
    assert_eq!(holder.borrow().values, [2.0, 3.0, 1.0]);
    assert_eq!(tracked.borrow().steps, 1);
    // Next to itself it stays where it is.
    drag(1, 0, 0.9);
    assert_eq!(tracked.borrow().steps, 1);
    drag(2, 0, 0.1);
    assert_eq!(holder.borrow().values, [1.0, 2.0, 3.0]);

    restore(
        &mut *holder.borrow_mut(),
        tracked.borrow_mut().history.undo(),
    );
    assert_eq!(holder.borrow().values, [2.0, 3.0, 1.0]);
}

#[test]
fn a_list_reports_element_edits() {
    let mut h = InspectorHarness::new();
    let mut holder = ListHolder {
        values: vec![1.0, 2.0],
    };
    let mut show = fields(&mut h, &mut holder);

    let idle = h.idle(3, &mut show);
    assert!(idle.iter().all(InspectorResponse::is_none), "{idle:?}");
    assert_drag(&h.drag("/values/0", RIGHT, &mut show));
    assert!(!any_changed(&h.idle(2, &mut show)));
    drop(show);
    assert_ne!(holder.values[0], 1.0);
    assert_eq!(holder.values.len(), 2);
}

#[test]
fn a_list_takes_edits_in_its_range_only() {
    let registry = TypeRegistry::new();
    let default = registry.trait_meta(f32::type_uuid());
    let mut values = vec![1.0f32, 2.0];
    let mut edit = |edit, default| {
        let list = values.as_reflect_mut().as_list_mut().unwrap();
        edit_list(list, edit, default)
    };
    assert!(edit(ElementEdit::Add, default));
    assert!(edit(ElementEdit::Move { from: 2, to: 0 }, default));
    assert!(edit(ElementEdit::Remove(1), default));
    assert!(!edit(ElementEdit::Remove(9), default));
    assert!(!edit(ElementEdit::Move { from: 0, to: 9 }, default));
    // Without a default for its elements it cannot grow.
    assert!(!edit(ElementEdit::Add, None));
    assert_eq!(values, [0.0, 2.0]);
}

#[derive(Default, TypeUuid, Reflect)]
#[uuid = "c1a7e90b-53d2-4e6f-8b14-7f20d95ac3e8"]
struct NestedLists {
    rows: Vec<Vec<f32>>,
}

#[test]
fn nested_lists_show_as_lists_with_ids_of_their_own() {
    let mut h = InspectorHarness::new();
    let mut nested = NestedLists {
        rows: vec![vec![1.0], vec![2.0, 3.0]],
    };
    let mut show = fields(&mut h, &mut nested);
    h.idle(3, &mut show);
    for id in ["/rows/0/0", "/rows/1/0", "/rows/1/1"] {
        assert!(h.shows(id), "{id}");
    }
    assert_drag(&h.drag("/rows/1/0", RIGHT, &mut show));
    drop(show);
    assert_eq!(nested.rows[0], [1.0]);
    assert_ne!(nested.rows[1][0], 2.0);
}

#[test]
fn grouped_fields_are_in_sections_that_close() {
    let mut h = InspectorHarness::new();
    let mut holder = GroupedHolder::default();
    let mut show = fields(&mut h, &mut holder);

    h.idle(3, &mut show);
    // Each group sits at its first field, ungrouped fields where declared.
    assert_eq!(
        h.texts(),
        ["First", "Physics", "Mass", "Drag", "Middle", "Render", "Color", "Last"]
    );

    h.click("/group:Physics:fold", &mut show);
    assert_eq!(
        h.texts(),
        ["First", "Physics", "Middle", "Render", "Color", "Last"]
    );
    h.click("/group:Physics:fold", &mut show);
    assert!(h.shows("/mass"));
}

#[test]
fn nested_struct_fields_show_their_groups() {
    let mut h = InspectorHarness::new();
    let mut nested = NestedGroups::default();
    let mut show = fields(&mut h, &mut nested);

    h.idle(3, &mut show);
    assert_eq!(
        h.texts(),
        ["Inner", "First", "Physics", "Mass", "Drag", "Middle", "Render", "Color", "Last"]
    );
}

#[test]
fn a_component_without_a_type_inspector_reports_edits_of_its_fields() {
    let mut h = InspectorHarness::new();
    let mut camera = ComponentCamera::default();
    let before = serde_json::to_value(&camera).unwrap();
    let pin = Some(PinState::default());
    let respond = |response: ComponentResponse| assert!(!response.remove);
    let mut show = section(&mut h, &mut camera, pin, || None, respond);

    let idle = h.idle(3, &mut show);
    assert!(idle.iter().all(|r| r.is_none()), "{idle:?}");
    let fov = format!("{}/fov", head::<ComponentCamera>());
    assert_drag(&h.drag(&fov, RIGHT, &mut show));
    assert!(!any_changed(&h.idle(2, &mut show)));
    drop(show);

    let after = serde_json::to_value(&camera).unwrap();
    let numbers_changed = ["fov", "near_plane", "far_plane"]
        .iter()
        .filter(|field| before[**field] != after[**field])
        .count();
    assert_eq!(numbers_changed, 1, "{before} -> {after}");
}

#[test]
fn the_switch_of_a_section_does_not_close_it() {
    let mut h = InspectorHarness::new();
    let enabled = Cell::new(true);
    let toggles = Cell::new(0);
    let mut camera = ComponentCamera::default();
    let respond = |response: ComponentResponse| {
        if let Some(state) = response.enabled {
            enabled.set(state);
            toggles.set(toggles.get() + 1);
        }
    };
    let pin = Some(PinState::default());
    let mut show = section(&mut h, &mut camera, pin, || Some(enabled.get()), respond);
    let head = head::<ComponentCamera>();

    h.idle(3, &mut show);
    for (state, count) in [(false, 1), (true, 2)] {
        h.click(&format!("{head}:enabled"), &mut show);
        assert_eq!((enabled.get(), toggles.get()), (state, count));
        assert!(h.shows(&format!("{head}/fov")), "the section stays open");
    }
    h.click(&head, &mut show);
    assert!(!h.shows(&format!("{head}/fov")), "the head closes it");
}

#[test]
fn the_switch_of_a_section_fits_its_head() {
    let mut h = InspectorHarness::new();
    let mut camera = ComponentCamera::default();
    let mut show = section(&mut h, &mut camera, None, || Some(true), |_| {});
    h.idle(3, &mut show);
    let head = head::<ComponentCamera>();
    let (switch, head) = (h.rect(&format!("{head}:enabled")), h.rect(&head));
    assert!((switch.center().y - head.center().y).abs() < 0.5);
    assert!(head.contains(switch.min) && head.contains(switch.max));
}

#[test]
fn a_disabled_component_cannot_be_edited() {
    let mut h = InspectorHarness::new();
    let mut camera = ComponentCamera::default();
    let respond = |response: ComponentResponse| assert_eq!(response.enabled, None);
    let mut show = section(&mut h, &mut camera, None, || Some(false), respond);
    h.idle(3, &mut show);
    // The fields still show.
    let fov = format!("{}/fov", head::<ComponentCamera>());
    let drag = h.drag(&fov, RIGHT, &mut show);
    assert!(combined(&drag).is_none(), "{drag:?}");
    drop(show);
    assert_eq!(camera.fov, ComponentCamera::default().fov);
}

/// The inspector panel passes an enabled state only for a component type
/// that opts in to disabling, so a bone's section, pinned or not, has no
/// switch, while a point light's, which opts in, has one.
#[test]
fn only_components_that_can_be_disabled_have_a_switch() {
    for pinned in [false, true] {
        assert!(!has_switch::<ComponentBone>(pinned));
        assert!(has_switch::<ComponentPointLight>(pinned));
    }
}

fn has_switch<T: Component + Default + TypeUuid>(pinned: bool) -> bool {
    let mut h = InspectorHarness::new();
    let mut component = T::default();
    let enabled = component.can_disable().then_some(true);
    let pin = Some(PinState {
        pinned,
        ..PinState::default()
    });
    let mut show = section(&mut h, &mut component, pin, move || enabled, |_| {});
    h.idle(3, &mut show);
    h.shows(&format!("{}:enabled", head::<T>()))
}

/// Right-clicks the head of a `T` and returns its menu, with what a click on each item
/// asked for.
fn menu<T: Reflect + Default + TypeUuid>(pin: PinState) -> Vec<(String, ComponentResponse)> {
    let mut h = InspectorHarness::new();
    let mut value = T::default();
    let asked = Cell::new(ComponentResponse::default());
    let respond = |response: ComponentResponse| {
        if response != ComponentResponse::default() {
            asked.set(response);
        }
    };
    let mut show = section(&mut h, &mut value, Some(pin), || None, respond);
    h.idle(3, &mut show);
    let head = head::<T>();
    let mut items = Vec::new();
    loop {
        h.right_click_at(h.center(&head), &mut show);
        let item = format!("{head}:menu:{}", items.len());
        if !h.shows(&item) {
            return items;
        }
        let name = h.text_of(&item);
        h.click(&item, &mut show);
        assert!(!h.shows(&item), "a pick closes the menu");
        items.push((name, asked.take()));
    }
}

#[test]
fn the_menu_of_a_section_pins_moves_and_removes_a_component() {
    let pin = |edit| ComponentResponse {
        pin: Some(edit),
        ..Default::default()
    };
    let remove = ComponentResponse {
        remove: true,
        ..Default::default()
    };
    let unpinned = menu::<ComponentCamera>(PinState::default());
    let expected = [("Pin to top", pin(PinEdit::Pin)), ("Remove", remove)];
    assert_eq!(unpinned, expected.map(|(name, it)| (name.to_owned(), it)));

    let pinned = menu::<ComponentCamera>(PinState {
        pinned: true,
        can_move_up: true,
        can_move_down: true,
    });
    let expected = [
        ("Unpin", pin(PinEdit::Unpin)),
        ("Move up", pin(PinEdit::MoveUp)),
        ("Move down", pin(PinEdit::MoveDown)),
        ("Remove", remove),
    ];
    assert_eq!(pinned, expected.map(|(name, it)| (name.to_owned(), it)));
}

#[test]
fn the_menu_of_a_transform_resets_it_and_does_not_remove_it() {
    let items = menu::<ComponentTransform>(PinState::default());
    let names: Vec<_> = items.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["Pin to top", "Reset"]);
    assert_eq!(items[1].1.edit, InspectorResponse::CHANGED);

    let mut h = InspectorHarness::new();
    let mut value = ComponentTransform::default();
    value.transform.position.x = 3.0;
    let mut show = section(
        &mut h,
        &mut value,
        Some(PinState::default()),
        || None,
        |_| {},
    );
    h.idle(3, &mut show);
    let head = head::<ComponentTransform>();
    h.right_click_at(h.center(&head), &mut show);
    h.click(&format!("{head}:menu:1"), &mut show);
    drop(show);
    assert_eq!(value.transform.position.x, 0.0);
}

/// Where the second key of the graph `id` is, for a line of the default size curve.
fn end_key(h: &InspectorHarness, id: &str, curve: &Curve) -> UiPoint {
    let rect = h.rect(id);
    let key = curve.keys[1];
    let (low, high) = curve.value_range().unwrap();
    let (low, high) = if high - low < 1.0 {
        (low.min(0.0), high.max(1.0))
    } else {
        (low, high)
    };
    let share = (key.value - low) / (high - low);
    let share = (share + 0.1) / 1.2;
    let (width, height) = (rect.width() - 8.0, rect.height() - 8.0);
    UiPoint::new(
        rect.min.x + 4.0 + key.time * width,
        rect.max.y - 4.0 - share * height,
    )
}

/// The particle system's size module shows its curve in the curve editor,
/// and dragging a key edits only the size curve.
#[test]
fn particle_size_curve_edits_in_the_curve_editor() {
    let mut h = InspectorHarness::new();
    let mut system = ComponentParticleSystem::default();
    let before = system.size.clone();
    let ScalarValue::Curve(curve) = before.size.clone() else {
        panic!("the default size should be a curve");
    };
    let mut show = fields(&mut h, &mut system);

    h.idle(3, &mut show);
    let key = end_key(&h, "/size/size:graph", &curve);
    let steps = [(-40.0, -5.0), (-80.0, -10.0), (-120.0, -20.0)];
    assert_drag(&h.drag_through(key, &steps, &mut show));
    drop(show);
    assert_ne!(system.size, before);
    assert!(matches!(system.size.size, ScalarValue::Curve(_)));
    assert_eq!(system.color, ComponentParticleSystem::default().color);
}

/// A setting's form is picked from its list, one change each, and each
/// form starts from the numbers of the last and shows its own editor.
#[test]
fn a_scalar_value_switches_between_its_forms() {
    let mut h = InspectorHarness::new();
    let mut system = ComponentParticleSystem::default();
    system.lifetime = ScalarValue::RandomBetween { min: 0.5, max: 2.0 };
    let system = RefCell::new(system);
    let tracked = RefCell::new(Tracked::new(&*system.borrow()));
    let mut show = tracked_fields(&mut h, &system, &tracked);
    h.idle(3, &mut show);
    let lifetime = ["", "/emission", "/main", "/spawn"]
        .map(|module| format!("{module}/lifetime"))
        .into_iter()
        .find(|id| h.shows(id))
        .expect("the lifetime should show");
    let part = |name: &str| format!("{lifetime}{name}");
    let mut pick = |h: &mut InspectorHarness, from: &str, to: usize| {
        assert_eq!(h.text_of(&lifetime), from);
        let picked = h.pick(&lifetime, &to.to_string(), &mut show);
        assert_eq!(picked.iter().filter(|r| r.changed).count(), 1);
    };

    assert!(h.shows(&part("/Max")) && !h.shows(&part(":graph")));
    pick(&mut h, "Random Between", 2);
    let line = ScalarValue::Curve(Curve::linear(0.5, 2.0));
    assert_eq!(system.borrow().lifetime, line);
    assert!(!h.shows(&part("/Max")) && h.shows(&part(":graph")));

    pick(&mut h, "Curve", 1);
    let between = ScalarValue::RandomBetween { min: 0.5, max: 2.0 };
    assert_eq!(system.borrow().lifetime, between);
    pick(&mut h, "Random Between", 0);
    assert_eq!(system.borrow().lifetime, ScalarValue::Constant(0.5));
    assert_eq!(tracked.borrow().steps, 3);
}

/// The particle system's color module shows one gradient strip, and
/// dragging one of its keys or clicking the strip to add one edits only
/// the color.
#[test]
fn particle_color_edits_in_the_gradient_editor() {
    let mut h = InspectorHarness::new();
    let mut system = ComponentParticleSystem::default();
    let defaults = ComponentParticleSystem::default();
    let mut show = fields(&mut h, &mut system);

    h.idle(3, &mut show);
    let strip = h.rect("/color/gradient:strip");
    let marker = UiPoint::new(strip.max.x - 5.0, strip.max.y - 4.0);
    let steps = [(-30.0, 0.0), (-80.0, 0.0)];
    assert_drag(&h.drag_through(marker, &steps, &mut show));
    let middle = UiPoint::new(strip.center().x, strip.min.y + 5.0);
    let add = h.click_at(middle, &mut show);
    assert_eq!(add.iter().filter(|r| r.changed).count(), 1, "{add:?}");
    drop(show);

    let keys = &system.color.gradient.keys;
    assert_eq!(keys.len(), 3, "{keys:?}");
    assert!(keys[2].time < 1.0, "the dragged key moved: {keys:?}");
    assert_eq!(system.size, defaults.size);
    assert_eq!(system.emission, defaults.emission);
    assert_eq!(system.rendering.blend_mode, defaults.rendering.blend_mode);
}

/// A drag over several frames, of a key of a curve and of one of a gradient, is one undo
/// step each.
#[test]
fn a_drag_of_a_key_is_one_undo_step() {
    let mut h = InspectorHarness::new();
    let system = RefCell::new(ComponentParticleSystem::default());
    let ScalarValue::Curve(curve) = system.borrow().size.size.clone() else {
        panic!("the default size should be a curve");
    };
    let tracked = RefCell::new(Tracked::new(&*system.borrow()));
    let mut show = tracked_fields(&mut h, &system, &tracked);
    h.idle(3, &mut show);

    let key = end_key(&h, "/size/size:graph", &curve);
    let steps = [(-40.0, -5.0), (-80.0, -10.0), (-120.0, -20.0)];
    h.drag_through(key, &steps, &mut show);
    h.idle(2, &mut show);
    assert_eq!(tracked.borrow().steps, 1);

    let strip = h.rect("/color/gradient:strip");
    let marker = UiPoint::new(strip.max.x - 5.0, strip.max.y - 4.0);
    h.drag_through(
        marker,
        &[(-30.0, 0.0), (-60.0, 0.0), (-80.0, 0.0)],
        &mut show,
    );
    h.idle(2, &mut show);
    assert_eq!(tracked.borrow().steps, 2);
}

/// In a narrow inspector the particle system's fields fit it.
#[test]
fn particle_system_fields_fit_a_narrow_inspector() {
    let mut h = InspectorHarness::new();
    h.size = UiSize::new(240.0, 4000.0);
    let mut system = ComponentParticleSystem::default();
    let mut show = section(&mut h, &mut system, None, || Some(true), |_| {});
    h.idle(4, &mut show);
    let ids = h.ids();
    assert!(ids.len() > 20, "{ids:?}");
    for id in ids {
        let rect = h.rect(&id);
        assert!(
            rect.min.x >= 0.0 && rect.max.x <= 240.5,
            "{id} is at {rect:?}"
        );
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, TypeUuid, Reflect, Serialize, Deserialize)]
#[uuid = "73077ef6-6460-4a4e-8051-26d76df35176"]
#[reflect(Default)]
enum TestQuality {
    #[default]
    Low,
    Medium,
    #[reflect_attr(name = "Very High")]
    VeryHigh,
}

#[derive(Default, Debug, PartialEq, TypeUuid, Reflect, Serialize, Deserialize)]
#[uuid = "cec6d20c-45f6-4b51-936a-40c181610eb9"]
struct QualityHolder {
    quality: TestQuality,
    levels: Vec<TestQuality>,
}

#[test]
fn unit_enum_fields_pick_their_variant_from_a_list() {
    let mut h = InspectorHarness::new();
    let holder = RefCell::new(QualityHolder::default());
    let tracked = RefCell::new(Tracked::new(&*holder.borrow()));
    let mut show = tracked_fields(&mut h, &holder, &tracked);

    h.idle(3, &mut show);
    assert_eq!(h.text_of("/quality"), "Low");
    h.click("/quality", &mut show);
    let options = [0, 1, 2].map(|index| h.text_of(&format!("/quality:list-option-{index}")));
    assert_eq!(options, ["Low", "Medium", "Very High"]);
    let picked = h.click("/quality:list-option-2", &mut show);
    assert!(any_changed(&picked), "{picked:?}");
    assert!(picked.iter().all(|response| !response.drag_started));
    assert_eq!(holder.borrow().quality, TestQuality::VeryHigh);
    h.idle(3, &mut show);
    assert_eq!(h.text_of("/quality"), "Very High");

    // The pick is one edit of the field, and undoing it restores the
    // variant it replaced.
    assert_eq!(tracked.borrow().steps, 1);
    restore(
        &mut *holder.borrow_mut(),
        tracked.borrow_mut().history.undo(),
    );
    assert_eq!(holder.borrow().quality, TestQuality::Low);
}

#[test]
fn unit_enum_list_elements_pick_their_variant_from_a_list() {
    let mut h = InspectorHarness::new();
    let mut holder = QualityHolder {
        quality: TestQuality::Low,
        levels: vec![TestQuality::Medium],
    };
    let mut show = fields(&mut h, &mut holder);

    h.idle(3, &mut show);
    assert!(any_changed(&h.pick("/levels/0", "0", &mut show)));
    drop(show);
    assert_eq!(holder.levels, [TestQuality::Low]);
}

/// The Outline effect labels its style list "Style 1", "Style 2", ...,
/// the numbers materials pick them by, while a list without the label
/// attributes keeps "Element 0", "Element 1", ...
#[test]
fn the_outline_style_list_counts_from_style_1_and_other_lists_from_element_0() {
    let mut h = InspectorHarness::new();
    let mut outline = ComponentOutline {
        styles: vec![OutlineStyle::default(), OutlineStyle::default()],
        ..Default::default()
    };
    let mut show = fields(&mut h, &mut outline);
    h.idle(3, &mut show);
    for (index, name) in ["Style 1", "Style 2"].into_iter().enumerate() {
        assert_eq!(h.text_of(&format!("/styles/{index}:fold")), name);
    }

    let mut h = InspectorHarness::new();
    let mut holder = QualityHolder {
        quality: TestQuality::Low,
        levels: vec![TestQuality::Medium, TestQuality::Low],
    };
    let mut show = fields(&mut h, &mut holder);
    h.idle(3, &mut show);
    for (index, name) in ["Element 0", "Element 1"].into_iter().enumerate() {
        assert_eq!(h.text_of(&format!("/levels/{index}:name")), name);
    }
}

/// The Tone Mapping component's `preset` shows its variant, both as an
/// object's component and as a profile's effect entry, which has no pin,
/// and the neutral curve is picked from it.
#[test]
fn tone_mapping_picks_its_preset_from_a_list() {
    for pin in [Some(PinState::default()), None] {
        let mut h = InspectorHarness::new();
        let mut tonemap = ComponentTonemap::default();
        let mut show = section(&mut h, &mut tonemap, pin, || Some(true), |_| {});
        let preset = format!("{}/preset", head::<ComponentTonemap>());

        h.idle(3, &mut show);
        assert_eq!(h.text_of(&preset), "ACES");
        h.click(&preset, &mut show);
        let options = [0, 1].map(|index| h.text_of(&format!("{preset}:list-option-{index}")));
        assert_eq!(options, ["ACES", "Neutral"]);
        let picked = h.click(&format!("{preset}:list-option-1"), &mut show);
        assert!(any_changed(&picked), "{picked:?}");
        drop(show);
        assert_eq!(tonemap.preset, TonemappingPreset::Neutral);
    }
}
