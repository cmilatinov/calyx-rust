//! Edit reporting of every registered type inspector, driven with simulated input.

use calyx_engine::assets::texture::Texture;
use calyx_engine::assets::{AssetAccess, AssetRef};
use calyx_engine::component::{
    ColliderShape, ComponentCollider, ComponentID, ComponentRigidBody, ComponentTransform,
    GroupMask, LocalVolumeShape, ParticleBillboard, ParticleBlendMode, ParticleSpawnShape,
    RigidBodyType,
};
use calyx_engine::math::{Color, Curve, CurveInterpolation, Gradient};
use calyx_engine::reflect::Reflect;
use calyx_engine::scene::GameObjectRef;
use calyx_engine::ui::{container, UiKey, UiLength, UiPoint};
use calyx_engine::utils::TypeUuid;
use nalgebra_glm::Vec3;
use uuid::Uuid;

use super::inspector_ui::InspectorUi;
use super::slot::Slot;
use super::test_harness::{any_changed, assert_drag, combined, InspectorHarness, OWNER};
use super::type_inspector::{InspectorContext, InspectorResponse};
use crate::ui::theme::LEAST_INSPECTOR;
use crate::ui::OBJECT;

const RIGHT: (f32, f32) = (40.0, 0.0);

fn assert_idle(responses: &[InspectorResponse]) {
    assert!(
        responses.iter().all(InspectorResponse::is_none),
        "idle frames reported {responses:?}"
    );
}

/// A discrete edit reports one change and no drag.
fn assert_discrete(responses: &[InspectorResponse]) {
    assert_eq!(
        responses.iter().filter(|r| r.changed).count(),
        1,
        "discrete edit reported {responses:?}"
    );
    assert!(!combined(responses).drag_started, "{responses:?}");
}

/// Shows `value` with the inspector registered for its type.
fn show<'a, T: Reflect + TypeUuid>(
    h: &InspectorHarness,
    value: &'a mut T,
) -> impl FnMut(&mut InspectorUi, &InspectorContext) + 'a {
    let registry = h.inspector_registry();
    move |ui, ctx| {
        let inspector = registry
            .type_inspector_lookup(T::type_uuid())
            .expect("the type should have an inspector");
        let mut value = Slot::Edited(value.as_reflect_mut());
        ui.value("value", "Value", |ui| {
            if inspector.draws_own_rows() {
                inspector.show(ui, ctx, &mut value);
            } else {
                ui.row(|ui| inspector.show(ui, ctx, &mut value));
            }
        });
    }
}

/// Shows `component` with the inspector registered for its type, whose rows are below
/// each other.
fn show_component<'a, T: Reflect + TypeUuid>(
    h: &InspectorHarness,
    component: &'a mut T,
) -> impl FnMut(&mut InspectorUi, &InspectorContext) + 'a {
    let registry = h.inspector_registry();
    move |ui, ctx| {
        let inspector = registry
            .type_inspector_lookup(T::type_uuid())
            .expect("the component should have an inspector");
        inspector.show(ui, ctx, &mut Slot::Edited(component.as_reflect_mut()));
    }
}

#[test]
fn a_bool_reports_a_click() {
    let mut h = InspectorHarness::new();
    let mut value = false;
    let mut show = show(&h, &mut value);

    assert_idle(&h.idle(3, &mut show));
    assert_discrete(&h.click("/value", &mut show));
    assert_idle(&h.idle(2, &mut show));
    drop(show);
    assert!(value);
}

#[test]
fn a_float_reports_a_drag() {
    let mut h = InspectorHarness::new();
    let mut value = 1.0f32;
    let mut show = show(&h, &mut value);

    assert_idle(&h.idle(3, &mut show));
    assert_drag(&h.drag("/value", RIGHT, &mut show));
    drop(show);
    assert_ne!(value, 1.0);
}

