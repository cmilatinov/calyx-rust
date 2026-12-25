use calyx_engine::assets::mesh::Mesh;
use calyx_engine::assets::{AssetAccess, AssetRef};
use calyx_engine::component::{ColliderShape, ComponentCollider, Orientation};
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::type_uuids;
use calyx_engine::ui::ListOption;
use calyx_engine::utils::TypeUuid;
use uuid::Uuid;

use crate::reflect_ui::inspector_ui::{InspectorUi, Number};
use crate::reflect_ui::slot::Slot;
use crate::reflect_ui::type_inspector::{InspectorContext, ReflectTypeInspector, TypeInspector};
use nalgebra_glm as glm;

use super::vec_inspector::STEP;
use crate::reflect_ui::inspector_ui::Picker;

#[derive(Default, Clone, TypeUuid, Reflect)]
#[reflect(Default, TypeInspector)]
pub struct ColliderInspector;

/// How many collision groups a mask holds.
const GROUP_COUNT: u32 = u32::BITS;
/// The ids of the options that turn every group on or off.
const ALL: &str = "all";
const NONE: &str = "none";

const ORIENTATIONS: [(Orientation, &str); 3] = [
    (Orientation::X, "X"),
    (Orientation::Y, "Y"),
    (Orientation::Z, "Z"),
];

/// A short summary of a group mask: `All`, `None`, or its groups numbered
/// from 1.
fn group_mask_text(mask: u32) -> String {
    match mask {
        u32::MAX => "All".to_owned(),
        0 => "None".to_owned(),
        _ => (0..GROUP_COUNT)
            .filter(|bit| mask & (1 << bit) != 0)
            .map(|bit| (bit + 1).to_string())
            .collect::<Vec<_>>()
            .join(", "),
    }
}

/// The mesh `shape` references, or an unset reference for a primitive.
fn shape_mesh(shape: &ColliderShape) -> AssetRef<Mesh> {
    match shape {
        ColliderShape::ConvexHull { mesh } | ColliderShape::TriangleMesh { mesh } => mesh.clone(),
        _ => AssetRef::default(),
    }
}

/// `shape` and the others it can become. A mesh shape keeps its mesh as the other one.
fn shapes(shape: &ColliderShape) -> [(ColliderShape, &'static str); 6] {
    let mesh = shape_mesh(shape);
    let mut shapes = [
        (ColliderShape::Sphere { radius: 1.0 }, "Sphere"),
        (
            ColliderShape::Capsule {
                orientation: Orientation::Y,
                height: 1.0,
                radius: 1.0,
            },
            "Capsule",
        ),
        (
            ColliderShape::Cone {
                height: 1.0,
                radius: 1.0,
            },
            "Cone",
        ),
        (
            ColliderShape::Cuboid {
                half_extents: glm::vec3(1.0, 1.0, 1.0),
            },
            "Cuboid",
        ),
        (
            ColliderShape::ConvexHull { mesh: mesh.clone() },
            "Convex Hull",
        ),
        (ColliderShape::TriangleMesh { mesh }, "Triangle Mesh"),
    ];
    let kind = std::mem::discriminant(shape);
    for (other, _) in &mut shapes {
        if std::mem::discriminant(other) == kind {
            *other = shape.clone();
        }
    }
    shapes
}

/// The numbers and the mesh of `shape`.
fn shape_fields(ui: &mut InspectorUi, ctx: &InspectorContext, shape: &mut ColliderShape) {
    let length = |ui: &mut InspectorUi, name: &str, value: &mut f32| {
        ui.named(name, |ui| ui.float(value, Number::step(STEP)));
    };
    match shape {
        ColliderShape::Sphere { radius } => length(ui, "Radius", radius),
        ColliderShape::Capsule {
            orientation,
            height,
            radius,
        } => {
            ui.named("Orientation", |ui| ui.one_of(orientation, ORIENTATIONS));
            length(ui, "Height", height);
            length(ui, "Radius", radius);
        }
        ColliderShape::Cuboid { half_extents } => ui.named("Half Extents", |ui| {
            ui.vector(half_extents, Number::step(STEP));
        }),
        ColliderShape::Cone { height, radius } => {
            length(ui, "Height", height);
            length(ui, "Radius", radius);
        }
        ColliderShape::ConvexHull { mesh } | ColliderShape::TriangleMesh { mesh } => {
            ui.named("Mesh", |ui| {
                let mut id = mesh.id();
                if ui.asset(&mut id, Mesh::type_uuid(), ctx.assets.assets()) {
                    *mesh = AssetRef::from_id(id);
                }
            });
        }
    }
}

/// A list of the collision groups, of which the user chooses any number.
fn group_mask(ui: &mut InspectorUi, mask: &mut u32) {
    let groups = 0..GROUP_COUNT;
    let on = groups.clone().filter(|bit| *mask & (1 << bit) != 0);
    let picker = Picker {
        label: group_mask_text(*mask),
        chosen: on.map(|bit| bit.to_string()).collect(),
        multiple: true,
        ..Default::default()
    };
    let picked = ui.pick(picker, |_| {
        let every = [ListOption::new(ALL, "All"), ListOption::new(NONE, "None")];
        let groups =
            groups.map(|bit| ListOption::new(bit.to_string(), format!("Group {}", bit + 1)));
        every.into_iter().chain(groups).collect()
    });
    let Some(picked) = picked else {
        return;
    };
    let changed = match (picked.as_str(), picked.parse::<u32>()) {
        (ALL, _) => u32::MAX,
        (NONE, _) => 0,
        (_, Ok(bit)) => *mask ^ (1 << bit),
        _ => *mask,
    };
    if changed != *mask {
        *mask = changed;
        ui.report_change();
    }
}

impl TypeInspector for ColliderInspector {
    fn target_type_uuids(&self) -> Vec<Uuid> {
        type_uuids!(ComponentCollider)
    }

    fn show(&self, ui: &mut InspectorUi, ctx: &InspectorContext, value: &mut Slot) {
        value.with(|collider: &mut ComponentCollider| {
            let before = collider.shape.clone();
            let mut shape = before.clone();
            ui.value("shape", "Shape", |ui| {
                ui.fold(
                    |ui| ui.one_of(&mut shape, shapes(&before)),
                    |ui| shape_fields(ui, ctx, &mut collider.shape),
                );
            });
            if shape != before {
                collider.shape = shape;
            }
            ui.named("Friction", |ui| {
                ui.float(&mut collider.friction, Number::step(1.0))
            });
            ui.named("Density", |ui| {
                ui.float(&mut collider.density, Number::step(1.0))
            });
            let groups = &mut collider.groups;
            ui.named("Member Of Groups", |ui| {
                group_mask(ui, &mut groups.memberships)
            });
            ui.named("Interacts With Groups", |ui| {
                group_mask(ui, &mut groups.filter)
            });
        });
    }
}

#[cfg(test)]
mod tests;
