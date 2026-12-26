use calyx_engine::assets::mesh::Mesh;
use calyx_engine::assets::{AssetAccess, AssetRef};
use calyx_engine::component::{ColliderShape, ComponentCollider, Orientation};
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::type_uuids;
use calyx_engine::utils::TypeUuid;
use uuid::Uuid;

use crate::reflect_ui::inspector_ui::{InspectorUi, Number};
use crate::reflect_ui::slot::Slot;
use crate::reflect_ui::type_inspector::{InspectorContext, ReflectTypeInspector, TypeInspector};
use nalgebra_glm as glm;

use super::group_mask_inspector::group_mask;
use super::vec_inspector::STEP;

#[derive(Default, Clone, TypeUuid, Reflect)]
#[reflect(Default, TypeInspector)]
pub struct ColliderInspector;

const ORIENTATIONS: [(Orientation, &str); 3] = [
    (Orientation::X, "X"),
    (Orientation::Y, "Y"),
    (Orientation::Z, "Z"),
];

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