#[test]
fn a_typed_number_is_one_edit_and_so_is_one_that_loses_focus() {
    let mut h = InspectorHarness::new();
    let mut value = 1.0f32;
    let mut show = show(&h, &mut value);

    h.idle(3, &mut show);
    for text in ["2.5", "4.125"] {
        assert!(!any_changed(&h.click("/value", &mut show)));
        let mut typed = h.type_text(text, &mut show);
        typed.extend(match text {
            "2.5" => h.press_key(UiKey::Enter, &mut show),
            _ => h.blur(&mut show),
        });
        let changes = typed.iter().filter(|response| response.changed).count();
        assert_eq!(changes, 1, "{typed:?}");
        assert!(combined(&typed).drag_stopped, "{typed:?}");
        assert_idle(&h.idle(2, &mut show));
    }
    drop(show);
    assert_eq!(value, 4.125);
}

#[test]
fn an_integer_reports_a_drag() {
    let mut h = InspectorHarness::new();
    let mut value = 0i32;
    let mut show = show(&h, &mut value);

    assert_idle(&h.idle(3, &mut show));
    assert_drag(&h.drag("/value", RIGHT, &mut show));
    drop(show);
    assert_ne!(value, 0);
}

#[test]
fn an_unsigned_integer_stops_at_zero() {
    let mut h = InspectorHarness::new();
    let mut value = 3u8;
    let mut show = show(&h, &mut value);

    h.idle(3, &mut show);
    h.drag("/value", (-40.0, 0.0), &mut show);
    drop(show);
    assert_eq!(value, 0);
}

#[test]
fn a_string_reports_typing_until_it_loses_focus() {
    let mut h = InspectorHarness::new();
    let mut value = String::from("name");
    let mut show = show(&h, &mut value);

    assert_idle(&h.idle(3, &mut show));
    let mut responses = h.click("/value", &mut show);
    assert!(!any_changed(&responses), "focus reported {responses:?}");
    responses.extend(h.type_text("x", &mut show));
    responses.extend(h.type_text("y", &mut show));
    assert!(!combined(&responses).drag_stopped, "{responses:?}");
    responses.extend(h.blur(&mut show));
    assert_drag(&responses);
    assert_eq!(responses.iter().filter(|r| r.changed).count(), 2);
    drop(show);
    assert!(value.contains("xy"), "value {value}");
}

#[test]
fn a_uuid_reports_no_change_because_it_is_read_only() {
    let mut h = InspectorHarness::new();
    let original = Uuid::new_v4();
    let mut value = original;
    let mut show = show(&h, &mut value);

    assert_idle(&h.idle(3, &mut show));
    let mut responses = h.click("/value", &mut show);
    responses.extend(h.type_text("x", &mut show));
    responses.extend(h.press_key(UiKey::Backspace, &mut show));
    responses.extend(h.blur(&mut show));
    assert_idle(&responses);
    assert_eq!(h.text_of("/value"), original.to_string());
    drop(show);
    assert_eq!(value, original);
}

#[test]
fn a_color_reports_a_change_in_its_picker() {
    let mut h = InspectorHarness::new();
    let before = Color::from_rgb(10, 20, 30);
    let mut value = before;
    let mut show = show(&h, &mut value);

    assert_idle(&h.idle(3, &mut show));
    let opened = h.click("/value", &mut show);
    assert!(!any_changed(&opened), "opening reported {opened:?}");
    assert_drag(&h.drag("/value:picker", (30.0, 0.0), &mut show));
    drop(show);
    assert_ne!(value, before);
}

#[test]
fn a_translucent_color_stays_as_it_is_when_its_picker_opens() {
    let mut h = InspectorHarness::new();
    let translucent = Color::from_rgba_premultiplied(90, 42, 0, 90);
    let mut value = translucent;
    let mut show = show(&h, &mut value);

    assert_idle(&h.idle(3, &mut show));
    h.click("/value", &mut show);
    drop(show);
    assert_eq!(value, translucent);
}

#[test]
fn a_color_survives_a_drag_of_its_alpha_to_nothing_and_back() {
    let mut h = InspectorHarness::new();
    let before = Color::from_rgb(200, 90, 31);
    let mut value = before;
    let mut show = show(&h, &mut value);

    h.idle(3, &mut show);
    h.click("/value", &mut show);
    let bar = h.rect("/value:picker-alpha");
    let end = 0.5 * bar.width();
    let steps = [0.0, -0.5, -0.9, -0.95, -1.0, -0.96, -0.9, 0.0, 1.0].map(|at| (at * end, 0.0));
    let start = bar.center();
    assert_drag(&h.drag_through(start, &steps, &mut show));
    drop(show);
    assert_eq!(value, before);
}

