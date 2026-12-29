use super::ik;
use super::{
    ComponentBone, ComponentEventContext, ComponentGizmos, ComponentReadContext, ComponentReset,
    ComponentSkinnedMesh, ComponentUpdate, HookTarget,
};
use crate as calyx_engine;
use crate::assets::animation_graph::{AnimationGraph, AnimationParameterValue};
use crate::assets::AssetRef;
use crate::component::component;
use crate::core::TimeType;
use crate::input::Input;
use crate::registries::Registries;
use crate::render::{GizmoCategory, Gizmos};
use crate::resource::Resources;
use crate::scene::{GameObject, Scene};
use lerp::Lerp;
use nalgebra_glm::{Mat4, Vec3, Vec4};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

mod player;
pub use player::*;

/// Serializable animation parameter map stored on [`ComponentAnimator`].
#[derive(Default, Clone, Serialize, Deserialize)]
#[repr(transparent)]
pub struct AnimationParameters(pub HashMap<Uuid, AnimationParameterValue>);

impl Lerp<f32> for AnimationParameters {
    fn lerp(mut self, Self(other): Self, t: f32) -> Self {
        // A trigger that a transition took back is not set any longer.
        self.0
            .retain(|id, value| !value.is_trigger() || other.contains_key(id));
        for (id, other) in other {
            if let Some(current) = self.0.get_mut(&id) {
                current.lerp_to(other, t);
            } else {
                self.0.insert(id, other);
            }
        }
        self
    }
}

/// Animation state-machine component that drives skinned meshes.
// A disabled animator skips its update hook, so it neither advances nor
// writes a pose: its skinned meshes keep the last pose it wrote, or the
// rest pose when it never wrote one.
#[component(
    uuid = "f24db81d-7054-40b8-8f3c-d9740c03948e",
    hooks(Update, Reset, Gizmos),
    can_disable
)]
#[derive(Default, Clone)]
#[reflect_attr(name = "Animator")]
#[serde(default)]
pub struct ComponentAnimator {
    /// Total time in seconds the animator has played. Clips play from the time spent in the
    /// current state instead.
    #[reflect_attr(unit = "s")]
    pub time: TimeType,
    /// Whether to draw the bone hierarchy as debug gizmos.
    pub draw_debug_skeleton: bool,
    /// Animation graph asset driving this animator.
    pub animation_graph: AssetRef<AnimationGraph>,
    #[reflect_skip]
    #[serde(skip)]
    player: AnimationPlayer,
    /// How the bones under each root bone moved, which a transition goes on from.
    #[reflect_skip]
    #[serde(skip)]
    skeletons: HashMap<GameObject, SkeletonMotion>,
}

impl ComponentGizmos for ComponentAnimator {
    const CATEGORY: GizmoCategory = GizmoCategory::Animation;

    fn draw_gizmos(this: HookTarget<Self>, ctx: ComponentReadContext, gizmos: &mut Gizmos) {
        let ComponentReadContext {
            scene, game_object, ..
        } = ctx;
        this.read(scene, |animator| {
            if animator.draw_debug_skeleton {
                gizmos.set_color(&Vec4::new(1.0, 1.0, 0.0, 1.0));
                let Some(root) = scene.descendants_with::<ComponentBone>(game_object).next() else {
                    return;
                };
                let transform = scene.world_transform(root);
                for child in scene.children(root) {
                    Self::draw_bones(scene, child, gizmos, transform.position);
                }
            }
        });
    }
}

impl ComponentReset for ComponentAnimator {
    fn reset(
        this: HookTarget<Self>,
        ComponentEventContext {
            registries: assets,
            scene,
            game_object,
        }: ComponentEventContext,
    ) {
        Self::pose(this, assets, scene, game_object, None);
    }
}

impl ComponentUpdate for ComponentAnimator {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext {
            registries: assets,
            scene,
            game_object,
        }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        let seconds = resources.time.delta_time();
        this.write(scene, |c| c.step(assets));
        Self::pose(this, assets, scene, game_object, Some(seconds));
        this.write(scene, |c| c.advance(seconds));
    }
}

