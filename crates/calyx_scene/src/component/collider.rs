use nalgebra::{Isometry3, Point3, Translation3, UnitQuaternion};
use nalgebra_glm::Vec3;
use rapier3d::prelude::{Group, InteractionGroups};
use serde::{Deserialize, Serialize};

use crate as calyx_engine;
use crate::assets::mesh::Mesh;
use crate::assets::AssetRef;
use crate::component::component;
use crate::physics::PhysicsContext;
use crate::reflect::{Reflect, ReflectDefault};
use crate::utils::TypeUuid;

/// Principal axis used by collider shapes that need an orientation.
#[derive(Clone, Copy, PartialEq, TypeUuid, Serialize, Deserialize, Reflect)]
#[uuid = "6a52e396-0d72-439a-b5c7-8f93231b64da"]
pub enum Orientation {
    /// X axis.
    X,
    /// Y axis.
    Y,
    /// Z axis.
    Z,
}

/// Collider shapes supported by the physics integration.
///
/// The primitives are the default for gameplay: they cost the least and work
/// on every body. The mesh shapes are for geometry primitives fit poorly.
/// Only they take the object's world scale; primitives are sized by their
/// own fields.
#[derive(Clone, PartialEq, TypeUuid, Serialize, Deserialize, Reflect)]
#[uuid = "9b1a794d-df37-4abe-a7a0-c4423bb9edd3"]
pub enum ColliderShape {
    /// Sphere defined by radius.
    Sphere {
        /// Sphere radius.
        radius: f32,
    },
    /// Capsule aligned to an axis.
    Capsule {
        /// Capsule axis orientation.
        orientation: Orientation,
        /// Half the height of the cylinder section.
        height: f32,
        /// Capsule radius.
        radius: f32,
    },
    /// Axis-aligned cuboid defined by half extents.
    Cuboid {
        /// Positive half extents on each axis.
        half_extents: Vec3,
    },
    /// Cone aligned to the Y axis.
    Cone {
        /// Half the height of the cone.
        height: f32,
        /// Cone base radius.
        radius: f32,
    },
    /// Convex hull of a mesh asset's vertices.
    ConvexHull {
        /// Mesh whose vertices the hull encloses.
        mesh: AssetRef<Mesh>,
    },
    /// Every triangle of a mesh asset, for static and kinematic bodies only:
    /// physics leaves the collider out, with a warning, on a dynamic body.
    TriangleMesh {
        /// Mesh whose triangles make the shape.
        mesh: AssetRef<Mesh>,
    },
}

impl ColliderShape {
    /// Whether `point`, in world space, is inside this shape placed at
    /// `position` and `rotation`. A mesh shape contains nothing.
    pub fn contains_point(
        &self,
        position: Vec3,
        rotation: UnitQuaternion<f32>,
        point: Vec3,
    ) -> bool {
        PhysicsContext::primitive_shape(self).is_some_and(|shape| {
            let pose = Isometry3::from_parts(Translation3::from(position), rotation);
            shape.contains_point(&pose, &Point3::from(point))
        })
    }
}

/// The collision groups of a collider: the groups it belongs to and the
/// groups it interacts with, as bit masks of up to 32 groups (bit `n` is
/// group `n + 1`). Two colliders interact, and a query that carries groups
/// sees a collider, only when each one's memberships share a bit with the
/// other's filter, as Rapier's [`InteractionGroups`] decide.
///
/// The default, every group in both masks, interacts with everything, as
/// colliders did before they carried groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq, TypeUuid, Serialize, Deserialize, Reflect)]
#[uuid = "0f4c2b8e-6d1a-4e57-9a3c-b7e25d81f694"]
#[reflect(Default)]
#[serde(default)]
pub struct CollisionGroups {
    /// The groups the collider belongs to.
    pub memberships: u32,
    /// The groups the collider interacts with.
    pub filter: u32,
}

impl CollisionGroups {
    /// Every group: belongs to and interacts with all of them.
    pub const ALL: Self = Self::new(u32::MAX, u32::MAX);

    /// Groups from a membership mask and a filter mask.
    pub const fn new(memberships: u32, filter: u32) -> Self {
        Self {
            memberships,
            filter,
        }
    }

    /// Whether these are the default groups, which serialization leaves out
    /// so a collider saved before groups existed saves unchanged.
    pub fn is_all(&self) -> bool {
        *self == Self::ALL
    }

    /// Whether a collider with these groups and one with `other` interact.
    pub const fn interacts_with(&self, other: &Self) -> bool {
        self.memberships & other.filter != 0 && other.memberships & self.filter != 0
    }
}

impl Default for CollisionGroups {
    fn default() -> Self {
        Self::ALL
    }
}

impl From<CollisionGroups> for InteractionGroups {
    fn from(groups: CollisionGroups) -> Self {
        InteractionGroups::new(
            Group::from_bits_retain(groups.memberships),
            Group::from_bits_retain(groups.filter),
        )
    }
}

/// A choice of collision groups, as a bit mask like those of
/// [`CollisionGroups`]. The default is every group.
#[derive(Clone, Copy, Debug, PartialEq, Eq, TypeUuid, Serialize, Deserialize, Reflect)]
#[uuid = "c1d84f6a-2b97-4e05-8f3c-5a7e90b6d214"]
#[reflect(Default)]
#[serde(transparent)]
pub struct GroupMask(pub u32);

impl GroupMask {
    /// Every group.
    pub const ALL: Self = Self(u32::MAX);
}

impl Default for GroupMask {
    fn default() -> Self {
        Self::ALL
    }
}

/// Physics collider component for a game object.
// Physics leaves a disabled collider out of the simulation.
#[component(uuid = "53a682cb-a207-4c4c-8795-63f38351c7ef", can_disable)]
#[derive(Clone)]
#[reflect_attr(name = "Collider")]
#[serde(default)]
pub struct ComponentCollider {
    /// Shape used to build the collider.
    pub shape: ColliderShape,
    /// Surface friction coefficient.
    pub friction: f32,
    /// Density used to derive collider mass properties.
    pub density: f32,
    /// The groups the collider belongs to and interacts with, for contacts
    /// and for queries that filter by groups.
    #[serde(skip_serializing_if = "CollisionGroups::is_all")]
    pub groups: CollisionGroups,
}

impl Default for ComponentCollider {
    fn default() -> Self {
        Self {
            shape: ColliderShape::Sphere { radius: 1.0 },
            friction: 0.5,
            density: 100.0,
            groups: CollisionGroups::ALL,
        }
    }
}

#[cfg(test)]
mod tests;