#[test]
fn a_color_changed_elsewhere_replaces_the_picked_one() {
    let mut h = InspectorHarness::new();
    let mut value = Color::from_rgb(200, 90, 31);
    let mut show_first = show(&h, &mut value);
    h.idle(3, &mut show_first);
    h.click("/value", &mut show_first);
    let bar = h.rect("/value:picker-alpha");
    let end = 0.5 * bar.width();
    h.drag_through(bar.center(), &[(-end, 0.0)], &mut show_first);
    drop(show_first);
    assert_eq!(value.a(), 0);

    // As an undo does.
    value = Color::from_rgb(10, 60, 220);
    let mut show = show(&h, &mut value);
    h.idle(1, &mut show);
    assert_eq!(h.text_of("/value"), "#0A3CDC");
    h.drag_through(bar.center(), &[(end, 0.0)], &mut show);
    drop(show);
    assert_eq!(value, Color::from_rgb(10, 60, 220));
}

#[test]
fn a_vector_reports_a_drag_of_one_part() {
    let mut h = InspectorHarness::new();
    let mut value = Vec3::zeros();
    let mut show = show(&h, &mut value);

    assert_idle(&h.idle(3, &mut show));
    assert_drag(&h.drag("/value-y", RIGHT, &mut show));
    drop(show);
    assert_eq!(value.x, 0.0);
    assert_ne!(value.y, 0.0);
}

/// In a narrow inspector the numbers of a vector would have no room beside its name.
#[test]
fn a_vector_goes_below_its_name_in_a_narrow_inspector() {
    let mut h = InspectorHarness::new();
    for (width, is_below) in [(440.0, false), (200.0, true)] {
        h.size.width = width;
        let mut value = ComponentTransform::default();
        let mut show = show_component(&h, &mut value);
        h.idle(3, &mut show);
        let part = h.rect("/Position-x");
        assert_eq!(part.min.x < 85.0, is_below, "{part:?}");
        assert!(part.width() >= 44.0, "{part:?}");
    }
}

/// The numbers of a vector show whole in every width the inspector can have.
#[test]
fn a_long_number_of_a_vector_is_not_cut_off() {
    let mut h = InspectorHarness::new();
    for width in (LEAST_INSPECTOR as usize..600).step_by(20) {
        h.size.width = width as f32;
        let mut value = ComponentTransform::default();
        value.transform.position.z = -123.456;
        let mut show = show_component(&h, &mut value);
        h.idle(3, &mut show);
        let (room, needed) = h.text_room("-123.456");
        assert!(needed <= room, "{needed} in {room} at {width}");
    }
}

#[test]
fn a_transform_reports_position_and_rotation_drags() {
    let mut h = InspectorHarness::new();
    let mut value = ComponentTransform::default();

    let mut shown = show_component(&h, &mut value);
    assert_idle(&h.idle(3, &mut shown));
    assert_drag(&h.drag("/Position-x", RIGHT, &mut shown));
    drop(shown);
    assert_ne!(value.transform.position.x, 0.0);

    let rotation = value.transform.rotation;
    let mut shown = show_component(&h, &mut value);
    assert_drag(&h.drag("/Rotation-y", RIGHT, &mut shown));
    assert_idle(&h.idle(2, &mut shown));
    drop(shown);
    assert_ne!(value.transform.rotation, rotation);
}

#[test]
fn a_collider_reports_a_drag() {
    let mut h = InspectorHarness::new();
    let mut value = ComponentCollider::default();
    let friction = value.friction;
    let mut show = show_component(&h, &mut value);

    assert_idle(&h.idle(3, &mut show));
    assert_drag(&h.drag("/Friction", RIGHT, &mut show));
    drop(show);
    assert_ne!(value.friction, friction);
}

