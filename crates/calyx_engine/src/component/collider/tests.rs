use super::{ColliderShape, CollisionGroups, ComponentCollider};
use crate::assets::mesh::Mesh;
use crate::assets::AssetRef;
use crate::reflect::{ReflectedType, TypeInfo};
use crate::utils::TypeUuid;
use nalgebra::UnitQuaternion;
use nalgebra_glm::vec3;
use std::f32::consts::FRAC_PI_2;

#[test]
fn collider_shape_registers_enum_type_info() {
    let mut registry = crate::reflect::type_registry::TypeRegistry {
        types: Default::default(),
        identities: Default::default(),
        plugin: Default::default(),
        project_registrations: Vec::new(),
    };
    ColliderShape::register(&mut registry);

    let Some(TypeInfo::Enum(info)) = registry.type_info::<ColliderShape>() else {
        panic!("expected enum type info");
    };
    assert!(info.variant("Sphere").is_some());
    assert!(info.variant("Capsule").is_some());
    assert!(info.variant("Cuboid").is_some());
    assert!(info.variant("Cone").is_some());
    for mesh_shape in ["ConvexHull", "TriangleMesh"] {
        assert_eq!(
            info.variant(mesh_shape).unwrap().fields[0].type_uuid,
            AssetRef::<Mesh>::type_uuid()
        );
    }
    assert_eq!(
        info.variant("Sphere").unwrap().fields[0].type_uuid,
        f32::type_uuid()
    );
}

#[test]
fn a_shape_contains_points_where_it_is_placed_and_a_mesh_shape_none() {
    let half_extents = vec3(1.0, 0.5, 3.0);
    let cuboid = ColliderShape::Cuboid { half_extents };
    let turned = UnitQuaternion::from_euler_angles(0.0, FRAC_PI_2, 0.0);
    let at = vec3(10.0, 0.0, 0.0);
    // The quarter turn swaps its reach along X and Z.
    assert!(cuboid.contains_point(at, turned, vec3(12.5, 0.4, 0.5)));
    assert!(!cuboid.contains_point(at, turned, vec3(10.5, 0.4, 2.5)));
    assert!(!cuboid.contains_point(at, turned, vec3(12.5, 0.6, 0.5)));

    let mesh = AssetRef::<Mesh>::default();
    let hull = ColliderShape::ConvexHull { mesh };
    assert!(!hull.contains_point(at, turned, at));
}

#[test]
fn default_groups_serialize_as_before_groups_existed() {
    let saved = serde_json::to_value(ComponentCollider::default()).unwrap();
    assert!(saved.get("groups").is_none(), "{saved}");

    // A collider saved before groups existed loads with every group.
    let legacy: ComponentCollider =
        serde_json::from_str(r#"{"density": 100.0, "friction": 0.8}"#).unwrap();
    assert_eq!(legacy.groups, CollisionGroups::ALL);
}

#[test]
fn custom_groups_round_trip() {
    let collider = ComponentCollider {
        groups: CollisionGroups::new(0b1, 0b110),
        ..Default::default()
    };
    let saved = serde_json::to_string(&collider).unwrap();
    let loaded: ComponentCollider = serde_json::from_str(&saved).unwrap();
    assert_eq!(loaded.groups, collider.groups);

    // A partly written mask keeps the default for the other.
    let partial: ComponentCollider =
        serde_json::from_str(r#"{"groups": {"memberships": 1}}"#).unwrap();
    assert_eq!(partial.groups, CollisionGroups::new(1, u32::MAX));
}