impl ComponentAnimator {
    /// Returns the animator parameter map. A trigger is in it while it is set, until a
    /// transition that waits for it begins.
    pub fn parameters(&self) -> &HashMap<Uuid, AnimationParameterValue> {
        self.player.parameters()
    }

    /// Returns the mutable animator parameter map.
    pub fn parameters_mut(&mut self) -> &mut HashMap<Uuid, AnimationParameterValue> {
        self.player.parameters_mut()
    }

    /// Sets a named animation parameter to `value`.
    pub fn set_parameter(
        &mut self,
        assets: &Registries,
        name: &str,
        value: AnimationParameterValue,
    ) -> bool {
        self.set_parameter_with(assets, name, |_| value)
    }

    /// Updates a named animation parameter using `setter`.
    pub fn set_parameter_with<
        F: FnOnce(Option<AnimationParameterValue>) -> AnimationParameterValue,
    >(
        &mut self,
        assets: &Registries,
        name: &str,
        setter: F,
    ) -> bool {
        self.animation_graph
            .get_ref(assets)
            .is_some_and(|graph| self.player.set_parameter_with(&graph.read(), name, setter))
    }

    /// Runs the state machine. Its state and how far it has played can be read here.
    pub fn player(&self) -> &AnimationPlayer {
        &self.player
    }

    /// Goes over to the state called `state` within `duration` seconds, whatever the transitions
    /// of the graph say. See [`AnimationPlayer::cross_fade`].
    pub fn cross_fade(
        &mut self,
        assets: &Registries,
        state: &str,
        duration: f32,
        offset: f32,
    ) -> bool {
        self.animation_graph.get_ref(assets).is_some_and(|graph| {
            self.player
                .cross_fade(&graph.read(), assets, state, duration, offset)
        })
    }

    fn step(&mut self, assets: &Registries) {
        if let Some(graph) = self.animation_graph.get_ref(assets) {
            self.player.step(&graph.read(), assets);
        }
    }

    fn advance(&mut self, delta_time: TimeType) {
        self.time += delta_time;
        self.player.advance(delta_time);
    }

    /// Poses the bones and skinned meshes under `game_object`. With the `seconds` that have
    /// passed it also applies inverse kinematics. Without, the pose is one to edit, and saved.
    fn pose(
        this: HookTarget<Self>,
        assets: &Registries,
        scene: &mut Scene,
        game_object: GameObject,
        seconds: Option<TimeType>,
    ) {
        // The scene cannot change while its animator is borrowed, so the parts of it that the
        // pose needs are taken out until the pose is written.
        let Some((time, graph, player, mut before)) = this.write(scene, |c| {
            (
                c.time,
                c.animation_graph.clone(),
                std::mem::take(&mut c.player),
                std::mem::take(&mut c.skeletons),
            )
        }) else {
            return;
        };
        let mut skeletons = HashMap::new();
        if let Some(graph) = graph.get_ref(assets) {
            let graph = graph.read();
            let meshes = Self::skinned_meshes(scene, game_object);
            let mut poses: HashMap<GameObject, HashMap<String, Mat4>> = HashMap::new();
            // Computed once per root bone and shared by the skinned meshes under it.
            for &(_, root) in &meshes {
                poses.entry(root).or_insert_with(|| {
                    let mut bones = HashMap::new();
                    let mut skeleton = before.remove(&root).unwrap_or_default();
                    let root_inverse = scene.transform(root).inverse_matrix();
                    Pose {
                        player: &player,
                        graph: &graph,
                        assets,
                        root_inverse,
                        skeleton: &mut skeleton,
                        bones: &mut bones,
                    }
                    .write(scene, root, Mat4::identity());
                    skeletons.insert(root, skeleton);
                    bones
                });
            }
            // The next frame poses all bones anew, so what this changes lasts for one, and
            // `skeletons` never see it.
            let posed = player.state().is_some() && !poses.is_empty();
            let corrects = |seconds| ik::apply(scene, game_object, seconds, time);
            if posed && seconds.is_some_and(corrects) {
                for (root, bones) in &mut poses {
                    *bones = ComponentSkinnedMesh::bone_poses(scene, *root);
                }
            }
            for (mesh, root) in meshes {
                Self::skin(assets, scene, mesh, &poses[&root]);
            }
        }
        this.write(scene, |c| {
            c.player = player;
            c.skeletons = skeletons;
        });
    }