#[test]
fn collision_groups_are_switched_in_a_list_that_stays_open() {
    let mut h = InspectorHarness::new();
    let mut value = ComponentCollider::default();
    let mut show = show_component(&h, &mut value);
    let groups = "/Member Of Groups";
    let option = |name: &str| format!("{groups}:list-option-{name}");

    h.idle(3, &mut show);
    assert_discrete(&h.pick(groups, "none", &mut show));
    assert_discrete(&h.click(&option("0"), &mut show));
    assert_discrete(&h.click(&option("2"), &mut show));
    assert_eq!(h.text_of(groups), "1, 3");
    drop(show);
    assert_eq!(value.groups.memberships, 0b101);
    assert_eq!(value.groups.filter, u32::MAX);
}

#[test]
fn a_group_mask_on_its_own_is_the_same_list() {
    let mut h = InspectorHarness::new();
    let mut value = GroupMask::ALL;
    let mut show = show(&h, &mut value);

    assert_idle(&h.idle(3, &mut show));
    assert_eq!(h.text_of("/value"), "All");
    assert_discrete(&h.pick("/value", "none", &mut show));
    assert_discrete(&h.click("/value:list-option-2", &mut show));
    drop(show);
    assert_eq!(value, GroupMask(0b100));
}

#[test]
fn a_rigid_body_reports_a_toggle_and_a_type_choice() {
    let mut h = InspectorHarness::new();
    let mut value = ComponentRigidBody::default();
    let mut show = show_component(&h, &mut value);

    assert_idle(&h.idle(3, &mut show));
    assert_discrete(&h.click("/Can Sleep", &mut show));
    // Fixed is the second type.
    assert_discrete(&h.pick("/Type", "1", &mut show));
    assert_eq!(h.text_of("/Type"), "Fixed");
    drop(show);
    assert!(!value.can_sleep);
    assert_eq!(value.ty, RigidBodyType::Fixed);
}

#[test]
fn a_blend_mode_reports_a_choice() {
    let mut h = InspectorHarness::new();
    let mut value = ParticleBlendMode::Additive;
    let mut show = show(&h, &mut value);

    assert_idle(&h.idle(3, &mut show));
    assert_discrete(&h.pick("/value", "0", &mut show));
    // The chosen option again changes nothing.
    assert_idle(&h.pick("/value", "0", &mut show));
    drop(show);
    assert_eq!(value, ParticleBlendMode::Alpha);
}

#[test]
fn a_particle_spawn_shape_reports_a_choice_and_a_drag() {
    let mut h = InspectorHarness::new();
    let mut value = ParticleSpawnShape::default();
    let mut show = show(&h, &mut value);

    assert_idle(&h.idle(3, &mut show));
    assert_discrete(&h.pick("/value", "1", &mut show));
    assert_drag(&h.drag("/value/Extents-x", RIGHT, &mut show));
    drop(show);
    let ParticleSpawnShape::Box { extents } = value else {
        panic!("the shape should be a box");
    };
    assert_ne!(extents.x, 0.5);
    assert_eq!(extents.y, 0.5);
}

#[test]
fn a_particle_billboard_shows_its_choice_and_keeps_its_length() {
    let mut h = InspectorHarness::new();
    let mut value = ParticleBillboard::default();
    let mut show = show(&h, &mut value);

    assert_idle(&h.idle(3, &mut show));
    assert_eq!(h.text_of("/value"), "Camera Facing");
    assert_discrete(&h.pick("/value", "1", &mut show));
    assert_eq!(h.text_of("/value"), "Velocity Aligned");
    assert_drag(&h.drag("/value/Length Scale", RIGHT, &mut show));
    assert_discrete(&h.pick("/value", "2", &mut show));
    drop(show);
    let ParticleBillboard::Directional {
        direction,
        length_scale,
    } = value
    else {
        panic!("{value:?}");
    };
    assert_eq!(direction, Vec3::z());
    assert!(length_scale > 1.0);
}

