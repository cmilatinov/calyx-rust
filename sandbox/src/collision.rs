//! The sandbox's collision groups: what each static collider stops.
//!
//! A static collider stops the tank's hull, rounds and sight by default,
//! as it always has: [`CollisionGroups::ALL`] makes it a member of every
//! group. A collider that is a member of only some of the groups below
//! stops only those: [`TANK_BLOCKER`], for water, stops the hull and lets
//! rounds, sight and the aim through, and [`LOW_COVER`] lets only sight
//! through. Each check asks with its own groups,
//! [`HULL`], [`ROUNDS`] or [`SIGHT`], so it sees only the colliders that are
//! members of its group.

use calyx_engine::component::{
    CollisionGroups, ComponentCollider, ComponentRigidBody, RigidBodyType,
};
use calyx_engine::scene::{GameObject, Scene};
use std::collections::HashSet;

/// Group 1: colliders the tank's hull cannot drive into.
pub const HULL_GROUP: u32 = 1 << 0;
/// Group 2: colliders that absorb rounds.
pub const ROUNDS_GROUP: u32 = 1 << 1;
/// Group 3: colliders that block sight, for fog of war and the minimap.
pub const SIGHT_GROUP: u32 = 1 << 2;
/// Group 4: the volumes of brush patches, which stop nothing.
pub const BRUSH_GROUP: u32 = 1 << 3;

/// Group 5: the pieces of broken props.
pub const PIECES_GROUP: u32 = 1 << 4;

/// What the hull's sweep and turn ask with: only colliders in
/// [`HULL_GROUP`] stop it.
pub const HULL: CollisionGroups = CollisionGroups::new(HULL_GROUP, HULL_GROUP);
/// What a round's flight asks with: only colliders in [`ROUNDS_GROUP`]
/// absorb it.
pub const ROUNDS: CollisionGroups = CollisionGroups::new(ROUNDS_GROUP, ROUNDS_GROUP);
/// What sight asks with: only colliders in [`SIGHT_GROUP`] block it.
pub const SIGHT: CollisionGroups = CollisionGroups::new(SIGHT_GROUP, SIGHT_GROUP);

/// The groups of a collider that stops tanks but not rounds or sight, such
/// as water.
pub const TANK_BLOCKER: CollisionGroups = CollisionGroups::new(HULL_GROUP, u32::MAX);

/// The groups of cover a tank sees over, such as sandbags: it stops tanks and
/// rounds but not sight.
pub const LOW_COVER: CollisionGroups = CollisionGroups::new(HULL_GROUP | ROUNDS_GROUP, u32::MAX);

/// The groups of a brush patch's volumes ([`crate::brush`]): a member of
/// [`BRUSH_GROUP`] only, interacting with nothing, so they stop no tank,
/// round or sight and take part in no contact.
pub const BRUSH: CollisionGroups = CollisionGroups::new(BRUSH_GROUP, 0);

/// The groups of a broken prop's pieces: they land on what stands still, and
/// meet no tank and no other piece.
pub const PIECES: CollisionGroups = CollisionGroups::new(PIECES_GROUP, 0xff & !PIECES_GROUP);

/// The groups of a tank on `team`: it runs into everything but the tanks on
/// its own team, which would lock together in the air. Team 0 is nobody's.
pub fn team_groups(team: u32) -> CollisionGroups {
    if team == 0 {
        return CollisionGroups::ALL;
    }
    let own = 1 << (8 + team % 24);
    CollisionGroups::new(own, !own)
}

/// Objects whose colliders stop the hull and rounds: enabled colliders on a fixed
/// rigid body (on the object itself or an ancestor) or on no rigid body at
/// all. Colliders of dynamic or kinematic bodies, such as projectiles, never
/// stop the hull. Each query also asks with its own collision groups, so a
/// collider stops only the checks whose groups it is a member of.
pub fn static_obstacles(scene: &Scene) -> HashSet<GameObject> {
    scene
        .objects_with::<ComponentCollider>()
        .filter(|&object| scene.is_component_enabled::<ComponentCollider>(object))
        .filter(|&object| {
            let body_type = scene
                .read_component::<ComponentRigidBody, _, _>(object, |body| body.ty)
                .or_else(|| {
                    scene
                        .ancestor_with::<ComponentRigidBody>(object)
                        .and_then(|ancestor| {
                            scene.read_component::<ComponentRigidBody, _, _>(ancestor, |body| {
                                body.ty
                            })
                        })
                });
            matches!(body_type, None | Some(RigidBodyType::Fixed))
        })
        .collect()
}

#[cfg(test)]
mod tests;
