//! What a physics query sees, and what it reports back.

use nalgebra_glm::Vec3;

use crate::component::CollisionGroups;
#[cfg(doc)]
use crate::component::ComponentCollider;
#[cfg(doc)]
use crate::physics::PhysicsContext;
use crate::scene::GameObject;

/// Which colliders a query of the [`PhysicsContext`] sees. The default sees
/// every enabled collider.
#[derive(Clone, Copy, Default)]
pub struct PhysicsQuery<'a> {
    /// Keeps only the colliders whose [`ComponentCollider::groups`] interact
    /// with these. `None` ignores groups, so the query also sees colliders
    /// that interact with nothing, which [`CollisionGroups::ALL`] would not.
    pub groups: Option<CollisionGroups>,
    /// Leaves out the collider on this object, such as the one asking. The
    /// colliders on its children stay.
    pub exclude: Option<GameObject>,
    /// Keeps only the colliders on objects this returns true for.
    pub filter: Option<&'a dyn Fn(GameObject) -> bool>,
}

impl<'a> PhysicsQuery<'a> {
    /// A query that sees only the colliders `groups` interact with.
    pub fn in_groups(groups: CollisionGroups) -> Self {
        Self {
            groups: Some(groups),
            ..Self::default()
        }
    }

    /// This query without the collider on `object`.
    pub fn excluding(self, object: GameObject) -> Self {
        Self {
            exclude: Some(object),
            ..self
        }
    }

    /// This query, keeping only the colliders on objects `filter` returns
    /// true for.
    pub fn filtered(self, filter: &'a dyn Fn(GameObject) -> bool) -> Self {
        Self {
            filter: Some(filter),
            ..self
        }
    }

    /// Whether the query sees the collider on `object`, groups aside.
    pub(super) fn accepts(&self, object: GameObject) -> bool {
        self.exclude != Some(object) && self.filter.is_none_or(|filter| filter(object))
    }
}

/// Where a ray cast by [`PhysicsContext::cast_ray`] first met a collider.
#[derive(Clone, Copy, Debug)]
pub struct PhysicsRayHit {
    /// The object holding the collider.
    pub object: GameObject,
    /// How far along the ray the hit is, in world units.
    pub distance: f32,
    /// The hit point in world space.
    pub point: Vec3,
    /// The collider's outward normal at the hit, in world space. Do not rely
    /// on it when the ray starts inside the collider.
    pub normal: Vec3,
}

/// Where a shape cast by [`PhysicsContext::cast_shape`] first touched a
/// collider.
#[derive(Clone, Copy, Debug)]
pub struct PhysicsShapeCastHit {
    /// The object holding the collider.
    pub object: GameObject,
    /// How far along the cast's velocity the shape touches, as a multiple of
    /// that velocity: zero when it starts out overlapping.
    pub time_of_impact: f32,
    /// The collider's outward normal at the contact, in world space. Do not
    /// rely on it when the shape starts out overlapping.
    pub normal: Vec3,
}