#[test]
fn a_game_object_reference_reports_a_choice_and_a_drop() {
    let mut h = InspectorHarness::new();
    let ids = ["Target", "Other"].map(|name| {
        let object = h.scene.create(None, None);
        h.scene
            .write_component::<ComponentID, _>(object, |id| id.name = name.into());
        h.scene.uuid(object)
    });
    let mut value = GameObjectRef::default();
    let mut field = show(&h, &mut value);
    let mut show = |ui: &mut InspectorUi, ctx: &InspectorContext| {
        for (id, kind) in [("/other", OBJECT), ("/file", "file")] {
            let row = container().id(format!("{OWNER}{id}"));
            let row = row.width(UiLength::Fill).height(UiLength::Px(20.0));
            ui.add(|_, _| row.draggable(kind, ids[1].to_string()));
        }
        field(ui, ctx);
    };

    assert_idle(&h.idle(3, &mut show));
    assert_eq!(h.text_of("/value"), "None");
    assert_discrete(&h.pick("/value", &ids[0].to_string(), &mut show));
    assert_eq!(h.text_of("/value"), "Target");

    let mut drag = |h: &mut InspectorHarness, id, down| {
        let (from, to) = (h.center(id), h.center("/value"));
        let to = (to.x - from.x, to.y - from.y + down);
        h.drag_through(from, &[(0.0, 6.0), to], &mut show)
    };
    assert_idle(&drag(&mut h, "/other", 300.0));
    assert_idle(&drag(&mut h, "/file", 0.0));
    assert_eq!(h.text_of("/value"), "Target");
    assert_discrete(&drag(&mut h, "/other", 0.0));
    assert_eq!(h.text_of("/value"), "Other");
    drop(field);
    assert_eq!(value.id(), ids[1]);
}

#[test]
fn an_asset_reference_reports_a_choice() {
    let mut h = InspectorHarness::new();
    let render_context = h.registries.render_context().clone();
    let texture = Texture::solid_color_2d(render_context, "inspector_texture", [255, 0, 0, 255]);
    let assets = h.registries.assets();
    let texture = assets.create("inspector_texture".into(), texture).unwrap();
    let mut value = AssetRef::<Texture>::default();
    let mut show = show(&h, &mut value);

    assert_idle(&h.idle(3, &mut show));
    assert_discrete(&h.pick("/value", &texture.id().to_string(), &mut show));
    assert!(h.text_of("/value").contains("inspector_texture"));
    drop(show);
    assert_eq!(value.id(), texture.id());
}

/// The point of the element `id` that is `x` and `y` of the way from its top left.
fn part_of(h: &InspectorHarness, id: &str, x: f32, y: f32) -> UiPoint {
    let rect = h.rect(id);
    UiPoint::new(
        rect.min.x + rect.width() * x,
        rect.min.y + rect.height() * y,
    )
}

const GRAPH: &str = "/value:graph";
const STRIP: &str = "/value:strip";

/// Where the last key of a line from 0 to 1 is.
fn last_key(h: &InspectorHarness) -> UiPoint {
    let rect = h.rect(GRAPH);
    // The values from -0.1 to 1.1 show, four points from the edges.
    let height = rect.height() - 8.0;
    UiPoint::new(rect.max.x - 4.0, rect.min.y + 4.0 + height * 0.1 / 1.2)
}

#[test]
fn a_curve_reports_a_key_drag() {
    let mut h = InspectorHarness::new();
    let mut value = Curve::linear(0.0, 1.0);
    let mut show = show(&h, &mut value);

    assert_idle(&h.idle(3, &mut show));
    let steps = [(-50.0, 5.0), (-100.0, 10.0), (-150.0, 20.0)];
    assert_drag(&h.drag_through(last_key(&h), &steps, &mut show));
    assert_idle(&h.idle(2, &mut show));
    drop(show);
    assert_eq!(value.keys.len(), 2);
    assert!(value.keys[1].time < 1.0, "{value:?}");
    assert!(value.keys[1].value < 1.0, "{value:?}");
    assert!(value.keys[0].time <= value.keys[1].time);
}

#[test]
fn a_curve_adds_a_key_on_double_click() {
    let mut h = InspectorHarness::new();
    let mut value = Curve::constant(0.0);
    let mut show = show(&h, &mut value);

    assert_idle(&h.idle(3, &mut show));
    let middle = h.center(GRAPH);
    assert_discrete(&h.double_click_at(middle, &mut show));
    assert_idle(&h.idle(2, &mut show));
    drop(show);
    assert_eq!(value.keys.len(), 3);
    let middle = value.keys[1];
    assert!(middle.time > 0.0 && middle.time < 1.0, "{value:?}");
    assert!(middle.value > 0.0, "{value:?}");
}