    /// The skinned meshes under `game_object`, each with its root bone.
    fn skinned_meshes(scene: &Scene, game_object: GameObject) -> Vec<(GameObject, GameObject)> {
        let meshes = scene.descendants_with::<ComponentSkinnedMesh>(game_object);
        meshes
            .filter_map(|mesh| {
                let root = scene.read_component::<ComponentSkinnedMesh, _, _>(mesh, |c| {
                    c.root_bone.game_object(scene)
                });
                Some((mesh, root??))
            })
            .collect()
    }

    /// Gives a skinned mesh its `bones`, the root-space transform of each by name.
    fn skin(
        assets: &Registries,
        scene: &mut Scene,
        skinned_mesh: GameObject,
        bones: &HashMap<String, Mat4>,
    ) {
        scene.write_component::<ComponentSkinnedMesh, _>(skinned_mesh, |c| {
            if let Some(mesh) = c.mesh.get_ref(assets) {
                ComponentSkinnedMesh::skinning_palette(&mesh.read(), bones, &mut c.bone_transforms);
            }
        });
    }

    fn draw_bones(
        scene: &Scene,
        game_object: GameObject,
        gizmos: &mut Gizmos,
        parent_position: Vec3,
    ) {
        let transform = scene.world_transform(game_object);
        let is_bone = scene
            .entry(game_object)
            .map(|entry| entry.get_component::<ComponentBone>().is_ok())
            .unwrap_or(false);
        if is_bone {
            gizmos.line(&parent_position, &transform.position);
        }
        for child in scene.children(game_object) {
            Self::draw_bones(
                scene,
                child,
                gizmos,
                if is_bone {
                    transform.position
                } else {
                    parent_position
                },
            );
        }
    }
}

/// Poses one skeleton of a scene.
struct Pose<'a> {
    player: &'a AnimationPlayer,
    graph: &'a AnimationGraph,
    assets: &'a Registries,
    root_inverse: Mat4,
    skeleton: &'a mut SkeletonMotion,
    bones: &'a mut HashMap<String, Mat4>,
}

impl Pose<'_> {
    /// Poses the bones under `game_object`, writing their local transforms to the scene and
    /// their root-space transforms to `bones` by bone name.
    fn write(&mut self, scene: &mut Scene, game_object: GameObject, mut parent_transform: Mat4) {
        let mut local_transform = scene.transform(game_object).matrix();
        let mut captured_bind_pose = None;
        'calc_bone_transform: {
            let Some(entry) = scene.entry(game_object) else {
                break 'calc_bone_transform;
            };
            let Ok(c_bone) = entry.get_component::<ComponentBone>() else {
                break 'calc_bone_transform;
            };
            let bind_pose = c_bone
                .bind_pose
                .unwrap_or_else(|| scene.transform(game_object));
            if c_bone.bind_pose.is_none() {
                captured_bind_pose = Some(bind_pose);
            }
            let Some(transform) = self.player.bone_transform(
                self.graph,
                self.assets,
                self.skeleton,
                &c_bone.name,
                &bind_pose,
            ) else {
                break 'calc_bone_transform;
            };
            local_transform = transform.matrix();
            self.bones.insert(
                c_bone.name.clone(),
                self.root_inverse * parent_transform * local_transform,
            );
        }
        if let Some(bind_pose) = captured_bind_pose {
            scene.write_component::<ComponentBone, _>(game_object, |c_bone| {
                c_bone.bind_pose = Some(bind_pose);
            });
        }
        parent_transform *= local_transform;
        scene.set_transform(game_object, &local_transform);
        let mut walker = scene.children_walker(game_object);
        while let Some(child) = walker.next(scene) {
            self.write(scene, child, parent_transform);
        }
    }
}

#[cfg(test)]
mod tests;
