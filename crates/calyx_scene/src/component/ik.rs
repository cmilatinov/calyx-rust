//! The components that correct the pose of an animator so that hands hold, heads look and feet
//! stand. [`ComponentAnimator`] applies them, after it has posed the bones from its clips and before
//! it skins the meshes: update hooks run in the order of their type ids, so a hook of their own
//! could come before the pose.

use crate::component::{Component, ComponentAnimator, ComponentBone};
use crate::math::ik::Limb;
use crate::math::Transform;
use crate::scene::{GameObject, Scene};
use nalgebra::UnitQuaternion;
use nalgebra_glm::{Mat4, Vec3};

pub use foot::*;
pub use limb::*;
pub use look_at::*;

mod foot;
mod limb;
mod look_at;

/// Corrects the pose of the bones under `animator`: first the feet, which move the hips, then
/// heads and last hands. `seconds` is what the animator adds to its `clock` after this. Returns
/// whether there was anything to correct.
pub(super) fn apply(scene: &mut Scene, animator: GameObject, seconds: f32, clock: f32) -> bool {
    let feet = ComponentFootIk::apply(scene, animator, seconds, clock);
    let looks = ComponentLookAtIk::apply(scene, animator, seconds);
    let limbs = ComponentLimbIk::apply(scene, animator);
    feet || looks || limbs
}

/// The bones with an enabled `T` that `animator` poses, and not another animator below it.
fn bones_with<T: Component + 'static>(scene: &Scene, animator: GameObject) -> Vec<GameObject> {
    scene
        .descendants_with_enabled::<T>(animator)
        .filter(|bone| scene.has::<ComponentBone>(*bone))
        .filter(|bone| scene.ancestor_with::<ComponentAnimator>(*bone) == Some(animator))
        .collect()
}

/// The objects of a chain of two bones that ends in a third.
#[derive(Clone, Copy)]
struct Chain {
    root: GameObject,
    middle: GameObject,
    end: GameObject,
}

impl Chain {
    /// The chain that ends in `end`, if two objects are above it.
    fn ending_in(scene: &Scene, end: GameObject) -> Option<Self> {
        Self::through(scene, end, None, None)
    }

    /// The chain that ends in `end` and bends at `lower`, or at the parent of `end` without one. It
    /// begins at `upper`, or at the parent of `lower`. Each has to be above the next.
    fn through(
        scene: &Scene,
        end: GameObject,
        upper: Option<GameObject>,
        lower: Option<GameObject>,
    ) -> Option<Self> {
        let middle = lower.or_else(|| scene.parent(end))?;
        let root = upper.or_else(|| scene.parent(middle))?;
        let above = |high, low| high != low && scene.is_descendant(high, low);
        (above(root, middle) && above(middle, end)).then_some(Self { root, middle, end })
    }

    /// Its joints in the world.
    fn limb(&self, scene: &Scene) -> Limb {
        let at = |object| scene.world_transform(object).position;
        Limb {
            root: at(self.root),
            middle: at(self.middle),
            end: at(self.end),
        }
    }

    /// Turns its two bones until its end is on `target`.
    fn reach(&self, scene: &mut Scene, target: &Vec3, bend: &Vec3) {
        let was = self.limb(scene);
        let to = Limb::solve(&was.root, was.lengths(), target, bend);
        let [upper, lower] = was.turns(&to);
        // The lower bone goes along with the upper one before it turns by itself.
        turn(scene, self.root, &upper);
        turn(scene, self.middle, &(lower * upper.inverse()));
    }
}

/// Which way the middle joint of `limb` is bent now. Zero if it is straight.
fn bend_of(limb: &Limb) -> Vec3 {
    let way = (limb.end - limb.root).try_normalize(1e-6);
    let to = limb.middle - limb.root;
    way.map_or(to, |way| to - way * to.dot(&way))
}

/// Turns `object` by `by` in the world, about its own origin.
fn turn(scene: &mut Scene, object: GameObject, by: &UnitQuaternion<f32>) {
    let parent = scene
        .parent(object)
        .map_or_else(UnitQuaternion::identity, |parent| {
            scene.world_transform(parent).rotation
        });
    let mut local = scene.transform(object);
    local.rotation = parent.inverse() * by * parent * local.rotation;
    scene.set_transform(object, &local.matrix());
}

/// Turns `object` to `rotation` in the world.
fn turn_to(scene: &mut Scene, object: GameObject, rotation: &UnitQuaternion<f32>) {
    let now = scene.world_transform(object).rotation;
    turn(scene, object, &(rotation * now.inverse()));
}

/// How `bone` is held against `animator` in the rest pose of the skeleton.
fn rest_pose(scene: &Scene, animator: GameObject, bone: GameObject) -> Transform {
    let mut matrix = Mat4::identity();
    let mut object = Some(bone);
    while let Some(it) = object.filter(|it| *it != animator) {
        let bind_pose = scene
            .read_component::<ComponentBone, _, _>(it, |bone| bone.bind_pose)
            .flatten();
        matrix = bind_pose.unwrap_or_else(|| scene.transform(it)).matrix() * matrix;
        object = scene.parent(it);
    }
    matrix.into()
}

/// Part of the way from one rotation to another.
fn part(from: &UnitQuaternion<f32>, to: &UnitQuaternion<f32>, share: f32) -> UnitQuaternion<f32> {
    from.try_slerp(to, share, 1e-6).unwrap_or(*to)
}

#[cfg(test)]
mod tests;