#[test]
fn a_curve_menu_sets_the_interpolation_and_deletes_a_key() {
    let mut h = InspectorHarness::new();
    let mut value = Curve::linear(0.0, 1.0);

    let mut shown = show(&h, &mut value);
    assert_idle(&h.idle(3, &mut shown));
    let key = last_key(&h);
    assert!(!any_changed(&h.right_click_at(key, &mut shown)));
    assert_discrete(&h.click("/value:Smooth", &mut shown));
    assert_drag(&h.drag("/value/Value", (-20.0, 0.0), &mut shown));
    drop(shown);
    assert_eq!(value.keys[1].interpolation, CurveInterpolation::Smooth);
    assert!(value.keys[1].value < 1.0);

    let mut shown = show(&h, &mut value);
    assert_discrete(&h.click("/value:delete", &mut shown));
    assert!(!h.shows("/value:delete"), "the menu closes");
    drop(shown);
    assert_eq!(value.keys.len(), 1);
    assert_eq!(value.keys[0].value, 0.0);
}

#[test]
fn a_gradient_reports_a_key_drag() {
    let mut h = InspectorHarness::new();
    let mut value = Gradient::default();
    let mut show = show(&h, &mut value);

    assert_idle(&h.idle(3, &mut show));
    let marker = part_of(&h, STRIP, 1.0, 0.85);
    let marker = UiPoint::new(marker.x - 5.0, marker.y);
    let steps = [(-50.0, 0.0), (-100.0, 0.0), (-150.0, 0.0)];
    assert_drag(&h.drag_through(marker, &steps, &mut show));
    drop(show);
    assert_eq!(value.keys.len(), 2);
    assert!(value.keys[1].time < 1.0, "{value:?}");
}

#[test]
fn a_gradient_adds_a_key_on_a_strip_click() {
    let mut h = InspectorHarness::new();
    let mut value = Gradient::default();
    let mut show = show(&h, &mut value);

    assert_idle(&h.idle(3, &mut show));
    let middle = part_of(&h, STRIP, 0.5, 0.3);
    assert_discrete(&h.click_at(middle, &mut show));
    drop(show);
    assert_eq!(value.keys.len(), 3);
    assert!((value.keys[1].color.w - 0.5).abs() < 0.05, "{value:?}");
}

#[test]
fn a_local_volume_shape_keeps_its_size_when_it_changes_and_reports_a_drag() {
    let mut h = InspectorHarness::new();
    let mut value = LocalVolumeShape::Box {
        half_extents: Vec3::new(1.0, 3.0, 2.0),
    };

    let mut shown = show(&h, &mut value);
    assert_idle(&h.idle(3, &mut shown));
    assert_discrete(&h.pick("/value", "1", &mut shown));
    drop(shown);
    assert_eq!(value, LocalVolumeShape::Sphere { radius: 3.0 });

    let mut shown = show(&h, &mut value);
    assert_drag(&h.drag("/value/Radius", RIGHT, &mut shown));
    drop(shown);
    assert_ne!(value, LocalVolumeShape::Sphere { radius: 3.0 });
}

#[test]
fn a_collider_switches_between_mesh_shapes_keeping_the_mesh() {
    let mut h = InspectorHarness::new();
    let mut value = ComponentCollider::default();
    let mut shown = show_component(&h, &mut value);
    assert_idle(&h.idle(3, &mut shown));
    assert_discrete(&h.pick("/shape", "4", &mut shown));
    drop(shown);
    let ColliderShape::ConvexHull { mesh } = &mut value.shape else {
        panic!("the shape should be a convex hull");
    };
    assert!(mesh.id().is_nil());
    let id = Uuid::new_v4();
    *mesh = AssetRef::from_id(id);

    let mut shown = show_component(&h, &mut value);
    assert_idle(&h.idle(3, &mut shown));
    assert_discrete(&h.pick("/shape", "5", &mut shown));
    assert_idle(&h.idle(2, &mut shown));
    drop(shown);
    let ColliderShape::TriangleMesh { mesh } = &value.shape else {
        panic!("the shape should be a triangle mesh");
    };
    assert_eq!(mesh.id(), id);
}
